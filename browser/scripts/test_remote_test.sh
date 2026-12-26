#!/usr/bin/env bash
# test_remote_test.sh [name-filter]: tests of remote-test.sh with no test machine. Each test_*
# runs in its own subshell and temporary directory ($T). A fake ssh runs the remote scripts
# locally with HOME=$T/rhome and fakes first on PATH ($T/rbin: ioreg, osascript, pgrep, kill,
# open, pbcopy, cargo; their state lives in files under $T); a fake rsync copies to $T/rhome.
set -euo pipefail

SCRIPTS_DIR="$(cd "$(dirname "$0")" && pwd)"

fail() {
  echo "    $*" >&2
  exit 1
}

setup() {
  local name
  mkdir -p "$T/bin" "$T/rbin" "$T/rhome" "$T/repo/browser/scripts" "$T/repo/browser/rebase" "$T/repo/target"
  for name in remote-test.sh lib.sh; do cp "$SCRIPTS_DIR/$name" "$T/repo/browser/scripts/"; done
  cp "$SCRIPTS_DIR/../rebase/suites" "$T/repo/browser/rebase/suites"
  echo "156.0.8078.129" > "$T/repo/browser/CHROMIUM_VERSION"
  echo "lock" > "$T/repo/Cargo.lock"
  git -C "$T/repo" init -q
  git -C "$T/repo" add browser
  printf 'PEGBOARD_TEST_HOST=tester@test.invalid\nPEGBOARD_TEST_DIR=work/pegboard\n' > "$T/repo/target/dev.env"
  mkdir -p "$T/app/Pegboard.app/Contents"
  plutil -create xml1 "$T/app/Pegboard.app/Contents/Info.plist"
  plutil -insert CFBundleShortVersionString -string 156.0.8078.129 "$T/app/Pegboard.app/Contents/Info.plist"
  : > "$T/procs"
  : > "$T/killed"
  cat > "$T/bin/ssh" << 'SH'
#!/usr/bin/env bash
while [ "$1" = -o ]; do shift 2; done
host="$1"
shift
echo "$host" >> "$FAKE/ssh-hosts"
script="$(cat)"
op="$(sed -n 's/^# op: //p' <<< "$script" | head -1)"
echo "$op" >> "$FAKE/ops"
# A clean environment, as sshd gives (only the fakes' settings pass).
# kill is a shell builtin: the fake one is a function put before the script.
script="kill() { echo \"\$1\" >> \"\$FAKE/killed\"; }
$script"
vars=()
while IFS= read -r l; do vars+=("$l"); done < <(env | grep '^FAKE')
printf '%s\n' "$script" | env -i HOME="$FAKE/rhome" PATH="$FAKE/rbin:/usr/bin:/bin:/usr/sbin:/sbin" \
  "${vars[@]}" bash -c "$*"
SH
  cat > "$T/bin/rsync" << 'SH'
#!/usr/bin/env bash
args=()
while [ $# -gt 0 ]; do
  case "$1" in
    -e) echo "$2" >> "$FAKE/rsync-e"; shift 2; continue ;;
    --timeout=*) echo "$1" >> "$FAKE/rsync-timeout" ;;
    *@*:*) args+=("$FAKE/rhome/${1#*:}") ;;
    *) args+=("$1") ;;
  esac
  shift
done
mkdir -p "$FAKE/rhome/work/pegboard"
/usr/bin/rsync "${args[@]}"
SH
  cat > "$T/rbin/ioreg" << 'SH'
#!/usr/bin/env bash
[ "${FAKE_LOCKED:-0}" = 1 ] && printf '<key>CGSSessionScreenIsLocked</key>\n<true/>\n'
echo '<key>IOKitBuildVersion</key>'
SH
  cat > "$T/rbin/osascript" << 'SH'
#!/usr/bin/env bash
echo "${FAKE_CLIP:-«class utf8», 5, «class ut16», 12, string, 5}"
SH
  cat > "$T/rbin/pgrep" << 'SH'
#!/usr/bin/env bash
if [ "$1" = -P ]; then
  awk -v p="$2" '$1 == p { print $2 }' "$FAKE/children"
  exit 0
fi
[ "$1" = -f ] || exit 2
grep -E "$2" "$FAKE/procs" | awk '{ print $1 }' | grep . || exit 1
SH
  cat > "$T/rbin/kill" << 'SH'
#!/usr/bin/env bash
echo "$1" >> "$FAKE/killed"
SH
  cat > "$T/rbin/open" << 'SH'
#!/usr/bin/env bash
echo "open $*" >> "$FAKE/opened"
[ "$1 $2 $3" = "-g -a Terminal" ] || exit 1
nohup bash "$4" > /dev/null 2>&1 &
SH
  cat > "$T/rbin/pbcopy" << 'SH'
#!/usr/bin/env bash
cat > /dev/null
SH
  cat > "$T/rbin/cargo" << 'SH'
#!/usr/bin/env bash
echo "$(env | grep '^PEGBOARD_' | sort | tr '\n' ' ')| $*" >> "$FAKE/cargo.log"
if [ "${FAKE_HANG:-}" = 1 ]; then sleep 4; fi
[ -z "${FAKE_NEW_PROC:-}" ] || echo "$FAKE_NEW_PROC" >> "$FAKE/procs"
[ -z "${FAKE_NEW_PROC2:-}" ] || echo "$FAKE_NEW_PROC2" >> "$FAKE/procs"
case "$*" in
  *pegboard-core*) cat "$FAKE/core.out" 2> /dev/null ;;
  *) cat "$FAKE/cli.out" 2> /dev/null ;;
esac
SH
  printf 'test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured\ntest result: ok. 7 passed; 0 failed; 1 ignored; 0 measured\n' > "$T/core.out"
  printf 'test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured\n' > "$T/cli.out"
  chmod +x "$T/bin/"* "$T/rbin/"*
  : > "$T/children"
  export PATH="$T/bin:$PATH" FAKE="$T" PEGBOARD_REMOTE_POLL=0
  unset PEGBOARD_TEST_HOST PEGBOARD_TEST_DIR
}

rt() {
  set +e
  "$T/repo/browser/scripts/remote-test.sh" "$T/app/Pegboard.app" "$@" > "$T/out" 2>&1
  RC=$?
  set -e
}

summary() {
  python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(eval(sys.argv[2], {"d": d}))' \
    "$T/repo/target/rebase/156.0.8078.129/test/summary.json" "$1"
}

test_locked_screen_stops_with_a_request() {
  setup
  FAKE_LOCKED=1 rt
  [ "$RC" = 3 ] || fail "rc $RC: $(cat "$T/out")"
  grep -q "person: unlock the test machine's screen" "$T/out" || fail "$(cat "$T/out")"
  grep -q "disconnect any remote desktop" "$T/out" || fail "no reminder"
  [ "$(tr '\n' ' ' < "$T/ops")" = "preflight " ] || fail "went on: $(cat "$T/ops")"
}

test_a_running_pegboard_stops_with_a_request() {
  setup
  echo "4242 /Applications/Pegboard.app/Contents/MacOS/Pegboard" > "$T/procs"
  rt
  [ "$RC" = 3 ] || fail "rc $RC"
  grep -q "person: quit the Pegboard or Chrome for Testing" "$T/out" || fail "$(cat "$T/out")"
  [ ! -s "$T/killed" ] || fail "killed a person's browser"
}

test_rich_clipboard_stops_with_a_request() {
  setup
  FAKE_CLIP='«class PNGf», 1234, «class utf8», 5' rt
  [ "$RC" = 3 ] || fail "rc $RC"
  grep -q "person: copy some plain text" "$T/out" || fail "$(cat "$T/out")"
  # Plain text or nothing is fine.
  FAKE_CLIP='' rt
  [ "$RC" = 0 ] || fail "empty clipboard: rc $RC: $(cat "$T/out")"
}

test_runs_through_the_gui_terminal() {
  setup
  rt
  [ "$RC" = 0 ] || fail "rc $RC: $(cat "$T/out")"
  [ "$(grep -c '^open -g -a Terminal .*/work/pegboard/target/remote-test/.*/fork-\(core\|cli\)\.command$' "$T/opened")" = 2 ] ||
    fail "$(cat "$T/opened")"
  grep -q "PEGBOARD_TEST_APP=$T/rhome/work/pegboard/target/remote-test/[0-9-]*/Pegboard.app PEGBOARD_TEST_BROWSER=fork:$T/rhome/work/pegboard/target/remote-test/[0-9-]*/Pegboard.app PEGBOARD_TEST_HOOKS=1 | test -p pegboard-core --features=react-replay --no-fail-fast -- --ignored --test-threads=1$" "$T/cargo.log" ||
    fail "$(cat "$T/cargo.log")"
  [ -d "$T/rhome/work/pegboard/browser/rebase" ] || fail "the repository was not copied"
  # The run's app copy is gone afterwards (the disk of the test machine), its logs stay.
  ! ls -d "$T"/rhome/work/pegboard/target/remote-test/*/Pegboard.app > /dev/null 2>&1 ||
    fail "the app copy was left on the test machine"
  ls "$T"/rhome/work/pegboard/target/remote-test/*/*.log > /dev/null 2>&1 || fail "the run's logs went too"
  [ -f "$T/rhome/work/pegboard/Cargo.lock" ] || fail "no Cargo.lock"
  [ "$(sort -u "$T/ssh-hosts")" = "tester@test.invalid" ] || fail "host"
  # rsync's connections are as strict as ssh's.
  [ "$(sort -u "$T/rsync-e")" = "ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=20 -o ServerAliveInterval=15 -o ServerAliveCountMax=4" ] || fail "$(cat "$T/rsync-e")"
  # Neither copy can hang the run: every rsync has a time limit.
  [ "$(wc -l < "$T/rsync-timeout" | tr -d ' ')" = 2 ] && [ "$(sort -u "$T/rsync-timeout")" = "--timeout=300" ] ||
    fail "rsync without --timeout: $(cat "$T/rsync-timeout" 2> /dev/null)"
  # The app copy stays when asked to keep it.
  PEGBOARD_REMOTE_KEEP_APP=1 rt fork-cli
  [ "$(ls -d "$T"/rhome/work/pegboard/target/remote-test/*/Pegboard.app | wc -l | tr -d ' ')" = 1 ] ||
    fail "PEGBOARD_REMOTE_KEEP_APP=1 did not keep the app"
  grep -q "^kept on the test machine: .*/Pegboard.app$" "$T/out" || fail "$(cat "$T/out")"
  # Only the suites asked for.
  : > "$T/cargo.log"
  rt fork-cli
  [ "$(wc -l < "$T/cargo.log" | tr -d ' ')" = 1 ] || fail "$(cat "$T/cargo.log")"
  rt no-such-suite
  [ "$RC" = 2 ] || fail "an unknown suite: rc $RC"
}

test_parses_test_result_lines() {
  setup
  rt
  [ "$RC" = 0 ] || fail "rc $RC: $(cat "$T/out")"
  [ "$(summary '[(n, s["passed"], s["failed"], s["ignored"], s["timedOut"]) for n, s in d.items()]')" = \
    "[('fork-core', 20, 0, 1, False), ('fork-cli', 20, 0, 0, False), ('replay-off', 20, 0, 1, False), ('webui', 20, 0, 1, False), ('remote-ui', 20, 0, 1, False), ('gates5', 20, 0, 1, False)]" ] ||
    fail "$(summary 'd')"
  grep -q "fork-core: 20 passed, 0 failed, 1 ignored" "$T/repo/target/rebase/156.0.8078.129/test/summary.txt" || fail "txt"
  [ -s "$T/repo/target/rebase/156.0.8078.129/test/fork-core.log" ] || fail "no log"
  printf 'test result: FAILED. 11 passed; 2 failed; 0 ignored; 0 measured\n' >> "$T/core.out"
  rt
  [ "$RC" = 1 ] || fail "failures: rc $RC"
  [ "$(summary 'd["fork-core"]["passed"], d["fork-core"]["failed"]')" = "(31, 2)" ] || fail "$(summary 'd')"
  # No result line at all (it did not build) is a failure too.
  : > "$T/cli.out"
  : > "$T/core.out"
  rt
  [ "$RC" = 1 ] || fail "nothing ran: rc $RC"
}

test_a_timeout_reports_the_suite() {
  setup
  sed -i '' 's/^fork-core | 7200 |/fork-core | 1 |/' "$T/repo/browser/rebase/suites"
  echo "777 999" > "$T/children"
  FAKE_HANG=1 rt fork-core
  [ "$RC" = 1 ] || fail "rc $RC: $(cat "$T/out")"
  [ "$(summary 'd["fork-core"]["timedOut"]')" = True ] || fail "$(summary 'd')"
  grep -q "^kill$" "$T/ops" || fail "the suite was not stopped: $(cat "$T/ops")"
  grep -qx "$(cat "$T"/rhome/work/pegboard/target/remote-test/*/fork-core.pid)" "$T/killed" || fail "$(cat "$T/killed")"
  grep -q "time limit" "$T/repo/target/rebase/156.0.8078.129/test/summary.txt" || fail "txt"
}

test_remote_dir_must_be_relative() {
  setup
  local d
  # shellcheck disable=SC2016
  for d in /abs/dir ../up a/../b ./a 'a b' '$(x)'; do
    PEGBOARD_TEST_DIR="$d" rt
    [ "$RC" = 2 ] || fail "accepted $d"
  done
  PEGBOARD_TEST_HOST='-oProxyCommand=x' rt
  [ "$RC" = 2 ] || fail "accepted a host that is an option"
  PEGBOARD_TEST_HOST='-o@host' rt
  [ "$RC" = 2 ] || fail "accepted a user that is an option"
  [ ! -e "$T/ops" ] || fail "reached the machine: $(cat "$T/ops")"
}

test_cleans_only_its_own_agent_browser_processes() {
  setup
  local mine="$T/rhome/work/pegboard/vendor/agent-browser/agent-browser"
  echo "100 $mine daemon" > "$T/procs"
  # During the run: one of this checkout's, and one of another checkout's.
  FAKE_NEW_PROC="200 $mine daemon" FAKE_NEW_PROC2="300 /other/vendor/agent-browser/agent-browser daemon" \
    rt fork-core
  [ "$RC" = 0 ] || fail "rc $RC: $(cat "$T/out")"
  grep -qx 200 "$T/killed" || fail "left its own: $(cat "$T/killed")"
  ! grep -qx 100 "$T/killed" || fail "killed one from before the run"
  ! grep -qx 300 "$T/killed" || fail "killed another checkout's"
}

test_suites_file_words_are_checked() {
  setup
  echo 'evil | 10 | PEGBOARD_X=1;rm | -p x' >> "$T/repo/browser/rebase/suites"
  rt
  [ "$RC" = 2 ] || fail "rc $RC"
  [ ! -e "$T/ops" ] || fail "reached the machine"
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
