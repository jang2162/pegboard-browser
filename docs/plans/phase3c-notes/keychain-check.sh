#!/bin/zsh
# Phase 3c task 12, step 4 (R15) and 4b: the "Pegboard Safe Storage" keychain item and the
# code-sign clone, measured by a person at the test Mac, in Terminal:
#   ~/p3a-logs/t3c12-keychain.sh
# Every launch is a normal one (no --use-mock-keychain, no --user-data-dir). Needs, on the test
# Mac: the release app N=1 in /Applications, the development app (ad hoc signed) in
# ~/p3a-apps/t3c12, N=2 (the same Info.plist, signed again) in ~/p3a-apps/t3c12-n2.
REL=/Applications/Pegboard.app
DEV=$HOME/p3a-apps/t3c12/Pegboard.app
N2=$HOME/p3a-apps/t3c12-n2/Pegboard.app
LOG=$HOME/p3a-logs/t3c12/keychain2.log
CLONE="$(getconf DARWIN_USER_TEMP_DIR)/../X/app.pegboard.browser.code_sign_clone"
SERVICE="Pegboard Safe Storage"
mkdir -p "$(dirname $LOG)"
note() { echo "$*"; echo "$(date +%H:%M:%S) $*" >> $LOG; }
item() { security find-generic-password -s "$SERVICE" -a Pegboard > /dev/null 2>&1 && echo present || echo absent; }
chromium_item() { security find-generic-password -s "Chromium Safe Storage" > /dev/null 2>&1 && echo present || echo absent; }
running() { pgrep -f "/Contents/MacOS/Pegboard$" > /dev/null; }
wait_quit() {
  echo ">> 메뉴 Pegboard > Pegboard 종료(⌘Q)로 끄세요. 꺼질 때까지 기다립니다."
  while running; do sleep 1; done
  sleep 3
  note "quit; clone dir: $(ls -A $CLONE 2>/dev/null | wc -l | tr -d " ") entries"
}
ask() { echo; echo ">> $1"; echo -n ">> 키체인 창이 떴습니까? (y/n) "; read a; note "$2: keychain prompt=$a"; }
# A page on this Mac that sets a cookie in the person's profile (port 8765).
cookie_server() {
  python3 -I -c '
import http.server
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = b"<!doctype html><title>cookie</title><p>cookie set</p>"
        self.send_response(200)
        self.send_header("Set-Cookie", "pegboard_keychain_check=1; Max-Age=3600; Path=/")
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *a): pass
http.server.HTTPServer(("127.0.0.1", 8765), H).serve_forever()' &
  SERVER=$!
}

running && { echo "Pegboard가 켜져 있습니다. 먼저 끄고 다시 돌리세요."; exit 1; }
note "start; Pegboard item $(item); Chromium item $(chromium_item) (left as it is); release $(/usr/libexec/PlistBuddy -c "Print :CFBundleVersion" $REL/Contents/Info.plist)"
if [ "$(item)" = present ]; then
  security delete-generic-password -s "$SERVICE" -a Pegboard > /dev/null 2>&1
  note "0 removed an earlier Pegboard item: now $(item)"
fi

echo "1/5 개발 빌드(임시 서명)를 보통으로 켭니다. Pegboard 항목이 없으니 이 앱이 만듭니다."
open -a $DEV
ask "창이 뜨면 암호를 넣고 \"항상 허용\"을 누르세요." "1 dev app first run (no item)"
note "1 Pegboard item $(item); Chromium item $(chromium_item)"
wait_quit

echo "2/5 배포 빌드 N=1을 처음 켭니다 (개발 빌드가 만든 Pegboard 항목이 있음)."
open -a $REL
ask "창이 뜨면 로그인 키체인 암호를 넣고 \"항상 허용\"을 누르세요. 화면 사진을 찍어 두면 좋습니다." "2 release first run (dev's item)"
wait_quit

echo "3/5 배포 빌드 N=1을 다시 켭니다. 창이 없어야 합니다."
open -a $REL
ask "창이 뜨지 않아야 합니다." "3 release relaunch"
wait_quit

echo "4/5 Pegboard 항목을 지우고 배포 빌드를 켠 뒤, 쿠키를 쓰는 페이지를 엽니다."
security delete-generic-password -s "$SERVICE" -a Pegboard > /dev/null 2>&1
note "4 item after delete: $(item)"
cookie_server
open -a $REL
sleep 8
note "4 item after launch, before the cookie: $(item)"
open -a $REL http://127.0.0.1:8765/
sleep 5
ask "쿠키를 쓰는 페이지가 열렸습니다(\"cookie set\"). 창이 떴는지 기록합니다." "4 release with no item"
note "4 item after the cookie: $(item)"
wait_quit
kill $SERVER 2>/dev/null

echo "5/5 같은 Info.plist에 N=2로만 다시 묶고 서명한 앱으로 바꿔 끼웁니다 (업데이트 흉내)."
rm -rf $HOME/p3a-apps/t3c12-n1-backup.app
ditto $REL $HOME/p3a-apps/t3c12-n1-backup.app && rm -rf $REL && ditto $N2 $REL
note "5 installed $(/usr/libexec/PlistBuddy -c "Print :CFBundleVersion" $REL/Contents/Info.plist); same designated requirement as N=1: $([ "$(codesign -d -r - $REL 2>&1 | grep designated)" = "$(codesign -d -r - $HOME/p3a-apps/t3c12-n1-backup.app 2>&1 | grep designated)" ] && echo yes || echo NO)"
open -a $REL
ask "창이 뜨지 않아야 합니다. 뜨면 \"거부\"를 누르고 알려 주세요(배포를 멈출 조건)." "5 release N=2 after update"
wait_quit
note "done; Pegboard item $(item); Chromium item $(chromium_item)"
echo "끝. 기록: $LOG"
