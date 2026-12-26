#!/usr/bin/env bash
# release.sh: builds, signs, notarizes and publishes Pegboard (phase 3c design, "`release.sh`와 작업
# 디렉터리").
#
#   release.sh preflight [<N>] [--feed rehearsal]   checks what a release needs, in the foreground
#   release.sh canary <N> [--feed rehearsal] [--dry-run] [--new-feed]   preflight build package notarize dmg publish
#   release.sh stable <N> [--dry-run]   promote: build N, already out as canary, becomes stable
#   release.sh advisory [--feed rehearsal] [--dry-run]   the feed's upstream status only: written
#                       again into every item, signed, checked, pushed (phase 3d design, "구버전 경고")
#
# --dry-run (publish and promote only; canary needs PEGBOARD_RELEASE_FROM=publish): does every
# local step for real (checks, signing the DMG and the appcast, a local commit in the work
# directory's gh-pages copy) but changes nothing on GitHub: it prints the gh release and
# git push commands it would run instead, and neither makes nor removes publish.done/promote.done.
#
# --feed rehearsal (rehearsals only): the app's SUFeedURL is the rehearsal feed
# (.../rehearsal/appcast.xml) and the work directory is target/release-pegboard/rehearsal-<N>/;
# publish refuses such a build for the real appcast. A rehearsal has its own update key (the
# keychain account REHEARSAL_KEY_ACCOUNT, public half in sparkle-public-ed-key.rehearsal): the
# rehearsal app trusts only it, so nothing signed for a rehearsal is accepted by a real app.
#
# --new-feed: publish even though the feed is missing on gh-pages while GitHub has releases of
# that feed (otherwise refused: a lost feed would let N and versions start over).
#
# N is the build number (1, 2, ...; shared by every channel, only grows). The work directory is
# <repo>/target/release-pegboard/<N>/: release.log, and stages/<stage>.done for each finished
# stage. PEGBOARD_RELEASE_FROM=<stage> starts at that stage, when every stage before it is done.
# Without it every stage runs again from the first. PEGBOARD_RELEASE_TO=<stage> stops after
# that stage (e.g. dmg: everything but publishing).
#
# Environment: PEGBOARD_SRC (the Chromium src directory; canary needs it; else target/dev.env's),
# PEGBOARD_SIGN_IDENTITY
# (the SHA-1 of the Developer ID Application identity, needed only when the keychain has more
# than one), PEGBOARD_BUILD_JOBS (at most MAX_BUILD_JOBS).
#
# A release runs for hours: start it detached (nohup ... &) and watch release.log, but run
# `release.sh preflight` in a terminal first, so a person answers the keychain prompts
# (Always Allow) for the signing key and the update key.
#
# Never printed or written anywhere: the signing identity's name and team (found at run time,
# used by SHA-1 only), the notary credentials, the update key's private half.
set -euo pipefail
SCRIPTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$SCRIPTS_DIR/lib.sh"
# shellcheck source=../release/config.sh
. "$BROWSER_DIR/release/config.sh"

CANARY_STAGES="preflight build package notarize dmg publish"
STABLE_STAGES="promote"
SPARKLE_BIN="$REPO_ROOT/vendor/sparkle/bin"
# The update key's public half (generate_keys -p); the private half stays in the keychain.
PUBLIC_KEY_FILE="$BROWSER_DIR/release/sparkle-public-ed-key"
# The rehearsal feed's own update key's public half (generate_keys --account
# $REHEARSAL_KEY_ACCOUNT -p).
REHEARSAL_PUBLIC_KEY_FILE="$BROWSER_DIR/release/sparkle-public-ed-key.rehearsal"
PAGES_BRANCH="gh-pages"

usage() {
  die "usage: release.sh preflight [<N>] [--feed rehearsal] | release.sh canary <N> [--feed rehearsal] [--dry-run] [--new-feed] | release.sh stable <N> [--dry-run] | release.sh advisory [--feed rehearsal] [--dry-run]"
}

# The public key file of the feed kind's update key (FEED_KIND: production or rehearsal).
public_key_file() {
  if [ "${FEED_KIND:-production}" = rehearsal ]; then
    echo "$REHEARSAL_PUBLIC_KEY_FILE"
  else
    echo "$PUBLIC_KEY_FILE"
  fi
}

# The feed kind's update public key (one line), for an app's SUPublicEDKey and the checks of
# it. Stops when it is missing, or when a rehearsal's key is the real one: every stage that
# uses it checks this, so resuming with PEGBOARD_RELEASE_FROM cannot skip it.
update_public_key() {
  local file key real
  file="$(public_key_file)"
  key="$(tr -d '[:space:]' < "$file" 2> /dev/null || true)"
  [[ "$key" =~ ^[A-Za-z0-9+/]{43}=$ ]] ||
    die "no EdDSA public key in browser/release/$(basename "$file") (release.sh preflight says what to do)"
  if [ "${FEED_KIND:-production}" = rehearsal ]; then
    real="$(tr -d '[:space:]' < "$PUBLIC_KEY_FILE" 2> /dev/null || true)"
    [ "$key" != "$real" ] ||
      die "the rehearsal public key is the real update key: a rehearsal needs its own key (browser/release/README.md)"
  fi
  echo "$key"
}

# sign_update and generate_keys with the feed kind's update key from the keychain: the
# rehearsal key's own account, or Sparkle's default account for the real key.
update_key_tool() {
  local tool="$1"
  shift
  if [ "${FEED_KIND:-production}" = rehearsal ]; then
    "$SPARKLE_BIN/$tool" --account "$REHEARSAL_KEY_ACCOUNT" "$@"
  else
    "$SPARKLE_BIN/$tool" "$@"
  fi
}

check_build_jobs() {
  local jobs="${PEGBOARD_BUILD_JOBS:-$MAX_BUILD_JOBS}"
  [[ "$jobs" =~ ^[1-9][0-9]*$ ]] || die "PEGBOARD_BUILD_JOBS must be a positive number"
  [ "$jobs" -le "$MAX_BUILD_JOBS" ] ||
    die "PEGBOARD_BUILD_JOBS=$jobs is above $MAX_BUILD_JOBS (more has hung the build machine)"
}

check_n() {
  [[ "$1" =~ ^[1-9][0-9]*$ ]] || die "N must be a whole number from 1, without leading zeros: '$1'"
}

# Hides signing identity names and team IDs in text from codesign and friends.
redact() {
  sed -E -e 's/(Developer ID Application|Developer ID Installer|Apple Development|Apple Distribution|Mac Developer)(: [^"]*)?/\1: <hidden>/g' \
    -e 's/\([A-Z0-9]{10}\)/(<hidden>)/g'
}

# The SHA-1 of the Developer ID Application identity to sign with: the one valid one in the
# keychain, or PEGBOARD_SIGN_IDENTITY (which must be one of them) when there are several.
# Prints only the SHA-1, never the identity's name.
sign_identity() {
  local list ids want count
  list="$(security find-identity -v -p codesigning 2> /dev/null)" ||
    die "security find-identity -v -p codesigning failed"
  ids="$(printf '%s\n' "$list" |
    sed -nE 's/^[[:space:]]*[0-9]+\)[[:space:]]+([0-9A-Fa-f]{40})[[:space:]]+"Developer ID Application: .*$/\1/p' |
    tr '[:lower:]' '[:upper:]' | LC_ALL=C sort -u)"
  if [ -n "${PEGBOARD_SIGN_IDENTITY:-}" ]; then
    want="$(printf '%s' "$PEGBOARD_SIGN_IDENTITY" | tr '[:lower:]' '[:upper:]')"
    [[ "$want" =~ ^[0-9A-F]{40}$ ]] ||
      die "PEGBOARD_SIGN_IDENTITY must be the SHA-1 (40 hex digits) of a Developer ID Application identity"
    grep -qx "$want" <<< "$ids" ||
      die "PEGBOARD_SIGN_IDENTITY is not a valid Developer ID Application identity in the keychain (security find-identity -v -p codesigning)"
    echo "$want"
    return 0
  fi
  count="$(grep -c . <<< "$ids" || true)"
  case "$count" in
    0) die "no valid Developer ID Application identity in the keychain (security find-identity -v -p codesigning)" ;;
    1) echo "$ids" ;;
    *) die "$count Developer ID Application identities in the keychain: set PEGBOARD_SIGN_IDENTITY to the SHA-1 of the one to use (security find-identity -v -p codesigning lists them)" ;;
  esac
}

# owner/repo of this repository on GitHub.
repo_slug() {
  local slug
  slug="$(cd "$REPO_ROOT" && gh repo view --json nameWithOwner --jq .nameWithOwner)" ||
    die "gh repo view failed (gh auth login?)"
  [[ "$slug" =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] || die "gh repo view gave a strange name: $slug"
  echo "$slug"
}

# The appcast's address on GitHub Pages, the app's SUFeedURL (Pages names the owner in lower case).
feed_url() {
  local slug owner
  slug="$(repo_slug)" || exit 1
  owner="$(printf '%s' "${slug%%/*}" | tr '[:upper:]' '[:lower:]')"
  echo "https://$owner.github.io/${slug#*/}/$APPCAST_FILE"
}

# The appcast's path on the gh-pages branch: the real feed, or the rehearsal feed beside it.
feed_path() {
  if [ "${FEED_KIND:-production}" = rehearsal ]; then
    echo "rehearsal/$APPCAST_FILE"
  else
    echo "$APPCAST_FILE"
  fi
}

# The largest build number ever added to the appcast on the gh-pages branch (appcast.py max-n:
# the items and the high-water mark), 0 when there is no appcast yet. Any other failure to
# read it fails: an unreadable appcast is not an empty one.
appcast_max_n() {
  local slug="$1" tmp rc=0
  tmp="$(mktemp -d)"
  if gh api -H "Accept: application/vnd.github.raw" \
    "repos/$slug/contents/$(feed_path)?ref=$PAGES_BRANCH" > "$tmp/appcast.xml" 2> "$tmp/err"; then
    python3 -I "$SCRIPTS_DIR/appcast.py" max-n --appcast "$tmp/appcast.xml" || rc=1
  elif grep -q "HTTP 404" "$tmp/err"; then
    echo 0
  else
    cat "$tmp/err" >&2
    rc=1
  fi
  rm -rf "$tmp"
  return "$rc"
}

# The largest build number of the feed kind's GitHub releases (tags v<display>, or
# rehearsal-v<display>; drafts and pre-releases count), other than <except-n>; 0 when none.
released_max_n() {
  local slug="$1" except="${2:-0}" prefix=v tags
  if [ "${FEED_KIND:-production}" = rehearsal ]; then
    prefix=rehearsal-v
  fi
  tags="$(gh release list --repo "$slug" --limit 1000 --json tagName --jq '.[].tagName')" || return 1
  printf '%s\n' "$tags" |
    sed -nE "s/^${prefix}[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+-pb\.([1-9][0-9]*)\$/\1/p" |
    awk -v except="$except" 'BEGIN { m = 0 } $1 != except && $1 + 0 > m { m = $1 + 0 } END { print m }'
}

# The rustc flags of the release build of pegboard: the build machine's paths (the
# repository, cargo's and rustup's homes, which hold the user name) are mapped to fixed
# names, so the binary does not carry them. One flag per line (CARGO_ENCODED_RUSTFLAGS form,
# with the line breaks as its separator), so a path with spaces stays one flag.
release_rustflags() {
  printf -- '--remap-path-prefix=%s=/pegboard\n' "$REPO_ROOT"
  printf -- '--remap-path-prefix=%s=/cargo\n' "${CARGO_HOME:-$HOME/.cargo}"
  printf -- '--remap-path-prefix=%s=/rustup\n' "${RUSTUP_HOME:-$HOME/.rustup}"
}

# Builds pegboard for the app as release version $1 (the display version, e.g.
# 156.0.8078.109-pb.3) in RELEASE_CARGO_TARGET_DIR; prints the binary's path.
cargo_release_build() {
  local version="$1" flags features
  [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+-pb\.[1-9][0-9]*$ ]] ||
    die "PEGBOARD_RELEASE_VERSION must be <Chromium version>-pb.<N>: '$version'"
  flags="$(release_rustflags | tr '\n' '\037')"
  flags="${flags%$'\037'}"
  features="$(cli_features_for "$(args_for release)")" || exit 1
  (cd "$REPO_ROOT" && PEGBOARD_RELEASE_VERSION="$version" CARGO_ENCODED_RUSTFLAGS="$flags" \
    cargo build --release --locked -p pegboard-cli "$features" --target-dir "$REPO_ROOT/$RELEASE_CARGO_TARGET_DIR" >&2)
  echo "$REPO_ROOT/$RELEASE_CARGO_TARGET_DIR/release/pegboard"
}

# ---- preflight ----

PREFLIGHT_PROBLEMS=0
pf_ok() {
  echo "ok    $*"
}
pf_fail() {
  echo "FAIL  $*"
  PREFLIGHT_PROBLEMS=$((PREFLIGHT_PROBLEMS + 1))
}

# The bundled programs are the locked ones (offline: what the fetch scripts put in vendor/).
preflight_bundles() {
  local want have lock_bin
  want="$(sed -n 's/^SPARKLE_VERSION="\(.*\)"$/\1/p' "$REPO_ROOT/scripts/fetch-sparkle.sh")"
  have="$(cat "$REPO_ROOT/vendor/sparkle/VERSION" 2> /dev/null || true)"
  if [[ "$(tr -d '[:space:]' < "$REPO_ROOT/vendor/sparkle.lock" 2> /dev/null)" =~ ^[0-9a-f]{64}$ ]] &&
    [ -n "$want" ] && [ "$have" = "$want" ] &&
    [ -d "$REPO_ROOT/vendor/sparkle/Sparkle.framework" ] && [ -x "$SPARKLE_BIN/sign_update" ] &&
    [ -x "$SPARKLE_BIN/generate_keys" ]; then
    pf_ok "Sparkle $have from the locked archive in vendor/sparkle"
  else
    pf_fail "vendor/sparkle is not the locked Sparkle ${want:-?} (vendor/sparkle.lock one SHA-256): run scripts/fetch-sparkle.sh"
  fi
  lock_bin="$(awk '$2 == "bin/agent-browser-darwin-arm64" {print $1}' "$REPO_ROOT/vendor/agent-browser.lock" 2> /dev/null || true)"
  if grep -Eq '^[0-9a-f]{64}  agent-browser-[0-9.]+\.tgz$' "$REPO_ROOT/vendor/agent-browser.lock" 2> /dev/null &&
    [[ "$lock_bin" =~ ^[0-9a-f]{64}$ ]] && [ -f "$REPO_ROOT/vendor/agent-browser/agent-browser" ] &&
    [ "$(shasum -a 256 "$REPO_ROOT/vendor/agent-browser/agent-browser" | awk '{print $1}')" = "$lock_bin" ]; then
    pf_ok "agent-browser in vendor/agent-browser matches vendor/agent-browser.lock"
  else
    pf_fail "vendor/agent-browser does not match vendor/agent-browser.lock: run scripts/fetch-agent-browser.sh --locked"
  fi
}

# The React page's committed files are what browser/webui builds from its sources with the locked
# packages: SOURCES holds only their hashes, so a file changed together with its hash shows here.
preflight_webui() {
  local dir="$BROWSER_DIR/webui" out="$1/webui"
  if (cd "$dir" && pnpm install --frozen-lockfile && pnpm check) > "$out" 2>&1; then
    pf_ok "the React page's files are what browser/webui builds (pnpm check)"
  else
    pf_fail "the React page's files are not what browser/webui builds: run pnpm install --frozen-lockfile and pnpm check there: $(tail -3 "$out" | tr '\n' ' ')"
  fi
}

# GitHub Pages serves the gh-pages branch's root, over enforced HTTPS, at <owner>.github.io/<repo>/.
preflight_pages() {
  local slug="$1" tmp expected why
  tmp="$(mktemp -d)"
  expected="$(feed_url)"
  expected="${expected%"$APPCAST_FILE"}"
  if ! gh api "repos/$slug/pages" > "$tmp/pages.json" 2> "$tmp/err"; then
    pf_fail "GitHub Pages is off: repository Settings > Pages > Deploy from a branch, $PAGES_BRANCH, / (root), then Enforce HTTPS"
  elif why="$(python3 -I - "$tmp/pages.json" "$PAGES_BRANCH" "$expected" << 'PY'
import json, sys

pages = json.load(open(sys.argv[1]))
branch, expected = sys.argv[2], sys.argv[3]
source = pages.get("source") or {}
problems = []
if pages.get("build_type") not in (None, "legacy"):
    problems.append(f"it is built by {pages.get('build_type')}, not deployed from a branch")
if source.get("branch") != branch or source.get("path") != "/":
    problems.append(f"its source is {source.get('branch')} {source.get('path')}, not {branch} / (root)")
if pages.get("https_enforced") is not True:
    problems.append("Enforce HTTPS is off")
if (pages.get("html_url") or "").lower() != expected.lower():
    problems.append(f"it is served at {pages.get('html_url')}, not {expected} (no custom domain)")
print("; ".join(problems))
PY
  )" && [ -z "$why" ]; then
    pf_ok "GitHub Pages serves $PAGES_BRANCH at $expected over enforced HTTPS"
  else
    pf_fail "GitHub Pages: ${why:-could not read its settings} (Settings > Pages: Deploy from a branch, $PAGES_BRANCH, / (root), Enforce HTTPS)"
  fi
  rm -rf "$tmp"
}

# The feed kind's update key: sign_update signs with it from the keychain, and the committed
# public key file is its public half. A rehearsal key is its own key (its own keychain account),
# never the real one. Never creates a key: a person runs generate_keys.
preflight_update_key() {
  local tmp="$1" file name sig key want what account="" make
  file="$(public_key_file)"
  name="browser/release/$(basename "$file")"
  if [ "${FEED_KIND:-production}" = rehearsal ]; then
    what="the rehearsal update key (keychain account $REHEARSAL_KEY_ACCOUNT)"
    account="--account $REHEARSAL_KEY_ACCOUNT "
  else
    what="the update key"
  fi
  make="run vendor/sparkle/bin/generate_keys ${account}once (browser/release/README.md), answer the keychain prompt with Always Allow, and put the public key it prints in $name"
  printf 'pegboard release preflight\n' > "$tmp/update"
  if [ -x "$SPARKLE_BIN/sign_update" ] && sig="$(update_key_tool sign_update -p "$tmp/update" 2> /dev/null)" &&
    [ -n "$sig" ]; then
    pf_ok "sign_update signs with $what"
  else
    pf_fail "sign_update cannot sign with $what in the keychain: $make"
  fi
  want="$(tr -d '[:space:]' < "$file" 2> /dev/null || true)"
  key=""
  if [ -x "$SPARKLE_BIN/generate_keys" ]; then
    key="$(update_key_tool generate_keys -p 2> /dev/null | tr -d '[:space:]')" || key=""
  fi
  if [ -z "$want" ]; then
    pf_fail "$name is missing: $make"
  elif ! [[ "$want" =~ ^[A-Za-z0-9+/]{43}=$ ]]; then
    pf_fail "$name is not one EdDSA public key (base64, 44 characters)"
  elif [ "$key" != "$want" ]; then
    pf_fail "$name is not the public half of $what (vendor/sparkle/bin/generate_keys ${account}-p)"
  elif [ "${FEED_KIND:-production}" = rehearsal ] &&
    [ "$want" = "$(tr -d '[:space:]' < "$PUBLIC_KEY_FILE" 2> /dev/null || true)" ]; then
    pf_fail "$name is the real update key: a rehearsal needs its own key ($make)"
  else
    pf_ok "$name is $what"
  fi
}

# Checks everything a release needs and says, one line each, what to do about what is missing.
# Signs a small file with the identity and with the update key, so the keychain asks now.
preflight() {
  local n="${1:-}" tmp id="" slug="" max rel top
  PREFLIGHT_PROBLEMS=0
  tmp="$(mktemp -d)"

  if id="$(sign_identity 2> "$tmp/err")"; then
    pf_ok "one Developer ID Application identity (SHA-1 ${id:0:8}...)"
    cp /usr/bin/true "$tmp/probe"
    if codesign --force --timestamp -o runtime -s "$id" "$tmp/probe" > "$tmp/codesign.out" 2>&1 &&
      codesign --verify --strict "$tmp/probe" >> "$tmp/codesign.out" 2>&1; then
      pf_ok "codesign --timestamp -o runtime with it"
    else
      pf_fail "codesign with the identity failed (run preflight in a terminal and answer the keychain prompt with Always Allow): $(redact < "$tmp/codesign.out" | tail -3 | tr '\n' ' ')"
    fi
  else
    id=""
    pf_fail "$(sed 's/^error: //' "$tmp/err" | redact)"
    pf_fail "codesign: not tried without an identity"
  fi

  if xcrun notarytool history --keychain-profile "$NOTARY_PROFILE" > /dev/null 2>&1; then
    pf_ok "notarytool profile $NOTARY_PROFILE"
  else
    pf_fail "notarytool cannot use the profile $NOTARY_PROFILE: run xcrun notarytool store-credentials $NOTARY_PROFILE (browser/release/README.md)"
  fi

  preflight_update_key "$tmp"

  if gh auth status > /dev/null 2>&1; then
    pf_ok "gh is logged in"
    if slug="$(repo_slug 2> "$tmp/err")"; then
      preflight_pages "$slug"
    else
      slug=""
      pf_fail "$(cat "$tmp/err")"
    fi
  else
    pf_fail "gh is not logged in: run gh auth login"
  fi

  preflight_bundles
  preflight_webui "$tmp"

  if [ -z "$slug" ]; then
    pf_fail "N: the appcast was not read (needs gh)"
  elif ! max="$(appcast_max_n "$slug" 2> "$tmp/err")"; then
    pf_fail "N: could not read $(feed_path) on $PAGES_BRANCH: $(tr '\n' ' ' < "$tmp/err")"
  elif ! rel="$(released_max_n "$slug" 2> "$tmp/err")"; then
    pf_fail "N: could not list the GitHub releases (gh release list): $(tr '\n' ' ' < "$tmp/err")"
  elif [ "$max" = 0 ] && [ "$rel" -gt 0 ] && [ "${NEW_FEED:-0}" != 1 ]; then
    pf_fail "N: there is no $(feed_path) on $PAGES_BRANCH but GitHub has releases of it up to N=$rel: put the feed back from the history of $PAGES_BRANCH, or start a new feed with --new-feed"
  else
    top=$((max > rel ? max : rel))
    if [ -z "$n" ]; then
      pf_ok "the largest N so far is $top (appcast $max, releases $rel; next N: $((top + 1)))"
    elif [ "$n" -gt "$top" ]; then
      pf_ok "N=$n is above the largest N so far ($top: appcast $max, releases $rel)"
    else
      pf_fail "N=$n is not above the largest N so far ($top: appcast $max, releases $rel): use $((top + 1)) or more"
    fi
  fi

  rm -rf "$tmp"
  if [ "$PREFLIGHT_PROBLEMS" -eq 0 ]; then
    echo "preflight: PASS"
  else
    echo "preflight: $PREFLIGHT_PROBLEMS problem(s)"
    return 1
  fi
}

# ---- stages (each reads only what the stages before it made) ----
# CHANNEL, N, WORK and (canary) PEGBOARD_SRC are set by run_release.

stage_preflight() {
  preflight "$N"
}

stage_build() {
  acquire_build_lock "$(chromium_tag)" release-build ||
    die "target/rebase/build.lock is held ($(build_lock_owner)): one Chromium build at a time"
  "$SCRIPTS_DIR/build.sh" "$PEGBOARD_SRC" release || { release_build_lock; die "the release build failed"; }
  release_build_lock
  [ -d "$PEGBOARD_SRC/$(out_dir_for release)/Pegboard.app" ] || die "the release build has no Pegboard.app"
}

# ---- package (phase 3c design, "묶기", "서명") ----

# Sets DISPLAY_VERSION, BUNDLE_VERSION and TAG of build N of the tree's Chromium version.
release_versions() {
  local json
  json="$(python3 -I "$SCRIPTS_DIR/appcast.py" version --chromium "$(chromium_tag)" --n "$N")" ||
    die "no version numbers for N=$N"
  DISPLAY_VERSION="$(python3 -I -c 'import json,sys; print(json.load(sys.stdin)["display"])' <<< "$json")"
  BUNDLE_VERSION="$(python3 -I -c 'import json,sys; print(json.load(sys.stdin)["bundle_version"])' <<< "$json")"
  TAG="$(python3 -I -c 'import json,sys; print(json.load(sys.stdin)["tag"])' <<< "$json")"
}

# The app's SUFeedURL: the appcast on GitHub Pages, or the rehearsal feed beside it.
release_feed_url() {
  local url
  url="$(feed_url)" || exit 1
  if [ "${FEED_KIND:-production}" = rehearsal ]; then
    url="${url%"$APPCAST_FILE"}rehearsal/$APPCAST_FILE"
  fi
  echo "$url"
}

# Writes the identity's team ID to <file> (in a private directory of the caller): read from a
# probe signed with the identity, never printed.
identity_team_to() {
  local id="$1" file="$2" dir team
  dir="$(dirname "$file")"
  cp /usr/bin/true "$dir/team-probe"
  codesign --force --timestamp -s "$id" "$dir/team-probe" > /dev/null 2>&1 ||
    die "codesign with the identity failed (run release.sh preflight in a terminal first)"
  team="$(codesign -dv "$dir/team-probe" 2>&1 | sed -n 's/^TeamIdentifier=//p')"
  rm -f "$dir/team-probe"
  [[ "$team" =~ ^[A-Z0-9]{10}$ ]] || die "could not read the identity's team"
  printf '%s\n' "$team" > "$file"
}

# Info.plist of the app (phase 3c design, "묶기"): versions and exactly the Sparkle keys of the table,
# and PegboardUpdateStatus: the upstream releases now (phase 3d design, "구버전 경고"), the outdated
# notice's baseline until the app reads a newer signed feed. No lookup, no package.
write_info_plist() {
  local app="$1" feed="$2" key status
  key="$(update_public_key)" || exit 1
  python3 -I "$SCRIPTS_DIR/release_check.py" plist-write "$app/Contents/Info.plist" \
    "$BUNDLE_VERSION" "$DISPLAY_VERSION" "$feed" "$key"
  status="$(upstream_status_now)" ||
    die "cannot look the upstream releases up (upstream.py): the app's update status would be missing"
  python3 -I "$SCRIPTS_DIR/release_check.py" plist-status-write "$app/Contents/Info.plist" "$status"
}

# The feed status now: {"signedAt": <now>, "upstream": [...]} (upstream.py status).
upstream_status_now() {
  local now
  now="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  if [ -n "${PEGBOARD_UPSTREAM_FIXTURES:-}" ]; then
    python3 -I "$SCRIPTS_DIR/upstream.py" status --signed-at "$now" --fixtures "$PEGBOARD_UPSTREAM_FIXTURES"
  else
    python3 -I "$SCRIPTS_DIR/upstream.py" status --signed-at "$now"
  fi
}

# Writes the feed status now into every item of the appcast (before it is signed).
refresh_status() {
  local status
  status="$(upstream_status_now)" ||
    die "cannot look the upstream releases up (upstream.py): the feed's status cannot be refreshed; nothing is pushed"
  appcast_tool status --appcast "$1" --status "$status" ||
    die "appcast.py refused the status: nothing is pushed"
  STATUS_SIGNED_AT="$(json_get signedAt <<< "$status")"
  echo "feed status signed at $STATUS_SIGNED_AT"
}

check_info_plist() {
  local app="$1" feed="$2" key
  key="$(update_public_key)" || exit 1
  python3 -I "$SCRIPTS_DIR/release_check.py" plist-check "$app/Contents/Info.plist" \
    "$BUNDLE_VERSION" "$DISPLAY_VERSION" "$feed" "$key" "$(chromium_tag)"
}

# The entitlement files to sign with: the tree's, without the keys that need a provisioning
# profile (logged), and nothing outside the reviewed list (release_check.py).
make_entitlements() {
  local tree="$1" out="$2" f dropped
  mkdir -p "$out"
  for f in app-entitlements.plist helper-renderer-entitlements.plist helper-gpu-entitlements.plist; do
    [ -f "$tree/$f" ] || die "no $tree/$f"
    dropped="$(python3 -I "$SCRIPTS_DIR/release_check.py" entitlements "$tree/$f" "$out/$f")" ||
      die "the entitlements of $f need a look"
    echo "entitlements $f: kept $(plutil -convert json -o - "$out/$f" | python3 -I -c 'import json,sys; print(", ".join(sorted(json.load(sys.stdin))) or "none")'); dropped: ${dropped:-none}" | tr '\n' ' '
    echo
  done
}

# Checks a signed app (phase 3c design, "묶기" end). <team-file> holds the identity's team.
verify_app() {
  local app="$1" team_file="$2" feed="$3" out fw
  python3 -I "$SCRIPTS_DIR/release_check.py" bundle-layout "$app"
  if ! out="$(codesign --verify --strict --deep -vv "$app" 2>&1)"; then
    printf '%s\n' "$out" | redact >&2
    die "codesign --verify --strict --deep failed"
  fi
  printf '%s\n' "$out" | redact | tail -2
  python3 -I "$SCRIPTS_DIR/release_check.py" signatures "$app" "$team_file" > "$WORK/signatures.txt" ||
    { grep -v '^ok ' "$WORK/signatures.txt" >&2; die "not every Mach-O is signed for release (see $WORK/signatures.txt)"; }
  tail -1 "$WORK/signatures.txt"
  check_info_plist "$app" "$feed"
  check_no_test_hooks "$app"
  echo "Info.plist, layout and test hooks: ok"
}

# Neither the browser framework nor pegboard has the test hooks' names in it: the release build
# compiles them out (pegboard_test_hooks = false; PEGBOARD_RELEASE_VERSION for pegboard).
check_no_test_hooks() {
  local app="$1" fw
  fw="$(find "$app/Contents/Frameworks" -maxdepth 1 -name '* Framework.framework' | head -1)"
  [ -n "$fw" ] || die "no browser framework"
  if LC_ALL=C grep -aq PEGBOARD_TEST_DIALOG_ANSWER "$fw/Versions/Current/$(basename "$fw" .framework)"; then
    die "the browser framework has the dialog test hooks (not a release build?)"
  fi
  if LC_ALL=C grep -aq PEGBOARD_TEST "$app/Contents/Helpers/pegboard"; then
    die "Helpers/pegboard has the daemon's test hooks (not built with PEGBOARD_RELEASE_VERSION?)"
  fi
}

# What only runs on the signed binaries: pegboard says its version, agent-browser starts under
# the hardened runtime, and Sparkle's Autoupdate runs its own code (not killed at launch for an
# entitlement; with no arguments it exits 1).
run_signed_tools() {
  local app="$1" got rc
  got="$("$app/Contents/Helpers/pegboard" --version)" || die "the signed pegboard does not run"
  [ "$got" = "pegboard $DISPLAY_VERSION" ] || die "the signed pegboard says '$got', not 'pegboard $DISPLAY_VERSION'"
  "$app/Contents/Helpers/agent-browser" --version > /dev/null || die "the signed agent-browser does not run"
  rc=0
  "$app/Contents/Frameworks/Sparkle.framework/Versions/B/Autoupdate" > /dev/null 2>&1 || rc=$?
  [ "$rc" -eq 1 ] || die "the signed Sparkle Autoupdate exited $rc, not 1 (killed at launch?)"
  echo "signed tools run: $got, agent-browser, Autoupdate (exit 1 without arguments)"
}

stage_package() {
  local built app="$WORK/Pegboard.app" id feed bin got private start
  built="$PEGBOARD_SRC/$(out_dir_for release)/Pegboard.app"
  [ -d "$built" ] || die "no $built (the build stage)"
  release_versions
  feed="$(release_feed_url)"
  echo "package $DISPLAY_VERSION (CFBundleVersion $BUNDLE_VERSION, ${FEED_KIND:-production} feed $feed)"
  [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$built/Contents/Info.plist")" = "$(chromium_tag)" ] ||
    die "the release build is not Chromium $(chromium_tag)"
  id="$(sign_identity)"
  private="$(mktemp -d)"
  # shellcheck disable=SC2064 # the path is fixed now
  trap "rm -rf '$private'" EXIT
  identity_team_to "$id" "$private/team"
  start="$(date +%s)"
  # Anything notarized before belongs to another app.
  rm -rf "$WORK/notary" "$WORK/Pegboard.app" "$WORK/Pegboard-"*.dmg* "$WORK/dmg-root"

  bin="$(cargo_release_build "$DISPLAY_VERSION")"
  got="$("$bin" --version)"
  [ "$got" = "pegboard $DISPLAY_VERSION" ] || die "the release pegboard says '$got', not 'pegboard $DISPLAY_VERSION'"
  echo "built $got"

  "$REPO_ROOT/scripts/fetch-agent-browser.sh" --locked
  "$REPO_ROOT/scripts/fetch-sparkle.sh"
  "$BROWSER_DIR/release/crate-notices.sh" "$WORK/crate-notices" "$bin"
  "$BROWSER_DIR/release/notices.sh" "$WORK" "$WORK/crate-notices"

  ditto "$built" "$app"
  mkdir -p "$app/Contents/Helpers"
  install -m 0755 "$bin" "$app/Contents/Helpers/pegboard"
  install -m 0755 "$REPO_ROOT/vendor/agent-browser/agent-browser" "$app/Contents/Helpers/agent-browser"
  ditto "$REPO_ROOT/vendor/sparkle/Sparkle.framework" "$app/Contents/Frameworks/Sparkle.framework"
  # The app is not sandboxed: Sparkle's XPC services are not needed (Sparkle's documentation).
  rm -rf "$app/Contents/Frameworks/Sparkle.framework/Versions/B/XPCServices" \
    "$app/Contents/Frameworks/Sparkle.framework/XPCServices"
  ditto "$WORK/Notices" "$app/Contents/Resources/Notices"
  write_info_plist "$app" "$feed"

  make_entitlements "$PEGBOARD_SRC/chrome/app" "$WORK/entitlements"
  "$SCRIPTS_DIR/release-sign.sh" "$app" "$id" "$WORK/entitlements"
  echo "signed in $(($(date +%s) - start)) s (from the start of package)"
  verify_app "$app" "$private/team" "$feed"
  run_signed_tools "$app"
  # Gatekeeper's view before notarization (informational: notarize checks it for real).
  spctl -a -t exec -vv "$app" 2>&1 | redact || true
  rm -rf "$private"
  trap - EXIT
  echo "package: $app ($(du -sh "$app" | awk '{print $1}'), $(($(date +%s) - start)) s)"
}

# ---- notarize and dmg (phase 3c design, "공증과 DMG") ----

# The CDHash of a signed file or bundle: what a notarization ticket is for.
cdhash() {
  codesign -dvvv "$1" 2>&1 | sed -n 's/^CDHash=//p' | head -1
}

json_field() {
  python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1])).get(sys.argv[2], ""))' "$1" "$2"
}

notary_status() {
  local id="$1" out="$2"
  xcrun notarytool info "$id" --keychain-profile "$NOTARY_PROFILE" --output-format json > "$out" 2> /dev/null ||
    { echo ""; return 0; }
  json_field "$out" status
}

# notarize_file <file> <name> <cdhash> <code>: has Apple notarize <file> (a zip of the app, or
# the DMG). The submission ID is kept in notary/<name>.json with the CDHash it is for: a
# submission of the same code that Apple already accepted is not made again, once <code> (the
# app or the DMG) still verifies (codesign --verify --strict --deep). Anything but Accepted
# stops, with Apple's log in notary/<name>-log.json (kept for Accepted too: it lists warnings).
notarize_file() {
  local file="$1" name="$2" key="$3" code="$4" dir="$WORK/notary" id="" status="" start out
  mkdir -p "$dir"
  if [ -f "$dir/$name.json" ] && [ "$(cat "$dir/$name.cdhash" 2> /dev/null)" = "$key" ]; then
    if ! out="$(codesign --verify --strict --deep "$code" 2>&1)"; then
      printf '%s\n' "$out" | redact >&2
      die "$code does not verify (codesign --verify --strict --deep): run the package stage again"
    fi
    id="$(json_field "$dir/$name.json" id)"
    status="$(notary_status "$id" "$dir/$name-info.json")"
    echo "notary $name: submission $id is ${status:-unknown}"
  fi
  if [ -z "$id" ] || { [ "$status" != Accepted ] && [ "$status" != "In Progress" ]; }; then
    start="$(date +%s)"
    xcrun notarytool submit "$file" --keychain-profile "$NOTARY_PROFILE" --output-format json \
      > "$dir/$name.json" || die "notarytool submit failed ($name)"
    printf '%s\n' "$key" > "$dir/$name.cdhash"
    id="$(json_field "$dir/$name.json" id)"
    [ -n "$id" ] || die "notarytool submit gave no submission ID ($name)"
    echo "notary $name: submitted $id ($(($(date +%s) - start)) s upload)"
    status="In Progress"
  fi
  if [ "$status" != Accepted ]; then
    start="$(date +%s)"
    xcrun notarytool wait "$id" --keychain-profile "$NOTARY_PROFILE" > /dev/null 2>&1 || true
    status="$(notary_status "$id" "$dir/$name-info.json")"
    echo "notary $name: $id is ${status:-unknown} after $(($(date +%s) - start)) s waiting"
  fi
  xcrun notarytool log "$id" --keychain-profile "$NOTARY_PROFILE" "$dir/$name-log.json" > /dev/null 2>&1 || true
  [ "$status" = Accepted ] ||
    die "notarization of $name is '${status:-unknown}', not Accepted: Apple's log is in $dir/$name-log.json"
  if [ -f "$dir/$name-log.json" ]; then
    echo "notary $name log: $(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d.get("status"), "-", len(d.get("issues") or []), "issue(s)")' "$dir/$name-log.json")"
  fi
}

stage_notarize() {
  local app="$WORK/Pegboard.app" out
  [ -d "$app" ] || die "no $app (the package stage)"
  rm -f "$WORK/Pegboard.zip"
  ditto -c -k --keepParent "$app" "$WORK/Pegboard.zip"
  notarize_file "$WORK/Pegboard.zip" app "$(cdhash "$app")" "$app"
  rm -f "$WORK/Pegboard.zip"
  xcrun stapler staple "$app" > /dev/null || die "stapler staple failed (app)"
  xcrun stapler validate "$app" || die "stapler validate failed (app)"
  out="$(spctl -a -t exec -vv "$app" 2>&1)" || { printf '%s\n' "$out" | redact >&2; die "spctl rejects the app"; }
  printf '%s\n' "$out" | redact
  grep -q "source=Notarized Developer ID" <<< "$out" || die "spctl does not say Notarized Developer ID"
}

# make_dmg <app> <dmg>: a compressed (ULFO) image with the app and an Applications link.
make_dmg() {
  local app="$1" dmg="$2" root
  root="$(dirname "$dmg")/dmg-root"
  rm -rf "$root" "$dmg"
  mkdir -p "$root"
  ditto "$app" "$root/$(basename "$app")"
  ln -s /Applications "$root/Applications"
  hdiutil create -quiet -volname Pegboard -fs HFS+ -format ULFO -srcfolder "$root" "$dmg" ||
    die "hdiutil create failed"
  rm -rf "$root"
}

# dmg_check <dmg> [codesign]: the image holds exactly the app and the Applications link (and,
# with codesign, the app inside is valid and stapled).
dmg_check() {
  local dmg="$1" deep="${2:-}" mnt rc=0 entries out
  mnt="$(mktemp -d)"
  hdiutil attach -quiet -nobrowse -noautoopen -readonly -mountpoint "$mnt" "$dmg" || die "cannot attach $dmg"
  entries="$(cd "$mnt" && find . -mindepth 1 -maxdepth 1 ! -name '.*' | LC_ALL=C sort | tr '\n' ' ')"
  if [ "$entries" != "./Applications ./Pegboard.app " ]; then
    echo "error: the DMG holds: $entries" >&2
    rc=1
  elif [ "$(readlink "$mnt/Applications")" != /Applications ]; then
    echo "error: Applications is not a link to /Applications" >&2
    rc=1
  elif [ -n "$deep" ]; then
    if ! out="$(codesign --verify --strict --deep "$mnt/Pegboard.app" 2>&1)"; then
      printf '%s\n' "$out" | redact >&2
      rc=1
    fi
    xcrun stapler validate -q "$mnt/Pegboard.app" > /dev/null 2>&1 || { echo "error: the app in the DMG is not stapled" >&2; rc=1; }
  fi
  hdiutil detach -quiet "$mnt" || hdiutil detach -quiet -force "$mnt" || true
  rmdir "$mnt" 2> /dev/null || true
  return "$rc"
}

# The CDHash of Pegboard.app inside a DMG.
dmg_app_cdhash() {
  local dmg="$1" mnt hash
  mnt="$(mktemp -d)"
  hdiutil attach -quiet -nobrowse -noautoopen -readonly -mountpoint "$mnt" "$dmg" || { rmdir "$mnt"; return 1; }
  hash="$(cdhash "$mnt/Pegboard.app")"
  hdiutil detach -quiet "$mnt" || hdiutil detach -quiet -force "$mnt" || true
  rmdir "$mnt" 2> /dev/null || true
  echo "$hash"
}

# dmg_reusable <dmg> <app>: the DMG is signed, its notarization is on record for its CDHash, and
# the app inside it is <app> (same CDHash): a DMG of another package is never kept.
dmg_reusable() {
  local dmg="$1" app="$2" key inner
  [ -f "$dmg" ] || return 1
  key="$(cdhash "$dmg")"
  [ -n "$key" ] && [ "$(cat "$WORK/notary/dmg.cdhash" 2> /dev/null)" = "$key" ] || return 1
  inner="$(dmg_app_cdhash "$dmg")" || return 1
  [ -n "$inner" ] && [ "$inner" = "$(cdhash "$app")" ]
}

stage_dmg() {
  local app="$WORK/Pegboard.app" dmg id key out
  [ -d "$app" ] || die "no $app (the package stage)"
  xcrun stapler validate -q "$app" > /dev/null 2>&1 || die "the app is not stapled (the notarize stage)"
  release_versions
  dmg="$WORK/Pegboard-$DISPLAY_VERSION.dmg"
  # A DMG of this app that Apple already accepted (resumed) is kept; anything else is made again.
  if dmg_reusable "$dmg" "$app"; then
    echo "dmg: keeping $dmg (its notarization is on record)"
  else
    make_dmg "$app" "$dmg"
    id="$(sign_identity)"
    codesign --force --timestamp -s "$id" "$dmg" > /dev/null 2>&1 || die "codesign of the DMG failed"
  fi
  dmg_check "$dmg" codesign || die "the DMG is not what it should be"
  key="$(cdhash "$dmg")"
  [ -n "$key" ] || die "the DMG is not signed"
  notarize_file "$dmg" dmg "$key" "$dmg"
  xcrun stapler staple "$dmg" > /dev/null || die "stapler staple failed (DMG)"
  xcrun stapler validate "$dmg" || die "stapler validate failed (DMG)"
  out="$(spctl -a -t open --context context:primary-signature -vv "$dmg" 2>&1)" ||
    { printf '%s\n' "$out" | redact >&2; die "spctl rejects the DMG"; }
  printf '%s\n' "$out" | redact
  grep -q "source=Notarized Developer ID" <<< "$out" || die "spctl does not say Notarized Developer ID (DMG)"
  (cd "$WORK" && shasum -a 256 "$(basename "$dmg")" > "$(basename "$dmg").sha256")
  echo "dmg: $dmg ($(du -h "$dmg" | awk '{print $1}')), sha256 $(awk '{print $1}' "$dmg.sha256")"
}

# ---- publish and promote (phase 3c design, "appcast와 게시") ----
# Nothing reaches GitHub before every local check passed; each change on GitHub goes through
# on_github, which --dry-run turns into a printed line. The update key is used only through
# sign_update (from the keychain; never exported, never on a command line).

DRY_RUN=0
# --new-feed: a missing feed may be started again although GitHub has releases of it.
NEW_FEED=0
# Seconds between two reads of the appcast on GitHub Pages while publish waits for it.
PAGES_POLL_SECS=15

on_github() {
  if [ "$DRY_RUN" = 1 ]; then
    echo "dry-run: would run: $*"
  else
    "$@"
  fi
}

dry_run_note() {
  if [ "$DRY_RUN" = 1 ]; then
    echo " (dry run)"
  fi
}

appcast_tool() {
  python3 -I "$SCRIPTS_DIR/appcast.py" "$@"
}

file_sha() {
  shasum -a 256 "$1" | awk '{print $1}'
}

# fetch_https <url> <file>: a public download, over HTTPS only (no redirect to anything else).
fetch_https() {
  curl --proto =https --proto-redir =https --tlsv1.2 -fsSL --retry 3 -H "Cache-Control: no-cache" \
    -o "$2" "$1"
}

# json_get <name>: one field of the JSON object on standard input.
json_get() {
  python3 -I -c 'import json,sys; v=json.load(sys.stdin)[sys.argv[1]]; print("" if v is None else v)' "$1"
}

# A fresh copy of the gh-pages branch as GitHub has it, at $WORK/pages (detached: what is
# pushed is a fast-forward of origin's branch or nothing). It is a git worktree of this
# repository: pages_remove takes it away after the stage (and from an EXIT trap when a stage
# dies; bash runs no EXIT trap when a pipeline's subshell simply ends), keeping the appcast it
# last held as $WORK/appcast.last.xml, so worktrees do not pile up.
pages_checkout() {
  local dir="$WORK/pages"
  trap pages_remove EXIT
  git -C "$REPO_ROOT" fetch -q origin "+refs/heads/$PAGES_BRANCH:refs/remotes/origin/$PAGES_BRANCH" ||
    die "git fetch origin $PAGES_BRANCH failed"
  if [ -e "$dir" ]; then
    git -C "$REPO_ROOT" worktree remove --force "$dir" 2> /dev/null || rm -rf "$dir"
  fi
  git -C "$REPO_ROOT" worktree prune
  git -C "$REPO_ROOT" worktree add -q --detach "$dir" "origin/$PAGES_BRANCH" > /dev/null ||
    die "git worktree add of $PAGES_BRANCH failed"
}

# Removes $WORK/pages (pages_checkout's worktree), keeping its appcast as $WORK/appcast.last.xml.
pages_remove() {
  local dir="${WORK:-}/pages"
  [ -n "${WORK:-}" ] && [ -e "$dir" ] || return 0
  if [ -f "$dir/$(feed_path)" ]; then
    cp "$dir/$(feed_path)" "$WORK/appcast.last.xml" 2> /dev/null || true
  fi
  git -C "$REPO_ROOT" worktree remove --force "$dir" 2> /dev/null || rm -rf "$dir"
  git -C "$REPO_ROOT" worktree prune 2> /dev/null || true
}

# The appcast on gh-pages as it is now, before anything is added to it: signed by the update
# key and following every rule. Publishing never builds on a feed it cannot vouch for.
verify_current_feed() {
  local file="$1" feed="$2" slug="$3" rel
  rel="$(released_max_n "$slug" "$N")" || die "gh release list failed"
  [ "$rel" -lt "$N" ] || die "N=$N is not above N=$rel of the GitHub releases: use a larger N"
  if [ ! -f "$file" ]; then
    if [ "$rel" -gt 0 ] && [ "${NEW_FEED:-0}" != 1 ]; then
      die "there is no $(feed_path) on $PAGES_BRANCH but GitHub has releases of it up to N=$rel: put the feed back from the history of $PAGES_BRANCH, or start a new feed with --new-feed"
    fi
    echo "no $(feed_path) on $PAGES_BRANCH yet: a new feed"
    return 0
  fi
  update_key_tool sign_update --verify "$file" > /dev/null 2>&1 ||
    die "the appcast on $PAGES_BRANCH is not signed by the update key (sign_update --verify): look at it before publishing"
  appcast_tool check --appcast "$file" --feed-url "$feed" --slug "$slug" --signed ||
    die "the appcast on $PAGES_BRANCH breaks the appcast rules: look at it before publishing"
}

# sign_feed <file> <feed> <slug>: signs the appcast appcast.py just wrote (any write leaves it
# unsigned) with the feed kind's update key, verifies the signature, and checks that signing
# changed no byte before the signature.
sign_feed() {
  local file="$1" feed="$2" slug="$3" unsigned="$WORK/appcast.unsigned.xml"
  cp "$file" "$unsigned"
  # Without --disable-signing-warning sign_update writes the XML again (a warning comment, its
  # own serialization); with it, it only appends the signature: the bytes before it stay the
  # ones appcast.py wrote, which check --expect compares.
  update_key_tool sign_update --disable-signing-warning "$file" > /dev/null ||
    die "sign_update could not sign the appcast"
  update_key_tool sign_update --verify "$file" > /dev/null 2>&1 ||
    die "the signed appcast does not verify (sign_update --verify): nothing is pushed"
  appcast_tool check --appcast "$file" --feed-url "$feed" --slug "$slug" --signed --expect "$unsigned" ||
    die "the signed appcast fails the check: nothing is pushed"
  echo "appcast signed and checked: $(feed_path)"
}

# push_feed <message>: commits the appcast in $WORK/pages and pushes it (a fast-forward only),
# then records the pushed commit and its status's signedAt (feed_record_file).
push_feed() {
  local dir="$WORK/pages" signed
  git -C "$dir" add -- "$(feed_path)"
  git -C "$dir" commit -q -m "$1" || die "git commit on $PAGES_BRANCH failed"
  on_github git -C "$dir" push -q origin "HEAD:refs/heads/$PAGES_BRANCH" ||
    die "git push to $PAGES_BRANCH failed (did it change meanwhile? run the stage again)"
  if [ "$DRY_RUN" != 1 ]; then
    signed="${STATUS_SIGNED_AT:-}"
    mkdir -p "$(dirname "$(feed_record_file)")"
    printf '%s %s\n' "$(git -C "$dir" rev-parse HEAD)" "${signed:-none}" > "$(feed_record_file)"
  fi
}

# Where the last pushed feed of this kind is recorded: "<gh-pages commit> <status signedAt>".
feed_record_file() {
  echo "$REPO_ROOT/target/release-pegboard/feed-${FEED_KIND:-production}.last"
}

# wait_for_pages <url> <file>: GitHub Pages serves exactly <file> at <url>, within PAGES_WAIT_SECS.
wait_for_pages() {
  local url="$1" file="$2" start tmp
  if [ "$DRY_RUN" = 1 ]; then
    echo "dry-run: would wait until $url serves $(feed_path) as pushed"
    return 0
  fi
  start="$(date +%s)"
  tmp="$(mktemp -d)"
  while :; do
    if fetch_https "$url" "$tmp/served" 2> /dev/null && cmp -s "$tmp/served" "$file"; then
      echo "GitHub Pages serves the new appcast ($(($(date +%s) - start)) s)"
      rm -rf "$tmp"
      return 0
    fi
    if [ $(($(date +%s) - start)) -ge "$PAGES_WAIT_SECS" ]; then
      rm -rf "$tmp"
      die "$url does not serve the pushed appcast after $PAGES_WAIT_SECS s (Pages build or cache): run the stage again to look again"
    fi
    sleep "$PAGES_POLL_SECS"
  done
}

# dmg_app_facts <dmg> <dir>: copies the Info.plist of the app inside the DMG to <dir>/Info.plist
# and lists its Notices in <dir>/notices.txt (what is published, not the work copy of the app).
dmg_app_facts() {
  local dmg="$1" dir="$2" mnt rc=0
  mnt="$(mktemp -d)"
  hdiutil attach -quiet -nobrowse -noautoopen -readonly -mountpoint "$mnt" "$dmg" || die "cannot attach $dmg"
  cp "$mnt/Pegboard.app/Contents/Info.plist" "$dir/Info.plist" || rc=1
  (cd "$mnt/Pegboard.app/Contents/Resources/Notices" && find . -type f | sed 's|^\./||' | LC_ALL=C sort) \
    > "$dir/notices.txt" || rc=1
  hdiutil detach -quiet "$mnt" || hdiutil detach -quiet -force "$mnt" || true
  rmdir "$mnt" 2> /dev/null || true
  [ "$rc" -eq 0 ] || die "the DMG's app has no Info.plist or Notices"
}

plist_value() {
  /usr/libexec/PlistBuddy -c "Print :$2" "$1" 2> /dev/null
}

# write_notes <file> <sha> <notices-list>: the release's notes on GitHub.
write_notes() {
  local file="$1" sha="$2" notices="$3"
  {
    echo "Pegboard $DISPLAY_VERSION (${FEED_KIND:-production} build $N, canary)."
    echo
    echo "- Chromium $(chromium_tag)"
    echo "- CFBundleVersion $BUNDLE_VERSION"
    echo "- SHA-256 of Pegboard-$DISPLAY_VERSION.dmg: \`$sha\`"
    echo "- Signed with a Developer ID and notarized by Apple. Installed apps take it as an update only with a valid EdDSA signature from the app's update key (Sparkle)."
    echo
    echo "License notices are in the app, Pegboard.app/Contents/Resources/Notices:"
    echo
    sed 's/^/- /' "$notices"
    echo
    echo "Chromium and its third-party code: chrome://credits in the app."
  } > "$file"
}

# publish_release <slug> <dmg> <sha> <url>: the GitHub release $TAG with the DMG as its asset
# (a pre-release), then the asset downloaded again from its public URL must be the same bytes.
# A release of $TAG that is already there (a stage run again) must already hold these bytes.
publish_release() {
  local slug="$1" dmg="$2" sha="$3" url="$4" tmp target title="$DISPLAY_VERSION"
  tmp="$(mktemp -d)"
  if gh release view "$TAG" --json tagName > /dev/null 2> "$tmp/err"; then
    echo "release $TAG is already on GitHub: checking its asset"
  elif grep -qi "not found" "$tmp/err"; then
    git -C "$REPO_ROOT" fetch -q origin || die "git fetch origin failed"
    target="$(git -C "$REPO_ROOT" rev-parse HEAD)"
    [ -n "$(git -C "$REPO_ROOT" branch -r --contains "$target" 2> /dev/null)" ] ||
      die "the commit $target is not on GitHub: push it first (the release tag points at it)"
    if [ "${FEED_KIND:-production}" = rehearsal ]; then
      title="rehearsal $DISPLAY_VERSION"
    fi
    on_github gh release create "$TAG" "$dmg" --prerelease --title "$title" \
      --notes-file "$WORK/notes.md" --target "$target" ||
      die "gh release create failed (a draft may be left: look at the repository's releases)"
  else
    cat "$tmp/err" >&2
    die "gh release view $TAG failed"
  fi
  if [ "$DRY_RUN" = 1 ] && ! gh release view "$TAG" --json tagName > /dev/null 2>&1; then
    echo "dry-run: would download $url and compare its SHA-256 with $sha"
  else
    fetch_https "$url" "$tmp/asset" || die "cannot download $url"
    [ "$(file_sha "$tmp/asset")" = "$sha" ] ||
      die "the asset at $url is not the DMG (SHA-256 $(file_sha "$tmp/asset"), not $sha): nothing is added to the feed"
    echo "the asset at $url is the DMG (SHA-256 $sha)"
  fi
  rm -rf "$tmp"
}

stage_publish() {
  local slug feed dmg sha out tmp sig length app_feed min_sys file url rc item_json new_item=1 pubkey
  release_versions
  slug="$(repo_slug)" || exit 1
  feed="$(release_feed_url)" || exit 1
  pubkey="$(update_public_key)" || exit 1
  if [ "${FEED_KIND:-production}" = rehearsal ]; then
    TAG="rehearsal-$TAG"
    [ "$(basename "$WORK")" = "rehearsal-$N" ] || die "the rehearsal feed takes only a rehearsal work directory"
  else
    case "$(basename "$WORK")" in
      rehearsal-*) die "a rehearsal build is never published to the real feed" ;;
    esac
  fi
  url="https://github.com/$slug/releases/download/$TAG/Pegboard-$DISPLAY_VERSION.dmg"
  dmg="$WORK/Pegboard-$DISPLAY_VERSION.dmg"
  echo "publish $DISPLAY_VERSION as $TAG to the ${FEED_KIND:-production} feed $feed$(dry_run_note)"

  # 1. The DMG is the one the dmg stage made, signed, notarized and stapled, with the app for
  #    this feed inside.
  [ -f "$dmg" ] && [ -f "$dmg.sha256" ] || die "no $dmg and its .sha256 (the dmg stage)"
  sha="$(file_sha "$dmg")"
  [ "$(awk '{print $1}' "$dmg.sha256")" = "$sha" ] ||
    die "$dmg is not the DMG the dmg stage made (its SHA-256 is not the one in $dmg.sha256)"
  xcrun stapler validate -q "$dmg" > /dev/null 2>&1 || die "the DMG is not stapled (the dmg stage)"
  out="$(spctl -a -t open --context context:primary-signature -vv "$dmg" 2>&1)" ||
    { printf '%s\n' "$out" | redact >&2; die "spctl rejects the DMG"; }
  grep -q "source=Notarized Developer ID" <<< "$out" || die "spctl does not say Notarized Developer ID (DMG)"
  dmg_check "$dmg" codesign || die "the DMG is not what it should be"
  tmp="$(mktemp -d)"
  dmg_app_facts "$dmg" "$tmp"
  python3 -I "$SCRIPTS_DIR/release_check.py" plist-check "$tmp/Info.plist" "$BUNDLE_VERSION" \
    "$DISPLAY_VERSION" "$feed" "$pubkey" "$(chromium_tag)" ||
    die "the app in the DMG is not build $N for the ${FEED_KIND:-production} feed $feed"
  app_feed="$(plist_value "$tmp/Info.plist" SUFeedURL)"
  min_sys="$(plist_value "$tmp/Info.plist" LSMinimumSystemVersion)" || die "the app has no LSMinimumSystemVersion"
  write_notes "$WORK/notes.md" "$sha" "$tmp/notices.txt"
  rm -rf "$tmp"

  # 2. The update's EdDSA signature (the feed kind's update key in the keychain, through
  #    sign_update).
  sig="$(update_key_tool sign_update -p "$dmg")" || die "sign_update could not sign the DMG"
  update_key_tool sign_update --verify "$dmg" "$sig" > /dev/null 2>&1 || die "the DMG's EdDSA signature does not verify"
  length="$(stat -f %z "$dmg")"

  # 3. The new appcast, made, signed and checked before anything is uploaded.
  pages_checkout
  file="$WORK/pages/$(feed_path)"
  verify_current_feed "$file" "$feed" "$slug"
  rc=0
  item_json="$(appcast_tool item --appcast "$file" --n "$N")" || rc=$?
  if [ "$rc" -eq 0 ]; then
    [ "$(json_get url <<< "$item_json") $(json_get length <<< "$item_json") $(json_get signature <<< "$item_json")" = "$url $length $sig" ] ||
      die "the appcast already has a different item N=$N (N only grows: use a new N)"
    echo "the appcast already has this item N=$N (run again): not adding it"
    new_item=0
  elif [ "$rc" -eq 3 ]; then
    mkdir -p "$(dirname "$file")"
    appcast_tool add --appcast "$file" --n "$N" --chromium "$(chromium_tag)" \
      --bundle-version "$BUNDLE_VERSION" --display "$DISPLAY_VERSION" --url "$url" --length "$length" \
      --ed-signature "$sig" --min-system "$min_sys" --channel "$CANARY_CHANNEL" \
      --app-feed-url "$app_feed" --feed-url "$feed" --slug "$slug" --keep "$APPCAST_KEEP" ||
      die "appcast.py refused the item: nothing is published"
    refresh_status "$file"
    sign_feed "$file" "$feed" "$slug"
  else
    die "cannot read the appcast on $PAGES_BRANCH"
  fi

  # 4. The release and its asset, downloaded again; 5. the feed; 6. the feed as Pages serves it.
  publish_release "$slug" "$dmg" "$sha" "$url"
  if [ "$new_item" -eq 1 ]; then
    push_feed "appcast: $DISPLAY_VERSION ($CANARY_CHANNEL)"
  fi
  wait_for_pages "$feed" "$file"
  if [ "$DRY_RUN" = 1 ]; then
    echo "dry run done: nothing changed on GitHub; the appcast it would push is $WORK/appcast.last.xml (kept when this ends)"
  else
    echo "published $DISPLAY_VERSION: $url"
  fi
}

# Build N, out as a canary, becomes stable: its exact bytes (the release asset must still be the
# bytes the canary item's EdDSA signature covers), the channel mark dropped from its item.
stage_promote() {
  local slug feed file item_json channel display url length sig tmp
  slug="$(repo_slug)" || exit 1
  feed="$(release_feed_url)" || exit 1
  pages_checkout
  file="$WORK/pages/$(feed_path)"
  [ -f "$file" ] || die "no $(feed_path) on $PAGES_BRANCH: nothing to promote"
  verify_current_feed "$file" "$feed" "$slug"
  item_json="$(appcast_tool item --appcast "$file" --n "$N")" ||
    die "no item N=$N in the appcast: promote makes a published canary stable"
  channel="$(json_get channel <<< "$item_json")"
  display="$(json_get display <<< "$item_json")"
  url="$(json_get url <<< "$item_json")"
  length="$(json_get length <<< "$item_json")"
  sig="$(json_get signature <<< "$item_json")"
  DISPLAY_VERSION="$display"
  TAG="v$display"
  echo "promote $display (N=$N) to stable$(dry_run_note)"
  gh release view "$TAG" --json tagName > /dev/null || die "no GitHub release $TAG"
  tmp="$(mktemp -d)"
  fetch_https "$url" "$tmp/asset" || die "cannot download $url"
  if [ "$(stat -f %z "$tmp/asset")" != "$length" ] ||
    ! update_key_tool sign_update --verify "$tmp/asset" "$sig" > /dev/null 2>&1; then
    die "the asset at $url is not the bytes the canary item signed: not promoting"
  fi
  echo "the asset at $url is the canary's bytes (SHA-256 $(file_sha "$tmp/asset"))"
  rm -rf "$tmp"
  if [ "$channel" = "$CANARY_CHANNEL" ]; then
    appcast_tool promote --appcast "$file" --n "$N" || die "appcast.py refused to promote N=$N"
    refresh_status "$file"
    sign_feed "$file" "$feed" "$slug"
    push_feed "appcast: $display (stable)"
  elif [ -z "$channel" ]; then
    echo "item N=$N is already stable in the appcast (run again)"
  else
    die "item N=$N has the channel '$channel'"
  fi
  wait_for_pages "$feed" "$file"
  on_github gh release edit "$TAG" --prerelease=false --latest || die "gh release edit $TAG failed"
  if [ "$DRY_RUN" = 0 ]; then
    echo "promoted $display to stable"
  fi
}

run_stages() {
  local from="$1" stages="$2" to="$3" s running=0 t0
  for s in $stages; do
    if [ "$s" = "$from" ]; then
      running=1
    fi
    [ "$running" -eq 1 ] || continue
    t0="$(date +%s)"
    echo "== $s ($(date '+%Y-%m-%d %H:%M:%S'))"
    "stage_$s"
    pages_remove
    if [ "$DRY_RUN" = 1 ]; then
      echo "== $s: dry run, not marked done"
      continue
    fi
    : > "$WORK/stages/$s.done"
    echo "== $s done ($(date '+%Y-%m-%d %H:%M:%S'), $(($(date +%s) - t0)) s)"
    if [ "$s" = "$to" ]; then
      echo "== stopping after $s (PEGBOARD_RELEASE_TO)"
      return 0
    fi
  done
}

run_release() {
  local stages from to s seen=0 seen_to=0 before=1
  CHANNEL="$1"
  N="$2"
  FEED_KIND="${3:-production}"
  case "$CHANNEL" in
    canary) stages="$CANARY_STAGES" ;;
    stable) stages="$STABLE_STAGES" ;;
  esac
  from="${PEGBOARD_RELEASE_FROM:-${stages%% *}}"
  for s in $stages; do
    if [ "$s" = "$from" ]; then
      seen=1
    fi
  done
  [ "$seen" -eq 1 ] || die "PEGBOARD_RELEASE_FROM=$from is not a stage of $CHANNEL ($stages)"
  to="${PEGBOARD_RELEASE_TO:-}"
  if [ -n "$to" ]; then
    seen=0
    for s in $stages; do
      if [ "$s" = "$from" ]; then
        seen=1
      fi
      if [ "$s" = "$to" ] && [ "$seen" -eq 1 ]; then
        seen_to=1
      fi
    done
    [ "$seen_to" -eq 1 ] || die "PEGBOARD_RELEASE_TO=$to is not a stage of $CHANNEL at or after $from ($stages)"
  fi
  if [ "$DRY_RUN" = 1 ] && [ "$from" != publish ] && [ "$from" != promote ]; then
    die "--dry-run runs only publish or promote: set PEGBOARD_RELEASE_FROM=publish"
  fi
  # Only build and package read the Chromium tree.
  if [ "$CHANNEL" = canary ] && { [ "$from" = preflight ] || [ "$from" = build ] || [ "$from" = package ]; }; then
    [ -n "${PEGBOARD_SRC:-}" ] || die "set PEGBOARD_SRC to the Chromium src directory"
    [ -d "$PEGBOARD_SRC" ] || die "PEGBOARD_SRC=$PEGBOARD_SRC is not a directory"
    PEGBOARD_SRC="$(cd "$PEGBOARD_SRC" && pwd)"
  fi
  if [ "$FEED_KIND" = rehearsal ]; then
    WORK="$REPO_ROOT/target/release-pegboard/rehearsal-$N"
  else
    WORK="$REPO_ROOT/target/release-pegboard/$N"
  fi
  mkdir -p "$WORK/stages"
  # The stages before the first one run must be done; it and the ones after it are not, until
  # they run again.
  for s in $stages; do
    if [ "$s" = "$from" ]; then
      before=0
    fi
    if [ "$before" -eq 1 ]; then
      [ -f "$WORK/stages/$s.done" ] ||
        die "PEGBOARD_RELEASE_FROM=$from needs the $s stage done first ($WORK/stages/$s.done is missing)"
    elif [ "$DRY_RUN" != 1 ]; then
      # A dry run neither marks nor unmarks: a real publish stays recorded as done.
      rm -f "$WORK/stages/$s.done"
    fi
  done
  echo "== release.sh $CHANNEL $N ($FEED_KIND feed) from $from${to:+ to $to}$(dry_run_note): $WORK" | tee -a "$WORK/release.log"
  run_stages "$from" "$stages" "$to" 2>&1 | tee -a "$WORK/release.log"
}

# ---- advisory (phase 3d design, "구버전 경고") ----

# The appcast's pegboard:status written again with the upstream releases now, signed and pushed:
# what the installed apps' outdated notice reads. Nothing else in the feed changes (appcast.py
# status refuses a signedAt that is not later). It publishes: the user's approval comes first.
cmd_advisory() {
  local slug feed file stamp
  slug="$(repo_slug)" || exit 1
  feed="$(release_feed_url)" || exit 1
  stamp="$(date -u +%Y%m%d-%H%M%S)"
  if [ "${FEED_KIND:-production}" = rehearsal ]; then
    WORK="$REPO_ROOT/target/release-pegboard/advisory-rehearsal-$stamp"
  else
    WORK="$REPO_ROOT/target/release-pegboard/advisory-$stamp"
  fi
  mkdir -p "$WORK"
  echo "advisory: the ${FEED_KIND:-production} feed $feed$(dry_run_note)" | tee -a "$WORK/release.log"
  {
    pages_checkout
    file="$WORK/pages/$(feed_path)"
    [ -f "$file" ] || die "no $(feed_path) on $PAGES_BRANCH: nothing to refresh"
    update_key_tool sign_update --verify "$file" > /dev/null 2>&1 ||
      die "the appcast on $PAGES_BRANCH is not signed by the update key (sign_update --verify): look at it first"
    appcast_tool check --appcast "$file" --feed-url "$feed" --slug "$slug" --signed ||
      die "the appcast on $PAGES_BRANCH breaks the appcast rules: look at it first"
    # Not a rolled-back feed: it has every release GitHub has, and it descends from the last
    # feed this machine pushed (whose status it signed later than).
    local max_n rel last
    max_n="$(appcast_tool max-n --appcast "$file")" || die "cannot read the appcast's N"
    rel="$(released_max_n "$slug")" || die "gh release list failed"
    [ "$max_n" -ge "$rel" ] ||
      die "the appcast's highest N ($max_n) is below the GitHub releases' ($rel): a rolled-back feed? look at $PAGES_BRANCH first"
    last="$(feed_record_file)"
    if [ -f "$last" ]; then
      local last_commit last_signed
      read -r last_commit last_signed < "$last"
      [[ "$last_commit" =~ ^[0-9a-f]{40}$ ]] || die "$last is not a feed record"
      git -C "$WORK/pages" merge-base --is-ancestor "$last_commit" HEAD 2> /dev/null ||
        die "$PAGES_BRANCH does not descend from the feed this machine last pushed ($last_commit): a rolled-back feed? look at it first"
    fi
    cp "$file" "$WORK/appcast.before.xml"
    refresh_status "$file"
    if [ -f "$last" ] && [[ ! "$STATUS_SIGNED_AT" > "$last_signed" ]]; then
      die "the new status ($STATUS_SIGNED_AT) is not later than the last one pushed ($last_signed)"
    fi
    appcast_tool only-status-differs --before "$WORK/appcast.before.xml" --after "$file" ||
      die "refreshing the status changed more than the status lines: nothing is pushed"
    sign_feed "$file" "$feed" "$slug"
    push_feed "appcast: status $STATUS_SIGNED_AT"
    wait_for_pages "$feed" "$file"
    if [ "$DRY_RUN" = 1 ]; then
      echo "dry run done: nothing changed on GitHub; the appcast it would push is $WORK/appcast.last.xml (kept when this ends)"
    else
      echo "advisory: pushed the feed status"
    fi
    pages_remove
  } 2>&1 | tee -a "$WORK/release.log"
}

main() {
  check_build_jobs
  # PEGBOARD_SRC from target/dev.env when the environment has none (phase 3d D13).
  load_dev_env
  [ $# -ge 1 ] || usage
  case "$1" in
    preflight)
      local pn=""
      shift
      [ -z "${PEGBOARD_RELEASE_FROM:-}" ] || die "PEGBOARD_RELEASE_FROM is for release.sh <canary|stable> <N>"
      FEED_KIND=production
      while [ $# -gt 0 ]; do
        case "$1" in
          --feed)
            [ "${2:-}" = rehearsal ] || usage
            FEED_KIND=rehearsal
            shift 2
            ;;
          --new-feed)
            NEW_FEED=1
            shift
            ;;
          *)
            [ -z "$pn" ] || usage
            check_n "$1"
            pn="$1"
            shift
            ;;
        esac
      done
      preflight "$pn"
      ;;
    advisory)
      shift
      FEED_KIND=production
      [ -z "${PEGBOARD_RELEASE_FROM:-}" ] || die "PEGBOARD_RELEASE_FROM is for release.sh <canary|stable> <N>"
      while [ $# -gt 0 ]; do
        case "$1" in
          --feed)
            [ "${2:-}" = rehearsal ] || usage
            FEED_KIND=rehearsal
            shift 2
            ;;
          --dry-run)
            DRY_RUN=1
            shift
            ;;
          *) usage ;;
        esac
      done
      cmd_advisory
      ;;
    canary | stable)
      local channel="$1" n="${2:-}" feed=production
      shift 2 || usage
      check_n "$n"
      while [ $# -gt 0 ]; do
        case "$1" in
          --feed)
            [ "$channel" = canary ] && [ "${2:-}" = rehearsal ] || usage
            feed=rehearsal
            shift 2
            ;;
          --dry-run)
            DRY_RUN=1
            shift
            ;;
          --new-feed)
            [ "$channel" = canary ] || usage
            NEW_FEED=1
            shift
            ;;
          *) usage ;;
        esac
      done
      run_release "$channel" "$n" "$feed"
      ;;
    *) usage ;;
  esac
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  main "$@"
fi
