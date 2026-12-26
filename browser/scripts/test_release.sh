#!/usr/bin/env bash
# test_release.sh [name-filter]: tests of the release scripts that need no network, no
# signing identity and no browser. Each test_* function runs in its own subshell, in a new
# temporary directory, with fakes (curl, ...) first on PATH; a script under test is copied
# into a fake repository there, so the real vendor/ is never touched.
set -euo pipefail

SCRIPTS_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPTS_DIR/../.." && pwd)"

fail() {
  echo "    $*" >&2
  exit 1
}

# A fake repository at $T/repo with the given repository files copied in.
fake_repo() {
  local rel
  mkdir -p "$T/repo/vendor"
  for rel in "$@"; do
    mkdir -p "$T/repo/$(dirname "$rel")"
    cp "$REPO_ROOT/$rel" "$T/repo/$rel"
  done
  # The tests' versions are written for this Chromium version, not the one pinned now.
  if [ -f "$T/repo/browser/CHROMIUM_VERSION" ]; then
    echo "$FIXTURE_CHROMIUM" > "$T/repo/browser/CHROMIUM_VERSION"
  fi
}
FIXTURE_CHROMIUM=156.0.8078.109

# A curl that serves $FAKE_CURL_FILE for any URL and logs its arguments to $T/curl.log.
fake_curl() {
  mkdir -p "$T/bin"
  cat > "$T/bin/curl" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$FAKE_CURL_LOG"
out=""
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    *) shift ;;
  esac
done
[ -n "$out" ] || exit 2
cp "$FAKE_CURL_FILE" "$out"
SH
  chmod +x "$T/bin/curl"
  export PATH="$T/bin:$PATH" FAKE_CURL_LOG="$T/curl.log"
}

sha() {
  shasum -a 256 "$1" | awk '{print $1}'
}

# A Sparkle release archive in the layout of the real one.
fake_sparkle_archive() {
  local d="$T/sparkle-src"
  mkdir -p "$d/Sparkle.framework/Versions/B/Resources" "$d/bin"
  echo framework > "$d/Sparkle.framework/Versions/B/Sparkle"
  ln -s B "$d/Sparkle.framework/Versions/Current"
  ln -s Versions/Current/Sparkle "$d/Sparkle.framework/Sparkle"
  printf '#!/bin/sh\n' > "$d/bin/sign_update"
  printf '#!/bin/sh\n' > "$d/bin/generate_keys"
  chmod +x "$d/bin/sign_update" "$d/bin/generate_keys"
  echo "Sparkle license" > "$d/LICENSE"
  tar -cJf "$T/sparkle.tar.xz" -C "$d" Sparkle.framework bin LICENSE
  export FAKE_CURL_FILE="$T/sparkle.tar.xz"
}

# An npm package of agent-browser with a binary and license files in several places.
fake_agent_browser_archive() {
  local d="$T/ab-src"
  mkdir -p "$d/package/bin" "$d/package/cli/src/native/a11y" "$d/package/licenses"
  echo binary > "$d/package/bin/agent-browser-darwin-arm64"
  echo "Apache License 2.0" > "$d/package/LICENSE"
  echo "axe" > "$d/package/cli/src/native/a11y/LICENSE-axe-core.txt"
  echo "notice" > "$d/package/NOTICE"
  echo "dep" > "$d/package/licenses/dep.txt"
  echo "readme" > "$d/package/README.md"
  tar -czf "$T/ab.tgz" -C "$d" package
  export FAKE_CURL_FILE="$T/ab.tgz"
}

# ---- scripts/fetch-sparkle.sh ----

test_sparkle_lock_mismatch_fails() {
  fake_repo scripts/fetch-sparkle.sh
  fake_curl
  fake_sparkle_archive
  printf '%064d\n' 0 > "$T/repo/vendor/sparkle.lock"
  if "$T/repo/scripts/fetch-sparkle.sh" > "$T/out" 2>&1; then
    fail "a wrong lock passed"
  fi
  grep -q "checksum mismatch" "$T/out" || fail "no mismatch message: $(cat "$T/out")"
  [ ! -e "$T/repo/vendor/sparkle" ] || fail "something was unpacked"
  [ "$(tr -d '[:space:]' < "$T/repo/vendor/sparkle.lock")" = "$(printf '%064d' 0)" ] ||
    fail "the lock was changed"
  grep -q -- "--proto =https" "$T/curl.log" || fail "curl without --proto =https: $(cat "$T/curl.log")"
  grep -q "https://github.com/sparkle-project/Sparkle/releases/download/" "$T/curl.log" ||
    fail "not the release URL: $(cat "$T/curl.log")"
}

test_empty_sparkle_lock_records_and_fails() {
  fake_repo scripts/fetch-sparkle.sh
  fake_curl
  fake_sparkle_archive
  : > "$T/repo/vendor/sparkle.lock"
  if "$T/repo/scripts/fetch-sparkle.sh" > "$T/out" 2>&1; then
    fail "an empty lock passed"
  fi
  grep -q "review and commit" "$T/out" || fail "no 'review and commit': $(cat "$T/out")"
  [ "$(tr -d '[:space:]' < "$T/repo/vendor/sparkle.lock")" = "$(sha "$T/sparkle.tar.xz")" ] ||
    fail "the archive's sha256 was not recorded"
  [ ! -e "$T/repo/vendor/sparkle" ] || fail "unpacked before a person reviewed the pin"
  # A missing lock file is the same.
  rm "$T/repo/vendor/sparkle.lock"
  if "$T/repo/scripts/fetch-sparkle.sh" > "$T/out" 2>&1; then
    fail "a missing lock passed"
  fi
  [ -s "$T/repo/vendor/sparkle.lock" ] || fail "nothing recorded"
}

test_sparkle_with_the_right_lock_is_unpacked() {
  fake_repo scripts/fetch-sparkle.sh
  fake_curl
  fake_sparkle_archive
  sha "$T/sparkle.tar.xz" > "$T/repo/vendor/sparkle.lock"
  "$T/repo/scripts/fetch-sparkle.sh" > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  local v="$T/repo/vendor/sparkle"
  [ -f "$v/LICENSE" ] && [ -x "$v/bin/sign_update" ] && [ -x "$v/bin/generate_keys" ] ||
    fail "missing files: $(find "$v")"
  [ -L "$v/Sparkle.framework/Versions/Current" ] || fail "the framework's symbolic links were not kept"
  [ "$(cat "$v/Sparkle.framework/Sparkle")" = framework ] || fail "framework content"
  [ ! -e "$T/repo/vendor/sparkle.new" ] || fail "the staging directory was left"
}

test_sparkle_lock_must_be_one_sha256() {
  fake_repo scripts/fetch-sparkle.sh
  fake_curl
  fake_sparkle_archive
  echo "not-a-sum" > "$T/repo/vendor/sparkle.lock"
  if "$T/repo/scripts/fetch-sparkle.sh" > "$T/out" 2>&1; then
    fail "a malformed lock passed"
  fi
  [ ! -e "$T/repo/vendor/sparkle" ] || fail "something was unpacked"
}

test_sparkle_refuses_a_link_out_of_the_framework() {
  fake_repo scripts/fetch-sparkle.sh
  fake_curl
  local d="$T/sparkle-src"
  fake_sparkle_archive
  # Deep inside the framework, a link that leaves it.
  ln -s ../../../../LICENSE "$d/Sparkle.framework/Versions/B/Resources/escape"
  tar -cJf "$T/sparkle.tar.xz" -C "$d" Sparkle.framework bin LICENSE
  sha "$T/sparkle.tar.xz" > "$T/repo/vendor/sparkle.lock"
  if "$T/repo/scripts/fetch-sparkle.sh" > "$T/out" 2>&1; then
    fail "a link out of the framework passed"
  fi
  grep -q "escape" "$T/out" || fail "does not name the link: $(cat "$T/out")"
  [ ! -e "$T/repo/vendor/sparkle" ] || fail "something was unpacked"
  # An absolute link too.
  rm "$d/Sparkle.framework/Versions/B/Resources/escape"
  ln -s /etc/hosts "$d/Sparkle.framework/Versions/B/Resources/escape"
  tar -cJf "$T/sparkle.tar.xz" -C "$d" Sparkle.framework bin LICENSE
  sha "$T/sparkle.tar.xz" > "$T/repo/vendor/sparkle.lock"
  if "$T/repo/scripts/fetch-sparkle.sh" > "$T/out" 2>&1; then
    fail "an absolute link passed"
  fi
}

# ---- scripts/fetch-agent-browser.sh ----

test_agent_browser_locked_refuses_an_empty_lock() {
  fake_repo scripts/fetch-agent-browser.sh
  fake_curl
  fake_agent_browser_archive
  : > "$T/repo/vendor/agent-browser.lock"
  if "$T/repo/scripts/fetch-agent-browser.sh" --locked > "$T/out" 2>&1; then
    fail "--locked passed with an empty lock"
  fi
  grep -q -- "--locked" "$T/out" || fail "no reason given: $(cat "$T/out")"
  [ ! -s "$T/repo/vendor/agent-browser.lock" ] || fail "--locked recorded a sum"
  [ ! -e "$T/repo/vendor/agent-browser/agent-browser" ] || fail "installed anyway"
  # A lock with only the binary's line (the form before 3c) is not enough either.
  printf '%s  bin/agent-browser-darwin-arm64\n' \
    "$(cd "$T/ab-src/package" && sha bin/agent-browser-darwin-arm64)" > "$T/repo/vendor/agent-browser.lock"
  if "$T/repo/scripts/fetch-agent-browser.sh" --locked > "$T/out" 2>&1; then
    fail "--locked passed without the package's sum"
  fi
}

test_agent_browser_records_an_empty_lock_without_locked() {
  fake_repo scripts/fetch-agent-browser.sh
  fake_curl
  fake_agent_browser_archive
  : > "$T/repo/vendor/agent-browser.lock"
  "$T/repo/scripts/fetch-agent-browser.sh" > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  grep -q "review and commit" "$T/out" || fail "recorded silently"
  grep -q "^$(sha "$T/ab.tgz")  agent-browser-0.42.0.tgz$" "$T/repo/vendor/agent-browser.lock" ||
    fail "package sum: $(cat "$T/repo/vendor/agent-browser.lock")"
  # And now --locked passes with what was recorded.
  "$T/repo/scripts/fetch-agent-browser.sh" --locked > "$T/out" 2>&1 || fail "$(cat "$T/out")"
}

test_agent_browser_lock_mismatch_fails() {
  fake_repo scripts/fetch-agent-browser.sh
  fake_curl
  fake_agent_browser_archive
  printf '%064d  agent-browser-0.42.0.tgz\n' 0 > "$T/repo/vendor/agent-browser.lock"
  if "$T/repo/scripts/fetch-agent-browser.sh" --locked > "$T/out" 2>&1; then
    fail "a wrong package sum passed"
  fi
  grep -q "checksum mismatch for agent-browser-0.42.0.tgz" "$T/out" || fail "$(cat "$T/out")"
  [ ! -e "$T/repo/vendor/agent-browser" ] || fail "installed anyway"
  # Malformed lines and other names are refused before anything is fetched.
  rm -f "$T/curl.log"
  printf 'abc  agent-browser-0.42.0.tgz\n' > "$T/repo/vendor/agent-browser.lock"
  if "$T/repo/scripts/fetch-agent-browser.sh" > "$T/out" 2>&1; then
    fail "a malformed lock passed"
  fi
  [ ! -e "$T/curl.log" ] || fail "fetched with a malformed lock"
  printf '%064d  agent-browser-0.41.0.tgz\n' 0 > "$T/repo/vendor/agent-browser.lock"
  if "$T/repo/scripts/fetch-agent-browser.sh" > "$T/out" 2>&1; then
    fail "a lock of another version passed"
  fi
}

test_agent_browser_refuses_duplicate_lock_lines() {
  fake_repo scripts/fetch-agent-browser.sh
  fake_curl
  fake_agent_browser_archive
  {
    printf '%s  agent-browser-0.42.0.tgz\n' "$(sha "$T/ab.tgz")"
    printf '%064d  agent-browser-0.42.0.tgz\n' 0
  } > "$T/repo/vendor/agent-browser.lock"
  if "$T/repo/scripts/fetch-agent-browser.sh" > "$T/out" 2>&1; then
    fail "two lines for one name passed"
  fi
  grep -q "two lines" "$T/out" || fail "$(cat "$T/out")"
  [ ! -e "$T/curl.log" ] || fail "fetched with a bad lock"
}

test_agent_browser_refuses_a_linked_license_file() {
  fake_repo scripts/fetch-agent-browser.sh
  fake_curl
  fake_agent_browser_archive
  local d="$T/ab-src"
  ln -s /etc/hosts "$d/package/NOTICE-linked"
  tar -czf "$T/ab.tgz" -C "$d" package
  printf '%s  agent-browser-0.42.0.tgz\n' "$(sha "$T/ab.tgz")" > "$T/repo/vendor/agent-browser.lock"
  if "$T/repo/scripts/fetch-agent-browser.sh" > "$T/out" 2>&1; then
    fail "a linked license file passed"
  fi
  grep -q "NOTICE-linked is not a regular file" "$T/out" || fail "$(cat "$T/out")"
  [ ! -e "$T/repo/vendor/agent-browser/licenses" ] || fail "installed anyway"
}

test_agent_browser_member_names_are_literal() {
  fake_repo scripts/fetch-agent-browser.sh
  fake_curl
  fake_agent_browser_archive
  local d="$T/ab-src"
  # A license file whose name is a tar pattern: only it is taken, not what the pattern matches.
  echo star > "$d/package/LICENSE-[ab]"
  echo a > "$d/package/LICENSE-a"
  rm "$d/package/LICENSE-a"
  tar -czf "$T/ab.tgz" -C "$d" package
  printf '%s  agent-browser-0.42.0.tgz\n' "$(sha "$T/ab.tgz")" > "$T/repo/vendor/agent-browser.lock"
  "$T/repo/scripts/fetch-agent-browser.sh" > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  [ "$(cat "$T/repo/vendor/agent-browser/licenses/LICENSE-[ab]")" = star ] || fail "LICENSE-[ab]"
}

test_agent_browser_drops_an_old_license() {
  fake_repo scripts/fetch-agent-browser.sh
  fake_curl
  fake_agent_browser_archive
  local d="$T/ab-src"
  rm "$d/package/LICENSE"
  tar -czf "$T/ab.tgz" -C "$d" package
  printf '%s  agent-browser-0.42.0.tgz\n' "$(sha "$T/ab.tgz")" > "$T/repo/vendor/agent-browser.lock"
  mkdir -p "$T/repo/vendor/agent-browser"
  echo old > "$T/repo/vendor/agent-browser/LICENSE"
  "$T/repo/scripts/fetch-agent-browser.sh" > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  [ ! -e "$T/repo/vendor/agent-browser/LICENSE" ] || fail "the old LICENSE was left"
}

test_agent_browser_keeps_every_license_file() {
  fake_repo scripts/fetch-agent-browser.sh
  fake_curl
  fake_agent_browser_archive
  {
    printf '%s  agent-browser-0.42.0.tgz\n' "$(sha "$T/ab.tgz")"
    printf '%s  bin/agent-browser-darwin-arm64\n' "$(sha "$T/ab-src/package/bin/agent-browser-darwin-arm64")"
  } > "$T/repo/vendor/agent-browser.lock"
  "$T/repo/scripts/fetch-agent-browser.sh" --locked > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  local l="$T/repo/vendor/agent-browser/licenses"
  for f in LICENSE NOTICE cli/src/native/a11y/LICENSE-axe-core.txt licenses/dep.txt; do
    [ -f "$l/$f" ] || fail "no $f in licenses/: $(cd "$l" && find . -type f)"
  done
  [ ! -e "$l/README.md" ] || fail "README.md is not a license file"
  [ -x "$T/repo/vendor/agent-browser/agent-browser" ] || fail "no binary"
  grep -q -- "--proto =https" "$T/curl.log" || fail "curl without --proto =https"
}

# ---- browser/release/notices.sh ----

WEBUI_NOTICES=browser/pegboard/webui/resources/react/NOTICES.txt

test_notices_has_every_license() {
  fake_repo browser/release/notices.sh LICENSE "$WEBUI_NOTICES"
  mkdir -p "$T/repo/vendor/agent-browser/licenses/cli" "$T/repo/vendor/sparkle"
  echo apache > "$T/repo/vendor/agent-browser/licenses/LICENSE"
  echo axe > "$T/repo/vendor/agent-browser/licenses/cli/LICENSE-axe-core.txt"
  echo sparkle > "$T/repo/vendor/sparkle/LICENSE"
  mkdir "$T/out-dir" "$T/crates"
  echo pegboard-crates > "$T/crates/pegboard-crates.txt"
  echo ab-crates > "$T/crates/agent-browser-crates.txt"
  "$T/repo/browser/release/notices.sh" "$T/out-dir" "$T/crates" > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  local n="$T/out-dir/Notices"
  [ "$(cd "$n" && find . -mindepth 1 -maxdepth 1 | LC_ALL=C sort | tr '\n' ' ')" = \
    "./Pegboard-LICENSE.txt ./Pegboard-crates.txt ./Pegboard-webui.txt ./README.txt ./Sparkle ./agent-browser " ] ||
    fail "top level: $(cd "$n" && find . -mindepth 1 -maxdepth 1)"
  cmp -s "$n/Pegboard-LICENSE.txt" "$REPO_ROOT/LICENSE" || fail "Pegboard-LICENSE.txt"
  cmp -s "$n/Pegboard-webui.txt" "$REPO_ROOT/$WEBUI_NOTICES" || fail "Pegboard-webui.txt"
  [ "$(cat "$n/agent-browser/LICENSE")" = apache ] || fail "agent-browser/LICENSE"
  [ "$(cat "$n/agent-browser/cli/LICENSE-axe-core.txt")" = axe ] || fail "agent-browser's other files"
  [ "$(cat "$n/Sparkle/LICENSE")" = sparkle ] || fail "Sparkle/LICENSE"
  [ "$(cat "$n/Pegboard-crates.txt")" = pegboard-crates ] || fail "Pegboard-crates.txt"
  [ "$(cat "$n/agent-browser/rust-crates.txt")" = ab-crates ] || fail "agent-browser/rust-crates.txt"
  grep -q "chrome://credits" "$n/README.txt" || fail "README.txt does not point at chrome://credits"
  [ "$(grep -c "chrome://credits" "$n/README.txt")" -eq 2 ] || fail "README.txt: one line in each language"
  # Again: the same result, nothing left over.
  "$T/repo/browser/release/notices.sh" "$T/out-dir" "$T/crates" > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  [ ! -e "$n.new" ] || fail "staging left"
}

test_notices_fail_without_a_license() {
  fake_repo browser/release/notices.sh LICENSE "$WEBUI_NOTICES"
  mkdir -p "$T/repo/vendor/agent-browser/licenses" "$T/out-dir" "$T/crates"
  echo apache > "$T/repo/vendor/agent-browser/licenses/LICENSE"
  echo pegboard-crates > "$T/crates/pegboard-crates.txt"
  echo ab-crates > "$T/crates/agent-browser-crates.txt"
  # No Sparkle.
  if "$T/repo/browser/release/notices.sh" "$T/out-dir" "$T/crates" > "$T/out" 2>&1; then
    fail "passed without Sparkle's license"
  fi
  grep -q "fetch-sparkle.sh" "$T/out" || fail "$(cat "$T/out")"
  [ ! -e "$T/out-dir/Notices" ] || fail "left a partial Notices/"
  # Not the React page's packages.
  mkdir -p "$T/repo/vendor/sparkle"
  echo sparkle > "$T/repo/vendor/sparkle/LICENSE"
  mv "$T/repo/$WEBUI_NOTICES" "$T/webui-notices"
  if "$T/repo/browser/release/notices.sh" "$T/out-dir" "$T/crates" > "$T/out" 2>&1; then
    fail "passed without the React page's notices"
  fi
  grep -q "pnpm build" "$T/out" || fail "$(cat "$T/out")"
  [ ! -e "$T/out-dir/Notices" ] || fail "left a partial Notices/"
  mv "$T/webui-notices" "$T/repo/$WEBUI_NOTICES"
  # No agent-browser license.
  mkdir -p "$T/repo/vendor/sparkle"
  echo sparkle > "$T/repo/vendor/sparkle/LICENSE"
  rm "$T/repo/vendor/agent-browser/licenses/LICENSE"
  if "$T/repo/browser/release/notices.sh" "$T/out-dir" "$T/crates" > "$T/out" 2>&1; then
    fail "passed without agent-browser's license"
  fi
  [ ! -e "$T/out-dir/Notices" ] || fail "left a partial Notices/"
  # No Rust crate notices, or no crate-notices argument at all.
  echo apache > "$T/repo/vendor/agent-browser/licenses/LICENSE"
  "$T/repo/browser/release/notices.sh" "$T/out-dir" "$T/crates" > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  rm -rf "$T/out-dir/Notices"
  for f in pegboard-crates.txt agent-browser-crates.txt; do
    mv "$T/crates/$f" "$T/$f"
    if "$T/repo/browser/release/notices.sh" "$T/out-dir" "$T/crates" > "$T/out" 2>&1; then
      fail "passed without $f"
    fi
    grep -q "crate-notices.sh" "$T/out" || fail "$(cat "$T/out")"
    [ ! -e "$T/out-dir/Notices" ] || fail "left a partial Notices/"
    mv "$T/$f" "$T/crates/$f"
  done
  if "$T/repo/browser/release/notices.sh" "$T/out-dir" > "$T/out" 2>&1; then
    fail "passed without a crate-notices directory"
  fi
}

# ---- browser/release/crate_notices.py ----

# cargo-about's JSON for two crates and a fake binary naming crates.io crates.
fake_about_json() {
  cat > "$T/about.json" << 'JSON'
{"overview": [], "crates": [
  {"package": {"name": "serde", "version": "1.0.200"}, "license": "MIT OR Apache-2.0"},
  {"package": {"name": "tokio", "version": "1.40.0"}, "license": "MIT"}],
 "licenses": [
  {"name": "MIT License", "id": "MIT", "text": "MIT text", "source_path": "/Users/someone/.cargo/x",
   "used_by": [{"crate": {"name": "serde", "version": "1.0.200"}},
               {"crate": {"name": "tokio", "version": "1.40.0"}}]}]}
JSON
  printf 'x/registry/src/index.crates.io-1949cf8c6b5b557f/serde-1.0.200/src/de.rs\0y/index.crates.io-1949cf8c6b5b557f/tokio-1.40.0/src/rt.rs\0' > "$T/binary"
}

test_crate_notices_lists_every_crate_without_local_paths() {
  fake_about_json
  python3 -I "$REPO_ROOT/browser/release/crate_notices.py" "$T/about.json" "$T/binary" "t" "$T/n.txt" > "$T/out" 2>&1 ||
    fail "$(cat "$T/out")"
  local want
  for want in "serde 1.0.200" "tokio 1.40.0" "MIT text"; do
    grep -q "$want" "$T/n.txt" || fail "no '$want': $(cat "$T/n.txt")"
  done
  ! grep -q "/Users/" "$T/n.txt" || fail "wrote a local path"
}

test_crate_notices_refuse_a_crate_missing_from_the_notices() {
  fake_about_json
  printf 'index.crates.io-1949cf8c6b5b557f/ring-0.17.8/src/a.rs\0' >> "$T/binary"
  if python3 -I "$REPO_ROOT/browser/release/crate_notices.py" "$T/about.json" "$T/binary" "t" "$T/n.txt" > "$T/out" 2>&1; then
    fail "passed with ring in the binary only"
  fi
  grep -q "ring 0.17.8" "$T/out" || fail "$(cat "$T/out")"
  # A crate without a license text, and a binary with no crates.io crate.
  fake_about_json
  sed -i '' 's/"text": "MIT text"/"text": ""/' "$T/about.json"
  if python3 -I "$REPO_ROOT/browser/release/crate_notices.py" "$T/about.json" "$T/binary" "t" "$T/n.txt" > "$T/out" 2>&1; then
    fail "passed with an empty license text"
  fi
  fake_about_json
  echo nothing > "$T/binary"
  if python3 -I "$REPO_ROOT/browser/release/crate_notices.py" "$T/about.json" "$T/binary" "t" "$T/n.txt" > "$T/out" 2>&1; then
    fail "passed with a binary naming no crate"
  fi
}

test_crate_notices_runs_only_the_pinned_cargo_about() {
  fake_repo browser/release/crate-notices.sh browser/release/config.sh
  mkdir -p "$T/repo/vendor/agent-browser" "$T/bin"
  echo binary > "$T/repo/vendor/agent-browser/agent-browser"
  echo pegboard > "$T/pegboard"
  printf '#!/bin/sh\necho ran >> "%s/ran"\necho "cargo-about 0.9.2"\n' "$T" > "$T/bin/cargo-about"
  chmod +x "$T/bin/cargo-about"
  if CARGO_ABOUT="$T/bin/cargo-about" "$T/repo/browser/release/crate-notices.sh" "$T/out-dir" "$T/pegboard" > "$T/out" 2>&1; then
    fail "ran an unpinned cargo-about"
  fi
  grep -q "not the pinned cargo-about" "$T/out" || fail "$(cat "$T/out")"
  [ ! -e "$T/ran" ] || fail "the unpinned binary ran"
  # The pin is the binary's SHA-256: with it, the same binary passes the check (and runs).
  sed -i '' "s/^CARGO_ABOUT_SHA256=.*/CARGO_ABOUT_SHA256=\"$(sha "$T/bin/cargo-about")\"/" "$T/repo/browser/release/config.sh"
  CARGO_ABOUT="$T/bin/cargo-about" "$T/repo/browser/release/crate-notices.sh" "$T/out-dir" "$T/pegboard" > "$T/out" 2>&1 || true
  [ -e "$T/ran" ] || fail "the pinned binary did not run: $(cat "$T/out")"
  ! grep -q "not the pinned" "$T/out" || fail "$(cat "$T/out")"
}

# ---- browser/release/config.sh ----

test_config_has_the_release_settings() {
  # shellcheck source=../release/config.sh
  . "$REPO_ROOT/browser/release/config.sh"
  [ "$NOTARY_PROFILE" = pegboard-notary ] && [ "$CANARY_CHANNEL" = canary ] &&
    [ "$CHECK_INTERVAL" = 86400 ] && [ "$APPCAST_FILE" = appcast.xml ] &&
    [ "$APPCAST_KEEP" = 20 ] && [ "$PAGES_WAIT_SECS" = 600 ] && [ "$MAX_BUILD_JOBS" = 8 ] ||
    fail "config.sh values"
}

# ---- browser/scripts/release.sh ----

# The secret parts of the fake signing identity: none may reach any output.
FAKE_ID_NAME="Test Person Secretname"
FAKE_TEAM="QQ9TEAM9QQ"
FAKE_SHA1_A="1111111111111111111111111111111111111111"
FAKE_SHA1_B="ABCDEF2222222222222222222222222222222222"
FAKE_PUBKEY="pZ0QnK3Hb0n7kq5e3S8Xz2yQwP4c6Vt1uR9sLmNoAbc="
# The rehearsal feed's own update key (keychain account pegboard-rehearsal).
FAKE_REHEARSAL_PUBKEY="rH3QnK3Hb0n7kq5e3S8Xz2yQwP4c6Vt1uR9sLmNoXyz="

# The identities the fake security lists, one SHA-1 per argument (each a Developer ID
# Application of the fake person), plus an Apple Development one that never counts.
fake_identities() {
  local i=1 sha
  {
    printf '  %d) %s "Apple Development: %s (%s)"\n' "$i" 3333333333333333333333333333333333333333 \
      "$FAKE_ID_NAME" "$FAKE_TEAM"
    for sha in "$@"; do
      i=$((i + 1))
      printf '  %d) %s "Developer ID Application: %s (%s)"\n' "$i" "$sha" "$FAKE_ID_NAME" "$FAKE_TEAM"
    done
    printf '     %d valid identities found\n' "$i"
  } > "$T/identities"
}

# A fake repository with release.sh and what it reads, fakes of security, codesign, xcrun, gh,
# sign_update and generate_keys, and a world in which every preflight check passes. Each fake
# logs its arguments to $T/<name>.log; the FAKE_* variables make one fail.
release_env() {
  fake_repo browser/scripts/release.sh browser/scripts/lib.sh browser/release/config.sh \
    scripts/fetch-sparkle.sh browser/scripts/appcast.py browser/scripts/upstream.py
  # upstream.py answers from the committed fixtures (no network).
  export PEGBOARD_UPSTREAM_FIXTURES="$SCRIPTS_DIR/fixtures/upstream"
  mkdir -p "$T/bin" "$T/repo/vendor/sparkle/bin" "$T/repo/vendor/sparkle/Sparkle.framework" \
    "$T/repo/vendor/agent-browser"
  fake_identities "$FAKE_SHA1_A"

  cat > "$T/bin/security" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/security.log"
[ "$1 $2 $3 $4" = "find-identity -v -p codesigning" ] || exit 2
cat "$T/identities"
SH
  cat > "$T/bin/codesign" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/codesign.log"
if [ -n "${FAKE_CODESIGN_FAIL:-}" ]; then
  echo "$FAKE_CODESIGN_FAIL: errSecInternalComponent" >&2
  exit 1
fi
SH
  cat > "$T/bin/xcrun" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/xcrun.log"
[ "$1 $2 $3 $4" = "notarytool history --keychain-profile pegboard-notary" ] || exit 2
[ -z "${FAKE_NOTARY_FAIL:-}" ] || { echo "No Keychain password item found for profile" >&2; exit 69; }
echo "No submission history."
SH
  cat > "$T/bin/gh" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/gh.log"
case "$*" in
  "auth status")
    [ -z "${FAKE_GH_AUTH_FAIL:-}" ] || { echo "You are not logged into any GitHub hosts." >&2; exit 1; }
    ;;
  "repo view --json nameWithOwner --jq .nameWithOwner") echo "Some-Owner/pegboard-browser" ;;
  "api repos/Some-Owner/pegboard-browser/pages")
    [ -f "$T/pages.json" ] || { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
    cat "$T/pages.json"
    ;;
  "api -H Accept: application/vnd.github.raw repos/Some-Owner/pegboard-browser/contents/appcast.xml?ref=gh-pages" | \
    "api -H Accept: application/vnd.github.raw repos/Some-Owner/pegboard-browser/contents/rehearsal/appcast.xml?ref=gh-pages")
    [ -z "${FAKE_GH_API_FAIL:-}" ] || { echo "gh: Server Error (HTTP 502)" >&2; exit 1; }
    f="$T/appcast.xml"
    case "$*" in *rehearsal/*) f="$T/rehearsal-appcast.xml" ;; esac
    [ -f "$f" ] || { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
    cat "$f"
    ;;
  "release list --repo Some-Owner/pegboard-browser --limit 1000 --json tagName --jq .[].tagName")
    [ -z "${FAKE_GH_RELEASE_LIST_FAIL:-}" ] || { echo "gh: Server Error (HTTP 502)" >&2; exit 1; }
    cat "$T/release-tags" 2> /dev/null || true
    ;;
  *) echo "fake gh: unexpected: $*" >&2; exit 2 ;;
esac
SH
  cat > "$T/repo/vendor/sparkle/bin/sign_update" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/sign_update.log"
[ -z "${FAKE_SIGN_UPDATE_FAIL:-}" ] || exit 1
if [ "$1 $2" = "--account pegboard-rehearsal" ]; then
  [ -z "${FAKE_NO_REHEARSAL_KEY:-}" ] || { echo "no key for account pegboard-rehearsal" >&2; exit 1; }
  shift 2
fi
[ "$1" = -p ] && [ -f "$2" ] || exit 2
echo "c2lnbmF0dXJlLW9mLXRoZS1wcm9iZQ=="
SH
  cat > "$T/repo/vendor/sparkle/bin/generate_keys" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/generate_keys.log"
case "$*" in
  -p) echo "$FAKE_PUBKEY" ;;
  "--account pegboard-rehearsal -p")
    [ -z "${FAKE_NO_REHEARSAL_KEY:-}" ] || { echo "no key for account pegboard-rehearsal" >&2; exit 1; }
    echo "$FAKE_REHEARSAL_PUBKEY"
    ;;
  *) exit 2 ;;
esac
SH
  mkdir -p "$T/repo/browser/webui"
  cat > "$T/bin/pnpm" << 'SH'
#!/usr/bin/env bash
echo "$(basename "$PWD") $*" >> "$T/pnpm.log"
[ "$1" != "${FAKE_PNPM_FAIL:-}" ] || exit 1
SH
  chmod +x "$T/bin/"* "$T/repo/vendor/sparkle/bin/"*
  export PATH="$T/bin:$PATH" FAKE_PUBKEY FAKE_REHEARSAL_PUBKEY

  echo "$FAKE_PUBKEY" > "$T/repo/browser/release/sparkle-public-ed-key"
  echo "$FAKE_REHEARSAL_PUBKEY" > "$T/repo/browser/release/sparkle-public-ed-key.rehearsal"
  printf '%064d\n' 7 > "$T/repo/vendor/sparkle.lock"
  sed -n 's/^SPARKLE_VERSION="\(.*\)"$/\1/p' "$T/repo/scripts/fetch-sparkle.sh" > "$T/repo/vendor/sparkle/VERSION"
  echo binary > "$T/repo/vendor/agent-browser/agent-browser"
  {
    printf '%064d  agent-browser-0.42.0.tgz\n' 5
    printf '%s  bin/agent-browser-darwin-arm64\n' "$(sha "$T/repo/vendor/agent-browser/agent-browser")"
  } > "$T/repo/vendor/agent-browser.lock"
  cat > "$T/pages.json" << 'JSON'
{"url": "https://api.github.com/repos/Some-Owner/pegboard-browser/pages", "status": "built",
 "cname": null, "html_url": "https://some-owner.github.io/pegboard-browser/",
 "build_type": "legacy", "source": {"branch": "gh-pages", "path": "/"}, "https_enforced": true}
JSON
  unset PEGBOARD_SIGN_IDENTITY PEGBOARD_RELEASE_FROM PEGBOARD_BUILD_JOBS PEGBOARD_SRC FEED_KIND
}

# An appcast with one item per build number given.
fake_appcast() {
  local n
  {
    echo '<?xml version="1.0" encoding="utf-8"?>'
    echo '<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle" xmlns:pegboard="https://pegboard.invalid/appcast">'
    echo '<channel><title>Pegboard</title>'
    for n in "$@"; do
      echo "<item><title>156.0.8078.109-pb.$n</title><pegboard:n>$n</pegboard:n><sparkle:version>8078.109.$n</sparkle:version></item>"
    done
    echo '</channel></rss>'
    echo '<!-- sparkle-signatures:'
    echo 'edSignature: c2ln'
    echo 'length: 1'
    echo '-->'
  } > "$T/appcast.xml"
}

# Sources release.sh (its main does not run) so a test can call its functions or replace its
# stages; the stages then only log their names to $T/stages.log.
source_release_with_fake_stages() {
  # shellcheck source=release.sh
  . "$T/repo/browser/scripts/release.sh"
  local s
  for s in preflight build package notarize dmg publish promote; do
    eval "stage_$s() { echo $s >> \"\$T/stages.log\"; }"
  done
}

# Runs release.sh's main in a subshell with errexit on: never inside `if`, `||` or `&&`, where
# bash turns errexit off for everything the subshell runs, so a failing stage would go on.
# Output in $T/out, exit code in MAIN_RC.
run_main() {
  set +e
  (
    set -e
    main "$@"
  ) > "$T/out" 2>&1
  MAIN_RC=$?
  set -e
}

test_release_preflight_passes_with_everything_in_place() {
  release_env
  "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  grep -q "preflight: PASS" "$T/out" || fail "no PASS: $(cat "$T/out")"
  grep -q "next N: 1" "$T/out" || fail "no appcast yet should say the next N is 1: $(cat "$T/out")"
  grep -q -- "--timestamp -o runtime -s $FAKE_SHA1_A" "$T/codesign.log" ||
    fail "codesign not called with the identity's SHA-1: $(cat "$T/codesign.log")"
  grep -q -- "^-p " "$T/sign_update.log" || fail "sign_update not used"
}

test_release_two_identities_need_PEGBOARD_SIGN_IDENTITY() {
  release_env
  source_release_with_fake_stages
  fake_identities "$FAKE_SHA1_A" "$FAKE_SHA1_B"
  if (sign_identity) > "$T/out" 2>&1; then
    fail "picked one of two identities: $(cat "$T/out")"
  fi
  grep -q PEGBOARD_SIGN_IDENTITY "$T/out" || fail "does not say what to set: $(cat "$T/out")"
  [ "$(PEGBOARD_SIGN_IDENTITY="$FAKE_SHA1_B" sign_identity)" = "$FAKE_SHA1_B" ] ||
    fail "PEGBOARD_SIGN_IDENTITY was not used"
  # Lower case is the same SHA-1.
  [ "$(PEGBOARD_SIGN_IDENTITY="$(echo "$FAKE_SHA1_B" | tr '[:upper:]' '[:lower:]')" sign_identity)" = "$FAKE_SHA1_B" ] ||
    fail "PEGBOARD_SIGN_IDENTITY was not used"
  # Only a valid Developer ID Application identity of the keychain.
  if (PEGBOARD_SIGN_IDENTITY=3333333333333333333333333333333333333333 sign_identity) > "$T/out" 2>&1; then
    fail "took an Apple Development identity"
  fi
  if (PEGBOARD_SIGN_IDENTITY="Developer ID Application" sign_identity) > "$T/out" 2>&1; then
    fail "took a name instead of a SHA-1"
  fi
  # The full preflight says so too, and fails.
  if "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1; then
    fail "preflight passed with two identities"
  fi
  grep -q PEGBOARD_SIGN_IDENTITY "$T/out" || fail "$(cat "$T/out")"
  PEGBOARD_SIGN_IDENTITY="$FAKE_SHA1_B" "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 ||
    fail "$(cat "$T/out")"
  # One identity is taken; none fails.
  fake_identities "$FAKE_SHA1_A"
  [ "$(sign_identity)" = "$FAKE_SHA1_A" ] || fail "the one identity was not taken"
  fake_identities
  if (sign_identity) > "$T/out" 2>&1; then
    fail "passed without a Developer ID Application identity"
  fi
}

test_release_identity_name_is_never_printed() {
  release_env
  local out
  "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  # A failing codesign that names the identity, and two identities.
  FAKE_CODESIGN_FAIL="error: Developer ID Application: $FAKE_ID_NAME ($FAKE_TEAM)" \
    "$T/repo/browser/scripts/release.sh" preflight >> "$T/out" 2>&1 && fail "passed with a failing codesign"
  fake_identities "$FAKE_SHA1_A" "$FAKE_SHA1_B"
  "$T/repo/browser/scripts/release.sh" preflight >> "$T/out" 2>&1 && fail "passed with two identities"
  PEGBOARD_SIGN_IDENTITY="$FAKE_SHA1_B" "$T/repo/browser/scripts/release.sh" preflight >> "$T/out" 2>&1 ||
    fail "$(cat "$T/out")"
  out="$(cat "$T/out")"
  grep -q "codesign" <<< "$out" || fail "the codesign failure was not reported: $out"
  for secret in Secretname "Test Person" "$FAKE_TEAM"; do
    if grep -q "$secret" "$T/out"; then
      fail "printed '$secret': $(grep "$secret" "$T/out")"
    fi
    if grep -rq "$secret" "$T/repo/target" 2> /dev/null; then
      fail "wrote '$secret' under target/"
    fi
  done
}

# The committed files of the React page are what its sources build, with the locked packages.
test_release_preflight_builds_the_react_page_again() {
  release_env
  "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  [ "$(tr '\n' ',' < "$T/pnpm.log")" = "webui install --frozen-lockfile,webui check," ] || fail "$(cat "$T/pnpm.log")"
  for bad in install check; do
    FAKE_PNPM_FAIL="$bad" "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 && fail "passed: $bad"
    grep -q "FAIL .*browser/webui.*pnpm check" "$T/out" || fail "$(cat "$T/out")"
  done
  return 0
}

test_release_preflight_says_what_to_do_for_each_problem() {
  release_env
  rm "$T/repo/browser/release/sparkle-public-ed-key" "$T/pages.json"
  : > "$T/repo/vendor/sparkle.lock"
  echo other > "$T/repo/vendor/agent-browser/agent-browser"
  if FAKE_NOTARY_FAIL=1 FAKE_SIGN_UPDATE_FAIL=1 "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1; then
    fail "passed"
  fi
  local want
  for want in "notarytool store-credentials pegboard-notary" "generate_keys" "sparkle-public-ed-key" \
    "Pages" "fetch-sparkle.sh" "fetch-agent-browser.sh --locked"; do
    grep -q -- "$want" "$T/out" || fail "nothing about '$want': $(cat "$T/out")"
  done
  [ "$(grep -c '^FAIL' "$T/out")" -ge 5 ] || fail "not one line per problem: $(cat "$T/out")"
  # A public key that differs from the keychain's.
  release_env
  echo "AAAAQnK3Hb0n7kq5e3S8Xz2yQwP4c6Vt1uR9sLmNoAbc=" > "$T/repo/browser/release/sparkle-public-ed-key"
  "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 && fail "passed with another public key"
  grep -q "sparkle-public-ed-key" "$T/out" || fail "$(cat "$T/out")"
  # Pages without enforced HTTPS, from another branch, or on a custom domain.
  release_env
  sed -i '' 's/"https_enforced": true/"https_enforced": false/' "$T/pages.json"
  "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 && fail "passed without enforced HTTPS"
  grep -q "Enforce HTTPS" "$T/out" || fail "$(cat "$T/out")"
  release_env
  sed -i '' 's/"branch": "gh-pages"/"branch": "main"/' "$T/pages.json"
  "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 && fail "passed with Pages from main"
  release_env
  sed -i '' 's|"html_url": "https://some-owner.github.io/pegboard-browser/"|"html_url": "https://pages.example.com/"|' "$T/pages.json"
  "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 && fail "passed with a custom domain"
  # gh not logged in.
  release_env
  FAKE_GH_AUTH_FAIL=1 "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 && fail "passed without gh login"
  grep -q "gh auth login" "$T/out" || fail "$(cat "$T/out")"
  true
}

test_release_feed_url_and_slug() {
  release_env
  source_release_with_fake_stages
  [ "$(repo_slug)" = "Some-Owner/pegboard-browser" ] || fail "repo_slug: $(repo_slug)"
  [ "$(feed_url)" = "https://some-owner.github.io/pegboard-browser/appcast.xml" ] ||
    fail "feed_url: $(feed_url)"
}

test_release_n_must_grow() {
  release_env
  source_release_with_fake_stages
  [ "$(appcast_max_n Some-Owner/pegboard-browser)" = 0 ] || fail "no appcast is not 0"
  fake_appcast 1 3 2
  [ "$(appcast_max_n Some-Owner/pegboard-browser)" = 3 ] || fail "max of 1 3 2"
  local n
  for n in 1 3; do
    if "$T/repo/browser/scripts/release.sh" preflight "$n" > "$T/out" 2>&1; then
      fail "N=$n passed with N=3 in the appcast"
    fi
    grep -q "N=$n is not above" "$T/out" || fail "$(cat "$T/out")"
  done
  "$T/repo/browser/scripts/release.sh" preflight 4 > "$T/out" 2>&1 || fail "N=4: $(cat "$T/out")"
  # N is a positive integer.
  for n in 0 04 3a -1 ""; do
    if "$T/repo/browser/scripts/release.sh" preflight "$n" > "$T/out" 2>&1; then
      fail "N='$n' passed"
    fi
  done
  # A failed fetch is not an empty appcast.
  if FAKE_GH_API_FAIL=1 "$T/repo/browser/scripts/release.sh" preflight 4 > "$T/out" 2>&1; then
    fail "passed when the appcast could not be read"
  fi
  # Nor is an appcast with an item that has no build number, or a strange one.
  fake_appcast 1 x
  if (appcast_max_n Some-Owner/pegboard-browser) > "$T/out" 2>&1; then
    fail "read a strange build number: $(cat "$T/out")"
  fi
  fake_appcast 1
  sed -i '' 's|<pegboard:n>1</pegboard:n>||' "$T/appcast.xml"
  if (appcast_max_n Some-Owner/pegboard-browser) > "$T/out" 2>&1; then
    fail "read an item without a build number"
  fi
}

test_release_build_jobs_above_8_are_refused() {
  release_env
  local jobs
  for jobs in 9 12 abc 0; do
    for args in "preflight" "canary 4" "stable 4"; do
      # shellcheck disable=SC2086
      if PEGBOARD_SRC="$T" PEGBOARD_BUILD_JOBS="$jobs" "$T/repo/browser/scripts/release.sh" $args > "$T/out" 2>&1; then
        fail "PEGBOARD_BUILD_JOBS=$jobs passed for $args"
      fi
      grep -q PEGBOARD_BUILD_JOBS "$T/out" || fail "$(cat "$T/out")"
    done
  done
  [ ! -e "$T/gh.log" ] && [ ! -e "$T/codesign.log" ] || fail "ran checks before refusing"
  [ ! -e "$T/repo/target" ] || fail "made a work directory before refusing"
  PEGBOARD_BUILD_JOBS=8 "$T/repo/browser/scripts/release.sh" preflight > "$T/out" 2>&1 || fail "8: $(cat "$T/out")"
}

test_release_stage_order_and_resume() {
  release_env
  source_release_with_fake_stages
  local stages="$T/repo/target/release-pegboard/4/stages"
  export PEGBOARD_SRC="$T"
  run_main canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ "$(tr '\n' ' ' < "$T/stages.log")" = "preflight build package notarize dmg publish " ] ||
    fail "order: $(cat "$T/stages.log")"
  for s in preflight build package notarize dmg publish; do
    [ -f "$stages/$s.done" ] || fail "no $s.done"
  done
  grep -q "publish" "$T/repo/target/release-pegboard/4/release.log" || fail "no release.log"
  # Resume from dmg: only dmg and publish run.
  rm "$T/stages.log"
  PEGBOARD_RELEASE_FROM=dmg run_main canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ "$(tr '\n' ' ' < "$T/stages.log")" = "dmg publish " ] || fail "resume: $(cat "$T/stages.log")"
  # ...but not when a stage before it never finished.
  rm "$T/stages.log" "$stages/notarize.done"
  PEGBOARD_RELEASE_FROM=dmg run_main canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "resumed from dmg without notarize.done"
  grep -q "notarize" "$T/out" || fail "does not name the missing stage: $(cat "$T/out")"
  [ ! -e "$T/stages.log" ] || fail "ran a stage: $(cat "$T/stages.log")"
  # A failing stage leaves no marker, and neither it nor the later stages count as done.
  # shellcheck disable=SC2329 # called by run_stages as "stage_$s"
  stage_package() {
    echo package >> "$T/stages.log"
    false
  }
  run_main canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "passed with a failing stage"
  [ "$(tr '\n' ' ' < "$T/stages.log")" = "preflight build package " ] || fail "after a failure: $(cat "$T/stages.log")"
  for s in package notarize dmg publish; do
    [ ! -e "$stages/$s.done" ] || fail "$s.done is left after package failed"
  done
  [ -f "$stages/build.done" ] || fail "build.done is gone"
  # Unknown stage, or one of the other channel.
  for from in sign promote; do
    PEGBOARD_RELEASE_FROM="$from" run_main canary 4
    [ "$MAIN_RC" -ne 0 ] || fail "PEGBOARD_RELEASE_FROM=$from passed for canary"
  done
  # canary needs the Chromium tree.
  unset PEGBOARD_SRC
  run_main canary 5
  [ "$MAIN_RC" -ne 0 ] || fail "canary ran without PEGBOARD_SRC"
  grep -q PEGBOARD_SRC "$T/out" || fail "$(cat "$T/out")"
  # A bad channel or N.
  for args in "beta 4" "canary" "canary 4 5" "canary 0" "stable x"; do
    # shellcheck disable=SC2086
    PEGBOARD_SRC="$T" run_main $args
    [ "$MAIN_RC" -ne 0 ] || fail "'$args' passed"
  done
}

test_release_reads_dev_env_when_src_is_unset() {
  release_env
  source_release_with_fake_stages
  unset PEGBOARD_SRC
  mkdir -p "$T/repo/target" "$T/tree"
  echo "PEGBOARD_SRC=$T/tree" > "$T/repo/target/dev.env"
  PEGBOARD_RELEASE_TO=build run_main canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  # The environment wins over the file.
  echo "PEGBOARD_SRC=$T/nowhere" > "$T/repo/target/dev.env"
  PEGBOARD_SRC="$T/tree" PEGBOARD_RELEASE_TO=build run_main canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  PEGBOARD_RELEASE_TO=build run_main canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "used a tree that does not exist"
}

test_release_build_waits_for_no_one_holding_the_build_lock() {
  release_env
  # shellcheck source=release.sh
  . "$T/repo/browser/scripts/release.sh"
  mkdir -p "$T/repo/target/rebase"
  mkdir -p "$T/repo/target/rebase/build.lock"
  printf 'version=1\nstage=build-dev\npid=%s\n' "$$" > "$T/repo/target/rebase/build.lock/owner"
  PEGBOARD_SRC="$T"
  if (stage_build) > "$T/out" 2>&1; then fail "built while the lock was held"; fi
  grep -q "build.lock is held" "$T/out" || fail "$(cat "$T/out")"
  # Free: the release build holds it while it builds, and frees it after.
  rm -rf "$T/repo/target/rebase/build.lock"
  # shellcheck disable=SC2016
  printf '#!/usr/bin/env bash\ncat "%s/repo/target/rebase/build.lock/owner" > "%s/owner-seen"\nmkdir -p "$1/out/Release/Pegboard.app"\n' "$T" "$T" \
    > "$T/repo/browser/scripts/build.sh"
  chmod +x "$T/repo/browser/scripts/build.sh"
  PEGBOARD_SRC="$T/tree"
  (stage_build) > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  grep -q "^stage=release-build" "$T/owner-seen" || fail "built without the lock"
  [ ! -e "$T/repo/target/rebase/build.lock" ] || fail "the lock was left"
}

test_release_stable_only_runs_promote() {
  release_env
  source_release_with_fake_stages
  run_main stable 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ "$(tr '\n' ' ' < "$T/stages.log")" = "promote " ] || fail "stable ran: $(cat "$T/stages.log")"
  [ -f "$T/repo/target/release-pegboard/4/stages/promote.done" ] || fail "no promote.done"
  for from in dmg publish preflight; do
    PEGBOARD_RELEASE_FROM="$from" run_main stable 4
    [ "$MAIN_RC" -ne 0 ] || fail "PEGBOARD_RELEASE_FROM=$from passed for stable"
  done
}

test_release_to_stops_after_its_stage() {
  release_env
  source_release_with_fake_stages
  export PEGBOARD_SRC="$T"
  PEGBOARD_RELEASE_TO=dmg run_main canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ "$(tr '\n' ' ' < "$T/stages.log")" = "preflight build package notarize dmg " ] ||
    fail "ran: $(cat "$T/stages.log")"
  [ ! -e "$T/repo/target/release-pegboard/4/stages/publish.done" ] || fail "publish.done"
  # A stage before the first one, or not a stage, is refused before anything runs.
  rm "$T/stages.log"
  PEGBOARD_RELEASE_FROM=dmg PEGBOARD_RELEASE_TO=package run_main canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "TO before FROM passed"
  PEGBOARD_RELEASE_TO=sign run_main canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "TO=sign passed"
  [ ! -e "$T/stages.log" ] || fail "ran a stage: $(cat "$T/stages.log")"
}

test_release_rehearsal_has_its_own_feed_and_work_directory() {
  release_env
  source_release_with_fake_stages
  export PEGBOARD_SRC="$T"
  PEGBOARD_RELEASE_TO=preflight run_main canary 2 --feed rehearsal
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ -f "$T/repo/target/release-pegboard/rehearsal-2/stages/preflight.done" ] || fail "no rehearsal-2 work directory"
  [ ! -e "$T/repo/target/release-pegboard/2" ] || fail "used the production work directory"
  FEED_KIND=rehearsal
  [ "$(release_feed_url)" = "https://some-owner.github.io/pegboard-browser/rehearsal/appcast.xml" ] ||
    fail "rehearsal feed: $(release_feed_url)"
  FEED_KIND=production
  [ "$(release_feed_url)" = "https://some-owner.github.io/pegboard-browser/appcast.xml" ] ||
    fail "production feed: $(release_feed_url)"
  for args in "canary 2 --feed" "canary 2 --feed other" "stable 2 --feed rehearsal" "canary 2 rehearsal x"; do
    # shellcheck disable=SC2086
    run_main $args
    [ "$MAIN_RC" -ne 0 ] || fail "'$args' passed"
  done
}

# ---- publish and promote ----

PAGES_URL="https://some-owner.github.io/pegboard-browser"
DL_URL="https://github.com/Some-Owner/pegboard-browser/releases/download"

# The fake update keys: an EdDSA signature of the fake sign_update is the SHA-512 of the key's
# name and the bytes (64 bytes, base64), so a signature checks out only for the same bytes and
# the same key. The key is the keychain account's: Sparkle's default account holds update-key,
# --account pegboard-rehearsal rehearsal-key. FAKE_SIGN_KEY signs with another key;
# FAKE_SIGN_UPDATE_BAD_FEED signs feeds wrongly. A feed is signed as the real tool (2.10.1)
# does: with --disable-signing-warning its bytes stay and the signature block is appended;
# without it the XML is written again first (a standalone declaration and a warning comment).
write_fake_sign_update() {
  cat > "$T/repo/vendor/sparkle/bin/sign_update" << 'PY'
#!/usr/bin/env python3
import base64, hashlib, os, re, sys
T = os.environ["T"]
with open(os.path.join(T, "sign_update.log"), "a") as log:
    log.write(" ".join(sys.argv[1:]) + "\n")
if os.environ.get("FAKE_SIGN_UPDATE_FAIL"):
    sys.exit(1)
if any(a in ("-s", "-f", "--ed-key-file") or a.startswith("--ed-key-file") for a in sys.argv[1:]):
    sys.exit("fake sign_update: the key must come from the keychain")
args = sys.argv[1:]
account_key = "update-key"
if "--account" in args:
    i = args.index("--account")
    account = args[i + 1]
    del args[i:i + 2]
    if account != "pegboard-rehearsal":
        sys.exit(f"fake sign_update: no key for account {account}")
    account_key = "rehearsal-key"
def sig(data, key=None):
    key = key or os.environ.get("FAKE_SIGN_KEY", account_key)
    return base64.b64encode(hashlib.sha512(key.encode() + data).digest()).decode()
BLOCK = re.compile(rb"<!-- sparkle-signatures:\nedSignature: (\S+)\nlength: ([0-9]+)\n-->\n?\Z")
verify = "--verify" in args
plain = "--disable-signing-warning" in args
args = [a for a in args if a not in ("--verify", "--disable-signing-warning")]
if args and args[0] == "-p":
    print(sig(open(args[1], "rb").read()))
    sys.exit(0)
path = args[0]
data = open(path, "rb").read()
if path.endswith(".xml"):
    if verify:
        m = BLOCK.search(data)
        ok = m and int(m.group(2)) == m.start() and m.group(1).decode() == sig(data[:m.start()], account_key)
        sys.exit(0 if ok else 1)
    m = BLOCK.search(data)
    if m:
        data = data[:m.start()]
    if not plain:
        decl, rest = data.split(b"?>", 1)
        data = decl + b' standalone="yes"?><!-- sparkle-sign-warning:\nIMPORTANT: signed.\n-->' + rest.strip(b"\n")
    s = sig(data)
    if os.environ.get("FAKE_SIGN_UPDATE_BAD_FEED"):
        s = sig(data + b"x")
    open(path, "wb").write(data + b"<!-- sparkle-signatures:\nedSignature: " + s.encode() +
                           b"\nlength: " + str(len(data)).encode() + b"\n-->\n")
    print(f"<!-- Updated signature inside {path} -->")
    sys.exit(0)
if verify:
    sys.exit(0 if args[1] == sig(data, account_key) else 1)
sys.exit(2)
PY
  chmod +x "$T/repo/vendor/sparkle/bin/sign_update"
}

# A world for publish and promote: the fake repository is a git repository whose origin is a
# local bare repository with a gh-pages branch; fake gh (releases kept under $T/releases),
# curl (serves release assets and, as GitHub Pages, origin's gh-pages), xcrun stapler and
# spctl; and the work directory of canary N=4 with every stage up to dmg done and a real DMG.
publish_env() {
  release_env
  fake_repo browser/scripts/release_check.py browser/CHROMIUM_VERSION
  write_fake_sign_update
  export GIT_CONFIG_GLOBAL="$T/gitconfig" GIT_CONFIG_NOSYSTEM=1 GIT_AUTHOR_NAME=t \
    GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid
  : > "$T/gitconfig"
  printf 'target/\n' > "$T/repo/.gitignore"
  git init -q -b main "$T/repo"
  git -C "$T/repo" add -A
  git -C "$T/repo" commit -q -m repo
  git init -q --bare -b main "$T/origin.git"
  git -C "$T/repo" remote add origin "$T/origin.git"
  git -C "$T/repo" push -q origin main
  git init -q -b gh-pages "$T/site"
  echo '<!doctype html><title>Pegboard</title>' > "$T/site/index.html"
  git -C "$T/site" add -A
  git -C "$T/site" commit -q -m site
  git -C "$T/site" push -q "$T/origin.git" gh-pages

  cat > "$T/bin/gh" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/gh.log"
case "$1 $2" in
  "auth status") exit 0 ;;
  "repo view") echo "Some-Owner/pegboard-browser" ;;
  "release view")
    [ -d "$T/releases/$3" ] || { echo "release not found" >&2; exit 1; }
    echo "{\"tagName\": \"$3\"}"
    ;;
  "release create")
    tag="$3" file="$4"
    [ -z "${FAKE_GH_CREATE_FAIL:-}" ] || { echo "HTTP 422" >&2; exit 1; }
    mkdir -p "$T/releases/$tag" "$T/served/$tag"
    cp "$file" "$T/served/$tag/$(basename "$file")"
    [ -z "${FAKE_GH_CORRUPT_UPLOAD:-}" ] || echo x >> "$T/served/$tag/$(basename "$file")"
    shift 4
    echo "$*" > "$T/releases/$tag/flags"
    ;;
  "release edit") echo "${*:4}" > "$T/releases/$3/edit" ;;
  "release list") ls "$T/releases" 2> /dev/null || true ;;
  "api -H")
    path="${5#repos/Some-Owner/pegboard-browser/contents/}"
    git --git-dir="$T/origin.git" show "gh-pages:${path%%\?*}" 2> /dev/null ||
      { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
    ;;
  *) echo "fake gh: unexpected: $*" >&2; exit 2 ;;
esac
SH
  cat > "$T/bin/curl" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/curl.log"
case " $* " in *" --proto =https "*) ;; *) echo "fake curl: not https-only" >&2; exit 3 ;; esac
out="" url=""
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    -H | --proto | --proto-redir | --retry) shift 2 ;;
    -*) shift ;;
    *) url="$1"; shift ;;
  esac
done
case "$url" in
  "https://github.com/Some-Owner/pegboard-browser/releases/download/"*)
    rel="${url#https://github.com/Some-Owner/pegboard-browser/releases/download/}"
    [ -f "$T/served/$rel" ] || exit 22
    cp "$T/served/$rel" "$out"
    ;;
  "https://some-owner.github.io/pegboard-browser/"*)
    if [ -n "${FAKE_PAGES_FROZEN:-}" ]; then cp "$FAKE_PAGES_FROZEN" "$out"; exit 0; fi
    git --git-dir="$T/origin.git" show "gh-pages:${url#https://some-owner.github.io/pegboard-browser/}" > "$out" 2> /dev/null || exit 22
    ;;
  *) exit 6 ;;
esac
SH
  cat > "$T/bin/xcrun" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/xcrun.log"
case "$1 $2" in
  "stapler validate") [ -z "${FAKE_NOT_STAPLED:-}" ] ;;
  "notarytool history") echo "No submission history." ;;
  *) exit 2 ;;
esac
SH
  cat > "$T/bin/spctl" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/spctl.log"
echo "${!#}: accepted"
echo "source=${FAKE_SPCTL_SOURCE:-Notarized Developer ID}"
SH
  chmod +x "$T/bin/"*
  WORK4="$T/repo/target/release-pegboard/4"
  make_work 4
}

# make_work <N> [feed] [dir-name]: the work directory of build N with the stages up to dmg done
# and a DMG of a fake app whose Info.plist is a release one for <feed> (default the real feed).
make_work() {
  local n="$1" feed="${2:-$PAGES_URL/appcast.xml}" name="${3:-$1}" w app display key
  w="$T/repo/target/release-pegboard/$name"
  display="156.0.8078.109-pb.$n"
  app="$T/dmg-$name/Pegboard.app"
  mkdir -p "$w/stages" "$app/Contents/MacOS" "$app/Contents/Resources/Notices/Sparkle"
  for s in preflight build package notarize dmg; do : > "$w/stages/$s.done"; done
  fake_info_plist
  /usr/libexec/PlistBuddy -c "Add :LSMinimumSystemVersion string 13.0" "$T/Info.plist"
  key="$FAKE_PUBKEY"
  case "$feed" in */rehearsal/*) key="$FAKE_REHEARSAL_PUBKEY" ;; esac
  key="${MAKE_WORK_KEY:-$key}"
  plist_tool plist-write "$T/Info.plist" "8078.109.$n" "$display" "$feed" "$key"
  cp "$T/Info.plist" "$app/Contents/Info.plist"
  cp /usr/bin/true "$app/Contents/MacOS/Pegboard"
  echo license > "$app/Contents/Resources/Notices/Pegboard-LICENSE.txt"
  echo sparkle > "$app/Contents/Resources/Notices/Sparkle/LICENSE"
  ln -s /Applications "$T/dmg-$name/Applications"
  hdiutil create -quiet -volname Pegboard -format ULFO -srcfolder "$T/dmg-$name" "$w/Pegboard-$display.dmg"
  (cd "$w" && shasum -a 256 "Pegboard-$display.dmg" > "Pegboard-$display.dmg.sha256")
}

# The appcast on origin's gh-pages (empty when there is none).
origin_feed() {
  git --git-dir="$T/origin.git" show "gh-pages:${1:-appcast.xml}" 2> /dev/null || true
}

pages_head() {
  git --git-dir="$T/origin.git" rev-parse gh-pages
}

run_publish() {
  # shellcheck source=release.sh
  . "$T/repo/browser/scripts/release.sh"
  PAGES_WAIT_SECS=0
  PAGES_POLL_SECS=0
  PEGBOARD_RELEASE_FROM="${FROM:-publish}" run_main "$@"
}

feed_check() {
  local f="$T/check.xml"
  origin_feed "${2:-appcast.xml}" > "$f"
  python3 -I "$T/repo/browser/scripts/appcast.py" check --appcast "$f" \
    --feed-url "${1:-$PAGES_URL/appcast.xml}" --slug Some-Owner/pegboard-browser --signed
}

# No gh-pages worktree is left behind (pages_remove), and the last appcast is kept.
no_pages_worktree() {
  local w
  for w in "$T/repo/target/release-pegboard"/*/pages; do
    [ ! -e "$w" ] || fail "left $w"
  done
  [ "$(git -C "$T/repo" worktree list | grep -c .)" = 1 ] || fail "worktrees: $(git -C "$T/repo" worktree list)"
}

test_release_publish_uploads_then_pushes_a_signed_feed() {
  publish_env
  run_publish canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  local tag=v156.0.8078.109-pb.4 dmg="Pegboard-156.0.8078.109-pb.4.dmg"
  cmp -s "$T/served/$tag/$dmg" "$WORK4/$dmg" || fail "the uploaded asset is not the DMG"
  grep -q -- "--prerelease --title 156.0.8078.109-pb.4 --notes-file $WORK4/notes.md --target $(git -C "$T/repo" rev-parse HEAD)" \
    "$T/releases/$tag/flags" || fail "gh release create flags: $(cat "$T/releases/$tag/flags")"
  grep -q "$(awk '{print $1}' "$WORK4/$dmg.sha256")" "$WORK4/notes.md" || fail "no SHA-256 in the notes"
  grep -q "Sparkle/LICENSE" "$WORK4/notes.md" || fail "no notices in the notes"
  feed_check || fail "the pushed feed fails the check"
  origin_feed | grep -q "<sparkle:channel>canary</sparkle:channel>" || fail "not a canary item"
  origin_feed | grep -q "url=\"$DL_URL/$tag/$dmg\"" || fail "enclosure: $(origin_feed)"
  "$T/repo/vendor/sparkle/bin/sign_update" --verify <(true) x 2> /dev/null && fail "fake verify passes anything"
  origin_feed > "$T/pushed.xml"
  "$T/repo/vendor/sparkle/bin/sign_update" --verify "$T/pushed.xml" || fail "the feed's signature"
  [ "$(git --git-dir="$T/origin.git" log -1 --format=%s gh-pages)" = "appcast: 156.0.8078.109-pb.4 (canary)" ] ||
    fail "commit message"
  [ -f "$WORK4/stages/publish.done" ] || fail "no publish.done"
  no_pages_worktree
  cmp -s "$WORK4/appcast.last.xml" "$T/pushed.xml" || fail "appcast.last.xml is not the pushed feed"
  # The asset was downloaded again from its public URL, and the feed from Pages.
  grep -q "$DL_URL/$tag/$dmg" "$T/curl.log" || fail "curl: $(cat "$T/curl.log")"
  grep -q "$PAGES_URL/appcast.xml" "$T/curl.log" || fail "curl: $(cat "$T/curl.log")"
  # The update key only through sign_update from the keychain: no key file, no key argument.
  ! grep -Eq -- '(^| )(-s|-f|--ed-key-file|--account)( |$)' "$T/sign_update.log" || fail "a key argument"
  # The feed is signed without sign_update writing the XML again.
  grep -q -- "^--disable-signing-warning .*pages/appcast.xml$" "$T/sign_update.log" ||
    fail "sign_update without --disable-signing-warning: $(cat "$T/sign_update.log")"
  # Run again (resumed): no second release, no second commit, still passes.
  local head
  head="$(pages_head)"
  run_publish canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "again: $(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed again"
  [ "$(grep -c "^release create" "$T/gh.log")" = 1 ] || fail "created the release twice"
}

test_release_publish_stops_when_the_downloaded_asset_differs() {
  publish_env
  FAKE_GH_CORRUPT_UPLOAD=1 run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "passed with a different asset"
  grep -q "is not the DMG" "$T/out" || fail "$(cat "$T/out")"
  [ -z "$(origin_feed)" ] || fail "pushed a feed"
  [ ! -e "$WORK4/stages/publish.done" ] || fail "publish.done"
  # Run again: the release is there with the wrong bytes; still nothing is pushed.
  run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "passed the second time"
  [ -z "$(origin_feed)" ] || fail "pushed a feed"
}

test_release_publish_does_not_push_a_feed_that_fails_check() {
  publish_env
  local head
  head="$(pages_head)"
  # A feed whose signature does not verify: nothing uploaded, nothing pushed.
  FAKE_SIGN_UPDATE_BAD_FEED=1 run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "passed with a bad feed signature"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
  ! grep -q "^release create" "$T/gh.log" 2> /dev/null || fail "uploaded before the feed was checked"
  no_pages_worktree # a failed publish leaves none either
  [ -f "$WORK4/appcast.last.xml" ] || fail "the failed feed was not kept"
  # The app in the DMG is a rehearsal build: refused before anything.
  rm -rf "$WORK4" "$T/dmg-4"
  make_work 4 "$PAGES_URL/rehearsal/appcast.xml"
  run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "published a rehearsal app to the real feed"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
  ! grep -q "^release create" "$T/gh.log" 2> /dev/null || fail "uploaded a rehearsal app"
  # A DMG that is not the one the dmg stage recorded, one that is not stapled or notarized.
  rm -rf "$WORK4" "$T/dmg-4"
  make_work 4
  echo x >> "$WORK4/Pegboard-156.0.8078.109-pb.4.dmg"
  run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "published a DMG that is not the recorded one"
  grep -q "sha256" "$T/out" || fail "$(cat "$T/out")"
  rm -rf "$WORK4" "$T/dmg-4"
  make_work 4
  FAKE_NOT_STAPLED=1 run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "published an unstapled DMG"
  FAKE_SPCTL_SOURCE="Unnotarized Developer ID" run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "published an unnotarized DMG"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
  ! grep -q "^release create" "$T/gh.log" 2> /dev/null || fail "uploaded"
}

test_release_publish_refuses_a_downgrade_or_a_repeated_n() {
  publish_env
  # N=5 out first; then N=4 (a lower version) and N=5 again (another DMG) are refused.
  make_work 5
  run_publish canary 5
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  local head
  head="$(pages_head)"
  run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "published N=4 after N=5"
  grep -q "N=4 is not above" "$T/out" || fail "$(cat "$T/out")"
  # Another DMG for N=5 (other bytes): the item is already there with another signature.
  rm -rf "$T/repo/target/release-pegboard/5" "$T/dmg-5"
  make_work 5
  run_publish canary 5
  [ "$MAIN_RC" -ne 0 ] || fail "published another DMG as N=5"
  grep -q "different item N=5" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
  [ "$(grep -c "^release create" "$T/gh.log")" = 1 ] || fail "created another release"
}

# replace_origin_feed <command...>: runs the command on a copy of origin's appcast (its path is
# the last argument) and pushes the result to origin's gh-pages, as someone else would.
replace_origin_feed() {
  rm -rf "$T/other"
  git clone -q -b gh-pages "$T/origin.git" "$T/other"
  "$@" "$T/other/appcast.xml"
  git -C "$T/other" commit -q -am "someone else"
  git -C "$T/other" push -q origin gh-pages
}

test_release_publish_refuses_a_feed_it_cannot_vouch_for() {
  publish_env
  make_work 3
  run_publish canary 3
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  # The appcast on gh-pages is signed by another key: publish does not build on it.
  FAKE_SIGN_KEY=other-key replace_origin_feed "$T/repo/vendor/sparkle/bin/sign_update"
  local head
  head="$(pages_head)"
  run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "built on a feed signed by another key"
  grep -q "not signed by the update key" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
  ! grep -q "^release create.*pb.4" "$T/gh.log" || fail "uploaded"
  # Signed by the right key but with an item that breaks the rules (an http:// enclosure).
  # shellcheck disable=SC2329 # run by replace_origin_feed
  http_item() {
    sed -i '' 's|url="https://github.com|url="http://github.com|' "$1"
    "$T/repo/vendor/sparkle/bin/sign_update" --disable-signing-warning "$1" > /dev/null
  }
  replace_origin_feed http_item
  head="$(pages_head)"
  run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "built on a feed with an http item"
  grep -q "breaks the appcast rules" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
}

test_release_publish_resigns_after_any_change() {
  publish_env
  make_work 3
  run_publish canary 3
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  run_publish canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  origin_feed > "$T/pushed.xml"
  [ "$(grep -c "sparkle-signatures" "$T/pushed.xml")" = 1 ] || fail "not one signature block"
  "$T/repo/vendor/sparkle/bin/sign_update" --verify "$T/pushed.xml" || fail "the signature is stale"
  feed_check || fail "check"
  # The last thing done to the feed before the push is sign_update (then only its --verify).
  tail -2 "$T/sign_update.log" | head -1 | grep -q "pages/appcast.xml$" || fail "$(cat "$T/sign_update.log")"
  [ "$(python3 -I "$T/repo/browser/scripts/appcast.py" max-n --appcast "$T/pushed.xml")" = 4 ] || fail "max-n"
}

test_release_publish_dry_run_changes_nothing_on_github() {
  publish_env
  local head
  head="$(pages_head)"
  run_publish canary 4 --dry-run
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  grep -q "dry-run: would run: gh release create v156.0.8078.109-pb.4" "$T/out" || fail "$(cat "$T/out")"
  grep -q "dry-run: would run: git .* push" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
  ! grep -q "^release create" "$T/gh.log" || fail "created a release"
  [ ! -e "$WORK4/stages/publish.done" ] || fail "a dry run marked publish done"
  # The appcast it would push is signed and checked, kept in the work directory.
  no_pages_worktree
  python3 -I "$T/repo/browser/scripts/appcast.py" check --appcast "$WORK4/appcast.last.xml" \
    --feed-url "$PAGES_URL/appcast.xml" --slug Some-Owner/pegboard-browser --signed || fail "local feed"
  # Only publish (or promote) runs dry.
  PEGBOARD_SRC="$T" FROM=dmg run_publish canary 4 --dry-run
  [ "$MAIN_RC" -ne 0 ] || fail "dry-run from dmg passed"
  FROM=promote run_publish stable 4 --dry-run
  [ "$MAIN_RC" -ne 0 ] || fail "promote of a missing item passed"
}

test_release_publish_rehearsal_goes_to_its_own_feed_and_release() {
  publish_env
  make_work 2 "$PAGES_URL/rehearsal/appcast.xml" rehearsal-2
  run_publish canary 2 --feed rehearsal
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ -d "$T/releases/rehearsal-v156.0.8078.109-pb.2" ] || fail "release tag: $(ls "$T/releases")"
  grep -q -- "--title rehearsal 156.0.8078.109-pb.2" "$T/releases/rehearsal-v156.0.8078.109-pb.2/flags" || fail "title"
  [ -z "$(origin_feed)" ] || fail "wrote the real feed"
  feed_check "$PAGES_URL/rehearsal/appcast.xml" rehearsal/appcast.xml || fail "rehearsal feed"
  # A production build does not go into the rehearsal feed.
  make_work 3 "$PAGES_URL/appcast.xml" rehearsal-3
  run_publish canary 3 --feed rehearsal
  [ "$MAIN_RC" -ne 0 ] || fail "a production app went to the rehearsal feed"
  # A rehearsal work directory is never published to the real feed, whatever its app says.
  WORK="$T/repo/target/release-pegboard/rehearsal-3" N=3 FEED_KIND=production DRY_RUN=0
  (stage_publish) > "$T/out" 2>&1 && fail "published a rehearsal work directory to the real feed"
  grep -q "rehearsal build is never published" "$T/out" || fail "$(cat "$T/out")"
}

# A rehearsal is signed with its own update key (keychain account pegboard-rehearsal) only: its
# feed and its DMG do not verify with the real key, and its app trusts only the rehearsal key.
test_release_rehearsal_uses_its_own_update_key() {
  publish_env
  local su="$T/repo/vendor/sparkle/bin/sign_update" sig w="$T/repo/target/release-pegboard/rehearsal-2"
  make_work 2 "$PAGES_URL/rehearsal/appcast.xml" rehearsal-2
  : > "$T/sign_update.log"
  run_publish canary 2 --feed rehearsal
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  grep -q . "$T/sign_update.log" || fail "sign_update not used"
  ! grep -v -- "^--account pegboard-rehearsal " "$T/sign_update.log" | grep -q . ||
    fail "sign_update without the rehearsal key: $(cat "$T/sign_update.log")"
  origin_feed rehearsal/appcast.xml > "$T/r.xml"
  "$su" --account pegboard-rehearsal --verify "$T/r.xml" || fail "the rehearsal feed's signature"
  ! "$su" --verify "$T/r.xml" || fail "the rehearsal feed verifies with the real key"
  sig="$(python3 -I "$T/repo/browser/scripts/appcast.py" item --appcast "$T/r.xml" --n 2 | json_get signature)"
  "$su" --account pegboard-rehearsal --verify "$w/Pegboard-156.0.8078.109-pb.2.dmg" "$sig" ||
    fail "the rehearsal DMG's signature"
  ! "$su" --verify "$w/Pegboard-156.0.8078.109-pb.2.dmg" "$sig" || fail "the rehearsal DMG verifies with the real key"
  # A rehearsal app that trusts the real key is not published to the rehearsal feed.
  MAKE_WORK_KEY="$FAKE_PUBKEY" make_work 3 "$PAGES_URL/rehearsal/appcast.xml" rehearsal-3
  run_publish canary 3 --feed rehearsal
  [ "$MAIN_RC" -ne 0 ] || fail "published a rehearsal app with the real key"
  ! grep -q "^release create rehearsal-v156.0.8078.109-pb.3" "$T/gh.log" || fail "uploaded it"
}

test_release_rehearsal_key_in_preflight() {
  release_env
  local r="$T/repo/browser/scripts/release.sh"
  "$r" preflight --feed rehearsal > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  grep -q "^--account pegboard-rehearsal -p$" "$T/generate_keys.log" || fail "$(cat "$T/generate_keys.log")"
  grep -q "^--account pegboard-rehearsal -p " "$T/sign_update.log" || fail "$(cat "$T/sign_update.log")"
  # No rehearsal key in the keychain: fails with the command a person runs (preflight makes none).
  FAKE_NO_REHEARSAL_KEY=1 "$r" preflight --feed rehearsal > "$T/out" 2>&1 && fail "passed without the rehearsal key"
  grep -q "generate_keys --account pegboard-rehearsal once" "$T/out" || fail "$(cat "$T/out")"
  ! grep -qx -- "--account pegboard-rehearsal" "$T/generate_keys.log" || fail "generate_keys made a key"
  # The real feed's preflight does not need it.
  FAKE_NO_REHEARSAL_KEY=1 "$r" preflight > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  # Its public half must be committed, and must not be the real key.
  rm "$T/repo/browser/release/sparkle-public-ed-key.rehearsal"
  "$r" preflight --feed rehearsal > "$T/out" 2>&1 && fail "passed without the rehearsal public key"
  grep -q "sparkle-public-ed-key.rehearsal is missing" "$T/out" || fail "$(cat "$T/out")"
  echo "$FAKE_PUBKEY" > "$T/repo/browser/release/sparkle-public-ed-key.rehearsal"
  FAKE_REHEARSAL_PUBKEY="$FAKE_PUBKEY" "$r" preflight --feed rehearsal > "$T/out" 2>&1 &&
    fail "passed with the real key as the rehearsal key"
  grep -q "is the real update key" "$T/out" || fail "$(cat "$T/out")"
}

test_release_plist_key_follows_the_feed_kind() {
  release_env
  fake_repo browser/scripts/release_check.py browser/CHROMIUM_VERSION
  source_release_with_fake_stages
  mkdir -p "$T/app/Contents"
  fake_info_plist
  cp "$T/Info.plist" "$T/app/Contents/Info.plist"
  N=3 BUNDLE_VERSION=8078.109.3 DISPLAY_VERSION=156.0.8078.109-pb.3
  FEED_KIND=rehearsal write_info_plist "$T/app" "$PAGES_URL/rehearsal/appcast.xml" > /dev/null
  [ "$(/usr/libexec/PlistBuddy -c "Print :SUPublicEDKey" "$T/app/Contents/Info.plist")" = "$FAKE_REHEARSAL_PUBKEY" ] ||
    fail "a rehearsal app without the rehearsal key"
  (FEED_KIND=rehearsal check_info_plist "$T/app" "$PAGES_URL/rehearsal/appcast.xml") > /dev/null 2>&1 ||
    fail "the rehearsal plist fails its check"
  (FEED_KIND=production check_info_plist "$T/app" "$PAGES_URL/rehearsal/appcast.xml") > /dev/null 2>&1 &&
    fail "the rehearsal key passes as the real one"
  cp "$T/Info.plist" "$T/app/Contents/Info.plist"
  FEED_KIND=production write_info_plist "$T/app" "$PAGES_URL/appcast.xml" > /dev/null
  [ "$(/usr/libexec/PlistBuddy -c "Print :SUPublicEDKey" "$T/app/Contents/Info.plist")" = "$FAKE_PUBKEY" ] ||
    fail "a real app without the real key"
  FEED_KIND=production
}

# A rehearsal whose committed public key is the real one is refused by every stage that uses the
# key, not only preflight (PEGBOARD_RELEASE_FROM skips preflight).
test_release_rehearsal_key_equal_to_the_real_one_is_refused_by_the_stages() {
  publish_env
  cp "$T/repo/browser/release/sparkle-public-ed-key" "$T/repo/browser/release/sparkle-public-ed-key.rehearsal"
  MAKE_WORK_KEY="$FAKE_PUBKEY" make_work 2 "$PAGES_URL/rehearsal/appcast.xml" rehearsal-2
  run_publish canary 2 --feed rehearsal
  [ "$MAIN_RC" -ne 0 ] || fail "published a rehearsal with the real key"
  grep -q "rehearsal public key is the real update key" "$T/out" || fail "$(cat "$T/out")"
  ! grep -q "^release create" "$T/gh.log" 2> /dev/null || fail "uploaded"
  mkdir -p "$T/app/Contents"
  fake_info_plist
  cp "$T/Info.plist" "$T/app/Contents/Info.plist"
  N=2 BUNDLE_VERSION=8078.109.2 DISPLAY_VERSION=156.0.8078.109-pb.2
  (FEED_KIND=rehearsal write_info_plist "$T/app" "$PAGES_URL/rehearsal/appcast.xml") > "$T/out" 2>&1 &&
    fail "wrote a rehearsal plist with the real key"
  (FEED_KIND=rehearsal check_info_plist "$T/app" "$PAGES_URL/rehearsal/appcast.xml") > "$T/out" 2>&1 &&
    fail "checked a rehearsal plist against the real key"
  # The real feed is not affected.
  (FEED_KIND=production update_public_key) > /dev/null || fail "the real key"
  FEED_KIND=production
}

# GitHub has releases of the feed but the feed is gone: refused unless --new-feed, and N must
# also be above every release's N.
test_release_preflight_n_counts_the_releases() {
  release_env
  local r="$T/repo/browser/scripts/release.sh"
  printf '%s\n' v156.0.8078.109-pb.5 rehearsal-v156.0.8078.109-pb.9 v1.0 > "$T/release-tags"
  "$r" preflight 6 > "$T/out" 2>&1 && fail "passed with releases and no feed"
  grep -q -- "--new-feed" "$T/out" || fail "$(cat "$T/out")"
  "$r" preflight 6 --new-feed > "$T/out" 2>&1 || fail "--new-feed: $(cat "$T/out")"
  "$r" preflight 5 --new-feed > "$T/out" 2>&1 && fail "N=5 passed with release N=5"
  grep -q "N=5 is not above" "$T/out" || fail "$(cat "$T/out")"
  fake_appcast 1 3
  "$r" preflight 4 > "$T/out" 2>&1 && fail "N=4 passed with release N=5"
  "$r" preflight 6 > "$T/out" 2>&1 || fail "N=6: $(cat "$T/out")"
  FAKE_GH_RELEASE_LIST_FAIL=1 "$r" preflight 6 > "$T/out" 2>&1 && fail "passed without the release list"
  # The rehearsal feed counts the rehearsal releases only.
  "$r" preflight 9 --feed rehearsal --new-feed > "$T/out" 2>&1 && fail "rehearsal N=9 passed"
  "$r" preflight 10 --feed rehearsal > "$T/out" 2>&1 && fail "rehearsal: releases and no feed passed"
  "$r" preflight 10 --feed rehearsal --new-feed > "$T/out" 2>&1 || fail "rehearsal N=10: $(cat "$T/out")"
  true
}

test_release_publish_refuses_releases_without_a_feed() {
  publish_env
  local head
  head="$(pages_head)"
  mkdir -p "$T/releases/v156.0.8078.109-pb.3"
  run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "started a new feed over releases"
  grep -q -- "--new-feed" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
  ! grep -q "^release create" "$T/gh.log" 2> /dev/null || fail "uploaded"
  run_publish canary 4 --new-feed
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  # A release above N (made outside release.sh): N=5 is refused.
  mkdir -p "$T/releases/v156.0.8078.109-pb.7"
  make_work 5
  head="$(pages_head)"
  run_publish canary 5
  [ "$MAIN_RC" -ne 0 ] || fail "published N=5 under release N=7"
  grep -q "not above N=7 of the GitHub releases" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
}

test_release_dry_run_keeps_the_done_markers() {
  publish_env
  run_publish canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  run_publish canary 4 --dry-run
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ -f "$WORK4/stages/publish.done" ] || fail "a dry run removed publish.done"
  FROM=promote run_publish stable 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  FROM=promote run_publish stable 4 --dry-run
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ -f "$WORK4/stages/promote.done" ] || fail "a dry run removed promote.done"
}

test_release_publish_stops_when_pages_does_not_serve_the_feed() {
  publish_env
  echo old > "$T/frozen"
  FAKE_PAGES_FROZEN="$T/frozen" run_publish canary 4
  [ "$MAIN_RC" -ne 0 ] || fail "passed while Pages served something else"
  grep -q "does not serve the pushed appcast" "$T/out" || fail "$(cat "$T/out")"
  [ ! -e "$WORK4/stages/publish.done" ] || fail "publish.done"
  # Later, Pages serves it: running publish again finishes without new changes.
  local head
  head="$(pages_head)"
  run_publish canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed again"
}

test_release_promote_makes_stable_from_the_same_bytes() {
  publish_env
  run_publish canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  origin_feed > "$T/canary.xml"
  sleep 1 # the status's signedAt (whole seconds) only moves forward
  FROM=promote run_publish stable 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  feed_check || fail "check"
  ! origin_feed | grep -q "sparkle:channel" || fail "still a canary"
  [ "$(cat "$T/releases/v156.0.8078.109-pb.4/edit")" = "--prerelease=false --latest" ] || fail "release edit"
  [ "$(git --git-dir="$T/origin.git" log -1 --format=%s gh-pages)" = "appcast: 156.0.8078.109-pb.4 (stable)" ] ||
    fail "commit message"
  # Only the channel line and the status changed (the signature block apart), and the status is
  # signed later.
  diff <(sed -n '/<rss/,/<\/rss>/p' "$T/canary.xml") <(origin_feed | sed -n '/<rss/,/<\/rss>/p') |
    grep '^[<>]' | sed 's/signedAt":"[^"]*"/signedAt":T/' | LC_ALL=C sort > "$T/diff" || true
  [ "$(grep -c . "$T/diff")" = 3 ] || fail "diff: $(cat "$T/diff")"
  grep -qx "<       <sparkle:channel>canary</sparkle:channel>" "$T/diff" || fail "diff: $(cat "$T/diff")"
  no_pages_worktree
  [ "$(grep -c '^[<>]       <pegboard:status>{"signedAt":T,' "$T/diff")" = 2 ] || fail "diff: $(cat "$T/diff")"
  [[ "$(origin_feed | grep -o 'signedAt":"[^"]*' | head -1)" > "$(grep -o 'signedAt":"[^"]*' "$T/canary.xml" | head -1)" ]] ||
    fail "the status was not signed later"
  # Again: already stable, nothing pushed, the release edited again (no harm).
  local head
  head="$(pages_head)"
  FROM=promote run_publish stable 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed again"
}

test_release_package_writes_the_update_status_plist() {
  release_env
  fake_repo browser/scripts/release_check.py browser/CHROMIUM_VERSION
  # shellcheck source=release.sh
  . "$T/repo/browser/scripts/release.sh"
  fake_info_plist
  mkdir -p "$T/app/Contents"
  /usr/libexec/PlistBuddy -c "Delete :PegboardUpdateStatus" "$T/Info.plist"
  cp "$T/Info.plist" "$T/app/Contents/Info.plist"
  BUNDLE_VERSION=8078.109.4 DISPLAY_VERSION=156.0.8078.109-pb.4
  (write_info_plist "$T/app" "$PAGES_URL/appcast.xml") > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  local st
  st="$(/usr/libexec/PlistBuddy -c "Print :PegboardUpdateStatus" "$T/app/Contents/Info.plist")"
  python3 -I -c 'import json,sys; d=json.loads(sys.argv[1]); assert d["upstream"][0] == ["156.0.8078.129", "2026-12-01T19:43:48Z"], d' "$st" ||
    fail "status: $st"
  (check_info_plist "$T/app" "$PAGES_URL/appcast.xml") > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  /usr/libexec/PlistBuddy -c "Delete :PegboardUpdateStatus" "$T/app/Contents/Info.plist"
  ! (check_info_plist "$T/app" "$PAGES_URL/appcast.xml") > "$T/out" 2>&1 || fail "passed without a status"
  grep -q "PegboardUpdateStatus is missing" "$T/out" || fail "$(cat "$T/out")"
}

test_release_package_stops_when_upstream_is_unreachable() {
  release_env
  # shellcheck source=release.sh
  . "$T/repo/browser/scripts/release.sh"
  fake_info_plist
  mkdir -p "$T/app/Contents" "$T/nofixtures"
  cp "$T/Info.plist" "$T/app/Contents/Info.plist"
  BUNDLE_VERSION=8078.109.4 DISPLAY_VERSION=156.0.8078.109-pb.4
  PEGBOARD_UPSTREAM_FIXTURES="$T/nofixtures"
  ! (write_info_plist "$T/app" "$PAGES_URL/appcast.xml") > "$T/out" 2>&1 || fail "packaged without a status"
  grep -q "cannot look the upstream releases up" "$T/out" || fail "$(cat "$T/out")"
}

test_release_publish_refreshes_the_status_before_signing() {
  publish_env
  run_publish canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  origin_feed > "$T/feed.xml"
  [ "$(grep -c '<pegboard:status>' "$T/feed.xml")" = 1 ] || fail "$(cat "$T/feed.xml")"
  grep -q '"upstream":\[\["156.0.8078.129","2026-12-01T19:43:48Z"\]' "$T/feed.xml" || fail "upstream"
  feed_check || fail "the feed with its status fails the check"
  # Without the upstream lookup nothing is pushed.
  local head
  head="$(pages_head)"
  make_work 5
  mkdir -p "$T/nofixtures"
  PEGBOARD_UPSTREAM_FIXTURES="$T/nofixtures" run_publish canary 5
  [ "$MAIN_RC" -ne 0 ] || fail "published without a status"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
}

# A published feed whose status was signed <seconds> ago (canary 4 published, then its status
# moved back so a new one is later).
advisory_env() {
  publish_env
  run_publish canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
}

test_release_advisory_dry_run_pushes_nothing() {
  advisory_env
  local head
  head="$(pages_head)"
  sleep 1
  PEGBOARD_RELEASE_FROM='' run_main advisory --dry-run
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  grep -q "dry-run: would run: git .* push" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
  local gh_lines
  gh_lines="$(wc -l < "$T/gh.log")"
  # For real: one commit, only the status changed, signed and checked, Pages compared.
  sleep 1
  PAGES_WAIT_SECS=0 PAGES_POLL_SECS=0 run_main advisory
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ "$(git --git-dir="$T/origin.git" rev-list --count "$head..gh-pages")" = 1 ] || fail "commits"
  git --git-dir="$T/origin.git" log -1 --format=%s gh-pages | grep -q "^appcast: status 20" || fail "message"
  feed_check || fail "check"
  [ "$(git --git-dir="$T/origin.git" diff "$head" gh-pages -- appcast.xml | grep '^[-+] ' | grep -vc 'pegboard:status\|sparkle-signatures\|edSignature:\|^[-+]length:')" = 0 ] ||
    fail "$(git --git-dir="$T/origin.git" diff "$head" gh-pages)"
  ! tail -n +"$((gh_lines + 1))" "$T/gh.log" | grep -q "release create\|release edit" || fail "touched a release"
  no_pages_worktree
}

test_release_advisory_needs_a_newer_signed_at() {
  advisory_env
  local head
  head="$(pages_head)"
  # The same second as the published status: refused, nothing pushed.
  PAGES_WAIT_SECS=0 run_main advisory > /dev/null 2>&1 || true
  if [ "$(pages_head)" != "$head" ]; then
    # It ran a second later than publish: the feed's status must now be later still.
    head="$(pages_head)"
  fi
  # A feed whose status is signed in the (near) future: a status now is not later.
  python3 -I - "$T" << 'PY'
import datetime, json, re, subprocess, sys
t = sys.argv[1]
feed = subprocess.run(["git", "--git-dir=" + t + "/origin.git", "show", "gh-pages:appcast.xml"],
                      capture_output=True, text=True).stdout
later = (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(hours=6)).strftime("%Y-%m-%dT%H:%M:%SZ")
open(t + "/future-status", "w").write(later)
PY
  local w="$T/fut"
  git clone -q -b gh-pages "$T/origin.git" "$w"
  python3 -I - "$w/appcast.xml" "$(cat "$T/future-status")" << 'PY'
import re, sys
p, later = sys.argv[1], sys.argv[2]
s = open(p).read()
s = re.sub(r"<!-- sparkle-signatures:.*", "", s, flags=re.S)
s = re.sub(r'"signedAt":"[^"]*"', '"signedAt":"%s"' % later, s)
open(p, "w").write(s)
PY
  "$T/repo/vendor/sparkle/bin/sign_update" --disable-signing-warning "$w/appcast.xml" > /dev/null
  git -C "$w" commit -qam "future status" && git -C "$w" push -q origin gh-pages
  head="$(pages_head)"
  PAGES_WAIT_SECS=0 run_main advisory
  [ "$MAIN_RC" -ne 0 ] || fail "accepted an older status"
  grep -q "not later than the feed's" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
}

test_release_advisory_refuses_a_rolled_back_feed() {
  advisory_env
  local four five head
  four="$(pages_head)"
  make_work 5
  sleep 1
  run_publish canary 5
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  five="$(pages_head)"
  [ "$(cut -d' ' -f1 "$T/repo/target/release-pegboard/feed-production.last")" = "$five" ] || fail "not recorded"
  # gh-pages goes back to the feed of canary 4 (rolled back): GitHub still has release 5.
  git --git-dir="$T/origin.git" update-ref refs/heads/gh-pages "$four"
  sleep 1
  PAGES_WAIT_SECS=0 run_main advisory
  [ "$MAIN_RC" -ne 0 ] || fail "refreshed a rolled-back feed"
  grep -q "below the GitHub releases'" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$four" ] || fail "pushed"
  # A feed with every release, but not descending from the last one this machine pushed.
  local w="$T/side"
  git clone -q -b gh-pages "$T/origin.git" "$w"
  git -C "$w" checkout -q "$five" -- appcast.xml
  git -C "$w" commit -qm "the same feed, another history"
  git -C "$w" push -q origin gh-pages
  head="$(pages_head)"
  PAGES_WAIT_SECS=0 run_main advisory
  [ "$MAIN_RC" -ne 0 ] || fail "refreshed a feed off the recorded history"
  grep -q "does not descend from the feed this machine last pushed" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
}

test_release_advisory_rehearsal_uses_the_rehearsal_key_and_feed() {
  publish_env
  make_work 2 "$PAGES_URL/rehearsal/appcast.xml" rehearsal-2
  run_publish canary 2 --feed rehearsal
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  : > "$T/sign_update.log"
  sleep 1
  PAGES_WAIT_SECS=0 PAGES_POLL_SECS=0 run_main advisory --feed rehearsal
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  [ -z "$(origin_feed)" ] || fail "wrote the real feed"
  feed_check "$PAGES_URL/rehearsal/appcast.xml" rehearsal/appcast.xml || fail "rehearsal feed"
  grep -q -- "--account pegboard-rehearsal" "$T/sign_update.log" || fail "not the rehearsal key: $(cat "$T/sign_update.log")"
  ! grep -v -- "--account pegboard-rehearsal" "$T/sign_update.log" | grep -q . || fail "the real key was used"
  # Without a real feed, the real advisory has nothing to refresh.
  PAGES_WAIT_SECS=0 run_main advisory
  [ "$MAIN_RC" -ne 0 ] || fail "made a real feed"
}

test_release_promote_needs_a_canary_item() {
  publish_env
  # No appcast, then no item N=5.
  FROM=promote run_publish stable 4
  [ "$MAIN_RC" -ne 0 ] || fail "promoted without an appcast"
  run_publish canary 4
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  FROM=promote run_publish stable 5
  [ "$MAIN_RC" -ne 0 ] || fail "promoted a missing item"
  grep -q "no item N=5" "$T/out" || fail "$(cat "$T/out")"
  # The asset is not the bytes the item signed: not promoted.
  local head
  head="$(pages_head)"
  echo x >> "$T/served/v156.0.8078.109-pb.4/Pegboard-156.0.8078.109-pb.4.dmg"
  FROM=promote run_publish stable 4
  [ "$MAIN_RC" -ne 0 ] || fail "promoted other bytes"
  grep -q "not the bytes the canary item signed" "$T/out" || fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "pushed"
  [ ! -e "$T/releases/v156.0.8078.109-pb.4/edit" ] || fail "edited the release"
  # Dry run: nothing changes on GitHub.
  cp "$WORK4/Pegboard-156.0.8078.109-pb.4.dmg" "$T/served/v156.0.8078.109-pb.4/"
  FROM=promote run_publish stable 4 --dry-run
  [ "$MAIN_RC" -eq 0 ] || fail "$(cat "$T/out")"
  grep -q "dry-run: would run: gh release edit v156.0.8078.109-pb.4 --prerelease=false --latest" "$T/out" ||
    fail "$(cat "$T/out")"
  [ "$(pages_head)" = "$head" ] || fail "a dry run pushed"
  [ ! -e "$T/releases/v156.0.8078.109-pb.4/edit" ] || fail "a dry run edited the release"
}

# ---- package: Info.plist, entitlements, signatures ----

# An Info.plist like the build's, with keys the release must remove.
fake_info_plist() {
  cat > "$T/Info.plist" << 'XML'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>app.pegboard.browser</string>
<key>CFBundleShortVersionString</key><string>156.0.8078.109</string>
<key>CFBundleVersion</key><string>8078.109</string>
<key>PegboardUpdateStatus</key><string>{"signedAt":"2026-12-01T00:00:00Z","upstream":[["156.0.8078.109","2026-11-17T16:43:16Z"]]}</string>
<key>SUAllowsDowngrades</key><true/>
<key>SUEnableJavaScript</key><true/>
<key>SUAllowedURLSchemes</key><array><string>http</string></array>
<key>SUFeedURL</key><string>http://example.com/appcast.xml</string>
</dict></plist>
XML
}

plist_tool() {
  python3 -I "$REPO_ROOT/browser/scripts/release_check.py" "$@"
}

FEED="https://some-owner.github.io/pegboard-browser/appcast.xml"

test_release_plist_has_exactly_the_sparkle_keys() {
  fake_info_plist
  plist_tool plist-write "$T/Info.plist" 8078.109.3 156.0.8078.109-pb.3 "$FEED" "$FAKE_PUBKEY" ||
    fail "plist-write"
  plist_tool plist-check "$T/Info.plist" 8078.109.3 156.0.8078.109-pb.3 "$FEED" "$FAKE_PUBKEY" 156.0.8078.109 ||
    fail "plist-check"
  local got
  got="$(plutil -convert json -o - "$T/Info.plist")"
  [ "$(python3 -I -c 'import json,sys; d=json.load(sys.stdin); print(" ".join(sorted(k for k in d if k.startswith("SU"))))' <<< "$got")" = \
    "SUAutomaticallyUpdate SUEnableAutomaticChecks SUFeedURL SUPublicEDKey SURequireSignedFeed SUScheduledCheckInterval SUVerifyUpdateBeforeExtraction" ] ||
    fail "keys: $got"
  python3 -I - "$T/Info.plist" "$FEED" "$FAKE_PUBKEY" << 'PY' || fail "values"
import plistlib, sys
p = plistlib.load(open(sys.argv[1], "rb"))
want = {"SUFeedURL": sys.argv[2], "SUPublicEDKey": sys.argv[3], "SUEnableAutomaticChecks": True,
        "SUAutomaticallyUpdate": True, "SUScheduledCheckInterval": 86400,
        "SUVerifyUpdateBeforeExtraction": True, "SURequireSignedFeed": True,
        "CFBundleVersion": "8078.109.3", "PegboardVersion": "156.0.8078.109-pb.3",
        "CFBundleShortVersionString": "156.0.8078.109", "CFBundleIdentifier": "app.pegboard.browser"}
for k, v in want.items():
    assert p[k] == v and type(p[k]) is type(v), (k, p.get(k))
PY
  # Each forbidden key, a wrong value or type, a missing key, or a changed short version fails.
  local edit
  for edit in "Add :SUAllowsDowngrades bool true" "Add :SUEnableJavaScript bool true" \
    "Set :SUScheduledCheckInterval 3600" "Delete :SURequireSignedFeed" "Set :SUAutomaticallyUpdate false" \
    "Delete :SUScheduledCheckInterval" "Add :SUExtra string x" "Set :CFBundleShortVersionString 157.0.1.1" \
    "Set :CFBundleVersion 8078.109.4"; do
    cp "$T/Info.plist" "$T/edited.plist"
    /usr/libexec/PlistBuddy -c "$edit" "$T/edited.plist"
    if plist_tool plist-check "$T/edited.plist" 8078.109.3 156.0.8078.109-pb.3 "$FEED" "$FAKE_PUBKEY" 156.0.8078.109 2> /dev/null; then
      fail "plist-check passed after '$edit'"
    fi
  done
  # The interval as a string is not the number.
  cp "$T/Info.plist" "$T/edited.plist"
  /usr/libexec/PlistBuddy -c "Delete :SUScheduledCheckInterval" -c "Add :SUScheduledCheckInterval string 86400" "$T/edited.plist"
  if plist_tool plist-check "$T/edited.plist" 8078.109.3 156.0.8078.109-pb.3 "$FEED" "$FAKE_PUBKEY" 156.0.8078.109 2> /dev/null; then
    fail "plist-check took a string interval"
  fi
}

test_release_plist_refuses_a_non_https_feed() {
  local feed
  for feed in "http://some-owner.github.io/pegboard-browser/appcast.xml" "https://example.com/appcast.xml" \
    "https://some-owner.github.io/pegboard-browser/appcast.xml?x=1" "file:///tmp/appcast.xml" ""; do
    fake_info_plist
    if plist_tool plist-write "$T/Info.plist" 8078.109.3 156.0.8078.109-pb.3 "$feed" "$FAKE_PUBKEY" 2> "$T/out"; then
      fail "plist-write took '$feed'"
    fi
  done
  # A feed changed by hand after writing.
  fake_info_plist
  plist_tool plist-write "$T/Info.plist" 8078.109.3 156.0.8078.109-pb.3 "$FEED" "$FAKE_PUBKEY"
  /usr/libexec/PlistBuddy -c "Set :SUFeedURL http://some-owner.github.io/pegboard-browser/appcast.xml" "$T/Info.plist"
  if plist_tool plist-check "$T/Info.plist" 8078.109.3 156.0.8078.109-pb.3 "$FEED" "$FAKE_PUBKEY" 156.0.8078.109 2> /dev/null; then
    fail "plist-check passed an http feed"
  fi
  # A bad public key or versions.
  fake_info_plist
  if plist_tool plist-write "$T/Info.plist" 8078.109.3 156.0.8078.109-pb.3 "$FEED" "not-a-key" 2> /dev/null; then
    fail "plist-write took a bad key"
  fi
  if plist_tool plist-write "$T/Info.plist" 8078.109.0 156.0.8078.109-pb.0 "$FEED" "$FAKE_PUBKEY" 2> /dev/null; then
    fail "plist-write took N=0"
  fi
}

test_release_entitlements_drop_profile_keys_and_refuse_new_ones() {
  cat > "$T/app-entitlements.plist" << 'XML'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>com.apple.security.device.camera</key><true/>
<key>com.apple.application-identifier</key><string>T.app</string>
<key>keychain-access-groups</key><array><string>T.x</string></array>
<key>com.apple.developer.web-browser.public-key-credential</key><true/>
</dict></plist>
XML
  plist_tool entitlements "$T/app-entitlements.plist" "$T/out.plist" > "$T/dropped" || fail "entitlements"
  [ "$(tr '\n' ' ' < "$T/dropped")" = "com.apple.application-identifier com.apple.developer.web-browser.public-key-credential keychain-access-groups " ] ||
    fail "dropped: $(cat "$T/dropped")"
  [ "$(plutil -convert json -o - "$T/out.plist")" = '{"com.apple.security.device.camera":true}' ] ||
    fail "kept: $(plutil -convert json -o - "$T/out.plist")"
  # A key outside the reviewed list stops the release.
  /usr/libexec/PlistBuddy -c "Add :com.apple.security.cs.disable-library-validation bool true" "$T/app-entitlements.plist"
  if plist_tool entitlements "$T/app-entitlements.plist" "$T/out.plist" > "$T/out" 2>&1; then
    fail "took disable-library-validation"
  fi
  grep -q "disable-library-validation" "$T/out" || fail "$(cat "$T/out")"
  # Each file has its own list: the app's keys are not a helper's, allow-jit is not the app's,
  # and a file of another name may have none.
  printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>%s</key><true/></dict></plist>' \
    com.apple.security.device.camera > "$T/helper-renderer-entitlements.plist"
  plist_tool entitlements "$T/helper-renderer-entitlements.plist" "$T/out.plist" > "$T/out" 2>&1 &&
    fail "a helper took the camera"
  printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>%s</key><true/></dict></plist>' \
    com.apple.security.cs.allow-jit > "$T/helper-gpu-entitlements.plist"
  plist_tool entitlements "$T/helper-gpu-entitlements.plist" "$T/out.plist" > /dev/null || fail "allow-jit for the GPU helper"
  cp "$T/helper-gpu-entitlements.plist" "$T/app-entitlements.plist"
  plist_tool entitlements "$T/app-entitlements.plist" "$T/out.plist" > "$T/out" 2>&1 && fail "the app took allow-jit"
  cp "$T/helper-gpu-entitlements.plist" "$T/other-entitlements.plist"
  plist_tool entitlements "$T/other-entitlements.plist" "$T/out.plist" > "$T/out" 2>&1 && fail "another file took allow-jit"
  # The tree's own files pass as they are (when a Chromium tree is around).
  if [ -n "${PEGBOARD_SRC:-}" ] && [ -d "$PEGBOARD_SRC/chrome/app" ]; then
    local f
    for f in app-entitlements.plist helper-renderer-entitlements.plist helper-gpu-entitlements.plist; do
      plist_tool entitlements "$PEGBOARD_SRC/chrome/app/$f" "$T/$f" > /dev/null || fail "the tree's $f"
    done
  fi
}

# A small app bundle: an executable, a helper app, a dylib-like Mach-O and pegboard, each a
# copy of /usr/bin/true with its signature removed, then the whole signed ad hoc (-o runtime)
# inside out. The fake team never matches an ad hoc signature, so the per-file problems are
# what the tests look at.
fake_signed_app() {
  local a="$T/Fake.app" f
  mkdir -p "$a/Contents/MacOS" "$a/Contents/Helpers" "$a/Contents/Frameworks/H.app/Contents/MacOS"
  for f in "$a/Contents/MacOS/Fake" "$a/Contents/Helpers/pegboard" "$a/Contents/Frameworks/H.app/Contents/MacOS/H"; do
    cp /usr/bin/true "$f"
    codesign --remove-signature "$f"
  done
  printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>t.h</string><key>CFBundleExecutable</key><string>H</string></dict></plist>' > "$a/Contents/Frameworks/H.app/Contents/Info.plist"
  printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>t.fake</string><key>CFBundleExecutable</key><string>Fake</string></dict></plist>' > "$a/Contents/Info.plist"
  mkdir -p "$a/Contents/Resources"
  echo "not mach-o" > "$a/Contents/Resources/readme.txt"
  codesign -s - -o runtime "$a/Contents/Helpers/pegboard" 2> /dev/null
  codesign -s - -o runtime "$a/Contents/Frameworks/H.app" 2> /dev/null
  codesign -s - -o runtime "$a" 2> /dev/null
  echo ABCDE12345 > "$T/team"
}

# A small app laid out like the release app (outer executable, a browser framework with a plain
# helper, a renderer helper and crashpad, Helpers/pegboard), each part signed ad hoc with the
# entitlements and options the release gives it. The team never matches an ad hoc signature, so
# the tests look only at the entitlement and option problems.
fake_chromium_app() {
  local a="$T/Pegboard.app" h f
  h="$a/Contents/Frameworks/Pegboard Framework.framework/Versions/1.0/Helpers"
  mkdir -p "$a/Contents/MacOS" "$a/Contents/Helpers" "$h/Pegboard Helper.app/Contents/MacOS" \
    "$h/Pegboard Helper (Renderer).app/Contents/MacOS"
  for f in "$a/Contents/MacOS/Pegboard" "$a/Contents/Helpers/pegboard" "$h/chrome_crashpad_handler" \
    "$h/Pegboard Helper.app/Contents/MacOS/Pegboard Helper" \
    "$h/Pegboard Helper (Renderer).app/Contents/MacOS/Pegboard Helper (Renderer)"; do
    cp /usr/bin/true "$f"
    codesign --remove-signature "$f"
  done
  for f in "Pegboard Helper" "Pegboard Helper (Renderer)"; do
    printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>t.%s</string><key>CFBundleExecutable</key><string>%s</string></dict></plist>' \
      "${f//[ ()]/}" "$f" > "$h/$f.app/Contents/Info.plist"
  done
  printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>t.pegboard</string><key>CFBundleExecutable</key><string>Pegboard</string></dict></plist>' > "$a/Contents/Info.plist"
  ents() {
    printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>'
    for k in "$@"; do printf '<key>%s</key><true/>' "$k"; done
    printf '</dict></plist>'
  }
  ents com.apple.security.cs.allow-jit > "$T/jit.plist"
  ents com.apple.security.device.audio-input com.apple.security.device.bluetooth \
    com.apple.security.device.camera com.apple.security.device.print com.apple.security.device.usb \
    com.apple.security.personal-information.location com.apple.security.personal-information.photos-library \
    > "$T/app-ents.plist"
  # The framework: a real dylib and its Info.plist, in the usual versioned layout.
  local fw="$a/Contents/Frameworks/Pegboard Framework.framework"
  mkdir -p "$fw/Versions/1.0/Resources"
  echo 'int pegboard_fake;' | cc -dynamiclib -x c - -o "$fw/Versions/1.0/Pegboard Framework"
  printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>t.framework</string><key>CFBundleExecutable</key><string>Pegboard Framework</string><key>CFBundlePackageType</key><string>FMWK</string></dict></plist>' \
    > "$fw/Versions/1.0/Resources/Info.plist"
  ln -s 1.0 "$fw/Versions/Current"
  ln -s "Versions/Current/Pegboard Framework" "$fw/Pegboard Framework"
  ln -s Versions/Current/Resources "$fw/Resources"
  ln -s Versions/Current/Helpers "$fw/Helpers"
  codesign -s - -o runtime "$a/Contents/Helpers/pegboard" 2> /dev/null
  codesign -s - -o kill,library,restrict,runtime "$h/chrome_crashpad_handler" 2> /dev/null
  codesign -s - -o kill,library,restrict,runtime "$h/Pegboard Helper.app" 2> /dev/null
  codesign -s - -o kill,restrict,runtime --entitlements "$T/jit.plist" "$h/Pegboard Helper (Renderer).app" 2> /dev/null
  codesign -s - "$fw" 2> /dev/null
  codesign -s - -o kill,library,restrict,runtime --entitlements "$T/app-ents.plist" "$a"
  echo ABCDE12345 > "$T/team"
  HELPERS="$h"
}

# resign_outer: signs the framework and the app again after a part inside them changed.
resign_outer() {
  codesign -f -s - "$T/Pegboard.app/Contents/Frameworks/Pegboard Framework.framework" 2> /dev/null
  codesign -f -s - -o kill,library,restrict,runtime --entitlements "$T/app-ents.plist" "$T/Pegboard.app" 2> /dev/null
}

# The entitlement and option problems signatures reports (the ad hoc and team ones left out).
signing_problems() {
  plist_tool signatures "$T/Pegboard.app" "$T/team" 2>&1 |
    sed -E -e 's/ad hoc signature, //' -e 's/not signed by the release team, //' \
      -e 's/not a Developer ID Application signature, //' -e 's/no secure timestamp(, )?//' -e 's/: $//' |
    grep -E 'entitlements|options' || true
}

test_release_verify_checks_each_files_entitlements_and_options() {
  fake_chromium_app
  [ -z "$(signing_problems)" ] || fail "the right signing has problems: $(signing_problems)"
  local r="$HELPERS/Pegboard Helper (Renderer).app"
  # The renderer helper with the camera too.
  printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>com.apple.security.cs.allow-jit</key><true/><key>com.apple.security.device.camera</key><true/></dict></plist>' > "$T/x.plist"
  codesign -f -s - -o kill,restrict,runtime --entitlements "$T/x.plist" "$r" 2> /dev/null
  resign_outer
  signing_problems | grep -q "Helper (Renderer) (executable): entitlements" || fail "renderer camera: $(signing_problems)"
  # The renderer helper with library validation (allow-jit needs it off).
  codesign -f -s - -o kill,library,restrict,runtime --entitlements "$T/jit.plist" "$r" 2> /dev/null
  resign_outer
  signing_problems | grep -q "Helper (Renderer) (executable): signed with the options library-validation" ||
    fail "renderer library: $(signing_problems)"
  codesign -f -s - -o kill,restrict,runtime --entitlements "$T/jit.plist" "$r" 2> /dev/null
  # The outer app with get-task-allow.
  cp "$T/app-ents.plist" "$T/app-ents.good"
  /usr/libexec/PlistBuddy -c "Add :com.apple.security.get-task-allow bool true" "$T/app-ents.plist"
  resign_outer
  signing_problems | grep -q "Contents/MacOS/Pegboard (executable): forbidden entitlements com.apple.security.get-task-allow" ||
    fail "get-task-allow: $(signing_problems)"
  cp "$T/app-ents.good" "$T/app-ents.plist"
  # Crashpad without library validation.
  codesign -f -s - -o kill,restrict,runtime "$HELPERS/chrome_crashpad_handler" 2> /dev/null
  resign_outer
  signing_problems | grep -q "chrome_crashpad_handler (executable): signed without the options library-validation" ||
    fail "crashpad: $(signing_problems)"
  codesign -f -s - -o kill,library,restrict,runtime "$HELPERS/chrome_crashpad_handler" 2> /dev/null
  # pegboard with allow-jit.
  codesign -f -s - -o runtime --entitlements "$T/jit.plist" "$T/Pegboard.app/Contents/Helpers/pegboard" 2> /dev/null
  resign_outer
  signing_problems | grep -q "Contents/Helpers/pegboard (executable): entitlements" || fail "pegboard: $(signing_problems)"
  [ "$(signing_problems | wc -l | tr -d ' ')" = 1 ] || fail "other problems: $(signing_problems)"
}

test_release_machos_are_all_found() {
  fake_signed_app
  plist_tool machos "$T/Fake.app" > "$T/out" || fail "machos"
  [ "$(cut -f1 "$T/out" | tr '\n' ' ')" = "Contents/Frameworks/H.app/Contents/MacOS/H Contents/Helpers/pegboard Contents/MacOS/Fake " ] ||
    fail "found: $(cat "$T/out")"
}

test_release_verify_rejects_an_unsigned_helper() {
  fake_signed_app
  codesign --remove-signature "$T/Fake.app/Contents/Helpers/pegboard"
  if plist_tool signatures "$T/Fake.app" "$T/team" > "$T/out" 2>&1; then
    fail "passed: $(cat "$T/out")"
  fi
  grep -q "^BAD  Contents/Helpers/pegboard (executable): not signed$" "$T/out" || fail "$(cat "$T/out")"
  # Ad hoc signatures are not the release team's.
  grep -q "^BAD  Contents/MacOS/Fake (executable): ad hoc signature, .*not signed by the release team" "$T/out" ||
    fail "$(cat "$T/out")"
  grep -q "3 Mach-O files, 3 bad" "$T/out" || fail "$(cat "$T/out")"
  # The team never shows up in the output.
  ! grep -q ABCDE12345 "$T/out" || fail "printed the team"
}

test_release_verify_rejects_missing_runtime_flag() {
  fake_signed_app
  codesign -f -s - "$T/Fake.app/Contents/Helpers/pegboard" 2> /dev/null
  plist_tool signatures "$T/Fake.app" "$T/team" > "$T/out" 2>&1 && fail "passed"
  grep "Contents/Helpers/pegboard" "$T/out" | grep -q "no hardened runtime" || fail "$(cat "$T/out")"
  if grep "Contents/MacOS/Fake" "$T/out" | grep -q "no hardened runtime"; then
    fail "flagged the runtime of a file that has it: $(cat "$T/out")"
  fi
}

test_release_bundle_layout_refuses_vendor_tools_and_xpc_services() {
  fake_signed_app
  plist_tool bundle-layout "$T/Fake.app" || fail "a clean app"
  local bad
  for bad in Contents/Frameworks/S.framework/bin Contents/Frameworks/S.framework/Versions/B/XPCServices \
    Contents/Helpers/generate_keys; do
    mkdir -p "$T/Fake.app/$bad"
    if plist_tool bundle-layout "$T/Fake.app" 2> "$T/out"; then
      fail "passed with $bad"
    fi
    rm -rf "${T:?}/Fake.app/$bad"
  done
}

test_release_cargo_release_build_needs_a_release_version() {
  release_env
  source_release_with_fake_stages
  local v
  for v in "" "1.0" "156.0.8078.109" "156.0.8078.109-pb.0" "156.0.8078.109-pb.3 " "156.0.8078.109-dev"; do
    if (cargo_release_build "$v") > "$T/out" 2>&1; then
      fail "built with '$v'"
    fi
    grep -q "PEGBOARD_RELEASE_VERSION" "$T/out" || fail "$(cat "$T/out")"
  done
}

# The pegboard in the app draws its replay page as the app draws chrome://pegboard.
test_release_cargo_release_build_follows_the_page_of_the_app() {
  release_env
  printf '#!/bin/sh\necho "$*" >> "%s/cargo.log"\n' "$T" > "$T/bin/cargo"
  chmod +x "$T/bin/cargo"
  source_release_with_fake_stages
  echo 'pegboard_react_ui = true' > "$T/repo/browser/args.release.gn"
  cargo_release_build 156.0.8078.109-pb.3 > "$T/out" 2>&1 || fail "on: $(cat "$T/out")"
  grep -q -- "-p pegboard-cli --features=react-replay " "$T/cargo.log" || fail "on: $(cat "$T/cargo.log")"
  : > "$T/cargo.log"
  echo 'pegboard_react_ui = false' > "$T/repo/browser/args.release.gn"
  cargo_release_build 156.0.8078.109-pb.3 > "$T/out" 2>&1 || fail "off: $(cat "$T/out")"
  grep -q -- "-p pegboard-cli" "$T/cargo.log" || fail "off: no build"
  ! grep -q react-replay "$T/cargo.log" || fail "off: $(cat "$T/cargo.log")"
}

# ---- notarize and dmg ----

# An xcrun whose notarytool answers from files: $T/notary-status (the status of every
# submission), submissions counted in $T/submits.
fake_notarytool() {
  cat > "$T/bin/xcrun" << 'SH'
#!/usr/bin/env bash
echo "$*" >> "$T/xcrun.log"
[ "$1" = notarytool ] || exit 2
case "$2" in
  submit)
    echo x >> "$T/submits"
    printf '{"id":"sub-%s","message":"Successfully uploaded file","status":"In Progress"}\n' "$(wc -l < "$T/submits" | tr -d ' ')"
    ;;
  wait) ;;
  info) printf '{"id":"%s","status":"%s"}\n' "$3" "$(cat "$T/notary-status")" ;;
  log) printf '{"status":"%s","issues":[{"path":"Fake.zip/Fake.app/x","message":"The binary is not signed."}]}\n' "$(cat "$T/notary-status")" > "${!#}" ;;
  *) exit 2 ;;
esac
SH
  chmod +x "$T/bin/xcrun"
}

test_release_notarize_stops_on_invalid_and_keeps_the_log() {
  release_env
  source_release_with_fake_stages
  fake_notarytool
  WORK="$T/work"
  mkdir -p "$WORK"
  echo zip > "$T/Fake.zip"
  echo Invalid > "$T/notary-status"
  if (notarize_file "$T/Fake.zip" app cdhash1 "$T/Fake.zip") > "$T/out" 2>&1; then
    fail "passed an Invalid submission"
  fi
  grep -q "app-log.json" "$T/out" || fail "does not say where the log is: $(cat "$T/out")"
  grep -q "not signed" "$WORK/notary/app-log.json" || fail "no log kept"
  [ "$(json_field "$WORK/notary/app.json" id)" = sub-1 ] || fail "no submission ID kept"
  grep -q -- "--keychain-profile pegboard-notary" "$T/xcrun.log" || fail "not the notary profile"
  # An invalid submission is made again on the next run (the fix is a new app).
  (notarize_file "$T/Fake.zip" app cdhash1 "$T/Fake.zip") > "$T/out" 2>&1 && fail "passed"
  [ "$(wc -l < "$T/submits" | tr -d ' ')" = 2 ] || fail "did not submit again after Invalid"
}

test_release_notarize_reuses_only_code_that_still_verifies() {
  release_env
  source_release_with_fake_stages
  fake_notarytool
  WORK="$T/work"
  mkdir -p "$WORK"
  echo zip > "$T/Fake.zip"
  echo Accepted > "$T/notary-status"
  (notarize_file "$T/Fake.zip" app cdhash1 "$T/Fake.zip") > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  if (FAKE_CODESIGN_FAIL="a sealed resource is missing" notarize_file "$T/Fake.zip" app cdhash1 "$T/Fake.zip") > "$T/out" 2>&1; then
    fail "reused a notarization for code that does not verify"
  fi
  grep -q "package stage again" "$T/out" || fail "$(cat "$T/out")"
  grep -q -- "--verify --strict --deep $T/Fake.zip" "$T/codesign.log" || fail "$(cat "$T/codesign.log")"
  [ "$(wc -l < "$T/submits" | tr -d ' ')" = 1 ] || fail "submitted"
}

test_release_dmg_is_kept_only_for_the_same_app() {
  release_env
  source_release_with_fake_stages
  # A codesign whose CDHash is the SHA-256 of a file, or of a bundle's executable.
  cat > "$T/bin/codesign" << 'SH'
#!/usr/bin/env bash
p="${!#}"
[ -d "$p" ] && p="$p/Contents/MacOS/Pegboard"
echo "CDHash=$(shasum -a 256 "$p" | cut -c1-40)" >&2
SH
  chmod +x "$T/bin/codesign"
  WORK="$T/w"
  mkdir -p "$WORK/Pegboard.app/Contents/MacOS" "$WORK/notary"
  echo one > "$WORK/Pegboard.app/Contents/MacOS/Pegboard"
  make_dmg "$WORK/Pegboard.app" "$WORK/P.dmg" || fail "make_dmg"
  dmg_reusable "$WORK/P.dmg" "$WORK/Pegboard.app" && fail "kept a DMG without a notarization record"
  cdhash "$WORK/P.dmg" > "$WORK/notary/dmg.cdhash"
  dmg_reusable "$WORK/P.dmg" "$WORK/Pegboard.app" || fail "did not keep the DMG of this app"
  # The app was packaged again: the DMG holds the old one.
  echo two > "$WORK/Pegboard.app/Contents/MacOS/Pegboard"
  dmg_reusable "$WORK/P.dmg" "$WORK/Pegboard.app" && fail "kept a DMG of another app"
  true
}

test_release_no_test_hooks_in_the_framework_or_pegboard() {
  release_env
  source_release_with_fake_stages
  local a="$T/Pegboard.app" fw="$T/Pegboard.app/Contents/Frameworks/Pegboard Framework.framework/Versions/Current"
  mkdir -p "$fw" "$a/Contents/Helpers"
  echo framework > "$fw/Pegboard Framework"
  echo pegboard > "$a/Contents/Helpers/pegboard"
  (check_no_test_hooks "$a") > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  printf 'x\0PEGBOARD_TEST_IP_SPACE_OVERRIDES\0' >> "$a/Contents/Helpers/pegboard"
  (check_no_test_hooks "$a") > "$T/out" 2>&1 && fail "passed a pegboard with test hooks"
  grep -q "Helpers/pegboard" "$T/out" || fail "$(cat "$T/out")"
  echo pegboard > "$a/Contents/Helpers/pegboard"
  printf 'PEGBOARD_TEST_DIALOG_ANSWER' >> "$fw/Pegboard Framework"
  (check_no_test_hooks "$a") > "$T/out" 2>&1 && fail "passed a framework with dialog hooks"
  true
}

test_release_notarize_does_not_resubmit_an_accepted_id() {
  release_env
  source_release_with_fake_stages
  fake_notarytool
  WORK="$T/work"
  mkdir -p "$WORK"
  echo zip > "$T/Fake.zip"
  echo Accepted > "$T/notary-status"
  (notarize_file "$T/Fake.zip" app cdhash1 "$T/Fake.zip") > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  [ "$(wc -l < "$T/submits" | tr -d ' ')" = 1 ] || fail "submissions"
  # Again for the same code: no new submission.
  (notarize_file "$T/Fake.zip" app cdhash1 "$T/Fake.zip") > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  [ "$(wc -l < "$T/submits" | tr -d ' ')" = 1 ] || fail "submitted an accepted app again"
  grep -q "sub-1 is Accepted" "$T/out" || fail "$(cat "$T/out")"
  # Other code (a new package): a new submission.
  (notarize_file "$T/Fake.zip" app cdhash2 "$T/Fake.zip") > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  [ "$(wc -l < "$T/submits" | tr -d ' ')" = 2 ] || fail "did not submit new code"
}

test_release_dmg_has_the_app_and_an_applications_link() {
  release_env
  source_release_with_fake_stages
  mkdir -p "$T/w/Pegboard.app/Contents/MacOS"
  cp /usr/bin/true "$T/w/Pegboard.app/Contents/MacOS/Pegboard"
  make_dmg "$T/w/Pegboard.app" "$T/w/Pegboard-x.dmg" || fail "make_dmg"
  [ ! -e "$T/w/dmg-root" ] || fail "left dmg-root"
  [ "$(hdiutil imageinfo -format "$T/w/Pegboard-x.dmg" 2> /dev/null)" = ULFO ] ||
    fail "format: $(hdiutil imageinfo -format "$T/w/Pegboard-x.dmg" 2>&1)"
  dmg_check "$T/w/Pegboard-x.dmg" > "$T/out" 2>&1 || fail "$(cat "$T/out")"
  # An image with something else in it fails the check.
  mkdir -p "$T/x/Pegboard.app" && ln -s /tmp "$T/x/Applications"
  hdiutil create -quiet -volname Pegboard -format ULFO -srcfolder "$T/x" "$T/w/bad.dmg"
  if dmg_check "$T/w/bad.dmg" > "$T/out" 2>&1; then
    fail "passed an Applications link to /tmp"
  fi
}

# ---- runner ----

filter="${1:-}"
passed=0
failed=0
for t in $(declare -F | awk '{print $3}' | grep '^test_' | LC_ALL=C sort); do
  [ -z "$filter" ] || [[ "$t" == *"$filter"* ]] || continue
  T="$(mktemp -d)"
  # Not in an `if`: there errexit would be off inside the test.
  set +e
  (
    set -e
    export T
    cd "$T"
    "$t"
  )
  rc=$?
  set -e
  if [ "$rc" -eq 0 ]; then
    echo "ok   ${t#test_}"
    passed=$((passed + 1))
  else
    echo "FAIL ${t#test_}"
    failed=$((failed + 1))
  fi
  rm -rf "$T"
done
echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ] && [ "$passed" -gt 0 ]
