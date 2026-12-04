#!/usr/bin/env bash
# manual.sh: the phase 3-2 manual check's helper (manual-check.md), for the test machine's GUI
# session. Development app (test hooks) only; never the person's own profile.
#
#   manual.sh <app> <work> start [name] [--empty]  launch the app on <work>/profiles/<name>
#                                                  (default "main"; made fresh when missing):
#                                                  a temporary profile, mock keychain, no daemon.
#                                                  Without --empty the bookmark bar is shown on
#                                                  every tab and the set "업무" is seeded.
#   manual.sh <app> <work> agent [name]            open a window of the agent profile
#                                                  "PegboardAgent" in the running browser
#   manual.sh <app> <work> cmd '<json>' [name]     run one bookmark test-hook command and print
#                                                  its result (e.g. '{"cmd":"state"}')
#   manual.sh <app> <work> quit [name]             quit the browser of <name>
#   manual.sh <app> <work> clean                   quit everything started here and remove
#                                                  <work>/profiles (screenshots stay)
set -euo pipefail

[ $# -ge 3 ] || { sed -n '2,17p' "$0"; exit 2; }
app="$1" work="$2" what="$3"
shift 3
exe="$app/Contents/MacOS/Pegboard"
[ -x "$exe" ] || { echo "no app at $app" >&2; exit 2; }
mkdir -p "$work/profiles" "$work/shots"

flags=(--use-mock-keychain --pegboard-no-daemon --no-first-run --no-default-browser-check
  --disable-features=MacAppCodeSignClone)

hook_cmd() { # <dir> <json>: appends the command, waits for its log line, prints it
  local dir="$1" json="$2" id
  id="m$(date +%s)-$$-$RANDOM"
  json="${json%\}}"
  [ "$json" = "{" ] && json="{\"id\":\"$id\"}" || json="$json,\"id\":\"$id\"}"
  printf '%s\n' "$json" >> "$dir/commands.jsonl"
  for _ in $(seq 1 100); do
    if grep -q "\"id\":\"$id\"" "$dir/log.jsonl" 2> /dev/null; then
      grep "\"id\":\"$id\"" "$dir/log.jsonl" | python3 -c 'import json,sys; d=json.loads(sys.stdin.read()); print(json.dumps({k: d.get(k) for k in ("ok","error","result")}, ensure_ascii=False)); print(json.dumps(d["state"], ensure_ascii=False, indent=1))'
      return 0
    fi
    sleep 0.2
  done
  echo "no answer (is the browser of $dir running?)" >&2
  return 1
}

uuid_of() { python3 -c 'import json,sys; print(json.loads(sys.stdin.readline())["result"]["uuid"])'; }

name="${1:-main}"
case "$what" in
  start)
    dir="$work/profiles/$name"
    empty=0
    [ "${2:-}" = --empty ] && empty=1
    new=0
    [ -d "$dir/udd" ] || new=1
    mkdir -p "$dir/udd/Default"
    if [ "$new" = 1 ] && [ "$empty" = 0 ]; then
      echo '{"bookmark_bar": {"show_on_all_tabs": true}}' > "$dir/udd/Default/Preferences"
    fi
    : > "$dir/commands.jsonl"
    rm -f "$dir/log.jsonl"
    PEGBOARD_TEST_HOOKS=1 PEGBOARD_HOME="$dir/home" \
      PEGBOARD_TEST_BOOKMARK_COMMANDS="$dir/commands.jsonl" PEGBOARD_TEST_BOOKMARK_LOG="$dir/log.jsonl" \
      nohup "$exe" --user-data-dir="$dir/udd" "${flags[@]}" > "$dir/browser.log" 2>&1 &
    echo $! > "$dir/pid"
    sleep 5
    hook_cmd "$dir" '{"cmd":"state"}' > /dev/null
    if [ "$new" = 1 ] && [ "$empty" = 0 ]; then
      # The person's own bar: two bookmarks. The set 업무: 12 bookmarks and a folder "폴더"
      # with two in it; it is shown.
      for t in 메일 캘린더; do
        hook_cmd "$dir" "{\"cmd\":\"model.add\",\"parent\":\"bar\",\"title\":\"$t\",\"url\":\"https://example.com/$t\"}" > /dev/null
      done
      work_set="$(hook_cmd "$dir" '{"cmd":"sets.create","name":"업무"}' | uuid_of)"
      folder="$(hook_cmd "$dir" "{\"cmd\":\"model.add\",\"parent\":\"$work_set\",\"title\":\"폴더\"}" | uuid_of)"
      for t in 안쪽1 안쪽2; do
        hook_cmd "$dir" "{\"cmd\":\"model.add\",\"parent\":\"$folder\",\"title\":\"$t\",\"url\":\"https://example.com/$t\"}" > /dev/null
      done
      for i in $(seq -w 1 12); do
        hook_cmd "$dir" "{\"cmd\":\"model.add\",\"parent\":\"$work_set\",\"title\":\"업무북마크$i\",\"url\":\"https://example.com/w$i\"}" > /dev/null
      done
      echo "seeded: bar [메일, 캘린더]; set 업무 (shown) [폴더(안쪽1, 안쪽2), 업무북마크01..12]"
    fi
    echo "started $name (pid $(cat "$dir/pid")), profile $dir/udd"
    ;;
  agent)
    dir="$work/profiles/$name"
    "$exe" --user-data-dir="$dir/udd" --profile-directory=PegboardAgent "${flags[@]}" about:blank \
      > /dev/null 2>&1
    echo "opened an agent profile window"
    ;;
  cmd)
    json="$1"
    dir="$work/profiles/${2:-main}"
    hook_cmd "$dir" "$json"
    ;;
  quit)
    dir="$work/profiles/$name"
    [ -f "$dir/pid" ] && kill "$(cat "$dir/pid")" 2> /dev/null || true
    echo "quit $name"
    ;;
  clean)
    for p in "$work"/profiles/*/pid; do
      [ -f "$p" ] && kill "$(cat "$p")" 2> /dev/null || true
    done
    sleep 2
    rm -rf "$work/profiles"
    echo "removed $work/profiles (screenshots in $work/shots kept)"
    ;;
  *) echo "unknown: $what" >&2; exit 2 ;;
esac
