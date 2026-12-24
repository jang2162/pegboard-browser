# 웹 화면을 React 와 `@develma/ui` 로 옮기는 설계

- 작성일: 2026-12-24
- 상태: **주인 승인(2026-12-24, 「추천대로 옮기기」).** 10절의 다섯 질문은 모두 추천한 답으로 확정이다. npm 코드가 신뢰 화면에 들어오는 위험(9절)도 알고 승인했다. 켜기(2단계), C++ 창, 옛 코드 지우기(7단계)는 따로 정한다. **0단계는 병합했다(`5dafd29`). 1단계의 e2e 고침과 3~6단계의 화면은 꺼 둔 채 만들었고, 시험 기기에서는 아직 돌리지 않았다(6절).** 주인이 이 앱도 React 로 옮기기로 정했다(2026-12-23). 아래에서 "제안"은 작성자가 정한 것이고 주인이 고칠 수 있다.
- 기반: [3-3 설계](./2026-12-04-phase3-3-builtin-ui-design.md)(U6, U8, U13, U17), [5단계 설계](./2026-12-04-phase5-sync-design.md)(원격 화면), `.ruler/60-ui.md`, `develma-ui` 스택
- 옮길 것: `chrome://pegboard` 의 화면 일곱과 루프백 재생 화면. 옮기지 않는 것: C++ 창(8절), macOS 메뉴, Sparkle 창, Chromium 의 설정 화면.

## 1. 요약

**옮길 수 있고, CSP 와 지금 시험을 하나도 풀지 않는다.** 만들어 보인 것:

| 걱정 | 답 | 근거 |
| --- | --- | --- |
| 1초 잠금과 위치 계산 | 지킨다. 누르기 시작한 때까지 본다 | 같은 시험을 지금 화면과 React 화면에 돌린다(`browser/webui/test`) |
| 신뢰 타입과 엄격한 CSP | 한 글자도 바꾸지 않는다. 위반 0건 | 시험마다 위반과 콘솔 오류를 모아 0인지 본다 |
| `innerHTML` 금지 시험 | 시험은 그대로다. React 에서 그 코드를 빼고 묶는다 | `test_webui_react.py` 가 재생 화면 시험의 낱말 목록을 읽어 번들에 건다 |
| 원격 화면의 초점과 `isTrusted` | 입력을 다루는 모듈은 한 줄도 바꾸지 않고, 그 요소를 옮기지도 다시 만들지도 않는다 | 같은 시험을 두 화면에 돌린다(`remote.spec.mjs`) |
| 빌드 단계와 `include_str!` | 묶은 파일을 커밋한다. `cargo` 와 GN 은 Node 를 쓰지 않는다 | `embed_resources.py` 로 두 구성을 만들어 본다 |
| Chromium 패치 0줄 | 0줄 | 바뀐 것은 `//pegboard/webui` 뿐이다 |

켜는 자리는 둘이다: 내장 화면은 GN 인자 `pegboard_react_ui`, 루프백 재생 화면은 cargo feature `react-replay`(`cargo build -p pegboard-cli --features react-replay`). **둘 다 기본은 꺼짐이고, 꺼진 빌드에는 React 코드가 들어가지 않는다.**

## 2. 짜임새

| 자리 | 내용 |
| --- | --- |
| `browser/webui/` | 소스, 잠금 파일, 빌드(`build.mjs`), 시험. `browser/pegboard/` 밖에 둔다: `export.sh` 가 그 안을 Chromium 트리의 것으로 덮는다 |
| `browser/pegboard/webui/resources/react/` | 빌드 결과(커밋). 내장 화면의 `pilot.js`, `index.html`, 루프백 재생의 `replay.js`, `replay.html`, 둘이 함께 쓰는 `ui_vendor.js`, `pilot.css`. 그리고 `NOTICES.txt`, `SOURCES` |
| `browser/pegboard/webui/react_ui.gni` | `pegboard_react_ui = false` |
| `browser/pegboard/webui/resources/pilot.js` | 꺼졌을 때 들어가는 한 줄: `export const pilot = null;` |
| `resources/app.js`, `devices.js`, `remote.js` | 읽기와 요청, 그리고 화면마다 하나씩의 이음매. 넘겨줄 도구 묶음은 `kit` |
| `crates/pegboard-core/.../replay/mod.rs` | feature 가 켜지면 React 페이지를 내준다. 옛 파일은 그대로 둔다 |

- 자원은 파일 이름으로 나가므로 같은 이름의 파일을 바꿔 끼운다. C++ 은 고치지 않는다.
- **문구, 글 거르기(`plain`, `nameText`), 요청은 `app.js` 의 것 하나를 두 쪽이 쓴다.**
- 화면마다 React 뿌리가 하나씩이고, 화면을 떠나면 지운다. 확인 카드, 원격 세션 묶음, 껍데기는 페이지가 사는 동안 남는다.
- 데몬이 끊기거나 탭이 캡처되면 화면의 뿌리를 지운다. 가리기만 하지 않는다.
- 실행 중에 켜는 스위치는 두지 않는다(제안). 에이전트나 페이지가 건드릴 수 있는 자리를 만들지 않으려는 것이다.

## 3. 조사 보고서가 React 를 추천하지 않은 까닭과 답

### 3.1 확인 카드의 1초 잠금과 위치 계산

- **위치는 단추가 아니라 단추를 감싼 칸(`data-steady-slot`)으로 잰다.** 누를 때 단추가 줄어드는 효과가 있어도 칸은 그대로라 누르는 중에 잠기지 않는다. 0.9.0 의 `Button` 에는 줄어드는 효과가 없지만 다음 판에 생겨도 안전하다. 조상의 `transform` 으로 옮긴 것도 잡힌다. 페이지가 짧아져 브라우저가 스크롤을 당기면 그것도 옮긴 것으로 본다. 창의 크기가 바뀐 것도 같다. 사람이 굴린 스크롤은 아니다: Tab 이 창 아래의 단추로 가며 굴릴 때 잠기면 초점을 잃는다.
- **판정은 React 상태가 아니라 누른 순간에 한다.** React 는 나중에 그릴 수 있다. 누를 때 위치를 다시 재고, 잠금이 풀린 뒤에 누르기 시작한 것만 받는다. **react-aria 는 뗀 뒤에 브라우저의 click 이 없으면 80ms 뒤 스스로 click 을 만든다.** 그 click 은 낭독기의 것과 같아 보인다. 그래서 잠기는 단추는 감싼 칸이 누름 사건을 먼저 받아 멈추고, react-aria 는 누름을 아예 보지 못한다. 답하는 것은 브라우저가 만든 click 뿐이고, 언제 시작한 누름인지는 `app.js` 의 `takesPress` 하나가 두 화면을 함께 판정한다. `react-aria` 를 올릴 때 `press.spec.mjs` 로 다시 본다.
- 카드는 요청 ID 로 묶어 같은 요소를 지킨다. 새 카드는 늘 맨 뒤다. **같은 ID 로 다른 내용이 와도 처음 내용을 바꾸지 않는다.**
- 토스트와 대화상자는 카드가 있는 화면에 쓰지 않는다(제안). 덮고 있던 것이 사라지면 그 자리에 오래 열려 있던 「허용」이 드러난다. 옮기다 필요해지면 단추 가운데의 `elementFromPoint` 가 단추인지 보는 조건을 먼저 넣는다. 알림은 지금처럼 자리를 차지하는 한 줄이고, 생기거나 사라지면 카드가 다시 잠긴다.
- 키보드도 지금과 같다: Enter 는 누를 때, Space 는 뗄 때 답한다. 누르고 있어도 한 번만 답한다.

### 3.2 신뢰 타입과 CSP

- CSP 는 그대로다. `trusted-types;`(정책 없음), `style-src 'self'`, `font-src 'none'`, `connect-src 'none'` 을 모두 지킨다.
- react-aria 가 넣으려는 `<style>` 하나는 `<meta id="react-aria-pressable-style">` 로 끈다(`@develma/ui` README 의 방법). 같은 규칙이 CSS 파일에 있다.
- 아이콘은 SVG, 글꼴은 시스템 글꼴이라 풀 것이 없다. React 의 `style` 은 CSSOM 으로 들어가 막히지 않는다.
- 스타일은 `app.css` 를 `@layer legacy` 로 불러 부품보다 약하게 둔다. `app.css` 파일은 고치지 않는다.

### 3.3 `innerHTML` 을 금지하는 재생 화면 시험

**시험을 고치지 않고 번들에서 그 코드를 없앤다.** `build.mjs` 가 묶기 전에 `react-dom` 의 다음 자리를 바꾼다.

| 자리 | 바꾼 것 |
| --- | --- |
| `dangerouslySetInnerHTML`(2곳) | 던진다 |
| `srcDoc` 속성 | 던진다 |
| `<script>` 를 문자열로 만드는 곳 | 던진다 |
| 사용자 정의 요소의 속성 넣기(이름만으로 `innerHTML` 을 넣을 수 있다) | 던진다. 쓰는 곳이 없다 |
| 막은 `javascript:` 주소 대신 넣는 `javascript:` 글(2곳) | `about:blank` |

- 자리의 수가 하나라도 다르면 빌드가 멈춘다. React 판을 올릴 때마다 사람이 다시 읽게 된다.
- 결과: 금지한 낱말 14개가 두 파일에 0번 나온다. React 의 prop 이름(`dangerouslySetInnerHTML`, `srcDoc`)은 낱말과 대소문자가 다르므로, 우리 코드에 없는지 따로 본다.
- 이것은 신뢰 타입에 더하는 한 겹이다. 막는 본체는 여전히 CSP 다.
- 재생 화면 시험은 `http://` 도 금지한다. SVG 이름 공간 주소 넷은 React 에 꼭 있어야 한다. 그래서 **우리 코드(`pilot.js`)와 라이브러리(`ui_vendor.js`)를 나눴다.** 우리 코드에는 지금 시험을 그대로 걸고, 라이브러리에는 금지한 낱말 전부에 「주소는 이 넷뿐」을 더한 시험을 건다.

### 3.4 원격 화면의 초점과 `isTrusted`

- `remote_screen.js` 는 옮기지 않는다. 위의 제목과 아래의 카드만 React 가 그리고, 원격 화면의 요소는 확인 카드처럼 `#app` 바로 아래에 `app.js` 쪽이 놓는다. React 안에 두지 않으므로 다시 그려도 초점과 조작을 잃지 않는다.
  - React 의 `wheel` 은 수동(passive)이라 스크롤을 막지 못한다. React 의 `onBlur` 는 자식의 초점까지 받는다. 둘 다 조작이 꺼지는 규칙을 바꾼다.
  - 사건을 직접 받으므로 `event.isTrusted` 검사도 그대로다.
- 그 안의 「조작」 단추와 탭 고르기는 옛 요소에 크기와 색만 맞췄다.
- 옮긴 단추는 `isTrusted` 를 보지 않는다. 지금도 그렇다. 사람의 입력이었는지는 C++ 의 사용자 활성화 검사가 본다.

### 3.5 빌드 단계와 `include_str!`

- `cargo build` 와 GN 은 커밋된 파일을 넣기만 한다. Node 는 화면을 고치는 사람만 쓴다.
- 재생 화면(Rust)은 같은 `ui_vendor.js` 를 `include_str!` 로 넣는다. `browser/` 의 파일을 넣는 것은 지금도 하는 일이다. GN 인자가 `cargo` 에는 없어서 cargo feature 로 가른다.
- 상대 경로(`./ui_vendor.js`)로 부르므로 `chrome://pegboard/` 와 `/r/<토큰>/` 양쪽에서 된다.

### 3.6 Chromium 패치 0줄

`browser/patches/` 는 바뀌지 않는다. 새 GN 인자도 `//pegboard/webui` 안에 있다.

## 4. 묶는 방식과 의존성

- **esbuild 하나로 묶는다.** 개발 서버와 플러그인이 필요 없고, 빌드 전체를 `build.mjs` 한 파일에서 읽을 수 있다.
- 판은 모두 정확히 적는다(`^` 없음). `pnpm-lock.yaml` 이 해시를 고정하고, 패키지의 설치 스크립트는 돌리지 않는다.
- 페이지에 실리는 것은 패키지 13개와 Tailwind 가 만든 CSS 다(`NOTICES.txt`). 처음의 10개에서 는 셋(`@internationalized/number`, `@internationalized/string`, `use-sync-external-store`)은 `react-aria-components` 와 `react-aria` 가 표와 목록에 쓰는 것이다. 새로 설치한 것은 없다. 그중 직접 고른 것은 `react`, `react-dom`, `react-aria`, `react-aria-components`, `@develma/ui` 다섯이다.
- **판을 올릴 때:** `develma-ui upgrade` → `pnpm build` → 시험 → `NOTICES.txt` 와 `THIRD_PARTY.md` 의 차이를 본다. 한 커밋으로 한다.

**빌드 결과는 저장소에 둔다(제안, Q2).** 낡은 결과를 막는 것은 둘이다.

| 확인 | 언제 | Node |
| --- | --- | --- |
| `test_webui_react.py`: 소스와 결과의 sha256 이 `SOURCES` 와 같은가 | 늘 | 필요 없음 |
| `pnpm check`: 다시 묶어 한 바이트까지 같은가 | 화면을 고칠 때, 릴리스 전 | 필요 |

### 크기

`embed_resources.py` 에 들어가는 파일로 쟀다(2026-12-24).

| | 꺼짐(지금) | 켬(3~6단계까지) |
| --- | --- | --- |
| JS | 131KB (gzip 43KB) | 822KB (gzip 249KB) |
| CSS | 12KB (gzip 3KB) | 98KB (gzip 18KB) |

- 켠 JS 의 609KB 가 `ui_vendor.js` 다. 시험판만 있을 때는 371KB 였다. 는 것의 대부분은 표(`Table`)와 메뉴의 링크다.
- 옛 화면의 파일(131KB)이 아직 함께 실린다. 7단계에서 빠진다.
- 자원은 압축하지 않고 실린다. 앱이 약 0.8MB 커진다. `react-replay` 를 켠 `pegboard` 실행 파일은 0.73MB 커진다(22.1MB → 22.8MB). **처음 적은 어림(0.5~0.65MB)보다 크다.**
- 화면은 디스크가 아니라 메모리에서 나가므로 받는 시간은 없다. 처음 읽고 실행하는 시간은 실제 앱에서 재지 못했다.

## 5. 옮기는 순서와 되돌리는 방법

| 단계 | 할 일 | 되돌리기 |
| --- | --- | --- |
| 0 | 시험판을 꺼 둔 채 병합한다 | 할 것 없음. 꺼진 화면은 전과 같다 |
| 1 | e2e 를 역할과 이름으로 찾게 고쳐 **지금 화면에서** 통과시킨다(6절). 켠 앱을 빌드해 시험 기기에서 두 구성을 돌린다 | 시험만 되돌린다 |
| 2 | canary 빌드에서 켠다: 설정, 확인 카드 | `pegboard_react_ui = false` 로 다시 빌드 |
| 3 | 껍데기(메뉴, 배너, 알림 줄), 「지금」의 세션 카드, 「확인」의 이력, 기록 목록 | 같음 |
| 4 | 기기 | 같음. 이음매가 화면마다 따로라 한 화면만 `app.js` 로 되돌릴 수도 있다 |
| 5 | 원격 화면(3.4) | 같음 |
| 6 | 녹화 상세와 루프백 재생. 시간축은 앱에 두고 색만 `--ui-*` 로 쓴다 | 녹화 상세는 같음. 루프백은 `react-replay` 를 끄고 다시 빌드한다. 옛 파일은 한 릴리스 동안 둔다 |
| 7 | 안정판이 한 번 나간 뒤 `app.js` 의 옛 화면, `app.css`, GN 인자를 지운다 | git 으로만 |

- **켜는 것은 한 단계가 한 canary 다.** 앞 단계를 사람이 써 본 뒤 다음으로 간다.
- 2단계의 인자는 `args.gn` 과 `args.release.gn` 에 함께 적는다. 둘의 차이는 한 줄뿐이어야 한다는 시험(`test_release_args.sh`)이 있다.
- 2단계 전에 `notices.sh` 가 `react/NOTICES.txt` 를 앱에 싣게 하고, 릴리스 스크립트가 `pnpm install --frozen-lockfile` 과 `pnpm check` 를 돌리게 한다. `SOURCES` 는 결과와 함께 커밋되므로 낡은 것만 잡고, 결과와 해시를 함께 바꾼 것은 `pnpm check` 만 잡는다.

## 6. 고친 시험

**지금 시험 가운데 지우거나 약하게 할 것은 없다.**

e2e 는 코드를 고치고 컴파일과 린트까지만 했다. 두 화면(켬과 끔)에서 같은 것을 찾는지는 가짜 데이터로 띄운 화면에 찾는 말을 하나씩 대어 봤다.

| 시험 | 고친 것 | 단계 |
| --- | --- | --- |
| `e2e_webui`, `e2e_remote_ui` 의 확인 카드 | 카드의 첫 `button` 이 「허용」이라고 보던 곳과 `["허용", "거부"]` 순서. 이름으로 찾는다. `a_press_that_began_before_the_card_was_ready_answers_nothing` 은 이미 이름으로 찾는다 | 1 |
| 같은 파일의 설정 | 없다. 시험이 찾는 id, `data-scope`, `aria-label` 을 지켰다 | – |
| 같은 파일의 메뉴, 배너, 알림, 기록 목록, 이력 | 태그와 자리 대신 이름, 역할, `data-*` 로 찾는다. 합성 이벤트이던 Enter 는 실제 키로 누른다 | 1, 3 |
| `e2e_remote_ui` 의 기기 | `td.levels`, `tr`, `button.danger` 대신 `data-relay`, `data-member`, `data-danger` | 1, 4 |
| `e2e_replay` | 동작 목록과 단추를 이름과 `data-*` 로. feature 를 켜면 `replay.js` 가 실렸는지 본다 | 1, 6 |
| `mod.rs` 의 자산 시험 | 옛 파일의 시험은 그대로다. 켬과 끔에서 무엇을 내주는지 보는 시험 둘을 더했다. 금지한 낱말은 `test_webui_react.py` 가 같은 목록으로 본다 | 6 |
| `test_webui_colors.py` | 옛 화면이 있는 동안 그대로. 새 색은 `test_webui_react.py` 가 본다 | 7 |

- 화면을 보는 e2e 는 87개 중 약 62개다(조사 보고서). 옮긴 화면의 것은 켠 앱으로 모두 다시 돌린다.
- `browser/webui/test` 는 새로 생긴 빠른 시험이다. 제품과 같은 CSP 와 가짜 데이터로 세 엔진에서 돈다. **C++ 의 검사(활성화, 탭이 앞으로 온 뒤 1초, 캡처)는 흉내이거나 없으므로 e2e 를 대신하지 않는다.**

### 시험 기기에서 한 번에 돌릴 것

Chromium 을 빌드하고 시험 기기를 쓰는 일이라 주인이 때를 정한다. **시간은 어림이다.** 앞서 잰 기록(`browser/README.md`, `docs/guides/development.md`)에서 옮겼다.

| 순서 | 할 일 | 시간 |
| --- | --- | --- |
| 1 | 이 브랜치를 Chromium 트리에 넣고 끈 앱을 빌드한다. `apply.sh <src>` → `build.sh <src>` → `package-dev.sh <src> target/ui-off/Pegboard.app` | 트리가 그대로면 `//pegboard` 만 다시 빌드한다. 재 본 적은 없다. 빈 상태면 2시간 반~3시간 |
| 2 | 끈 앱: `remote-test.sh target/ui-off/Pegboard.app webui remote-ui` | 10분 안팎(처음에는 시험 기기에서 컴파일이 더 걸린다) |
| 3 | 저장소의 `browser/args.gn` 에 `pegboard_react_ui = true` 를 잠시 더해 다시 빌드하고 `target/ui-on/Pegboard.app` 으로 묶는다 | 자원 헤더와 그것을 쓰는 몇 파일, 링크. 수 분~수십 분 |
| 4 | 켠 앱: `remote-test.sh target/ui-on/Pegboard.app webui remote-ui` | 10분 안팎 |
| 5 | 루프백 재생, 시험 기기의 GUI 세션 터미널에서 두 번: `cargo test -p pegboard-core --test e2e_replay -- --ignored --test-threads=1`, 그리고 `--features react-replay` 를 더해 한 번 | 한 번에 몇 분. 두 번째는 다시 컴파일한다 |
| 6 | 켠 앱을 손으로: 아래 표의 여덟, VoiceOver 로 확인 카드와 메뉴, 원격 화면 조작, 한글 조합 중 이름 바꾸기, 터치나 펜이 있으면 그것도 | 30분 안팎 |

- 3의 한 줄은 커밋하지 않고 빌드 뒤에 되돌린다. `build.sh` 가 이 파일을 산출 폴더로 복사하므로 산출 폴더의 것만 고치면 지워진다.
- C++ 확인 창의 고침(8절)을 같은 빌드에 넣으면 빌드를 한 번 아낀다. 그때는 `e2e_confirm` 도 돌린다.
- 2와 4가 다 통과해야 2단계(켜기)로 간다. 5는 6단계를 켤 때 필요하다.

### 다음 릴리스 전에 시험 기기에서 볼 것

React 를 켜는 것과 상관없다. 지금 화면(`app.js`)에 이미 들어간 고침이고(위의 2가 이것을 돌린다), 가짜 데이터로 띄운 브라우저에서만 확인했다.

| 커밋 | 볼 것 | 방법 |
| --- | --- | --- |
| `1810fb3` | 잠긴 동안 누르기 시작한 것은 답이 되지 않는다 | `e2e_webui` 의 `a_press_that_began_before_the_card_was_ready_answers_nothing`(아직 컴파일만 확인) |
| `814c66c` | 카드 아래의 세션이 닫혀 화면이 당겨지거나 창의 크기가 바뀌면 카드가 다시 잠긴다. 사람이 굴리거나 Tab 으로 내려갈 때는 잠기지 않는다 | 손으로. e2e 시험은 아직 없다 |
| `6354201` | 설정을 읽는 동안 탭 공유를 시작하면 내용이 보이지 않는다 | `e2e_webui` 의 `a_captured_tab_shows_no_data` 와 손으로 |
| `be62b85` | 오른쪽에서 왼쪽으로 쓰는 폴더 이름의 순서 | 손으로 |
| `fb4c4ef` | 마우스를 쥔 채 다른 포인터(터치, 펜)로 다른 곳을 건드린 뒤 떼도 답이 되지 않는다. 화면 낭독기(VoiceOver)의 누름은 답이 된다 | 손으로. 다른 포인터가 없으면 낭독기만 본다 |
| `065d60a` | 기기 화면에서 「감사 보기」를 누르고 바로 탭 공유를 시작하면 알림 줄에 아무 글도 나오지 않는다 | 손으로 |
| `bba538a` | 한 부분을 저장해도 다른 부분에서 고치던 것이 남는다. 저장 중인 부분은 고칠 수 없다(「모든 기기」는 확인 창이 떠 있는 동안). 녹화와 정책을 이어서 저장해도 충돌이 나지 않고, 그 사이 CLI 로 같은 부분을 바꾸면 충돌이라고 알려 준다 | `e2e_webui` 의 `settings_round_trip_and_conflict`, `e2e_remote_ui` 의 설정 시험, 손으로 |
| `febabc1` | 화면을 읽는 동안 데몬이 꺼지면 내용 없이 배너만 보이고, 다시 켜지면 돌아온다 | `e2e_webui` 의 `disconnected_banner_and_recovery` 와 손으로 |
| 여덟 모두 | 다른 동작이 그대로다 | `e2e_webui`, `e2e_remote_ui` 전체 |

## 7. 모양

- 크기 `regular`, 강조색 `#3e63dd`(다크 `#6b8bff`), 다크는 OS 를 따른다. 색 파일은 `browser/webui/src/brand.css` 다.
- **허용과 거부는 같은 모양이고 거부가 앞이다.** 초점을 카드로 옮기지는 않는다. 사람이 다른 일을 하는 중에 카드가 오기 때문이다. Tab 으로 카드에 들어가면 거부가 먼저다.
- 저장 단추는 묶음마다 하나씩 채운 강조색이다. 설정의 한 부분을 읽지 못하면 상자와 「다시 시도」가 나오고 그 부분만 다시 읽는다. 화면 전체를 못 읽으면 까닭과 「다시 시도」가 나온다.
- 메뉴는 폭 800px 까지 위의 한 줄, 그보다 넓으면 왼쪽 막대다. 이력 표는 좁으면 줄마다 접힌다. 기기의 권한은 표(릴레이 × 기기) 대신 릴레이마다 기기 목록이다. 390px 에서 옆으로 넘치지 않는다.
- 숫자 칸은 `NumberInput` 이 아니라 숫자용 `TextInput` 이다. `NumberInput` 은 칸을 떠날 때 값을 단위에 맞춰 바꾼다. 정책 값은 친 그대로 보내야 한다.

## 8. C++ 창

옮기지 않는다. **바탕, 글꼴, 모서리는 Chromium 의 것으로 둔다.** 웹 페이지가 흉내 내기 어려운 브라우저 창으로 보여야 한다.

| 맞출 것 | 방법 |
| --- | --- |
| 허용과 거부를 같은 무게로 | `confirm_dialog.cc` 에서 거부의 `SetButtonStyle(kCancel, kProminent)` 를 `kDefault` 로. 허용도 `kDefault` 로 적는다 |
| 첫 초점은 거부 | `SetDefaultButton(kCancel)` 을 그대로 둔다. macOS 에서 Return 은 취소 단추를 누르지 않고(`kDialogDefaultButtonCanBeCancel` 이 false) 허용도 누르지 않는다. 그래서 기본 단추로 다시 강조되지도 않는다. `confirm_dialog.cc` 의 「Return 은 거부」 주석도 이때 고친다 |
| 계정 창의 승인과 취소 | 위와 같다 |
| 위험 단추(북마크 세트 「함께 삭제」)와 오류 글 | `browser/pegboard/ui/` 의 헤더 하나에 `brand.css` 의 위험색을 라이트와 다크 쌍으로 두고 `SetEnabledTextColors`, `Label::SetEnabledColor` 로 준다. 헤더와 `brand.css` 가 같은지 시험한다 |

고칠 시험: `e2e_remote_ui` 와 `e2e_confirm` 의 `defaultButtonStyle == "prominent"` 를 `"default"` 로. `approveIsDefault == false` 는 그대로 둔다.

### 확인 창에 남은 틈

소스로만 봤고 빌드해서 확인하지 않았다(Chromium `156.0.8078`).

- **잠긴 동안 마우스를 누르고 있다가 풀린 뒤 떼면 답이 된다.** 꺼진 단추도 누름을 받아 두고(`ButtonController::OnMousePressed`), 떼는 순간 켜져 있으면 눌린 것으로 친다(`OnMouseReleased`). 창의 보호는 뗀 시각만 본다.
- 잠긴 동안 누르면 적어도 1초를 쥐고 있어야 한다(0.5초의 조용함과 풀린 뒤 0.5초). 창이 막 떴으면 1.5초까지. 풀린 뒤 0.5초의 보호 구간 끝에 눌러 구간이 지나 떼면 보통의 짧은 누름도 답이 된다. 「이 세션에서 계속 허용」도 같다.
- Space 는 막혀 있다. Enter 의 반복은 Chromium 이 버린다.

고치는 방법(약 10줄, 패치 0줄): 이미 있는 `LockInputHandler` 는 단추보다 먼저 모든 입력을 본다. 거기서 마우스를 누를 때마다 그때 답을 받을 수 있었는지(잠기지 않았고, 풀린 지 `kAfterUnlock` 이 지났고, 가려지지 않았는지)를 적는다. 마우스로 온 `Press` 는 그 값이 참일 때만 받고, 아니면 `Ignored("press_began_locked")` 로 남긴다. 키를 누르면 값을 지운다. 시험은 `SendTestClick` 을 누름과 뗌으로 나누고, 지금의 창 귀퉁이가 아니라 단추의 자리로 보낸다. 1단계의 빌드에 함께 넣는 것을 권한다.

## 9. 남는 위험

- **신뢰 화면에 npm 코드 609KB 가 들어온다**(시험판만 있을 때 371KB). 주인은 위험을 알고 승인했는데, 그때 적은 크기는 538KB 까지였다. 줄이는 것: 정확한 판과 해시, 설치 스크립트 끔, HTML 을 만드는 길 제거, `connect-src 'none'`. 남는 것: 그 코드가 단추를 스스로 누르는 것은 CSP 가 막지 못한다. 사람의 입력 하나를 소비해야 하는 C++ 검사와 데몬의 판정이 마지막 선이다.
- 새 판의 `react-dom` 에서 3.3의 자리를 다시 찾아야 한다. 보안 수정이 급할 때 이 일이 늦출 수 있다.
- 설정과 기기의 묶음은 다시 읽을 때마다 새로 만들어져 그 안의 초점이 사라진다. 지금도 같다. 1초 잠금을 다시 시작하려고 그렇게 둔다.
- 카드가 다시 잠기면 그 카드의 단추에 있던 초점을 잃는다. 지금도 같다.

### 지금 화면(`app.js`)에 남은 것

3~6단계의 리뷰에서 다섯이 나왔다. 셋은 지금 화면도 고쳤다(6절의 표). 아래는 불편일 뿐이라 React 화면을 켤 때 해결되게 둔다(앞의 둘은 주인 결정, 2026-12-24. 마지막은 그 뒤에 나왔다).

| 무엇 | 언제 |
| --- | --- |
| 원격 기록을 못 읽으면 다른 브라우저를 고를 수 없다 | 꺼진 릴레이를 골랐을 때 |
| 거르기를 빠르게 바꾸면 앞에 고른 것의 목록이 보인다 | 앞의 답이 늦게 올 때 |
| 기기 화면에서 막 시작한 이름 바꾸기가 닫힌다 | 화면을 다시 읽는 도중에 「이름 바꾸기」를 누를 때 |

## 10. 주인이 정한 것 (2026-12-24)

| # | 질문 | 확정한 답 |
| --- | --- | --- |
| Q1 | 5절의 순서로 전체를 옮길까 | 옮긴다. 0단계는 바로, 2단계부터는 canary 마다 써 보고 승인 |
| Q2 | 묶은 파일(0.5~0.65MB, 고칠 때마다 바뀐다)을 저장소에 둘까 | 둔다. 아니면 `cargo build` 와 Chromium 빌드에 Node 가 필요하다 |
| Q3 | 확인 카드에서 「거부」를 「허용」 앞에 둘까. 지금은 허용이 앞이다 | 앞에 둔다. C++ 창은 macOS 의 단추 순서를 따르고 무게만 맞춘다 |
| Q4 | 루프백 재생 화면도 옮길까. `pegboard` 실행 파일이 약 0.65MB 커진다 | 옮긴다(6단계). 녹화 상세와 같은 코드를 써야 두 벌이 되지 않는다 |
| Q5 | 바탕색을 강조색에서 만든 것으로 할까, 지금 바탕(`#f6f7fa`, 다크 `#141519`)으로 고정할까 | 강조색에서 만든 것. 거의 같은 색이다(`#f6f8fd`, `#14161c`) |

## 11. 확인하지 못한 것

- GN 으로 켠 빌드와 실제 앱의 모습. Chromium 을 빌드하지 않았다. 헤더를 만드는 데까지만 봤다.
- 시험 기기의 e2e. 고친 `app.js`(확인 카드 고침과 그 뒤의 셋)도 아직 거기서 돌지 않았다.
- 화면 낭독기로 실제 읽기. 포인터와 키 없이 오는 누름만 시험했다.
- C++ 창의 틈과 단추 강조.
