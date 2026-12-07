# 3-3단계 설계: 내장 Pegboard 화면 (`chrome://pegboard`)

- 작성일: 2026-12-04
- 상태: **설계와 계획 작성(2026-12-04), 구현 전.** 사용자가 결정을 작성자에게 맡겼다(2026-12-04). 아래 표의 "제안"은 작성자가 정한 것이고 사용자가 고칠 수 있다. 사용자가 정해야 하는 것은 7절에 따로 모았다. 구현하며 처음 제안과 달라지는 곳은 3a~3-2처럼 그 자리에 "처음 제안은 …"으로 적는다.
- 기반: [roadmap.md 3-3단계](../roadmap.md#3-3단계-내장-pegboard-화면) 할 일 1~4, [architecture.md](../architecture.md) 결정 2(세션 프록시), 결정 3(파이프 CDP와 `Pegboard` 도메인), 결정 6(프로필 격리), 8절(녹화, 재생), 11절(녹화 데이터 접근 통제, 남는 위험), [2b 설계](./2026-11-17-phase2b-recording-design.md)(저장 형식 4.5, 재생 화면 4.8, "판정은 서버가 한다"), [phase2b-manual-checks.md](../phase2b-manual-checks.md) P1(사용자 확인에서 나온 재생 문제 다섯), [3b 설계](./2026-11-25-phase3b-browser-ui-design.md)(확인 창 4.5, 한국어 문구 B14, 시험 훅 규칙), [3c 설계](./2026-11-26-phase3c-release-design.md)(앱 메뉴 항목을 업스트림 0줄로 다는 길, 배포 빌드에 시험 훅 없음), [3d 설계](./2026-12-02-phase3d-rebase-design.md)(리베이스 미리 보기, `browser/rebase/watch`, 게시는 승인 뒤), [3-2 설계](./2026-12-03-phase3-2-bookmark-profiles-design.md)(구조, 패치 예산 197줄, 시험 기기 묶음), [spike-findings.md](../spike-findings.md) "3a 작업 7"(`-j 8`), "3a 작업 8~10"(파이프, 도메인 소유), "3-2단계 측정"(증분 빌드 시간)
- 소스 조사 기준: Chromium `156.0.8078.129`(주 트리의 `pegboard-work`). 줄 번호는 그 태그의 것이다. pegboard 쪽은 `main`(`d4ebb8b`).

## 용어

- **Pegboard 화면**: 이 단계가 만드는 브라우저 안의 페이지 `chrome://pegboard`. 코드 이름 `pegboard_ui`.
- **사람 프로필**: 에이전트 프로필(디렉터리 이름이 `PegboardAgent` 또는 `PegboardAgent-…`)이 아닌 일반 프로필. 시크릿·게스트·시스템 프로필은 들지 않는다.
- **소유자**: `Pegboard.claim`을 부른 파이프 세션 하나, 곧 데몬의 제어 연결(결정 3).
- **화면 통로**: 이 단계가 `Pegboard` 도메인에 더하는 역방향 요청(브라우저가 묻고 데몬이 답함). 5.1절.
- **재생 보기**: 녹화 하나의 동작 목록, 시간축, 탭 화면을 맞물려 보이는 부분. 2b의 재생 화면(`recording open`)과 같은 것이고, 이 단계부터 두 곳이 같은 스크립트를 쓴다.

## 1. 의도

지금 사람이 Pegboard를 보는 길은 CLI와 `pegboard recording open`이 띄우는 루프백 웹 페이지(2b)뿐이다. 세션이 몇 개 열려 있는지, 에이전트가 무엇을 했는지, 어떤 확인을 기다리는지 보려면 터미널로 가야 한다. 다른 에이전트 브라우저는 "기록" 화면 하나에서 세션마다 동작과 화면을 보여 준다.

3-3은 그 화면을 브라우저 안에 만든다. 사람 창의 주소창에 `chrome://pegboard`를 치거나 앱 메뉴에서 "Pegboard 열기"를 고르면 지금 세션, 지난 세션(녹화)의 동작 목록·재생·방문한 페이지, 기다리는 확인과 지난 결정, 녹화 설정이 보인다.

이 화면은 녹화(사람이 에이전트 창에서 한 로그인, 카드 번호가 찍힐 수 있다: 2b R10)를 보여 주는, 브라우저 안에서 가장 민감한 페이지다. 그래서 설계의 대부분은 "누가 이 페이지에 닿을 수 없나"이고, 데이터는 새 포트나 소켓 없이 이미 있는 파이프로만 오간다. 업스트림 줄은 확장 프로그램을 막는 두 줄(업스트림이 `chrome://feedback`에 이미 하는 것과 같은 자리)뿐이고, 나머지는 `//pegboard` 안에서 업스트림의 공개 등록 함수로 건다.

같이 2b 수동 확인 P1에서 사용자가 찾은 재생 화면의 문제 다섯을 고친다(5.7). 고친 재생 보기는 순정 모드의 루프백 재생 페이지와 Pegboard 화면이 함께 쓴다.

## 2. 목표, 하지 않는 것, 실패 조건

**목표**
- 사람 프로필의 창에서 `chrome://pegboard`가 열린다. 앱 메뉴(맥 메뉴 막대의 "Pegboard")의 "Pegboard 열기"는 지금 앞 창이 에이전트 창이어도 사람 창에 연다. `pegboard recording open <id>`는 포크에서 그 녹화를 이 화면으로 연다.
- 화면: (1) **지금**: 열린 세션(이름, ID, 프로필, 정책 요약, 탭 수, 마지막 명령, 진행 중인 녹화), 기다리는 확인(3b 확인 창과 같은 내용, 허용·거부·세션 동안 허용). (2) **기록**: 지난 세션(녹화) 목록(실패·거부·사람 개입 수, 화면 상태, keep), 녹화 하나의 동작 목록과 재생, 방문한 페이지, keep·삭제. (3) **확인**: 기다리는 확인과 지난 결정(보존 기간 안). (4) **설정**: 녹화 보존·용량·화면을 끄는 도메인(편집), 기본 정책 표와 세션별 정책(읽기 전용), 데몬 상태와 저장 공간.
- 데몬이 꺼졌거나 다시 뜨는 중이면 화면이 그렇게 말하고, 데몬이 돌아오면 저절로 다시 읽는다.
- 재생 문제 다섯(5.7)이 고쳐져 있고, 그것을 시험이 고정한다.
- 포크에서 데몬이 루프백 재생 서버를 띄우지 않는다. 브라우저와 데몬이 듣는 TCP 포트는 3-2까지와 같다(세션 프록시만).
- 사이드 패널(선택, 작업 10): 같은 화면을 사람 창의 사이드 패널에 띄운다. 패치 예산(U29)을 넘으면 하지 않고 열린 항목으로 넘긴다.

**하지 않는 것 (3-3 범위 밖)**
- 기본 정책의 편집. 정책은 세션을 만들 때(CLI, MCP 서버 옵션) 정해지고, 기본값 파일이 없다(architecture.md 11절). 화면은 읽기만 한다. 기본 정책을 파일로 두고 편집하는 것은 5단계 "Pegboard 설정 동기화"(정책)와 함께 한다.
- 화면에서 세션 만들기, 에이전트 명령 실행, 에이전트 프로필 만들기·지우기. 그것은 CLI와 MCP의 일이다.
- 원격 녹화 열람, 원격 화면 실시간 보기(5단계). 지금 세션의 실시간 화면 스트림도 하지 않는다(에이전트 창을 보면 된다). "에이전트 창 보기" 단추가 그 창을 앞으로 가져온다.
- 동영상 내보내기(2b R5 그대로).
- 번역. 문구는 한국어 하나(3b B14).
- 순정 모드(개발·시험용 Chrome)에서의 Pegboard 화면. 순정 모드는 2b의 루프백 재생 페이지를 그대로 쓴다.

**실패 조건 (동작해도 이렇게 되면 실패)**
- 에이전트 프로필, 시크릿·게스트·시스템 프로필에서 `chrome://pegboard`가 WebUI로 열린다(어떤 길로든: 주소창, CDP `Page.navigate`·`Target.createTarget`, 링크, 세션 복원).
- 웹 페이지가 이 페이지를 열거나, 프레임에 넣거나, 그 하위 자원(`chrome://pegboard/frame/…` 등)을 읽는다.
- 확장 프로그램(사람 프로필에 사람이 설치한 것 포함)이 이 페이지를 열거나(`tabs.create`, `tabs.update`, `windows.create`), 스크립트를 넣거나(`scripting`, 콘텐츠 스크립트), 디버거로 붙거나, 화면을 찍는다(`tabs.captureVisibleTab`).
- 에이전트의 CDP(세션 프록시, MCP, agent-browser)가 이 페이지의 타깃을 보거나, 붙거나, 화면 통로의 요청·답을 보거나 보낸다.
- 브라우저나 데몬에 새 네트워크 리스너가 생긴다(루프백 포함). 코어 API 소켓에 새 메서드가 생긴다(화면 통로의 메서드는 소켓에서 보이지 않는다).
- 화면이 페이지에서 온 글(세션 이름, 주소, 오류, 콘솔 글)을 HTML로 해석하거나, 그 주소를 사람 프로필에서 연다(링크로 만든다).
- 바꾸는 요청(확인 답, 세션 닫기, keep, 삭제, 설정 바꾸기)이 사람의 입력(사용자 활성화) 없이 실행된다.
- 녹화가 브라우저 쪽에 남는다(디스크 캐시, 방문 기록, 탭 제목에 세션 이름).
- 2b의 보장이 약해진다: 끈 도메인의 화면이 보인다, 가린 값이 동작 목록에 드러난다, 에이전트가 화면을 받는다.
- 업스트림 손 패치 증가가 10줄을 넘는다(사이드 패널은 따로 10줄, U29). 패치가 `//pegboard` 밖에 새 파일을 만든다.
- 1~3-2의 보장이 약해진다(3-2 계획 Global Constraints의 목록 그대로: 확인 창 규칙, 배포 빌드에 시험 훅 없음, 업데이트 검증, 키체인 항목 이름, 사람 프로필에 에이전트 표시를 걸지 않기, 구버전 경고 규칙, 에이전트 프로필의 북마크 무영향).
- 비밀, 홈 디렉터리 경로, 사용자·기기 이름, 시험 기기 주소가 저장소에 들어간다.

## 3. 지금 상황 (소스 조사, `156.0.8078.129`)

**WebUI 등록** [확인]
- `content::WebUIConfigMap::GetInstance().AddWebUIConfig(std::unique_ptr<WebUIConfig>)`는 공개 함수다(`content/public/browser/webui_config_map.h` 47행). 업스트림은 `ChromeBrowserMainParts`에서 `PreProfileInit()`을 부른 **바로 뒤**에 `RegisterChromeWebUIConfigs()`를 부른다(`chrome/browser/chrome_browser_main.cc` 1906~1915행). `//pegboard`의 `MainParts::PreProfileInit`(이미 있음, 3b·3-2가 factory를 만든 곳)에서 더하면 첫 프로필보다 먼저, 업스트림 목록과 같은 지도에 들어간다. 같은 호스트를 두 번 넣으면 `CHECK`이므로 호스트 `pegboard`가 업스트림에 없는지 리베이스 때마다 본다(5.12).
- `WebUIConfig::IsWebUIEnabled(BrowserContext*)`가 거짓이면 그 프로필에서는 WebUI가 만들어지지 않는다(`webui_config.h`).
- Mojo로 페이지와 브라우저를 잇는 WebUI는 인터페이스 바인더를 `chrome/browser/chrome_browser_interface_binders_webui.cc`의 `RegisterWebUIControllerInterfaceBinder<…>`로 등록해야 한다(126, 204행 등) → 업스트림 줄이 든다. `content::WebUIMessageHandler`(`chrome.send`)는 컨트롤러가 직접 더하므로 업스트림 줄이 없다. 페이지 쪽 도우미 `sendWithPromise`, `addWebUiListener`는 `chrome://resources/js/cr.js`에 있다(`ui/webui/resources/js/cr.ts` 62, 109행).
- `WebUIDataSource::SetRequestFilter(should_handle, handle)`로 경로마다 비동기로 바이트를 줄 수 있다(`web_ui_data_source.h` 141행). 리소스 묶음(grit/pak)을 쓰지 않아도 된다(pak을 앱에 넣으려면 `chrome_paks.gni`를 고쳐야 한다).

**chrome:// 페이지의 기본 보호** [확인]
- WebUI 데이터 소스의 기본 CSP: `child-src 'none'; object-src 'none'; script-src chrome://resources 'self'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types;`(`content/public/browser/url_data_source.cc` 64~90행). 지시어마다 덮어쓸 수 있다. 데이터 소스의 응답은 캐시하지 않는다(`AllowCaching() = false`, `web_ui_data_source_impl.cc` 158행).
- `chrome://` 주소는 방문 기록에 넣지 않는다(`chrome/browser/history/history_utils.cc` 27행).
- 확장 프로그램: 콘텐츠 스크립트·`scripting`은 `chrome://` 문서를 제한 주소로 거부한다(`extensions/common/permissions/permissions_data.cc` 157행, `--extensions-on-chrome-urls`가 없으면). `chrome.debugger`도 같은 검사로 붙지 못한다(`chrome/browser/extensions/api/debugger/debugger_api.cc` 230행).
- 그러나 확장 프로그램은 `chrome://` 페이지를 **열 수 있다**: `tabs.create`·`tabs.update`·`windows.create`가 지나는 `ExtensionTabUtil::PrepareURLForNavigation`은 강제 종료 주소, `devtools:`, `chrome-untrusted:`, `chrome://feedback`만 막는다(`chrome/browser/extensions/extension_tab_util.cc` 1141~1182행). 그리고 **화면을 찍을 수 있다**: `tabs.captureVisibleTab`의 `IsCapturableURL`이 막는 `chrome://`는 `feedback` 하나다(`chrome/common/extensions/chrome_extensions_client.cc` 167~180행, crbug 477664550: "Feedback is more of a native surface that shouldn't be accessible to (or triggerable by) extensions"). Pegboard 화면에 같은 두 줄이 필요하다.
- `tabs.update`는 확장의 출처를 시작자로, 렌더러 시작 탐색으로 싣는다(`chrome/browser/extensions/api/tabs/tabs_api.cc` 3018~3027행). `tabs.create`는 `setSelfAsOpener`일 때만 시작자를 싣는다(1252~1265행) → 브라우저 쪽에서 탐색 시작자로 확장을 가려낼 수 없는 경우가 있다. 막는 곳은 위의 `PrepareURLForNavigation`이 맞다.
- `RenderFrameHost::ConsumeTransientUserActivation()`(공개, `content/public/browser/render_frame_host.h` 1056~1061행): 바꾸는 요청을 사람의 입력에 묶을 때 쓰라고 업스트림이 권하는 함수.

**사이드 패널** [확인]
- 항목 ID는 매크로 목록 `SIDE_PANEL_ENTRY_IDS`(`chrome/browser/ui/side_panel/side_panel_entry_id.h` 19~49행)의 열거값이다. 도구 모음 동작 ID 없이(`std::nullopt`) 넣을 수 있다(예: `kWebView`). 새 값은 업스트림 한 줄.
- 창 단위 등록 `SidePanelRegistry::From(BrowserWindowInterface*)`와 `Register(std::unique_ptr<SidePanelEntry>)`는 공개다(`side_panel_registry.h`). 사이드 패널의 WebUI가 `TopChromeWebUIController`와 그 config를 요구하는지는 [미확인: 작업 10 0단계].

**파이프** [확인]
- 파이프 핸들러의 받기 버퍼는 100MB다(`content/browser/devtools/devtools_pipe_handler.cc` 44행). 프레임 하나(JPEG 가로 1280, 2b 측정 수십~수백 KB)를 base64로 실어도 넉넉하다.
- `Pegboard` 도메인의 이벤트는 소유자에게만 간다. 소유자가 아닌 세션(세션 프록시의 가상 연결 포함)은 모든 메서드에 -32601(`browser/pegboard/devtools/pegboard_handler.h`, `pegboard_protocol.pdl` 머리말).

**pegboard 쪽** [확인]
- 데몬의 코어 API에는 화면에 필요한 것이 거의 있다: `session.list`(정책 포함), `confirm.list`/`confirm.respond`, `recording.list`/`get`/`keep`/`delete`(`crates/pegboard-core/src/service.rs` 679~860행). 재생 판정은 `recording::replay::model::build`(`model.rs` 505행)가 한다. 화면 통로는 이 함수들을 부르고, 소켓에 새 메서드를 더하지 않는다.
- 데몬은 이미 제어 연결의 도메인 이벤트를 듣는다(`bridge/domain.rs`의 `serve_confirmations`, `follow`). 화면 통로도 같은 꼴로 듣는다.
- 설정 파일 `<PEGBOARD_HOME>/config.toml`의 `[recording]`(보존 일수, 전체 GB, 녹화 하나 GB, 화면을 끄는 도메인)은 데몬이 시작할 때 한 번 읽는다(`recording/config.rs`). `toml_edit`은 이미 `Cargo.lock`에 있다(`toml` 0.8의 의존).
- 포크 시험 픽스처 `e2e_domain.rs`의 `Fork`는 시험이 파이프의 주인으로 포크를 띄우고(`--pegboard-no-daemon`) 도메인을 소유한다. 시험이 데몬 노릇을 하며 화면 통로의 요청을 받고 답할 수 있고, 같은 파이프로 사람 프로필의 `chrome://pegboard` 타깃에 붙어 DOM을 읽을 수 있다.
- 앱 메뉴 항목: 3c 업데이터가 `NSApp.mainMenu`의 앱 메뉴에 "업데이트 확인…"을 업스트림 0줄로 더했다(`browser/pegboard/updater/updater_mac.mm` 65, 323행).
- 패치 예산: 3-2 끝 **업스트림 파일 25개, 197줄**(spike-findings.md "3-2 안전 검토 반영"). 3-2는 아직 `main`에 병합되지 않았다(`phase3-2-bookmarks`).

**2b 재생의 다섯 문제와 원인** (사용자 P1 확인. 원인은 코드 읽기 [확인], 재현은 작업 1 0단계)

| # | 사용자가 본 것 | 원인 |
|---|---|---|
| R-a | 탭 단추에 주소 대신 ID(앞 8자) | 단추 글이 "그 동작 시각의 그 탭 주소"(`TabView.url` = `url_at(동작 시각)`)뿐이고, 그 시각에 아직 탐색 기록이 없는 탭(뒤에 첫 탐색, 붙기 전부터 있던 첫 탭)은 ID로 떨어진다(`assets/app.js` 155행) |
| R-b | 동작 이름이 두 번("click click #btn") | 동작 기록의 `args`는 명령 이름을 포함한 argv다(`actionlog.rs` 580행 `logged_args(argv, …)`). 페이지가 그 앞에 `command`를 또 붙인다(`app.js` 73행) |
| R-c | ✗와 ⛔가 시간축에서 겹침 | 표시를 시각 비율로만 놓는다(`app.js` 138행). 같은 초의 실패와 거부가 같은 자리에 겹친다 |
| R-d | 화면을 끈 도메인의 명령에 직후 화면이 없음 | (1) 끈 도메인 위에서 끝난 명령은 설계대로 프레임이 없다(F5, R7). (2) 끈 페이지를 **떠나는** 명령은 첫 그림을 기다리는 동안 직후 캡처를 하지 않고(2b 4.2), 그 뒤 "직후"를 다음 동작 시각의 화면으로 판정한다. 다음 동작이 사람의 탐색이면 그 시각에 탐색이 있으므로 `frame_at`이 "화면 없음"을 낸다(아래 R-e와 같은 경계). 사용자가 본 것이 (1)인지 (2)인지는 [미확인: 7절 1, 작업 1 0단계에서 P1 녹화로 재현] |
| R-e | 사람의 링크 클릭의 "직전"이 화면 없음 | 사람 개입 항목의 `ts`는 그 탐색의 시각이다. `frame_at(탭, 시각)`은 "프레임 뒤, 그 시각 이하에 탐색이 있으면 화면 없음"(`model.rs` 238행, `<= at`)이라 자기 탐색 때문에 직전 페이지의 프레임을 버린다 |

## 4. 결정 사항

| # | 질문 | 결정 | 누가 |
|---|---|---|---|
| U1 | 화면의 자리와 주소 | 신뢰 WebUI `chrome://pegboard`(호스트 `pegboard`). 경로 `/`(지금), `/recordings`, `/recordings/<녹화 ID>`, `/confirmations`, `/settings`. 다른 경로는 `/`. **탭 제목은 언제나 "Pegboard"**(세션 이름을 넣지 않는다: 확장의 `tabs` 권한이 제목을 읽는다) | 사용자(`chrome://pegboard` 예시) + 제안 |
| U2 | 등록 | `MainParts::PreProfileInit`에서 `WebUIConfigMap::AddWebUIConfig(PegboardUIConfig)`. 업스트림 0줄 | 제안 |
| U3 | 어느 프로필에서 열리나 | `IsWebUIEnabled`: 사람 일반 프로필만. 에이전트 디렉터리(`IsAgentDirectoryName`, F10), 시크릿(`IsOffTheRecord`), 게스트, 시스템 프로필은 거짓 → WebUI도 데이터 소스도 생기지 않고 업스트림의 "없는 chrome:// 페이지" 오류가 보인다 | 사용자(사람 프로필만) + 제안 |
| U4 | 데이터 통로 | **파이프 위 `Pegboard` 도메인의 역방향 요청**: 이벤트 `uiRequest`(브라우저 → 소유자), 명령 `uiRespond`·`uiNotify`·`openUi`(소유자 → 브라우저). 새 소켓·포트·파일 없음. 데몬이 판정하고 브라우저는 옮기기만 한다(2b "판정은 서버가") | 사용자(127.0.0.1 서버 금지) + 제안(방법) |
| U5 | 화면이 부를 수 있는 것 | 고정 목록(5.2)을 브라우저와 데몬이 **각자** 검사한다. 코어 API 소켓에는 새 메서드가 없다(화면 통로의 메서드 이름은 소켓에서 "unknown method") | 제안 |
| U6 | 페이지와 브라우저 사이 | `content::WebUIMessageHandler`(`chrome.send`) + `cr.js`의 `sendWithPromise`/`addWebUiListener`. Mojo는 바인더 등록에 업스트림 줄이 들어서 쓰지 않는다 | 제안 |
| U7 | 녹화 프레임 | 데이터 소스의 요청 필터 `chrome://pegboard/frame/<녹화 ID>/<타깃>/<파일>` → 브라우저가 꼴을 확인 → 데몬 `recordings.frame` → 바이트(`binary`). 캐시 없음(`no-store`), 디스크에 쓰지 않는다 | 제안 |
| U8 | CSP | 덮어쓰기: `default-src 'none'; script-src 'self' chrome://resources; style-src 'self'; img-src 'self'; connect-src 'none'; font-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; require-trusted-types-for 'script'; trusted-types;` (신뢰 타입 정책 없음 = `innerHTML` 등 문자열 싱크 전부 거부) | 제안 |
| U9 | 바꾸는 요청 | 확인 답, 세션 닫기, keep·unkeep, 삭제, 설정 저장은 **그 프레임의 사용자 활성화를 소비할 때만**(`ConsumeTransientUserActivation`) 보낸다. 읽기는 활성화 없이 | 제안 |
| U10 | 확장 프로그램 | 업스트림이 `chrome://feedback`에 하는 두 자리에 `pegboard`를 더한다: 열기(`PrepareURLForNavigation`), 화면 찍기(`IsCapturableURL`). 스크립트·디버거는 업스트림이 이미 막는다(3절). 패치 `pegboard-ui.patch`, 약 4줄 | 사용자(확장 불가) + 제안(자리) |
| U11 | 웹 페이지 | 업스트림 그대로(웹 문서는 `chrome://`로 탐색·프레임·요청할 수 없다) + U8의 `frame-ancestors 'none'`. 시험으로 고정(작업 4) | 제안 |
| U12 | 에이전트의 CDP | 새 것 없음: 세션 프록시는 에이전트 프로필의 타깃만 통과시키고(결정 2, 6), 도메인 이벤트는 소유자에게만 가고, 에이전트 프로필에는 WebUI가 없다(U3). agent-browser의 `open chrome://…`는 argv·주소 규칙이 거부하는지 작업 4에서 확인 [미확인] | 사용자(에이전트 불가) + 제안 |
| U13 | 리소스 | `browser/pegboard/webui/resources/`의 HTML·JS·CSS·SVG를 GN 액션(`//pegboard` 안의 작은 파이썬)이 C++ 바이트 배열로 넣는다. grit/pak 없음 → 업스트림 0줄 | 제안 |
| U14 | 화면 구성 | 5.6. 왼쪽 탭 넷(지금, 기록, 확인, 설정), 오른쪽 본문. 기록 상세는 2b 재생 화면 배치(화면·동작 목록·시간축) + "방문한 페이지" 칸 | 사용자(roadmap 할 일 3) + 제안 |
| U15 | 페이지에서 온 글 | `textContent`로만 넣는다(2b 그대로). 방문한 주소는 **글로만** 보이고 링크로 만들지 않는다("복사" 단추만): 에이전트가 고른 주소를 사람 프로필의 쿠키로 여는 길을 만들지 않는다 | 제안 |
| U16 | 2b 재생 문제 | 5.7의 규칙으로 고친다. 판정 규칙(R-d, R-e)은 데몬의 `model.rs`, 그리기(R-a~R-c)는 재생 보기 스크립트 | 사용자(P1 결과) + 제안 |
| U17 | 재생 스크립트 하나 | 재생 보기를 `browser/pegboard/webui/resources/replay_view.js`(ES 모듈) 하나로 두고, 루프백 재생 페이지(순정 모드)는 Rust `include_str!`로 같은 파일을 내준다. 데이터와 프레임 주소를 얻는 법만 둘이 다르다 | 제안 |
| U18 | `recording open` | 포크: 데몬이 `Pegboard.openUi {path: "recordings/<id>"}`로 사람 창에 연다. **루프백 재생 서버는 포크에서 뜨지 않는다.** 순정 모드는 2b 그대로 | 사용자(roadmap 목적) + 제안 |
| U19 | 설정 | 녹화 설정(`max_age_days`, `max_total_gb`, `max_per_recording_gb`, `screen_off_domains`)을 화면에서 고친다. 데몬이 2b 규칙으로 검사하고 `toml_edit`으로 다른 표와 주석을 지키며 원자적으로 쓴다(읽은 뒤 파일이 바뀌었으면 거부). **조이는 바뀜은 곧바로**(끄는 도메인 추가는 지금 그 도메인에 있는 탭의 화면을 바로 닫는다, 보존이 짧아지면 바로 정리), **푸는 바뀜은 다음 탐색·다음 녹화부터**. 정책은 읽기 전용(하지 않는 것) | 제안 |
| U20 | 화면에서 확인에 답하기 | 된다. `confirm.respond`와 같은 길, 기록의 `confirmed.by`에 새 값 `"ui"`. 보이는 내용은 3b 확인 창과 같다(세션 **ID가 먼저**, 에이전트가 붙인 이름은 흐린 둘째 줄, 분류별 문장, `label: value` 줄, 남은 시간). 확인 창과 이 화면 중 먼저 답한 것이 이긴다 | 제안 |
| U21 | 지난 결정 | 보존 기간 안 녹화의 동작 기록에서 `confirm`이 있는 줄을 모은다(데몬, 녹화마다 수정 시각으로 캐시). 최근 200개 | 제안 |
| U22 | 방문한 페이지 | 녹화의 `navigation.jsonl`(주소는 이미 쿼리·조각·계정 정보를 뺀 것). 탭별, 시각, 명령·사람 개입·그 밖. 누르면 그 시각에 가장 가까운 동작으로 간다 | 제안 |
| U23 | 여는 길 | 주소창, 앱 메뉴 "Pegboard 열기"(3c 업데이터와 같은 길, 업스트림 0줄, 단축키 없음), `recording open`. 열 창: 가장 최근에 쓴 사람 일반 프로필의 창(없으면 그 프로필 창을 새로), 같은 경로의 탭이 있으면 그 탭으로(`SINGLETON_TAB`) | 제안 |
| U24 | 사이드 패널 | **선택 작업 10, 관문 있음**: 사람 창마다 `SidePanelRegistry::From(창)->Register(…)`, 항목 ID `kPegboard` 한 줄(도구 모음 동작 없음, 앱 메뉴 "Pegboard 사이드 패널"로 연다). 업스트림 증가가 따로 10줄을 넘거나 `TopChrome` 쪽 업스트림 고침이 필요하면 멈추고 열린 항목으로 | 사용자(roadmap 할 일 4, 선택) + 제안 |
| U25 | 바뀜 알리기 | 데몬이 주제(`sessions`, `confirmations`, `recordings`, `settings`)를 250ms 묶어 `uiNotify`로 알리고, 페이지는 그 주제를 다시 읽는다. 알림에 내용은 없다. 진행 중인 녹화의 상세는 화면에 보이는 동안 2초마다 다시 읽는다 | 제안 |
| U26 | 한도 | 요청 인자 JSON 64 KiB, 답 JSON 32 MiB, 프레임 8 MiB, 대기 요청 페이지당 16·브라우저 전체 64, 시간 15초(`recordings.get` 30초). 넘으면 그 요청만 실패 | 제안 |
| U27 | 데몬이 없을 때 | 소유자가 없으면 요청은 곧바로 `daemon_unavailable`, 대기 중이던 요청은 소유자가 떠날 때 모두 실패. 새 소유자가 claim하면 페이지에 `connection` 알림 → 다시 읽기 | 제안 |
| U28 | 문구 | 한국어 하나, `//pegboard/webui`의 리소스와 C++에 박는다(3b B14) | 제안 |
| U29 | 패치 예산 | 3-3 증가 **10줄 이하**(어림 약 4: `extension_tab_util.cc` 약 2, `chrome_extensions_client.cc` 약 2). 사이드 패널은 별도 패치 `pegboard-side-panel.patch`로 **따로 10줄 이하**. 넘으면 멈추고 보고한다 | 제안 |
| U30 | 순서 | **3-2가 `main`에 병합된 뒤** Chromium 작업(3~6, 8~12)을 한다: `patches/series`에서 `pegboard-ui.patch`는 `pegboard-bookmark-sets.patch` 뒤이고, `main_parts.cc`·`test_hooks`·`browser/rebase/watch`를 둘이 함께 고친다. Rust만 고치는 작업 1·2·7은 그 전에 해도 된다. 3d 작업 11·12(보안 판 옮기기)가 언제나 앞선다(3-2 K23 그대로) | 사용자(3-2 다음, 2026-12-03) + 제안 |
| U31 | 시험 | (1) 데몬 단위 시험(화면 통로, 설정 쓰기, 지난 결정, 재생 판정), (2) 시험이 데몬 노릇을 하는 포크 e2e `e2e_webui`(접근 제한, 통로, 페이지), (3) 실제 데몬과 포크의 e2e(브라우저 쪽 시험 훅 `PEGBOARD_TEST_UI_*`, 시험 훅 빌드에만), (4) 업스트림 줄마다 변형 확인, (5) 사람 확인 목록 | 제안 |
| U32 | 검토 | 작업 3·4·5는 구현 검토와 따로 **보안 검토**(누가 닿나, 데이터가 어디 남나, 한도). 작업 1·7은 가벼운 검토(2b 보장, 끈 도메인) | 제안 |
| U33 | 배포 | 다음 canary(`<그때 판>-pb.<N>`)에 넣어 `release.sh`로 낸다. **게시는 사용자 승인 뒤**. stable은 canary를 며칠 써 본 뒤 승인으로 | 사용자(release.sh, 승인) |

### 접근 방식

**데이터 통로 (U4)**

| 길 | 장점 | 단점 |
|---|---|---|
| **A. 파이프 위 역방향 요청 (선택)** | 새 리스너·소켓·경로가 없다. 데몬이 이미 그 파이프의 주인이고 브라우저가 데몬을 띄우므로 서로를 따로 확인할 필요가 없다. 도메인 이벤트는 소유자에게만 가서 에이전트의 가상 연결에 새지 않는다. 판정과 파일 접근이 데몬 한 곳 | 큰 답(재생 모델, 프레임)이 데몬의 제어 연결을 함께 쓴다. 요청 번호·시간 제한·한도를 브라우저 쪽에 새로 만든다. 데몬이 다시 뜨는 동안 화면이 비어 있다 |
| B. 브라우저가 코어 API 유닉스 소켓에 붙기 | 메서드가 거의 다 있다 | 브라우저가 소켓 위치(`PEGBOARD_HOME`)와 JSON-RPC 클라이언트를 가져야 한다. 화면이 쓰는 새 메서드(프레임, 설정 쓰기)가 소켓에 생기면 같은 사용자의 모든 프로세스가 쓴다(U5 위반) |
| C. 브라우저가 녹화 디렉터리를 직접 읽기 | 프레임이 파이프를 지나지 않는다 | 2b의 판정(`model.rs`)을 C++로 다시 만든다. 지워지는 중인 녹화, 링크 거부, 보존 정리와의 경주를 두 곳이 따로 처리한다. 세션·확인은 결국 데몬에 물어야 한다 |
| D. 루프백 재생 서버를 화면이 iframe으로 | 지금 있는 것 | 요구가 금지한다(127.0.0.1). WebUI 안에 웹 출처 프레임이 생긴다 |

파이프 부하는 작업 3에서 잰다(프레임 하나의 왕복, 큰 모델 하나의 왕복, 그동안의 에이전트 명령 시간) [미확인]. 화면을 보는 동안 명령에 더해지는 시간이 2b 기준(중앙값 60ms)을 넘기면 먼저 답을 줄인다(프레임 미리 읽기 끄기, 모델을 동작 구간으로 나눠 읽기). 도메인은 한 세션만 가지므로 답을 다른 가상 연결로 옮기는 길은 없다.

**페이지와 브라우저 (U6)**: `chrome.send`(선택, 업스트림 0줄, 메시지마다 C++에서 검사) / Mojo(형이 있어 안전하지만 바인더 등록이 업스트림 줄이고 TS 바인딩 생성이 빌드를 무겁게 한다) / `chrome-untrusted://` 페이지 + `postMessage`(권한이 더 좁지만 신뢰 부모 페이지가 하나 더 든다. 사이드 패널과 같이 다시 볼 수 있다).

**확장 프로그램 막기 (U10)**: 업스트림 두 자리(선택, `chrome://feedback`과 같은 이유로 업스트림이 이미 쓰는 자리라 리베이스 충돌이 좁다) / 페이지가 열린 뒤 탐색 시작자·전환 종류로 판정해 빈 화면(업스트림 0줄이지만 `tabs.create`는 시작자가 없어 주소창 입력과 가를 수 없다. 캡처는 못 막는다) / `NavigationThrottle`(등록에 업스트림 줄이 들고 캡처는 못 막는다).

**리소스 (U13)**: GN 액션으로 C++ 배열(선택) / grit + pak(업스트림의 `chrome_paks.gni`를 고쳐야 앱에 들어간다) / C++ 원시 문자열에 손으로(스크립트를 고치기 어렵다).

**`recording open` (U18)**: 데몬이 `openUi`(선택, 데몬은 이미 신뢰하는 파이프 주인이고 경로 꼴이 고정) / CLI가 `open -b <번들 ID> chrome://pegboard/…`(외부 앱이 넘긴 `chrome://` 주소를 시작 주소로 받는지 [미확인], 받는다면 같은 사용자의 아무 프로세스나 사람 창에 그 화면을 띄운다: `openUi`도 소켓의 `recording.open`을 거치므로 수준은 같다) / 루프백 서버 유지(요구 위반).

## 5. 설계

### 5.1 화면 통로 (`pegboard_protocol.pdl`에 더함)

```
  # The built-in page (chrome://pegboard, in a person's regular profile only)
  # asks the owner. The browser checks `method` against its own list first
  # (pegboard_ui_methods.h); the owner answers every request once with
  # uiRespond. Only the owner gets the event.
  event uiRequest
    parameters
      integer requestId
      string method
      # A JSON object, at most 64 KiB.
      string params

  # The owner's answer to uiRequest `requestId`: `result` (a JSON value, at
  # most 32 MiB), `data` (bytes, at most 8 MiB: a recording frame), or
  # `error` (a code such as not_found). Ignored for an id that is not waiting
  # (answered, timed out, or from before this owner).
  command uiRespond
    parameters
      integer requestId
      optional string result
      optional binary data
      optional string error
      optional string message

  # Tells the open pages to read these again: sessions, confirmations,
  # recordings, settings. No content.
  command uiNotify
    parameters
      array of string topics

  # Opens chrome://pegboard/<path> in the most recently active window of a
  # person's regular profile (a new window of that profile when it has
  # none). path: "" or "recordings/r_" and 8 of [a-z2-7]. The one method of the
  # domain that acts on a person's profile; it can open only this page.
  command openUi
    parameters
      string path
```

- 도메인 머리말의 "모든 메서드는 에이전트 프로필의 것만"에 예외 둘을 적는다: `openUi`(사람 프로필에 이 페이지만 연다), `uiRespond`/`uiNotify`(사람 프로필의 이 페이지에 데이터만 넘긴다).
- 요청 번호: 브라우저가 1부터 늘린다(소유자가 바뀌어도 이어 간다). 소유자가 떠나면 대기 요청은 모두 `daemon_unavailable`로 끝난다(U27).
- 인자와 답을 PDL의 일반 `object`가 아니라 JSON 문자열로 싣는다: 생성기의 일반 객체 처리에 기대지 않고, 크기 한도를 문자열 길이로 바로 본다. 브라우저는 답을 `base::JSONReader`(깊이 제한 기본값)로 읽어 페이지에 `base::Value`로 넘긴다.

### 5.2 데몬 쪽 (`crates/pegboard-core/src/ui/`)

- `serve_ui(control: CdpConn, service: Weak<Service>)`: 제어 연결의 `Pegboard.uiRequest`(세션 ID 없는 것만)를 받아 메서드 목록을 검사하고, 동시에 8개까지 처리해 `Pegboard.uiRespond`로 답한다. `serve_confirmations`와 같은 자리에서 시작한다(포크 모드에서만).
- 메서드(브라우저의 목록과 같다. ★는 바꾸는 요청, U9):

| 메서드 | 하는 일 | 바탕 |
|---|---|---|
| `overview {}` | 데몬 상태(판, 브라우저 종류), 세션 목록(정책 요약, 탭 수, 마지막 명령, 녹화 ID), 기다리는 확인, 저장 공간(`totalBytes`, `keptBytes`) | `status`, `session.list`, `confirm.list`, `recording.list` |
| `recordings.list {filter, cursor?, limit≤100}` | 녹화 목록(끝/진행 중, 크기, 화면 상태, keep, 실패·거부·사람 개입 수, 세션 이름·ID). `filter`: `all`·`failed`·`kept` | `recording.list` |
| `recordings.get {recordingId}` | 재생 모델(2b `ReplayModel` + 5.7의 고침 + `tabInfo` + `visits`) | `model::build` |
| `recordings.frame {recordingId, name}` | 프레임 바이트(`data`). 이름은 `<타깃 32자>/<숫자 6~10>.jpg`만, 링크·디렉터리 밖 거부(2b 재생 서버와 같은 함수) | `replay` |
| ★`recordings.keep {recordingId, keep}` | keep 표시 | `recording.keep` |
| ★`recordings.delete {recordingId}` | 삭제(진행 중이면 `recording_running`) | `recording.delete` |
| `confirmations.history {}` | 지난 결정(U21) | 새 함수 |
| ★`confirmations.respond {confirmId, answer}` | `approve`·`deny`·`allowForSession`, `by: "ui"`(U20) | `confirm.respond` |
| `sessions.tabs {sessionId}` | 그 세션의 타깃 ID(에이전트 창 보기 단추용) | 세션 관리자 |
| ★`sessions.close {sessionId}` | 세션 닫기 | `session.close_any` |
| `settings.get {}` | 녹화 설정, 파일 판(해시), 기본 정책 표(읽기 전용), 브라우저 종류 | `recording::config` |
| ★`settings.set {recording, expectedVersion}` | 검사 → 원자적 쓰기(0600, 임시 파일 + 이름 바꾸기) → 적용(U19). 판이 다르면 `conflict` | 새 함수 |

- 오류 코드: `bad_params`, `not_found`, `recording_running`, `conflict`, `too_large`, `internal`. 메시지는 짧은 영어(페이지가 한국어로 바꾼다).
- 만든 그대로(작업 2·7): `recordings.list`의 `cursor`는 최신순 목록의 위치(숫자 글)이고 답에 `next`, `total`. 설정 판(`version`)은 파일 길이와 고정 키 SipHash. 데몬 쪽 `settings.set`과 같은 길을 실제 브라우저 시험(순정 모드, 화면이 없다)에서 부르려고 시험 훅 `test.setSettings`(시험 훅 데몬에만, 세션 토큰 필요)를 더했다. 확인 생김·끝남 알림은 응답자로 세지 않는 `ConfirmBroker::observe`로 듣는다(페이지가 열려 있어도 아무도 답할 수 없는 확인은 지금처럼 끝난다).
- 알림(U25): 세션 바뀜(`session.changed`), 확인 생김·끝남(`confirm.required`/`resolved`), 녹화 시작·끝·삭제·keep·정리, 설정 저장. 250ms 묶음.
- `recording.open`(코어 API, CLI만): 포크 모드이고 소유자가 있으면 `Pegboard.openUi`를 부르고 `{"opened": "pegboard"}`. CLI는 `opened <id> in Pegboard`를 찍는다. 순정 모드는 2b 그대로(링크와 기본 브라우저).
- 포크 모드에서는 `ReplayServer::start`를 부르지 않는다(U18).
- 설정 적용(U19): 녹화 설정을 `Arc<RwLock<RecordingConfig>>`(또는 `watch`)로 바꿔 정리·녹화기·화면 문이 지금 값을 읽게 한다. 만든 그대로(작업 7): `LiveConfig`. "빠지면 아무것도 하지 않는다"로는 부족했다(문은 지금 설정으로 주소를 판정하므로 빼는 순간 열린다): 옛 설정에서 닫혀 있던 탭은 새 화면 문 보류 `Hold::Navigation`으로 다음 주 프레임 탐색까지 닫혀 있고(같은 문서 안 이동은 탐색이 아니다), 그 탐색은 끈 페이지를 떠날 때와 같이 첫 그림을 기다린다. 끄는 도메인이 **더해지면** 녹화기가 녹화 중인 모든 탭의 지금 주 프레임 주소를 새 목록으로 판정해, 걸리면 그 탭의 문을 닫고 `off` 표시를 쓴다(들어갈 때 규칙과 같은 함수). **빠지면** 아무것도 하지 않는다(다음 탐색의 첫 그림 규칙이 연다). 보존 일수·전체 GB가 줄면 곧바로 정리를 한 번 돌린다. `max_per_recording_gb`는 새 녹화부터.

### 5.3 브라우저 쪽 중계 (`//pegboard/webui/ui_broker.{h,cc}`, `//pegboard/devtools`)

- `UiBroker`(브라우저 프로세스에 하나, UI 스레드): 지금 소유자(`PegboardHandler`의 약한 포인터), 대기 요청 표(번호 → 콜백, 기한, 페이지), 열린 페이지들(관찰자).
  - `Request(page, method, params_json, callback)`: 목록·크기·대기 수 검사 → `frontend_->UiRequest(...)` → 기한 타이머.
  - `OnRespond(id, result | data | error)`: 표에 있는 번호만, 크기 검사, 콜백. 없는 번호는 조용히 버린다(-32000도 내지 않는다: 데몬이 늦게 답한 경우).
  - `OnNotify(topics)`: 아는 주제만 페이지들에 넘긴다.
  - `OnOwnerChanged(handler | nullptr)`: 소유자가 떠나면 대기 요청 모두 실패, 페이지에 `connection: false`. 새 소유자면 `connection: true`.
- `PegboardHandler`: `Claim()` 성공 때 `UiBroker::SetOwner(this)`, 소멸 때 `ClearOwner(this)`. `UiRespond`, `UiNotify`, `OpenUi`는 소유자만(아니면 다른 메서드처럼 -32601). `OpenUi`는 경로를 정규식(`^(|recordings/r_[a-z2-7]{8})$`, 녹화 ID 꼴은 `actionlog::valid_recording_id`와 같다: `r_` + 세션 ID 본문 8자)으로 보고 U23의 창에 연다.
- 메서드 목록과 ★표시는 `pegboard_ui_methods.h` 한 곳(C++)과 `ui/methods.rs`(Rust)에 둔다. 둘이 같은지는 시험이 본다(작업 3: 데몬 목록을 시험이 읽어 페이지에서 하나씩 불러 본다).

### 5.4 WebUI (`//pegboard/webui`)

- `PegboardUIConfig : content::WebUIConfig("chrome", "pegboard")`, `IsWebUIEnabled`(U3), `CreateWebUIController` → `PegboardUI`.
- `PegboardUI : content::WebUIController`: 데이터 소스 `pegboard`를 만들고(U8 CSP, `SetRequestFilter`), `UiHandler`를 더한다.
  - 요청 필터: `index.html`(경로가 리소스가 아니면 모두), `app.js`, `replay_view.js`, `app.css`, 아이콘 SVG → 넣어 둔 바이트. `frame/<녹화 ID>/<타깃>/<파일>` → 꼴 확인 → `UiBroker` → JPEG. 그 밖은 404.
- `UiHandler : content::WebUIMessageHandler`:
  - 메시지 `request [callbackId, method, paramsJson]` → 목록 확인 → ★이면 `web_ui()->GetRenderFrameHost()->ConsumeTransientUserActivation()`이 참일 때만 → `UiBroker::Request`. 답은 `ResolveJavascriptCallback`/`RejectJavascriptCallback`.
  - 메시지 `showSession [sessionId]` → `sessions.tabs` → 그 타깃이 **에이전트 프로필의 탭일 때만** 그 탭을 고르고 그 창을 앞으로(사람 프로필 탭이면 아무것도 하지 않는다).
  - 메시지 `copy [text]`(방문한 주소 복사): 4 KiB 이하 글만 클립보드에, ★처럼 활성화 소비.
  - 알림: `FireWebUIListener("pegboard-changed", topics)`, `("pegboard-connection", bool)`. 자바스크립트가 허용된 뒤에만(`AllowJavascript`).
- 앱 메뉴(`menu_mac.mm`): "Pegboard 열기", (작업 10) "Pegboard 사이드 패널". `updater_mac.mm`의 `AppMenu()`와 같은 길로 단다.
- 여는 함수 `OpenPegboardUI(path)`: U23. `NavigateParams`, `WindowOpenDisposition::SINGLETON_TAB`, 전환 `PAGE_TRANSITION_AUTO_TOPLEVEL`.

### 5.5 업스트림 패치 (`pegboard-ui.patch`, U10, U29)

```
chrome/browser/extensions/extension_tab_util.cc   (PrepareURLForNavigation, 1175행 근처)
-      (url.host() == chrome::kChromeUIFeedbackHost
+      (url.host() == chrome::kChromeUIFeedbackHost ||
+       url.host() == "pegboard"  // Pegboard's own page (pegboard-ui.patch)
chrome/common/extensions/chrome_extensions_client.cc   (IsCapturableURL, 172행 근처)
   같은 꼴
```

- `chrome/common`은 `//pegboard`에 의존할 수 없으므로(층) 상수 대신 문자열과 주석. `BUILD.gn` 고침 없음. 어림 +4 −2.
- 그 오류 문구는 업스트림 그대로("Cannot navigate to …", "Cannot access contents of url …").
- 패치 머리말에 목적과 두 파일.

### 5.6 화면 (`browser/pegboard/webui/resources/`)

```
┌ Pegboard ───────────────────────────────────────── 데몬 연결됨 · 156.0…-pb.N ┐
│ 지금     │  열린 세션 2                                                       │
│ 기록     │  ┌ s_8fk2abcd · Default 에이전트 · 탭 3 · 마지막 명령 14:05 ───┐   │
│ 확인 (1) │  │ 에이전트가 붙인 이름: «가격 조사»                            │   │
│ 설정     │  │ 정책: eval 허용 · upload 묻기 · state 묻기 · 도메인 제한 없음 │   │
│          │  │ [에이전트 창 보기] [녹화 보기] [세션 닫기]                    │   │
│          │  └──────────────────────────────────────────────────────────────┘   │
│          │  기다리는 확인 1                                                     │
│          │  ┌ 세션 s_8fk2abcd · 업로드 · 52초 남음 ────────────────────────┐   │
│          │  │ 파일 2개를 https://example.com 에 올리려 합니다              │   │
│          │  │ [허용] [거부] [이 세션에서 계속 허용]                        │   │
└──────────┴─────────────────────────────────────────────────────────────────────┘
```

- **지금**: 위 그림. "에이전트 창 보기"는 5.4 `showSession`. 정책 요약은 기본과 다른 것만 강조.
- **기록**: 목록(시작 시각, 세션 ID·이름, 길이, 명령·실패·거부·사람 개입 수, 화면 상태, 크기, keep 별) + 거르기(전체, 실패만, keep만, 세션 이름 글). 누르면 `/recordings/<id>`.
- **기록 상세**: 머리글(2b와 같은 수, 녹화 ID, keep·삭제 단추) / 화면·동작 목록·시간축(2b 4.8의 배치와 조작: 첫 사고에서 시작, ✗⛔👤 표시 두 번 누르기, ←→, 탭 단추, 직전·직후) / 아래 칸 둘: "네트워크 · 콘솔"(켠 녹화만), "방문한 페이지"(U22). 진행 중인 녹화는 머리글에 "진행 중"과 2초마다 다시 읽기.
- **확인**: 기다리는 확인(지금 탭과 같은 카드), 지난 결정 표(시각, 세션, 분류, 결과, 누가: 브라우저 창·화면·API·세션 동안 허용, 녹화로 가기).
- **설정**: 녹화(보존 일수, 전체 GB, 녹화 하나 GB, 화면을 끄는 도메인 목록과 더하기·빼기, 저장 단추, "조이는 바뀜은 곧바로, 푸는 바뀜은 다음 탐색부터" 안내), 저장 공간(전체, keep, 지금 정리 단추는 두지 않는다: CLI `recording prune`), 기본 정책 표(읽기 전용, architecture.md 11절 표와 같은 내용), 데몬 상태.
- 연결이 없으면 모든 탭 위에 "데몬이 꺼져 있습니다. 브라우저가 다시 띄우는 중이거나 멈췄습니다(3b 알림)." 띠.
- 밝은·어두운 화면(`prefers-color-scheme`), 시스템 글꼴, 외부 자원 없음, 키보드(Tab 순서, 재생의 ←→), 접근성 이름.

### 5.7 재생 고치기 (U16, U17)

`model.rs`(판정):
- **R-e, R-d(2)**: `frame_at`의 "프레임 뒤의 탐색" 판정에서 **판정 시각과 같은 시각의 탐색은 그 시각의 화면을 지우지 않는다**(`<= at` → `< at`). 판정 시각은 "그 동작 직전"이나 "다음 동작 직전"을 뜻하므로, 그 시각에 일어난 탐색(사람 개입 항목의 자기 탐색, 다음 동작이 사람 탐색일 때)은 아직 화면에 오지 않은 것으로 본다. 프레임과 탐색이 같은 시각이면 "프레임은 새 페이지"라는 기존 규칙은 그대로.
  - 만든 그대로(작업 1): 경계만으로는 고쳐지지 않았다. 2b 녹화기는 사람 개입 항목과 그 탐색 줄을 같은 사건에서 **따로** 시각을 찍어(탐색 줄이 먼저, 마이크로초 단위로 앞) 항목 시각에는 이미 탐색이 지나 있다. 그래서 모델은 사람 개입 항목을 "같은 탭, 같은 주소, 1초 안에 앞선 탐색 줄"의 시각으로 판정하고(`moments`, 지난 녹화도 고쳐진다), 녹화기는 앞으로 두 줄에 같은 시각을 쓴다.
  - 만든 그대로(작업 1): 녹화기도 고쳤다. 끈 페이지를 떠나는 명령의 직후 캡처는 첫 그림을 기다리는 동안 건너뛰었는데(2b 4.2), 명령이 끝난 바로 뒤 첫 그림 이벤트가 오는 일이 흔해 거의 늘 빠졌다. 이제 캡처 한도(500ms) 안에서 첫 그림을 **기다렸다가** 찍는다(그 전에는 찍지 않는 규칙 그대로, 한도를 넘기면 얼어붙은 탭처럼 30초 건너뜀). 아래의 늦은 직후 프레임은 그래도 캡처가 없는 경우의 대체다.
- **R-d(2) 덧붙임**: 자기 탭의 `frameAfter`가 없고, 그 명령이 시작할 때 그 탭이 화면 꺼짐(`off`) 상태였으며 끝난 뒤 문이 열렸으면, "직후"는 명령이 끝난 뒤 그 탭의 **첫 프레임**(다음 동작 시각 전, 3초 안)이다. 화면 정보 줄에 "직후 캡처 없음 · <시각>의 화면"을 붙인다(`Screen::Frame`에 `late: true`).
- **R-d(1)**: 끈 도메인에 머문 명령은 지금처럼 프레임이 없고, 직전·직후 모두 "화면 기록 꺼짐"이어야 한다(시험으로 고정. "화면 없음"이 나오면 그 경계를 고친다). 동작 목록에 그 동작의 표시(📷 빗금)를 붙여 실패처럼 보이지 않게 한다.
- **R-a**: 모델에 `tabInfo: [{targetId, label, firstUrl, opener}]`를 더한다. `label`은 녹화 전체에서 그 탭의 첫 주소의 호스트(탐색 기록 → 화면 색인 → 동작 기록 순으로 찾는다), 없으면 "탭 n". 팝업이면 "팝업 · 호스트". 탭 단추는 "그 동작 시각의 주소"가 있으면 그 호스트, 없으면 `label`. **ID는 어디에도 글로 나오지 않는다**(단추의 `title`에도 주소나 "탭 n").

`replay_view.js`(그리기):
- **R-b**: `describe`는 `args[0] === command`이면 `args`만, 아니면 `[command, ...args]`(형식 1 녹화와 시험 데이터).
- **R-c**: 사고 표시를 시각 순으로 놓되, 앞 표시와 가로 간격이 표시 폭(14px)보다 좁으면 다음 줄(최대 3줄)에, 3줄을 넘으면 그 자리에 "+n" 묶음 표시(누르면 그 동작들의 작은 목록). 보통 동작(✓)의 점은 겹쳐도 된다.
- 데이터를 얻는 법을 바깥에서 받는다: `ReplayView({loadModel, frameUrl(name), onError})`. Pegboard 화면은 `sendWithPromise('request', 'recordings.get', …)`와 `frame/<id>/<name>`, 루프백 페이지는 `fetch('data')`와 `frames/<name>`.
- 루프백 재생 서버(순정 모드)는 `replay_view.js`를 `include_str!("../../../../../browser/pegboard/webui/resources/replay_view.js")`로 넣어 같은 이름으로 내준다(모듈 스크립트, CSP `script-src 'self'`).

### 5.8 접근 제한 정리 (요구별)

| 누가 | 열기 | 스크립트·읽기 | 데이터 통로 | 막는 것 |
|---|---|---|---|---|
| 에이전트 프로필 | 안 됨 | — | — | U3(WebUI 없음, 데이터 소스 없음) |
| 시크릿·게스트·시스템 | 안 됨 | — | — | U3 |
| 웹 페이지(어느 프로필이든) | 안 됨 | 안 됨 | 안 됨 | 업스트림(웹 → `chrome://` 탐색·프레임·요청 금지) + `frame-ancestors 'none'` |
| 확장 프로그램 | 안 됨(패치) | 안 됨(업스트림) | 안 됨 | U10 패치 두 줄, 업스트림의 제한 주소 규칙(스크립트, 디버거), 캡처 패치 |
| 에이전트 CDP(세션 프록시) | 안 됨 | 안 됨 | 안 됨 | 프록시의 프로필 판정(결정 2, 6), 도메인 메서드 -32601, 이벤트는 소유자만 |
| 같은 사용자의 로컬 프로세스 | 소켓의 `recording.open`으로 열 수 있음 | 안 됨(TCP 디버깅 포트 없음) | 안 됨 | 2a 이후 그대로(소켓 소유자 = 사람과 같은 권한, architecture.md 11절) |
| 사람(DevTools 포함) | 됨 | 됨 | 페이지를 통해 | 사람이다 |

### 5.9 시험 훅 (시험 훅 빌드에만, U31)

3b·3-2와 같은 규칙: GN 인자 `pegboard_test_hooks = true`인 빌드에만 있고, 브라우저 환경에 `PEGBOARD_TEST_HOOKS`가 있어야 한다. 배포 빌드에는 이름조차 없다(작업 9에서 `strings`로 확인).

- `PEGBOARD_TEST_UI_COMMANDS=<파일>`, `PEGBOARD_TEST_UI_LOG=<파일>`(3-2의 명령 파일 방식): `open {path, profile?}`(`OpenPegboardUI`), `eval {expr, gesture: bool}`(가장 최근 Pegboard 화면 탭에서 `ExecuteJavaScriptForTests`/`…WithUserGestureForTests`, 결과 JSON), `tabs {}`(모든 프로필의 탭 URL·WebUI 여부·프로필 종류), `state {}`(브로커의 소유자 여부, 대기 수, 열린 페이지 수).
- 실제 데몬과 함께 도는 e2e(작업 7, 8)가 쓴다. 시험이 파이프 주인인 `e2e_webui`는 CDP로 직접 붙으므로 시험 훅이 필요 없다.

### 5.10 사이드 패널 (선택, U24)

- 0단계: 156에서 사이드 패널의 WebUI 보기(`SidePanelWebUIViewT`, `WebUIContentsWrapperT`)가 컨트롤러·config에 무엇을 요구하는지, 업스트림 고침 없이 `PegboardUI`를 넣을 수 있는지 읽는다 [미확인]. `TopChromeWebUIConfig`가 필요하고 그것이 `//pegboard`에서 등록만으로 되면 진행, 업스트림 고침이 필요하면 U29 관문.
- 패치 `pegboard-side-panel.patch`: `side_panel_entry_id.h`에 `V(kPegboard, std::nullopt, "Pegboard")` 한 줄(어림 +1). 창마다 등록은 `//pegboard`의 `BrowserListObserver`에서 사람 일반 프로필 창에만.
- 화면은 같은 페이지의 좁은 배치(`?panel=1`: 지금·확인만, 기록은 탭으로 열기).

### 5.11 시험

- **개발 기기, 브라우저 없이**: `cargo test --workspace`(화면 통로·설정·지난 결정·재생 판정 단위 시험), `cargo clippy`, `cargo fmt --check`.
- **시험 기기, 개발 빌드(시험 훅)**: `e2e_replay`(순정 모드 페이지, 고친 다섯 문제), `e2e_webui`(시험이 파이프 주인), `e2e_ui_daemon`(실제 데몬, 시험 훅), `e2e_recording`의 설정 적용 시험, `e2e_bootstrap`의 리스너 시험, 그리고 3-2까지의 표준 묶음(`fork-core`, `fork-cli`)으로 퇴행 없음.
- **변형 확인**: 업스트림 줄마다, 그리고 보안 판정 줄(U3, U5, U9, 경로 꼴, 크기 한도)마다 "이 줄을 되돌리면 시험 X가 실패한다"를 컨트롤러가 증분 빌드로 확인한다.
- **사람 확인**(`docs/plans/phase3-3-notes/manual-check.md`): P1을 Pegboard 화면에서 다시(다섯 문제 포함), 모양과 어두운 화면, 키보드와 VoiceOver, 앱 메뉴, 확인 카드와 확인 창이 함께 뜰 때, 사람이 설치한 실제 확장(예: 비밀번호 관리 확장, `<all_urls>` 화면 캡처 확장)이 이 페이지에서 아무것도 못 하는지, 사이드 패널(했다면).

### 5.12 리베이스와 감시

`browser/rebase/watch`에 더할 것(패치가 고치는 두 파일은 `check`가 자동으로 넣는다):
- `content/public/browser/webui_config.h`, `webui_config_map.h`, `web_ui_data_source.h`, `web_ui_message_handler.h`, `content/public/browser/url_data_source.cc`(기본 CSP)
- `chrome/browser/chrome_browser_main.cc`(등록 순서. 3a부터 이미 감시 중이면 그대로)
- `chrome/browser/extensions/api/tabs/tabs_api.cc`(확장의 탐색 길이 `PrepareURLForNavigation`을 지나는지), `extensions/common/permissions/permissions_data.cc`(제한 주소), `chrome/browser/extensions/api/debugger/debugger_api.cc`
- `content/public/browser/render_frame_host.h`(`ConsumeTransientUserActivation`)
- (작업 10) `chrome/browser/ui/side_panel/side_panel_entry_id.h`, `side_panel_registry.h`
- 리베이스 보고서에 한 줄: 새 업스트림에 호스트 `pegboard`인 WebUI가 생겼는지(`grep -r '"pegboard"' chrome/common/webui_url_constants.cc` 등).

### 5.13 빌드와 시간

- 업스트림 파일은 `.cc` 둘(빌드 그래프 그대로). `pegboard_protocol.pdl`을 고치면 `chrome/browser/devtools`의 생성 코드가 다시 만들어진다(그 디렉터리의 프로토콜 파일 다시 컴파일). 첫 빌드 10~20분 [미확인: 작업 3에서 잰다], 그 뒤 `//pegboard`만 고친 증분은 3-2 실측 44~91초, 리소스만 고치면 링크만.
- 빈 상태 빌드 없음. 그 사이 주 트리가 새 업스트림 판으로 옮겨지면(3d 작업 11·12) 그 빌드가 먼저.
- 증분 빌드 어림: 개발 약 22번(구현과 변형 확인), 배포 약 3번(정적 확인, canary). 사이드 패널을 하면 개발 +4.
- 시험 기기: `e2e_webui` 한 바퀴 약 5~10분, `e2e_ui_daemon` 약 10분 [미확인], 표준 묶음 약 20~25분(3-2 실측 `fork-core` 1,131초).

## 6. 위험과 측정할 것

1. **파이프 부하.** 큰 재생 모델(동작 수천 개, 탭 여럿)과 프레임이 데몬 제어 연결을 쓰는 동안 에이전트 명령이 늦어질 수 있다. 작업 3에서 잰다(모델 크기, 프레임 왕복, 그동안의 명령 시간). 넘치면 미리 읽기를 끄고 모델을 동작 구간으로 나눠 읽는다(`recordings.get {from, to}`).
2. **확장이 여는 다른 길.** `tabs.duplicate`, `tabs.goBack`/`goForward`, `sessions.restore`, `tabs.reload`로 이미 있던 Pegboard 화면 탭이 다시 열릴 수 있다 [미확인]. 열려도 스크립트·디버거·캡처가 막혀 있고 바꾸는 요청은 사람의 입력이 필요하다(U9). 작업 5에서 시험하고 결과를 적는다.
3. **DevTools 확장(`devtools_page`)이 `chrome://` 페이지를 검사할 때** `inspectedWindow.eval`이 막히는지 [미확인]. 사람이 그 페이지의 DevTools를 열고 그 확장 패널을 고른 경우다. 작업 5에서 확인하고, 막히지 않으면 남는 위험으로 적는다(사람이 DevTools를 연 경우로 좁다).
4. **사용자 활성화.** `chrome.send`로 온 메시지에서 프레임의 일시적 활성화가 소비되지 않은 채 남아 있는지(페이지가 먼저 소비하지 않는지) [미확인: 작업 4]. 안 되면 바꾸는 요청에 짧은 확인 창(브라우저 쪽 Views)을 띄우는 것으로 바꾼다.
5. **2b 판정 바꿈의 파급.** `frame_at` 경계를 바꾸면 기존 단위 시험(`frame_at_rules`, `views_*`)의 기대가 바뀌는 줄이 있다. 바뀌는 기대마다 이유를 적는다. 끈 도메인의 화면이 새로 보이는 길이 없는지(직후 첫 프레임은 문이 연 뒤의 것뿐) 검토.
6. **설정을 곧바로 조이기.** 녹화기의 화면 문을 밖에서 닫는 길이 새로 생긴다. 닫힘과 진행 중인 캡처의 경주(캡처를 보낸 뒤 닫히면 2b의 "답을 받은 뒤 문을 다시 본다" 규칙으로 버린다)를 시험으로 고정한다.
7. **WebUI 등록 순서.** `PreProfileInit`에서 더한 config가 업스트림 등록과 부딪히지 않는지(같은 호스트 `CHECK`), 프로필 예열(prewarm)이 사람 프로필에서 이 페이지를 미리 만들지 않는지 [미확인].
8. **세션 이름 흉내.** 에이전트가 붙인 세션 이름이 화면의 머리줄이나 단추를 흉내 낼 수 있다(3b에서 겪었다). U20의 배치(ID 먼저, 이름은 흐린 둘째 줄, 특수 문자 바꿈)를 지금 탭과 기록에도 쓴다.
9. **일정.** 3-2 병합과 3d 작업 11·12가 언제 끼는지 모른다(U30).

## 7. 사용자에게 물을 것

작성자가 정할 수 없는 것만 모았다. 답이 없으면 괄호 안의 제안으로 진행하고, 게시만은 답 없이 하지 않는다.

1. **재생 문제 R-d의 뜻.** "화면을 끈 도메인의 명령에 직후 화면이 없다"가 (1) 끈 도메인 위에서 한 명령에 화면이 없는 것 자체인지, (2) 끈 페이지에서 **나오는** 명령(예: P1 6단계의 두 번째 `open`)의 직후가 "화면 없음"인 것인지. (1)은 설정의 뜻(그 도메인은 찍지 않는다)대로이므로 "화면 기록 꺼짐"으로 분명히 보이게만 하고, (2)는 고친다(5.7). 제안: 둘 다 위처럼 처리. (1)에서도 직후 화면을 원하면 끄는 도메인의 뜻을 바꾸는 일이라 따로 정한다.
2. **canary와 stable.** 3-3을 담은 canary의 게시(그때 `--dry-run` 출력과 함께 묻는다), 그리고 stable로 올릴 때(제안: canary를 며칠 써 본 뒤).

## 8. 만드는 쪽에 맡긴 것과 정한 값

- 맡긴 것: 화면의 색·여백·아이콘(밝은·어두운 화면을 지키는 안에서), 문구 다듬기(뜻은 그대로), 리소스를 넣는 파이썬 액션의 꼴, 지난 결정 캐시의 자료 구조, 사고 표시 묶음의 정확한 간격, 패치 각 줄의 정확한 꼴(clang-format에 맞추되 줄 수가 늘지 않게).
- 정한 값(제안): 호스트 `pegboard`, 탭 제목 "Pegboard", 앱 메뉴 "Pegboard 열기"(단축키 없음), 요청 인자 64 KiB, 답 32 MiB, 프레임 8 MiB, 대기 16/64, 시간 15초(녹화 읽기 30초), 데몬 동시 처리 8, 알림 묶음 250ms, 진행 중 녹화 다시 읽기 2초, 지난 결정 200개, 늦은 직후 프레임 3초 안, 시간축 표시 폭 14px·3줄, 복사 글 4 KiB, 기록의 확인 주체 값 `"ui"`, 패치 증가 10줄 이하(사이드 패널 따로 10줄 이하), `-j 8`.

## 9. 끝나는 조건

- 2절의 목표가 모두 시험이나 사람 확인 기록으로 고정되어 있고, 실패 조건마다 막는 시험이나 검토가 있다(5.8 표의 칸마다 시험 하나 이상).
- 업스트림 줄마다, 보안 판정 줄마다 변형 확인이 있다. 작업 3·4·5는 보안 검토를 받았다.
- 3-2까지의 표준 묶음이 3-3을 넣은 개발 빌드에서 통과한다. 배포 빌드에 시험 훅 이름이 없다. 포크에서 데몬이 세션 프록시 말고는 듣지 않는다.
- 패치 예산(`budget.sh`), 파이프 부하 측정, 증분 빌드 시간을 spike-findings에 적었다.
- 3-3을 담은 canary를 사용자 승인으로 냈고, 설치본에서 Pegboard 화면을 열어 세션·녹화·확인·설정을 사람이 확인했다.
- `browser/README.md`(Pegboard 화면 절), architecture.md(8절 재생, 11절 녹화 데이터 접근 통제와 남는 위험, 5절 패치 표와 예산, 결정 3의 도메인 예외), roadmap.md(3-3 할 일과 진행 현황), README 알려진 한계, phase2b-manual-checks.md(P1 결과)를 고쳤다.

## 9a. 만든 그대로 (작업 3~11, 2026-12-04)

작업 1·2·7은 위 해당 절에 적었다. 측정은 spike-findings.md "3-3단계 측정".

- **작업 3·4(한 커밋)**: 설계대로 `//pegboard/webui`에 등록·데이터 소스·메시지 처리·`UiBroker`, `//pegboard/devtools`에 `uiRequest`/`uiRespond`/`uiNotify`/`openUi`(주인 세션만). 다른 점: 리소스는 grit 대신 `embed_resources.py`가 C++ 배열로 넣는다(`//pegboard` 밖 `.grd`를 만들지 않으려고). 캐시 머리글은 `no-store`가 아니라 `no-cache`다: `chrome://` 응답은 HTTP 캐시에 들어가지 않고(`WebUIURLLoaderFactory`), 데이터 소스가 `no-store`를 내려면 업스트림 줄이 든다. 시험이 그렇게 고정한다. 확장 프로그램이 이미 열린 화면을 다시 여는 길(설계 6절 2)은 막지 않고 시험이 "바꾸는 요청이 나가지 않음"을 고정한다(`extension_reopen_paths_change_nothing`). `showSession`은 에이전트 프로필의 탭만 앞으로 가져오고, `copy`는 4 KiB까지 클릭이 있어야 한다.
- **작업 5**: `pegboard-ui.patch`는 업스트림 2파일 6줄(`PrepareURLForNavigation`, `IsCapturableURL`의 `chrome://feedback` 자리). 스크립트(`scripting`, `tabs.executeScript`)와 `chrome.debugger`는 업스트림이 이미 막는다(시험 `extension_cannot_script_or_debug_the_page`). 손 패치 합계 27파일 203줄.
- **작업 6**: 네 화면은 history API의 `/`, `/recordings[/<id>]`, `/confirmations`, `/settings`. 다른 점: 설정 화면에 기본 정책을 읽기만으로 보이려고 `overview`와 `settings.get`이 동작 분류마다 기본 판정을 준다. 세션 이름은 데몬의 세션 ID를 먼저, 에이전트가 붙인 이름은 흐린 둘째 줄로 보이고 제어·방향 문자는 바꿔 넣는다(머리글 흉내 막기, `a_session_name_cannot_pose_as_the_header`). 녹화 중인 녹화는 보이는 동안 2초마다 다시 읽는다.
- **작업 8**: 포크에서는 데몬이 재생 서버를 띄우지 않고(`daemon_listens_only_for_session_proxies`), `recording.open`이 `Pegboard.openUi recordings/<id>`를 부른다. CLI 출력 `opened <id> in Pegboard`(`--json`: `{"opened":"pegboard"}`). 순정 모드는 2b 그대로.
- **작업 10(관문에서 멈춤)**: 업스트림 줄은 관문 안이다(항목 ID `side_panel_entry_id.h` 1줄, 머리글이 `CHECK`하는 동작 ID `chrome_action_id.h` 1줄, `WebUIContentsWrapperT`의 `static_assert`가 보는 WebUI 이름 목록 `histograms.xml` 1줄). 그러나 사이드 패널의 WebUI는 `TopChromeWebUIController`·`TopChromeWebUIConfig`여야 하고, 같은 호스트의 탭 화면도 그 컨트롤러가 되어 확대가 꺼지고(`ZoomDisableLock`) 표시 방식이 `kUIElement`가 된다. 호스트를 따로 두면 확장 프로그램 막기 패치가 늘어난다. 탭 화면을 바꾸는 일이라 하지 않고 열린 항목으로 넘겼다(아래).
- **작업 11**: `rebase/watch`에 화면이 기대는 파일, `rebase.sh check`에 "chrome://pegboard host upstream" 줄(업스트림 `webui_url_constants.cc`에 `"pegboard"`가 있으면 알림). 159 미리 보기: `pegboard-ui.patch`는 `159.0.8154.59`에 깨끗이 얹히고 그 판에 `pegboard` 호스트는 없다.
- **작업 9(사람 확인)**: 1차(2026-12-04)와 2차(2026-12-07), 결과와 고친 것은 `phase3-3-notes/manual-check.md` 3절. 설계와 다르게 된 것: 화면의 프로필 이름은 pegboard 프로필 이름이 아니라 **브라우저 프로필 디렉터리**(`PegboardAgent`, `PegboardAgent-<이름>`)다. 확인 창(3b B14)과 기록이 그 이름을 쓰고(U20 "확인 창과 같은 내용"), "default"는 사람의 "Default" 프로필로 읽힐 수 있다. 확인 카드의 문장은 확인 창의 문장 그대로다(분류 낱말을 앞에 붙이지 않는다). 왼쪽 탭은 단추가 아니라 고정 경로 넷의 링크이고 지금 것에 `aria-current="page"`(VoiceOver가 단추에서는 읽지 않았다). U15의 "링크 없음"은 데몬에서 온 글에 대한 것이고, 시험은 이 네 링크만 빼고 센다. 페이지는 데몬이 멈췄다 다시 뜨면 timeout·데몬 없음·바쁨에서 2초부터 15초까지 늘려 가며 다시 읽는다.
- **작업 12(canary)**: 사용자 승인을 기다린다. 9절의 canary 조건은 아직이다.

## 10. 열린 항목 (3-3 뒤)

- 사이드 패널(**보류**: 작업 10을 관문에서 멈췄다, 9a절). 하려면 탭 화면의 확대를 지키는 방법(컨트롤러가 탭에서는 `TopChrome`의 확대 잠금을 건너뛰기, 또는 패널 전용 호스트와 그 확장 막기)을 먼저 정한다.
- 기본 정책 편집(5단계 설정 동기화와 함께).
- 원격 녹화 열람과 원격 화면 실시간 보기(5단계)를 이 화면에 붙이기: 화면 통로의 메서드에 릴레이 대상을 더하는 꼴이 될 것으로 본다.
- 주소창 자동 완성 목록(`chrome://chrome-urls`, 내장 주소 제안)에 `chrome://pegboard` 넣기(업스트림 줄이 든다).
- 지금 세션의 실시간 화면(에이전트 창 대신 이 화면에서).
- 번역(3b B14와 함께).
