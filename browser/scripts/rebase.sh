#!/usr/bin/env bash
# rebase.sh: follows Chromium Extended Stable (phase 3d design, "`rebase.sh check`",
# "`rebase.sh run <판>`").
#
#   rebase.sh check     looks for a newer Extended Stable release and tries the patches on it
#                       without building; writes target/rebase/<V>/{report.md,state.json} and
#                       target/rebase/latest.json, and a macOS notification when it matters.
#   rebase.sh run <V>   moves a Chromium tree to V and builds it, in stages (below). Runs for
#                       hours: start it detached (nohup ... &) and watch target/rebase/<V>/run.log.
#   rebase.sh adopt <V> writes the patches back from the tree onto the branch rebase/<V> and
#                       commits; says what to merge and the release.sh command. Publishes nothing.
#   rebase.sh schedule install|status|uninstall
#                       the daily check as a launchd agent (09:30 and at login). install only
#                       writes ~/Library/LaunchAgents/app.pegboard.rebase-check.plist and prints
#                       the launchctl command a person runs; uninstall prints the one to unload.
#
# run's stages: preflight repo tree apply build-dev package-dev test build-release report.
# Each one that finishes leaves target/rebase/<V>/stages/<stage>.done. PEGBOARD_REBASE_FROM=<stage>
# starts at that stage when every stage before it is done; PEGBOARD_REBASE_TO=<stage> stops after
# it. Without FROM every stage runs again from preflight.
#   preflight      V is latest.json's newest release and above the current one; the tree for it
#                  (patch: PEGBOARD_SRC, major: PEGBOARD_REBASE_SRC) has the disk (30 GiB free; a
#                  second tree not made yet: 100 GiB); no build lock; PEGBOARD_BUILD_JOBS <= 8
#   repo           a git worktree target/rebase/<V>/repo on a new branch rebase/<V> from main,
#                  with CHROMIUM_VERSION = V and the temporary patches check marked "drop" removed
#                  (one commit). This repository's own work tree and main are not changed.
#   tree           fetch.sh (the worktree's) on the tree; a major version's tree also gets the
#                  current tag (the patches' original blobs for --3way)
#   apply          PEGBOARD_APPLY_FORCE=1 apply.sh; a conflict stops with the commands to go on
#   build-dev      build.sh <tree> dev, once the tree is pegboard-work on V with the generated
#                  commit last
#   package-dev    package-dev.sh (with Sparkle) to target/rebase/<V>/Pegboard.app
#   test           the test machine's suites (remote-test.sh, when it is there; else skipped and
#                  the commands are in the report)
#   build-release  build.sh <tree> release
#   report         target/rebase/<V>/run-report.md: stage times, the patch budget before and
#                  after, the generated commit's counts, disk
# tree, apply, build-dev and build-release hold target/rebase/build.lock (release.sh build and
# check respect it): one Chromium build at a time.
#
# check only reads: upstream.py (two public sources, every value checked there and again here),
# a fetch of the release tag into the main tree's git (no checkout: the work tree, HEAD and the
# branches stay as they are), a temporary index under target/rebase/<V>/, git diffs, and our
# appcast. It never builds, signs, touches the keychain or publishes: launchd may run it daily.
#
# What check adds to the main tree's git: the tag ref, the objects of that one commit, and the
# commit in .git/shallow (a shallow fetch). Nothing else there changes.
#
# Machine settings (target/dev.env or the environment): PEGBOARD_SRC, the main Chromium tree.
# Without it check only looks the releases up. While target/rebase/build.lock is held (a build
# or a tree change runs), the tree steps are skipped; check holds the lock itself while it uses
# the tree. Any failure still leaves a record (latest.json: tree "error") and a notification.
set -euo pipefail
SCRIPTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$SCRIPTS_DIR/lib.sh"
# git takes these from the environment over -C: a caller's must not redirect check's git.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_CONFIG_PARAMETERS GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE

# Days after an upstream release that our own schedule aims to ship it in (2026-11-10).
TARGET_DAYS=7
# Days after which the feed's status should be signed again (release.sh advisory).
ADVISE_FEED_DAYS=10
# Days of failed lookups in a row before a notification says so.
UNCHECKED_NOTIFY_DAYS=3
# Days a newest release may stay in one source only before a notification says so.
PENDING_NOTIFY_DAYS=2
# Days without any new Extended release after which the lookup itself is suspect (a frozen
# source would otherwise look like "no new release" forever).
FREEZE_DAYS=21

# The state of a running check, for its exit trap.
CHECK_TMP=""
CHECK_DONE=0
LOCK_OWNED=0
SRC_TREE=""

RUN_STAGES="preflight repo tree apply build-dev package-dev test build-release report"
# Free disk the tree needs before a run, in GiB: the main tree; a second tree made from nothing.
MIN_FREE_GIB=30
MIN_FREE_NEW_TREE_GIB=100

usage() {
  die "usage: rebase.sh check | run <version> | adopt <version> | schedule install|status|uninstall"
}

# upstream.py with the tests' fixtures when PEGBOARD_UPSTREAM_FIXTURES is set.
upstream() {
  local cmd="$1"
  shift
  if [ -n "${PEGBOARD_UPSTREAM_FIXTURES:-}" ]; then
    python3 -I "$SCRIPTS_DIR/upstream.py" "$cmd" "$@" --fixtures "$PEGBOARD_UPSTREAM_FIXTURES"
  else
    python3 -I "$SCRIPTS_DIR/upstream.py" "$cmd" "$@"
  fi
}

# The appcast's address, from this repository's GitHub remote (no gh: check calls nothing that
# can publish). Empty when the remote is not on GitHub.
feed_url() {
  local remote owner repo
  remote="$(git -C "$REPO_ROOT" remote get-url origin 2> /dev/null || true)"
  if [[ "$remote" =~ ^(https://github\.com/|git@github\.com:)([A-Za-z0-9-]{1,39})/([A-Za-z0-9._-]{1,100})$ ]]; then
    owner="$(printf '%s' "${BASH_REMATCH[2]}" | tr '[:upper:]' '[:lower:]')"
    repo="${BASH_REMATCH[3]%.git}"
    echo "https://$owner.github.io/$repo/appcast.xml"
  fi
}

# git on the main tree: no automatic gc or maintenance, no hooks, no fsmonitor, literal paths.
tg() {
  git --literal-pathspecs -c gc.auto=0 -c maintenance.auto=false -c core.hooksPath=/dev/null \
    -c core.fsmonitor=false -C "$SRC_TREE" "$@"
}

# The patch names in patches/series, in order.
series_names() {
  sed -e 's/#.*//' -e 's/[[:space:]]//g' "$BROWSER_DIR/patches/series" | grep -v '^$' || true
}

# The files a patch file changes (its "diff --git a/<f> b/<f>" lines).
patch_files() {
  sed -n 's|^diff --git a/\([^ ]*\) b/.*$|\1|p' "$1"
}

# Text from git or a file name, made safe for a report line: printable ASCII, at most 200.
clean() {
  LC_ALL=C tr -cd '[:print:]' <<< "$1" | cut -c1-200
}

# Step 4: the temporary patches. Writes <name>\t<verdict>\t<source> lines: drop (the condition
# holds and the tag already has the change: the patch applies in reverse), review (the condition
# holds but the change is not there as it is: upstream may have fixed it another way), keep.
temporary_verdicts() {
  local v="$1" commit="$2" out="$3" line name source cond file milestone verdict idx
  : > "$out"
  [ -f "$BROWSER_DIR/patches/temporary" ] || return 0
  milestone="${v%%.*}"
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%%#*}"
    [ -n "${line//[[:space:]]/}" ] || continue
    read -r name source cond _ <<< "$line"
    [[ "$name" =~ ^[A-Za-z0-9._-]+\.patch$ ]] || die "patches/temporary: bad patch name: $(clean "$name")"
    [[ "$cond" =~ ^\>=([0-9]{1,4})$ ]] || die "patches/temporary: $name: the condition must be >=<milestone>"
    file="$BROWSER_DIR/patches/$name"
    [ -f "$file" ] || die "patches/temporary names $name, which is not in patches/"
    if [ "$milestone" -lt "${BASH_REMATCH[1]}" ]; then
      verdict=keep
    else
      idx="$WORK/index.reverse"
      rm -f "$idx"
      GIT_INDEX_FILE="$idx" tg read-tree "$commit"
      git mailinfo -k "$WORK/msg" "$WORK/diff" < "$file" > /dev/null
      if GIT_INDEX_FILE="$idx" tg apply --cached -R --check "$WORK/diff" 2> /dev/null; then
        verdict=drop
      else
        verdict=review
      fi
      rm -f "$idx"
    fi
    printf '%s\t%s\t%s\n' "$name" "$verdict" "$(clean "$source")" >> "$out"
  done < "$BROWSER_DIR/patches/temporary"
}

# Step 3: each patch of the series on the tag, in a temporary index (the tree's own index and
# work tree are not used). Writes <name>\t<result>\t<files> lines: clean, merged (3-way),
# conflict (that patch is then left out and the next one tried), dropped (a temporary patch
# step 4 found in the tag).
BAR_VIEW=chrome/browser/ui/views/bookmarks/bookmark_bar_view.cc
BAR_SITE_RE='BookmarkParentFolder::BookmarkBarFolder\(\)|PermanentFolderType::kBookmarkBarNode|BookmarkNode::(Type::)?BOOKMARK_BAR([^A-Z_]|$)'
# Upstream's chrome:// hosts: a page of its own named "pegboard" would collide with
# chrome://pegboard (phase 3-3 design, "리베이스와 감시"; registering the host twice is a CHECK at start).
WEBUI_HOSTS=chrome/common/webui_url_constants.cc

dry_run() {
  local commit="$1" verdicts="$2" out="$3" idx="$WORK/index" name file result files log
  : > "$out"
  rm -f "$idx" "$idx.prev"
  GIT_INDEX_FILE="$idx" tg read-tree "$commit"
  while IFS= read -r name; do
    file="$BROWSER_DIR/patches/$name"
    [ -f "$file" ] || die "series names $name but patches/$name does not exist"
    if awk -F'\t' -v n="$name" '$1 == n && $2 == "drop" { f = 1 } END { exit !f }' "$verdicts"; then
      printf '%s\tdropped\t\n' "$name" >> "$out"
      continue
    fi
    git mailinfo -k "$WORK/msg" "$WORK/diff" < "$file" > /dev/null
    files="$(patch_files "$WORK/diff" | tr '\n' ' ')"
    if GIT_INDEX_FILE="$idx" tg apply --cached --check "$WORK/diff" 2> /dev/null; then
      GIT_INDEX_FILE="$idx" tg apply --cached "$WORK/diff"
      result=clean
      files=""
    else
      cp "$idx" "$idx.prev"
      if log="$(GIT_INDEX_FILE="$idx" tg apply --cached --3way "$WORK/diff" 2>&1)"; then
        result=merged
      else
        result=conflict
        files="$(sed -n "s/^Applied patch to '\(.*\)' with conflicts\.$/\1/p" <<< "$log" | tr '\n' ' ')"
        [ -n "$files" ] || files="$(sed -n 's/^error: \(.*\)$/\1/p' <<< "$log" | head -3 | tr '\n' ' ')"
        mv "$idx.prev" "$idx"
      fi
      rm -f "$idx.prev"
    fi
    printf '%s\t%s\t%s\n' "$name" "$result" "$(clean "$files")" >> "$out"
  done < <(series_names)
  # The bookmark bar's sites of "the bookmark bar folder" that pegboard-bookmark-sets.patch did
  # not change (phase 3-2 design, "리베이스와 감시"): a new one upstream added shows the default, quietly.
  if GIT_INDEX_FILE="$idx" tg cat-file -e ":$BAR_VIEW" 2> /dev/null; then
    { GIT_INDEX_FILE="$idx" tg show ":$BAR_VIEW" | grep -cE "$BAR_SITE_RE" || true; } \
      > "${out%/*}/barsites.txt"
  fi
  if GIT_INDEX_FILE="$idx" tg cat-file -e ":$WEBUI_HOSTS" 2> /dev/null; then
    { GIT_INDEX_FILE="$idx" tg show ":$WEBUI_HOSTS" | grep -cE '"pegboard"' || true; } \
      > "${out%/*}/hostcollision.txt"
  fi
  rm -f "$idx"
}

# Step 5: what changed between the current tag and V in the files we rely on: those the patches
# change and those browser/rebase/watch names. Writes <file>\t<added>\t<deleted> lines (changed
# files only) and the minimum macOS of both versions.
watch_diff() {
  local old="$1" v="$2" commit="$3" out="$4" macos="$5" files=() name line f
  : > "$out"
  while IFS= read -r name; do
    while IFS= read -r f; do files+=("$f"); done < <(patch_files "$BROWSER_DIR/patches/$name")
  done < <(series_names)
  if [ -f "$BROWSER_DIR/rebase/watch" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      line="${line%%#*}"
      line="${line//[[:space:]]/}"
      [ -n "$line" ] && files+=("$line")
    done < "$BROWSER_DIR/rebase/watch"
  fi
  if tg rev-parse -q --verify "refs/tags/$old^{commit}" > /dev/null; then
    tg diff --numstat "refs/tags/$old^{commit}" "$commit" -- "${files[@]}" |
      awk -F'\t' '{ print $3 "\t" $1 "\t" $2 }' > "$out"
  else
    echo "-	old tag $old is not in the tree" > "$out"
  fi
  {
    echo "$old	$(min_macos "refs/tags/$old^{commit}")"
    echo "$v	$(min_macos "$commit")"
  } > "$macos"
}

# mac_min_system_version at a commit ("" when the commit or the line is missing).
min_macos() {
  tg show "$1:build/config/mac/mac_sdk.gni" 2> /dev/null |
    sed -n 's/^[[:space:]]*mac_min_system_version[[:space:]]*=[[:space:]]*"\([0-9.]\{1,10\}\)".*$/\1/p' |
    head -1
}

# Shows a macOS notification once a day per message (target/rebase/notified).
notify() {
  local msg="$1" today stamp
  [ -n "$msg" ] || return 0
  today="$(date +%F)"
  stamp="$today	$(printf '%s' "$msg" | shasum -a 256 | cut -c1-16)"
  if [ -f "$REBASE_DIR/notified" ] && grep -qxF "$stamp" "$REBASE_DIR/notified"; then
    return 0
  fi
  # The message goes in as an argument, never into the script text.
  osascript -e 'on run argv' -e 'display notification (item 1 of argv) with title "Pegboard rebase"' \
    -e 'end run' "$msg" > /dev/null 2>&1 || true
  { grep "^$today	" "$REBASE_DIR/notified" 2> /dev/null || true; echo "$stamp"; } > "$REBASE_DIR/notified.new"
  mv "$REBASE_DIR/notified.new" "$REBASE_DIR/notified"
}

# The exit trap: frees the lock check took, removes its scratch directory, and when check did
# not finish, records that (latest.json, tree "error", a fixed reason) and notifies.
check_exit() {
  local rc=$?
  set +e
  if [ "$LOCK_OWNED" = 1 ]; then
    release_build_lock
    LOCK_OWNED=0
  fi
  [ -z "$CHECK_TMP" ] || rm -rf "$CHECK_TMP"
  if [ "$CHECK_DONE" != 1 ]; then
    mkdir -p "$REBASE_DIR"
    python3 -I - "$REBASE_DIR/latest.json" << 'PY'
import datetime, json, os, sys
now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
state = {"checkedAt": now, "sourcesOk": False, "tree": "error",
         "reason": "rebase check failed (its output says why)"}
with open(sys.argv[1] + ".new", "w") as f:
    f.write(json.dumps(state, indent=1) + "\n")
os.replace(sys.argv[1] + ".new", sys.argv[1])
PY
    notify "rebase check failed"
  fi
  exit "$rc"
}

# Takes target/rebase/build.lock for the tree steps; false when someone else holds it.
take_lock() {
  if acquire_build_lock "$1" check; then
    LOCK_OWNED=1
    return 0
  fi
  return 1
}

# launchd appends check's output to target/rebase/check.log: keep its last lines only (in
# place: launchd holds the file open).
cap_check_log() {
  local log="$REBASE_DIR/check.log" kept
  [ -f "$log" ] && [ "$(stat -f %z "$log")" -gt 1048576 ] || return 0
  kept="$(tail -n 2000 "$log")"
  printf '%s\n' "$kept" > "$log"
}

cmd_check() {
  local current tmp ok=1 v="" commit="" kind="" tree="none" tag_commit="" url
  trap check_exit EXIT
  cap_check_log
  load_dev_env
  current="$(chromium_tag)"
  is_version "$current" || die "browser/CHROMIUM_VERSION is not a version"
  mkdir -p "$REBASE_DIR"
  CHECK_TMP="$(mktemp -d "$REBASE_DIR/.check.XXXXXX")"
  tmp="$CHECK_TMP"

  # 1. The releases (upstream.py checks every value; the fields are checked again here).
  if upstream releases --channel extended --platform mac > "$tmp/releases.json" 2> "$tmp/releases.err"; then
    read -r v commit kind < <(python3 -I - "$tmp/releases.json" "$current" << 'PY'
import json, sys
rel = json.load(open(sys.argv[1]))["releases"]
cur = tuple(int(p) for p in sys.argv[2].split("."))
top = rel[0]
key = tuple(int(p) for p in top["version"].split("."))
kind = "none" if key <= cur else ("patch" if key[0] == cur[0] else "major")
print(top["version"], top["commit"], kind)
PY
    )
    is_version "$v" && [[ "$commit" =~ ^[0-9a-f]{40}$ ]] && [[ "$kind" =~ ^(none|patch|major)$ ]] ||
      die "upstream.py gave an unexpected answer"
  else
    ok=0
  fi
  if [ "$ok" = 1 ]; then
    WORK="$REBASE_DIR/$v"
  else
    WORK="$REBASE_DIR/unchecked"
  fi
  mkdir -p "$WORK"

  # 2-5. The tree steps, for a newer release.
  : > "$tmp/patches.tsv"
  : > "$tmp/temporary.tsv"
  : > "$tmp/watch.tsv"
  : > "$tmp/macos.tsv"
  : > "$tmp/barsites.txt"
  : > "$tmp/hostcollision.txt"
  if [ "$ok" = 1 ] && [ "$kind" != none ]; then
    if [ -z "${PEGBOARD_SRC:-}" ] || [ ! -d "${PEGBOARD_SRC:-}/.git" ]; then
      tree=no-tree
    elif ! take_lock "$v"; then
      tree=locked
    else
      SRC_TREE="$PEGBOARD_SRC"
      if ! tg rev-parse -q --verify "refs/tags/$v" > /dev/null; then
        tg fetch -q --no-tags --no-recurse-submodules --depth 1 origin "refs/tags/$v:refs/tags/$v" \
          2> /dev/null || tree=fetch-failed
      fi
      if [ "$tree" = none ]; then
        # A tag that is not a commit, or another commit than chromiumdash names: nothing is tried.
        tag_commit="$(tg rev-parse -q --verify "refs/tags/$v^{commit}")" || tag_commit=""
        if [ "$tag_commit" != "$commit" ]; then
          tree=tag-mismatch
        else
          tree=checked
          temporary_verdicts "$v" "$commit" "$tmp/temporary.tsv"
          dry_run "$commit" "$tmp/temporary.tsv" "$tmp/patches.tsv"
          watch_diff "$current" "$v" "$commit" "$tmp/watch.tsv" "$tmp/macos.tsv"
        fi
      fi
      release_build_lock
      LOCK_OWNED=0
    fi
  fi

  # 6. Our feed and, for a newer release, its blog post (information only).
  : > "$tmp/feed.json"
  url="$(feed_url)"
  if [ -n "$url" ]; then
    upstream feed --url "$url" > "$tmp/feed.json" 2> /dev/null || : > "$tmp/feed.json"
  fi
  : > "$tmp/advisory.json"
  if [ "$ok" = 1 ] && [ "$kind" != none ]; then
    upstream advisory --version "$v" > "$tmp/advisory.json" 2> /dev/null || : > "$tmp/advisory.json"
  fi

  # 7, 8. The records, the report and the notification text.
  python3 -I - "$tmp" "$WORK" "$REBASE_DIR" "$current" "$ok" "$tree" "$TARGET_DAYS" \
    "$ADVISE_FEED_DAYS" "$UNCHECKED_NOTIFY_DAYS" "$kind" "$PENDING_NOTIFY_DAYS" "$FREEZE_DAYS" << 'PY'
import datetime, json, os, re, sys

tmp, work, rebase_dir, current, ok, tree = sys.argv[1:7]
target_days, advise_days, unchecked_days = (int(x) for x in sys.argv[7:10])
kind = sys.argv[10]
pending_days, freeze_days = int(sys.argv[11]), int(sys.argv[12])
ok = ok == "1"
now = datetime.datetime.now(datetime.timezone.utc)


def key(v):
    return tuple(int(p) for p in v.split("."))


def parse(t):
    return datetime.datetime.fromisoformat(t.replace("Z", "+00:00"))


def tsv(name):
    with open(os.path.join(tmp, name)) as f:
        return [line.rstrip("\n").split("\t") for line in f if line.strip()]


def load(name):
    try:
        with open(os.path.join(tmp, name)) as f:
            text = f.read().strip()
        return json.loads(text) if text else None
    except ValueError:
        return None


def safe(s):
    """Text for the report: only [A-Za-z0-9 .:/_()-], at most 200 characters."""
    return re.sub(r"[^A-Za-z0-9 .:/_()-]", "", str(s), flags=re.ASCII)[:200]


latest_path = os.path.join(rebase_dir, "latest.json")
try:
    with open(latest_path) as f:
        previous = json.load(f)
except (OSError, ValueError):
    previous = {}

state = {"current": current, "checkedAt": now.strftime("%Y-%m-%dT%H:%M:%SZ"), "sourcesOk": ok,
         "tree": tree}
lines = [f"# Pegboard rebase check ({state['checkedAt']})", ""]
notes = []
if ok:
    rel = load("releases.json")
    newest = rel["releases"][0]
    v = newest["version"]
    late = [r for r in rel["releases"] if key(r["version"]) > key(current)]
    late.sort(key=lambda r: key(r["version"]))
    oldest = (now - parse(late[0]["released"])).days if late else 0
    state.update({"latest": v, "kind": kind, "late": [[r["version"], r["released"]] for r in late],
                  "oldestLateDays": oldest, "pending": rel.get("pending", []),
                  "commit": newest["commit"]})
    lines += [f"- Current: `{current}`", f"- Newest Extended Stable (mac): `{v}` ({newest['released']}, "
              f"commit `{newest['commit']}`)", f"- Kind: **{kind}**"]
    newest_age = (now - parse(newest["released"])).days
    if newest_age > freeze_days:
        lines.append(f"- **The newest Extended release is {newest_age} days old**: is a source frozen?")
        notes.append(f"No Extended release for {newest_age} days (check the sources)")
    if late:
        lines.append(f"- Behind by {len(late)}: " + ", ".join(
            f"`{r['version']}` ({r['released'][:10]})" for r in late)
            + f"; the oldest came out {oldest} days ago (our target: {target_days})")
    if state["pending"]:
        same = previous.get("pending") == state["pending"] and previous.get("pendingSince")
        state["pendingSince"] = same or state["checkedAt"]
        waited = (now - parse(state["pendingSince"])).days
        lines.append(f"- **Pending** (in one source only since {state['pendingSince'][:10]}): "
                     + ", ".join(f"`{p}`" for p in state["pending"]))
        if waited >= pending_days:
            notes.append(f"Pending upstream release for {waited} days: " + ", ".join(state["pending"]))
    adv = load("advisory.json")
    if adv:
        state["advisory"] = adv
        counts = ", ".join(f"{k} {n}" for k, n in adv.get("cves", {}).items()) or "no CVE lines"
        lines.append(f"- Release post: {adv.get('url') or '(no address)'} ({counts})")
    if kind == "none":
        lines.append("")
        lines.append("Pending: see above." if state["pending"] else "No new release.")
    else:
        notes.append(f"New Extended Stable {v} ({kind})")
else:
    try:
        with open(os.path.join(tmp, "releases.err")) as f:
            reason = safe(f.readline().strip())
    except OSError:
        reason = ""
    state.update({"latest": None, "kind": None, "reason": reason})
    since = previous.get("uncheckedSince") if previous.get("sourcesOk") is False else None
    state["uncheckedSince"] = since or state["checkedAt"]
    lines += [f"- Current: `{current}`", "- **Unchecked**:", "", "```",
              reason or "the sources did not answer", "```"]
    if (now - parse(state["uncheckedSince"])).days >= unchecked_days:
        notes.append(f"Upstream releases unchecked for {unchecked_days}+ days")

tree_words = {
    "none": None,
    "no-tree": "no main tree (PEGBOARD_SRC): only the lookup was done",
    "locked": "skipped: a build or tree change holds target/rebase/build.lock",
    "fetch-failed": "could not fetch the tag into the main tree",
    "tag-mismatch": "**tag mismatch**: the tree's tag is not the commit chromiumdash names; nothing was tried",
    "checked": None,
}
if tree_words.get(tree):
    lines += ["", f"Tree: {tree_words[tree]}"]
    if tree == "tag-mismatch":
        notes.append(f"Tag mismatch for {state.get('latest')}")

patches = [{"name": safe(r[0]), "result": r[1],
            "files": [safe(f) for f in (r[2].split() if len(r) > 2 else [])]}
           for r in tsv("patches.tsv")]
temporary = [{"name": r[0], "verdict": r[1], "source": r[2] if len(r) > 2 else ""}
             for r in tsv("temporary.tsv")]
watch = {safe(r[0]): f"+{safe(r[1])} -{safe(r[2])}" for r in tsv("watch.tsv") if len(r) == 3}
macos = {r[0]: (r[1] if len(r) > 1 else "") for r in tsv("macos.tsv")}
state.update({"patches": patches, "temporary": temporary, "watch": watch, "minMacos": macos})
if tree == "checked":
    lines += ["", "## Patches (dry run on the tag, temporary index)", "", "| patch | result | files |",
              "|---|---|---|"]
    lines += [f"| {p['name']} | {p['result']} | {' '.join(p['files'])} |" for p in patches]
    if any(p["result"] == "conflict" for p in patches):
        notes.append("Patch conflict: " + ", ".join(p["name"] for p in patches
                                                    if p["result"] == "conflict"))
    if temporary:
        words = {"drop": "drop (the tag has the change)",
                 "review": "review (the condition holds, the change is not there as is)",
                 "keep": "keep (below the condition)"}
        lines += ["", "## Temporary patches", ""]
        lines += [f"- {t['name']} ({t['source']}): {words[t['verdict']]}" for t in temporary]
    lines += ["", "## Upstream files we rely on that changed", ""]
    lines += [f"- {f}: {s}" for f, s in sorted(watch.items())] or ["- none"]
    lines += ["", "Minimum macOS: " + ", ".join(f"`{v}` {m or '?'}" for v, m in macos.items())]
    with open(os.path.join(tmp, "barsites.txt")) as f:
        bar = f.read().strip()
    state["barSitesLeft"] = int(bar) if bar.isdigit() else None
    if bar.isdigit():
        lines += ["", f"Bookmark bar sites left (bookmark_bar_view.cc after the patches): {bar}"
                  + (" -- a person should look: each shows the default, not the bookmark set"
                     if int(bar) else "")]
        if int(bar):
            notes.append(f"{bar} bookmark bar sites left unpatched")
    with open(os.path.join(tmp, "hostcollision.txt")) as f:
        host = f.read().strip()
    state["pegboardHostUpstream"] = int(host) if host.isdigit() else None
    if host.isdigit():
        lines += ["", f"chrome://pegboard host upstream (webui_url_constants.cc): {host}"
                  + (" -- upstream has a page of that name: Pegboard's page would not register"
                     if int(host) else "")]
        if int(host):
            notes.append("Upstream has a chrome://pegboard host")

feed = load("feed.json")
if feed is not None:
    state["feed"] = feed
    lines += ["", f"Feed: highest N {feed.get('maxN')}, status signed {feed.get('signedAt') or 'never'}"
              " (read without verifying the feed's signature)"]
    if feed.get("signedAt"):
        age = (now - parse(feed["signedAt"])).days
        if age > advise_days:
            notes.append(f"Feed status is {age} days old")
else:
    lines += ["", "Feed: not read"]

if ok and state.get("oldestLateDays", 0) > target_days:
    notes.append(f"{state['oldestLateDays']} days behind {state['late'][0][0]}")

lines += ["", "## Next", ""]
if ok and state["kind"] != "none":
    lines.append(f"- `browser/scripts/rebase.sh run {state['latest']}` (detached; builds for hours)")
if feed is not None and (ok and state["kind"] != "none" or any("Feed status" in n for n in notes)):
    lines.append("- `browser/scripts/release.sh advisory` (the feed's upstream status)")
lines.append("- Publishing a release needs the user's approval each time.")

text = "\n".join(lines) + "\n"
os.makedirs(work, exist_ok=True)
with open(os.path.join(work, "report.md"), "w") as f:
    f.write(text)
data = json.dumps(state, indent=1) + "\n"
with open(os.path.join(work, "state.json"), "w") as f:
    f.write(data)
with open(latest_path + ".new", "w") as f:
    f.write(data)
os.replace(latest_path + ".new", latest_path)
with open(os.path.join(tmp, "notify.txt"), "w") as f:
    f.write("; ".join(notes))
print(f"check: {state.get('latest') or 'unchecked'} ({state.get('kind') or '-'}), tree {tree}; "
      f"report {os.path.join(work, 'report.md')}")
PY
  CHECK_DONE=1
  notify "$(cat "$tmp/notify.txt")"
}

# ---- run and adopt (phase 3d design, "`rebase.sh run <판>`") ----

# The scripts run and adopt call: the worktree's own (its CHROMIUM_VERSION is V), or the tests'
# fakes (PEGBOARD_REBASE_TOOLS_DIR).
tool() {
  local name="$1"
  shift
  "${PEGBOARD_REBASE_TOOLS_DIR:-$RUN_REPO/browser/scripts}/$name" "$@"
}

# A field of latest.json (python expression over d), or "" when it has none.
latest() {
  python3 -I - "$REBASE_DIR/latest.json" "$1" << 'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
except (OSError, ValueError):
    sys.exit(0)
v = {"latest": d.get("latest"), "kind": d.get("kind"), "maxN": (d.get("feed") or {}).get("maxN"),
     "drop": " ".join(t["name"] for t in d.get("temporary", []) if t.get("verdict") == "drop")
     }[sys.argv[2]]
print("" if v is None else v)
PY
}

# Free GiB on the file system of $1 (or of its nearest existing parent).
free_gib() {
  local dir="$1"
  while [ ! -e "$dir" ]; do dir="$(dirname "$dir")"; done
  df -k "$dir" | awk 'NR == 2 { printf "%d\n", $4 / 1048576 }'
}

# Takes the build lock for a stage of V, or stops.
lock_stage() {
  acquire_build_lock "$RUN_V" "$1" ||
    die "target/rebase/build.lock is held ($(build_lock_owner)): one Chromium build at a time"
  LOCK_OWNED=1
}

unlock_stage() {
  release_build_lock
  LOCK_OWNED=0
}

run_exit() {
  local rc=$?
  if [ "$LOCK_OWNED" = 1 ]; then
    release_build_lock
  fi
  exit "$rc"
}

stage_preflight() {
  local latest_v kind current free need
  current="$(chromium_tag)"
  latest_v="$(latest latest)"
  kind="$(latest kind)"
  [ "$latest_v" = "$RUN_V" ] ||
    die "$RUN_V is not the newest release rebase.sh check found (${latest_v:-none}); run check first"
  [ "$(python3 -I "$SCRIPTS_DIR/upstream.py" compare "$RUN_V" "$current")" = 1 ] ||
    die "$RUN_V is not above the current version $current"
  case "$kind" in
    patch | major) ;;
    *) die "latest.json has no kind for $RUN_V" ;;
  esac
  [ "$kind" = "$RUN_KIND" ] || die "the kind changed: run check again"
  local jobs="${PEGBOARD_BUILD_JOBS:-$MAX_BUILD_JOBS}"
  [[ "$jobs" =~ ^[1-9][0-9]*$ ]] && [ "$jobs" -le "$MAX_BUILD_JOBS" ] ||
    die "PEGBOARD_BUILD_JOBS=$jobs: at most $MAX_BUILD_JOBS (more has hung the build machine)"
  ! build_lock_held || die "target/rebase/build.lock is held: one Chromium build at a time"
  need="$MIN_FREE_GIB"
  [ -d "$RUN_TREE/.git" ] || need="$MIN_FREE_NEW_TREE_GIB"
  free="$(free_gib "$RUN_TREE")"
  [ "$free" -ge "$need" ] || die "only $free GiB free for $RUN_TREE; $RUN_KIND needs $need GiB"
  echo "preflight: $RUN_V ($RUN_KIND) on $RUN_TREE, $free GiB free"
}

stage_repo() {
  local name
  if [ ! -d "$RUN_REPO" ]; then
    ! git -C "$REPO_ROOT" rev-parse -q --verify "refs/heads/rebase/$RUN_V" > /dev/null ||
      die "the branch rebase/$RUN_V exists without its worktree: look at it, then delete it (git branch -D rebase/$RUN_V)"
    git -C "$REPO_ROOT" worktree add -q -b "rebase/$RUN_V" "$RUN_REPO" main
  fi
  [ "$(git -C "$RUN_REPO" branch --show-current)" = "rebase/$RUN_V" ] ||
    die "$RUN_REPO is not on rebase/$RUN_V"
  echo "$RUN_V" > "$RUN_REPO/browser/CHROMIUM_VERSION"
  for name in $(latest drop); do
    [[ "$name" =~ ^[A-Za-z0-9._-]+\.patch$ ]] || die "latest.json names a strange patch"
    rm -f "$RUN_REPO/browser/patches/$name"
    grep -vxF "$name" "$RUN_REPO/browser/patches/series" > "$RUN_REPO/browser/patches/series.new" || true
    mv "$RUN_REPO/browser/patches/series.new" "$RUN_REPO/browser/patches/series"
    awk -v n="$name" '$1 != n' "$RUN_REPO/browser/patches/temporary" > "$RUN_REPO/browser/patches/temporary.new"
    mv "$RUN_REPO/browser/patches/temporary.new" "$RUN_REPO/browser/patches/temporary"
    echo "repo: dropped the temporary patch $name (the tag has its change)"
  done
  git -C "$RUN_REPO" add -A browser
  if ! git -C "$RUN_REPO" diff --cached --quiet; then
    git -C "$RUN_REPO" -c user.name=Pegboard -c user.email=noreply@pegboard.invalid \
      -c commit.gpgsign=false commit -q -m "build(browser): Chromium $RUN_V (rebase.sh run)"
  fi
  echo "repo: $RUN_REPO on rebase/$RUN_V"
}

stage_tree() {
  local current
  current="$(chromium_tag)"
  lock_stage tree
  tool fetch.sh "$RUN_TREE"
  if [ "$RUN_KIND" = major ] && ! git -C "$RUN_TREE" rev-parse -q --verify "refs/tags/$current" > /dev/null; then
    git -C "$RUN_TREE" fetch -q --no-tags --depth 1 origin "refs/tags/$current:refs/tags/$current"
  fi
  unlock_stage
}

stage_apply() {
  lock_stage apply
  if ! PEGBOARD_APPLY_FORCE=1 tool apply.sh "$RUN_TREE"; then
    unlock_stage
    {
      echo "apply: a patch does not apply on $RUN_V. To go on:"
      echo "  1. resolve it in $RUN_TREE and commit it with the patch name as subject"
      echo "  2. PEGBOARD_APPLY_FROM=<next patch> $RUN_REPO/browser/scripts/apply.sh $RUN_TREE"
      echo "  3. PEGBOARD_REBASE_FROM=build-dev browser/scripts/rebase.sh run $RUN_V"
    } | tee -a "$RUN_WORK/conflict.txt" >&2
    die "apply stopped"
  fi
  unlock_stage
}

# Whether tree $1 is pegboard-work on V's tag with the generated commit last (what apply.sh
# makes); prints why not.
tree_on_v() {
  if [ "$(git -C "$1" branch --show-current 2> /dev/null)" != "$WORK_BRANCH" ]; then
    echo "$1 is not on $WORK_BRANCH"
  elif ! git -C "$1" merge-base --is-ancestor "refs/tags/$RUN_V^{commit}" HEAD 2> /dev/null; then
    echo "$1's $WORK_BRANCH is not on $RUN_V"
  elif [ "$(git -C "$1" log -1 --format=%s HEAD)" != "$GENERATED_SUBJECT" ]; then
    echo "the last commit of $1 is not \"$GENERATED_SUBJECT\" (run apply.sh to the end)"
  else
    return 0
  fi
  return 1
}

stage_build-dev() {
  local why
  why="$(tree_on_v "$RUN_TREE")" || die "$why"
  lock_stage build-dev
  tool build.sh "$RUN_TREE" dev
  unlock_stage
}

stage_package-dev() {
  PEGBOARD_DEV_SPARKLE=1 tool package-dev.sh "$RUN_TREE" "$RUN_WORK/Pegboard.app"
}

stage_test() {
  local rt="${PEGBOARD_REBASE_TOOLS_DIR:-$RUN_REPO/browser/scripts}/remote-test.sh"
  local rc=0
  if [ -x "$rt" ]; then
    PEGBOARD_REMOTE_TEST_OUT="$RUN_WORK/test" "$rt" "$RUN_WORK/Pegboard.app" || rc=$?
    case "$rc" in
      0) echo "test: every suite passed" ;;
      3) echo "test: not run: the test machine needs a person (above); run the test stage again after" ;;
      *) echo "test: failures or a time limit (exit $rc): fix them before adopting" ;;
    esac
    # The release build goes on either way (overnight); adopting waits for 0 failures.
  else
    {
      echo "test: skipped (no remote-test.sh). On the test machine, in its GUI session:"
      echo "  PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<app> PEGBOARD_TEST_APP=<app> cargo test -p pegboard-core --no-fail-fast -- --ignored --test-threads=1"
    } | tee "$RUN_WORK/test-skipped.txt"
  fi
}

stage_build-release() {
  lock_stage build-release
  tool build.sh "$RUN_TREE" release
  unlock_stage
}

stage_report() {
  local out="$RUN_WORK/run-report.md"
  {
    echo "# rebase.sh run $RUN_V ($RUN_KIND)"
    echo
    echo "Tree: $RUN_TREE. Branch: rebase/$RUN_V ($RUN_REPO)."
    echo
    echo "## Stages"
    echo
    grep -E '^== [a-z-]+ done' "$RUN_WORK/run.log" | sed 's/^== /- /' || true
    echo
    echo "## Patch budget"
    echo
    echo "- before (main): $(cat "$RUN_WORK/budget-before.txt" 2> /dev/null | tr '\n' ' ')"
    echo "- after: $(tool budget.sh "$RUN_TREE" 2>&1 | tr '\n' ' ')"
    echo
    echo "## Generated commit"
    echo
    grep -E 'messages changed|replaced [0-9]+ files' "$RUN_WORK/run.log" | sed 's/^/- /' || true
    echo
    echo "## Tests"
    echo
    cat "$RUN_WORK/test-skipped.txt" "$RUN_WORK/test/summary.txt" 2> /dev/null || echo "(none)"
    echo
    echo "Disk: $(free_gib "$RUN_TREE") GiB free."
    echo
    echo "## Next"
    echo
    echo "- \`browser/scripts/rebase.sh adopt $RUN_V\` once the tests pass (0 failures)"
    echo "- Then merge rebase/$RUN_V and release with release.sh: publishing needs the user's approval."
    if [ "$RUN_KIND" = patch ]; then
      echo "- To give up on $RUN_V and put the main tree back on $(chromium_tag) (main's CHROMIUM_VERSION;"
      echo "  both builds then run again, about 1 h 40 min each):"
      echo "  \`browser/scripts/fetch.sh $RUN_TREE && PEGBOARD_APPLY_FORCE=1 browser/scripts/apply.sh $RUN_TREE\`"
      echo "  (from this repository's main checkout, not the rebase worktree)"
    fi
  } > "$out"
  echo "report: $out"
}

run_stages() {
  local from="$1" to="$2" s running=0 t0
  # This runs in the pipeline's subshell: the lock it takes is freed here.
  trap run_exit EXIT
  for s in $RUN_STAGES; do
    [ "$s" = "$from" ] && running=1
    [ "$running" -eq 1 ] || continue
    t0="$(date +%s)"
    echo "== $s ($(date '+%Y-%m-%d %H:%M:%S'))"
    "stage_$s"
    : > "$RUN_WORK/stages/$s.done"
    echo "== $s done ($(date '+%Y-%m-%d %H:%M:%S'), $(($(date +%s) - t0)) s)"
    if [ "$s" = "$to" ]; then
      echo "== stopping after $s (PEGBOARD_REBASE_TO)"
      return 0
    fi
  done
}

# Sets RUN_V, RUN_KIND, RUN_TREE, RUN_REPO, RUN_WORK for version $1.
run_setup() {
  is_version "$1" || die "not a version: $1"
  RUN_V="$1"
  load_dev_env
  RUN_KIND="$(latest kind)"
  RUN_WORK="$REBASE_DIR/$RUN_V"
  RUN_REPO="$RUN_WORK/repo"
  case "$RUN_KIND" in
    patch)
      [ -n "${PEGBOARD_SRC:-}" ] || die "set PEGBOARD_SRC (target/dev.env): the main tree"
      RUN_TREE="$PEGBOARD_SRC"
      ;;
    major)
      [ -n "${PEGBOARD_REBASE_SRC:-}" ] ||
        die "a major version is built in a second tree: set PEGBOARD_REBASE_SRC in target/dev.env (a path ending in /src; fetch.sh makes it)"
      RUN_TREE="$PEGBOARD_REBASE_SRC"
      ;;
    *) die "latest.json says no newer release (run check)" ;;
  esac
}

cmd_run() {
  local from to s seen=0 before=1
  run_setup "$1"
  from="${PEGBOARD_REBASE_FROM:-preflight}"
  to="${PEGBOARD_REBASE_TO:-}"
  for s in $RUN_STAGES; do [ "$s" = "$from" ] && seen=1; done
  [ "$seen" -eq 1 ] || die "PEGBOARD_REBASE_FROM=$from is not a stage ($RUN_STAGES)"
  if [ -n "$to" ]; then
    seen=0
    for s in $RUN_STAGES; do
      [ "$s" = "$from" ] && seen=2
      [ "$s" = "$to" ] && [ "$seen" -eq 2 ] && seen=3
    done
    [ "$seen" -eq 3 ] || die "PEGBOARD_REBASE_TO=$to is not a stage at or after $from"
  fi
  mkdir -p "$RUN_WORK/stages"
  for s in $RUN_STAGES; do
    [ "$s" = "$from" ] && before=0
    if [ "$before" -eq 1 ]; then
      [ -f "$RUN_WORK/stages/$s.done" ] ||
        die "PEGBOARD_REBASE_FROM=$from needs the $s stage done first"
    else
      rm -f "$RUN_WORK/stages/$s.done"
    fi
  done
  if [ "$from" = preflight ]; then
    "$SCRIPTS_DIR/budget.sh" "${PEGBOARD_SRC:-/nonexistent}" > "$RUN_WORK/budget-before.txt" 2>&1 || true
  fi
  echo "== rebase.sh run $RUN_V ($RUN_KIND) from $from${to:+ to $to}" | tee -a "$RUN_WORK/run.log"
  run_stages "$from" "$to" 2>&1 | tee -a "$RUN_WORK/run.log"
}

cmd_adopt() {
  local next
  run_setup "$1"
  [ -f "$RUN_WORK/stages/apply.done" ] || die "run $RUN_V has not applied the patches yet"
  [ -d "$RUN_REPO" ] || die "no worktree $RUN_REPO (run the repo stage)"
  local swap=0 why
  if [ "$RUN_KIND" = major ]; then
    # Adopted before: the trees are already swapped (PEGBOARD_SRC is V's); not again.
    if tree_on_v "$PEGBOARD_SRC" > /dev/null; then
      RUN_TREE="$PEGBOARD_SRC"
      echo "adopt: target/dev.env already has V's tree as PEGBOARD_SRC: the trees stay"
    else
      swap=1
    fi
  fi
  why="$(tree_on_v "$RUN_TREE")" || die "$why: nothing is exported"
  if [ -f "$RUN_WORK/test/summary.json" ]; then
    if ! python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); sys.exit(1 if any(s["failed"] or s["timedOut"] or not s["passed"] for s in d.values()) else 0)' \
      "$RUN_WORK/test/summary.json"; then
      echo "!!! adopt: the test machine's suites did NOT all pass (target/rebase/$RUN_V/test/summary.txt): fix that before releasing !!!" >&2
    fi
  else
    echo "!!! adopt: no test results for $RUN_V (target/rebase/$RUN_V/test/summary.json): run the suites before releasing !!!" >&2
  fi
  tool export.sh "$RUN_TREE"
  git -C "$RUN_REPO" add -A browser
  if ! git -C "$RUN_REPO" diff --cached --quiet; then
    git -C "$RUN_REPO" -c user.name=Pegboard -c user.email=noreply@pegboard.invalid \
      -c commit.gpgsign=false commit -q -m "build(browser): Chromium $RUN_V"
  fi
  if [ "$swap" = 1 ]; then
    swap_trees
    echo "adopt: target/dev.env now has PEGBOARD_SRC=$PEGBOARD_REBASE_SRC and PEGBOARD_REBASE_SRC=$PEGBOARD_SRC."
    echo "  The old tree's build directories can go (ask first): rm -rf $PEGBOARD_SRC/out/Pegboard $PEGBOARD_SRC/out/Release"
  fi
  next="$(latest maxN)"
  next=$((${next:-0} + 1))
  echo "adopt: merge and push rebase/$RUN_V ($(git -C "$RUN_REPO" log -1 --format=%h))."
  echo "  Then: browser/scripts/release.sh preflight $next (in a terminal), nohup browser/scripts/release.sh canary $next ..."
  echo "  Publishing needs the user's approval."
}

# A major version's tree becomes the main tree: swaps the two in target/dev.env.
swap_trees() {
  local file="$REPO_ROOT/target/dev.env"
  [ -f "$file" ] || die "no target/dev.env to change"
  awk -v a="$PEGBOARD_SRC" -v b="$PEGBOARD_REBASE_SRC" '
    /^PEGBOARD_SRC=/ { print "PEGBOARD_SRC=" b; next }
    /^PEGBOARD_REBASE_SRC=/ { print "PEGBOARD_REBASE_SRC=" a; next }
    { print }' "$file" > "$file.new"
  grep -q '^PEGBOARD_REBASE_SRC=' "$file.new" || echo "PEGBOARD_REBASE_SRC=$PEGBOARD_SRC" >> "$file.new"
  grep -q '^PEGBOARD_SRC=' "$file.new" || echo "PEGBOARD_SRC=$PEGBOARD_REBASE_SRC" >> "$file.new"
  mv "$file.new" "$file"
}

# ---- schedule (phase 3d design, "일정") ----

SCHEDULE_LABEL="app.pegboard.rebase-check"

schedule_plist() {
  echo "$HOME/Library/LaunchAgents/$SCHEDULE_LABEL.plist"
}

# Whether REPO_ROOT is the repository's main checkout (not a linked worktree).
main_worktree() {
  [ "$(git -C "$REPO_ROOT" rev-parse --path-format=absolute --git-dir 2> /dev/null)" = \
    "$(git -C "$REPO_ROOT" rev-parse --path-format=absolute --git-common-dir 2> /dev/null)" ]
}

cmd_schedule() {
  local plist d path
  plist="$(schedule_plist)"
  case "$1" in
    install)
      main_worktree || die "install from the repository's main checkout, not a worktree (the plist keeps this path)"
      [[ "$REPO_ROOT" =~ ^/[A-Za-z0-9\ ._/-]+$ ]] ||
        die "the repository's path has characters launchd's plist would need escaped: $REPO_ROOT"
      # The system directories and the ones git and python3 are in, and nothing else (no
      # depot_tools, no gh). /usr/bin does hold codesign and security: check calls neither
      # (test_rebase.sh check_never_signs_builds_or_publishes).
      path="/usr/bin:/bin:/usr/sbin:/sbin"
      for d in "$(dirname "$(command -v git)")" "$(dirname "$(command -v python3)")"; do
        [[ "$d" =~ ^/[A-Za-z0-9._/-]+$ ]] || die "a strange tool directory: $d"
        case "$d" in *depot_tools*) continue ;; esac
        case ":$path:" in *":$d:"*) ;; *) path="$path:$d" ;; esac
      done
      mkdir -p "$(dirname "$plist")" "$REBASE_DIR"
      sed -e "s|@REBASE_SH@|$SCRIPTS_DIR/rebase.sh|" -e "s|@REPO@|$REPO_ROOT|" \
        -e "s|@PATH@|$path|" -e "s|@LOG@|$REBASE_DIR/check.log|" \
        "$BROWSER_DIR/rebase/$SCHEDULE_LABEL.plist.in" > "$plist.new"
      plutil -lint -s "$plist.new" || die "the plist does not lint"
      mv "$plist.new" "$plist"
      echo "wrote $plist (rebase.sh check at 09:30 and at login)."
      echo "To turn it on, run in a terminal:"
      echo "  launchctl bootstrap gui/$(id -u) $plist"
      echo "and allow the notifications when macOS asks. Run it once now with:"
      echo "  launchctl kickstart gui/$(id -u)/$SCHEDULE_LABEL"
      ;;
    status)
      [ -f "$plist" ] || echo "not installed ($plist is missing)"
      if [ -f "$plist" ]; then
        local runs
        runs="$(plutil -extract ProgramArguments.0 raw -o - "$plist" 2> /dev/null || true)"
        if [ "$runs" != "$SCRIPTS_DIR/rebase.sh" ] || ! main_worktree; then
          echo "warning: the plist runs $runs, not this main checkout's $SCRIPTS_DIR/rebase.sh: install again from the main checkout"
        fi
      fi
      launchctl print "gui/$(id -u)/$SCHEDULE_LABEL" 2> /dev/null |
        grep -E '^[[:space:]]*(state|last exit code|runs) =' || echo "not loaded"
      if [ -f "$REBASE_DIR/check.log" ]; then
        echo "last check: $(grep '^check: ' "$REBASE_DIR/check.log" | tail -1)"
      fi
      ;;
    uninstall)
      echo "To turn it off, run in a terminal:"
      echo "  launchctl bootout gui/$(id -u)/$SCHEDULE_LABEL"
      rm -f "$plist"
      echo "removed $plist"
      ;;
    *) usage ;;
  esac
}

[ $# -ge 1 ] || usage
case "$1" in
  check)
    [ $# -eq 1 ] || usage
    cmd_check
    ;;
  run)
    [ $# -eq 2 ] || usage
    cmd_run "$2"
    ;;
  adopt)
    [ $# -eq 2 ] || usage
    cmd_adopt "$2"
    ;;
  schedule)
    [ $# -eq 2 ] || usage
    cmd_schedule "$2"
    ;;
  *) usage ;;
esac
