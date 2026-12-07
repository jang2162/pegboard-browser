# 3-3단계: 내장 Pegboard 화면 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 사람 프로필의 창에서 `chrome://pegboard`를 열면 지금 세션, 지난 세션의 동작 목록·재생·방문한 페이지, 기다리는 확인과 지난 결정, 녹화 설정이 보이고, `pegboard recording open`은 포크에서 그 화면으로 연다. 에이전트 프로필·웹 페이지·확장 프로그램·에이전트의 CDP는 이 화면을 열거나 읽거나 조작할 수 없고, 새 네트워크 리스너는 없다(포크에서 루프백 재생 서버도 없어진다). 2b 수동 확인 P1의 재생 문제 다섯을 고친다. canary로 낸다(게시는 사용자 승인 뒤).

**Architecture:** 신뢰 WebUI `chrome://pegboard`를 `//pegboard/webui`가 `WebUIConfigMap::AddWebUIConfig`로 등록하고(`MainParts::PreProfileInit`, 업스트림 0줄), `IsWebUIEnabled`가 사람 일반 프로필만 연다. 페이지는 `chrome.send`(`cr.js`의 `sendWithPromise`)로 브라우저의 `UiHandler`에 묻고, 브라우저의 `UiBroker`가 그 요청을 파이프 위 `Pegboard` 도메인의 새 이벤트 `uiRequest`로 소유자(데몬)에게 넘기고, 데몬이 `uiRespond`로 답하고 `uiNotify`로 바뀜을 알린다. 메서드 목록은 브라우저와 데몬이 각자 검사하고 코어 API 소켓에는 새 메서드가 없다. 바꾸는 요청은 사용자 활성화를 소비할 때만. 녹화 프레임은 데이터 소스 요청 필터 `frame/…`가 같은 통로로 받아 캐시 없이 내준다. 업스트림 패치 `pegboard-ui.patch` 하나가 확장 프로그램의 열기(`PrepareURLForNavigation`)와 화면 찍기(`IsCapturableURL`)를 `chrome://feedback`과 같이 막는다(10줄 이하). 재생 보기 스크립트는 하나(`replay_view.js`)를 Pegboard 화면과 순정 모드의 루프백 재생 페이지가 함께 쓴다.

**Tech Stack:** Chromium `156.0.8078.129`(또는 그때 주 트리의 판) C++·GN/ninja, `content::WebUIConfig`/`WebUIController`/`WebUIDataSource`/`WebUIMessageHandler`, `Pegboard` CDP 도메인(PDL, `crdtp`), 순수 JS 모듈·CSS(외부 자원 없음, 신뢰 타입), Rust(`pegboard-core`의 새 `ui` 모듈, `toml_edit`), Rust e2e(시험이 파이프 주인인 포크 픽스처, 브라우저 쪽 시험 훅), 3c의 `release.sh`, 3d의 `remote-test.sh`.

**Spec:** [2026-12-04-phase3-3-builtin-ui-design.md](./2026-12-04-phase3-3-builtin-ui-design.md). 앞 문서: [3-2 설계](./2026-12-03-phase3-2-bookmark-profiles-design.md)와 [3-2 계획](./2026-12-03-phase3-2-bookmark-profiles.md), [3d 계획](./2026-12-02-phase3d-rebase.md), [3b 설계](./2026-11-25-phase3b-browser-ui-design.md), [2b 설계](./2026-11-17-phase2b-recording-design.md), [browser/README.md](../../browser/README.md).

## Global Constraints

- **3-2가 먼저 `main`에 병합되어 있어야 Chromium 작업(3~6, 8~12)을 시작한다**(설계 U30). 이 브랜치를 그 `main` 위로 다시 얹고, `patches/series`에서 `pegboard-ui.patch`는 `pegboard-bookmark-sets.patch` 뒤에 둔다. Rust만 고치는 작업 1·2·7은 3-2 병합 전에 해도 된다(작업 7의 화면 쪽 시험은 작업 6 뒤).
- 설계 2절의 실패 조건이 하나라도 생기면 그 작업은 끝난 것이 아니다: 에이전트·시크릿·게스트 프로필에서 WebUI, 웹 페이지·확장·에이전트 CDP가 이 화면에 닿음, 새 네트워크 리스너나 소켓 메서드, 페이지 글이 HTML로, 방문 주소를 사람 프로필에서 엶, 활성화 없는 바꾸는 요청, 브라우저에 녹화가 남음, 2b 보장 약화, 손 패치 10줄 초과(사이드 패널 따로 10줄)나 `//pegboard` 밖 새 파일, 1~3-2 보장 약화, 비밀·이름·경로가 저장소에.
- 3-2 계획 Global Constraints의 보장 목록을 약하게 만들지 않는다(그 목록이 3d 것을 포함한다: 확인 창 규칙, 시험 훅은 `pegboard_test_hooks` 빌드에만, 배포 빌드의 데몬에 `PEGBOARD_TEST_*` 없음, 업데이트 검증 키와 `Info.plist` 표, 키체인 항목 `Pegboard Safe Storage`, 사람 프로필에 에이전트 표시를 걸지 않기, 구버전 경고 규칙, 에이전트 프로필의 북마크 무영향).
- **`Pegboard` 도메인의 규칙**: 새 메서드도 소유자만(아니면 -32601), 이벤트는 소유자에게만. 도메인이 사람 프로필에 하는 일은 `openUi`(이 페이지만 연다)와 `uiRespond`/`uiNotify`(이 페이지에 데이터만 넘긴다) 둘뿐이고 PDL 머리말에 예외로 적는다.
- **3d 작업 11·12(보안 판 옮기기)가 언제나 앞선다.** 3-3 도중 새 업스트림 판이 오면 멈추고 3d 절차를 먼저 하고, 그 트리에서 3-2와 3-3 패치를 다시 얹는다. Chromium 빌드는 한 번에 하나(`target/rebase/build.lock`).
- **게시는 언제나 사용자 승인 뒤.** 깃허브 릴리스, `gh-pages` 푸시, stable 올리기는 컨트롤러가 `--dry-run` 출력과 바뀐 것 요약을 보이고 허락받은 뒤에만. 키체인 창, 설치본 확인, 사람 확인의 사람 몫은 사용자가 한다.
- **저장소에 쓰지 않는 것**: 서명 ID 이름, 팀 ID, 깃허브 소유자, Apple ID, 비밀 키, 홈 디렉터리 경로, 사용자·기기 이름, 시험 기기의 SSH 대상과 디렉터리, Chromium 트리의 실제 경로. 문서에는 "개발 기기", "시험 기기", "주 트리"로 쓴다. 기기 값은 `target/dev.env`와 환경 변수로만.
- **빌드는 언제나 `-j 8`**(`build.sh` 경유, `nice`), 도구 시간 제한에 끊기지 않게 `nohup … &`로 떼어 돌리고 로그 끝의 `== built in …`을 본다. 바꾼 `//pegboard`와 패치는 `out/Pegboard`와 `out/Release` 둘 다 증분 빌드한다(배포 쪽은 작업 9부터).
- **Chromium 작업**은 개발 기기의 주 트리에서 `browser/scripts/{apply,export,build,package-dev,budget}.sh`로 한다. 패치 커밋을 고치거나 더하기 전에 맨 끝의 생성 커밋을 빼고(`git -C <src> reset --hard HEAD~1`), 다시 만드는 것은 `apply.sh`다. 새 소스는 `pegboard` 커밋에, 업스트림 수정은 제목이 `pegboard-ui.patch`(작업 10은 `pegboard-side-panel.patch`)인 커밋 하나에.
- **개발 기기에서 브라우저를 켜지 않는다.** 실제 브라우저 시험은 시험 기기의 GUI 세션에서 `browser/scripts/remote-test.sh`로: 화면 잠금 풀림(잠겨 있으면 사용자에게 부탁), 원격 데스크톱 연결 끊음, 남은 Pegboard 인스턴스 끔, 클립보드에 서식 없는 글, `--test-threads=1`, 끝나면 남은 agent-browser 정리. SSH로 직접 띄우지 않고 GUI 세션의 터미널을 거친다. 개발 빌드를 띄우는 시험은 언제나 `--use-mock-keychain`, 임시 사용자 데이터 디렉터리, 임시 `PEGBOARD_HOME`.
- **모든 C++ 변경과 보안 판정 줄에는 변형 확인**("이 줄을 이렇게 바꾸면 시험 X가 실패한다")을 적고 컨트롤러가 증분 빌드해 시험 기기에서 확인한다. 업스트림 패치의 줄은 하나도 빠짐없이 변형 확인에 묶인다. 여러 변형은 한 빌드에 묶어도 되지만 변형마다 실패하는 시험이 따로 보여야 한다.
- **패치 예산**: 3-2 끝 25개 파일, 197줄. 3-3 증가 **10줄 이하**(어림 약 4), 사이드 패널 **따로 10줄 이하**. `budget.sh`가 넘기면 멈추고 보고한다. 패치 머리말에 목적과 건드리는 업스트림 파일을 적는다.
- **검토**: 작업 3·4·5는 구현 검토와 따로 **보안 검토**(누가 닿나, 데이터가 어디 남나, 한도, 활성화). 작업 1·7은 2b 보장(끈 도메인, 가린 값)을 보는 가벼운 검토.
- 문서는 한국어. 커밋 메시지는 영어, 끝에 `Co-Authored-By: <구현한 모델 이름> <noreply@anthropic.com>`. 푸시와 main 병합은 컨트롤러가 한다.

## Review Focus

설계가 암시하지만 시험이 놓치기 쉬운 것. 각 줄의 시험은 괄호 안 작업에 넣었다.

1. **닿는 길의 빈칸.** 설계 5.8 표의 칸마다 시험이 있다: 에이전트 프로필(`agent_profile_gets_no_webui`, 작업 3), 시크릿·게스트(작업 3), 웹 페이지(`web_page_cannot_open_frame_or_fetch_the_page`, 작업 4), 확장(작업 5), 에이전트 CDP(`agent_session_cannot_*`, 작업 4), 소켓(`socket_does_not_offer_ui_methods`, 작업 2).
2. **목록이 둘.** 브라우저의 메서드 목록과 데몬의 목록이 같고, 바꾸는 요청 표시(★)도 같다. 한쪽에만 있는 메서드가 없다(`method_lists_match`, 작업 3).
3. **활성화.** 바꾸는 요청은 활성화가 없으면 브라우저에서 멈추고 데몬에 가지 않는다. 한 번의 클릭으로 두 번 보낼 수 없다(`one_gesture_sends_one_change`, 작업 3).
4. **글은 글.** 세션 이름, 주소, 오류, 콘솔 글, 사람 개입의 `what`이 모든 탭에서 글로만 들어가고, 신뢰 타입 CSP가 실제 응답 머리에 있다. 세션 이름이 머리줄·단추를 흉내 내지 못한다(작업 3, 6).
5. **남지 않음.** 모든 응답에 `no-store`, 탭 제목은 언제나 "Pegboard", 방문 기록에 `chrome://pegboard`가 없다(작업 3, 6).
6. **2b 판정 바꿈.** 경계(`< at`)를 바꿔도 끈 도메인의 프레임이 어떤 판정에서도 나오지 않는다. 늦은 직후 프레임은 문이 연 뒤의 것뿐이다(작업 1).
7. **데몬 재시작과 한도.** 소유자가 떠나면 대기 요청이 모두 끝나고, 늦은 답·모르는 번호·너무 큰 답은 버려진다(작업 3).
8. **시험 훅이 배포 빌드에.** 배포 프레임워크에 `PEGBOARD_TEST_UI_` 문자열이 없다(작업 9).
9. **포크의 리스너.** 포크 모드 데몬이 세션 프록시 말고 듣지 않는다(작업 8).

## 파일 구조

| 파일 | 할 일 | 작업 |
|---|---|---|
| `crates/pegboard-core/src/recording/replay/model.rs` | 경계 `< at`, 늦은 직후 프레임, `tabInfo`, `visits` | 1 |
| `browser/pegboard/webui/resources/replay_view.js` | 공유 재생 보기(ES 모듈): 이름 한 번, 표시 줄 나누기, 탭 이름 | 1, 6 |
| `crates/pegboard-core/src/recording/replay/{mod.rs,assets/*}` | 루프백 페이지가 `replay_view.js`를 내주고 쓰게 | 1 |
| `crates/pegboard-core/src/ui/{mod.rs,methods.rs,settings.rs,history.rs}` | 화면 통로: 메서드 목록, 처리, 알림, 설정 쓰기, 지난 결정 | 2, 7 |
| `crates/pegboard-core/src/bridge/domain.rs`, `daemon.rs`, `service.rs` | `serve_ui` 시작, `openUi`, 포크에서 재생 서버 안 띄움 | 2, 8 |
| `crates/pegboard-protocol/src/lib.rs` | `ConfirmBy::Ui`(`"ui"`) | 2 |
| `crates/pegboard-core/src/recording/{config.rs,recorder.rs,screen.rs,retention.rs}` | 설정을 지금 값으로 읽기, 끄는 도메인 추가를 열린 탭에 곧바로 | 7 |
| `crates/pegboard-cli/src/main.rs` | `recording open`의 포크 출력 | 8 |
| `browser/pegboard/devtools/pegboard_protocol.pdl`, `pegboard_handler.{h,cc}` | `uiRequest`, `uiRespond`, `uiNotify`, `openUi`, 소유자 알림 | 3, 4 |
| `browser/pegboard/webui/BUILD.gn`, `embed_resources.py` | 타깃, 리소스를 C++ 배열로 | 3 |
| `browser/pegboard/webui/pegboard_ui_config.{h,cc}`, `pegboard_ui.{h,cc}` | config(U3), 컨트롤러, 데이터 소스(CSP, 요청 필터) | 3 |
| `browser/pegboard/webui/ui_broker.{h,cc}`, `ui_handler.{h,cc}`, `pegboard_ui_methods.h` | 중계, 메시지 처리, 메서드 목록 | 3 |
| `browser/pegboard/webui/open_ui.{h,cc}`, `menu_mac.mm` | 여는 함수, 앱 메뉴 항목 | 4 |
| `browser/pegboard/webui/test_commands.{h,cc}`, `browser/pegboard/ui/test_hooks.{h,cc}` | `PEGBOARD_TEST_UI_*`(시험 훅 빌드에만) | 4 |
| `browser/pegboard/webui/resources/{index.html,app.js,app.css,*.svg}` | 화면(작업 3은 뼈대, 작업 6에서 전부) | 3, 6 |
| `browser/pegboard/browser_parts/main_parts.cc`, `BUILD.gn` | config 등록, 메뉴 | 3, 4 |
| `browser/pegboard/BUILD.gn` | 맨 위 설명에 `//pegboard/webui` | 3 |
| `browser/patches/pegboard-ui.patch`, `patches/series` | 확장의 열기·찍기 막기 | 5 |
| `crates/pegboard-core/tests/fixtures/ui-probe-extension/` | 시험용 확장(열기, 찍기, 스크립트, 디버거, 다시 열기 길) | 5 |
| `crates/pegboard-core/tests/e2e_webui.rs`(+ `common`의 포크 픽스처 공유) | 시험이 파이프 주인인 e2e | 3~6 |
| `crates/pegboard-cli/tests/e2e_ui_daemon.rs` | 실제 데몬과 포크 e2e(시험 훅) | 4, 6, 7 |
| `crates/pegboard-core/tests/e2e_replay.rs`, `crates/pegboard-cli/tests/e2e_recording.rs`, `crates/pegboard-core/tests/e2e_bootstrap.rs` | 재생 고침, 설정 적용, 리스너 | 1, 7, 8 |
| `browser/patches/pegboard-side-panel.patch`, `browser/pegboard/webui/side_panel.{h,cc}` | 사이드 패널(선택) | 10 |
| `browser/rebase/watch`, `browser/scripts/rebase.sh`(호스트 충돌 한 줄), `test_rebase.sh` | 감시 | 11 |
| `docs/plans/phase3-3-notes/manual-check.md` | 사람 확인 목록과 결과 | 9 |
| `docs/spike-findings.md`, `docs/architecture.md`, `docs/roadmap.md`, `docs/phase2b-manual-checks.md`, `browser/README.md`, `README.md` | 측정과 결과 | 1~13 |

## 예산 한눈에

| 작업 | 예산(일, 사람·에이전트 시간) | 기계 시간과 기다림 |
|---|---|---|
| 1 재생 고치기(Rust, 공유 스크립트) | 1 | Chromium 빌드 없음. 시험 기기 `e2e_replay` 1~2바퀴(순정 모드) |
| 2 데몬 화면 통로(Rust) | 2 | 없음(단위 시험) |
| 3 브라우저 통로와 WebUI 뼈대 | 2.5 | 개발 증분 약 5번(첫 번은 PDL 다시 생성 10~20분 [미확인]), 시험 기기 3바퀴, 파이프 부하 측정 |
| 4 여는 길과 닿는 길 시험 | 1.5 | 개발 증분 약 3번, 시험 기기 2바퀴 |
| 5 업스트림 패치(확장) | 1 | 개발 증분 약 3번(변형 포함), 시험 기기 2바퀴 |
| 6 화면 | 3 | 개발 증분 약 5번(리소스만이면 링크), 시험 기기 3바퀴 |
| 7 설정 적용 | 1 | 개발 증분 1번, 시험 기기 1~2바퀴 |
| 8 `recording open`과 재생 서버 | 0.5 | 개발 증분 1번, 시험 기기 1바퀴 |
| 9 전체 확인과 사람 확인 | 1 | 배포 증분 1번, 표준 묶음 약 25분, 사람 확인 약 1시간(사용자) |
| 10 사이드 패널(선택, 관문) | 1.5 | 개발 증분 약 4번 |
| 11 리베이스 감시와 미리 보기 | 0.5 | 태그 받기 몇 분, 빌드 없음 |
| 12 canary | 0.5 | `release.sh` 약 5분 + 배포 증분 + 사용자 승인, 설치 확인 |
| 13 문서 | 0.5 | 없음 |
| 합계 | **약 16.5일**(사이드 패널 빼면 15일) | 증분 빌드 개발 약 22번(사이드 패널 +4)과 배포 약 3번, 빈 상태 빌드 없음. 3d 작업 11·12가 끼면 패치 판 하나에 기계 약 3시간씩 늦어진다 |

---

### Task 1: 재생 고치기 — 2b P1의 다섯 문제 (Rust와 공유 스크립트, Chromium 빌드 없음)

**Files:**
- Create: `browser/pegboard/webui/resources/replay_view.js`
- Modify: `crates/pegboard-core/src/recording/replay/model.rs`, `crates/pegboard-core/src/recording/replay/mod.rs`, `crates/pegboard-core/src/recording/replay/assets/{index.html,app.js,app.css}`, `crates/pegboard-core/tests/e2e_replay.rs`

**Interfaces:**
- Produces: `ReplayModel`에 `tab_info: Vec<TabInfo {target_id, label, first_url, opener}>`, `visits: Vec<Visit {ts, target_id, url, by: "command"|"human"|"other"}>`, `Screen::Frame`에 `late: bool`(직렬화는 참일 때만). 페이지 쪽 `ReplayView({root, loadModel, frameUrl, onError})`(ES 모듈 기본 내보내기).

- [ ] **Step 0: 재현.** P1 녹화와 같은 꼴(설계 3절 표)을 `testkit::plant`로 심어 지금 모델이 다섯 문제를 내는지 단위 시험으로 먼저 본다. R-d는 (1) 끈 도메인에 머문 명령과 (2) 끈 페이지를 떠나는 명령 + 다음 동작이 사람 탐색인 경우를 따로. 결과(어느 쪽이 사용자가 본 것과 같은 출력인지)를 보고서에 적는다(설계 7절 1의 답이 오기 전에도 둘 다 고친다).
- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
// model.rs 단위 시험
#[test] fn a_human_navigation_shows_the_page_before_it()        // R-e: 사람 개입의 before = 그 탐색 전 페이지의 마지막 프레임
#[test] fn after_ending_at_a_human_navigation_is_the_page_before() // R-d(2): 다음 동작이 사람 탐색이어도 after가 Missing이 아님
#[test] fn leaving_an_off_page_takes_the_first_frame_after()     // R-d(2): frameAfter 없음 + 시작 때 off → after = 끝난 뒤 첫 프레임, late=true, 3초 넘으면 Missing
#[test] fn a_command_staying_on_an_off_page_is_off_both_sides()  // R-d(1): before·after 모두 Off (Missing 아님)
#[test] fn the_late_frame_is_never_from_an_off_page()            // 끝난 뒤 첫 프레임이 off 표시 앞이거나 끈 주소면 쓰지 않음
#[test] fn every_tab_has_a_label_that_is_not_its_id()            // R-a: 탐색 기록 없는 첫 탭, 뒤에 첫 탐색, 팝업 → 호스트 / "탭 n" / "팝업 · 호스트"
#[test] fn visits_list_navigations_with_who()                    // visits: 명령 구간 안 = command, 사람 개입 항목과 같은 시각 = human
#[test] fn frame_at_rules()                                      // 기존 시험: 바뀐 기대 줄마다 주석으로 이유
```

```rust
// e2e_replay.rs (순정 모드, 시험 기기)
#[test] #[ignore] fn action_names_are_not_doubled()             // R-b: args에 명령이 있는 줄 "click #btn", 없는 줄(형식 1) "click @e1"
#[test] #[ignore] fn incident_marks_never_overlap()             // R-c: 같은 초의 ✗⛔👤 셋, 1초 안 열 개 → 표시 상자가 겹치지 않음, "+n" 묶음, 누르면 목록
#[test] #[ignore] fn tab_buttons_never_show_an_id()             // R-a: 모든 단추 글·title에 32자 16진수 없음
#[test] #[ignore] fn human_click_before_is_a_frame()            // R-e: 👤를 누르면 그림이 보임
#[test] #[ignore] fn leaving_an_off_page_shows_a_late_after()   // R-d(2): "직후 캡처 없음 · <시각>의 화면"
#[test] #[ignore] fn replay_view_is_one_module()                // 페이지가 replay_view.js를 모듈로 불러 씀(서버가 그 파일을 내줌)
```

- [ ] **Step 2: `cargo test -p pegboard-core recording::replay` 실패 확인.**
- [ ] **Step 3: 구현.** 판정은 `model.rs`(설계 5.7), 그리기는 `replay_view.js`. 루프백 서버는 `include_str!`로 `replay_view.js`를 `/r/<토큰>/replay_view.js`에 내주고(`Content-Type: text/javascript`, 기존 CSP·`no-store` 그대로), `app.js`는 `ReplayView`에 `fetch('data')`와 `frames/<이름>`을 넘기는 얇은 시작 코드가 된다.
- [ ] **Step 4: `cargo test --workspace`, `cargo clippy --workspace --tests -- -D warnings`, `cargo fmt --check`, 시험 기기에서 `e2e_replay`(순정 모드).** 변형:
  - 경계를 `<= at`로 되돌리면 → `a_human_navigation_shows_the_page_before_it`, `after_ending_at_a_human_navigation_is_the_page_before`, `human_click_before_is_a_frame` 실패.
  - 늦은 직후 프레임에서 off 검사를 빼면 → `the_late_frame_is_never_from_an_off_page` 실패.
  - `describe`를 원래대로 → `action_names_are_not_doubled` 실패.
  - 줄 나누기를 빼면 → `incident_marks_never_overlap` 실패.
  - 탭 이름의 ID 대체를 되살리면 → `tab_buttons_never_show_an_id` 실패.
- [ ] **Step 5: 가벼운 검토**(끈 도메인 프레임이 새로 보이는 길, 가린 값). **Step 6: 커밋** `fix(recording): replay shows the page before a person's navigation, tab names, single action names, separate incident marks`

**예산:** 1일. Chromium 빌드 없음.

---

### Task 2: 데몬 화면 통로 (Rust, `pegboard-core/src/ui`)

**Files:**
- Create: `crates/pegboard-core/src/ui/{mod.rs,methods.rs,settings.rs,history.rs}`
- Modify: `crates/pegboard-core/src/lib.rs`, `bridge/domain.rs`(`serve_ui` 시작 자리), `daemon.rs`, `service.rs`(통로가 부를 내부 함수 공개), `confirm/mod.rs`(`by: Ui`), `crates/pegboard-protocol/src/lib.rs`, `Cargo.toml`(`toml_edit`, 이미 잠금 파일에 있는 판)

**Interfaces:**
- Produces: 설계 5.2의 메서드 표(`overview`, `recordings.*`, `confirmations.*`, `sessions.*`, `settings.*`), `ui::METHODS: &[(&str, Change)]`, `serve_ui(control: CdpConn, service: Weak<Service>) -> JoinHandle<()>`, 알림 묶음기.
- 이 작업에서 `settings.set`은 **파일에 쓰고 판을 돌려줄 뿐** 적용하지 않는다(적용은 작업 7). `openUi`와 재생 서버 끄기는 작업 8.

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
// ui 단위 시험 (link::fake의 FakeBrowser로 제어 연결 흉내)
#[tokio::test] async fn each_request_gets_exactly_one_answer()      // uiRequest 3개(동시) → uiRespond 3개, requestId 짝
#[tokio::test] async fn unknown_methods_are_refused()               // "session.create", "command.exec", "" → error bad_params/unknown
#[tokio::test] async fn requests_from_other_sessions_are_ignored()  // sessionId가 붙은 uiRequest 이벤트는 처리하지 않음
#[tokio::test] async fn at_most_eight_run_at_once()                 // 20개 → 동시 실행 최대 8
#[tokio::test] async fn frame_names_are_checked()                   // "../x", "T/1.png", 링크 → not_found; 맞는 이름 → data
#[tokio::test] async fn answers_over_the_limit_are_errors()         // 32 MiB 넘는 모델, 8 MiB 넘는 프레임 → too_large
#[tokio::test] async fn notifications_are_batched()                 // 50ms 간격 바뀜 5번 → uiNotify 1번, 주제 합
#[tokio::test] async fn respond_from_the_page_is_logged_by_ui()     // confirmations.respond → 명령 결과와 기록에 confirmed.by "ui"
#[test] fn settings_set_keeps_other_tables_and_comments()           // [browser], 주석, 키 순서 보존
#[test] fn settings_set_refuses_a_changed_file()                    // expectedVersion 다름 → conflict, 파일 그대로
#[test] fn settings_set_checks_like_startup()                       // max_age_days 0, 음수 GB, 잘못된 도메인 → bad_params(시작 때 검사와 같은 함수)
#[test] fn settings_file_is_written_atomically_and_owner_only()     // 임시 파일 + 이름 바꾸기, 0600, 링크면 거부
#[test] fn history_lists_confirm_outcomes_newest_first()            // 녹화 셋의 confirm 줄 → 시각 역순, 200개 한도, 캐시가 수정 시각으로 갱신
// api_server.rs
#[tokio::test] async fn socket_does_not_offer_ui_methods()          // 소켓으로 "recordings.get", "overview" → unknown method
```

- [ ] **Step 2: `cargo test -p pegboard-core ui::` 실패 확인.**
- [ ] **Step 3: 구현.** `serve_ui`는 `serve_confirmations`처럼 제어 연결 이벤트를 듣는다. 처리 함수는 `Service`의 내부 함수를 부른다(코어 API 디스패치를 거치지 않는다: 소켓의 메서드 표가 바뀌지 않게). 지난 결정은 `history.rs`(녹화 디렉터리마다 `actions.jsonl` 수정 시각으로 캐시). `ConfirmBy::Ui` 추가(직렬화 `"ui"`, CLI·MCP 출력 "confirmed by ui").
- [ ] **Step 4: `cargo test --workspace`, clippy, fmt.** 변형:
  - 메서드 검사를 빼면 → `unknown_methods_are_refused` 실패.
  - `sessionId` 붙은 이벤트도 처리하면 → `requests_from_other_sessions_are_ignored` 실패.
  - 프레임 이름 검사를 빼면 → `frame_names_are_checked` 실패.
  - 소켓 디스패치에 `ui` 메서드를 이어 붙이면 → `socket_does_not_offer_ui_methods` 실패.
  - 판 확인을 빼면 → `settings_set_refuses_a_changed_file` 실패.
- [ ] **Step 5: 커밋** `feat(core): the built-in page's channel — ui methods over the Pegboard domain, settings file, past decisions`

**예산:** 2일. 단위 시험만.

---

### Task 3: 브라우저 통로와 WebUI 뼈대 (C++, `//pegboard`만, 업스트림 0줄)

**Files:**
- Create: `browser/pegboard/webui/{BUILD.gn,embed_resources.py,pegboard_ui_config.h,pegboard_ui_config.cc,pegboard_ui.h,pegboard_ui.cc,ui_broker.h,ui_broker.cc,ui_handler.h,ui_handler.cc,pegboard_ui_methods.h}`, `browser/pegboard/webui/resources/{index.html,app.js,app.css}`(뼈대: 연결 상태와 `overview` 결과를 글로), `crates/pegboard-core/tests/e2e_webui.rs`
- Modify: `browser/pegboard/devtools/pegboard_protocol.pdl`, `pegboard_handler.{h,cc}`, `devtools/BUILD.gn`, `browser/pegboard/browser_parts/main_parts.cc`, `browser_parts/BUILD.gn`, `browser/pegboard/BUILD.gn`

**Interfaces:**
- Produces: 설계 5.1의 PDL, 5.3의 `UiBroker`(`Get()`, `Request`, `OnRespond`, `OnNotify`, `SetOwner`/`ClearOwner`, `AddPage`/`RemovePage`), 5.4의 `PegboardUIConfig`, `PegboardUI`, `UiHandler`. 페이지 쪽: `sendWithPromise('request', method, paramsJson)`, 리스너 `pegboard-changed`, `pegboard-connection`. 몸통 `document.body.dataset.ready = "true"`, `dataset.connected`.

- [ ] **Step 0: 조사 고정.** (1) `PreProfileInit`에서 `AddWebUIConfig`가 되는지와 프로필 예열이 사람 프로필에서 이 페이지를 미리 만드는지(설계 6절 7). (2) PDL `binary`가 생성 코드에서 `protocol::Binary`로 오는지. (3) `chrome.send`로 온 메시지 처리 중 `ConsumeTransientUserActivation()`이 클릭 직후 참인지(설계 6절 4, 시험 1 바퀴로 확인). (4) 데이터 소스 응답에 `Cache-Control: no-store`가 붙는지(안 붙으면 요청 필터 응답에 넣는 길). 결과를 보고서에, 틀린 것은 설계 그 자리에 "처음 제안은 …".
- [ ] **Step 1: 실패하는 시험을 쓴다.** (시험이 파이프 주인: `e2e_domain.rs`의 `Fork` 픽스처를 `common`으로 옮겨 함께 쓴다. 사람 프로필 탭은 `Target.createTarget`, 에이전트 프로필은 `Pegboard.openProfileWindow` 뒤 그 컨텍스트로 `Target.createTarget`.)

```rust
#[tokio::test] #[ignore] async fn page_opens_in_a_person_profile()           // Default에서 chrome://pegboard → ready, chrome.send 있음
#[tokio::test] #[ignore] async fn agent_profile_gets_no_webui()              // PegboardAgent에서 → 오류 페이지, chrome.send 없음, uiRequest 없음
#[tokio::test] #[ignore] async fn incognito_and_guest_get_no_webui()         // 사람 프로필의 시크릿 창(두 번째 실행 `--incognito`), Target.createBrowserContext의 임시 컨텍스트, 게스트(`--guest`) → 같음
#[tokio::test] #[ignore] async fn request_reaches_the_owner_and_returns()    // overview → uiRequest(method, params) → uiRespond(result) → 페이지에 글로 보임
#[tokio::test] #[ignore] async fn browser_refuses_methods_off_its_list()     // 페이지에서 chrome.send('request',[id,'session.create','{}']) → reject, uiRequest 없음
#[tokio::test] #[ignore] async fn method_lists_match()                       // 데몬의 ui::METHODS(시험이 링크해 읽음)를 페이지에서 하나씩 → 모두 uiRequest로 옴, ★표시 같음
#[tokio::test] #[ignore] async fn changes_need_a_gesture()                   // ★메서드: userGesture 없이 → reject("needs a click"), 있으면 uiRequest
#[tokio::test] #[ignore] async fn one_gesture_sends_one_change()             // 한 번의 userGesture 평가에서 ★ 둘 → 첫째만
// (작업 1·2·7 검토 M6) 데몬은 ★요청의 사용자 활성화를 따로 보지 않는다(브라우저의 검사에만 기댄다): 위 둘이 그 유일한 방어를 고정하므로 반드시 넣는다
#[tokio::test] #[ignore] async fn only_the_owner_may_answer_or_notify()      // 두 번째 세션의 uiRespond/uiNotify/openUi → -32601
#[tokio::test] #[ignore] async fn late_unknown_and_oversized_answers_are_dropped() // 시간 넘긴 뒤 답, 없는 번호, 32 MiB 넘는 result → 페이지는 timeout/too_large
#[tokio::test] #[ignore] async fn oversized_params_never_leave_the_browser() // 64 KiB 넘는 paramsJson → reject, uiRequest 없음
#[tokio::test] #[ignore] async fn pending_requests_end_when_the_owner_goes() // 답하지 않고 소유 세션 떼기 → reject daemon_unavailable, dataset.connected=false
#[tokio::test] #[ignore] async fn a_new_owner_reconnects_the_page()          // 새 세션 claim → pegboard-connection true → 페이지가 overview 다시
#[tokio::test] #[ignore] async fn notify_passes_known_topics_only()          // uiNotify ["sessions","x"] → 페이지는 ["sessions"]
#[tokio::test] #[ignore] async fn frames_load_by_well_formed_names_only()    // <img src="frame/r_…/T/000001.jpg"> → uiRequest recordings.frame → data → naturalWidth>0; "frame/../x" → uiRequest 없음
#[tokio::test] #[ignore] async fn every_response_has_the_csp_and_no_store()  // Network.responseReceived: 문서·스크립트·프레임 모두 CSP(trusted-types, frame-ancestors 'none', connect-src 'none')와 no-store
#[tokio::test] #[ignore] async fn page_text_never_becomes_html()             // overview 세션 이름 = EVIL → window.pwned 없음, 글 그대로
#[tokio::test] #[ignore] async fn title_is_always_pegboard()                 // 어떤 답에도 document.title == "Pegboard"
```

- [ ] **Step 2: `cargo test -p pegboard-core --test e2e_webui --no-run`, 브라우저 없이 SKIPPED 꼴 확인.**
- [ ] **Step 3: 트리에서 구현한다**(생성 커밋을 뺀 뒤 `pegboard` 커밋에, `apply.sh`로 다시). `//pegboard/webui`는 `//pegboard/browser_parts`처럼 `check_includes = false`, `public_deps = [ "//chrome/browser:browser_public_dependencies" ]`. 리소스는 `embed_resources.py` 액션이 `resources.h`(이름 → 바이트, MIME)로. 개발 빌드 증분(떼어 돌림, `-j 8`). 첫 빌드 시간을 잰다(PDL 다시 생성).
- [ ] **Step 4: `package-dev.sh`, 시험 기기에서 `remote-test.sh <앱>`으로 `e2e_webui`.** 기대: PASS. **파이프 부하 측정**(설계 6절 1): 시험이 데몬 노릇을 하며 (a) 프레임 400 KB를 100번 왕복, (b) 모델 JSON 5 MB·20 MB 왕복의 시간, (c) 같은 동안 같은 파이프의 다른 세션에서 `Runtime.evaluate` 1+1 왕복 시간 중앙값·최대. spike-findings에 적는다. 변형:
  - `IsWebUIEnabled`가 에이전트 디렉터리를 보지 않으면 → `agent_profile_gets_no_webui` 실패.
  - OTR 검사를 빼면 → `incognito_and_guest_get_no_webui` 실패.
  - 브라우저 쪽 메서드 검사를 빼면 → `browser_refuses_methods_off_its_list` 실패.
  - 활성화 소비를 빼면 → `changes_need_a_gesture` 실패. `Consume` 대신 `Has`로 → `one_gesture_sends_one_change` 실패.
  - `UiRespond`의 소유자 검사를 빼면 → `only_the_owner_may_answer_or_notify` 실패.
  - 소유자 떠남에서 대기 요청을 그대로 두면 → `pending_requests_end_when_the_owner_goes` 실패.
  - 프레임 경로 꼴 검사를 빼면 → `frames_load_by_well_formed_names_only` 실패.
  - CSP 덮어쓰기에서 `trusted-types`를 빼면 → `every_response_has_the_csp_and_no_store` 실패.
- [ ] **Step 5: 보안 검토**(5.8 표의 칸, 한도, 소유자 바뀜, 활성화). **Step 6: `export.sh`, `budget.sh`(그대로 197줄이어야 한다), 커밋** `feat(browser): chrome://pegboard skeleton — person profiles only, the ui channel over the Pegboard domain`

**예산:** 2.5일. 개발 증분 약 5번, 시험 기기 3바퀴.

---

### Task 4: 여는 길과 닿는 길 시험 (C++ `//pegboard`, Rust e2e)

**Files:**
- Create: `browser/pegboard/webui/{open_ui.h,open_ui.cc,menu_mac.mm,test_commands.h,test_commands.cc}`, `crates/pegboard-cli/tests/e2e_ui_daemon.rs`
- Modify: `pegboard_handler.cc`(`OpenUi`), `ui_handler.cc`(`showSession`, `copy`), `browser/pegboard/ui/test_hooks.{h,cc}`, `main_parts.cc`(메뉴), `crates/pegboard-core/tests/e2e_webui.rs`

**Interfaces:**
- Produces: `pegboard::OpenPegboardUI(std::string_view path)`(설계 U23), 앱 메뉴 "Pegboard 열기", `Pegboard.openUi`, 시험 훅 `PEGBOARD_TEST_UI_COMMANDS`/`LOG`(`open`, `eval`, `tabs`, `state`, 설계 5.9).

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
// e2e_webui.rs (시험이 파이프 주인)
#[tokio::test] #[ignore] async fn open_ui_opens_in_the_person_window()        // 앞 창이 에이전트 창일 때 openUi "" → 사람 창에 새 탭, 에이전트 창 탭 수 그대로
#[tokio::test] #[ignore] async fn open_ui_accepts_only_its_paths()            // "../x", "http://a", "recordings/x", "settings?x" → -32000, 탭 없음
#[tokio::test] #[ignore] async fn open_ui_reuses_the_tab()                    // 같은 경로 두 번 → 탭 하나
#[tokio::test] #[ignore] async fn web_page_cannot_open_frame_or_fetch_the_page() // 사람 프로필 웹 페이지: a.click()(userGesture), location, window.open, <iframe>, fetch, <img> → chrome://pegboard 커밋 없음, fetch 거부, img error
#[tokio::test] #[ignore] async fn show_session_focuses_agent_tabs_only()      // sessions.tabs 답에 사람 탭 ID → 아무 일 없음; 에이전트 탭 ID → 그 탭이 활성
#[tokio::test] #[ignore] async fn copy_needs_a_gesture_and_a_short_text()     // 활성화 없음 → 거부, 4 KiB 넘음 → 거부
```

```rust
// e2e_ui_daemon.rs (실제 데몬 + 포크, 시험 훅)
#[test] #[ignore] fn agent_cannot_open_the_page()                 // pegboard open chrome://pegboard → 거부(argv·주소 규칙); 세션 프록시로 Page.navigate → tabs: 그 탭 webui=false
#[test] #[ignore] fn agent_session_cannot_see_the_page_target()   // 사람 창에 chrome://pegboard 열린 채 프록시의 Target.getTargets → 없음, attachToTarget(그 ID) → 거부
#[test] #[ignore] fn agent_session_cannot_call_ui_methods()       // 프록시로 Pegboard.uiRespond / openUi → 거부
#[test] #[ignore] fn the_page_reads_the_real_daemon()             // 시험 훅 open "" → eval: 세션 목록에 만든 세션 ID
#[test] #[ignore] fn menu_item_opens_the_page()                   // 시험 훅이 메뉴 항목 동작을 부름 → 사람 창에 탭
```

- [ ] **Step 2: 실패 확인(작업 3 앱으로 돌리면 이 시험들이 실패한다).**
- [ ] **Step 3: 구현.** 메뉴는 `updater_mac.mm`의 `AppMenu()`와 같은 길(그 함수를 `//pegboard/ui/platform`으로 옮겨 함께 쓴다). 시험 훅 명령은 `#if BUILDFLAG(PEGBOARD_TEST_HOOKS)` 안에만.
- [ ] **Step 4: 시험 기기에서 `e2e_webui`, `e2e_ui_daemon`.** 변형:
  - `OpenUi` 경로 검사를 빼면 → `open_ui_accepts_only_its_paths` 실패.
  - 여는 창 고르기에서 에이전트 프로필을 빼지 않으면 → `open_ui_opens_in_the_person_window` 실패.
  - `showSession`의 에이전트 탭 검사를 빼면 → `show_session_focuses_agent_tabs_only` 실패.
  - (참고) `agent_cannot_open_the_page`, `web_page_cannot_open_frame_or_fetch_the_page`는 업스트림·기존 방어를 고정하는 시험이라 3-3의 줄로 변형하지 않는다. 대신 작업 3의 `agent_profile_gets_no_webui` 변형 빌드로 돌려 `agent_cannot_open_the_page`의 "webui=false" 단언이 실패하는지 본다.
- [ ] **Step 5: 보안 검토. Step 6: `export.sh`, `budget.sh`(197 그대로), 커밋** `feat(browser): open the Pegboard page from the app menu and the daemon; tests of who cannot reach it`

**예산:** 1.5일. 개발 증분 약 3번, 시험 기기 2바퀴.

---

### Task 5: 업스트림 패치 — 확장 프로그램은 열지도 찍지도 못한다 (`pegboard-ui.patch`)

**Files:**
- Create: `browser/patches/pegboard-ui.patch`, `crates/pegboard-core/tests/fixtures/ui-probe-extension/{manifest.json,worker.js}`
- Modify: `browser/patches/series`, `crates/pegboard-core/tests/e2e_webui.rs`

**Interfaces:**
- 패치(설계 5.5): `chrome/browser/extensions/extension_tab_util.cc`의 `PrepareURLForNavigation` 피드백 조건, `chrome/common/extensions/chrome_extensions_client.cc`의 `IsCapturableURL` 피드백 조건에 `|| url.host() == "pegboard"`. **10줄 이하**. 넘으면 멈추고 보고한다.
- 시험 확장(MV3, 권한 `tabs`, `scripting`, `debugger`, `activeTab`, `<all_urls>`): 서비스 워커가 `globalThis.probe(name)`으로 시도하고 결과(성공·오류 글)를 돌려준다. 시험은 파이프로 워커 타깃에 붙어 `Runtime.evaluate`로 부른다.

- [ ] **Step 0: 조사.** 156에서 `--load-extension`이 개발 빌드에 되는지(`DisableLoadExtensionCommandLineSwitch` 기능을 끄는 인자 필요 여부) [미확인], `devtools_page` 확장의 `inspectedWindow.eval`이 `chrome://` 페이지에서 막히는지(설계 6절 3) 소스로 읽는다.
- [ ] **Step 1: 실패하는 시험을 쓴다**(패치 전 앱에서 처음 둘이 실패해야 한다).

```rust
#[tokio::test] #[ignore] async fn extension_cannot_open_the_page()            // tabs.create, tabs.update(다른 탭), windows.create → 오류, chrome://pegboard 탭 없음
#[tokio::test] #[ignore] async fn extension_cannot_capture_the_page()         // Pegboard 화면이 앞 탭일 때 tabs.captureVisibleTab → 오류
#[tokio::test] #[ignore] async fn extension_cannot_script_or_debug_the_page() // scripting.executeScript, debugger.attach → 오류 (업스트림 고정)
#[tokio::test] #[ignore] async fn extension_reopen_paths_change_nothing()     // tabs.duplicate/reload/goBack로 다시 열린 화면: 결과를 적고(설계 6절 2), 활성화 없는 ★요청이 데몬에 가지 않음
```

- [ ] **Step 2: 생성 커밋을 빼고 패치 커밋을 만든다(`pegboard-ui.patch`, `series`에서 `pegboard-bookmark-sets.patch` 뒤), `apply.sh`, 증분 빌드, `budget.sh`.**
- [ ] **Step 3: 시험 기기.** 변형(줄마다, 한 빌드에 둘을 묶어도 실패가 따로 보이게):
  - `extension_tab_util.cc` 줄을 되돌리면 → `extension_cannot_open_the_page` 실패.
  - `chrome_extensions_client.cc` 줄을 되돌리면 → `extension_cannot_capture_the_page` 실패.
- [ ] **Step 4: 보안 검토**(확장의 다른 길: `tabCapture`, `pageCapture`, `desktopCapture`, `devtools_page`. 막히지 않는 길은 남는 위험으로 적는다). **Step 5: `export.sh`, 커밋** `feat(browser): extensions can neither open nor capture chrome://pegboard (pegboard-ui.patch)`

**예산:** 1일. 개발 증분 약 3번, 시험 기기 2바퀴.

---

### Task 6: 화면 — 지금, 기록, 확인, 설정 (리소스, 작은 C++)

**Files:**
- Modify: `browser/pegboard/webui/resources/{index.html,app.js,app.css}`, `replay_view.js`, 아이콘 SVG 몇, `crates/pegboard-core/tests/e2e_webui.rs`, `crates/pegboard-cli/tests/e2e_ui_daemon.rs`

**Interfaces:**
- 설계 5.6의 네 탭과 기록 상세. 경로 `/`, `/recordings`, `/recordings/<id>`, `/confirmations`, `/settings`(`history.pushState`, 뒤로 가기). 시험용 표식: 탭마다 `data-view`, 카드마다 `data-session`/`data-confirm`/`data-recording`, `document.body.dataset.ready`.

- [ ] **Step 1: 실패하는 시험을 쓴다.** (`e2e_webui`는 시험 데몬이 답을 만든다: `recordings.get`은 심은 녹화에 `model::build`를 불러 그대로 답한다.)

```rust
// e2e_webui.rs
#[tokio::test] #[ignore] async fn now_lists_sessions_and_pending_confirmations()
#[tokio::test] #[ignore] async fn a_session_name_cannot_pose_as_the_header()      // 이름 "» (s_aaaaaaaa) · 프로필 Default «" → ID 줄은 데몬의 ID, 이름은 흐린 둘째 줄, 특수 문자 바뀜
#[tokio::test] #[ignore] async fn confirmation_buttons_answer_with_a_click()      // 클릭(userGesture) → confirmations.respond {answer}
#[tokio::test] #[ignore] async fn recordings_filter_and_open()                    // 실패만·keep만·글 거르기, 누르면 /recordings/<id>
#[tokio::test] #[ignore] async fn recording_detail_starts_at_the_first_incident() // 2b 규칙 그대로
#[tokio::test] #[ignore] async fn replay_fixes_hold_in_the_page()                 // 작업 1의 R-a~R-e 시험 넷을 이 화면에서
#[tokio::test] #[ignore] async fn visited_pages_are_text_with_copy()              // a 요소 없음, 복사 단추 → copy 메시지
#[tokio::test] #[ignore] async fn keep_and_delete_need_a_click()
#[tokio::test] #[ignore] async fn settings_round_trip_and_conflict()              // 읽기 → 고침 → 저장(클릭) → settings.set {expectedVersion}; conflict 답 → 다시 읽으라는 글
#[tokio::test] #[ignore] async fn disconnected_banner_and_recovery()
#[tokio::test] #[ignore] async fn a_running_recording_refreshes_while_visible()   // 2초마다 recordings.get, 숨기면 멈춤
#[tokio::test] #[ignore] async fn no_link_or_html_from_daemon_text_anywhere()     // 모든 탭에 EVIL 글 → pwned 없음, a[href^=http] 없음
```

```rust
// e2e_ui_daemon.rs (실제 데몬)
#[test] #[ignore] fn a_real_session_appears_and_closes_from_the_page()
#[test] #[ignore] fn a_real_confirmation_answered_from_the_page_is_by_ui()   // upload 묻기 → 화면에서 허용 → 명령 성공, confirmed.by "ui", 확인 창 닫힘
#[test] #[ignore] fn a_real_recording_replays_in_the_page()                 // 명령 몇 개 뒤 /recordings/<id>, 그림 로드
#[test] #[ignore] fn the_page_is_not_in_history()                          // 브라우저를 끈 뒤 사람 프로필 History DB에 chrome://pegboard 없음
```

- [ ] **Step 2: 실패 확인. Step 3: 구현**(모든 글은 `textContent`, 요소는 `document.createElement`. 문구 한국어). **Step 4: 시험 기기.** 변형:
  - 세션 카드에서 이름을 머리줄에 넣으면 → `a_session_name_cannot_pose_as_the_header` 실패.
  - 방문한 주소를 `a href`로 → `visited_pages_are_text_with_copy`, `no_link_or_html_from_daemon_text_anywhere` 실패.
  - 한 곳을 `innerHTML`로 → CSP가 막아 그 탭이 그려지지 않음 → `no_link_or_html_from_daemon_text_anywhere` 실패(신뢰 타입이 살아 있다는 확인).
- [ ] **Step 5: 커밋** `feat(browser): the Pegboard page — sessions, recordings with replay and visited pages, confirmations, settings`

**예산:** 3일. 개발 증분 약 5번, 시험 기기 3바퀴.

---

### Task 7: 설정 적용 (Rust, 녹화기)

**Files:**
- Modify: `crates/pegboard-core/src/recording/{config.rs,recorder.rs,screen.rs,retention.rs}`, `crates/pegboard-core/src/ui/settings.rs`, `crates/pegboard-cli/tests/e2e_recording.rs`, `crates/pegboard-cli/tests/e2e_ui_daemon.rs`

**Interfaces:**
- 녹화 설정을 지금 값으로(`watch::Sender<RecordingConfig>`). 끄는 도메인 추가 → 녹화 중인 탭마다 지금 주소로 판정해 닫음 + `off` 표시. 보존 일수·전체 GB가 줄면 정리 한 번. `max_per_recording_gb`는 새 녹화부터. 설계 U19.

- [ ] **Step 1: 실패하는 시험.**

```rust
// e2e_recording.rs (실제 브라우저)
#[test] #[ignore] fn adding_a_screen_off_domain_closes_open_tabs_now()        // 화면이 바뀌는 페이지에 머문 채 그 호스트를 더함 → 1초 안 off 표시, 그 뒤 프레임 0
#[test] #[ignore] fn a_capture_in_flight_when_closing_is_dropped()            // 직후 캡처 중 닫음(시험 훅으로 캡처를 늦춤) → 그 프레임 없음
#[test] #[ignore] fn removing_a_screen_off_domain_waits_for_the_next_navigation() // 끈 페이지에 머문 채 뺌 → 프레임 없음, 다음 탐색 뒤 첫 그림부터 있음
#[test] #[ignore] fn shorter_retention_prunes_now()
// e2e_ui_daemon.rs
#[test] #[ignore] fn settings_saved_from_the_page_apply()                      // 화면에서 도메인 더함(클릭) → 위와 같은 효과, config.toml에 남음, 다른 표 그대로
```

- [ ] **Step 2: 실패 확인. Step 3: 구현. Step 4: 시험 기기.** 변형:
  - 더할 때 열린 탭 판정을 빼면 → `adding_a_screen_off_domain_closes_open_tabs_now` 실패.
  - 뺄 때 곧바로 문을 열면 → `removing_a_screen_off_domain_waits_for_the_next_navigation` 실패.
- [ ] **Step 5: 가벼운 검토(2b F5 규칙과의 경주). Step 6: 커밋** `feat(recording): settings from the page apply — a new screen-off domain closes open tabs at once`

**예산:** 1일. 개발 증분 1번(화면 쪽 시험), 시험 기기 1~2바퀴.

---

### Task 8: `recording open`은 Pegboard 화면으로, 포크에는 재생 서버 없음

**Files:**
- Modify: `crates/pegboard-core/src/{service.rs,daemon.rs}`, `crates/pegboard-cli/src/main.rs`, `crates/pegboard-core/tests/e2e_bootstrap.rs`, README(알려진 한계·재생 절)

- [ ] **Step 1: 실패하는 시험.**

```rust
// e2e_bootstrap.rs (포크 앱)
#[test] #[ignore] fn daemon_listens_only_for_session_proxies()   // 세션 없을 때 데몬 TCP 리스너 0, 세션 하나 뒤 그 프록시 포트 하나
#[test] #[ignore] fn recording_open_shows_the_builtin_page()     // CLI recording open <id> → "opened <id> in Pegboard", 사람 창에 chrome://pegboard/recordings/<id>, 기본 브라우저 안 엶
// 순정 모드: 기존 e2e_recording / e2e_replay 그대로 통과(링크와 기본 브라우저)
```

- [ ] **Step 2~4: 실패 확인, 구현, 시험 기기.** 변형: 포크에서도 재생 서버를 띄우면 → `daemon_listens_only_for_session_proxies` 실패.
- [ ] **Step 5: 커밋** `feat(core): recording open shows chrome://pegboard on the fork; no loopback replay server there`

**예산:** 0.5일. 개발 증분 1번, 시험 기기 1바퀴.

---

### Task 9: 전체 확인, 배포 빌드, 사람 확인 목록

**Files:**
- Create: `docs/plans/phase3-3-notes/manual-check.md`
- Modify: `browser/rebase/suites`(필요하면), `docs/spike-findings.md`

- [ ] **Step 1: 배포 빌드 증분(`out/Release`)과 정적 확인**: 프레임워크에 `PEGBOARD_TEST_UI_`와 시험 명령 이름(`ui.eval` 등) 없음, `PEGBOARD_TEST_` 접두어는 3d와 같은 하나뿐, 호스트 `pegboard`와 CSP 글은 있음, "Pegboard Safe Storage" 있음.
- [ ] **Step 2: 표준 묶음**(`remote-test.sh`): `fork-core`(`e2e_webui` 포함), `fork-cli`(`e2e_ui_daemon` 포함). 퇴행 없음.
- [ ] **Step 3: 사람 확인 목록 작성**(설계 5.11): P1을 Pegboard 화면에서 다시(다섯 문제), 지금·기록·확인·설정의 모양, 밝은·어두운 화면, 긴 세션 이름과 주소, 키보드(Tab, ←→)와 VoiceOver, 앱 메뉴 "Pegboard 열기"(에이전트 창이 앞일 때), 확인 창과 화면 카드가 함께 뜰 때 한쪽에서 답하기, 사람이 설치한 실제 확장(비밀번호 관리 확장, 화면 캡처 확장)으로 이 페이지에서 시도, 데몬을 멈췄다 다시 띄울 때의 띠. 사용자가 할 일과 기대 결과를 칸으로.
- [ ] **Step 4: 사용자에게 사람 확인을 부탁하고 결과를 받는다**(사람 몫). 고칠 것은 이 작업 안에서 고친다.

**예산:** 1일 + 사용자 약 1시간.

---

### Task 10 (선택, 관문): 사이드 패널

**Files:**
- Create: `browser/pegboard/webui/side_panel.{h,cc}`, `browser/patches/pegboard-side-panel.patch`
- Modify: `browser/patches/series`, `menu_mac.mm`, `resources/app.{js,css}`(`?panel=1` 좁은 배치), `e2e_webui.rs`

- [ ] **Step 0: 관문.** 설계 5.10 0단계 조사. 업스트림 증가가 이 패치 따로 10줄을 넘거나 `TopChrome` 쪽 업스트림 고침이 필요하면 **멈추고 보고**하고 열린 항목으로 넘긴다(이 작업 없이 3-3은 끝난다).
- [ ] **Step 1: 실패하는 시험**: `side_panel_only_in_person_windows`(에이전트 창 레지스트리에 항목 없음), `side_panel_shows_now_and_confirmations`, `side_panel_page_has_the_same_csp`.
- [ ] **Step 2~4: 패치(`V(kPegboard, std::nullopt, "Pegboard")`), 창마다 등록, 메뉴 "Pegboard 사이드 패널", 시험 기기.** 변형: 등록에서 에이전트 프로필 검사를 빼면 → `side_panel_only_in_person_windows` 실패. 패치 줄을 빼면 컴파일이 안 되는 것으로 고정(변형 대신 적어 둔다).
- [ ] **Step 5: 보안 검토(사이드 패널의 WebContents가 같은 제한을 받는지), 커밋** `feat(browser): the Pegboard page in a person window's side panel (pegboard-side-panel.patch)`

**예산:** 1.5일. 개발 증분 약 4번.

---

### Task 11: 리베이스 감시와 미리 보기

**Files:**
- Modify: `browser/rebase/watch`, `browser/scripts/rebase.sh`, `browser/scripts/test_rebase.sh`

- [ ] **Step 1:** 설계 5.12의 파일을 `watch`에. `rebase.sh check` 보고서에 "업스트림에 호스트 `pegboard`가 생겼나" 한 줄(있으면 알림). `test_rebase.sh`에 그 시험(`pegboard_host_collision_reported`), 세기를 없애는 변형이 실패.
- [ ] **Step 2: 미리 보기**: 그때 가장 새 업스트림 태그(160이 나왔으면 160)에 `pegboard-ui.patch`(와 사이드 패널 패치)를 빌드 없이 얹어 본다(3d 작업 2 2단계의 손 절차). 결과를 spike-findings에.
- [ ] **Step 3: 커밋** `build(browser): watch what chrome://pegboard relies on; report a host collision on rebase`

**예산:** 0.5일.

---

### Task 12: canary

- [ ] **Step 1:** 3-3을 담은 개발·배포 빌드가 작업 9를 통과한 상태에서 `release.sh <그때 판>-pb.<N> canary --dry-run`. 바뀐 것 요약(Pegboard 화면, 확장 막기, `recording open`, 재생 고침, 업스트림 줄 수)과 함께 **사용자에게 게시를 묻는다**(설계 7절 2).
- [ ] **Step 2:** 승인 뒤 게시. 설치본에서 사용자가 Pegboard 화면을 열어 세션·녹화·확인·설정을 확인한다(사람 몫). stable은 며칠 뒤 따로 승인.

**예산:** 0.5일 + 사용자 승인과 확인.

---

### Task 13: 문서

- [ ] `browser/README.md`(Pegboard 화면 절: 구조, 통로, 시험, 패치), `docs/architecture.md`(결정 3의 도메인 예외, 5절 패치 표와 예산, 8절 재생, 11절 위협 표·녹화 데이터 접근 통제·남는 위험: 확장의 다시 열기 길, DevTools 확장, 같은 사용자 프로세스의 `recording.open`), `docs/roadmap.md`(3-3 할 일과 진행 현황, 실제 기간), README 알려진 한계(포크의 `recording open`, 순정 모드는 루프백), `docs/phase2b-manual-checks.md`(P1의 고친 결과), 설계 문서 "만든 그대로" 절.
- [ ] 커밋 `docs: phase 3-3 as built (chrome://pegboard), measurements and manual check list`

**예산:** 0.5일.
