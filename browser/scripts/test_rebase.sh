#!/usr/bin/env bash
# test_rebase.sh [name-filter]: tests of rebase.sh with no network and no Chromium. Each test_*
# runs in its own subshell and temporary directory ($T) with:
#   $T/origin.git  a fake upstream with tags OLD, NEW (a patch release) and MAJOR
#   $T/src         a fake main tree: OLD only, on a pegboard-work branch
#   $T/repo        a fake Pegboard repository (rebase.sh, lib.sh, upstream.py, patches)
#   $T/fixtures    upstream.py's answers (PEGBOARD_UPSTREAM_FIXTURES)
#   $T/bin         fakes first on PATH: osascript records its arguments; codesign, security,
#                  sign_update, gh, ninja, autoninja, xcrun record that they were called
set -euo pipefail

SCRIPTS_DIR="$(cd "$(dirname "$0")" && pwd)"
OLD=156.0.8078.109
NEW=156.0.8078.129
MAJOR=160.0.8200.10

fail() {
  echo "    $*" >&2
  exit 1
}

g() {
  git -c user.name=t -c user.email=t@t.invalid -c commit.gpgsign=false -c init.defaultBranch=main "$@"
}

# Lines 1..n, one word per line.
lines() {
  local i
  for i in $(seq 1 "$1"); do echo "line$i"; done
}

# Replaces line $2 of file $1 with $3.
set_line() {
  awk -v n="$2" -v s="$3" 'NR == n { print s; next } { print }' "$1" > "$1.new" && mv "$1.new" "$1"
}

# The fake upstream, tree, repository, fixtures and fakes.
setup() {
  local w="$T/work" name
  mkdir -p "$T/bin" "$T/fixtures" "$T/repo/browser/scripts" "$T/repo/browser/patches" \
    "$T/repo/browser/rebase" "$T/repo/target"
  # Upstream: OLD, then NEW (changes near the merged patch, over the conflicting one, the
  # temporary patch's change itself, a watched file and the minimum macOS), then MAJOR.
  g init -q "$w"
  lines 20 > "$w/a.txt"
  lines 20 > "$w/b.txt"
  lines 20 > "$w/c.txt"
  lines 20 > "$w/d.txt"
  lines 5 > "$w/watched.txt"
  mkdir -p "$w/build/config/mac"
  echo '  mac_min_system_version = "13.0"' > "$w/build/config/mac/mac_sdk.gni"
  g -C "$w" add -A
  g -C "$w" commit -qm old
  g -C "$w" tag "$OLD"
  set_line "$w/b.txt" 8 upstream8
  set_line "$w/c.txt" 5 upstream5
  if [ "${UPSTREAM_HAS_TEMP_FIX:-1}" = 1 ]; then set_line "$w/d.txt" 3 fixed3; fi
  echo line6 >> "$w/watched.txt"
  echo '  mac_min_system_version = "14.0"' > "$w/build/config/mac/mac_sdk.gni"
  g -C "$w" commit -qam new
  g -C "$w" tag "$NEW"
  echo major > "$w/major.txt"
  g -C "$w" add -A
  g -C "$w" commit -qm major
  g -C "$w" tag "$MAJOR"
  g clone -q --bare "$w" "$T/origin.git"
  # The main tree: only OLD, a work branch with one commit on it.
  g init -q "$T/src"
  g -C "$T/src" remote add origin "$T/origin.git"
  g -C "$T/src" fetch -q --no-tags --depth 1 origin "refs/tags/$OLD:refs/tags/$OLD"
  g -C "$T/src" checkout -q -b pegboard-work "$OLD"
  mkdir -p "$T/src/pegboard"
  echo ours > "$T/src/pegboard/x"
  g -C "$T/src" add -A
  g -C "$T/src" commit -qm pegboard
  # The patches, made on OLD.
  g clone -q "$w" "$T/p"
  g -C "$T/p" checkout -q "$OLD"
  make_patch p-clean.patch a.txt 2 ours2
  make_patch p-merged.patch b.txt 10 ours10
  make_patch p-conflict.patch c.txt 5 ours5
  make_patch p-after.patch c.txt 15 ours15
  make_patch temp.patch d.txt 3 fixed3
  printf '%s\n' p-clean.patch p-merged.patch p-conflict.patch p-after.patch temp.patch \
    > "$T/repo/browser/patches/series"
  echo "temp.patch crbug.com/1 ${TEMP_CONDITION:->=156}" > "$T/repo/browser/patches/temporary"
  printf '# comment\nwatched.txt   # why\nmissing.txt\n' > "$T/repo/browser/rebase/watch"
  # The repository.
  for name in rebase.sh lib.sh upstream.py; do
    cp "$SCRIPTS_DIR/$name" "$T/repo/browser/scripts/$name"
  done
  echo "$OLD" > "$T/repo/browser/CHROMIUM_VERSION"
  g init -q "$T/repo"
  g -C "$T/repo" remote add origin https://github.com/Some-Owner/pegboard-browser.git
  echo "PEGBOARD_SRC=$T/src" > "$T/repo/target/dev.env"
  # Fixtures: NEW is the newest, with NEW's commit, out 9 days ago.
  cp "$SCRIPTS_DIR/fixtures/upstream/blog.xml" "$SCRIPTS_DIR/fixtures/upstream/appcast.xml" "$T/fixtures/"
  releases "$NEW:$(g -C "$T/origin.git" rev-parse "$NEW^{commit}"):9" "$OLD:$(g -C "$T/origin.git" rev-parse "$OLD^{commit}"):15"
  # Fakes.
  cat > "$T/bin/osascript" << 'SH'
#!/usr/bin/env bash
printf '%s\n' "${@: -1}" >> "$FAKE_LOG_DIR/osascript.log"
SH
  for name in codesign security sign_update gh ninja autoninja xcrun notarytool hdiutil; do
    # shellcheck disable=SC2016
    printf '#!/usr/bin/env bash\necho "%s $*" >> "$FAKE_LOG_DIR/forbidden.log"\nexit 1\n' "$name" > "$T/bin/$name"
  done
  chmod +x "$T/bin/"*
  export PATH="$T/bin:$PATH" FAKE_LOG_DIR="$T" PEGBOARD_UPSTREAM_FIXTURES="$T/fixtures"
  unset PEGBOARD_SRC
}

# A patch file in the repository: file $2's line $3 becomes $4, made on OLD in $T/p.
make_patch() {
  set_line "$T/p/$2" "$3" "$4"
  g -C "$T/p" commit -qam "$1"
  g -C "$T/p" format-patch -q -1 --stdout > "$T/repo/browser/patches/$1"
  g -C "$T/p" reset -q --hard "$OLD"
}

# Writes the fixtures for releases given as <version>:<commit>:<days ago>, newest first.
releases() {
  python3 -I - "$T/fixtures" "$@" << 'PY'
import json, sys, time
out, rel = sys.argv[1], [a.split(":") for a in sys.argv[2:]]
now = int(time.time() * 1000)
json.dump({"versions": [{"version": v} for v, c, d in rel]}, open(out + "/versionhistory.json", "w"))
json.dump([{"channel": "Extended", "platform": "Mac", "milestone": int(v.split(".")[0]),
            "version": v, "time": now - int(d) * 86400000, "hashes": {"chromium": c}}
           for v, c, d in rel], open(out + "/chromiumdash.json", "w"))
PY
}

check() {
  "$T/repo/browser/scripts/rebase.sh" check > "$T/out" 2>&1 || fail "check failed: $(cat "$T/out")"
}

state() {
  python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(eval(sys.argv[2], {"d": d}))' \
    "$T/repo/target/rebase/latest.json" "$1"
}

report() {
  cat "$T/repo/target/rebase/$1/report.md"
}

test_no_new_version_reports_none() {
  setup
  releases "$OLD:$(g -C "$T/origin.git" rev-parse "$OLD^{commit}"):15"
  check
  [ "$(state 'd["kind"]')" = none ] || fail "kind $(state 'd["kind"]')"
  report "$OLD" | grep -q "No new release" || fail "$(report "$OLD")"
  ! g -C "$T/src" rev-parse -q --verify "refs/tags/$NEW" > /dev/null || fail "fetched a tag"
  [ ! -s "$T/osascript.log" ] || fail "notified: $(cat "$T/osascript.log")"
}

test_patch_release_is_classified_patch() {
  setup
  check
  [ "$(state 'd["kind"], d["latest"], d["tree"], d["oldestLateDays"]')" = "('patch', '$NEW', 'checked', 9)" ] ||
    fail "$(state 'd["kind"], d["latest"], d["tree"], d["oldestLateDays"]')"
  [ "$(state 'd["late"][0][0]')" = "$NEW" ] || fail "late"
}

test_major_release_is_classified_major() {
  setup
  releases "$MAJOR:$(g -C "$T/origin.git" rev-parse "$MAJOR^{commit}"):2" "$NEW:$(g -C "$T/origin.git" rev-parse "$NEW^{commit}"):9"
  check
  [ "$(state 'd["kind"], d["latest"], len(d["late"])')" = "('major', '$MAJOR', 2)" ] ||
    fail "$(state 'd["kind"], d["latest"], len(d["late"])')"
}

test_tag_commit_mismatch_stops() {
  setup
  releases "$NEW:$(g -C "$T/origin.git" rev-parse "$OLD^{commit}"):9"
  check
  [ "$(state 'd["tree"], d["patches"]')" = "('tag-mismatch', [])" ] || fail "$(state 'd["tree"], d["patches"]')"
  report "$NEW" | grep -q "tag mismatch" || fail "$(report "$NEW")"
  grep -q "Tag mismatch" "$T/osascript.log" || fail "not notified"
}

test_dry_run_marks_clean_merged_and_conflict() {
  UPSTREAM_HAS_TEMP_FIX=0 setup
  check
  [ "$(state '[(p["name"], p["result"], p["files"]) for p in d["patches"]]')" = \
    "[('p-clean.patch', 'clean', []), ('p-merged.patch', 'merged', ['b.txt']), ('p-conflict.patch', 'conflict', ['c.txt']), ('p-after.patch', 'clean', []), ('temp.patch', 'clean', [])]" ] ||
    fail "$(state 'd["patches"]')"
  report "$NEW" | grep -q "| p-conflict.patch | conflict | c.txt |" || fail "$(report "$NEW")"
  grep -q "Patch conflict: p-conflict.patch" "$T/osascript.log" || fail "not notified"
}

test_dry_run_does_not_touch_the_worktree_or_branches() {
  setup
  echo dirty >> "$T/src/a.txt"
  local before after
  snapshot() {
    {
      g -C "$T/src" status --porcelain
      g -C "$T/src" rev-parse HEAD
      g -C "$T/src" branch -a --format='%(refname) %(objectname)'
      shasum "$T/src/.git/index"
      find "$T/src" -path "$T/src/.git" -prune -o -type f -print | LC_ALL=C sort
    }
  }
  before="$(snapshot)"
  check
  after="$(snapshot)"
  [ "$before" = "$after" ] || fail "changed: $(diff <(echo "$before") <(echo "$after"))"
  g -C "$T/src" rev-parse -q --verify "refs/tags/$NEW" > /dev/null || fail "the tag was not fetched"
  # No temporary index is left, in the tree's git or in target/.
  [ -z "$(find "$T/src/.git" -maxdepth 1 -name 'index?*')" ] || fail "index in .git"
  [ -z "$(find "$T/repo/target" -name 'index*')" ] || fail "index left: $(find "$T/repo/target" -name 'index*')"
  [ -z "$(find "$T/repo/target/rebase" -name '.check.*')" ] || fail "scratch left"
}

test_temporary_patch_dropped_when_upstream_has_it() {
  setup
  check
  [ "$(state '[(t["name"], t["verdict"]) for t in d["temporary"]]')" = "[('temp.patch', 'drop')]" ] ||
    fail "$(state 'd["temporary"]')"
  [ "$(state '[p["result"] for p in d["patches"] if p["name"] == "temp.patch"]')" = "['dropped']" ] ||
    fail "$(state 'd["patches"]')"
  report "$NEW" | grep -q "temp.patch (crbug.com/1): drop" || fail "$(report "$NEW")"
}

test_temporary_patch_kept_without_the_upstream_change() {
  UPSTREAM_HAS_TEMP_FIX=0 setup
  check
  [ "$(state '[(t["name"], t["verdict"]) for t in d["temporary"]]')" = "[('temp.patch', 'review')]" ] ||
    fail "$(state 'd["temporary"]')"
}

test_temporary_patch_kept_below_the_condition() {
  TEMP_CONDITION='>=157' setup
  check
  [ "$(state '[(t["name"], t["verdict"]) for t in d["temporary"]]')" = "[('temp.patch', 'keep')]" ] ||
    fail "$(state 'd["temporary"]')"
}

test_watch_diff_is_reported() {
  setup
  check
  [ "$(state 'd["watch"]')" = "{'b.txt': '+1 -1', 'c.txt': '+1 -1', 'd.txt': '+1 -1', 'watched.txt': '+1 -0'}" ] ||
    fail "$(state 'd["watch"]')"
  [ "$(state 'd["minMacos"]')" = "{'$OLD': '13.0', '$NEW': '14.0'}" ] || fail "$(state 'd["minMacos"]')"
  report "$NEW" | grep -q "watched.txt: +1 -0" || fail "$(report "$NEW")"
}

test_build_lock_skips_the_tree_steps() {
  setup
  mkdir -p "$T/repo/target/rebase"
  printf 'version=%s\nstage=build-dev\npid=%s\n' "$NEW" "$$" > "$T/repo/target/rebase/build.lock"
  check
  [ "$(state 'd["tree"], d["kind"]')" = "('locked', 'patch')" ] || fail "$(state 'd["tree"]')"
  ! g -C "$T/src" rev-parse -q --verify "refs/tags/$NEW" > /dev/null || fail "fetched while locked"
  # A lock whose process is gone does not count.
  printf 'pid=999999\n' > "$T/repo/target/rebase/build.lock"
  check
  [ "$(state 'd["tree"]')" = checked ] || fail "$(state 'd["tree"]')"
}

test_sources_down_reports_unchecked() {
  setup
  echo '{"versions": [{"version": "156.0.8078.129;rm -rf"}]}' > "$T/fixtures/versionhistory.json"
  check
  [ "$(state 'd["sourcesOk"], d["latest"]')" = "(False, None)" ] || fail "$(state 'd')"
  report unchecked | grep -q "Unchecked" || fail "$(report unchecked)"
  [ ! -s "$T/osascript.log" ] || fail "notified on the first day"
  # The third day in a row.
  python3 -I -c 'import json, sys; p = sys.argv[1]; d = json.load(open(p)); d["uncheckedSince"] = "2020-01-01T00:00:00Z"; json.dump(d, open(p, "w"))' \
    "$T/repo/target/rebase/latest.json"
  check
  grep -q "unchecked for 3+ days" "$T/osascript.log" || fail "not notified"
  [ "$(state 'd["uncheckedSince"]')" = "2020-01-01T00:00:00Z" ] || fail "since moved"
}

test_notifies_once_a_day() {
  setup
  check
  check
  [ "$(wc -l < "$T/osascript.log" | tr -d ' ')" = 1 ] || fail "$(cat "$T/osascript.log")"
  grep -q "New Extended Stable $NEW (patch)" "$T/osascript.log" || fail "$(cat "$T/osascript.log")"
  # Nothing from the network goes into the notification but checked versions and our names.
  ! grep -q "CVE\|http" "$T/osascript.log" || fail "$(cat "$T/osascript.log")"
}

test_check_never_signs_builds_or_publishes() {
  setup
  local refs
  refs="$(g -C "$T/origin.git" show-ref)"
  check
  [ ! -e "$T/forbidden.log" ] || fail "called: $(cat "$T/forbidden.log")"
  [ "$(g -C "$T/origin.git" show-ref)" = "$refs" ] || fail "upstream changed"
  ! grep -nE '\b(codesign|security|sign_update|gh|git push|build\.sh|autoninja|ninja|notarytool|release\.sh [a-z]+ [0-9])\b' \
    <(grep -v '^[[:space:]]*#' "$SCRIPTS_DIR/rebase.sh" | grep -v 'release.sh advisory' | grep -v '^- ') ||
    fail "rebase.sh names a signing, building or publishing tool"
}

test_report_has_the_next_commands() {
  setup
  check
  report "$NEW" | grep -qF "browser/scripts/rebase.sh run $NEW" || fail "$(report "$NEW")"
  report "$NEW" | grep -qF "browser/scripts/release.sh advisory" || fail "$(report "$NEW")"
  report "$NEW" | grep -q "approval" || fail "$(report "$NEW")"
  grep -q "^check: $NEW (patch), tree checked" "$T/out" || fail "$(cat "$T/out")"
}

test_without_a_tree_only_looks_up() {
  setup
  rm "$T/repo/target/dev.env"
  check
  [ "$(state 'd["tree"], d["kind"]')" = "('no-tree', 'patch')" ] || fail "$(state 'd["tree"]')"
}

test_dev_env_is_read_not_sourced() {
  setup
  # shellcheck disable=SC2016
  printf 'PEGBOARD_SRC=$(touch %s/ran)\n' "$T" > "$T/repo/target/dev.env"
  ! "$T/repo/browser/scripts/rebase.sh" check > "$T/out" 2>&1 || fail "accepted"
  [ ! -e "$T/ran" ] || fail "ran the value"
  grep -q "may hold only" "$T/out" || fail "$(cat "$T/out")"
  printf 'EVIL=1\n' > "$T/repo/target/dev.env"
  ! "$T/repo/browser/scripts/rebase.sh" check > "$T/out" 2>&1 || fail "accepted an unknown key"
}

test_a_failure_leaves_an_error_record_and_notifies() {
  setup
  echo 'bad;name crbug.com/1 >=156' > "$T/repo/browser/patches/temporary"
  ! "$T/repo/browser/scripts/rebase.sh" check > "$T/out" 2>&1 || fail "check passed"
  [ "$(state 'd["tree"], d["sourcesOk"]')" = "('error', False)" ] || fail "$(state 'd')"
  grep -q "rebase check failed" "$T/osascript.log" || fail "not notified"
  [ ! -e "$T/repo/target/rebase/build.lock" ] || fail "the lock was left"
  [ -z "$(find "$T/repo/target/rebase" -name '.check.*')" ] || fail "scratch left"
}

test_a_tag_that_is_not_a_commit_is_a_mismatch() {
  setup
  local tree_tag=156.0.8078.140
  g -C "$T/origin.git" tag "$tree_tag" "$NEW^{tree}"
  releases "$tree_tag:$(g -C "$T/origin.git" rev-parse "$NEW^{commit}"):1"
  check
  [ "$(state 'd["tree"], d["patches"]')" = "('tag-mismatch', [])" ] || fail "$(state 'd["tree"]')"
}

test_pending_is_reported_and_notified_after_two_days() {
  setup
  releases "$OLD:$(g -C "$T/origin.git" rev-parse "$OLD^{commit}"):3"
  python3 -I -c 'import json, sys; p = sys.argv[1]; d = json.load(open(p)); d["versions"].insert(0, {"version": "156.0.8078.150"}); json.dump(d, open(p, "w"))' \
    "$T/fixtures/versionhistory.json"
  check
  report "$OLD" | grep -q "Pending" || fail "$(report "$OLD")"
  ! report "$OLD" | grep -q "No new release" || fail "$(report "$OLD")"
  [ ! -s "$T/osascript.log" ] || fail "notified on the first day"
  python3 -I -c 'import json, sys; p = sys.argv[1]; d = json.load(open(p)); d["pendingSince"] = "2020-01-01T00:00:00Z"; json.dump(d, open(p, "w"))' \
    "$T/repo/target/rebase/latest.json"
  check
  grep -q "Pending upstream release for .* days: 156.0.8078.150" "$T/osascript.log" || fail "not notified"
}

test_a_frozen_channel_is_reported() {
  setup
  releases "$OLD:$(g -C "$T/origin.git" rev-parse "$OLD^{commit}"):30"
  check
  report "$OLD" | grep -q "30 days old" || fail "$(report "$OLD")"
  grep -q "No Extended release for 30 days" "$T/osascript.log" || fail "not notified"
}

test_the_report_quotes_no_received_text() {
  setup
  # shellcheck disable=SC2016
  echo '{"versions": [{"version": "<b>`evil`</b>"}]}' > "$T/fixtures/versionhistory.json"
  check
  ! grep -q 'evil\|<b>' "$T/repo/target/rebase/unchecked/report.md" || fail "$(report unchecked)"
  report unchecked | grep -qx '```' || fail "no code block"
}

test_check_holds_the_lock_only_while_it_uses_the_tree() {
  setup
  printf 'pid=999999\n' > "$T/repo/target/rebase.lock.tmp"
  mkdir -p "$T/repo/target/rebase"
  mv "$T/repo/target/rebase.lock.tmp" "$T/repo/target/rebase/build.lock"
  # A git that records whether the lock is held while it runs on the tree.
  cat > "$T/bin/git" << SH
#!/usr/bin/env bash
case " \$* " in *" read-tree "*) cat "$T/repo/target/rebase/build.lock" >> "$T/lock-seen" ;; esac
exec $(command -v git) "\$@"
SH
  chmod +x "$T/bin/git"
  check
  grep -q "^pid=[0-9]" "$T/lock-seen" || fail "no lock during the tree steps"
  ! grep -q "pid=999999" "$T/lock-seen" || fail "used the stale lock"
  [ ! -e "$T/repo/target/rebase/build.lock" ] || fail "the lock was left"
}

# ---- runner ----

filter="${1:-}"
passed=0
failed=0
for t in $(declare -F | awk '{print $3}' | grep '^test_' | LC_ALL=C sort); do
  [ -z "$filter" ] || [[ "$t" == *"$filter"* ]] || continue
  T="$(mktemp -d)"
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
