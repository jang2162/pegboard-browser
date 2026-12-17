#!/usr/bin/env bash
# manual-5a.sh: the phase 5a manual check's helper (manual-check-5a.md), for two machines: the
# development machine (a local docker compose server and the viewing Pegboard) and the test
# machine (the relay and its fork browser). A person runs it in each machine's GUI Terminal.
# Development app only; never the person's own profile, pegboard data or server.
#
#   manual-5a.sh <app> <work> start viewer|relay
#                                           the test site (127.0.0.1:8765 and localhost:8765),
#                                           <work>/home/config.toml (screen off: localhost),
#                                           for relay also <work>/home/relay.toml (remote
#                                           sessions may reach the test site); then the app as
#                                           a person opens it (open -n -a) on <work>/udd;
#                                           waits for the daemon the app starts
#   manual-5a.sh <app> <work> stop          quits the browser (and so its daemon); data stays
#   manual-5a.sh <app> <work> p <args...>   the app's own pegboard CLI on <work>/home
#   manual-5a.sh <app> <work> session <key> [--name N] [--url U] [more session create flags]
#                                           a local session (its handle kept in
#                                           <work>/sessions/<key>); prints its id
#   manual-5a.sh <app> <work> rsession <key> [--name N] [--url U] [more flags]
#                                           the same on the relay ($PEGBOARD_MANUAL_RELAY,
#                                           default test-relay): a remote session
#   manual-5a.sh <app> <work> in <key> <args...>
#                                           one command in session <key> (local or remote)
#   manual-5a.sh <app> <work> close <key>   closes session <key>
#   manual-5a.sh <app> <work> confirm cookie|storage <key>
#                                           an agent command in session <key> that asks the
#                                           person (state): it waits in the background (60 s
#                                           at most); its result goes to <work>/confirm-<n>.log
#   manual-5a.sh <app> <work> results       the confirm logs so far
#   manual-5a.sh <app> <work> rrecord [key] a remote recording: a failure, two tabs, a
#                                           screen-off page; prints its id
#
#   Development machine (server and viewer):
#   manual-5a.sh <app> <work> server-up <host>
#                                           a clone of this checkout's HEAD in <work>/server,
#                                           docker compose with Caddy's own CA on
#                                           https://<host>:19443 (the name the test machine
#                                           reaches this machine by); <work>/ca.pem and
#                                           <work>/server-url. PEGBOARD_E2E_TMPFS_DATA=1 puts
#                                           the server's data on a tmpfs (no disk left)
#   manual-5a.sh <app> <work> server-down   takes the server down (volumes, images, the clone)
#   manual-5a.sh <app> <work> server-audit [--since T]
#                                           the server's audit for the check's account
#   manual-5a.sh <app> <work> login [name]  a bootstrap code passed straight to pegboard login
#                                           (never printed); this device is <name> (viewer)
#   manual-5a.sh <app> <work> approve <code>
#                                           pegboard approve at this terminal (asks y/N)
#   manual-5a.sh <app> <work> old-relay build|enroll|run|stop|status|forget
#                                           a phase 4 relay (the phase 4 merge, built from
#                                           source into <work>/old-src) on <work>/old-home
#
#   Test machine (relay):
#   manual-5a.sh <app> <work> relay-enroll <server URL> <ca.pem> [name]
#                                           pegboard relay enroll (name: test-relay); shows the
#                                           pairing code to approve on the development machine
#   manual-5a.sh <app> <work> relay-run     the relay in the background (<work>/relay.log)
#   manual-5a.sh <app> <work> relay-stop    stops it
#   manual-5a.sh <app> <work> relay-status  pegboard relay status and the log's tail
#   manual-5a.sh <app> <work> synced        the synced settings files this machine wrote
#
#   manual-5a.sh <app> <work> status        what of this check runs (both machines)
#   manual-5a.sh <app> <work> clean         logout / relay forget, quits the browser, the site,
#                                           the relays and the server, removes <work>'s data
#                                           (shots and results.md stay)
set -euo pipefail

[ $# -ge 3 ] || { sed -n '2,64p' "$0"; exit 2; }
app="${1%/}" work="${2%/}" what="$3"
shift 3
here="$(cd "$(dirname "$0")" && pwd)"
cli="$app/Contents/Helpers/pegboard"
[ -x "$app/Contents/MacOS/Pegboard" ] && [ -x "$cli" ] || { echo "no development app at $app" >&2; exit 2; }
mkdir -p "$work/shots" "$work/home" "$work/sessions"
site="$work/site"
port=8765
relay_name="${PEGBOARD_MANUAL_RELAY:-test-relay}"
# The check's server: its own compose project and ports (not compose-e2e.sh's 1844x/1808x).
project=pegboard-manual5a
https_port=19443
http_port=19081
proxy_port=19080
account=manual
# The phase 4 merge: a relay of the previous version for the "old relay" item.
old_rev=50c2193
old_cli="$work/old-src/target/debug/pegboard"

P() { PEGBOARD_HOME="$work/home" "$cli" "$@"; }
OLD() { PEGBOARD_HOME="$work/old-home" "$old_cli" "$@"; }

handle_of() { # <key>
  local f="$work/sessions/$1"
  [ -f "$f" ] || { echo "no session $1 (manual-5a.sh ... session|rsession $1)" >&2; exit 2; }
  cat "$f"
}

server_url() {
  [ -f "$work/server-url" ] || { echo "no server yet (server-up, or relay-enroll on the test machine)" >&2; exit 2; }
  cat "$work/server-url"
}

clone="$work/server/pegboard"
compose() { (cd "$clone" && docker compose "$@"); }

# The pids of this check's site server (python3 -m http.server <port> --bind 127.0.0.1).
site_pids() {
  pgrep -f "http.server $port --bind 127.0.0.1"
}

pid_alive() { # <pid file>
  [ -f "$1" ] && kill -0 "$(cat "$1")" 2> /dev/null
}

fingerprint() { # <pem>
  openssl x509 -noout -fingerprint -sha256 -in "$1" | sed 's/^.*=//'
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
  # 5b: the machine's clock in ms, drawn every frame (a live view's delay = viewer clock - shown).
  cat > "$site/clock.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>clock</title>
<h1 id="c" style="font: 96px/1 ui-monospace, monospace">0</h1>
<script>
const c = document.getElementById('c');
(function tick() { const d = new Date(); c.textContent = d.toISOString().slice(11, 23); requestAnimationFrame(tick); })();
</script>
HTML
  # 5b: a field to type into through the remote screen, and what reached the page.
  cat > "$site/form.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>form</title>
<h1>FORM</h1>
<input id="code" autocomplete="off" style="font-size:32px"> <button id="btn">Send</button>
<p>sent: <span id="sent"></span> · clicks: <span id="clicks">0</span></p>
<script>
document.getElementById('btn').addEventListener('click', () => {
  document.getElementById('sent').textContent = document.getElementById('code').value;
  const el = document.getElementById('clicks'); el.textContent = String(Number(el.textContent) + 1); });
</script>
HTML
  cat > "$site/off.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>off</title>
<body style="background:#c00;color:#fff"><h1 style="font-size:96px">OFF PAGE</h1>
<p><a id="out" href="http://127.0.0.1:8765/anim.html">back to anim</a></p></body>
HTML
  # A page that shares a tab or the screen (getDisplayMedia; the person picks in the picker).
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

# session|rsession <key> [--name N] [--url U] [flags...]: the handle goes to sessions/<key>.
make_session() {
  local remote="$1" key="${2:?key}" name url h
  shift 2
  case "$key" in */* | .*) echo "a key without / and not starting with ." >&2; exit 2 ;; esac
  name="$key"
  url="http://127.0.0.1:$port/anim.html"
  local rest=()
  while [ $# -gt 0 ]; do
    case "$1" in
      --name) name="$2"; shift 2 ;;
      --url) url="$2"; shift 2 ;;
      *) rest+=("$1"); shift ;;
    esac
  done
  if [ "$remote" = 1 ]; then
    rest+=(--browser "$relay_name")
  fi
  h="$(P session create --name "$name" --url "$url" ${rest[@]+"${rest[@]}"} | head -1)"
  [ -n "$h" ] || { echo "no session made" >&2; exit 1; }
  printf '%s' "$h" > "$work/sessions/$key"
  echo "${h%%.*}"
}

stop_pid() { # <pid file> <what>
  if pid_alive "$1"; then
    kill "$(cat "$1")" 2> /dev/null || true
    echo "stopped $2"
  fi
  rm -f "$1"
}

case "$what" in
  start)
    role="${1:-}"
    case "$role" in viewer | relay) ;; *) echo "start viewer|relay" >&2; exit 2 ;; esac
    if pgrep -f "user-data-dir=$work/udd" > /dev/null; then
      echo "already running (manual-5a.sh ... stop, or clean)" >&2
      exit 1
    fi
    make_site
    # The site server: one, found by its command line (one from an earlier start is used
    # again and its pid kept, so clean stops it).
    if ! site_pids > /dev/null; then
      (cd "$site" && nohup python3 -m http.server "$port" --bind 127.0.0.1 > "$work/site.log" 2>&1 &)
      sleep 1
    fi
    site_pids > "$work/site.pid" || { echo "the site server did not start (see $work/site.log)" >&2; exit 1; }
    [ -f "$work/home/config.toml" ] || printf '[recording]\nscreen_off_domains = ["localhost"]\n' > "$work/home/config.toml"
    if [ "$role" = relay ] && [ ! -f "$work/home/relay.toml" ]; then
      # Remote sessions may open the test site (the relay forces no_localhost otherwise).
      printf '[remote]\nallow_localhost = true\n' > "$work/home/relay.toml"
    fi
    echo "$role" > "$work/role"
    open -n -a "$app" --env PEGBOARD_HOME="$work/home" --args \
      --user-data-dir="$work/udd" --use-mock-keychain --no-first-run --no-default-browser-check \
      --disable-features=MacAppCodeSignClone --force-renderer-accessibility --enable-logging --v=0
    for _ in $(seq 1 60); do
      if P session list > /dev/null 2>&1; then
        echo "started ($role): browser on $work/udd, daemon on $work/home, site http://127.0.0.1:$port/"
        [ -f "$work/home/remote.json" ] && echo "this device is in an account (remote.json)" || echo "no account on this device (no remote.json)"
        exit 0
      fi
      sleep 1
    done
    echo "the daemon did not answer in 60 s (see $work/home/daemon.log)" >&2
    exit 1
    ;;
  stop)
    P browser stop --yes > /dev/null 2>&1 || true
    sleep 3
    pkill -f "user-data-dir=$work/udd" 2> /dev/null || true
    echo "browser stopped (data kept)"
    ;;
  p)
    P "$@"
    ;;
  session)
    make_session 0 "$@"
    ;;
  rsession)
    make_session 1 "$@"
    ;;
  in)
    key="${1:?key}"
    shift
    PEGBOARD_SESSION="$(handle_of "$key")" P "$@"
    ;;
  close)
    key="${1:?key}"
    P session close "$(handle_of "$key")"
    rm -f "$work/sessions/$key"
    ;;
  confirm)
    kind="${1:-cookie}"
    key="${2:?key (session or rsession first)}"
    h="$(handle_of "$key")"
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
    echo "confirm-$n: '${cmd[*]}' in session $key waits for an answer (60 s); result: $work/confirm-$n.log"
    ;;
  results)
    for f in "$work"/confirm-*.log; do
      [ -f "$f" ] || continue
      echo "== $(basename "$f")"
      cat "$f"
    done
    ;;
  rrecord)
    key="${1:-rrec}"
    "$0" "$app" "$work" rsession "$key" > /dev/null
    h="$(handle_of "$key")"
    run() { PEGBOARD_SESSION="$h" P "$@" || true; }
    run click '#btn'
    run click '#missing'                       # fails
    run tab new "http://127.0.0.1:$port/counter.html"
    run click '#btn'
    run open "http://localhost:$port/off.html"  # screen off on the relay machine
    sleep 2
    run click '#out'                            # an action on the screen-off page
    sleep 2
    run open "http://127.0.0.1:$port/anim.html"
    sleep 2
    rid="$(P --json session info "$h" | python3 -c 'import json,sys; print(json.load(sys.stdin)["recordingId"])' || true)"
    P session close "$h" > /dev/null || true
    rm -f "$work/sessions/$key"
    if [ -n "$rid" ]; then
      echo "recording $rid"
    else
      echo "recording: unknown (the remote session card has a 녹화 보기 button)"
    fi
    ;;
  server-up)
    host="${1:?the name the test machine reaches this machine by}"
    command -v docker > /dev/null || { echo "no docker on this machine" >&2; exit 2; }
    repo="$(git -C "$here" rev-parse --show-toplevel)"
    if [ ! -d "$clone" ]; then
      mkdir -p "$work/server"
      git clone -q "$repo" "$clone"
    fi
    echo "server from $(git -C "$clone" rev-parse --short HEAD) (a clone of this checkout's HEAD)"
    sed -e "s/^PEGBOARD_DOMAIN=.*/PEGBOARD_DOMAIN=$host/" \
        -e 's/^PEGBOARD_TLS=.*/PEGBOARD_TLS=internal/' \
        -e 's/^COMPOSE_PROFILES=.*/COMPOSE_PROFILES=caddy/' \
        "$clone/.env.example" > "$clone/.env"
    cat >> "$clone/.env" <<EOT
COMPOSE_PROJECT_NAME=$project
PEGBOARD_PUBLIC_URL=https://$host:$https_port
PEGBOARD_HTTPS_PORT=$https_port
PEGBOARD_HTTP_PORT=$http_port
PEGBOARD_PROXY_LISTEN=127.0.0.1:$proxy_port
EOT
    if [ "${PEGBOARD_E2E_TMPFS_DATA:-}" = 1 ]; then
      cat > "$clone/compose.override.yaml" <<'EOT'
services:
  server:
    volumes: !override []
    tmpfs:
      - /tmp
      - /data:uid=65532,gid=65532,mode=0700
EOT
    fi
    compose up -d --build
    ok=0
    for _ in $(seq 1 120); do
      if curl -fsS "http://127.0.0.1:$proxy_port/v1/health" > /dev/null 2>&1 &&
         curl -ksSf --resolve "$host:$https_port:127.0.0.1" "https://$host:$https_port/v1/health" > /dev/null 2>&1; then
        ok=1
        break
      fi
      sleep 1
    done
    [ "$ok" = 1 ] || { echo "the server or Caddy did not come up" >&2; compose logs --tail 50 >&2 || true; exit 1; }
    compose exec -T caddy cat /data/caddy/pki/authorities/local/root.crt > "$work/ca.pem"
    echo "https://$host:$https_port" > "$work/server-url"
    echo "server: https://$host:$https_port (Caddy's own CA in $work/ca.pem)"
    echo "CA SHA-256: $(fingerprint "$work/ca.pem")"
    if curl -fsS --cacert "$work/ca.pem" "https://$host:$https_port/v1/health" > /dev/null 2>&1; then
      echo "reached by its name from this machine"
    else
      echo "not reached as https://$host:$https_port from this machine (name, firewall?)" >&2
    fi
    ;;
  server-down)
    if [ -d "$clone" ]; then
      compose --profile caddy down -v --rmi local --remove-orphans > /dev/null 2>&1 || true
    fi
    rm -rf "${work:?}/server" "$work/server-url"
    echo "server down, its volumes, images and clone removed"
    ;;
  server-audit)
    compose exec -T server pegboard-server audit --account "$account" "$@"
    ;;
  login)
    url="$(server_url)"
    # The code goes from the server's stdout to pegboard login and is never printed.
    code="$(compose exec -T server pegboard-server account add "$account" 2> /dev/null ||
            compose exec -T server pegboard-server account bootstrap "$account" 2> /dev/null)" ||
      { echo "no bootstrap code (the account has devices already?)" >&2; exit 1; }
    rc=0
    P login --server "$url" --bootstrap "$code" --name "${1:-viewer}" --ca-file "$work/ca.pem" || rc=$?
    unset code
    [ "$rc" = 0 ] || exit "$rc"
    P whoami
    ;;
  approve)
    P approve "${1:?code}"
    ;;
  old-relay)
    sub="${1:?build|enroll|run|stop|status|forget}"
    case "$sub" in
      build)
        repo="$(git -C "$here" rev-parse --show-toplevel)"
        if [ ! -d "$work/old-src" ]; then
          git clone -q --no-checkout "$repo" "$work/old-src"
          git -C "$work/old-src" checkout -q --detach "$old_rev"
        fi
        cargo build -q -p pegboard-cli --manifest-path "$work/old-src/Cargo.toml"
        echo "phase 4 pegboard ($old_rev): $old_cli"
        ;;
      enroll)
        [ -x "$old_cli" ] || { echo "old-relay build first" >&2; exit 2; }
        mkdir -p "$work/old-home"
        OLD relay enroll --server "$(server_url)" --name old-relay --ca-file "$work/ca.pem"
        ;;
      run)
        pid_alive "$work/old-relay.pid" && { echo "already running" >&2; exit 1; }
        PEGBOARD_HOME="$work/old-home" nohup "$old_cli" relay run > "$work/old-relay.log" 2>&1 &
        echo $! > "$work/old-relay.pid"
        sleep 3
        OLD relay status || true
        ;;
      stop) stop_pid "$work/old-relay.pid" "the old relay" ;;
      status)
        pid_alive "$work/old-relay.pid" && echo "old relay: running" || echo "old relay: not running"
        OLD relay status || true
        tail -n 5 "$work/old-relay.log" 2> /dev/null || true
        ;;
      forget)
        stop_pid "$work/old-relay.pid" "the old relay"
        [ -f "$work/old-home/relay.json" ] && OLD relay forget || echo "old relay: nothing to forget"
        ;;
      *) echo "build|enroll|run|stop|status|forget" >&2; exit 2 ;;
    esac
    ;;
  relay-enroll)
    url="${1:?server URL (https://<host>:19443)}"
    ca="${2:?ca.pem from the development machine}"
    [ -f "$ca" ] || { echo "no $ca" >&2; exit 2; }
    [ "$ca" -ef "$work/ca.pem" ] || cp "$ca" "$work/ca.pem"
    echo "$url" > "$work/server-url"
    echo "CA SHA-256: $(fingerprint "$work/ca.pem") (the same as the development machine's server-up printed?)"
    curl -fsS --cacert "$work/ca.pem" "$url/v1/health" > /dev/null ||
      { echo "the server is not reached at $url from here" >&2; exit 1; }
    P relay enroll --server "$url" --name "${3:-$relay_name}" --ca-file "$work/ca.pem"
    ;;
  relay-run)
    pid_alive "$work/relay.pid" && { echo "already running" >&2; exit 1; }
    PEGBOARD_HOME="$work/home" nohup "$cli" relay run > "$work/relay.log" 2>&1 &
    echo $! > "$work/relay.pid"
    sleep 3
    P relay status || true
    ;;
  relay-stop)
    stop_pid "$work/relay.pid" "the relay"
    ;;
  relay-status)
    pid_alive "$work/relay.pid" && echo "relay: running" || echo "relay: not running"
    P relay status || true
    tail -n 10 "$work/relay.log" 2> /dev/null || true
    ;;
  synced)
    for f in "$work/home/synced.json" "$work/home/synced-relay.json"; do
      [ -f "$f" ] || continue
      echo "== $(basename "$f")"
      cat "$f"
      echo
    done
    ;;
  status)
    echo "role: $(cat "$work/role" 2> /dev/null || echo '-')"
    pgrep -fl "user-data-dir=$work/udd" | grep -E "MacOS/Pegboard " || echo "browser: not running"
    pgrep -fl "pegboard daemon" | grep -v grep || echo "daemon: not running"
    site_pids > /dev/null && echo "site: running ($(site_pids | tr '\n' ' '))" || echo "site: not running"
    [ -f "$work/home/remote.json" ] && echo "account: this device is in one (remote.json)" || echo "account: none"
    [ -f "$work/home/relay.json" ] && echo "relay: enrolled (relay.json)" || echo "relay: not enrolled"
    pid_alive "$work/relay.pid" && echo "relay: running" || echo "relay: not running"
    pid_alive "$work/old-relay.pid" && echo "old relay: running" || true
    if [ -d "$clone" ]; then
      compose ps --format '{{.Service}} {{.State}} {{.Health}}' 2> /dev/null || echo "server: compose did not answer"
    fi
    if [ -f "$work/server-url" ]; then
      url="$(cat "$work/server-url")"
      for s in "Pegboard Device Key" "Pegboard Relay Key"; do
        # Only whether the item is there (no -w or -g: its value is not read).
        if security find-generic-password -s "$s" -a "$url" > /dev/null 2>&1; then
          echo "keychain: \"$s\" for $url is there"
        fi
      done
    fi
    ;;
  clean)
    url="$(cat "$work/server-url" 2> /dev/null || true)"
    # Leave the account first (the server must still be up for that).
    if [ -f "$work/home/remote.json" ]; then
      P logout || echo "logout failed: the device stays in the test account (the server goes anyway)" >&2
    fi
    stop_pid "$work/relay.pid" "the relay"
    if [ -f "$work/home/relay.json" ]; then
      P relay forget || true
    fi
    if [ -x "$old_cli" ]; then
      stop_pid "$work/old-relay.pid" "the old relay"
      [ -f "$work/old-home/relay.json" ] && { OLD relay forget || true; }
    fi
    P browser stop --yes > /dev/null 2>&1 || true
    sleep 3
    pkill -f "user-data-dir=$work/udd" 2> /dev/null || true
    # Every server of this site, whichever start began it.
    for pid in $(site_pids || true); do
      kill "$pid" 2> /dev/null || true
    done
    if [ -d "$clone" ]; then
      compose --profile caddy down -v --rmi local --remove-orphans > /dev/null 2>&1 || true
    fi
    sleep 1
    rm -rf "${work:?}/udd" "${work:?}/home" "$work/site" "$work/sessions" "$work/server" "$work/old-home" \
      "$work/old-src" "$work/site.pid" "$work/site.log" "$work/relay.pid" "$work/relay.log" \
      "$work/old-relay.pid" "$work/old-relay.log" "$work/ca.pem" "$work/server-url" "$work/role" \
      "$work"/confirm-*.log
    echo "removed udd, home, site, sessions, server, old relay (shots and results.md kept)"
    { pgrep -fl "user-data-dir=$work/udd"; site_pids; } || echo "no process left"
    if [ -n "$url" ]; then
      for s in "Pegboard Device Key" "Pegboard Relay Key"; do
        if security find-generic-password -s "$s" -a "$url" > /dev/null 2>&1; then
          echo "keychain: \"$s\" for $url is still there: a person removes it in Keychain Access" >&2
        fi
      done
    fi
    ;;
  *) echo "unknown: $what" >&2; exit 2 ;;
esac
