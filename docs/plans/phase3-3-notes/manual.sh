#!/usr/bin/env bash
# manual.sh: the phase 3-3 manual check's helper (manual-check.md), for the test machine's GUI
# session. Development app only; never the person's own profile or pegboard data.
#
#   manual.sh <app> <work> start            the test site (127.0.0.1:8765 and localhost:8765),
#                                           <work>/home/config.toml (screen off: localhost),
#                                           then the app as a person opens it (open -n -a) on
#                                           <work>/udd with the probe extension; waits for the
#                                           daemon the app starts
#   manual.sh <app> <work> p <args...>      the app's own pegboard CLI on <work>/home
#   manual.sh <app> <work> session <name> [--url U] [more session create flags]
#                                           a session named <name> (its handle kept in
#                                           <work>/sessions/<name>); prints its id
#   manual.sh <app> <work> in <name> <args...>
#                                           one command in session <name>
#   manual.sh <app> <work> record [name] [wait]
#                                           a recording like 2b P1 (failure, denial, two tabs,
#                                           a screen-off page, a human click during `wait`
#                                           seconds (default 15), one frame removed); prints
#                                           its id
#   manual.sh <app> <work> confirm [cookie|storage] [name]
#                                           an agent command that asks the person (state):
#                                           it waits in the background (60 s at most); its
#                                           result goes to <work>/confirm-<n>.log
#   manual.sh <app> <work> results          the confirm logs so far
#   manual.sh <app> <work> kill-daemon      kills the daemon the app started (it is started
#                                           again by the browser)
#   manual.sh <app> <work> status           what of this check runs
#   manual.sh <app> <work> clean            quits the browser, the daemon and the site, removes
#                                           <work>/udd, home, site, sessions (shots and
#                                           results.md stay)
set -euo pipefail

[ $# -ge 3 ] || { sed -n '2,36p' "$0"; exit 2; }
app="${1%/}" work="${2%/}" what="$3"
shift 3
here="$(cd "$(dirname "$0")" && pwd)"
cli="$app/Contents/Helpers/pegboard"
[ -x "$app/Contents/MacOS/Pegboard" ] && [ -x "$cli" ] || { echo "no development app at $app" >&2; exit 2; }
mkdir -p "$work/shots" "$work/home" "$work/sessions"
site="$work/site"
port=8765

P() { PEGBOARD_HOME="$work/home" "$cli" "$@"; }

handle_of() { # <name>
  local f="$work/sessions/$1"
  [ -f "$f" ] || { echo "no session named $1 (manual.sh ... session $1)" >&2; exit 2; }
  cat "$f"
}

# The pids of this check's site server (python3 -m http.server <port> --bind 127.0.0.1).
site_pids() {
  pgrep -f "http.server $port --bind 127.0.0.1"
}

make_site() {
  mkdir -p "$site"
  cat > "$site/anim.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>anim</title>
<h1 id="t">ANIM</h1>
<button id="btn">Add</button> <span id="clicks">0</span>
<p><a id="to-counter" href="counter.html">counter</a> · <a id="to-off" href="http://localhost:8765/off.html">off page</a></p>
<script>
let n = 0; setInterval(() => { document.body.style.background = `hsl(${(n++ * 37) % 360} 70% 80%)`; }, 200);
document.getElementById('btn').addEventListener('click', () => {
  const el = document.getElementById('clicks'); el.textContent = String(Number(el.textContent) + 1); });
</script>
HTML
  cat > "$site/counter.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>counter</title>
<h1>COUNTER</h1><button id="btn">Add</button> <span id="clicks">0</span>
<p><a id="back-anim" href="anim.html">anim</a></p>
<script>document.getElementById('btn').addEventListener('click', () => {
  const el = document.getElementById('clicks'); el.textContent = String(Number(el.textContent) + 1); });</script>
HTML
  cat > "$site/off.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>off</title>
<body style="background:#c00;color:#fff"><h1 style="font-size:96px">OFF PAGE</h1>
<p><a id="out" href="http://127.0.0.1:8765/anim.html">back to anim</a></p></body>
HTML
  # A page that shares a tab or the screen (getDisplayMedia; the person picks in Chrome's picker).
  cat > "$site/capture.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>capture</title>
<h1>화면 공유 시험</h1>
<button id="start">공유 시작 (탭이나 화면 고르기)</button> <button id="stop">공유 멈추기</button>
<p id="state">공유 안 함</p>
<video id="v" autoplay muted style="max-width: 640px; border: 1px solid #999"></video>
<script>
let st = null;
const state = document.getElementById('state');
document.getElementById('start').onclick = async () => {
  try {
    st = await navigator.mediaDevices.getDisplayMedia({ video: true });
    document.getElementById('v').srcObject = st;
    const t = st.getVideoTracks()[0];
    state.textContent = '공유 중: ' + t.label;
    t.onended = () => { state.textContent = '공유 끝남'; };
  } catch (e) { state.textContent = '시작 못 함: ' + e.name; }
};
document.getElementById('stop').onclick = () => {
  if (st) st.getTracks().forEach((t) => t.stop());
  state.textContent = '공유 멈춤';
};
</script>
HTML
}

case "$what" in
  start)
    if pgrep -f "user-data-dir=$work/udd" > /dev/null; then
      echo "already running (manual.sh ... clean first)" >&2
      exit 1
    fi
    make_site
    # The site server: one, found by its command line (a server from an earlier start is
    # used again and its pid kept, so clean stops it).
    if ! site_pids > /dev/null; then
      (cd "$site" && nohup python3 -m http.server "$port" --bind 127.0.0.1 > "$work/site.log" 2>&1 &)
      sleep 1
    fi
    site_pids > "$work/site.pid" || { echo "the site server did not start (see $work/site.log)" >&2; exit 1; }
    [ -f "$work/home/config.toml" ] || printf '[recording]\nscreen_off_domains = ["localhost"]\n' > "$work/home/config.toml"
    open -n -a "$app" --env PEGBOARD_HOME="$work/home" --args \
      --user-data-dir="$work/udd" --use-mock-keychain --no-first-run --no-default-browser-check \
      --load-extension="$here/probe-extension" \
      --disable-features=DisableLoadExtensionCommandLineSwitch,MacAppCodeSignClone
    for _ in $(seq 1 60); do
      if P session list > /dev/null 2>&1; then
        echo "started: browser on $work/udd, daemon on $work/home, site http://127.0.0.1:$port/"
        exit 0
      fi
      sleep 1
    done
    echo "the daemon did not answer in 60 s (see $work/home/daemon.log)" >&2
    exit 1
    ;;
  p)
    P "$@"
    ;;
  session)
    name="${1:?name}"
    shift
    url="http://127.0.0.1:$port/anim.html"
    if [ "${1:-}" = --url ]; then
      url="$2"
      shift 2
    fi
    h="$(P session create --name "$name" --url "$url" "$@" | head -1)"
    printf '%s' "$h" > "$work/sessions/$name"
    echo "${h%%.*}"
    ;;
  in)
    name="${1:?name}"
    shift
    PEGBOARD_SESSION="$(handle_of "$name")" P "$@"
    ;;
  record)
    name="${1:-p1}"
    wait="${2:-15}"
    "$0" "$app" "$work" session "$name" --deny eval > /dev/null
    h="$(handle_of "$name")"
    run() { PEGBOARD_SESSION="$h" P "$@" || true; }
    run click '#btn'
    run click '#btn'
    run click '#missing'                       # fails
    run eval '1+1'                             # denied (--deny eval)
    run tab new "http://127.0.0.1:$port/counter.html"
    run click '#btn'
    run open "http://localhost:$port/off.html"  # screen off
    sleep 2
    run open "http://127.0.0.1:$port/anim.html"
    echo ">> 지금 ${wait}초 안에 에이전트 창의 anim 페이지 탭에서 'counter' 링크를 누르세요 (사람 개입)."
    sleep "$wait"
    rid="$(P --json session info "$h" | python3 -c 'import json,sys; print(json.load(sys.stdin)["recordingId"])')"
    P session close "$h" > /dev/null
    rm -f "$work/sessions/$name"
    # "화면 없음": one frame removed (the third of the first tab).
    f="$(find "$work/home/recordings/$rid/screen" -name '0*.jpg' 2> /dev/null | sort | head -3 | tail -1 || true)"
    [ -n "$f" ] && rm -f "$f" && echo "removed frame ${f#"$work/home/recordings/$rid/screen/"}"
    echo "recording $rid"
    ;;
  confirm)
    kind="${1:-cookie}"
    name="${2:-확인용}"
    [ -f "$work/sessions/$name" ] || "$0" "$app" "$work" session "$name" > /dev/null
    h="$(handle_of "$name")"
    n=$(($(find "$work" -maxdepth 1 -name 'confirm-*.log' | wc -l) + 1))
    case "$kind" in
      cookie) cmd=(cookies set pb_check "$n") ;;
      storage) cmd=(storage local set pb_check "$n") ;;
      *) echo "cookie or storage" >&2; exit 2 ;;
    esac
    # On <work>/home as every other command (P), and the exit code logged whatever it is.
    (
      set +e
      PEGBOARD_SESSION="$h" PEGBOARD_HOME="$work/home" nohup "$cli" "${cmd[@]}" > "$work/confirm-$n.log" 2>&1
      echo "exit $?" >> "$work/confirm-$n.log"
    ) &
    echo "confirm-$n: '${cmd[*]}' in session $name waits for an answer (60 s); result: $work/confirm-$n.log"
    ;;
  results)
    for f in "$work"/confirm-*.log; do
      [ -f "$f" ] || continue
      echo "== $(basename "$f")"
      cat "$f"
    done
    ;;
  kill-daemon)
    pid="$(cat "$work/home/daemon.pid")"
    kill "$pid"
    echo "killed daemon $pid"
    ;;
  status)
    pgrep -fl "user-data-dir=$work/udd" | grep -E "MacOS/Pegboard " || echo "browser: not running"
    pgrep -fl "pegboard daemon" | grep -v grep || echo "daemon: not running"
    site_pids > /dev/null && echo "site: running ($(site_pids | tr '\n' ' '))" || echo "site: not running"
    ;;
  clean)
    P browser stop --yes > /dev/null 2>&1 || true
    sleep 3
    pkill -f "user-data-dir=$work/udd" 2> /dev/null || true
    # Every server of this site, whichever start began it.
    for pid in $(site_pids || true); do
      kill "$pid" 2> /dev/null || true
    done
    sleep 1
    rm -rf "${work:?}/udd" "${work:?}/home" "$work/site" "$work/sessions" "$work/site.pid" "$work/site.log" "$work"/confirm-*.log
    echo "removed udd, home, site, sessions (shots and results.md kept)"
    { pgrep -fl "user-data-dir=$work/udd"; site_pids; } || echo "no process left"
    ;;
  *) echo "unknown: $what" >&2; exit 2 ;;
esac
