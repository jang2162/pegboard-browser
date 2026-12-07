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
  mkdir -p "$w/build/config/mac" "$w/chrome/browser/ui/views/bookmarks"
  printf '%s\n' '  SetID(VIEW_ID_BOOKMARK_BAR);' '  return pegboard::BarFolder(browser_);' \
    > "$w/chrome/browser/ui/views/bookmarks/bookmark_bar_view.cc"
  mkdir -p "$w/chrome/common"
  printf '%s\n' 'inline constexpr char kChromeUIFeedbackHost[] = "feedback";' \
    > "$w/chrome/common/webui_url_constants.cc"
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
  echo "target/" > "$T/repo/.gitignore"
  g init -q "$T/repo"
  g -C "$T/repo" remote add origin https://github.com/Some-Owner/pegboard-browser.git
  g -C "$T/repo" add -A
  g -C "$T/repo" commit -qm main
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

# Someone (process $1, stage $2) holds the build lock.
hold_lock() {
  rm -rf "$T/repo/target/rebase/build.lock"
  mkdir -p "$T/repo/target/rebase/build.lock"
  printf 'version=x\nstage=%s\npid=%s\n' "${2:-build-dev}" "$1" > "$T/repo/target/rebase/build.lock/owner"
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

test_bar_sites_left_reported() {
  setup
  check
  [ "$(state 'd["barSitesLeft"]')" = 0 ] || fail "$(state 'd.get("barSitesLeft")')"
  report "$NEW" | grep -q "Bookmark bar sites left (bookmark_bar_view.cc after the patches): 0$" ||
    fail "$(report "$NEW")"
  # A new site upstream (the patches do not touch it).
  setup_new_site
  check
  [ "$(state 'd["barSitesLeft"]')" = 2 ] || fail "$(state 'd.get("barSitesLeft")')"
  report "$NEW" | grep -q "sites left (bookmark_bar_view.cc after the patches): 2 -- a person" ||
    fail "$(report "$NEW")"
  grep -q "2 bookmark bar sites left unpatched" "$T/osascript.log" || fail "not notified"
}

test_pegboard_host_collision_reported() {
  setup
  check
  [ "$(state 'd["pegboardHostUpstream"]')" = 0 ] || fail "$(state 'd.get("pegboardHostUpstream")')"
  report "$NEW" | grep -q "chrome://pegboard host upstream (webui_url_constants.cc): 0$" ||
    fail "$(report "$NEW")"
  # Upstream adds a page named pegboard.
  setup_new_tag_with 'chrome/common/webui_url_constants.cc' \
    'inline constexpr char kChromeUIPegboardHost[] = "pegboard";'
  check
  [ "$(state 'd["pegboardHostUpstream"]')" = 1 ] || fail "$(state 'd.get("pegboardHostUpstream")')"
  grep -q "Upstream has a chrome://pegboard host" "$T/osascript.log" || fail "not notified"
}

# Moves the NEW tag to a commit that appends line $2 to file $1.
setup_new_tag_with() {
  local w="$T/work"
  g -C "$w" checkout -q "$NEW"
  mkdir -p "$w/$(dirname "$1")"
  printf '%s\n' "$2" >> "$w/$1"
  g -C "$w" add "$1"
  g -C "$w" commit -qm "add $1"
  g -C "$w" tag -f "$NEW" > /dev/null
  g -C "$T/origin.git" fetch -q -f "$w" "refs/tags/$NEW:refs/tags/$NEW"
  g -C "$T/src" tag -d "$NEW" > /dev/null 2>&1 || true
  releases "$NEW:$(g -C "$T/origin.git" rev-parse "$NEW^{commit}"):9" "$OLD:$(g -C "$T/origin.git" rev-parse "$OLD^{commit}"):15"
  rm -f "$T/repo/target/rebase/latest.json" "$T/osascript.log"
}

# Moves the NEW tag to a commit whose bar file has two unpatched sites.
setup_new_site() {
  local w="$T/work" f="chrome/browser/ui/views/bookmarks/bookmark_bar_view.cc"
  g -C "$w" checkout -q "$NEW"
  printf '%s\n' '  if (folder.as_permanent_folder() == PermanentFolderType::kBookmarkBarNode) {' \
    '  if (node->parent()->type() != BookmarkNode::BOOKMARK_BAR) {' >> "$w/$f"
  g -C "$w" commit -qam site
  g -C "$w" tag -f "$NEW" > /dev/null
  g -C "$T/origin.git" fetch -q -f "$w" "refs/tags/$NEW:refs/tags/$NEW"
  g -C "$T/src" tag -d "$NEW" > /dev/null 2>&1 || true
  releases "$NEW:$(g -C "$T/origin.git" rev-parse "$NEW^{commit}"):9" "$OLD:$(g -C "$T/origin.git" rev-parse "$OLD^{commit}"):15"
  rm -f "$T/repo/target/rebase/latest.json" "$T/osascript.log"
}

test_build_lock_skips_the_tree_steps() {
  setup
  mkdir -p "$T/repo/target/rebase"
  hold_lock "$$"
  check
  [ "$(state 'd["tree"], d["kind"]')" = "('locked', 'patch')" ] || fail "$(state 'd["tree"]')"
  ! g -C "$T/src" rev-parse -q --verify "refs/tags/$NEW" > /dev/null || fail "fetched while locked"
  # A lock whose process is gone does not count.
  hold_lock 999999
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
  # The script up to run and adopt (check's part) names no such tool.
  ! grep -nE '\b(codesign|security|sign_update|gh|git push|build\.sh|autoninja|ninja|notarytool|release\.sh [a-z]+ [0-9])\b' \
    <(sed '/^# ---- run and adopt/,$d' "$SCRIPTS_DIR/rebase.sh" | grep -v '^[[:space:]]*#' |
      grep -v 'release.sh advisory' | grep -v '^- ') ||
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
  hold_lock 999999
  # A git that records whether the lock is held while it runs on the tree.
  cat > "$T/bin/git" << SH
#!/usr/bin/env bash
case " \$* " in *" read-tree "*) cat "$T/repo/target/rebase/build.lock/owner" >> "$T/lock-seen" ;; esac
exec $(command -v git) "\$@"
SH
  chmod +x "$T/bin/git"
  check
  grep -q "^pid=[0-9]" "$T/lock-seen" || fail "no lock during the tree steps"
  ! grep -q "pid=999999" "$T/lock-seen" || fail "used the stale lock"
  [ ! -e "$T/repo/target/rebase/build.lock" ] || fail "the lock was left"
}

test_the_build_lock_is_taken_by_one_at_a_time() {
  setup
  local i
  # Separate processes (a subshell's $$ is its parent's).
  for i in 1 2 3 4 5 6; do
    bash -c '. "$1/repo/browser/scripts/lib.sh"; if acquire_build_lock v "s$2"; then echo "$2" >> "$1/won"; sleep 2; fi' \
      _ "$T" "$i" &
  done
  wait
  [ "$(wc -l < "$T/won" | tr -d ' ')" = 1 ] || fail "winners: $(cat "$T/won")"
  # The winner's process is gone: the next one takes it.
  bash -c '. "$1/repo/browser/scripts/lib.sh"; acquire_build_lock v again && release_build_lock' _ "$T" ||
    fail "a stale lock was not taken over"
  [ ! -e "$T/repo/target/rebase/build.lock" ] || fail "not released"
}

# ---- run and adopt ----

# Fake fetch/apply/build/package-dev/export/budget scripts (PEGBOARD_REBASE_TOOLS_DIR): each logs
# its name, arguments and which stage holds the build lock to $T/tools.log. apply.sh makes
# pegboard-work on $FAKE_V in the tree (FAKE_APPLY_FAIL=1: a conflict); fetch.sh makes a missing
# tree; export.sh changes a patch in $FAKE_EXPORT_REPO. A fake df reports $FAKE_FREE_GIB free.
run_setup_fakes() {
  local name
  mkdir -p "$T/tools"
  for name in fetch.sh apply.sh build.sh package-dev.sh export.sh budget.sh; do
    cat > "$T/tools/$name" << SH
#!/usr/bin/env bash
set -e
echo "$name \$* lock=\$(sed -n 's/^stage=//p' "$T/repo/target/rebase/build.lock/owner" 2> /dev/null) jobs=\${PEGBOARD_BUILD_JOBS:-} force=\${PEGBOARD_APPLY_FORCE:-} sparkle=\${PEGBOARD_DEV_SPARKLE:-}" >> "$T/tools.log"
SH
  done
  cat >> "$T/tools/fetch.sh" << 'SH'
if [ ! -d "$1/.git" ]; then
  git init -q "$1"
  git -C "$1" remote add origin "$FAKE_ORIGIN"
  git -C "$1" fetch -q --no-tags --depth 1 origin "refs/tags/$FAKE_V:refs/tags/$FAKE_V"
fi
SH
  cat >> "$T/tools/apply.sh" << 'SH'
[ "${FAKE_APPLY_FAIL:-}" != 1 ] || { echo "error: p-conflict.patch does not apply"; exit 1; }
c() { git -C "$1" -c user.name=t -c user.email=t@t.invalid "${@:2}"; }
c "$1" checkout -q -B pegboard-work "refs/tags/$FAKE_V^{commit}"
c "$1" commit -q --allow-empty -m pegboard
c "$1" commit -q --allow-empty -m "rebrand-strings (generated)"
SH
  cat >> "$T/tools/export.sh" << 'SH'
echo "# exported" >> "$FAKE_EXPORT_REPO/browser/patches/p-merged.patch"
SH
  cat >> "$T/tools/budget.sh" << 'SH'
echo "patches: upstream files 4, added 4, deleted 4, total 8"
SH
  cat > "$T/bin/df" << 'SH'
#!/usr/bin/env bash
echo "Filesystem 1024-blocks Used Available Capacity Mounted"
echo "fake 999999999 1 $((${FAKE_FREE_GIB:-500} * 1048576)) 1% /"
SH
  chmod +x "$T/tools/"* "$T/bin/df"
  export PEGBOARD_REBASE_TOOLS_DIR="$T/tools" FAKE_ORIGIN="$T/origin.git" FAKE_V="$NEW" \
    FAKE_EXPORT_REPO="$T/repo/target/rebase/$NEW/repo"
}

rebase() {
  "$T/repo/browser/scripts/rebase.sh" "$@" > "$T/out" 2>&1
}

tools() {
  sed 's/ .*lock=/ lock=/; s/ jobs=.*//' "$T/tools.log" | tr '\n' ',' 
}

test_stage_order_and_resume() {
  setup
  run_setup_fakes
  check
  PEGBOARD_REBASE_TO=apply rebase run "$NEW" || fail "$(cat "$T/out")"
  [ "$(tools)" = "fetch.sh lock=tree,apply.sh lock=apply," ] || fail "$(cat "$T/tools.log")"
  [ "$(find "$T/repo/target/rebase/$NEW/stages" -type f -exec basename {} \; | LC_ALL=C sort | tr '\n' ' ')" = \
    "apply.done preflight.done repo.done tree.done " ] || fail "stages done"
  : > "$T/tools.log"
  PEGBOARD_REBASE_FROM=build-dev rebase run "$NEW" || fail "$(cat "$T/out")"
  [ "$(tools)" = "build.sh lock=build-dev,package-dev.sh lock=,build.sh lock=build-release,budget.sh lock=," ] ||
    fail "$(cat "$T/tools.log")"
  grep -q "build.sh $T/src dev" "$T/tools.log" || fail "dev"
  grep -q "build.sh $T/src release" "$T/tools.log" || fail "release"
  grep -q "package-dev.sh $T/src $T/repo/target/rebase/$NEW/Pegboard.app .*sparkle=1" "$T/tools.log" || fail "package"
  grep -q "test: skipped" "$T/out" || fail "$(cat "$T/out")"
  [ -f "$T/repo/target/rebase/$NEW/run-report.md" ] || fail "no report"
  grep -q "rebase.sh adopt $NEW" "$T/repo/target/rebase/$NEW/run-report.md" || fail "$(cat "$T/repo/target/rebase/$NEW/run-report.md")"
  [ ! -e "$T/repo/target/rebase/build.lock" ] || fail "lock left"
}

test_test_stage_runs_remote_test_and_goes_on() {
  setup
  run_setup_fakes
  # shellcheck disable=SC2016
  printf '#!/usr/bin/env bash\necho "remote-test.sh $* out=$PEGBOARD_REMOTE_TEST_OUT" >> "%s/tools.log"\nexit 1\n' "$T" \
    > "$T/tools/remote-test.sh"
  chmod +x "$T/tools/remote-test.sh"
  check
  rebase run "$NEW" || fail "$(cat "$T/out")"
  grep -q "^remote-test.sh $T/repo/target/rebase/$NEW/Pegboard.app out=$T/repo/target/rebase/$NEW/test$" "$T/tools.log" ||
    fail "$(cat "$T/tools.log")"
  grep -q "test: failures" "$T/out" || fail "$(cat "$T/out")"
  grep -q "build.sh $T/src release" "$T/tools.log" || fail "stopped at the tests"
}

test_from_needs_the_earlier_stages() {
  setup
  run_setup_fakes
  check
  ! PEGBOARD_REBASE_FROM=build-dev rebase run "$NEW" || fail "ran"
  grep -q "needs the preflight stage done first" "$T/out" || fail "$(cat "$T/out")"
  ! PEGBOARD_REBASE_FROM=sign rebase run "$NEW" || fail "a stage that is not one"
  ! PEGBOARD_REBASE_FROM=apply PEGBOARD_REBASE_TO=tree rebase run "$NEW" || fail "TO before FROM"
  [ ! -e "$T/tools.log" ] || fail "ran a tool"
}

test_run_needs_the_checked_version() {
  setup
  run_setup_fakes
  check
  ! rebase run 156.0.8078.140 || fail "ran a version check did not find"
  grep -q "is not the newest release" "$T/out" || fail "$(cat "$T/out")"
  [ ! -e "$T/tools.log" ] || fail "ran a tool: $(cat "$T/tools.log")"
  ! rebase run "$OLD" || fail "ran the current version"
  ! rebase run "1;x" || fail "ran a strange version"
}

test_patch_uses_the_main_tree() {
  setup
  run_setup_fakes
  check
  PEGBOARD_REBASE_TO=tree rebase run "$NEW" || fail "$(cat "$T/out")"
  grep -q "^fetch.sh $T/src " "$T/tools.log" || fail "$(cat "$T/tools.log")"
}

test_major_uses_the_second_tree() {
  setup
  run_setup_fakes
  releases "$MAJOR:$(g -C "$T/origin.git" rev-parse "$MAJOR^{commit}"):2"
  echo "PEGBOARD_REBASE_SRC=$T/second/src" >> "$T/repo/target/dev.env"
  check
  FAKE_V="$MAJOR" PEGBOARD_REBASE_TO=tree rebase run "$MAJOR" || fail "$(cat "$T/out")"
  grep -q "^fetch.sh $T/second/src " "$T/tools.log" || fail "$(cat "$T/tools.log")"
  g -C "$T/second/src" rev-parse -q --verify "refs/tags/$OLD" > /dev/null || fail "no old tag for --3way"
  [ "$(g -C "$T/src" rev-parse HEAD)" = "$(g -C "$T/src" rev-parse pegboard-work)" ] || fail "main tree moved"
}

test_major_without_a_second_tree_stops() {
  setup
  run_setup_fakes
  releases "$MAJOR:$(g -C "$T/origin.git" rev-parse "$MAJOR^{commit}"):2"
  check
  ! rebase run "$MAJOR" || fail "ran"
  grep -q "PEGBOARD_REBASE_SRC" "$T/out" || fail "$(cat "$T/out")"
  [ ! -e "$T/tools.log" ] || fail "ran a tool"
}

test_low_disk_stops() {
  setup
  run_setup_fakes
  check
  ! FAKE_FREE_GIB=29 rebase run "$NEW" || fail "ran with 29 GiB"
  grep -q "only 29 GiB free" "$T/out" || fail "$(cat "$T/out")"
  # A second tree made from nothing needs 100 GiB.
  releases "$MAJOR:$(g -C "$T/origin.git" rev-parse "$MAJOR^{commit}"):2"
  echo "PEGBOARD_REBASE_SRC=$T/second/src" >> "$T/repo/target/dev.env"
  check
  ! FAKE_FREE_GIB=99 rebase run "$MAJOR" || fail "made a second tree with 99 GiB"
  [ ! -e "$T/tools.log" ] || fail "ran a tool"
}

test_build_jobs_above_8_are_refused() {
  setup
  run_setup_fakes
  check
  ! PEGBOARD_BUILD_JOBS=9 rebase run "$NEW" || fail "ran"
  grep -q "at most 8" "$T/out" || fail "$(cat "$T/out")"
}

test_a_held_build_lock_stops() {
  setup
  run_setup_fakes
  check
  hold_lock "$$"
  ! rebase run "$NEW" || fail "ran"
  grep -q "build.lock is held" "$T/out" || fail "$(cat "$T/out")"
  [ -e "$T/repo/target/rebase/build.lock" ] || fail "removed someone else's lock"
}

test_repo_worktree_changes_only_the_branch() {
  setup
  run_setup_fakes
  check
  local main_head status
  main_head="$(g -C "$T/repo" rev-parse main)"
  status="$(g -C "$T/repo" status --porcelain)"
  PEGBOARD_REBASE_TO=repo rebase run "$NEW" || fail "$(cat "$T/out")"
  [ "$(g -C "$T/repo" rev-parse main)" = "$main_head" ] || fail "main moved"
  [ "$(g -C "$T/repo" status --porcelain)" = "$status" ] || fail "the work tree changed"
  [ "$(cat "$T/repo/browser/CHROMIUM_VERSION")" = "$OLD" ] || fail "CHROMIUM_VERSION changed here"
  [ "$(g -C "$T/repo" show "rebase/$NEW:browser/CHROMIUM_VERSION")" = "$NEW" ] || fail "branch"
  [ "$(g -C "$T/repo" log -1 --format=%s "rebase/$NEW")" = "build(browser): Chromium $NEW (rebase.sh run)" ] || fail "subject"
  # Again (resume): the same worktree, no second commit.
  PEGBOARD_REBASE_TO=repo rebase run "$NEW" || fail "$(cat "$T/out")"
  [ "$(g -C "$T/repo" rev-list --count "main..rebase/$NEW")" = 1 ] || fail "commits"
}

test_temporary_patch_marked_drop_leaves_series() {
  setup
  run_setup_fakes
  check
  PEGBOARD_REBASE_TO=repo rebase run "$NEW" || fail "$(cat "$T/out")"
  local wt="$T/repo/target/rebase/$NEW/repo"
  ! grep -qx temp.patch "$wt/browser/patches/series" || fail "still in series"
  [ ! -e "$wt/browser/patches/temp.patch" ] || fail "file left"
  ! grep -q temp.patch "$wt/browser/patches/temporary" || fail "still in temporary"
  grep -qx temp.patch "$T/repo/browser/patches/series" || fail "main's series changed"
}

test_apply_conflict_stops_with_the_resume_commands() {
  setup
  run_setup_fakes
  check
  ! FAKE_APPLY_FAIL=1 rebase run "$NEW" || fail "went on"
  grep -q "PEGBOARD_APPLY_FROM=<next patch>" "$T/out" || fail "$(cat "$T/out")"
  grep -q "PEGBOARD_REBASE_FROM=build-dev browser/scripts/rebase.sh run $NEW" "$T/out" || fail "$(cat "$T/out")"
  [ ! -e "$T/repo/target/rebase/$NEW/stages/apply.done" ] || fail "apply marked done"
  [ ! -e "$T/repo/target/rebase/build.lock" ] || fail "lock left"
  ! grep -q "^build.sh" "$T/tools.log" || fail "built"
}

test_build_dev_checks_the_tree_head() {
  setup
  run_setup_fakes
  check
  PEGBOARD_REBASE_TO=apply rebase run "$NEW" || fail "$(cat "$T/out")"
  g -C "$T/src" commit -q --allow-empty -m "a fix on top"
  ! PEGBOARD_REBASE_FROM=build-dev rebase run "$NEW" || fail "built"
  grep -q "is not \"rebrand-strings (generated)\"" "$T/out" || fail "$(cat "$T/out")"
  g -C "$T/src" checkout -q --detach
  ! PEGBOARD_REBASE_FROM=build-dev rebase run "$NEW" || fail "built off the branch"
  ! grep -q "^build.sh" "$T/tools.log" || fail "built"
}

test_adopt_commits_exported_patches() {
  setup
  run_setup_fakes
  check
  ! rebase adopt "$NEW" || fail "adopted before apply"
  PEGBOARD_REBASE_TO=apply rebase run "$NEW" || fail "$(cat "$T/out")"
  rebase adopt "$NEW" || fail "$(cat "$T/out")"
  [ "$(g -C "$T/repo" log -1 --format=%s "rebase/$NEW")" = "build(browser): Chromium $NEW" ] || fail "no commit"
  g -C "$T/repo" show "rebase/$NEW" -- browser/patches/p-merged.patch | grep -q "^+# exported" || fail "not the export"
  grep -q "release.sh preflight 5" "$T/out" || fail "$(cat "$T/out")"
  grep -q "approval" "$T/out" || fail "$(cat "$T/out")"
  [ "$(g -C "$T/repo" rev-parse main)" = "$(g -C "$T/repo" rev-parse "rebase/$NEW~2")" ] || fail "main moved"
  [ ! -e "$T/forbidden.log" ] || fail "$(cat "$T/forbidden.log")"
}

test_adopt_major_swaps_the_trees_in_dev_env() {
  setup
  run_setup_fakes
  releases "$MAJOR:$(g -C "$T/origin.git" rev-parse "$MAJOR^{commit}"):2"
  echo "PEGBOARD_REBASE_SRC=$T/second/src" >> "$T/repo/target/dev.env"
  check
  FAKE_V="$MAJOR" FAKE_EXPORT_REPO="$T/repo/target/rebase/$MAJOR/repo" PEGBOARD_REBASE_TO=apply rebase run "$MAJOR" ||
    fail "$(cat "$T/out")"
  FAKE_EXPORT_REPO="$T/repo/target/rebase/$MAJOR/repo" rebase adopt "$MAJOR" || fail "$(cat "$T/out")"
  [ "$(sort "$T/repo/target/dev.env" | tr '\n' ' ')" = "PEGBOARD_REBASE_SRC=$T/src PEGBOARD_SRC=$T/second/src " ] ||
    fail "$(cat "$T/repo/target/dev.env")"
  grep -q "rm -rf $T/src/out/Pegboard" "$T/out" || fail "$(cat "$T/out")"
  [ -d "$T/src/.git" ] || fail "removed the old tree"
  # Again: the trees stay swapped and the export is from V's tree.
  : > "$T/tools.log"
  FAKE_EXPORT_REPO="$T/repo/target/rebase/$MAJOR/repo" rebase adopt "$MAJOR" || fail "$(cat "$T/out")"
  [ "$(sort "$T/repo/target/dev.env" | tr '\n' ' ')" = "PEGBOARD_REBASE_SRC=$T/src PEGBOARD_SRC=$T/second/src " ] ||
    fail "flipped back: $(cat "$T/repo/target/dev.env")"
  grep -q "^export.sh $T/second/src " "$T/tools.log" || fail "$(cat "$T/tools.log")"
}

test_adopt_needs_the_tree_on_v_and_warns_without_tests() {
  setup
  run_setup_fakes
  check
  PEGBOARD_REBASE_TO=apply rebase run "$NEW" || fail "$(cat "$T/out")"
  rebase adopt "$NEW" || fail "$(cat "$T/out")"
  grep -q "no test results" "$T/out" || fail "no warning: $(cat "$T/out")"
  g -C "$T/src" commit -q --allow-empty -m "on top"
  : > "$T/tools.log"
  ! rebase adopt "$NEW" || fail "adopted a tree off V's generated commit"
  ! grep -q "^export.sh" "$T/tools.log" || fail "exported"
}

test_run_refuses_a_leftover_branch() {
  setup
  run_setup_fakes
  check
  g -C "$T/repo" branch "rebase/$NEW" main
  ! PEGBOARD_REBASE_TO=repo rebase run "$NEW" || fail "reused a leftover branch"
  grep -q "exists without its worktree" "$T/out" || fail "$(cat "$T/out")"
}

# ---- schedule ----

schedule_setup() {
  setup
  cp "$SCRIPTS_DIR/../rebase/app.pegboard.rebase-check.plist.in" "$T/repo/browser/rebase/"
  mkdir -p "$T/home"
  printf '#!/usr/bin/env bash\necho "launchctl $*" >> "%s/launchctl.log"\n' "$T" > "$T/bin/launchctl"
  chmod +x "$T/bin/launchctl"
  export HOME="$T/home"
}

plist() {
  plutil -extract "$1" "${2:-json}" -o - "$T/home/Library/LaunchAgents/app.pegboard.rebase-check.plist"
}

test_plist_runs_only_check() {
  schedule_setup
  rebase schedule install || fail "$(cat "$T/out")"
  [ "$(plist ProgramArguments | python3 -I -c 'import json,sys; print(json.load(sys.stdin))')" = \
    "['$T/repo/browser/scripts/rebase.sh', 'check']" ] || fail "$(plist ProgramArguments)"
  [ "$(plist EnvironmentVariables | python3 -I -c 'import json,sys; print(sorted(json.load(sys.stdin)))')" = "['PATH']" ] ||
    fail "$(plist EnvironmentVariables)"
  local path
  path="$(plist EnvironmentVariables.PATH raw)"
  case "$path" in /usr/bin:/bin:/usr/sbin:/sbin*) ;; *) fail "PATH $path" ;; esac
  case "$path" in *depot_tools* | *"$T/bin"*) fail "PATH has $path" ;; esac
  [ "$(plist StartCalendarInterval.Hour raw):$(plist StartCalendarInterval.Minute raw)" = "9:30" ] || fail "time"
  [ "$(plist StandardOutPath raw)" = "$T/repo/target/rebase/check.log" ] || fail "log"
  ! grep -q "PEGBOARD_SIGN\|PEGBOARD_RELEASE\|sign_update\|release.sh" \
    "$T/home/Library/LaunchAgents/app.pegboard.rebase-check.plist" || fail "release settings in the plist"
}

test_install_does_not_load() {
  schedule_setup
  rebase schedule install || fail "$(cat "$T/out")"
  [ ! -e "$T/launchctl.log" ] || fail "called launchctl: $(cat "$T/launchctl.log")"
  grep -q "launchctl bootstrap gui/$(id -u) $T/home/Library/LaunchAgents/app.pegboard.rebase-check.plist" "$T/out" ||
    fail "$(cat "$T/out")"
  rebase schedule uninstall || fail "$(cat "$T/out")"
  [ ! -e "$T/launchctl.log" ] || fail "called launchctl"
  [ ! -e "$T/home/Library/LaunchAgents/app.pegboard.rebase-check.plist" ] || fail "left the plist"
  grep -q "launchctl bootout gui/$(id -u)/app.pegboard.rebase-check" "$T/out" || fail "$(cat "$T/out")"
}

test_install_only_from_the_main_checkout() {
  schedule_setup
  g -C "$T/repo" worktree add -q "$T/wt" -b other
  mkdir -p "$T/wt/browser/rebase"
  cp "$T/repo/browser/rebase/app.pegboard.rebase-check.plist.in" "$T/wt/browser/rebase/"
  cp "$T/repo/browser/scripts/"*.sh "$T/repo/browser/scripts/"*.py "$T/wt/browser/scripts/"
  ! "$T/wt/browser/scripts/rebase.sh" schedule install > "$T/out" 2>&1 || fail "installed from a worktree"
  grep -q "main checkout" "$T/out" || fail "$(cat "$T/out")"
  rebase schedule install || fail "$(cat "$T/out")"
  "$T/wt/browser/scripts/rebase.sh" schedule status > "$T/out" 2>&1 || true
  grep -q "warning: the plist runs" "$T/out" || fail "$(cat "$T/out")"
}

test_check_log_is_capped() {
  setup
  mkdir -p "$T/repo/target/rebase"
  seq 1 300000 > "$T/repo/target/rebase/check.log"
  check
  [ "$(wc -l < "$T/repo/target/rebase/check.log" | tr -d ' ')" -le 2001 ] || fail "not capped"
  tail -1 "$T/repo/target/rebase/check.log" | grep -q 300000 || fail "lost the last lines"
}

test_plist_lint() {
  schedule_setup
  rebase schedule install || fail "$(cat "$T/out")"
  plutil -lint "$T/home/Library/LaunchAgents/app.pegboard.rebase-check.plist" > /dev/null || fail "lint"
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
