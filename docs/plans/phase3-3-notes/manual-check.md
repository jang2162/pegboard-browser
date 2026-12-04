# 3-3 사람 확인 목록 (내장 Pegboard 화면 `chrome://pegboard`)

자동 시험(`e2e_webui`, `e2e_replay`, `e2e_bootstrap`, `e2e_recording`의 3-3 시험)이 잡지 못하는 것만 모았다. 시험 기기의 GUI 세션에서 사람이나 화면을 다루는 에이전트가 이 문서만 보고 할 수 있게 적었다.

- 상태: **아직 안 함**. 결과는 3절에 적는다.
- 판정은 항목마다 **통과 / 실패 / 관찰**(정답이 정해지지 않은 것)로 적고 화면 사진을 남긴다.

## 0. 준비

| 이름 | 뜻 |
|---|---|
| `<앱>` | 3-3을 담은 **개발 앱**(`package-dev.sh`로 만든 것, 안에 `pegboard`와 agent-browser가 있다). 사람의 Pegboard 설치본이 아니다 |
| `<작업>` | 확인용 작업 디렉터리. 사진은 `<작업>/shots/`, 결과는 `<작업>/results.md` |

규칙
- 사람의 실제 Pegboard·Chrome 프로필은 쓰지 않는다. 언제나 `<작업>/udd`(브라우저)와 `<작업>/home`(`PEGBOARD_HOME`)으로 띄우고 키체인은 가짜다.
- 시작 전에 다른 Pegboard, Chrome for Testing, `cargo test`가 돌고 있지 않은지 본다(`pgrep -fl 'Pegboard.app/Contents/MacOS/Pegboard|Chrome for Testing'`가 비어야 한다).
- 사진: `screencapture -x <작업>/shots/<항목번호>-<짧은이름>.png`. 항목마다 적어도 한 장.

```sh
A=<앱>; W=<작업>; mkdir -p "$W/shots" "$W/home"
# 브라우저와 데몬(앱이 데몬을 띄운다)
open -n -a "$A" --env PEGBOARD_HOME="$W/home" --args --user-data-dir="$W/udd" --use-mock-keychain --no-first-run
P() { PEGBOARD_HOME="$W/home" "$A/Contents/Helpers/pegboard" "$@"; }
P browser status                     # running: true
# 2b P1과 같은 시험 사이트(127.0.0.1과 localhost 두 이름)와 화면을 끄는 도메인 localhost:
#   docs/phase2b-manual-checks.md "준비"의 anim.html, counter.html, off.html, frame.html과 http.server
printf '[recording]\nscreen_off_domains = ["localhost"]\n' >> "$W/home/config.toml"   # 데몬을 다시 띄우거나 항목 8에서 화면으로
# 끝
P browser quit; rm -rf "$W/udd" "$W/home"
```

## 1. 항목

각 항목: **하는 일 → 기대**.

**1. 2b P1을 이 화면에서** (재생 문제 다섯)
`docs/phase2b-manual-checks.md` P1의 절차 1~10을 한다(세션 `p1`). 11 대신 `P recording open $R`.
기대: 터미널에 `opened r_… in Pegboard`. 사람 창에 `chrome://pegboard/recordings/r_…` 탭이 열린다(기본 브라우저는 열리지 않는다). 처음에 `click #missing`이 골라져 있다.
- 탭 단추에 32자 ID가 없다(호스트나 "탭 n", 팝업은 "팝업 · 호스트").
- 동작 목록에 "click click" 같은 겹친 이름이 없다.
- 시간축의 ✗와 ⛔가 겹치지 않는다(같은 초면 위아래 줄).
- off 페이지에 머문 동작(`get url`)은 직전·직후 모두 "화면 기록 꺼짐"이고 목록에 📷 빗금 표시. off 페이지를 떠나는 `open`의 직후는 그림(직후 캡처) 또는 "직후 캡처 없음 · <시각>의 화면".
- 사람의 링크 클릭(👤)의 직전이 그림(누르기 전의 anim 페이지)이다.
- 빨간 "OFF PAGE" 그림은 frame.html의 iframe 말고는 어디에도 없다.

**2. 네 탭의 모양** (관찰)
`P session create --name '가격 조사' --url http://127.0.0.1:8765/anim.html`로 세션 하나. 주소창에 `chrome://pegboard` → "지금", "기록", "확인", "설정"을 차례로 누른다. 사진 넷.
기대: 지금: 세션 카드(ID가 첫 줄, "에이전트가 붙인 이름: «가격 조사»"는 흐린 둘째 줄, 정책 줄, 버튼 셋). 기록: 목록, 거르기 단추, 검색. 설정: 녹화 값, 도메인 목록, 저장, 저장 공간, 기본 정책 표(읽기 전용), 데몬. 탭 제목은 언제나 "Pegboard".

**3. 밝은·어두운 화면** (관찰)
시스템 설정 → 화면 모드를 바꾸며 2의 네 화면과 재생 화면을 본다. 사진.
기대: 글이 배경과 구분된다. 읽기 어려운 곳이 있으면 적는다.

**4. 긴 이름과 주소** (관찰)
`P session create --name "$(printf '아주긴이름%.0s' {1..30})" --url 'http://127.0.0.1:8765/anim.html'`. 그 세션에서 `P open 'http://127.0.0.1:8765/anim.html?'$(printf 'x%.0s' {1..300})` 뒤 기록 상세의 "방문한 페이지".
기대: 카드와 목록이 넘쳐 겹치지 않는다(줄바꿈 또는 말줄임). 방문한 주소는 글이고 링크가 아니다(누르면 그 시각의 동작으로 갈 뿐 탭이 열리지 않는다). "복사"를 누르면 클립보드에 주소(쿼리 없음)가 들어간다.

**5. 키보드와 VoiceOver** (관찰)
Tab으로 왼쪽 탭 넷, 카드 단추, 기록 목록(Enter로 열기), 재생의 ←→. VoiceOver(⌘F5)를 켜고 같은 길.
기대: 모든 단추에 초점이 가고 이름이 읽힌다. 막히는 곳을 적는다.

**6. 앱 메뉴 "Pegboard 열기"**
`P session create --name menu`로 에이전트 창이 앞에 오게 한 뒤(에이전트 창을 누른다) 메뉴 막대 "Pegboard" → "Pegboard 열기". 두 번 누른다.
기대: 사람 창이 앞으로 오고 `chrome://pegboard` 탭이 하나만 있다. 에이전트 창에는 탭이 늘지 않는다.

**7. 확인 창과 화면 카드가 함께**
`P session create --name up --url http://127.0.0.1:8765/anim.html` 뒤 그 세션에서 `P cookies set a b`(state: 묻기). 에이전트 창에 확인 창이 뜨고, Pegboard 화면 "지금"과 "확인"에 같은 카드가 뜬다. 화면 카드의 "허용"을 누른다. 다음에 같은 명령을 다시 하고 이번에는 확인 창에서 "거부".
기대: 첫째는 명령이 성공하고 확인 창이 닫힌다. "확인" 탭의 지난 결정에 "허용 · Pegboard 화면". 둘째는 거부되고 화면 카드가 사라진다. 지난 결정에 "거부 · 브라우저 창".

**8. 설정 바꾸기**
"설정"에서 `127.0.0.1`을 더하고 저장(세션 하나가 anim 페이지에 있는 채로). 2초 기다린 뒤 그 세션을 닫고 기록 상세를 본다. 다음으로 `127.0.0.1`을 빼고 저장한 뒤, 같은 세션에서(새 세션) anim에 머물렀다가 counter로 `P open`.
기대: 더한 뒤로는 그 세션의 화면이 "화면 기록 꺼짐". 뺀 뒤에는 anim에 머무는 동안은 여전히 꺼짐, counter로 간 뒤부터 그림이 있다. `config.toml`의 다른 표와 주석이 그대로다.

**9. 사람이 설치한 확장**
사람 프로필에 비밀번호 관리 확장 하나와 화면 캡처 확장 하나(`<all_urls>`)를 설치한다. Pegboard 화면을 앞 탭으로 두고 각 확장의 버튼(캡처, 자동 채우기)을 누른다. 확장의 팝업이나 옵션에서 `chrome://pegboard`를 여는 기능이 있으면 써 본다.
기대: 캡처는 실패하거나 빈 그림, 채우기는 아무 일 없음, 확장이 그 페이지를 열지 못한다. 결과를 확장 이름과 함께 적는다.

**10. 데몬이 멈췄다 돌아올 때**
Pegboard 화면을 연 채 `kill $(cat "$W/home/daemon.pid")`.
기대: 화면 위에 "데몬이 꺼져 있습니다…" 띠. 브라우저가 데몬을 다시 띄우면 띠가 사라지고 내용이 다시 보인다(몇 초).

**11. 에이전트가 이 화면에 닿지 못함** (확인)
세션에서 `P open chrome://pegboard`, `P tab list`.
기대: `open`은 거부되고 `tab list`에 `chrome://pegboard` 탭이 없다(사람 창에 열려 있어도).

## 2. 끝

`P browser quit`, 남은 프로세스가 없는지 `pgrep`, 사진과 `results.md`를 남긴다.

## 3. 결과

(아직 없음)
