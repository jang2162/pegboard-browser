#!/usr/bin/env bash
# remote-test.sh <Pegboard.app> [suite ...]: runs the fork test suites (browser/rebase/suites;
# default: all of them) on the test machine, in its GUI session (phase 3d design, "시험 기기에서 시험").
#
#   1. preflight on the test machine: the screen is unlocked, no Pegboard or Chrome for Testing
#      runs, the clipboard holds plain text or nothing. Otherwise it says what a person should do
#      and exits 3. It always reminds to disconnect a remote desktop session (that changes the
#      clipboard; there is no sure way to see one from here).
#   2. copies this repository's tracked files (git ls-files, and Cargo.lock) and the app there;
#      the suites' command files fetch the pinned agent-browser there when it is missing
#   3. per suite: writes a command file and has the GUI session's Terminal run it
#      (open -g -a Terminal), waits for its end marker up to the suite's time limit
#   4. fetches each suite's log to target/rebase/<version>/test/<suite>.log and sums its
#      "test result:" lines into summary.json ({suite: {passed, failed, ignored, seconds,
#      timedOut}}) and summary.txt
#   5. stops the agent-browser processes that appeared during the run (and only those) and
#      puts plain text on the clipboard again (the clipboard tests leave rich content)
#   6. removes the run's copy of the app on the test machine (its logs stay), unless
#      PEGBOARD_REMOTE_KEEP_APP=1
# Exit code: 0 every suite passed, 1 failures or a time limit, 3 preflight, 2 usage or setup.
#
# Settings (environment or target/dev.env): PEGBOARD_TEST_HOST, the SSH target (user@host; its
# host key must already be known: StrictHostKeyChecking=yes), PEGBOARD_TEST_DIR, the checkout on
# the test machine, relative to the remote home (no "..", not absolute). On the test machine,
# cargo is ~/.cargo/bin/cargo when it exists, else the login shell's.
set -euo pipefail
SCRIPTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$SCRIPTS_DIR/lib.sh"

# Seconds between looks at a running suite's end marker.
POLL="${PEGBOARD_REMOTE_POLL:-30}"
WORD_RE='^[A-Za-z0-9_=:{}./-]+$'

usage() {
  echo "usage: remote-test.sh <Pegboard.app> [suite ...]" >&2
  exit 2
}

fail_setup() {
  echo "error: $*" >&2
  exit 2
}

# Every connection, rsync's too: no prompt, and only a host key already known. A connection
# that cannot be made, or goes silent (the test machine asleep, the network gone), ends within
# about a minute instead of hanging the run; rsync also gives up on a transfer with no progress
# for RSYNC_TIMEOUT seconds.
SSH_CMD="ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=20 -o ServerAliveInterval=15 -o ServerAliveCountMax=4"
RSYNC_TIMEOUT=300

# Runs the remote script on stdin with the given (checked) arguments.
remote() {
  $SSH_CMD "$HOST" bash -s -- "$@"
}

# The suites file's lines: name, limit, environment, cargo arguments (tab separated).
suites() {
  local line name limit env args w ew aw
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%%#*}"
    [ -n "${line//[[:space:]]/}" ] || continue
    IFS='|' read -r name limit env args <<< "$line"
    name="$(echo "$name" | tr -d '[:space:]')"
    limit="$(echo "$limit" | tr -d '[:space:]')"
    [[ "$name" =~ ^[a-z0-9-]{1,40}$ ]] || fail_setup "suites: bad name: $name"
    [[ "$limit" =~ ^[0-9]{1,6}$ ]] || fail_setup "suites: $name: bad time limit"
    for w in $env $args; do
      [[ "$w" =~ $WORD_RE ]] || fail_setup "suites: $name: a word outside A-Za-z0-9_=:{}./-"
    done
    for w in $env; do
      [[ "$w" =~ ^PEGBOARD_[A-Z_]+=[A-Za-z0-9_:{}./-]*$ ]] || fail_setup "suites: $name: environment words are PEGBOARD_*=value"
    done
    # Words joined by single spaces.
    read -r -a ew <<< "$env"
    read -r -a aw <<< "$args"
    printf '%s\t%s\t%s\t%s\n' "$name" "$limit" "${ew[*]}" "${aw[*]}"
  done < "$BROWSER_DIR/rebase/suites"
}

main() {
  [ $# -ge 1 ] || usage
  local app="$1" version run_id out wanted=() all name limit env args start rc=0 s
  shift
  wanted=("$@")
  load_dev_env
  HOST="${PEGBOARD_TEST_HOST:-}"
  DIR="${PEGBOARD_TEST_DIR:-}"
  [[ "$HOST" =~ ^[A-Za-z0-9_][A-Za-z0-9._-]{0,63}@[A-Za-z0-9][A-Za-z0-9.-]{0,252}$ ]] ||
    fail_setup "set PEGBOARD_TEST_HOST (user@host) in target/dev.env"
  [[ "$DIR" =~ ^[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*$ ]] && [[ "/$DIR/" != */../* ]] && [[ "/$DIR/" != */./* ]] ||
    fail_setup "PEGBOARD_TEST_DIR must be a path relative to the remote home, without .."
  [ -d "$app/Contents" ] || fail_setup "$app is not an app"
  version="$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")"
  is_version "$version" || fail_setup "$app has no Chromium version"
  all="$(suites)"
  for s in ${wanted[@]+"${wanted[@]}"}; do
    awk -F'\t' -v n="$s" '$1 == n { f = 1 } END { exit !f }' <<< "$all" || fail_setup "no suite $s"
  done
  out="${PEGBOARD_REMOTE_TEST_OUT:-$REBASE_DIR/$version/test}"
  mkdir -p "$out"
  run_id="$(date +%Y%m%d-%H%M%S)"

  # 1. Preflight.
  local pre
  pre="$(remote << 'SH'
# op: preflight
locked=0
if ioreg -n Root -d1 -a 2> /dev/null | grep -A1 CGSSessionScreenIsLocked | grep -q '<true/>'; then locked=1; fi
running=$(pgrep -f 'Pegboard.app/Contents/MacOS/Pegboard|Google Chrome for Testing.app/Contents/MacOS' | wc -l | tr -d ' ')
info=$(osascript -e 'clipboard info' 2> /dev/null || true)
clip=plain
if [ -n "$(printf '%s' "$info" | tr ',' '\n' | grep -vE '^ *(«class (utf8|ut16)»|string|Unicode text|[0-9]+) *$' | grep -v '^ *$')" ]; then clip=rich; fi
echo "locked=$locked running=$running clipboard=$clip"
SH
  )" || fail_setup "cannot reach $HOST over SSH (is its host key known, is it on?)"
  echo "preflight: $pre"
  echo "person: disconnect any remote desktop session to the test machine (it changes the clipboard)."
  local stop=0
  if [[ "$pre" == *"locked=1"* ]]; then
    echo "person: unlock the test machine's screen."
    stop=1
  fi
  if [[ ! "$pre" =~ running=0( |$) ]]; then
    echo "person: quit the Pegboard or Chrome for Testing that runs on the test machine."
    stop=1
  fi
  if [[ "$pre" == *"clipboard=rich"* ]]; then
    echo "person: copy some plain text on the test machine (the clipboard holds something else)."
    stop=1
  fi
  [ "$stop" = 0 ] || exit 3

  # 2. Copy the repository's tracked files and the app.
  local rdir="$DIR/target/remote-test/$run_id"
  remote "$rdir" "$DIR" << 'SH'
# op: prepare
mkdir -p "$HOME/$1"
pgrep -f "$HOME/$2/vendor/agent-browser/agent-browser" > "$HOME/$1/agent-browser.before" || true
SH
  (cd "$REPO_ROOT" && { git ls-files; echo Cargo.lock; }) |
    rsync -a --timeout="$RSYNC_TIMEOUT" -e "$SSH_CMD" --files-from=- "$REPO_ROOT/" "$HOST:$DIR/"
  rsync -a --timeout="$RSYNC_TIMEOUT" -e "$SSH_CMD" --delete "$app/" "$HOST:$rdir/Pegboard.app/"

  # 3-5. Each suite.
  local results="$out/results.tsv"
  : > "$results"
  while IFS=$'\t' read -r -u 3 name limit env args; do
    if [ ${#wanted[@]} -gt 0 ]; then
      printf '%s\n' ${wanted[@]+"${wanted[@]}"} | grep -qx "$name" || continue
    fi
    env="${env//\{app\}/\$HOME/$rdir/Pegboard.app}"
    args="${args//\{app\}/\$HOME/$rdir/Pegboard.app}"
    echo "== $name (up to $limit s)"
    start="$(date +%s)"
    # env and args hold only checked words and $HOME: single quotes keep them one argument each
    # through the remote shell, and the command file's shell expands $HOME.
    remote "$rdir" "$name" "$DIR" "'$env'" "'$args'" << 'SH'
# op: start
run="$HOME/$1" name="$2"
{
  echo '#!/bin/zsh -l'
  echo "echo \$\$ > '$run/$name.pid'"
  echo "cd \"\$HOME/$3\" || exit 1"
  echo 'printf plain | pbcopy'
  echo 'CARGO=cargo; [ -x "$HOME/.cargo/bin/cargo" ] && CARGO="$HOME/.cargo/bin/cargo"'
  echo '[ -x vendor/agent-browser/agent-browser ] || scripts/fetch-agent-browser.sh'
  echo "env $4 \"\$CARGO\" test $5 > '$run/$name.log' 2>&1"
  echo "echo \"exit \$?\" >> '$run/$name.log'"
  echo "touch '$run/$name.done'"
} > "$run/$name.command"
chmod +x "$run/$name.command"
open -g -a Terminal "$run/$name.command"
SH
    local timed_out=0
    while :; do
      if remote "$rdir" "$name" << 'SH'
# op: poll
test -f "$HOME/$1/$2.done"
SH
      then
        break
      fi
      if [ $(($(date +%s) - start)) -ge "$limit" ]; then
        timed_out=1
        remote "$rdir" "$name" << 'SH'
# op: kill
pid=$(cat "$HOME/$1/$2.pid" 2> /dev/null || true)
tree() { for c in $(pgrep -P "$1"); do tree "$c"; done; kill "$1" 2> /dev/null || true; }
[ -z "$pid" ] || tree "$pid"
SH
        break
      fi
      sleep "$POLL"
    done
    remote "$rdir" "$name" << 'SH' > "$out/$name.log" || true
# op: fetch
cat "$HOME/$1/$2.log" 2> /dev/null || true
SH
    remote "$rdir" "$DIR" << 'SH'
# op: cleanup
# The clipboard tests leave rich content behind; the next preflight wants plain text.
printf plain | pbcopy 2> /dev/null || true
# Only this checkout's agent-browser, and only the ones that appeared during the run.
for p in $(pgrep -f "$HOME/$2/vendor/agent-browser/agent-browser"); do
  grep -qx "$p" "$HOME/$1/agent-browser.before" || kill "$p" 2> /dev/null || true
done
SH
    printf '%s\t%s\t%s\n' "$name" "$(($(date +%s) - start))" "$timed_out" >> "$results"
  done 3<<< "$all"
  # The app copy (hundreds of MB a run) goes; the run's logs and pid files stay.
  # PEGBOARD_REMOTE_KEEP_APP=1 keeps it (a person uses it afterwards, e.g. a manual check).
  if [ "${PEGBOARD_REMOTE_KEEP_APP:-}" = 1 ]; then
    echo "kept on the test machine: $rdir/Pegboard.app"
  else
    remote "$rdir" << 'SH' || true
# op: drop-app
rm -rf -- "$HOME/$1/Pegboard.app"
SH
  fi

  python3 -I - "$out" << 'PY' || rc=$?
import json, os, re, sys
out = sys.argv[1]
summary = {}
for line in open(os.path.join(out, "results.tsv")):
    name, seconds, timed_out = line.rstrip("\n").split("\t")
    p = f = i = 0
    try:
        text = open(os.path.join(out, name + ".log"), errors="replace").read()
    except OSError:
        text = ""
    for m in re.finditer(r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored", text):
        p, f, i = p + int(m[1]), f + int(m[2]), i + int(m[3])
    summary[name] = {"passed": p, "failed": f, "ignored": i, "seconds": int(seconds),
                     "timedOut": timed_out == "1"}
with open(os.path.join(out, "summary.json"), "w") as fh:
    json.dump(summary, fh, indent=1)
lines = [f"- {n}: {s['passed']} passed, {s['failed']} failed, {s['ignored']} ignored, {s['seconds']} s"
         + (" (time limit)" if s["timedOut"] else "") for n, s in summary.items()]
with open(os.path.join(out, "summary.txt"), "w") as fh:
    fh.write("\n".join(lines) + "\n")
print("\n".join(lines))
bad = any(s["failed"] or s["timedOut"] or not s["passed"] for s in summary.values())
sys.exit(1 if bad or not summary else 0)
PY
  exit "$rc"
}

main "$@"
