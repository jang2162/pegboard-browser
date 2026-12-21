# 0단계 검증 스파이크 결과

- 계획: [plans/2026-11-10-phase0-spikes.md](./plans/2026-11-10-phase0-spikes.md)
- 가정의 출처: [architecture.md 12절](./architecture.md#12-미확인-가정-모음)
- 상태: 완료 (2026-11-10). 가정 13개 모두 판정. 미실시 항목은 아래 "미실시"에 모았다.
- 표기: [확인]은 이 스파이크에서 직접 관찰한 것, [미확인]은 그렇지 않은 것. 원자료는 `spikes/out/*.json` (깃 제외).

## 환경

| 항목 | 값 |
|---|---|
| 기기 | Apple Silicon (arm64), 15코어, 메모리 48GB |
| macOS | 27.2 |
| 남은 디스크 (시작 시) | 257GB |
| Node.js | 24.21.0 |
| agent-browser | 0.42.0 |
| 브라우저 | Google Chrome for Testing 157.0.8103.50 |
| 브라우저 경로 | `~/.agent-browser/browsers/chrome-157.0.8103.50/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing` |

실험 중 알게 된 것:

- Chrome 실행 인자로 `http://127.0.0.1:<포트>/...` 주소를 주면 타깃의 URL만 바뀌고 문서는 `about:blank`에 머물렀다 [확인]. 원인은 조사하지 않았다. 모든 실험은 CDP `Page.navigate`로 페이지를 연다.
- agent-browser는 `--cdp`로 붙을 때 이미 있는 탭을 채택한다. 접속 뒤 우리가 CDP로 새로 만든 탭을 따라가지 않는다 [확인].
- agent-browser의 유닉스 소켓 경로는 길이 제한이 있어, 실험에서는 소켓 디렉터리를 `/tmp/pegspike-ab`로 두었다.
- 이 기기에는 사용자가 쓰는 agent-browser 데몬(`default` 세션)이 이미 떠 있다. 실험은 소켓 디렉터리와 세션 이름을 분리해 건드리지 않았다.

## 요약

| # | 가정 | 판정 | 근거 | 설계 영향 |
|---|---|---|---|---|
| A1 | 가려진 탭에서도 CDP 자동화와 화면 캡처가 쓸 만하게 동작한다(또는 플래그나 패치로 그렇게 만들 수 있다) | **조건부** | CDP 호출 두 개를 건 세션을 유지하면 전 시나리오 통과 (`01-occluded-cdp.json`) | 플래그도 패치도 필요 없다. `pegboardd`가 에이전트 탭마다 CDP 세션을 유지해야 한다 |
| A2 | CDP 프록시로 타깃을 걸러도 agent-browser가 정상 동작한다 | **맞다** | 13개 단계 중 동작 8종 모두 성공, 사람 탭 안 보임 (`02-proxy.json`) | 결정 2 유지 |
| A3 | agent-browser가 전체 ws URL과 `--cdp-headers`만으로 우리 엔드포인트에 붙는다 | **맞다** | HTTP 탐색 요청 0건. 토큰이 틀리면 401로 실패하고 자체 브라우저를 띄우지 않음 | 프록시에 HTTP 탐색 경로가 필요 없다 |
| A4 | 최신 CDP에도 탭그룹 제어가 없다 | **맞다** | Chrome 157 프로토콜 59개 도메인에 탭그룹 관련 항목 0 (`03-protocol-groups.txt`) | `Pegboard` 도메인 또는 확장 프로그램이 필요하다 |
| A5 | 확장 프로그램의 `chrome.tabGroups`와 타깃 ID 대응으로 포크 없이 탭그룹을 제어할 수 있다 | **조건부** | 그룹 생성, 대응, 추가 모두 성공. 단 서비스 워커가 45초 유휴 뒤 사라져 호출 불가 (`03-tabgroups.json`) | 1단계 브리지는 워커를 깨워 두는 연결이 필요하다 |
| A6 | 브라우저가 자식 프로세스에 파이프 CDP를 넘기는 패치가 작다 | **맞다** (소스 읽기 기준) | 파이프 핸들러가 임의의 fd 쌍을 받는다. 공개 함수만 fd 3, 4로 고정 | 업스트림 파일 2개에 십여 줄 추가로 가능해 보인다. 빌드로 검증하지는 않았다 |
| A7 | CDP로 만든 별도 브라우저 컨텍스트는 같은 창의 탭그룹에 넣을 수 없다 | **맞다** | 별도 창에 열리고 확장 프로그램에 보이지 않음 | 세션별 쿠키 격리는 탭그룹 안에서 불가. 결정 6 유지 |
| A8 | agent-browser의 동작 정책·확인이 `--cdp` 접속에서 동작한다 | **조건부** | 동작은 하나 내부 동작명으로만 매칭. 문서의 `deny:["eval"]`은 `eval`을 막지 못함 (`02b-policy.json`) | 정책 판정은 `pegboardd`가 직접 한다 |
| A9 | agent-browser의 세션별 스트림 서버를 끌 수 있다 | **조건부** | `stream disable`로 꺼짐. 그 전까지는 인증 없이 접속됨. 시작부터 끄는 설정은 못 찾음 | 세션 생성 직후 `stream disable`을 실행한다. 짧은 노출 구간이 남는다 |
| A10 | Chromium 전체 빌드를 가진 장비로 감당할 수 있다 | **맞다** | 전체 빌드 2시간 47분, 증분 89초, 소스와 산출물 61GB (`06-build-log.txt`) | 빈 상태에서 약 3시간 20분. 빌드 중에는 기기를 쓰기 어려워 전용 빌드 장비나 캐시가 필요하다 |
| A11 | 브라우저 수준 CDP 연결에서 타깃이 어느 프로필 것인지 확실히 구분할 수 있고, 특정 프로필에 탭과 창을 만들 수 있다 | **조건부** | 구분은 확실. 그러나 `Target.createTarget`이 프로필의 컨텍스트 ID를 거부한다 (`04-profiles-a11.json`) | **프록시 설계 변경 필요.** 탭 생성을 프록시가 가로채 다른 경로로 만들어야 한다 |
| A12 | 프로필별로 쿠키, 저장소, 확장 프로그램, 사이트 권한, 설정이 나뉜다. 나뉘지 않는 항목의 목록을 만든다 | 목록 작성 (일부 미실시) | 쿠키·저장소·권한은 분리. 새는 것 2건 (`04-profiles-a12-a13.json`) | 브라우저 수준 쿠키 메서드 차단은 필수 |
| A13 | 열려 있는 프로필의 디렉터리를 복사해 새 프로필로 등록하면 로그인 상태가 유지된 채 동작한다. 브라우저를 끄지 않고 프로필을 만들고 지울 수 있다 | **맞다** (주의 1건) | 복사 6회 모두 성공, 삭제 후 브라우저 정상. 쿠키가 디스크에 쓰이기까지 30초 | 복사 직전 30초 안의 로그인은 복사본에 없을 수 있다 |

**판정 집계**: 맞다 7 (A2, A3, A4, A6, A7, A10, A13), 조건부 5 (A1, A5, A8, A9, A11), 목록 작성 1 (A12), 틀리다 0.

**1단계 착수 판정: 착수 가능.** 조건인 A1, A2, A5, A11 중 "틀리다"가 없다. 다만 A11과 A5의 결과로 설계를 고쳐야 한다(아래 "설계 변경 제안").

## 가정별 상세

### A1. 가려진 창과 탭에서의 자동화

스크립트: `spikes/01-occluded.mjs`, `spikes/01b-raise.mjs`. 대상은 100ms마다 배경색이 바뀌는 페이지. agent-browser가 `--pin-tab`으로 연 자기 탭을 측정했다.

**기본 상태에서 숨은 탭에 일어나는 일** [확인]. 같은 창의 뒤쪽 탭, 최소화한 창, 다른 창에 가려진 창 모두 같은 양상이다(`visibilityState`가 `hidden`).

| 측정 | 보이는 탭 | 숨은 탭 |
|---|---|---|
| 스냅샷, `eval`, `get url`, `fill`, `open`, `tab new` | 36~300ms | 36~300ms (정상) |
| 스크린샷 (`Page.captureScreenshot`) | 약 25ms | 28~255ms (정상) |
| `click`, `hover` | 35~60ms | **약 5.1~5.5초** (성공은 한다) |
| 화면 캡처 (`Page.startScreencast`, 10초) | 약 100프레임 | **0~1프레임** |
| `setInterval(100ms)` | 초당 10회 | 초당 1회 |
| `requestAnimationFrame` | 초당 약 75회 | 0회 |

**구성별 결과** (통과 기준: 스냅샷·클릭 성공, 스크린샷 2초 이내, 화면 캡처 10프레임 이상. 기준은 계획서에서 정한 값이다)

| 구성 | 숨은 탭 | 최소화 | 가려진 창 | 비고 |
|---|---|---|---|---|
| 기본 | 실패 | 실패 | 실패 (`01b`) | 클릭 5초, 화면 캡처 0 |
| 플래그 3개 | 실패 | 실패 | 무효 | 타이머만 회복. 클릭 5초, 화면 캡처 0 그대로 |
| CDP 호출 2개 | **통과** | **통과** | **통과** | 클릭 32~92ms, 화면 캡처 98~101프레임. 5행 모두 유효 |
| 플래그 + CDP | **통과** | **통과** | **통과** | CDP만 쓴 것과 차이 없음 |

- 플래그 3개: `--disable-backgrounding-occluded-windows --disable-renderer-backgrounding --disable-background-timer-throttling`
- CDP 호출 2개: 대상 탭에 붙은 세션에서 `Emulation.setFocusEmulationEnabled { enabled: true }`와 `Page.setWebLifecycleState { state: "active" }`. 이 세션은 agent-browser의 세션과 별개이고, 실험 동안 계속 열어 두었다.

**판정: 조건부.** 플래그도 Chromium 패치도 없이 CDP 호출 두 개로 해결된다. `pegboardd`가 에이전트 탭마다 자기 CDP 세션을 유지하는 구조(녹화용으로 이미 필요하다)와 맞는다.

**한계와 미실시**
- 화면 잠금, 다른 데스크톱 공간: 0단계에서는 **미실시.** 사람이 조작해야 하고, 화면 잠금은 작업 중인 기기를 잠그는 일이라 임의로 하지 않았다. 1단계 수동 확인에서 수행했다(2026-11-13, [phase1-manual-checks.md](./phase1-manual-checks.md)의 M1, M2, M3): 화면 잠금, 전체 화면 Space로 옮긴 창, 디스플레이 절전 모두에서 실패 0, 명령 소요 시간 7~18ms였다.
- 실험 중 사용자가 같은 화면에서 작업하고 있어 창 순서가 흔들렸다. 화면 픽셀로 가림 여부를 검증했고, 검증에 실패한 행은 무효로 처리했다. "가려진 창"의 기본 동작은 `01b`에서 `visibilityState`가 끝까지 `hidden`이었던 것으로 판단했고, 픽셀로는 확인하지 못했다.
- 포커스 에뮬레이션을 켜면 페이지는 항상 보이고 포커스가 있다고 믿는다. 가려진 동안에도 초당 75프레임으로 그린다. 전력 소모, 자동 재생 영상 같은 부작용은 재지 않았다.
- agent-browser가 창을 앞으로 끌어올리는지: `01b`에서 9개 명령을 실행하는 동안 `visibilityState`가 `hidden`으로 유지됐다. 끌어올리지 않는 것으로 보이나, 통제된 화면에서 다시 확인할 가치가 있다.

### A2, A3. 세션 범위 CDP 프록시

스크립트: `spikes/02-proxy.mjs`. 브라우저에 "사람 탭" 2개를 열어 두고, 허용 목록이 빈 프록시를 통해 agent-browser를 붙였다. 모든 명령에서 프록시 로그에 트래픽이 남는 것을 확인했다.

| 단계 | 결과 [확인] |
|---|---|
| `open` | 자기 탭을 새로 만들었다. 사람 탭 2개의 주소는 그대로 |
| `snapshot`, `click`, `fill`, `get url`, `screenshot`, `eval` | 모두 성공 |
| `tab list` | 자기 탭만 보인다. 사람 탭은 보이지 않는다 |
| `tab new` 뒤 `window.open` | 팝업 탭이 `tab list`에 보인다. 프록시가 `openerId`로 허용했다 |
| 틀린 토큰 | `401 Unauthorized`로 실패. Chrome 프로세스 수 변화 없음 (자체 브라우저를 띄우지 않았다) |
| HTTP 탐색 (`/json/version` 등) | 요청 0건 |
| `close` | **CDP 메시지를 하나도 보내지 않았다.** 브라우저와 사람 탭은 살아 있고, 에이전트가 연 탭 3개도 그대로 남았다 |

**판정: A2 맞다, A3 맞다.**

알게 된 것:
- `close`는 탭을 닫지 않는다. 세션 종료 때 탭을 닫는 일은 `pegboardd`가 해야 한다.
- 프록시가 막은 것은 사람 탭에 대한 `Target.targetCreated` 9건이었다. agent-browser는 `Browser.close`를 보내지 않았다.
- agent-browser가 쓴 CDP 메서드는 23종이다. 1단계 프록시 허용목록의 출발점이다.

```
Accessibility.enable, Accessibility.getFullAXTree, Browser.getVersion, DOM.enable,
Input.dispatchMouseEvent, Input.insertText, Network.enable, Page.captureScreenshot,
Page.enable, Page.getFrameTree, Page.navigate, Page.startScreencast, Page.stopScreencast,
Runtime.callFunctionOn, Runtime.enable, Runtime.evaluate, Runtime.runIfWaitingForDebugger,
Target.attachToTarget, Target.createTarget, Target.getTargets, Target.setAutoAttach,
Target.setDiscoverTargets, WebMCP.enable
```

이 목록은 실험한 명령 범위의 것이다. 네트워크 가로채기, 쿠키, 다운로드 같은 명령은 돌리지 않았으므로 더 있다.

**1단계 Task 7에서 덧붙인 메서드** (`crates/pegboard-core/src/proxy/filter.rs`의 `ALLOWED_METHODS`). 실제 세션에서 agent-browser 0.42.0을 돌려 프록시가 거부한 것 가운데, 보낸 CDP 세션의 페이지(또는 그 페이지의 브라우저 컨텍스트)에만 작용하는 것만 넣었다. 판정 근거는 `tests/e2e_runner.rs`의 `compatibility_matrix`.

| 메서드 | 쓰는 명령 | 넣은 이유 |
|---|---|---|
| `Network.setCookies` | `cookies set` | 페이지 세션에서는 그 탭의 프로필 쿠키에만 쓴다. 이미 허용한 `Network.setCookie`의 여러 개 판. 브라우저 수준 호출은 규칙 5가 그대로 막는다. 사람 프로필에 안 새는 것을 `cookies_set_stays_in_the_agent_profile`로 확인 |
| `Page.handleJavaScriptDialog` | `dialog accept`, `dialog dismiss` | 그 페이지에 뜬 대화상자에만 답한다. 막으면 `confirm`이 떠 있는 동안 탭의 다음 명령이 모두 멈춘다 |
| `Page.printToPDF` | `pdf` | 그 페이지를 PDF로 그려 base64로 돌려준다. 스트림(`IO.read`)을 쓰지 않는 것을 확인 |
| `DOM.getFrameOwner` | `frame` 뒤 `fill` 등 | 그 페이지 안 프레임의 소유 요소를 찾는다 |
| `Page.getLayoutMetrics` | `screenshot --full` | 그 페이지의 크기만 읽는다 |
| `Page.createIsolatedWorld` | `a11y` | 그 페이지 프레임 안에 격리된 JS 세계를 만든다 |
| `Page.addScriptToEvaluateOnNewDocument` | `vitals` | 그 페이지의 다음 문서에 스크립트를 건다. `eval`로 이미 할 수 있는 것보다 넓지 않다 |

**1단계 명령 집합** (`crates/pegboard-core/src/argv.rs`의 `GRAMMAR`, 허용목록 문법). 첫 낱말은 아래 명령이어야 하고, 그 형태에 선언된 플래그와 인자만 받는다. 전역 플래그는 `screenshot --annotate` 하나만 받는다. 파일 인자는 경로 없는 이름만 받아 `<PEGBOARD_HOME>/sessions/<세션 id>/files/` 아래로 바꾼다. URL은 프록시와 같은 `normalize_url`로 판정하고 정규화한 문자열을 넘긴다.

`open`, `back`, `forward`, `reload`, `snapshot`, `get url|title|text|html|value|attr|count|box|styles`, `is visible|enabled|checked`, `click`, `dblclick`, `hover`, `focus`, `check`, `uncheck`, `scrollintoview`, `highlight`, `fill`, `type`, `press`, `keyboard type|inserttext`, `select`, `scroll`, `drag`, `mouse move|down|up|wheel`, `find`, `wait`(`--download` 제외), `eval`, `screenshot`, `pdf`, `tab [list|new|close|<id>]`, `frame`, `dialog accept|dismiss|status`, `cookies [get|set]`, `storage local|session ...`, `console`, `errors`, `network requests`, `a11y`, `vitals`, `set viewport`

**1단계에서 지원하지 않는 명령** (README "아직 안 되는 것"에 옮겨 적는다)

| 명령 | 이유 |
|---|---|
| `upload` | `DOM.setFileInputFiles`는 브라우저가 로컬 파일을 읽어 페이지에 넘긴다. 엔드포인트만 가진 쪽이 사용자의 파일을 빼낼 수 있다 |
| `download`, `wait --download` | agent-browser가 `--cdp` 접속에서 스스로 거부하고, 저장 위치를 정하는 메서드는 브라우저 수준이다 |
| `read`, `flow` | CLI가 프록시를 거치지 않고 직접 네트워크에 나가거나 사용자의 저장소를 쓴다 |
| `inspect` | 인증 없는 루프백 DevTools 프록시를 열고 사용자의 기본 브라우저를 띄운다 |
| `diff`, `network har`, `trace`, `profiler`, `cookies set --curl`, `webmcp` | 호출자가 고른 로컬 파일을 읽거나 아무 경로에나 쓴다 |
| `network route`, `clipboard`, `react`, `pushstate` | 1단계 범위 밖. 허용목록에 없는 메서드나 페이지 밖 상태가 필요하다 |
| `cookies clear`, `set media`, `set geo`, `set offline` | 허용하지 않은 메서드(`Network.clearBrowserCookies`, `Emulation.*`, `Network.emulateNetworkConditions`)가 필요하다 |
| `session`, `close`, `connect`, `install`, `upgrade`, `record`, `stream`, `dashboard`, `mcp`, `chat`, `profiles`, `state`, `auth`, `plugin`, `doctor`, `skills`, `confirm`, `deny`, `batch` | `pegboard`가 맡는 것이거나 다른 명령을 감싸 문법 검사를 건너뛴다 |
| `tab <숫자>` | 0.42.0이 숫자 위치를 받지 않는다. `tab t1`처럼 탭 id를 쓴다 |

참고: `tab <id>` 전환은 `Page.bringToFront`를 보내고 거부당하지만 명령은 성공한다. `set viewport`는 `Browser.getWindowForTarget`을 거부당해도 성공한다. 두 메서드는 넣지 않았다.

### A8. 동작 정책과 확인

스크립트: `spikes/02b-policy.mjs`. `--cdp`로 붙은 세션에서 실험했다.

| 정책 | `eval` 결과 [확인] |
|---|---|
| `{"default":"allow","deny":["eval"]}` (문서의 예) | **실행됨. 막지 못했다** |
| `{"default":"allow","deny":["evaluate"]}` | 거부: `Action 'evaluate' denied by policy` |
| `{"default":"deny","allow":["navigate","snapshot"]}` | 거부. `get url`도 `Action 'url'`로 거부 |
| `--confirm-actions eval` | 실행됨. 확인을 요구하지 않았다 |
| `--confirm-actions evaluate` | 결과가 돌아오지 않았다 (확인 대기로 보인다) |

**판정: 조건부.** 정책은 `--cdp` 접속에서도 집행된다. 그러나 0.42.0은 문서의 분류명(`eval`, `get`)이 아니라 내부 동작명(`evaluate`, `url`)으로 매칭한다. 대조 실험으로 `--cdp` 없이도 같은 것을 확인했으므로 접속 방식과 무관하다.

설계 영향: 문서를 믿고 정책 파일을 쓰면 막히지 않는다. 정책 판정은 `pegboardd`가 명령을 넘기기 전에 직접 하고, agent-browser의 정책에는 기대지 않는다.

### A9. 세션별 스트림 서버

| 관찰 [확인] | |
|---|---|
| 기본 상태 | 세션마다 켜져 있다. `stream status`가 포트를 돌려준다 |
| 인증 없는 접속 | 루프백 WebSocket이 열리고 3초 안에 메시지 3개를 받았다 |
| `stream disable` | 성공. 이후 `enabled: false`, `port: null` |
| 시작부터 끄는 환경 변수 | 소스에서 `AGENT_BROWSER_STREAM_PORT`, `_QUALITY`, `_MAX_WIDTH`, `_MAX_HEIGHT`만 찾았다. 끄는 것은 못 찾았다 |

**판정: 조건부.** 끌 수는 있지만 세션의 첫 명령부터 `stream disable`까지는 열려 있다. 같은 기기의 다른 프로세스가 그 사이에 접속해 화면을 보고 입력을 넣을 수 있다.

1단계 Task 7에서 알게 된 것 [확인]: 스트림 서버는 데몬이 뜨자마자, 브라우저에 붙기 전에 열린다. `AGENT_BROWSER_STREAM_PORT`에 `off`, `-1`, `99999`를 줘도 무시되고 임의 포트가 열린다. 그래서 `Runner`는 데몬을 `--cdp` 없이 `stream disable`로 먼저 띄우고, 다음 명령에서야 세션 엔드포인트에 붙인다. 붙은 뒤에도 스트림은 꺼진 채다. 남는 노출은 브라우저가 연결되지 않은 데몬의 포트가 열려 있는 수십 ms(측정 약 60ms 시점에 한 번 관찰, `attach` 전체 약 130~180ms)이고, 그동안 보여 줄 화면도 넣을 입력 대상도 없다. 데몬이 죽었다 다시 뜨는 경우에도 같은 순서를 밟는다(`exec`가 데몬이 살아 있는지 매번 확인한다).

### A4, A5, A7. 탭그룹

스크립트: `spikes/03-tabgroups.mjs`, 확장 프로그램 `spikes/ext-tabgroups/`. 확장의 서비스 워커를 CDP `Runtime.evaluate`로 직접 불렀다.

| # | 실험 | 결과 [확인] |
|---|---|---|
| 1 | 프로토콜에서 탭그룹 찾기 | Chrome 157, 도메인 59개, 관련 항목 0 |
| 2 | `--load-extension`으로 로드 | 성공 (`--disable-features=DisableLoadExtensionCommandLineSwitch`와 함께) |
| 3 | 타깃 ID와 탭 ID 대응 | `chrome.debugger.getTargets()`로 대응됨 |
| 4 | 그룹 생성 | "조사", 파란색 그룹에 탭 2개 |
| 5 | 그룹 안 탭의 `window.open` | **자동으로 같은 그룹에 들어갔다** |
| 6 | CDP로 만든 탭 | 그룹 밖에 생김. 확장으로 53ms 안에 넣음 |
| 7 | 그룹에서 빠지는 것 감지 | `chrome.tabs.onUpdated`의 `groupId` 변화로 감지됨 (드래그 대신 `ungroup` 호출로 확인) |
| 8 | CDP 브라우저 컨텍스트의 탭 | 별도 창. 확장에 보이지 않아 그룹에 넣을 수 없음 |
| 9 | 45초 유휴 뒤 서비스 워커 | **타깃 목록에서 사라졌다. 호출 불가** |

**판정: A4 맞다, A5 조건부, A7 맞다.**

A5의 조건: 서비스 워커가 유휴로 내려가면 CDP로 부를 수 없고, 메모리에 있던 이벤트 기록도 사라진다. 1단계 브리지는 워커가 내려가지 않게 하거나(확장이 `pegboardd`에 연결을 유지), 내려가도 깨울 수 있는 경로(네이티브 메시징, 확장 페이지)가 있어야 한다. 어느 쪽이 되는지는 확인하지 않았다 [미확인].

**1단계 확인** [확인]: `Bridge::attach`가 에이전트 프로필 서비스 워커 타깃에 CDP 세션을 붙여 두면 워커가 내려가지 않는다. 그룹을 만든 뒤 120초 동안 아무 호출도 하지 않았는데 `members` 호출이 그대로 응답했다(`bridge_still_answers_after_two_minutes_idle` 통과). 따라서 워커를 살려 두는 것은 붙어 있는 CDP 세션이고, 확장 쪽 루프백 WebSocket 대체 경로는 필요 없어 만들지 않았다. 세션이 끊긴 경우를 대비해 호출이 '세션 없음'으로 실패하면 워커를 다시 찾아 붙고 한 번 재시도하며, 워커가 목록에 없으면 `bridge_asleep` 오류를 낸다.

### A11. 프로필 구분

스크립트: `spikes/04-profiles.mjs`. `Human` 프로필로 띄운 뒤 `Agent` 프로필 창을 추가로 열었다.

| # | 실험 | 결과 [확인] |
|---|---|---|
| 6 | 두 번째 프로필 창 열기 | 같은 사용자 데이터 디렉터리와 `--profile-directory=Agent`로 실행 파일을 한 번 더 부르면 실행 중인 브라우저에 창이 열린다. 약 0.45초 |
| 1 | 타깃별 `browserContextId` | 프로필마다 다르고, 같은 프로필의 탭끼리는 같다 |
| 2 | `Target.getBrowserContexts` | 목록은 비어 있고 `defaultBrowserContextId`만 나온다 |
| 3 | 프로필의 컨텍스트 ID로 `Target.createTarget` | **실패: `Failed to find browser context with id ...`** Human과 Agent 모두 |
| 3 | 대안: 그 프로필 탭에서 `window.open` | 성공. 같은 프로필, 같은 창에 열림 |
| 4 | Agent 탭의 팝업 | Agent 컨텍스트 유지 |
| 5 | 어느 컨텍스트가 어느 프로필인지 | 그 컨텍스트의 탭에서 `chrome://version`을 열어 프로필 경로를 읽으면 식별됨 |
| 5 | 컨텍스트 없이 `Target.createTarget` | "기본 컨텍스트"에 생긴다. **기본이 실행마다 달랐다** (한 번은 Agent, 한 번은 Human) |

**판정: 조건부.** 구분은 확실하다. 그러나 CDP로 "이 프로필에 탭을 만들어라"를 직접 지시할 수 없다.

**이것이 가장 중요한 발견이다.** agent-browser는 탭을 만들 때 컨텍스트 없이 `Target.createTarget`을 보낸다. 그대로 통과시키면 탭이 사람의 프로필에 생길 수 있다.

### A12. 프로필 사이에 새는 것

| 항목 | 결과 [확인] | 대응 |
|---|---|---|
| 쿠키, `localStorage` | 분리됨. Human에서 설정한 값이 Agent에서 안 보임 | 없음 |
| 사이트 권한 | 분리됨. Human에 준 위치 권한이 Agent에서는 `prompt` | 없음 |
| 페이지 세션의 `Network.getAllCookies` | 그 탭의 프로필 쿠키만 나옴 | 없음 |
| **브라우저 수준 `Storage.getCookies` (컨텍스트 없음)** | **기본 컨텍스트의 쿠키가 나온다. 실험에서는 Human의 쿠키가 나왔다** | 프록시가 반드시 막는다 |
| **`--load-extension`으로 올린 확장** | **두 프로필 모두에 로드된다** | 1단계 브리지 확장이 사람 프로필에도 올라간다. 확장은 에이전트 프로필의 탭만 건드리게 만들고, 3단계에서 내장 브리지로 바꾸며 없앤다 |
| 브라우저 환경설정 | 0단계 미실시. 1단계 M4(2026-11-13): 홈 버튼 표시, 기본 검색엔진, 다운로드 위치 세 가지는 프로필별로 나뉜다(사람 프로필에서 바꿔도 에이전트 프로필은 그대로) | 없음 |
| **다운로드 경로** | 0단계 미실시. 1단계 M5(2026-11-13): **에이전트 세션이 받은 파일이 macOS 사용자의 `~/Downloads`에 생긴다.** 에이전트 프로필에 다운로드 위치가 지정되어 있지 않다 | 세션별 디렉터리로 보내는 구현이 없다. 2단계에서 정한다 |

### A13. 프로필 복사

| # | 실험 | 결과 [확인] |
|---|---|---|
| 13 | 쿠키가 디스크에 쓰이기까지 | **30초.** 파일은 `Agent/Network/Cookies` |
| 14 | 브라우저를 켠 채 복사 (캐시 제외) | 58ms, 2.8MB |
| 15 | 복사본으로 창 열기 | 0.38초. 새 컨텍스트이고 쿠키와 `localStorage`가 들어 있다 |
| 16 | `Local State` 등록 | 창을 연 직후에는 목록에 없었다. 동작에는 지장이 없었다 |
| 17 | 복사본에서 쿠키 변경 | 원본은 그대로 |
| 18 | 탭을 닫고 디렉터리 삭제 | 성공. 브라우저 정상 |
| 19 | 원본이 100ms마다 쓰는 중에 5회 반복 | 5회 모두 성공 |

**판정: 맞다.** 주의: 쿠키가 디스크에 반영되는 데 30초가 걸렸다. 로그인 직후 복사하면 그 로그인이 복사본에 없을 수 있다.

한계: 실험 프로필은 2.8MB짜리 빈 프로필이다. 실제로 쓰던 큰 프로필(IndexedDB, 서비스 워커, 확장 프로그램 자료)에서의 일관성은 확인하지 않았다. 쿠키가 평문에 가까운 실험용 값이라 OS 키 저장소에 묶인 암호화가 복사본에서 풀리는지도 실제 사이트로는 확인하지 않았다.

### A6. 브라우저가 코어에 파이프 CDP를 넘기기

Extended Stable 태그 `156.0.8078.96`의 소스를 읽었다 [확인]. 빌드해서 검증한 것은 아니다.

- `content/browser/devtools/devtools_pipe_handler.{h,cc}`: `DevToolsPipeHandler(int read_fd, int write_fd, base::OnceClosure on_disconnect)`. 생성자가 임의의 fd 쌍을 받는다. 브라우저 타깃을 만들어 붙고, 읽기와 쓰기 스레드를 따로 돌린다. 전송 형식은 NUL로 끊는 JSON 또는 CBOR.
- `content/browser/devtools/devtools_agent_host_impl.cc`: 공개 함수 `DevToolsAgentHost::StartRemoteDebuggingPipeHandler(on_disconnect)`가 fd를 3과 4로 고정해 위 생성자를 부른다. 핸들러는 프로세스에 하나만 둘 수 있는 구조다(정적 변수 하나).
- `chrome/browser/devtools/remote_debugging_server.cc`: `--remote-debugging-pipe`가 있을 때만 시작한다. 그 전에 원격 디버깅 허용 설정과 기본 사용자 데이터 디렉터리 여부를 검사한다.

**판정: 맞다.** 필요한 수정은 이 정도로 보인다.
1. fd를 인자로 받는 공개 함수 하나 추가 (`devtools_agent_host.h`, `devtools_agent_host_impl.cc`, 십여 줄).
2. 새 파일(`//pegboard/`)에서 소켓 쌍을 만들고 `pegboardd`를 띄우며 한쪽을 넘기고, 다른 쪽으로 위 함수를 부른다.
3. 시작 지점에 호출 한 줄.

주의: 핸들러가 하나뿐이라 `--remote-debugging-pipe`와 동시에 쓸 수 없다. 우리 브라우저는 그 스위치를 쓰지 않으므로 문제없다. 원격 디버깅 허용 검사를 우회하게 되므로, 넘기는 상대가 우리가 띄운 `pegboardd`뿐임을 패치에서 보장해야 한다.

패치 없이 가는 대안: 앱의 실행 파일을 작은 런처로 두고, 런처가 브라우저를 `--remote-debugging-pipe`로 띄우는 부모가 된다. 1단계의 "데몬이 부모" 구성과 같다. 앱 번들 구조와 업데이트, 독(Dock) 동작에 미치는 영향은 확인하지 않았다 [미확인].

**`Pegboard` 도메인을 둘 자리** [확인: 디렉터리 목록]: `chrome/browser/devtools/protocol/`에 브라우저 쪽 핸들러가 모여 있다(`browser_handler`, `target_handler`, `extensions_handler`, `window_manager_handler`, `webmcp_handler` 등). 여기에 핸들러 파일 한 쌍을 추가하는 형태가 된다. 프로토콜 정의 파일과 등록 지점은 읽지 않았다 [미확인]. 탭그룹과 프로필의 내부 API 위치도 아직 찾지 않았다.

### A10. Chromium 빌드

Extended Stable 태그 `156.0.8078.96`을 받아 한 번 빌드했다. 스크립트는 `spikes/06-build.sh`, 소스는 저장소 밖 `~/chromium`, 원자료는 `spikes/out/06-build-log.txt`.

실측 [확인]:

| 단계 | 시간 | 디스크 |
|---|---|---|
| depot_tools 받기 | 4초 | |
| 소스 받기 (`fetch --nohooks --no-history`) | 1,161초 (19분) | 약 37GB |
| 태그 받기와 전환 | 약 4분 반 | |
| 의존성 동기화 (`gclient sync -j 3`) | 545초 (9분) | 소스 합계 52GB |
| `gn gen` | 7초 | 대상 36,370개 |
| **전체 빌드** (`autoninja chrome`) | **10,004초 (2시간 47분)** | 산출물 9.1GB, 앱 699MB |
| **증분 빌드** (브랜딩 파일 한 줄 수정) | **89초** | |
| 합계 (빈 상태에서 실행 가능한 브라우저까지) | 약 3시간 20분 | 약 61GB |

- 빌드 설정: `is_debug=false symbol_level=0 is_component_build=false target_cpu="arm64"`.
- 기기: Apple Silicon 15코어, 메모리 48GB. 전체 빌드는 `nice 10`으로 돌렸고 사용자가 같은 기기에서 작업 중이었다(부하 평균 75~176). 전용 장비라면 더 빠를 것이다.
- 결과물 실행 확인: 빌드한 `Chromium.app`이 뜨고 CDP로 `Chrome/156.0.8078.96`을 돌려주었다.
- 패치 흐름 확인: 수정을 `git diff`로 `spikes/branding-test.patch`에 내보내고, 원래대로 되돌린 뒤 `git apply --3way --check`가 통과했다.

**판정: 맞다.** 계획서의 기준(전체 8시간 이내, 증분 30분 이내)을 충족한다.

주의할 점:

- **증분 89초는 리소스 파일 한 줄을 고친 경우다.** 여러 파일이 포함하는 C++ 헤더를 고치면 훨씬 길다. 재지 않았다.
- **빌드 중에는 기기를 쓰기 어렵다.** 부하 평균이 100을 넘었다. 일상 작업 기기와 빌드 기기를 나누거나 밤에 돌려야 한다.
- **`PRODUCT_FULLNAME` 한 줄만 바꿔서는 앱 이름이 바뀌지 않았다.** `Info.plist`의 표시 이름은 그대로 `Chromium`이었다. 브랜딩 패치는 이름 여러 개와 번들 ID, 아이콘을 함께 바꿔야 한다.
- 릴리스마다 전체를 다시 빌드할 필요는 없다. 버전을 올리면 바뀐 파일만 다시 컴파일되지만, 주 버전이 바뀌면 사실상 전체 빌드에 가깝다 [미확인].

걸림돌 두 가지 [확인]:

1. **익명 요청 제한.** `gclient sync`가 기본 동시 요청 수로 돌다가 `chromium.googlesource.com`에서 HTTP 429(`Short term server-time rate limit exceeded`, `shared_anonymous`)를 받고 241초 만에 실패했다. `-j 3`으로 줄여 다시 돌리니 통과했다. CI에서도 같은 일이 생기므로 재시도와 속도 제한, 또는 깃 캐시가 필요하다.
2. **Xcode Metal 도구 모음.** 빌드가 28초 만에 `cannot execute tool 'metal' due to missing Metal Toolchain`으로 멈췄다. `xcodebuild -downloadComponent MetalToolchain`(839MB)으로 해결했다. 빌드 장비 준비 항목이다. 이 구성 요소는 이 기기의 Xcode에 설치된 채로 남아 있다.

공식 문서에서 확인한 것 [확인: `docs/mac_build_instructions.md`]: 요구 사항은 Xcode와 macOS SDK, APFS 볼륨. 외부 기여자는 맥 빌드에 원격 실행을 쓸 수 없다. 빌드를 빠르게 하는 설정으로 `is_component_build=true`(증분 빌드가 빨라짐), `symbol_level=0`, `use_lld=false`, ccache를 든다.

채널 확인 [확인: chromiumdash 조회]: Extended Stable 채널이 실제로 있고(`156.0.8078.96`) 같은 시점의 Stable(`157.0.8103.51`)보다 주 버전 하나 뒤다. 릴리스 주기는 확인하지 않았다.

**3단계 계획에 주는 것**
- CI 한 번에 최소 3시간, 디스크 60GB 이상을 잡는다. 캐시가 없으면 매번 그만큼 든다.
- 소스와 빌드 산출물을 유지하는 전용 빌드 장비(또는 캐시가 붙은 자체 러너)를 둔다. 그러면 보안 수정 릴리스 반영은 증분 빌드에 가까워진다.
- 개발 중에는 `is_component_build=true`로 빌드하고, 배포 빌드만 단일 실행 파일로 한다.

**브라우저 쪽 API 위치** [확인: 태그 `156.0.8078.96` 소스]. `Pegboard` 도메인이 부를 것들이다.

| 기능 | 위치 |
|---|---|
| 탭그룹 생성과 소속 변경 | `chrome/browser/ui/tabs/tab_strip_model.h`의 `AddToNewGroup`, `AddToExistingGroup`, `RemoveFromGroup` |
| 프로필 생성 | `chrome/browser/profiles/profile_manager.h`의 `CreateProfileAsync`, `CreateMultiProfileAsync` |
| 프로필 창 열기 | `chrome/browser/profiles/profile_window.h`의 `OpenBrowserWindowForProfile`, `FindOrCreateNewWindowForProfile` |
| 프로필 삭제 | `chrome/browser/profiles/delete_profile_helper.h`의 `MaybeScheduleProfileForDeletion` |

새 CDP 도메인을 추가할 때 건드릴 업스트림 파일은, 기존 `WindowManager` 도메인이 등록된 곳을 기준으로 `chrome/browser/devtools/inspector_protocol_config.json`, `chrome/browser/devtools/chrome_devtools_session.cc`, `chrome/browser/devtools/BUILD.gn`, 그리고 프로토콜 정의 파일이다. 정의 파일의 위치는 찾지 못했다 [미확인]. 핸들러 자체는 새 파일이다.

## 미실시

| 항목 | 이유 | 언제 |
|---|---|---|
| 화면 잠금 상태에서의 자동화 (A1) | 작업 중인 기기를 잠가야 한다 | **수행 2026-11-13 (1단계 M1).** 잠긴 동안의 11회 반복 포함 실패 0, 7~18ms. 디스플레이 절전(M3)도 같다 |
| 다른 데스크톱 공간에 있는 창 (A1) | 사람이 조작해야 한다 | **수행 2026-11-13 (1단계 M2).** 에이전트 창을 전체 화면 Space로 옮긴 상태에서 실패 0, 7~17ms. 창 모드로 두 번째 일반 데스크탑에 둔 경우는 하지 않았다 |
| 포커스 에뮬레이션의 전력 소모와 부작용 (A1) | 범위 밖 | 2단계 |
| 브라우저 환경설정, 다운로드 경로의 프로필 간 누출 (A12) | 사람이 조작해야 한다 | **수행 2026-11-13 (1단계 M4, M5).** 환경설정 세 가지는 새지 않았다. 다운로드는 기대와 달랐다: 에이전트가 받은 파일이 사람이 쓰는 `~/Downloads`에 생긴다 |
| 실제로 쓰던 큰 프로필의 복사 (A13) | 실험은 빈 프로필 | 2단계 |
| 서비스 워커를 깨워 두는 방법 (A5) | 문제만 확인 | 1단계 첫 작업 |
| C++ 헤더 수정 시 증분 빌드 시간 (A10) | 리소스 한 줄만 측정 | 3단계 |
| 파이프 CDP 패치의 실제 구현 (A6) | 소스만 읽음 | 3단계 |

실험 환경의 한계: 사용자가 같은 화면과 기기에서 작업하는 중에 실험했다. 창 순서가 흔들려 A1의 일부 행을 무효 처리했고, 빌드 시간은 다른 작업과 CPU를 나눠 쓴 값이다.

## 설계 변경 제안

사용자 승인을 받아 architecture.md와 roadmap.md에 반영했다(2026-11-10). 반영 위치는 각 항목 끝에 적었다.

1. **탭 생성을 프록시가 가로챈다 (A11).** agent-browser의 `Target.createTarget`을 브라우저에 그대로 넘기지 않는다. 프록시가 브리지를 통해 에이전트 프로필에 탭을 만들고(1단계: 에이전트 프로필의 확장이 `chrome.tabs.create`, 3단계: `Pegboard` 도메인), 그 타깃 ID를 응답으로 돌려준다. 만든 뒤 `browserContextId`가 세션의 프로필인지 확인하고, 아니면 닫고 오류를 낸다. → 결정 2
2. **컨텍스트 없는 브라우저 수준 메서드는 기본 거부 (A11, A12).** `Storage.getCookies`, `Storage.setCookies`, `Browser.grantPermissions` 등. "기본 컨텍스트"가 어느 프로필인지 실행마다 달랐으므로, 통과시키는 순간 사람 프로필에 닿을 수 있다. → 결정 2, 11절
3. **가려진 탭 대응은 CDP 호출 두 개로 한다 (A1).** `pegboardd`가 세션 탭마다 유지하는 CDP 세션에서 포커스 에뮬레이션과 수명 상태를 설정한다. 5절 패치 목록의 "백그라운드 렌더링 유지" 패치는 뺀다. → 결정 2, 5절
4. **정책 판정은 `pegboardd`가 한다 (A8).** agent-browser의 `--action-policy`와 `--confirm-actions`에는 기대지 않는다. 11절의 "쓸 수 있으면 그것을 쓰고"를 지운다. → 11절
5. **세션을 만들면 곧바로 `stream disable`을 실행한다 (A9).** 남는 노출 구간은 11절 "남는 위험"에 적는다. 업스트림에 시작 시 비활성화 옵션을 제안할 만하다. → 6절, 11절
6. **세션 종료 때 탭은 `pegboardd`가 닫는다 (A2).** agent-browser의 `close`는 탭을 남긴다. → 6절
7. **1단계 브리지는 서비스 워커 수명을 다룬다 (A5).** 확장이 `pegboardd`에 연결을 유지하는 방식을 1단계 첫 작업에서 검증한다. → 결정 3, 로드맵 1단계
8. **프로필 복사 전 쿠키 반영을 기다린다 (A13).** 복사 직전 30초 안에 바뀐 쿠키는 CDP로 읽어 복사본에 넣는 보완을 검토한다. → 6절 복사 방식
9. **에이전트 프로필 창은 실행 파일을 다시 불러 연다 (A11).** `--profile-directory=<이름>`. 3단계에서는 `Pegboard` 도메인으로 바꾼다. → 6절 에이전트 프로필

## 2a단계 측정

2a단계 작업 4(주소 규칙), 5(다운로드), 7(클립보드)이 고를 방법을 정하려고 Chrome for Testing 157.0.8103.78에서 쟀다(2026-11-13). 스크립트는 `spikes/20-request-guard.mjs`, `21-downloads.mjs`, `22-clipboard.mjs`(1라운드)와 `23-clipboard-defences.mjs`, `24-websocket.mjs`, `25-private-names.mjs`, `26-coverage.mjs`, `27-contexts-downloads.mjs`(2라운드)이고 각각 두 번 이상 돌렸다. **2라운드(검토 뒤 보정)와 3라운드(일곱 항목 재측정)에서 앞선 결론의 일부를 고쳤다. 고친 곳에는 "2라운드" 또는 "3라운드"라고 적었다.** 3라운드 스크립트는 `28-policy-persistence.mjs`, `29-tab-creation.mjs`, `30-iframe-download.mjs`, `31-csp-reserve.mjs`이고 `23`(A3 분리, A7)과 `26`(D3)도 고쳤다. 재지 않은 것은 "미측정"으로 적고 맨 끝에 모았다. 아래 줄은 마지막 실행의 출력이다. 두 번 사이에 달라진 것은 밀리초 수치와, 같은 밀리초에 찍힌 사건의 선후 판정 한 건(G4 조합 11)뿐이다. 전체 출력은 `docs/plans/phase2a-notes/task-2-report.md`에 있다. 표기는 위와 같다: [확인]은 직접 관찰한 것.

공통 설정: 임시 user-data-dir에 프로필 둘(`Human`, `Agent`)을 1단계 `04-profiles.mjs`와 같은 방식으로 연다. 1라운드의 21과 22의 모든 실행에서 기본 브라우저 컨텍스트는 `Agent`였고(20은 확인하지 않았다) `Human`의 컨텍스트 ID는 거절됐다. **2라운드(E절)에서 원인을 쟀다: `Browser.setDownloadBehavior`와 `Browser.setPermission`이 받아들이는 ID는 그 순간의 "기본 컨텍스트"(`defaultBrowserContextId`) 하나뿐이고, 기본 컨텍스트는 마지막으로 활성화된 프로필을 따라 바뀐다.** 스크립트는 이제 시작할 때 브라우저 버전(`BROWSER:`)과 기본 컨텍스트(`DEFAULT_CONTEXT:`)를 출력한다. 용어: P는 `pegboardd` 역을 하는 브라우저 연결, A는 에이전트 역을 하는 연결이다. 프록시를 거치지 않은 Chrome의 동작이다. 프록시 필터에 관한 말은 모두 `crates/pegboard-core/src/proxy/filter.rs`를 읽은 것이지 실행한 것이 아니다(문장마다 "필터를 읽음"이라고 적었다).

### G. 요청 가로채기 (`20-request-guard.mjs`)

**G1. 어떤 요청이 `Fetch.requestPaused`로 잡히는가** [확인]. 세 가지 걸기 방식으로 같은 페이지(`/g1`)를 열었다. A: P가 에이전트 탭의 페이지 세션에만 `Fetch.enable`. B: 거기에 페이지 수준 `Target.setAutoAttach`(`waitForDebuggerOnStart`)를 더하고 새로 붙은 타깃마다 `Fetch.enable`. C: 브라우저 수준 `Target.setAutoAttach`.

| 요청 | A 페이지 세션만 | B +페이지 자동 연결 | C +브라우저 자동 연결 |
|---|---|---|---|
| 주 프레임 탐색 (`Page.navigate`) | 잡힘 | 잡힘 | 잡힘 |
| iframe 요소와 이미지(같은 사이트) | 잡힘 | 잡힘 | 잡힘 |
| **다른 사이트 iframe(OOPIF) 안의 하위 요청, 그 안에서 `Runtime.evaluate`로 낸 `fetch`**(2라운드 D1) | **못 잡음**(서버는 받음. iframe 문서 요청 자체는 부모 페이지 세션이 봄) | 잡힘(iframe 세션) | 잡힘(iframe 세션) |
| 페이지 스크립트의 `fetch`, `XMLHttpRequest`, `sendBeacon` | 잡힘 | 잡힘 | 잡힘 |
| `Runtime.evaluate`로 낸 `fetch` | **잡힘** | 잡힘 | 잡힘 |
| 전용 워커의 스크립트와 그 워커의 `fetch` | 잡힘(페이지 세션이 본다. 워커 타깃에는 `Fetch.enable`이 없다: `'Fetch.enable' wasn't found`) | 잡힘 | 잡힘 |
| 공유 워커의 스크립트 | 잡힘 | 잡힘 | 잡힘 |
| 공유 워커가 낸 `fetch` | **못 잡음** | **못 잡음** | 잡힘(`shared_worker` 세션) |
| 서비스 워커의 **주 스크립트** 요청 | 못 잡음 | 1라운드는 "잡힘"이었으나 **2라운드 D2에서는 20번 중 0번**(세션을 붙이고 `Fetch.enable`하는 때를 재개 전후로 바꿔도). 3라운드 D2 재측정(같은 스크립트에서 방식당 10번, 두 번 실행): **B(페이지 세션 자동 연결 + 페이지 세션 `Fetch.enable`) 1/10 (`service_worker` 세션이 잡음, 두 실행에서 같은 횟수), C(브라우저 수준 자동 연결) 0/10**. 즉 1라운드 B의 "잡힘"은 가끔(10번 중 1번) 일어나는 일이었고 대개는 못 잡는다 | 못 잡음(0/10) |
| 서비스 워커가 낸 `fetch` | **못 잡음** | 잡힘(`service_worker` 세션) | 잡힘 |
| 웹소켓 핸드셰이크 | **못 잡음** | **못 잡음** | **못 잡음** |

- `G1: evalFetch and pageFetch caught with page-session Fetch: PASS; not caught in phase A (page session only): websocket,sharedWorkerFetch,serviceWorkerScript,serviceWorkerFetch`
- `G1.websocket: handshake never reaches Fetch.requestPaused (phases A, B, C); Network.webSocketCreated at P with Network.enable: ["ws://127.0.0.1:PORT/t/ws?p=A"] (observation only; blocking it was not measured)` 웹소켓은 서버에 도달했고(핸드셰이크 도착), 가로채기는 URL을 알려 주는 `Network.webSocketCreated` 이벤트를 받았을 뿐이다. 막을 수 있는지는 재지 않았다.
- 서비스 워커가 `respondWith`로 처리하는 요청은 **페이지 세션에서 안 보인다** (G4.serviceWorker 참고).
- **3라운드 D2(서비스 워커 주 스크립트, 방식별 횟수)**: 고유한 서비스 워커 10개씩. B: 주 스크립트 요청 1/10 잡힘(그 한 번은 `service_worker` 세션), `importScripts` 10/10, 설치 때 낸 `fetch` 10/10. C: 주 스크립트 0/10, `importScripts` 10/10, `fetch` 10/10. 서버는 두 방식 모두 20번 중 20번 주 스크립트를 받았다. 가끔 잡히는 한 번이 있으므로 "순수한 메커니즘"이라고만 말할 수 없고 경주가 한 번 섞였다고 읽어야 한다(원인은 가르지 않았다).
- **2라운드 D2(서비스 워커 스크립트)**: 고유한 서비스 워커를 등록할 때마다(순서당 5번, 전체를 두 번 실행) 주 스크립트 요청은 20번 중 20번 모두 못 잡았다(서비스 워커 타깃이 생기기 전에 가져오는 요청이어서 "경주"가 아니라 "메커니즘"으로 보인다). `importScripts`와 설치 때 낸 `fetch`는 `service_worker` 세션에 `Fetch.enable`을 한 경우 잡혔다: 재개 전에 켠 경우 10/10, 재개 뒤에 켠 경우도 10/10이다(앞서 한 번 따로 돌렸을 때 재개 뒤 켠 쪽에서 1번 놓친 일이 있어 경주 가능성은 배제하지 못한다).
- **2라운드 D3(어디에 `Fetch.enable`을 걸 수 있는가)**: `sessionId` 없이 브라우저 수준 연결에서 한 `Fetch.enable`이 **받아들여졌고** 에이전트 탭, 같은 프로필의 다른 탭, **사람 프로필 탭**의 요청과 `fetch`를 모두 붙들었다(`Target.attachToBrowserTarget`로 만든 세션에서도 같다). 다른 사이트 iframe의 하위 요청과 팝업의 첫 요청도 잡혔다. **blob 전용 워커의 `fetch`는 2라운드에서 "안 잡혔다"고 적었으나 그것은 시험 오류였다**(blob 워커 안의 상대 주소 `/ok`는 `blob:` 기준이라 요청이 나가지 않았다). 3라운드에 절대 주소로 고쳐 다시 쟀다(방식마다 3번, 두 번 실행): 페이지 세션 `Fetch`만, 페이지 세션 `Fetch` + 페이지 수준 자동 연결, 브라우저 수준 `Fetch.enable` 모두 **3/3 잡혔다**(각각 페이지 세션, 페이지 세션, 브라우저 세션이 잡음. 서버도 받음). 탭 세션에만 건 `Fetch.enable`은 다른 탭에 적용되지 않았다. `Network.setRequestInterception`은 없다(`'Network.setRequestInterception' wasn't found`). 즉 1라운드의 "컨텍스트 전체에 한 번에 거는 방법은 없다"는 틀렸다: 브라우저 수준 `Fetch.enable`은 컨텍스트를 가리지 않고 전부 붙든다(사람 프로필 포함). 컨텍스트별로 거르는 일은 처리기가 해야 한다.

**G2. 요청 단계와 응답 단계에서 보이는 것** [확인].
- `G2.request`: 요청 단계 이벤트의 필드는 `requestId, request{url, method, headers, initialPriority, referrerPolicy}, frameId, resourceType, networkId`. **원격 주소 필드는 없다.** 이름(URL)만 보인다.
- `G2.response`: 응답 단계(`requestStage: Response`) 이벤트는 거기에 `responseStatusCode, responseStatusText, responseHeaders`가 붙는다. `{"remoteIpAtPause":null,"remoteIpAfter500ms":null,"responseReceivedBeforePauseEvent":false}`: 붙들고 있는 동안 `Network.responseReceived`(원격 IP가 들어 있는 이벤트)는 **오지 않았다**(500ms 기다림).
- 풀어 주면 `Network.responseReceived`가 1~2ms 뒤에 오고, 페이지가 응답 헤더를 받는 것과 같은 때다(`ripAfterContinue.receivedByP_msAfterContinue` 1~2, `pageGotHeadersAt_msAfterContinue` 1~2). 즉 IP를 알았을 때는 이미 페이지가 응답을 받은 뒤다.
- `Fetch.getResponseBody`는 붙들고 있는 동안 된다(`ok:16chars`). 본문은 읽히지만 원격 IP는 알 수 없다.
- `G2.redirect: {"requestStageOnly":["/t/redirect","/t/body<-redirect"],"bothStages":["Request::/t/redirect","Response:302:/t/redirect","Request::/t/body:redirected","Response:200:/t/body:redirected"]}`: 리다이렉트의 각 단계가 새 `requestPaused`로 온다. 이동한 곳의 요청에는 `redirectedRequestId`가 붙는다.
- `G2.cut: PASS body not delivered (ERR:Failed to fetch); server was contacted: true`: 응답 단계에서 `Fetch.failRequest`(`BlockedByClient`)를 하면 페이지는 본문을 받지 못하고 `Failed to fetch`가 된다. 그러나 서버는 요청을 받았다(부작용은 일어난다).

**G3. 공개 이름이 사설 주소로 풀릴 때** [확인]. `--host-resolver-rules`로 한 번의 실행에 세 이름을 매핑했다(계획은 따로 실행하라고 했으나 같은 결과를 한 번에 얻었다): `loop.test`→`127.0.0.1`, `lan.test`→이 기기의 사설 LAN 주소(서버가 거기서도 듣게 했다), `ten.test`→`10.255.255.1`(라우팅 안 됨).
- 요청 단계: 세 이름 모두 호스트 이름만 보인다. 요청 단계에서 400ms 붙들어 두는 동안 서버는 연락받지 않았다(`serverContactedBeforeRequestStageContinue:false`).
- 응답 단계: `loop`, `lan` 모두 붙들고 있는 동안 원격 IP를 알 수 없었다(`ripAtResponsePause:null`, `ripWithin600ms:null`). 풀어 준 뒤에야 `127.0.0.1`과 사설 LAN 주소가 `Network.responseReceived`로 왔고, 그때 본문은 이미 페이지에 갔다(`bodyReachedPage:true`).
- `ten.test`: 요청 단계는 보이나 응답이 오지 않았다. `Network.loadingFailed`도 9초 동안 없었고 페이지의 `fetch`는 9005ms에 시간 초과(`ERR:timeout`), 서버 접촉 0.
- 결론: **응답 도착 때의 실제 원격 주소로 본문 전에 끊는다는 설계 5.3의 방법은 쓸 수 없다.** 요청 단계의 이름 판정만 가능하다. 이름을 `pegboardd`가 따로 풀어 보는 방법 등은 재지 않았다.

**G4. 에이전트 쪽 연결이 가로채기를 끄거나 가릴 수 있는가** [확인].
- `G4.switchOff: A's Fetch.disable=ok; P still caught after: Fetch.disable=true, Network.setBypassServiceWorker=true, Network.disable=true, Target.setAutoAttach(off)=true => PASS`: A의 `Fetch.disable`, `Network.setBypassServiceWorker`, `Network.disable`, `Target.setAutoAttach(끄기)`는 P의 가로채기를 끄지 못한다(Fetch 상태는 세션마다 따로다).
- `G4.steal`: A가 P가 붙든 요청의 `requestId`로 `Fetch.continueRequest`/`failRequest`/`fulfillRequest`를 보내면 `Invalid InterceptionId.`로 거절된다. 자기가 `Fetch.enable`을 했을 때도 같다(앞서 안 했을 때는 `Fetch domain is not enabled`).
- **두 세션 모두 `Fetch.enable`을 했을 때 누가 먼저 판정하는가**: 1라운드는 "가장 새로 만든 세션"이라고 적었으나 2라운드 D5(조합마다 5번, 조합 7개, 매번 같은 결과)에서 **단일 규칙으로 설명되지 않는다**. P=차단(`failRequest`), A=`fulfillRequest`일 때 페이지가 본 것: 세션을 P→A 순으로 만들었으면 A가 이김(A만 봄, 2조합: `Fetch.enable` 순서 둘 다); 세션을 A→P 순으로 만들었으면 A가 이김(둘 다 봄, 2조합); P의 *연결*이 A의 연결보다 나중이고 세션 A→P이면 P가 이김(P만 봄, 2조합); P의 연결이 나중이고 세션 P→A이면 A가 이김(A만 봄, 1조합). `Fetch.enable` 순서는 결과에 영향이 없었다. 세션 나이나 연결 나이 어느 하나로 규칙을 말할 수 없으므로 "에이전트 쪽 세션이 `Fetch.enable`을 할 수 있으면 P의 차단이 이길 보장이 없다"만 확인된 사실이다. 아래 조합 3 이하의 1라운드 서술은 이 표로 대체한다. 조합 9: P보다 **나중에 만든 A의 새 세션**이 `fulfillRequest`하면 P는 그 요청을 보지도 못하고 페이지는 `OK:FROM-A2`를 받는다(`P saw=false A saw=true`). 즉 `Fetch.enable`을 할 수 있는 클라이언트는 P의 차단을 우회할 수 있는 조합이 있다. 한쪽이 응답을 만들거나 실패시키면 뒤의 세션은 그 요청을 보지 못한다.
- 프록시 필터(`crates/pegboard-core/src/proxy/filter.rs`, 읽었을 뿐 실행하지 않음)는 허용 목록 방식이고 `Fetch.*`와 `Network.setBypassServiceWorker`는 목록에 없다. 브라우저 수준 `Fetch.`/`Network.`/`Storage.`는 따로 거절한다. 그래서 위 우회는 필터가 막는 것으로 보인다(필터를 읽음. 프록시로 시험하지 않았다). `Target.setAutoAttach`(페이지 수준)와 `Target.attachToTarget`은 허용 목록에 있다.
- `G4.serviceWorker: {"pageControlledBySW":true,"pageFetch_caughtByP_pageSessionOnly":[],"pageFetch_caughtByP_whenAbypassesSW":["page:XHR"],"caughtByP_whenPAlsoAttachedToSwTarget":["service_worker:XHR:sw=1"],"serverHitsInOrder_plain_bypass_withSw":["SW","page","SW"]}`: 서비스 워커가 `respondWith(fetch(...))`로 처리하는 페이지의 요청은 P의 페이지 세션에서 **보이지 않고**, 서비스 워커가 낸 요청은 P가 그 타깃에도 붙어 `Fetch.enable`을 해야 보인다. `Network.setBypassServiceWorker`는 A가 켜도 P가 덜 보게 만들지는 않는다(켜면 페이지 요청이 P에게 보인다). 서비스 워커는 에이전트 프로필에 속한다(`browserContextId`가 `Agent`).
- `G4.workerRace`: 전용 워커의 요청은 페이지 세션을 거쳐 P에게 보이므로(G1), A가 워커를 먼저 재개해도 숨기지 못한다. 서비스 워커와 공유 워커에 대한 같은 경주는 재지 않았다.

**G5. 가로채기의 수명과 범위** [확인].
- `G5.closeReleases`: P의 연결을 닫으면 붙들려 있던 요청은 **서버로 나가 정상 응답을 받았고**(`OK:not found`는 서버의 404 본문), 그 뒤 요청도 가로채기 없이 나간다. 연결이 끊기면 열려 버린다(fail-open).
- 탭 세션에 거는 `Fetch.enable`은 탭마다 걸어야 한다(브라우저 수준 `Fetch.enable`은 D3처럼 전부 붙든다). 에이전트 탭에서 `window.open`으로 연 탭의 첫 요청은 가로채지 못했다(자동 연결을 안 건 경우, 페이지 수준 자동 연결을 건 경우 모두. 페이지 수준 자동 연결은 팝업을 붙여 주지 않는다: 붙은 것은 워커와 서비스 워커뿐).
- **브라우저 수준 `Target.setAutoAttach`(`waitForDebuggerOnStart: true`)를 걸면** 팝업이 `page/Agent/wait`로 붙고, `Fetch.enable` 뒤 `Runtime.runIfWaitingForDebugger`로 재개하면 팝업의 첫 요청과 하위 요청이 모두 잡혔다(`G5.popupBrowserAutoAttach: {"firstRequestCaught":true,"subresourceCaught":true,...}`). 같은 방식으로 **사람 프로필의 새 탭도** `page/Human/wait`로 붙어 재개될 때까지 멈춘다.
- 브라우저가 URL을 줘서 새 창을 여는 경우(`--profile-directory=Agent --new-window <URL>`)는 브라우저 수준 자동 연결로 붙어도 첫 요청을 못 잡았다. `Target.setDiscoverTargets`로 알아채고 뒤늦게 붙는 방법도 못 잡았다(`G5.newWindow: discoverThenAttach firstRequestCaught:false, browserAutoAttachWait firstRequestCaught:false`). 이미 붙은 탭에서 `Page.navigate`하는 요청은 잡힌다(G1 `nav`).

**G6. 지연** [확인]. 같은 탭에서 `fetch` 100번(순차, 로컬 서버): `G6: mean per request (100 sequential fetches): baseline 0.39ms (runs 0.49/0.29); request-stage 0.54ms (+0.15); request+response stage 0.56ms (+0.17)`. 요청 하나에 더하는 지연은 0.2ms 안팎이다(처리기가 즉시 풀어 줄 때).

**2라운드 D4. 탭을 어떻게 열면 첫 요청이 잡히는가** [확인]. 브라우저 수준 자동 연결(`waitForDebuggerOnStart: true`)을 다른 연결이 쥐고 있고, 붙은 페이지에서 `Fetch.enable`을 한 뒤 재개한다. 번들된 브리지 확장(`extension/bridge`, 읽기만 함)을 `--load-extension`으로 올리고 그 서비스 워커에서 `chrome.tabs.create`를 직접 불렀다. 경우마다 3번.

| 탭을 여는 방법 | 첫 요청 |
|---|---|
| `chrome.tabs.create({url: <주소>})` | **못 잡음**(3/3. 서버는 받음) |
| 같은 호출, `waitForDebuggerOnStart` 없이 자동 연결 | 못 잡음(3/3) |
| `chrome.tabs.create({url:'about:blank'})` 뒤 CDP `Page.navigate` (2라운드에서 "현재 제품이 하는 방식"이라고 적은 것은 틀렸다. 제품은 아래의 `tabs.update`를 쓴다) | 잡힘(3/3) |
| `window.open` | 잡힘(3/3) |
| `target=_blank` 링크 클릭(`Input.dispatchMouseEvent`) | 잡힘(3/3) |
| `--new-window <주소>`(브라우저 실행 파일을 다시 부름) | 못 잡음(3/3) |

**3라운드 D4b. 제품이 실제로 하는 경로** [확인]. `extension/bridge/sw.js`의 `createTab`은 `chrome.tabs.create({url:'about:blank', active:false})`, `chrome.tabs.group`, 그리고 `chrome.tabs.update(tab.id, {url})`로 이동한다(읽음. `data:`는 이제 `bridge.rs`가 CDP `Page.navigate`로 한다고 함: 이 시험은 `http` 주소만). 번들된 확장의 `self.peg.createGroup`과 `self.peg.createTab`을 그대로 불러 이 순서를 재현했다(수정 없음). 다른 연결이 `Target.setAutoAttach {autoAttach:true, waitForDebuggerOnStart:true, flatten:true}`를 쥐고 새 페이지 타깃마다 `Fetch.enable` 뒤 `Runtime.runIfWaitingForDebugger`. 방식마다 10번(두 번 실행):

| 걸기 방식 | `tabs.update` 이동의 첫 요청 |
|---|---|
| X: 브라우저 수준 자동 연결 + 새 페이지 타깃마다 `Fetch.enable`(재개 전) | **10/10 잡힘**(서버도 10/10 받음, 자원 종류 `Document`) |
| Y: 브라우저 수준 `Fetch.enable`(`sessionId` 없음) + 재개만 하는 자동 연결 | 10/10 잡힘 |
| Z: 브라우저 수준 `Fetch.enable`만(자동 연결 없음) | 10/10 잡힘 |

즉 제품의 `about:blank` → `tabs.update(url)` 경로의 첫 요청은 잡힌다. 잡히지 않는 것은 `chrome.tabs.create({url:<주소>})`로 처음부터 주소를 주는 경로와 `--new-window <주소>`이다(위 표).

**작업 4가 쓸 방법(측정된 사실만).**
- 컨텍스트 전체 요청을 붙들려면 브라우저 수준 `Fetch.enable`(D3)이 있다. 이것은 사람 프로필의 요청도 붙들므로 처리기가 `browserContextId`나 탭으로 거르고 나머지는 즉시 풀어야 한다. 대안은 탭 세션마다 거는 것이다(그 경우 새 탭, 팝업, 다른 사이트 iframe 세션에 직접 붙어야 한다).
- 다른 사이트 iframe 안의 요청은 탭 세션의 `Fetch.enable`로는 안 보인다. 브라우저 수준 `Fetch.enable` 또는 iframe 세션이 필요하다(D1). blob 전용 워커의 `fetch`는 페이지 세션, 페이지 수준 자동 연결, 브라우저 수준 `Fetch.enable` 모두에서 잡힌다(3라운드 D3, 2라운드의 "안 잡힘"은 시험 오류), 서비스 워커의 주 스크립트 요청은 거의 못 잡았다(B 1/10, C 0/10, D2). 서비스 워커/공유 워커가 낸 요청은 그 타깃에 붙어서 `Fetch.enable`을 해야 보인다.
- 새 탭은 현재 제품처럼 `about:blank`로 만든 뒤 `chrome.tabs.update`로 이동하면 첫 요청이 잡힌다(3라운드 D4b, 10/10). `chrome.tabs.create({url})`과 `--new-window <주소>`는 첫 요청을 못 잡는다(D4).
- 판정은 요청 단계의 URL(이름, 리터럴 IP)로 한다. 응답 단계에서 원격 주소를 알 수 없으므로(G2, G3) 이름이 사설 주소로 풀리는 경우는 N절을 본다.
- 웹소켓은 `Fetch`로 못 막는다. 막는 수단은 B절을 본다.
- P의 연결이 끊기면 가로채기가 풀리므로(G5) 그동안 세션 명령을 받지 않는다. 프록시 허용 목록에 `Fetch.*`가 없다는 것(필터를 읽음)을 시험으로 고정한다.

### B. 웹소켓 (2라운드, `24-websocket.mjs`)

루프백 포트와, 사설 LAN 주소로 매핑한 이름(`--host-resolver-rules`)을 대상으로 했다. 기준선: 둘 다 열리고 서버가 업그레이드를 받는다 [확인].
- **B1 `Network.setBlockedURLs`**: `ws://*`, `wss://*`, 호스트 패턴(`*://127.0.0.1:*/ws`, `ws://lan.test:*`), 경로(`*/ws`), `urlPatterns`(`ws://*`)를 모두 받아들이지만 **웹소켓은 막히지 않았다**(서버가 업그레이드를 받고 페이지는 `open`). 같은 목록이 `fetch`는 막는다(`blocked:Failed to fetch`). `*lan.test*`는 `failed to parse as a URLPattern`.
- **B2 CSP `connect-src`**: 응답 단계에서 `Fetch.continueResponse`에 헤더를 더하면 **CSP가 적용되지 않았다**(`securitypolicyviolation` 없음, 연결 모두 통과). `Fetch.getResponseBody`로 본문을 받아 `Fetch.fulfillRequest`로 헤더를 더해 다시 내려 주면 **적용되었다**: 목록에 없는 호스트로의 `new WebSocket`, `fetch`, XHR, EventSource가 막혔고(서버 접촉 없음), 같은 CSP를 물려받는 `about:blank`/`srcdoc`/`data:`/`blob:` iframe과 blob 워커도 막혔다. 그러나 (1) **허용된 연결이 멈췄다. LNA 권한을 주면 해소됨(원인은 추정, `31-csp-reserve.mjs`)**: 다시 내려 준(`fulfillRequest`) 문서는 CSP를 더하지 않아도(V1) 루프백 웹소켓과 사설 이름으로의 `fetch`가 4초 안에 열리지 않았다(3/3, 서버는 핸드셰이크를 못 받음). 같은 문서 동일 출처 `fetch`는 됐다. 통과시킨 응답(V0)과 `continueResponse`로 CSP만 더한 응답(V3, CSP는 적용 안 됨)은 모두 열렸다. 응답 본문은 143바이트 전부, 읽기 상태는 `complete`, 페이지 스크립트도 실행되었으니 본문이나 로딩의 문제는 아니고 원본 헤더(`content-type`, `x-orig`, `date`, `connection`, `keep-alive`, `transfer-encoding`)를 그대로 쓴 것(V1, V2)이든 `content-length`를 넣은 것(V4)이든 같았다. 헤더를 `content-type`과 CSP만으로 새로 짠 경우(V6)와 `default-src *`(V5)는 멈추지 않고 곧바로 오류가 났다(**왜 곧바로 오류가 나는지는 설명하지 못했다**, 미규명). 멈춤의 원인으로 **Local Network Access 대기를 추정한다**(직접 확인한 것은 권한을 주면 풀린다는 것까지): 다시 내려 준 문서는 실제 원격 주소가 없어 로컬 주소 공간으로 분류되지 않고, 그 문서의 루프백/사설 요청이 권한 대기(또는 실패)가 된다(N2의 공개 출처 시험과 같은 증상). 고침을 측정했다: `Browser.setPermission`으로 그 출처에 `local-network-access`/`local-network`/`loopback-network`를 `granted`로 주면(셋 모두 받아들여짐) 다시 내려 준 문서에서 **허용 호스트 웹소켓이 열리고**(3/3, 2~3ms, 서버가 업그레이드를 받음), 허용 호스트 `fetch`가 되고, `connect-src *`에서 사설 이름 `fetch`도 되며, **허용 목록 CSP(루프백 호스트만)에서는 사설 이름 `fetch`가 `Failed to fetch`로 막혔다**(3/3). **주의: 31의 `lan.test`는 `startProbe`를 `lan` 옵션 없이 써서 `127.0.0.1`로 풀리는 루프백 이름이다. 이 시험의 "사설 이름"은 진짜 사설 LAN 주소가 아니고, 진짜 사설 주소에서의 결과는 재지 않았다(미측정).** 그러므로 2라운드 B2의 "막혔다" 결과(목록에 없는 사설 이름으로의 `fetch`/웹소켓)는 이 LNA 대기와 섞여 있었고, 권한을 준 상태의 CSP 효과는 `fetch`로만 3라운드에 재확인했다(웹소켓이 CSP 때문에 거절되는 것은 2라운드 스크래치 시험의 `securitypolicyviolation`로 보았으나 권한을 준 상태의 웹소켓 거절은 다시 재지 않았다: 미측정). 2라운드 문서가 인용한 일회용 스크립트는 지웠고 이 시험은 커밋된 `31-csp-reserve.mjs`다. (2) 스크립트 주소에서 가져오는 전용 워커는 막히지 않았다(스크립트 응답에 헤더를 더해도 `open`이었고 그 훅이 워커 응답에 맞았는지는 가르지 못했다), (3) 페이지 세션에만 훅을 걸면 `window.open` 팝업의 문서에는 CSP가 붙지 않았다, (4) `sendBeacon`은 `true`를 돌려줬지만 서버 도달 여부는 실행 전체 기록이어서 가르지 못했다(미측정), (5) 최상위 `data:`/`blob:` 탐색은 `Fetch` 이벤트가 없다. 그 탐색의 웹소켓은 CSP가 없는 조건에서도 `error`였으므로 CSP의 효과로 읽을 수 없다(미측정).
- **B3 `Network.webSocketCreated`/`webSocketWillSendHandshakeRequest`**: P에게 오는 시각이 서버가 업그레이드를 받는 시각과 같은 밀리초였다(차 0~1ms). 이벤트에 반응해 `Network.emulateNetworkConditions {offline:true}`를 보내도 그 핸드셰이크는 서버에 도달했다(1회). 이미 열린 소켓은 오프라인 에뮬레이션 뒤에도 `open`으로 남았다. 오프라인 상태에서 **새로 여는** 웹소켓은 서버에 도달하지 못했다(`error`). 단 이것은 그 탭의 모든 네트워크를 끊는 뭉툭한 방법이다. `Network.emulateNetworkConditionsByRule`은 받아들여지지만 `ws://*` 오프라인 규칙이 웹소켓을 막지 못했다. 탐색으로 소켓을 닫는 것은 뭉툭하고 서버 쪽 확인은 안 했다.
- **B4 `window.WebSocket` 교체(약한 척도)**: 주 월드에서는 막힌다(`SecurityError`). 우회: 전용 워커 안(`open`), `sandbox="allow-scripts"` iframe(`open`), 격리 월드(`open`)는 뚫렸고 `about:blank` iframe은 주입이 있어 막혔다.
- **B5 WebTransport / WebRTC**: WebTransport는 HTTP/3 서버가 없어 미측정(API는 있음). WebRTC 데이터 채널은 이 설정에서 기준선도 연결되지 않아(6초 무응답) 막는 수단의 효과를 못 쟀다.
- 결론: **웹소켓을 막을 수 있는지는 확정되지 않았다.** 측정된 것: (가) CDP의 차단 목록과 `Fetch`는 못 막는다. (나) 응답을 다시 내려 주는 CSP는 LNA 권한을 같이 주면 허용 호스트는 통과시키고 목록에 없는 호스트 `fetch`는 막지만(웹소켓 거절은 재측정 못 함), 워커, 팝업, `data:` 문서에 구멍이 있다. (다) 오프라인 에뮬레이션은 새 소켓을 막지만 그 탭의 모든 네트워크를 끊는다.

### N. 공개 이름이 사설 주소로 풀릴 때 (2라운드, `25-private-names.mjs`)

- **N1 `pegboardd`가 요청 단계에서 이름을 풀어 보는 방법** [확인, 메커니즘만]. 처리기에서 `dns.lookup`을 하고 사설 주소면 `Fetch.failRequest`했다. 100번 평균(로컬 서버 `fetch`): 가로채기 없음 0.28ms, 처리기가 바로 풀기 0.54ms, 처리기 + `localhost` 조회 0.71ms(조회 자체 0.2ms), 처리기 + 매번 다른 `*.localhost` 이름 조회 0.89ms(조회 0.4ms). **이것은 "로컬 해석기(`*.localhost`) 하한"이다**: `*.localhost`는 시스템이 즉시 돌려주므로(모두 2개 주소를 돌려줬다) 외부 DNS 질의가 필요한 이름의 지연은 재지 않았다(미측정). `localhost`가 사설(루프백)로 판정되면 요청이 `Failed to fetch`로 실패한다. **남는 틈**: 시스템 해석기에는 답이 없는 이름(`--host-resolver-rules`로 Chrome에만 매핑한 `loop.test`, `lan.test`, `pub.test`는 모두 `ENOTFOUND`)을 Chrome은 풀어 연결했다. 즉 데몬의 조회와 Chrome의 해석이 다를 수 있다는 것을 이 방법으로 보였다. DNS-over-HTTPS, 두 번째 조회가 다른 주소를 주는 경우(rebinding)는 DNS 서버가 없어 미측정이다.
- **N2 Chrome 157 자체의 보호** [확인]. 공개 출처는 `--ip-address-space-overrides=127.0.0.1:<포트>=public`으로 만들었다(그 서버가 공개 주소 공간으로 분류됨). 기본 플래그에서 그 페이지가 루프백 서버와 사설 이름으로 낸 `fetch`(단순, 사용자 헤더, `no-cors`), 이미지, 웹소켓은 **모두 5초 안에 대답이 없었고 서버는 요청을 받지 못했다**(권한 창이 대기 중인 것으로 보이나 권한 창은 보지 않았다). 같은 요청을 루프백 페이지에서 하면 도달한다(대조). `--enable-features=LocalNetworkAccessChecks`(기본과 같음), 거기에 `LocalNetworkAccessWebSocketsTargetAddressSpace`를 더한 것도 같은 결과였다. `--disable-features=LocalNetworkAccessChecks`이면 전부 도달했고 웹소켓도 열렸다. 시도한 이름(바이너리 문자열에서 확인한 것): `LocalNetworkAccessChecks`, `LocalNetworkAccessWebSocketsTargetAddressSpace`, 그리고 스위치 `ip-address-space-overrides`(기능 `LocalNetworkAccessIpAddressSpaceOverrides`). 별도로 `Browser.setPermission`에 권한 이름을 시도했다: `local-network-access`, `local-network`, `loopback-network`는 받아들여졌고(`granted`를 준 뒤 같은 페이지의 루프백 `fetch`가 도달했다), `private-network-access`와 `local-network-access-loopback`은 `Invalid PermissionDescriptor name`. 의미: Chrome 157은 기본으로 공개 출처 페이지의 사설/루프백 하위 요청을 권한 대기로 붙들고 `pegboardd`가 `Browser.setPermission`으로 허용을 정할 수 있다(셋 중 어느 이름이 효과를 냈는지는 가르지 않았고 `denied`로 건 경우는 재지 않았다). **한계**: 이것은 하위 요청에 대한 보호이고, 에이전트가 공개 이름이 사설 주소로 풀리는 주소로 최상위 탐색을 하는 것은 막지 않는다(루프백 페이지는 루프백에 닿는다는 대조 결과는 있으나 공개 이름의 최상위 탐색은 따로 재지 않았다: 미측정). 주소 공간은 테스트용 스위치로 만든 분류이다.
- **N3 IPv6, 매핑 주소, HTTPS** [확인]. 요청 단계에서 모두 보았다. `URL.hostname`은 `[::1]`, `[::ffff:7f00:1]`(점 표기 `[::ffff:127.0.0.1]`도 16진 표기로 정규화됨), `2130706433`과 `0x7f.0.0.1`과 `127.1`은 `127.0.0.1`, `0.0.0.0`으로 정규화되어 오고 HTTPS(`--ignore-certificate-errors`)도 같은 방식으로 보인다. 단순한 검사(IPv4 대역과 `::1`)는 **IPv4 매핑 IPv6(`[::ffff:7f00:1]`)를 사설로 판정하지 못했다**(그 요청은 도달했다). 끝에 점이 있는 이름(`loop.test.`)은 매핑되지 않아 실패했다. 검사기는 `URL`로 정규화한 뒤 매핑 주소를 풀어서 봐야 한다.
- 결론: **이름이 사설 주소로 풀리는 경우를 막을 수 있는지**: 데몬 쪽 조회는 지연이 작지만 Chrome과 해석이 다를 수 있어 완전하지 않다. Chrome의 기본 대기는 공개 출처 페이지의 하위 요청에만 적용되었다. 최상위 탐색을 막는 수단은 측정되지 않았다.

### L. 다운로드 (`21-downloads.mjs`)

정책으로 받은 파일은 임시 폴더로 갔다. 그러나 일부 실행은 **일부러** 정책이 없는 상태를 만들어(정책이 없는 사람 프로필의 다운로드, 정책 연결이 사라진 뒤의 다운로드, 2라운드 F3) 파일이 사용자의 `~/Downloads`에 떨어지게 두었다가 지웠다(L1b, L5, F3이 재는 것이다). 그 파일은 실행마다 새로 만든 무작위 ID가 이름에 들어 있었고 스크립트가 끝에(종료 신호와 설정 실패 때도) 그 ID가 든 파일만 지웠다.

**L1. 프로필마다 다른 폴더를 가질 수 있는가** [확인].
- `L1.perProfile: PASS: ... D1 set Agent dir by browserContextId (ok) ...; agent download landed: {"agentDir":true,...}; human download landed: {"userDownloadsByName":true}`: 에이전트 컨텍스트 ID로 건 정책(`allowAndName`, `eventsEnabled:true`)은 에이전트 프로필의 다운로드를 그 폴더로 보냈고 사람 프로필에는 번지지 않았다(사람 쪽 다운로드는 정책이 없어 `~/Downloads`로 갔다).
- **2라운드 E로 고친 것**: 1라운드는 "사람 프로필의 컨텍스트 ID는 거절된다"고 했으나 그것은 그 실행에서 `Agent`가 기본 컨텍스트였기 때문이다. 받아들여지는 ID는 **그 순간의 기본 컨텍스트 하나뿐**이고 컨텍스트 ID 없이 걸어도 그 기본 컨텍스트에 걸린다(E절). "프로필마다 다른 폴더"는 "지금 기본인 프로필에만 걸 수 있다"이다.
- 이벤트(`Browser.downloadWillBegin`, `downloadProgress`)는 `eventsEnabled`로 건 연결에 오고, **컨텍스트와 상관없이 브라우저 전체의 다운로드가 온다**: 에이전트 컨텍스트에 정책을 건 연결이 사람 프로필의 다운로드 시작도 받았다. 걸러내는 일은 `pegboardd`가 해야 한다.
- **2라운드 F3(정책 연결과 이벤트 연결을 나눔)**: 이벤트 연결 E는 `allowAndName`+`eventsEnabled:true`, 정책 연결 D는 `eventsEnabled:false`로 각각 폴더를 걸었다. 나중에 건 쪽의 폴더로 간다. 정책 연결 D를 닫은 뒤에도 E에는 시작과 완료 이벤트가 계속 왔다. 파일이 어디로 가는지는 누가 나중에 걸었는가에 달렸다: D가 나중에 건 경우 D를 닫자 다운로드가 `~/Downloads`로 갔고(E는 이벤트를 받음), E가 나중에 건 경우 D를 닫아도 E의 폴더로 갔다. 둘 다 닫으면 `~/Downloads`로 가고 이벤트도 없다. 따라서 이벤트를 받는 연결과 정책 연결이 같아야 "연결이 닫힌 틈"이 "이벤트 없음 + 기본 폴더"로 이어진다.
- `L1b` (같은 컨텍스트에 연결 둘): 나중에 건 연결의 폴더가 이긴다. **나중 연결을 닫으면 먼저 건 연결의 정책이 되살아나지 않는다**: 이후 에이전트 다운로드는 `~/Downloads`로 갔다. 연결 하나가 두 컨텍스트를 쥐는 것은 사람 쪽이 거절되어 재지 못했다.

**L2. 다운로드를 탭으로 찾을 수 있는가** [확인]. `Browser.downloadWillBegin`의 `frameId`로 찾는다. 주 프레임의 `frameId`는 그 탭의 `targetId`와 같다. 아래는 모든 시나리오가 에이전트 탭으로 풀렸다는 뜻이다.

| 시나리오 | 찾은 방법 |
|---|---|
| 링크 클릭 (`a.click()`) | `frameId == targetId`(page, Agent). 프레임 트리로도 같은 탭 |
| 주소로 직접 이동(`Page.navigate`), `blob:` 다운로드 | 같다 |
| `window.open`으로 연 탭(바로 닫힘) | `frameId == targetId`인 타깃이 이미 사라졌어도 `targetCreated`로 만들어 둔 표에서 찾는다. `openerId`가 에이전트 탭을 가리킨다. 사라진 뒤에는 프레임 트리로는 못 찾는다 |
| 같은 사이트 iframe의 링크(실제 마우스 클릭) | `targetId`로는 못 찾고 **그 탭의 `Page.getFrameTree`에서** 자식 프레임으로 찾는다 |
| 다른 사이트 iframe(OOPIF), **(가) iframe 문서 자체가 첨부 파일로 탐색되는 경우**(2라운드 F1, `/xdl`) | 그 탭의 `Page.getFrameTree`에 다운로드의 `frameId`가 들어 있어 탭(에이전트 탭)을 찾았다(사람 탭에는 없음. 두 번 같은 결과) |
| 다른 사이트 iframe(OOPIF), **(나) 이미 로드된 iframe 안의 링크를 눌러 받는 경우**(1라운드 시나리오, 3라운드 F1b) | `frameId`는 **iframe 타깃의 `targetId`**이고 최상위 탭의 `Page.getFrameTree`에는 **없다**(3/3). 최상위 탭은 `Target.getTargets`/`Target.getTargetInfo`의 iframe 타깃 `parentFrameId`로(4라운드에서 탭 `targetId`와 **비교했고 같았다**, 두 번 실행 각 3/3), 또는 iframe 세션의 `Page.getFrameTree`가 돌려주는 `frame.parentId`(탭 `targetId`와 같았다)로 찾았다(3/3, `openerId`는 없음) |
| 서비스 워커가 `client.navigate`로 시킨 다운로드, 서비스 워커가 만든 `Content-Disposition` 응답 | 해당 클라이언트 탭의 `frameId` |
| 사람 프로필 탭의 다운로드(`JS click`) | `frameId == targetId`(page, **Human**) |

- `L2: link click resolves to an Agent tab: PASS; all agent scenarios resolved: ...=true ...; human tab, synthetic mouse click (hidden window): NO downloadWillBegin; human tab, JS click: resolves to Human: true (a real person's click: not measured)`
- 사람이 그 창에서 직접 누른 다운로드는 재지 못했다. 가려진 사람 창에 `Input.dispatchMouseEvent`로 낸 클릭은 12초를 기다려도 다운로드를 시작하지 못했다. 실제 사람의 클릭은 사람이 해야 한다.
- 1라운드 요약의 "resolved"는 "탭을 찾음"이 아니라 "타깃을 찾음"을 포함했다. 2라운드 F1: 다른 사이트 iframe의 다운로드는 `Page.getFrameTree`(각 페이지 세션에 `Page.enable` 뒤)로 탭을 찾는다. 이때 `Target.getTargets`의 페이지 타깃에는 `openerId`와 `parentFrameId`가 없었고 iframe 타깃은 이미 사라져 있었다(`iframeTargetIsTheFrameOfTheDownload:false`). 그래서 (가) 시나리오에서 "탭을 찾는 방법"은 모든 에이전트 탭의 프레임 트리를 훑는 것이다. **3라운드 F1b**(`30-iframe-download.mjs`, 로드된 다른 사이트 iframe 안의 링크를 실제 마우스 클릭, 탭과 iframe 타깃에 `Page.enable`, 3번 두 번 실행): 이 시나리오에서는 최상위 탭의 `Page.getFrameTree`가 iframe 프레임을 담지 않아(`frames:1`) 그 방법으로는 못 찾는다. iframe 타깃은 존재했고(`type:iframe`, 에이전트 컨텍스트) `Target.getTargets`와 `Target.getTargetInfo`의 `parentFrameId`가 최상위 탭의 프레임 id(= 탭 `targetId`)였으며, iframe 세션의 `Page.getFrameTree`도 `frame.parentId`로 같은 id를 줬다. 따라서 탭을 찾으려면 두 방법 모두 필요하다: 다운로드의 `frameId`가 어느 페이지의 프레임 트리에 있으면 그 탭, 아니면 그 `frameId`가 `iframe` 타깃이면 그 타깃의 `parentFrameId`가 가리키는 탭이다(iframe 타깃이 이미 사라진 뒤의 다운로드는 이 방법으로 못 찾는다: 미측정).
- **2라운드 F2(완료된 파일 옮기기)**: `completed` 이벤트 시점에 정책 폴더의 `guid` 파일 크기가 기대한 크기와 같았고(1 MiB, 3 MB, `Content-Length` 없는 1.5 MB 각 1번) 이동(`rename`)이 성공했고 정책 폴더에 다시 나타나지 않았고 그 `guid`의 이벤트가 더 오지 않았다. 파일이 닫혀 있었는지는 이 결과(크기 일치, 이름 변경 성공, 800ms 뒤 재출현 없음)로만 말할 수 있다.
- **2라운드 F4(빈 새 탭의 첫 탐색이 다운로드)**: `chrome.tabs.create({url:<다운로드 주소>})`와 `Target.createTarget({url:<다운로드 주소>})`는 탭이 닫히고(`pagesAfter`가 늘지 않음) 타깃이 사라지며(`targetDestroyed` 1, `detachedFromTarget` 1) 세션이 끊긴다(자동 연결로 멈춘 채 붙었다가 재개한 것이어서 그 전에 스크립트가 쥔 세션은 없다). `deny`이면 `canceled` 이벤트 1개와 파일 없음, `allowAndName`이면 `completed` 1개와 정책 폴더에 파일 1개(`~/Downloads`에는 없음). `about:blank`로 만든 뒤 CDP로 다운로드 주소로 이동하면 탭이 남고(`pagesAfter` +1) 세션은 계속 대답한다(결과는 같다: `deny`는 취소, `allowAndName`은 파일).

**L3. 취소와 한도** [확인].
- `Browser.cancelDownload {guid, browserContextId}`가 된다(41~51ms에 응답, 서버는 연결이 끊긴 것을 봄, 상태 `canceled`). 취소 뒤 정책 폴더에 부분 파일은 남지 않았다(`leftover files []`). 진행 중에는 정책 폴더에 `guid` 이름의 부분 파일이 있고 커진다(L5).
- `L3.withContentLength: ... totalBytes first reported 30000000 ...`: `Content-Length`가 있으면 첫 `downloadProgress`부터 `totalBytes`를 알려 준다(0바이트 시점에 선언된 크기가 한도를 넘는 것을 알 수 있다). 없으면(`nolen`) `totalBytes`는 0이다.
- **진행 이벤트는 약 500ms에 한 번 온다**(`ms between events [2,514,4]`, `received series [0,0,6553600,0]`). 한도(예: 2 MiB)를 넘은 것을 본 첫 이벤트의 `receivedBytes`는 약 6.3~6.5 MiB였고(서버가 초당 약 13MB를 보냄), 서버는 취소가 걸리기까지 6.5 MiB를 보냈다. 한도를 넘는 양은 전송 속도에 500ms를 곱한 만큼이다. `canceled` 이벤트의 `receivedBytes`는 0이다.

**L4. 저장 파일 이름** [확인]. `allowAndName`이면 정책 폴더에 `guid`(대문자 UUID 모양) 이름으로 저장된다(`file on disk is named by the download guid: true`). 원래 이름은 `Browser.downloadWillBegin.suggestedFilename`에서 얻는다: `filename="..."`은 그대로, `filename*=UTF-8''...`은 디코드된 `한글-....txt`, `filename="../../x.txt"`는 `_.._x.txt`로 정리되고, 헤더가 없으면 URL의 마지막 조각(`plain.bin`).

**L5. 정책 연결이 닫혔을 때** [확인].
- `L5: policy connection closed after {"state":"inProgress","received":851968}; the download FINISHED (server sent all); ... the finished file landed: {"agentDir":true,"userDownloads":false} ... events after close seen on: []`: 진행 중이던 다운로드는 **정해 둔 폴더로 끝까지 받아졌다**(4,000,000바이트). 그러나 **그 연결(정책을 건 연결)에는 이벤트가 더 오지 않는다**(완료 이벤트도). 이벤트를 따로 켠 다른 연결이 있었다면 받는다(F3). 1라운드 L5에는 그런 연결이 없었다.
- 연결이 닫힌 뒤에 시작한 다운로드는 `~/Downloads`로 간다(이름으로 찾았다). 그 다운로드의 시작 이벤트도 아무에게도 가지 않는다(`L5.afterLoss`: `landed: null`, 이벤트를 본 연결 없음).

**작업 5가 쓸 방법.** 기본 컨텍스트가 바뀔 수 있다는 점(E절)을 먼저 처리해야 한다. 정책 연결을 두고(받아들여지는 컨텍스트 ID는 그 순간의 기본 컨텍스트 하나뿐이다) `allowAndName` + `eventsEnabled`로 `pegboardd` 전용 폴더에 받게 한다. `downloadWillBegin.frameId`를 `targetCreated`로 쌓은 표(주 프레임은 `frameId == targetId`, 팝업은 `openerId`)와 모든 에이전트 탭의 `Page.getFrameTree`(다른 사이트 iframe 포함, F1)로 세션을 찾고, 사람 프로필의 이벤트(같은 연결에 온다)는 무시한다. 진행 이벤트로 한도를 검사하고(500ms 간격이라 한도를 넘는 양이 생기므로 한도에 여유를 두거나 `totalBytes`가 한도를 넘으면 시작 즉시 취소) `cancelDownload`로 끊는다. `Content-Length` 없는 다운로드는 `totalBytes`가 0이라 진행 이벤트의 `receivedBytes`로만 안다. 세션 폴더로의 이동은 `completed` 이벤트의 `guid` 파일을 옮기는 것이다. 정책 연결이 끊기면 그 프로필의 세션은 명령을 받지 않아야 한다(끊긴 뒤 시작한 다운로드는 `~/Downloads`로 간다). 새 연결을 걸어도 이전 연결의 정책은 되살아나지 않으므로 다시 걸어야 하고, 같은 컨텍스트에 연결 둘이 걸리지 않게 한다.

### C. 클립보드 (`22-clipboard.mjs`, 2라운드 `23-clipboard-defences.mjs`)

시작할 때 `pbpaste`로 저장하고 끝에서 `pbcopy`로 되돌렸다(종료 신호와 예외에서도). 측정 때 클립보드는 비어 있었고 끝난 뒤에도 비어 있다.

**C1. 권한을 주지 않은 에이전트 프로필 탭** [확인]. 기본 권한 상태는 `clipboard-read: prompt`, `clipboard-write: granted`.
- 쓰기: 사용자 제스처가 있는 `Runtime.evaluate`의 `writeText`가 **시스템 클립보드를 바꾼다**(포커스 에뮬레이션을 켰을 때). 제스처가 없으면 쓰이지 않는다(`PENDING`, 시스템 클립보드 그대로). 포커스 에뮬레이션이 없고 창이 앞에 없으면 `NotAllowedError: ... Document is not focused`. 페이지의 클릭 처리기에서 낸 `writeText`와 `clipboard.write`는 실제 마우스 클릭(`Input.dispatchMouseEvent`)이면 포커스 에뮬레이션 없이도 쓰인다.
- 읽기: `readText`는 기본이 `prompt`라서 **사람이 눌러 줄 권한 창을 기다리며 대답이 오지 않는다**(`PENDING: no answer in 5s`). 거부가 아니라 대기다.
- `C1.withFocusEmulation: ... W1_writeText_evaluate_gesture=CHANGED to expected marker (page: ok); W1b_writeText_evaluate_noGesture=unchanged (page: PENDING: no answer in 5s); W2_writeText_realClickHandler=CHANGED ...; R1_readText_evaluate_gesture=saw "PENDING: no answer in 5s"; R2_readText_realClickHandler=saw "ERR NotAllowedError ..."`

**C2. `Browser.setPermission` / `grantPermissions` / `resetPermissions`** [확인].
- `Browser.setPermission {permission:{name:"clipboard-read"|"clipboard-write"}, setting:"denied", origin, browserContextId}`가 된다. `clipboard-sanitized-write`는 `Invalid PermissionDescriptor name: clipboard-sanitized-write`. `grantPermissions`의 `clipboardReadWrite`, `clipboardSanitizedWrite`는 허용만 하고 거부는 없다. `Human`의 컨텍스트 ID는 그 실행에서 `Failed to find browser context for id ...`로 거절됐다(원인은 E절: 기본 컨텍스트가 아닌 ID는 받지 않는다).
- 거부 뒤: `writeText`(제스처, 클릭 처리기)와 `clipboard.write`는 `NotAllowedError ... Write permission denied`, `readText`는 `NotAllowedError`.
- 범위(`C2.scope`, 한 번도 권한 창이 뜬 적 없는 출처 `c.test`로 잼): **프로필(컨텍스트) × 출처 단위**다. 같은 프로필 같은 출처의 다른 탭에도 걸려 있고(`sameOriginNewTabSameProfile: read denied, write denied`), 다른 출처(`localhost`)에는 안 걸리고, 사람 프로필 탭에도 안 걸린다. **탭 단위는 없다.** `origin`을 안 주면 그 컨텍스트의 모든 출처에 걸린다(`noOriginGiven_otherOrigin: denied/denied`).
- **설정한 연결을 닫으면 설정이 사라진다**(`agentTabAfterSetterConnectionClosed: read prompt, write granted`). `resetPermissions`도 같은 효과다. 다운로드 정책과 같은 수명이다.
- 주의: 같은 출처에서 `readText`를 기다리게 두면 권한 창이 뜨고 반복되면 Chrome이 그 출처의 읽기를 `denied`로 막아 둔다(우리가 걸지 않았는데도 `denied`가 남았다). 범위 측정은 그래서 따로 새 출처로 했다.

**C3. `document.execCommand('copy')`와 `'paste'`** [확인].
- `copy`는 **제스처가 있으면(평가에 `userGesture:true`, 또는 페이지 클릭 처리기) 시스템 클립보드를 바꾸고, 클립보드 권한을 전부 거부해도 똑같이 바꾼다**(`C3: ... with all clipboard permissions denied [W3_... =CHANGED to expected marker, W4_execCommandCopy_realClickHandler=CHANGED ...]`). 제스처가 없으면 `false`이고 바뀌지 않는다. `execCommand('paste')`는 아무것도 읽어 오지 못했다.
- 포커스: 포커스 에뮬레이션이 없을 때 평가로 낸 `copy`는 `false`지만 실제 마우스 클릭으로 낸 것은 쓰인다(클릭이 문서에 포커스를 준다). 즉 포커스 에뮬레이션을 끄는 것은 방어가 아니다.
- 막는 방법: 다른 `pegboardd` 연결이 `Page.addScriptToEvaluateOnNewDocument`로 `Document.prototype.execCommand = ()=>false`를 넣으면 클릭 처리기의 `copy`도 막혔다(`C3.override: overrideActiveInPage:true, realClickWithOverride: pageSaw "false", system "unchanged"`). 같은 페이지의 iframe에서도 `false`였다. 그러나 (1) 키 입력의 `commands:["copy"]` 경로는 이것으로 안 막힌다(`keyCommandsWithOverride: CHANGED`), (2) **주입한 연결을 닫으면 주입이 사라져 다시 쓰인다**(`overrideActiveAfterInjectingConnectionClosed:false`), (3) 새 탭과 팝업에는 따로 주입해야 한다. 이 주입이 우회되는지는 2라운드 C6~C10에서 쟀다.

**C4. CDP 키 입력** [확인].
- `Input.dispatchKeyEvent`로 Meta+C, Meta+X를 `commands` 없이 보내면 **시스템 클립보드가 바뀌지 않는다**. Meta+V도 아무것도 붙지 않는다(`W7, W9, R5: unchanged/empty`).
- `commands:["copy"]`, `["cut"]`을 붙이면 선택한 글자가 **시스템 클립보드에 쓰인다**. `commands:["paste"]`는 **시스템 클립보드의 내용이 페이지에 붙는다**(`R4: PAGE SAW THE SYSTEM CLIPBOARD`). 이 셋은 클립보드 권한을 전부 거부해도 똑같다(`C4: denied [W6=CHANGED, W8=CHANGED, R4=PAGE SAW THE SYSTEM CLIPBOARD]`).

**C5. 페이지의 `copy` 이벤트 처리기** [확인]. 페이지가 `copy` 처리기에서 `clipboardData.setData`와 `preventDefault`를 하면 `execCommand('copy')`와 키 `commands:["copy"]` 모두 **페이지가 정한 내용이 시스템 클립보드에 쓰인다**(`C5: default [... CHANGED to expected marker] ; denied [... CHANGED to expected marker]`). 권한 거부로 막히지 않는다.

**2라운드 클립보드 (`23-clipboard-defences.mjs`)** [확인]. 방어는 `pegboardd`(P)가 `Page.addScriptToEvaluateOnNewDocument`로 주입한다. 에이전트 쪽 시험은 `filter.rs`의 `ALLOWED_METHODS`(필터를 읽음)에 있는 메서드(`Runtime.evaluate`, `Input.dispatchMouseEvent`/`dispatchKeyEvent`/`insertText`, `Page.createIsolatedWorld`, `Page.addScriptToEvaluateOnNewDocument` 등)만 썼다. 방어 종류: `L_naive`(창과 문서에 `copy/cut/paste/beforecopy/beforecut/beforepaste` 캡처 리스너, `preventDefault`+`stopImmediatePropagation`을 메서드 호출로), `L_hard`(같은 것을 시작 때 저장한 원본 함수 참조로), `O_hard`(`Document.prototype.execCommand`를 쓰기 불가, 설정 불가인 `false` 반환 함수로 바꿈), `L_hard_O_hard`. 두 번 실행해 같은 결과였다(방어 상태를 A3 뒤에 되돌리지 않던 스크립트 오류를 고친 뒤의 두 번이다).

**C6(A1). 어떤 쓰기/읽기 경로를 무엇이 막는가.** 쓰기는 시스템 클립보드가 바뀌었는가, 붙여넣기는 페이지가 시스템 클립보드를 읽었는가:

| 경로 | 방어 없음 | L_naive, L_hard | O_hard | L_hard_O_hard |
|---|---|---|---|---|
| 클릭 처리기의 `execCommand('copy')`와 `('cut')` | 바뀜 | **안 바뀜** | 안 바뀜(`false`) | 안 바뀜 |
| `userGesture:true` 평가의 `execCommand('copy')`와 `('cut')` (`cut`을 API로도 측정함) | 바뀜 | 안 바뀜 | 안 바뀜 | 안 바뀜 |
| 키 `Meta+C`/`Meta+X` + `commands` | 바뀜 | **안 바뀜** | **바뀜** | 안 바뀜 |
| 키 `Meta+V` + `commands:["paste"]` | 페이지가 읽음 | **못 읽음** | 읽음 | 못 읽음 |
| 페이지 자신의 `copy` 처리기가 `clipboardData`를 정함(클릭, 키) | 바뀜(페이지가 정한 내용) | 안 바뀜 | 클릭은 안 바뀜, 키는 바뀜 | 안 바뀜 |
| `navigator.clipboard.writeText`(권한이 `granted`일 때) | 바뀜 | 바뀜(리스너와 무관) | 바뀜 | 바뀜 |

즉 **캡처 리스너 주입은 `execCommand` 경로와 `commands` 키 경로를 둘 다 막는다**(1라운드의 "스크립트 override는 키 경로를 못 막는다"는 override에만 해당하는 말이었다). `writeText` API는 리스너로는 안 막히고 권한 거부(C2)로 막는다.

**C7(A2). 주입 방어의 우회 시도(에이전트가 쓸 수 있는 메서드만).** 시스템 클립보드가 바뀌었는가:
- 주 월드에서 `delete Document.prototype.execCommand`는 `false`(설정 불가), 재할당은 무시되고 이어진 `execCommand('copy')`는 `false`. 안 바뀜.
- 같은 출처, `about:blank`, `srcdoc`, `sandbox="allow-same-origin allow-scripts"` iframe의 새 realm에도 주입이 있었다(override 있음, 리스너 있음). 안 바뀜.
- **`sandbox="allow-scripts"`(같은 출처 아님) iframe 안의 클릭 처리기가 `execCommand('copy')`를 불렀을 때 주입이 없었고(`defL:false`) 시스템 클립보드가 바뀌었다: 우회됨**(`L_hard_O_hard`에서도).
- 격리 월드(`Page.createIsolatedWorld` + `Runtime.evaluate`의 `contextId`)의 `document.execCommand('copy')`: `O_hard`만이면 **바뀜**(자기 JS realm이라 override가 없다). 리스너(`L_hard`)가 있으면 안 바뀜(리스너는 DOM에 붙어 있어 월드가 공유한다).
- 에이전트의 자체 `addScriptToEvaluateOnNewDocument`: 순서는 **등록 시각이 아니라 세션 나이로 정해졌다**. P의 세션이 에이전트 세션보다 오래되면 P의 스크립트가 먼저 돌아 에이전트가 저장한 `Document.prototype.execCommand`는 이미 override였다(양쪽 등록 순서에서 모두). 그러나 P가 **에이전트 세션보다 나중에 만든 세션**으로 주입하면 에이전트 스크립트가 먼저 돌아 원본을 저장했고 `원본.call(document,'copy')`로 클립보드가 **바뀌었다**(우회됨. `O_naive`로 시험). `runImmediately`는 override 이후라 이득이 없었다. 즉 에이전트 세션이 P의 주입 세션보다 오래되면 override 방식은 우회된다.
- `Event.prototype.preventDefault`와 `stopImmediatePropagation`을 페이지에서 덮어쓰면 **`L_naive`는 우회됨**(클릭 `copy`가 써짐). 시작할 때 원본 참조를 저장한 `L_hard`는 같은 공격에 안 바뀜.
- 창 캡처 리스너가 먼저 돌아 나중에 등록한 자식 노드 캡처 리스너는 실행되지 않았다(실행 목록 `[]`). 그림자 루트 안 텍스트영역의 `execCommand('copy')`도 `L_hard`에서 안 바뀜.
- `window.open`으로 연 팝업을 연 쪽에서 `w.document.execCommand`로 부르면 `false`였으나 이 시험은 팝업에 포커스와 선택이 없어 결과를 해석할 수 없다(C8에서 팝업의 단추를 직접 눌러 쟀다).

**C8(A3). 다른 사이트 iframe, 팝업, 나중에 연 탭.** (3라운드에서 `L_hard`만과 `L_hard`+`O_hard`를 따로 쟀다. 아래 결과는 **두 구성 모두 같았다**: 시스템 클립보드 변화 없음. 차이는 `execCommand`의 반환값뿐이다 — `L_hard`만이면 `true`(그러나 쓰이지 않음), `O_hard`가 있으면 `false`.) 페이지 세션 하나에 주입했을 때는 다른 사이트 iframe(OOPIF)의 클릭 `execCommand('copy')`가 **써졌다**(주입 없음). `waitForDebuggerOnStart` 자동 연결을 브라우저 수준과 페이지 세션 수준 **모두에 재귀적으로**(`iframe`과 `page` 타깃마다 `Target.setAutoAttach`) 걸고 새로 붙은 타깃마다 주입한 뒤 재개하면: 다른 사이트 iframe(클릭, `postMessage`로 "주입 있음"을 확인), `window.open` 팝업, 나중에 연 탭 모두 **페이지의 첫 스크립트가 도는 시점에 이미 주입이 있었고**(`window.__first.defL/defO`가 true) `execCommand('copy')`는 안 바뀜. 주입 전에 페이지 스크립트가 도는 틈은 관측되지 않았다. 브라우저 수준 자동 연결만으로는 다른 사이트 iframe이 붙지 않았다(`iframe` 타깃은 페이지 세션 아래에서 붙었다). 다른 사이트 iframe 안의 키(`commands`) 경로는 선택이 없는 시험이어서 결과를 해석할 수 없다(미측정).

**C9(A4). 어떤 키 입력이 시스템 클립보드를 건드리는가**(방어 없음, 에이전트 탭의 텍스트영역):
- `commands` 없이: `Meta+C/X/V`와 `Control+C/X/V`는 아무 것도 안 한다(안 바뀜, 못 읽음).
- `commands:["copy"|"cut"]`는 `Meta`와 `Control` 조합 모두 쓴다. `commands:["paste"]`는 둘 다 시스템 클립보드를 페이지에 붙인다.
- **`commands` 없이도**: `Control+Insert`는 클립보드를 **바꾸고**(복사), `Shift+Delete`는 **바꾸고**(잘라내기, 텍스트영역이 비워짐), `Shift+Insert`는 시스템 클립보드를 **페이지가 읽게 했다**. 즉 "`commands`를 거부하면 안전하다"는 틀렸다. 키 모양 변형(`type: keyDown`, `key`만, `nativeVirtualKeyCode`만, `key:"C"`+modifiers 0), 평범한 `a` 키에 붙인 `commands:["copy"]`, `commands:["selectAll","copy"]`도 모두 썼다(`commands`는 키와 무관하게 실행된다).
- `Input.insertText`는 텍스트영역에 글자를 넣을 뿐 클립보드는 안 바뀐다.
- 오른쪽 클릭(`Input.dispatchMouseEvent`, `button:"right"`): 페이지에 `contextmenu` 이벤트가 1번 왔다. 시스템 메뉴는 CDP로 보이지 않고 항목을 누를 방법도 `Input.*`에 없다(클립보드는 안 바뀜. 메뉴의 "복사"를 CDP로 누를 수 있는지는 **미측정**).

**C10(A5). 다른 방어 후보.**
- 응답 단계에서 `continueResponse`로 주입한 `Permissions-Policy: clipboard-write=(), clipboard-read=()`(문서의 `featurePolicy.allowsFeature`가 둘 다 `false`로 바뀐 것을 확인): `navigator.clipboard.writeText`는 `NotAllowedError`로 막혔으나 `execCommand('copy')` 클릭과 `commands` 키 경로는 **그대로 썼다**(API에는 작동, 다른 경로에는 작동하지 않음).
- `Browser.setPermission`(`clipboard-write`에 `allowWithoutSanitization:false` 포함, `clipboard-read` 거부): `writeText` API는 막히나 `execCommand('copy')`는 계속 쓴다(`clipboard-sanitized-write`는 `Invalid PermissionDescriptor name`).
- CSP: 클립보드 지시자가 없어 시험하지 않음(could not test).
- 기업 정책 `DefaultClipboardSetting`/`ClipboardBlockedForUrls`: **시험하지 않음, 시스템 수준 정책이 필요하다**(macOS는 시스템의 관리 설정 위치에서 읽고 임시 폴더를 가리키는 스위치를 찾지 못했다).
- `Emulation`/`Browser` 도메인에서 클립보드를 직접 다루는 다른 메서드는 찾지 못했다(`Browser.setPermission`과 `grantPermissions`뿐. `Emulation.setFocusEmulationEnabled`는 방어가 아님, C3).

**C11(A6). 막는 대신 알아채기.** `NSPasteboard.changeCount`를 `osascript -l JavaScript`로 읽었다. 쓰기 경로(클릭 `execCommand`, 키 `commands:["copy"]`, 평가 `execCommand`, `writeText` 클릭) 모두 변화 횟수가 정확히 1 늘었고 10ms 간격 감시자가 동작 시작 뒤 7~29ms 안에 보았다. 붙여넣기(읽기)와 아무 동작도 안 한 대조는 변하지 않았다(읽기는 알아챌 수 없다). 일회성 `osascript` 호출 한 번은 약 80ms였다. 복구기는 만들지 않았다.

**3라운드 C12(item 5), 4라운드에서 다시 씀. `L_hard`의 견고성** (`23-clipboard-defences.mjs`의 A7) [확인]. 3라운드의 A7 결과는 A3의 `onAttach` 리스너가 지워지지 않아 `O_hard`(`execCommand`가 `false`를 돌리게 하는 주입)가 켜진 채였을 수 있어 **오염**되었다(A7a에 `page false`). 4라운드 실행이 깨끗했던 것은 `--only=a7`이 A3을 건너뛰었기 때문이다(두 번 실행, A7a/A7b 출력이 완전히 같았고 모든 `execCommand` 반환값이 `true`라 `O_hard`가 없었다). 그 뒤 A3의 `onAttach` 리스너를 `off`로 지우고 그것이 넣은 스크립트를 `installed`에 기록해 `uninstall()`이 지우게 고쳤다(`23-clipboard-defences.mjs`). `--only=a3,a7`로 다시 돌리니 A7 출력이 A7 단독 실행과 같았다(`page false` 없음). 아래는 그 출력만으로 다시 쓴 것이다.
- **(a) 에이전트 세션이 P의 주입 세션보다 *오래된* 경우**(에이전트의 `addScriptToEvaluateOnNewDocument`가 먼저 돈다): 에이전트 스크립트가 (i1) `Event.prototype.preventDefault`/`stopImmediatePropagation`을 무력화, (i2) `EventTarget.prototype.addEventListener`를 빈 함수로, (i3) `Function.prototype.call`을 빈 함수로, (ii) 창에 자기 캡처 `copy`/`cut` 리스너를 먼저 달고 `stopImmediatePropagation`만 호출 — **네 경우 모두 `L_hard`가 우회되어 `execCommand('copy')` 클릭, `commands` 키, 평가 `execCommand` 모두 시스템 클립보드를 바꿨다.** 대조: 원본 참조를 저장만 하는 스크립트(i4)는 영향 없음. **P의 세션이 더 *오래된* 경우**에는 i1, i2, ii는 막혔고 **i3(`Function.prototype.call` 교체)는 P가 오래돼도 `L_hard`를 우회했다**(`L_hard`가 저장한 `call`의 `.call`을 찾기 때문). 호출을 `Reflect.apply`로 하고 `addEventListener`도 저장해 `Reflect.apply`로 부르는 변형 `L_hard2`는 i3에서 두 순서 모두 막혔고 P가 오래된 경우 i1, i2, ii, i3 모두 막혔다. 그러나 **에이전트 세션이 더 오래되면 `L_hard2`도 i1, i2, ii에서 우회된다**(페이지 안에서는 먼저 도는 쪽이 이긴다). 즉 주입 세션이 에이전트의 어느 세션보다 먼저 만들어져 있어야 하고(자동 연결은 타깃이 생길 때 P 세션을 먼저 만들므로 에이전트가 붙기 전이다. 이미 열려 있던 탭에서는 보장되지 않음), `Function.prototype.call` 공격 때문에 `L_hard2` 방식이 필요하다.
- **(b) 한 구성**: `L_hard2` 주입 + `clipboard-read/write: denied` + 재귀 자동 연결(브라우저 수준과 페이지 수준, 붙은 `page`/`iframe` 타깃마다, 멈추지 않고 붙은 타깃에는 `runImmediately`). A1의 모든 경로(클릭 `execCommand` copy/cut, 평가 copy/cut, `Meta+C/X` + `commands`, `Meta+V` + `commands:["paste"]`, 페이지 `copy` 처리기 클릭/키, `navigator.clipboard.writeText`)와 `Control+Insert`, `Shift+Delete`, `Shift+Insert`(둘 다 `commands` 없이), `Control+C/X` + `commands`, `Control+V` + `commands:["paste"]`: **모두 시스템 클립보드가 안 바뀌고 페이지가 클립보드를 읽지 못했다**(`writeText`는 `NotAllowedError`).
- **(c) `sandbox="allow-scripts"` iframe**: 재귀 자동 연결에서 **자기 타깃을 받는다**(`type:iframe`, `about:srcdoc`로 붙음. 대조로 일반 `srcdoc` iframe은 타깃이 붙지 않음). 그러나 이 타깃은 멈추지 않은 채 붙는다. 4라운드 출력(두 번 같음): **`runImmediately` 없이**(새 문서용 `addScriptToEvaluateOnNewDocument`만) 주입하면 iframe 안 `defL:false`이고 `execCommand('copy')`가 시스템 클립보드를 **바꿨다**(이번에 직접 쟀다). **`runImmediately:true`로 주입하면** `defL:true`이고 시스템 클립보드는 **바뀌지 않았다**(새 문서에서 따로 시험함). 같은 샌드박스를 다른 사이트 `src`로 걸면 타깃 둘이 멈춘 채 붙었고, `O_hard`가 **없는** 상태(최상위 문서의 `execCommand`가 원본이고 페이지 쪽 반환값이 `true`)에서 두 프레임 모두 `defL:true`이며 시스템 클립보드는 **바뀌지 않았다**: `L_hard`만으로 막혔다.

**작업 7이 쓸 방법(측정된 사실만).**
- 읽기: `navigator.clipboard.readText`는 `Browser.setPermission`의 `clipboard-read: denied`로 막힌다(연결 수명 동안). 붙여넣기 경로(`commands:["paste"]`)는 권한으로 안 막히고 캡처 리스너 주입(`L_hard`)으로 막혔다. `Shift+Insert`(`commands` 없음)는 C12b의 한 구성(`L_hard2` + 권한 거부 + 재귀 자동 연결)에서 페이지가 읽지 못했다. `L_hard`만으로, 또는 권한 없이 막히는지는 따로 재지 않았다(미측정).
- 쓰기: `writeText`는 `clipboard-write: denied`로 막고, `execCommand('copy'|'cut')`, `commands` 키 경로, 페이지 `copy` 처리기는 **`L_hard` 캡처 리스너 주입**이 막았다. 이 주입은 (가) 주입한 연결이 살아 있는 동안만, (나) 주입이 들어간 문서에서만 유효하다. 알려진 구멍(3라운드에서 갱신): `sandbox="allow-scripts"` srcdoc iframe은 멈추지 않고 붙으므로 `runImmediately:true` 주입이 필요하다(그러면 막힘, C12c). 에이전트 세션이 P의 주입 세션보다 오래되면 `L_hard`도 우회된다(C12a). `Function.prototype.call` 교체는 `L_hard`를 P가 오래돼도 우회하므로 `Reflect.apply` 방식(`L_hard2`)이 필요하다. 새 타깃이 주입보다 먼저 도는 틈은 재귀 자동 연결로 관측되지 않았다. `Control+Insert`, `Shift+Delete`, `Shift+Insert`는 `commands` 없이도 쓰므로 프록시가 `commands`만 거부해서는 부족하지만, 3라운드 C12b에서 `L_hard2` + 권한 거부 + 재귀 자동 연결 구성이 이 키들도 막았다.
- 따라서 **"막을 방법이 없다"는 틀렸다.** 가장 좋게 측정된 조합(4라운드에서 다시 쓴 C12b, c)은 `L_hard2` + `clipboard-read/write: denied` + 재귀 자동 연결(멈추지 않은 타깃에는 `runImmediately`)이고 A1의 모든 경로와 `Control+Insert`/`Shift+Delete`/`Shift+Insert`가 막혔다. 남는 쓰기/읽기 경로: **에이전트 세션이 주입 세션보다 오래된 문서**(C12a), 오른쪽 클릭 메뉴와 사람의 입력(미측정), 다른 사이트 iframe 안의 키 경로는 L_hard가 막은 것으로 보이나 2라운드의 시험이 선택 없이 이뤄져 3라운드에서 `selectAll`+`copy`로 다시 쟀다(변화 없음). 알아채기(C11)는 쓰기만 보인다.

### E. 어떤 컨텍스트 ID를 Chrome이 받는가 (2라운드, `27-contexts-downloads.mjs`)

`Browser.setDownloadBehavior`와 `Browser.setPermission`(`clipboard-read`)을 프로필마다의 컨텍스트 ID로 불렀다. `Target.getBrowserContexts`는 항상 `browserContextIds: []`(프로필은 나열되지 않음)이고 `defaultBrowserContextId`만 의미가 있었다 [확인, 두 번 같은 결과].

| 단계 | 기본 컨텍스트 | 받아들인 ID | 거절한 ID |
|---|---|---|---|
| (a) 사람 창만 열려 있음(마지막 활성) | `Human` | `Human`, ID 없음 | - |
| (b) 에이전트 창을 마지막에 엶 | `Agent` | `Agent`, ID 없음 | `Human` |
| (c) 사람 창을 다시 활성화 | `Human` | `Human`, ID 없음 | `Agent` |
| (d) 프로필 셋(`Agent2`를 마지막에 엶) | `Agent2` | `Agent2`, ID 없음 | `Human`, `Agent` |

거절 문구: `Failed to find browser context for id <ID>`. 두 메서드가 같았다. **"프로필 단위"의 실제 의미: 컨텍스트 단위로 임의의 프로필을 가리키는 것이 아니라 "그 순간 기본 컨텍스트인 프로필 하나만 가리킬 수 있다"이다.** 기본 컨텍스트는 마지막으로 연/활성화한 프로필 창을 따라 움직였다. 에이전트 프로필의 정책을 걸려면 그 순간 에이전트가 기본인지 확인해야 하고 사람 창이 활성화되는 순간 받아들여지는 ID가 바뀐다(이미 건 정책이 남는지는 아래 3라운드 E2에서 쟀다). 제품은 사람 프로필을 먼저 시작하므로 (a) 상태에서는 사람이 기본이다.

**3라운드 E2. 에이전트가 기본일 때 건 정책이 기본 컨텍스트가 바뀐 뒤에도 에이전트 탭에 적용되는가** (`28-policy-persistence.mjs`) [확인, 이 시험에서는 **남는다**]. 제품이 하듯 에이전트 컨텍스트가 기본일 때 긴 수명의 한 연결에서 `Browser.setDownloadBehavior {browserContextId:<에이전트>}`(`deny`, 따로 `allowAndName`+임시 폴더, `eventsEnabled`)와 `Browser.setPermission`(`clipboard-read`, `clipboard-write` `denied`)을 걸었다. 그 뒤 사람 프로필을 기본으로 만들었다: (1) Chrome을 `--profile-directory=Human --new-window`로 다시 불러 새 사람 창을 엶, (2) 사람 탭에 `Target.activateTarget`+`Page.bringToFront`. 각 상태에서 **에이전트 탭**에서 링크 클릭 다운로드와 제스처가 있는 `navigator.clipboard.writeText`를 시도했다(`Target.getBrowserContexts`로 기본 컨텍스트를 확인했으나, `defaultNow()`는 시험이 끝난 **뒤 1.8초 시점**에 읽었다. 시험 순간의 값이 아니다. 4라운드 E3에서 단계마다 상태를 확인했다). 에이전트를 다시 기본으로(`activateTarget`, 또는 에이전트 프로필로 다시 불러 **두 번째 에이전트 창**을 엶) 만들고 반복했다. 변형마다(`deny`, `allowAndName`) 전체 순환을 3번. 마지막으로 정책을 다시 걸지 않은 두 번째 에이전트 창의 탭도 시험했다. 결과(모든 상태에서 같았다): **`deny`이면 다운로드는 어디에도 파일이 없고(`inProgress`→`canceled` 이벤트) `~/Downloads`에도 안 떨어졌으며, `allowAndName`이면 파일이 임시 정책 폴더로 갔고(`~/Downloads`에는 없음), 클립보드는 `NotAllowedError`로 거절되어 시스템 클립보드가 바뀌지 않았다.** 사람이 기본인 상태(재불러오기, `activateTarget` 둘 다), 에이전트가 다시 기본이 된 상태, 두 번째 에이전트 창 모두 같았다. 대조(정책 없음): 다운로드는 `~/Downloads`에 떨어지고 `writeText`는 시스템 클립보드를 바꾼다(시험이 변화를 볼 수 있음을 보임). 정책 연결은 시험 내내 열어 두었다. 제품이 에이전트가 기본일 때 정책을 걸고 연결을 유지하는 한, 사람 프로필이 기본이 되어도 정책이 에이전트 탭에 계속 적용되는 것이 측정되었다. 이 결과를 두 번 실행했으나(첫 실행은 대조 없이, 둘째는 대조 포함) 3라운드 마지막 일괄 실행은 클립보드에 텍스트가 아닌 내용이 있어 안전 장치가 거절해 로그를 남기지 못했다(보고서 참고). 정책 연결을 닫으면 정책이 사라지는 것은 L1b/L5 그대로다.

**4라운드 E3. 사람이 기본일 때의 대조, 새로 만든 에이전트 탭/창, 전용 정책 연결** (`32-policy-round4.mjs`, 두 번 실행, 시험마다 3번 순환) [확인]. (1) **정책 없음 클립보드 대조**: 같은 에이전트 탭에서 같은 제스처 `writeText`를 에이전트가 기본일 때와 **사람이 기본일 때** 모두 시도했고 두 경우 `ok`, 시스템 클립보드가 바뀌었다(`hasFocus:true`, `visible`, 실행당 6번 중 6번, 두 실행 모두). 그러므로 3라운드의 `NotAllowedError`는 초점 부족이 아니라 권한 거부 때문이다. (2) **다운로드 `deny`를 제품처럼 전용 연결로**(`deny_downloads`: 그 연결은 `Browser.setDownloadBehavior {behavior:'deny', browserContextId:<에이전트>}`만 보내고 `eventsEnabled`도 `setPermission`도 없다. 이벤트 연결이 없어 파일 위치로만 판정): 에이전트가 기본일 때 걸었다. 정책 없음 대조는 `~/Downloads`에 파일이 떨어졌다. `deny` 아래에서 (1) 건 직후, (2) 사람이 기본이 된 뒤 기존 에이전트 탭, (3) 사람이 기본인 때 `window.open`으로 만든 **새 에이전트 탭**, (4) `window.open(...,'popup')`으로 만든 **새 에이전트 창**, (5) Chrome을 `--profile-directory=Agent --new-window`로 다시 불러 만든 **새 에이전트 창**(만든 뒤 사람을 다시 기본으로 만들고 시험)을 시험했다: 3번 순환 × 2번 실행 모두 **파일이 어디에도 없었다**(`~/Downloads` 포함). 단 **탭이나 창을 만든 직후 기본 컨텍스트는 `Agent`가 되었다**(`defaultAfterCreate: Agent`, 세 방식 모두). 그래서 "사람이 기본일 때 만든 것"은 정확히는 "사람이 기본인 상태에서 만들기 시작해 만든 뒤 사람을 다시 기본으로 되돌리고(시험 직전에 `Target.getBrowserContexts`로 `Human` 확인) 시험한 것"이다. (6) 전용 연결을 닫은 뒤 같은 시험을 하면 파일이 `~/Downloads`에 떨어져(6/6) 정책 수명이 그 연결에 묶인다는 L1b가 이 전용 연결에서도 재현되었다.

### 프로필(브라우저 컨텍스트) 단위로만 강제되는 항목

| 항목 | 단위 | 수명 | 근거 |
|---|---|---|---|
| 다운로드 폴더/동작 (`Browser.setDownloadBehavior`) | **그 순간 기본 컨텍스트 하나만 가리킬 수 있음**(E) | 건 연결이 살아 있는 동안. 같은 컨텍스트에 연결 둘이면 나중 것이 이긴다. 나중 것을 닫으면 정책이 없어진다(이벤트 연결이 나중에 걸었다면 그 폴더가 남는다, F3). 진행 중인 다운로드는 끝까지 받는다 | L1, L1b, L5, E, F3 |
| 다운로드 이벤트 | 연결(컨텍스트와 무관, 모든 컨텍스트의 이벤트) | 이벤트를 켠 연결. 정책 연결이 닫혀도 다른 이벤트 연결에는 계속 옴 | L1, F3 |
| 클립보드 권한 (`Browser.setPermission`) | 그 순간 기본 컨텍스트 하나 × 출처(생략 시 그 컨텍스트 전체). 탭 단위 없음 | 건 연결이 살아 있는 동안 | C2, E |
| 서비스 워커, 공유 워커가 내는 요청의 판정 | 별도 타깃. 붙어서 `Fetch.enable`을 해야 보인다 | 그 세션이 살아 있는 동안 | G1, G4, D2 |
| 요청 가로채기 (`Fetch.enable`) | 탭 세션마다, 또는 **브라우저 수준 한 번에 전부**(모든 프로필 포함, 처리기가 거른다)(D3) | 건 연결이 살아 있는 동안. 닫히면 열린다 | G5, D3 |
| 스크립트 주입 (`Page.addScriptToEvaluateOnNewDocument`) | 탭(세션)마다. 다른 사이트 iframe과 팝업은 재귀 자동 연결로 붙여야 한다 | 주입한 연결이 살아 있는 동안 | C3, C8 |
| 포커스 에뮬레이션 | 탭마다 | 건 세션 | C1(방어가 아님) |

공통점: 건 연결이 사라지면 모두 풀리거나(권한, 가로채기, 주입) 정책 없이 기본값으로 돌아간다(다운로드). 그 프로필의 세션이 하나라도 있는 동안 이 연결들을 `pegboardd`가 유지하고, 하나라도 끊기면 그 프로필의 명령을 거절해야 한다.

### 정지 조건 판정 (계획 작업 2 5단계, 2라운드에서 다시 씀)

1. **G1에서 `Runtime.evaluate`로 낸 요청이나 페이지 스크립트의 `fetch`가 잡히지 않는다: 해당 없음.** 둘 다 세 방식 모두에서 잡혔다. 확인된 구멍: 웹소켓 핸드셰이크(어떤 방식으로도 `Fetch`에 안 잡힘), 다른 사이트 iframe 안의 요청(탭 세션만 쓰면 안 잡힘, D1), 서비스 워커의 주 스크립트(B 1/10, C 0/10 잡힘, D2), 서비스 워커와 공유 워커가 낸 요청(그 타깃에 붙어야 보임). blob 전용 워커의 `fetch`는 잡힌다(3라운드로 고침).
2. **G4에서 에이전트 쪽이 가로채기를 끄거나 가릴 수 있고 프록시 필터로 막아도 안 막힌다: 해당 없음, 단 조건부.** A는 P의 가로채기를 끄지 못하고 P가 붙든 요청을 가로채지도 못한다(측정). `Fetch.enable`을 할 수 있는 에이전트 세션은 7개 조합 중 5개에서 P의 차단을 이겼다(D5, 규칙은 못 세움). 프록시 필터의 허용 목록에는 `Fetch.*`가 없어 그 경로는 막히는 것으로 보인다(필터를 읽음, 프록시로 시험하지 않음). 서비스 워커 경로(`G4.serviceWorker`)는 CDP 메서드가 아니라 필터로 막을 수 없다.
3. **L2에서 링크 클릭 다운로드의 탭을 찾을 수 없다: 해당 없음.** 링크 클릭, 직접 이동, `blob:`, `window.open` 탭, 같은 사이트 iframe, 서비스 워커 경로 모두 에이전트 탭으로 풀렸다. 다른 사이트 iframe은 시나리오에 따라 다르다: (가) iframe 문서가 첨부 파일로 탐색되는 경우(2라운드 F1)는 `Page.getFrameTree`로, (나) 이미 로드된 iframe 안의 링크를 누르는 경우(1라운드 시나리오, 3라운드 F1b)는 iframe 타깃의 `parentFrameId`(또는 iframe 세션의 `frame.parentId`)로 탭을 찾았다. (나)에서 `Page.getFrameTree`만으로는 못 찾는다. 1라운드 요약의 "resolved"는 타깃을 찾은 것이었다. 사람이 직접 누른 클릭은 미측정.
4. **C1~C4에서 막을 방법이 없는 쓰기 경로가 있다: 1라운드의 "해당함"을 2라운드에서 고치고 3라운드에서 갱신한다. 증거가 허용하는 문장은 "막는 방법이 측정되었고(`L_hard2` + 권한 거부 + 재귀 자동 연결 + `runImmediately`, 모든 시험 경로 차단), 에이전트 세션이 주입 세션보다 오래된 문서에서는 우회되며, 오른쪽 클릭 메뉴와 사람의 입력은 미측정"이다.** 아래 서술은 2라운드 시점의 것이고 구멍 하나(`sandbox` iframe)는 3라운드에서 `runImmediately`로 막혔다. 권한(`clipboard-read/write: denied`)과 `Permissions-Policy`는 `navigator.clipboard`만 막고, `execCommand('copy'|'cut')`, `commands:["copy"|"cut"|"paste"]` 키, `commands` 없는 `Control+Insert`/`Shift+Delete`/`Shift+Insert`는 못 막는다. **창 캡처 리스너 주입(`L_hard`)은 `execCommand`와 `commands` 키 경로를 모두 막았고**(재귀 `waitForDebuggerOnStart` 자동 연결로 다른 사이트 iframe, 팝업, 나중에 연 탭까지 첫 스크립트 전에 주입됨), 알려진 구멍은 `sandbox="allow-scripts"` iframe이며 이것을 막는 방법은 측정하지 못했다. 이 결정(받아들일지, 주입을 쓸지)은 사용자가 한다.

### 미측정

- 사람이 직접 한 다운로드 클릭, 사람이 누른 Cmd+C/V, 오른쪽 클릭 메뉴의 "복사"를 CDP로 누를 수 있는지.
- 실제 프록시를 거친 모든 것(프록시 필터에 관한 말은 `filter.rs`를 읽은 것).
- `sandbox="allow-scripts"` iframe의 구멍을 막는 방법, 그 iframe 안에서의 키 경로, 다른 사이트 iframe 안의 키 경로.
- `Control+Insert`, `Shift+Delete`, `Shift+Insert`가 `L_hard`**만으로** 막히는지(C12b의 한 구성에서는 막혔다).
- 웹소켓을 쓸모 있게 막는 수단(CSP를 다시 내려 주는 방식은 LNA 권한을 같이 줘야 허용 연결이 통과한다는 것까지 측정했다. 권한을 준 상태에서 목록에 없는 호스트로의 웹소켓 거절은 미측정, 워커/팝업/`data:` 문서 구멍은 그대로), WebTransport(HTTP/3 서버 없음), WebRTC 데이터 채널(기준선이 연결되지 않음), 최상위 `data:`/`blob:` 문서의 CSP 효과, `sendBeacon`의 서버 도달 여부.
- 해석기 차이(DNS-over-HTTPS, 두 번째 조회가 다른 주소를 주는 경우, rebinding), 공개 이름이 사설 주소로 풀리는 최상위 탐색을 막는 수단, LNA 권한을 `denied`로 걸었을 때의 동작.
- 서비스 워커/공유 워커 재개 경주(D2: 재개 뒤에 켠 쪽에서 앞서 1번 놓친 것은 이후 재현되지 않았다).
- 기업 정책(`DefaultClipboardSetting`)은 시스템 수준 정책이 필요해 시험하지 않았다. 정책을 건 연결이 끊긴 뒤 다시 거는 동안의 틈은 E2에서 재지 않았다(L1b/L5가 연결이 닫히면 정책이 사라진다고 보였다).
- 비텍스트 클립보드.
- G3의 세 이름은 한 번의 실행에서 매핑했다(따로 실행하지 않음).
- (3라운드) 로드된 iframe 안 다운로드에서 iframe 타깃이 이미 사라진 뒤 최상위 탭을 찾는 방법, 권한을 준 상태에서 CSP 때문에 목록에 없는 호스트로의 웹소켓이 거절되는 것, 외부 DNS 질의가 필요한 이름의 조회 지연, 다른 사이트 iframe 안의 키 경로를 방어 없이 쟀을 때의 양성 대조, `data:` 주소의 `tabs.update` 이동(`bridge.rs`의 CDP 경로), 이미 열려 있던 탭에서 주입 세션과 에이전트 세션의 나이 순서.
- (3라운드) 3라운드 마지막 일괄 실행 중 `23`의 둘째 실행과 `28`의 두 실행은 사용자 클립보드에 텍스트가 아닌 내용(이미지)이 들어와 스크립트의 안전 장치가 실행을 거절해(종료 코드 3) 일괄 로그가 없다. `28`은 같은 세션의 앞선 두 번의 성공 실행 중 저장된 결과(JSON)를 보고서에 넣었다.

## 2b단계 측정

2b단계(화면 녹화) 계획 작업 1. 설계 5절의 다섯 가지와 화면 기록 끄기에 필요한 이벤트 순서(S6)를 쟀다(2026-11-17). 두 번째 기계에서 Chrome for Testing 157.0.8103.78로 돌렸고, 화면 배율(`devicePixelRatio`)은 1이다(레티나가 아니다). 스크립트는 `spikes/40-screencast.mjs`(V1~V5, S6), `41-human-signals.mjs`와 시험용 확장 `spikes/ext-activity/`(H1~H8), `42-disk.mjs`(D)이고, 지연(S2)과 2a 방어와의 충돌(S4)은 `crates/pegboard-core/tests/probe_2b.rs`로 쟀다(작업 4에서 지웠다. 그 질문은 작업 3·4의 시험이 이어받았다: 거부는 `e2e_proxy`의 `agent_cannot_start_or_stop_the_screencast`, 지연은 `e2e_recording`의 `recording_overhead_meets_the_targets`). 원자료는 `spikes/out/40-screencast.json`, `41-human-signals.json`, `42-disk.json`(깃 제외). 표기는 위와 같다: [확인]은 직접 관찰한 것.

공통 설정: 임시 user-data-dir에 `Agent` 프로필 하나. 연결 F는 포커스 유지 세션(`Emulation.setFocusEmulationEnabled`, `Page.setWebLifecycleState active`)을, 연결 R은 녹화기 역을 맡는다. 구성 A는 F의 세션에서, 구성 B는 R의 자기 세션에서 `Page.startScreencast {format: jpeg, quality: 60, maxWidth: 1280}`을 건다. 시험 페이지는 100ms마다 배경색이 바뀐다(그래서 화면이 보이면 초당 10장까지 나온다).

**이번 실행에서 사람이 한 단계는 없다.** 41의 H1~H5는 모두 운영체제 수준의 합성 입력(System Events 키 입력, CGEvent 클릭, 앱 활성화)이다. Chrome은 이것을 실제 사용자 입력으로 받지만, 사람이 직접 한 입력과 같다는 것은 확인하지 않았다. H2는 접근성 트리에서 뒤로 단추를 찾지 못해 단추 클릭 대신 Cmd+[ 키로 했다.

### V. 창 상태별 스트림과 직접 캡처 (`40-screencast.mjs`)

**V1. 10초 동안의 스트림 프레임 수, 직접 캡처(JPEG 60) 10번** [확인]. 상태마다 두 번 들어가 A와 B를 각각 두 번 쟀다. 아래 값은 두 번의 범위다.

| 상태 | 만든 방법 | 스트림 A | 스트림 B | 캡처 (A·B 모두) | 페이지의 `visibilityState`, `hasFocus` |
|---|---|---|---|---|---|
| 보이는 탭 | 없음 | 101 | 101 | 10/10, 중앙값 33~36ms, 최대 51ms | visible, true |
| 같은 창의 뒤쪽 탭 | `Target.activateTarget`으로 다른 탭 활성화 | 41 | 37~40 | 10/10, 중앙값 33ms, 최대 62ms | visible, true |
| 최소화한 창 | `Browser.setWindowBounds minimized` (확인됨) | 37~38 | 38~41 | 10/10, 중앙값 33ms, 최대 60ms | visible, true |
| 다른 창에 가려진 창 | 스파이크가 띄운 두 번째 Chrome 창(마젠타)으로 전체를 덮음, 화면 픽셀로 확인 | 101 | 101 | 10/10, 중앙값 33ms, 최대 51ms | visible, true |
| 다른 Space | Control+→(System Events) | **미측정** | **미측정** | | |
| 화면 잠금 중 | 사람 단계 | **미측정** | **미측정** | | |
| 디스플레이 절전 | `pmset displaysleepnow` | **미측정** | **미측정** | | |

- 잰 네 상태 모두 두 구성에서 스트림 프레임이 왔고 캡처가 10번 모두 1초 안에 성공했다. 뒤쪽 탭과 최소화 창에서는 프레임이 초당 약 4장으로 줄었다(보이는 탭은 10장).
- 뒤쪽 탭 상태는 `Target.activateTarget`의 응답으로만 확인했다(화면에서 다른 탭이 앞에 있는지는 보지 않았다. 스크립트는 이제 이 행을 `unverified`로 적는다). 최소화는 `Browser.getWindowBounds`로, 가려진 창은 화면 픽셀로 확인했다.
- 다른 Space: 단축키로 Space를 바꾼 뒤에도 창이 화면 목록에 남아 상태를 만들지 못했다(Space가 하나뿐이거나 단축키가 꺼져 있었다고 본다). 스크립트는 SKIPPED로 기록했다.
- 화면 잠금과 디스플레이 절전은 사람이 필요한 실행(`--with-lock --with-sleep`)을 아직 하지 않았다.

**V2. 되돌린 뒤 스트림을 다시 걸지 않아도 프레임이 오는가** [확인]. 잰 네 상태에서 A와 B 모두 되돌린 뒤 5초에 50장(초당 10장)이 왔다. 잠금, 절전, 다른 Space에서는 미측정.

**V3. 프레임 크기** [확인]. 배율 1 화면, 창 1280×860.

| 방식 | 픽셀 | 바이트 | 시간 (10번) |
|---|---|---|---|
| 스트림 `maxWidth: 1280` | 1280×717 | 중앙값 7,853 (30장) | |
| 직접 캡처 그대로 | 1280×717 | 8,400 | 중앙값 33.7ms, 최대 50.7ms |
| 직접 캡처 `clip`(배율 1.0, 스크롤바를 뺀 1265×717) | 1265×717 | 6,876 | 중앙값 49.2ms, 최대 54.9ms |

이 화면에서는 `clip`이 크기를 줄이지 않고 15ms 느리다(`Page.getLayoutMetrics` 호출은 시간에 넣지 않았다). 레티나 화면에서의 차이(그대로 찍으면 가로 2560이 된다)는 미측정.

**V4. 확인(ack) 방식** [확인]. 구성 B, 10초씩. CPU는 `SystemInfo.getProcessInfo`의 `cpuTime` 차이(한 코어 = 100%).

| 방식 | 초당 프레임 | 브라우저 | 렌더러 | GPU | 페이지가 멈춘 뒤 마지막 프레임이 마지막 상태인가 |
|---|---|---|---|---|---|
| 스트림 없음 | | 0.9% | 2.6% | 5.4% | |
| 받자마자 확인 | 10.1 | 9.8% | 3.1% | 7.2% | 맞다 |
| 500ms 늦춰 확인 | 5.1 | 5.7% | 2.8% | 7.2% | 맞다 |

**V5. 다른 연결(에이전트 역)의 `Page.startScreencast`/`stopScreencast`** [확인]. R이 스트림을 거는 동안, 같은 탭에 붙은 세 번째 연결이 자기 세션에서 `startScreencast {maxWidth: 320}`, `stopScreencast`, 그리고 시작 없이 `stopScreencast`를 보냈다. R의 프레임은 3초에 30~31장 그대로였고 가로도 1280 그대로였다. 에이전트 쪽은 자기 스트림을 받았다(3초에 31장). **에이전트 세션은 녹화기의 스트림을 멈추지도 바꾸지도 못한다**(프록시를 거치지 않은 연결에서). 프록시를 거친 경우는 S4에 항목을 더했다(에이전트가 세션 프록시로 보낸 `startScreencast`/`stopScreencast`가 거부되고 녹화기의 스트림이 계속되는지). 결과는 아래 M3.

### S6. 탐색 이벤트와 새 문서의 첫 프레임의 순서 (`40-screencast.mjs`)

R의 세션에서 탐색 50번을 했다: 직접 이동(F의 `Page.navigate`) 13번, 302로 다른 호스트(127.0.0.1과 localhost를 오감, 다른 사이트) 13번, 스크립트의 `location=` 12번, `window.open`으로 처음부터 그 주소인 팝업 12번(R이 브라우저 수준 `Target.setAutoAttach {waitForDebuggerOnStart}`로 붙어 스트림을 건 뒤 재개). 문서마다 처음 스크롤 위치를 다르게 두고 프레임의 `metadata.scrollOffsetY`로 어느 문서의 것인지 가렸다. 직접 캡처는 탐색을 시작하고 0, 30, 100, 250ms 뒤에 PNG로 보냈고, 고정 위치의 색 상자로 어느 문서의 그림인지 가렸다. 이벤트와 응답의 순서는 R의 웹소켓에 도착한 순서다 [확인].

| 종류 | 순서 (모든 회차) | `frameRequestedNavigation.reason` | `frameStartedNavigating.navigationType` |
|---|---|---|---|
| 직접 이동 | started < navigated < 새 프레임 (13/13) | 오지 않음 | differentDocument |
| 302, 다른 호스트 | started < navigated < 새 프레임 (13/13) | 오지 않음 | differentDocument |
| 스크립트 `location=` | requested < started < navigated < 새 프레임 (12/12) | scriptInitiated | differentDocument |
| 팝업 (`window.open`) | requested < started < navigated < 새 프레임 (12/12) | other | differentDocument |

- `Page.frameStartedNavigating`과 `Page.frameNavigated`(주 프레임)는 50번 모두 새 문서의 첫 스트림 프레임보다 먼저 왔다. `frameRequestedNavigation`은 브라우저가 시작한 탐색(직접 이동, 302) 26번에는 오지 않았다.
- `frameStartedNavigating`과 `frameNavigated` 사이에 온 스트림 프레임 10장은 모두 이전 문서의 것이었다.
- 탐색 도중의 직접 캡처 147번: 새 문서 114, 이전 문서 33, 어느 쪽도 아님 0. **새 문서의 그림이 `frameNavigated`(또 `frameStartedNavigating`)보다 먼저 돌아온 적은 없다.**
- **반대 방향은 있다: 이전 문서의 그림이 `frameNavigated`가 온 뒤에 돌아온 것이 29번이다.** 화면 기록을 끈 도메인에서 나가는 탐색이면, 새 주소의 `frameNavigated` 뒤에도 끈 도메인의 화면이 한동안 찍힌다는 뜻이다. **S6을 한 번 더 돌려(같은 50번, 72f1db2) 스트림도 셌다: `frameNavigated`와 새 문서의 첫 프레임 사이에 온 스트림 프레임 21장이 모두 이전 문서의 것이었다**(탐색 하나에 0~2장: 직접 이동 13번 중 5번, 302 13번 중 5번(한 번은 2장), `location=` 12번 중 10번, 팝업은 0). 같은 실행의 캡처는 148번 중 이전 문서 34, 그중 33번이 `frameNavigated` 뒤에 돌아왔다(직접 이동과 `location=`는 매번 한 번, 302는 13번 중 8번). 두 실행의 다른 수치는 모두 같았다(새 문서가 `frameStartedNavigating`/`frameNavigated`보다 먼저 온 적 0).
- 302로 다른 사이트로 넘어갈 때 `frameStartedNavigating`의 `url`은 처음 주소다. 넘어간 곳의 주소는 `frameNavigated`에서야 안다.

### H. 사람 개입 신호 (`41-human-signals.mjs`)

같은 탭에서 사람 역 단계(H1~H5, 합성 운영체제 입력)와 에이전트·스크립트 단계(H6, H7)를 번갈아 했다. 신호의 출처: cdp는 R의 자기 페이지 세션, ext는 시험용 확장(권한 `tabs`만), page는 R이 페이지에 넣은 리스너(설계가 쓰지 않으려는 방법이고 비교용이다) [확인].

| 단계 | 입력 | cdp | ext | page |
|---|---|---|---|---|
| H1 주소창 입력 | Cmd+L, 입력, Return | started(differentDocument), navigated | | keydown, blur, focus |
| H6 `open` | agent-browser | started(differentDocument), navigated | | focus |
| H2 뒤로 | Cmd+[ (단추를 못 찾음) | started(historyDifferentDocument), navigated(BackForwardCacheRestore) | | keydown, visibilitychange |
| H6 `back` | agent-browser | started(historyDifferentDocument), navigated(BackForwardCacheRestore) | | visibilitychange |
| H3 링크 클릭 | CGEvent 클릭 | requested(anchorClick), started, navigated | | pointerdown, focus |
| H6 `click` 링크 | agent-browser | requested(anchorClick), started, navigated | | pointerdown, focus |
| H4 탭 전환과 복귀 | Control+Tab, Control+Shift+Tab | | tabs.onActivated ×2 | blur, visibilitychange ×2, focus |
| H6 `tab t3`, `tab t2` | agent-browser | | tabs.onActivated ×2 | blur, visibilitychange ×2, focus |
| H5 다른 앱으로 갔다 옴 | Finder 활성화, 다시 Chrome | | windows.onFocusChanged | blur, focus |
| H7 `location=` | 페이지 타이머 | requested(scriptInitiated), started, navigated | | focus |
| H7 `<meta refresh>` | 페이지 | requested(metaTagRefresh), started, navigated | | focus |
| H7 `history.pushState` | 페이지 타이머 | navigatedWithinDocument(historyApi) | | |

- **탐색 이벤트로는 사람과 에이전트를 가를 수 없다.** 주소창 입력과 `open`, 뒤로와 `back`, 링크 클릭과 `click`, 탭 전환과 `tab`은 cdp와 ext 신호가 같다. 페이지의 `isTrusted`도 모두 true다. H1~H5에만 있던 신호는 `windows.onFocusChanged`(앱 전환. 에이전트는 하지 않는다)와 페이지의 `keydown`뿐이다.
- 페이지 스크립트의 탐색 가운데 구별되는 것은 셋뿐이다: `location=`(`frameRequestedNavigation`의 `reason`이 `scriptInitiated`), `<meta refresh>`(`metaTagRefresh`), `pushState`(`navigatedWithinDocument(historyApi)`). 둘째 실행에서 잰 스크립트의 `history.back()`/`go(-1)`과 `a.click()`(`anchorClick`)은 사람의 입력과 구별되지 않는다(F6). 사람의 링크 클릭과 에이전트의 클릭도 둘 다 `anchorClick`이다.
- **H8. 바인딩은 서비스 워커가 다시 시작되면 사라진다.** CDP 세션을 워커에 붙여 둔 채 30초 기다린 뒤(H8a)에는 워커가 그대로였고 탭 전환 신호가 왔다. 세션을 떼고 35초 기다리자 워커가 내려갔다(타깃이 사라짐). 그 상태의 탭 전환은 워커를 새로 띄웠고(새 타깃 ID), 그 워커에는 바인딩이 없었으며(`typeof pegActivity`가 `undefined`) 두 이벤트는 확장이 따로 모아 둔 목록(`pegMissed`)에만 남았다.
- **H9. pegboard의 브리지 워커는 멈추는가, 멈추면 무엇이 다시 띄우는가** (작업 5, `e2e_recording.rs`의 `diag_bridge_worker_stop_and_wake`, Chrome for Testing 157, 두 번째 기계, 2026-11-18) [확인]. 경우마다 새 브라우저로 35가지를 돌렸다: 멈춤 방법 4가지(`Target.closeTarget`, `ServiceWorker.stopWorker`, `ServiceWorker.stopAllWorkers`, 저절로 멈추기를 기다림) × 데몬의 브리지가 워커에 붙어 있음/뗌(`test.detachBridge`) × 깨우기 5가지(`ServiceWorker.startWorker`, `ServiceWorker.dispatchSyncEvent`, 탭 전환(`Target.activateTarget`), 페이지의 `window.open`, `Target.createTarget`). 모든 경우에 시험의 페이지 세션 하나가 `ServiceWorker` 도메인을 켜 둔 채였다.
  - 저절로 멈추기: 데몬이 워커에서 떨어진 채 90초를 기다린 5번 모두 워커가 멈추지 않았다. H8b(35초에 멈춤)와 다르다. 차이의 원인(위 페이지 세션의 `ServiceWorker` 도메인인지, 확장이 다른지)은 가르지 않았다.
  - 강제 멈춤: 세 방법 모두 멈췄다(`closeTarget`과 `stopWorker` 약 110ms, `stopAllWorkers` 0~2ms). 그 뒤 페이지가 본 version은 `stopped`인데 registration은 `running`으로 남았다.
  - 강제로 멈춘 뒤에는 어떤 깨우기도 10초 안에 새 워커를 띄우지 못했다(깨우기 호출은 모두 성공 응답). 예외는 한 줄뿐이다: `stopAllWorkers` + 뗌 + 페이지의 `window.open`에서 2ms 만에 새 워커가 떴고 답했다. 원인은 모르고, 한 번 본 것이라 제품은 이것에 기대지 않는다.
  - 판정(제품): 브리지 호출은 먼저 워커에 2초 핑을 보내고, 답이 없으면 지금 떠 있는 워커 타깃을 한 번 다시 찾아 붙고, 그것도 없으면 곧바로 `bridge_asleep`으로 실패한다(30초 대기 없음). 강제로 멈춘 워커를 되살리지는 못한다. 워커가 새로 뜬 경우의 다시 붙기와 모아 둔 탭 전환 넘겨받기는 단위 시험(가짜 브라우저)으로만 확인했다. 실제로 브리지 워커가 다시 뜨는 것은 이 설정에서 본 적이 없다.

### D. 30분 디스크 사용량 (`42-disk.mjs`)

글 페이지, 그림이 많은 페이지(캔버스 48개, 그라디언트와 잡음), CSS 애니메이션 페이지를 20초마다 돌아가며 열었다. 2초마다 스크롤, 5초마다 흉내 낸 명령 하나(앞뒤 직접 캡처). 스트림(구성 B, JPEG 60, `maxWidth: 1280`, 받자마자 확인)은 초당 2장으로 묶어 실제로 파일에 썼다 [확인].

| 항목 | 값 |
|---|---|
| 시간 | 30.0분 |
| 전체 | 197.0MB(`index.jsonl` 줄 포함), 그림 파일 2,857개(스트림 2,139 + 직접 캡처 718) |
| 스트림 | 받은 프레임 37,072, 쓴 프레임 2,139 |
| 직접 캡처 | 718(실패 0) |
| 분당 / 시간당 | 6.6MB / 394MB |
| 14일 추정 | 하루 24시간 녹화면 132GB, 하루 8시간이면 44GB |
| 5GB로 남는 양 | 하루 24시간이면 0.53일, 8시간이면 1.59일(녹화 약 12.7시간) |

화면이 계속 바뀌고 5초마다 명령 앞뒤로 캡처 두 장을 더 쓰는 시험이라 상한으로 본다(직후 캡처만 하면 캡처 몫이 반으로 준다). 배율 1 화면에서 잰 값이다. 실제 세션의 명령 빈도와 화면 변화, 레티나 화면에서의 크기는 재지 않았다.

### S6b. 끈 도메인에서 나갈 때 이전 문서의 화면이 언제 멈추는가 (`40-screencast.mjs --only=s6b`)

탐색 30번(직접 이동, 다른 호스트로 302, `location=`를 번갈아). R의 세션에서 `Page.setLifecycleEventsEnabled`를 켜고, 새 주 프레임 문서(`frameNavigated`의 `loaderId`)의 lifecycle 이벤트와 `loadEventFired`를 기준점으로 두었다. 탐색마다 직접 캡처(PNG)를 0, 30, 100, 250, 500, 1000, 1500ms에 보냈다(모두 207번). 어느 문서의 것인지는 S6과 같이 가렸다. 프레임의 `metadata.timestamp`(epoch)는 `Network.requestWillBeSent`의 `wallTime - timestamp`로 lifecycle 시계(monotonic)에 맞췄다(42건, 흩어짐 0.6ms) [확인].

| 기준점 | 있던 탐색 | 그 뒤에 도착한 이전 문서 프레임 | 그 뒤에 도착한 이전 문서 캡처 | 그 전에 도착한 새 문서 프레임(잃는 것) |
|---|---|---|---|---|
| `frameStartedNavigating` | 30 | 37 | 27 | 0 |
| `frameNavigated` | 30 | 25 | 26 | 0 |
| `init` | 30 | 25 | 26 | 0 |
| `DOMContentLoaded` | 30 | 19 | 26 | 0 |
| `loadEventFired` / `load` | 30 | 19 | 26 | 0 |
| `firstPaint`, `firstContentfulPaint`, `firstMeaningfulPaintCandidate` | 30 | 0 | 4 | 25 |
| `networkAlmostIdle` | 30 | **0** | **0** | 292 |
| `firstMeaningfulPaint` | 30 | 0 | 0 | 292 |
| `networkIdle` | 30 | 0 | 0 | 293 |
| `InteractiveTime` | 3 | 0 | 0 | 169 |

- **임시 규칙(`loadEventFired`까지 버림)은 맞지 않는다**: 그 뒤에도 이전 문서의 프레임 19장과 캡처 26번이 왔다.
- 이전 문서의 프레임과 캡처가 그 뒤에 하나도 오지 않은 첫 기준점은 `networkAlmostIdle`(와 `firstMeaningfulPaint`)이다. 대신 그 전에 온 새 문서 프레임 292장(탐색 하나에 약 10장, 이 페이지에서 약 1초 분량)을 잃는다.
- 프레임 타임스탬프로는 어느 기준점으로도 가를 수 없다: 그림이 바뀐 시점(`firstPaint` 무렵)에서는 새 문서 프레임 33장이 그보다 앞선 시각으로 찍혔고, `load`와 `networkAlmostIdle` 무렵에서는 이전 문서 프레임 3장이 그보다 뒤의 시각으로 찍혔다. 마지막 이전 문서 프레임과 첫 새 문서 프레임의 시각 차이는 중앙값 33.2ms, 최소 16.1ms다.

**넓힌 실행 (84eec45).** 여섯 종류를 종류마다 30번 돌렸다: 위의 셋, 뒤로 가기(back/forward 캐시에 들어갈 수 있는 두 페이지에서 `history.back()`), 첫 그림이 늦는 페이지(로드 0.7초 뒤 1.5초 바쁜 루프 뒤에야 내용이 보인다), 긴 폴링 페이지(요청 셋을 늘 열어 둔다). 직접 캡처는 탐색마다 0~4000ms에 아홉 번 보냈다. "보낸 뒤"는 캡처를 보낸 순간 그 기준점이 이미 도착해 있었는지로 셌다 [확인].

| 종류 | `frameNavigated.type` | `firstContentfulPaint` 도착 (중앙값) | `networkAlmostIdle` 도착 (중앙값) | `frameNavigated` 뒤 이전 문서 스트림 프레임 | `firstContentfulPaint` 뒤 이전 문서 스트림 프레임 | `frameNavigated` 뒤에 **보낸** 캡처 중 이전 문서 | 실패한 캡처 |
|---|---|---|---|---|---|---|---|
| 직접 이동 | Navigation 30 | 30/30 (44ms) | 30/30 (544ms) | 7 | 0 | 0 / 240 | 6 / 270 |
| 302, 다른 호스트 | Navigation 30 | 30/30 (56ms) | 30/30 (553ms) | 11 | 0 | 0 / 240 | 27 / 270 |
| `location=` | Navigation 30 | 30/30 (47ms) | 30/30 (547ms) | 3 | 0 | 0 / 240 | 4 / 270 |
| 뒤로 가기 | **BackForwardCacheRestore 30** | **0/30** | **0/30** | 9 | (오지 않음) | 0 / 237 | 18 / 270 |
| 첫 그림이 늦는 페이지 | Navigation 30 | 30/30 (2241ms) | 30/30 (720ms) | 1 | 0 | 0 / 240 | 10 / 270 |
| 긴 폴링 | Navigation 30 | 30/30 (46ms) | **0/30** | 0 | 0 | 0 / 240 | 17 / 270 |

- **`frameNavigated` 뒤에 보낸 직접 캡처는 이전 문서를 한 번도 찍지 않았다**(여섯 종류, 1,437번). 이전 문서를 찍은 캡처는 모두 `frameNavigated`가 도착하기 전에 보낸 것이다.
- **새 문서의 `firstContentfulPaint` 뒤에 도착한 이전 문서의 스트림 프레임은 0장이다**(그 이벤트가 온 다섯 종류, 150번). `frameNavigated`와 `loadEventFired` 뒤에는 이전 문서 프레임이 왔다(최대 11장).
- 뒤로 가기는 30번 모두 back/forward 캐시 복원이었고, 이때는 lifecycle 이벤트도 `loadEventFired`도 오지 않는다. `networkAlmostIdle`로 다시 켜는 규칙이었다면 이 탭은 영영 꺼진 채였다.
- 긴 폴링 페이지에서는 `networkAlmostIdle`이 한 번도 오지 않았다(`firstContentfulPaint`는 왔다).
- 첫 그림이 늦는 페이지에서는 `networkAlmostIdle`(약 0.7초)이 `firstContentfulPaint`(약 2.2초)보다 먼저 왔다. 그 사이의 화면은 내용 없는 새 문서였고, 이전 문서 프레임은 `networkAlmostIdle` 뒤에도 0장이었다. 이 데이터에서는 `networkAlmostIdle`로 다시 켜도 새지 않았다. 다만 그 사이에 이전 문서가 보였을 경우를 시험한 것은 아니다.
- 실패한 캡처는 종류마다 4~27번(302가 가장 많다)이다. 실패는 그 명령에 그림이 없다는 뜻이고, 이전 문서가 새는 것은 아니다. 실패한 캡처를 탐색의 어느 때에 보냈는지는 이 실행에서 세지 않았다.
- 뒤로 가기에서 이전 문서의 마지막 스트림 프레임이 `frameNavigated`보다 몇 ms 뒤에 왔는지는 이 실행의 출력에 없다(도착 순서만 셌다). 스크립트에 그 시간과, 실패한 캡처를 `frameNavigated` 앞에 보냈는지 뒤에 보냈는지를 더했다(`S6b <종류> old stream frames after frameNavigated`, `S6b <종류> failed captures`).

### S2. 녹화가 명령에 더하는 시간 (`probe_2b.rs`, 작업 4에서 지웠다. 72f1db2에 있다)

`cargo test -p pegboard-core --test probe_2b -- --ignored --test-threads=1 --nocapture`, 72f1db2. 녹화기 흉내: 브라우저에 두 번째 CDP 연결을 열어 세션 탭에 붙고, 스트림을 걸어 받자마자 확인하고 500ms 안의 프레임을 버린다. 직접 캡처는 명령 직전과 직후에 차례로 기다린다(상한 추정). 명령마다 흉내 꺼짐과 켜짐을 짝지어 20번(순서를 번갈아) `daemon::run_command`로 돌렸다. 더해진 시간 = 켜짐 − 꺼짐(짝마다), 그 중앙값과 최대. 설정마다 실패한 실행은 0이다 [확인].

| 설정 | 품질 | 가로 | 캡처 | 더해진 시간 중앙값 (명령별 범위) | 더해진 시간 최대 (전체) | 캡처 한 번 중앙값 / 최대 | 판정 |
|---|---|---|---|---|---|---|---|
| base (설계 4.2절) | 60 | 1280 | 앞뒤 | 48~73ms, 14개 중 12개가 50ms 넘음 | 139ms | 22~29ms / 58ms | FAIL |
| q40 | 40 | 1280 | 앞뒤 | 44~74ms | 252ms(`scroll`, 캡처 하나가 183ms) | 22~27ms / 183ms | FAIL |
| w800 | 60 | 800 (캡처는 `clip`) | 앞뒤 | 60~82ms | 137ms | 27~39ms / 72ms | FAIL |
| after-only | 60 | 1280 | 직후만 | 20~46ms | 71ms | 17~37ms / 54ms | PASS |
| after-only 다시 (84eec45, 두 번) | 60 | 1280 | 직후만 | 20~48ms, 20~43ms | 66ms, 90ms | 16~40ms / 60ms, 18~38ms / 58ms | PASS, PASS (실패한 캡처 0) |
| light | 40 | 800 (캡처는 `clip`) | 직후만 | 19~49ms | 142ms | 17~41ms / 137ms | PASS |

base에서 명령별 더해진 시간 중앙값(ms): `open` 52, `snapshot -i` 52, `click` 73, `fill` 61, `type` 49, `press Enter` 64, `get url` 61, `get text` 60, `eval` 55, `scroll down 200` 48, `wait 100` 51, `screenshot` 67, `tab new` 59, `tab list` 52. 최대는 모두 1초보다 훨씬 작다(최대 252ms).

- **더해진 시간의 대부분은 차례로 기다리는 직접 캡처다.** base의 더해진 시간(중앙값 약 50~73ms)은 캡처 두 번(각 약 22~29ms)에 가깝다. 직후만 찍으면 캡처 한 번만큼(약 20~46ms)으로 줄어든다. 캡처를 뺀 나머지(스트림이 도는 동안 명령이 느려지는 것과 짝지은 실행 사이의 흔들림)는 명령마다 대략 0~15ms다.
- 품질 40은 거의 차이가 없다. 가로 800은 `clip`을 위한 `Page.getLayoutMetrics` 호출과 `clip` 캡처가 더 느려(V3와 같은 방향) 오히려 늘었다. 효과가 있는 것은 직전 캡처를 빼는 것뿐이다.
- 캡처 한 번의 최대는 183ms(q40의 `scroll`)였다. 1초나 500ms 제한에 닿은 적은 없다.

### 작업 4: 실제 녹화기가 명령에 더하는 시간

소유자 결정(2026-11-17, F7에 따라): 직전 캡처는 하지 않는다. `frameBefore`는 명령이 시작할 때 그 탭에 마지막으로 저장된 프레임(스트림 프레임, 또는 앞 명령의 직후 캡처)이고, 없으면 비운다. 직후 캡처 한 장(품질 60. 그대로 찍어 가로가 1280을 넘으면, 곧 배율이 1보다 크거나 창이 1280보다 넓으면 화면 영역을 `clip`으로 주고 `scale`로 가로 1280에 맞춘다. F3을 넓힌 것이다. 배율에는 페이지 확대도 들어간다)만 찍고, 제한은 500ms, 제한을 넘긴 탭은 30초 동안(또는 그 탭의 스트림 프레임이 올 때까지) 찍지 않는다. 캡처는 브라우저가 그 답보다 먼저 보낸 이벤트를 녹화기가 모두 처리한 뒤에 판정한다(그 사이에 화면 기록을 끈 페이지로 간 탐색이 있으면 버린다).

측정: `cargo test -p pegboard-cli --test e2e_recording recording_overhead_meets_the_targets -- --ignored --nocapture`. 세션 하나에서 S2의 14개 명령을 명령마다 20쌍, 시험 훅 `test.setScreen`으로 화면 기록을 켜고 끈 상태를 번갈아(순서도 번갈아) 돌린다. 시간은 동작 기록 항목의 `durationMs`(데몬이 잰 명령 시간, 직후 캡처 포함), 더해진 시간 = 켜짐 − 꺼짐(짝마다). 켜짐마다 스트림을 150ms 전에 다시 건다(S2와 같다).

결과 (2026-11-17, 두 번째 기계: 데스크톱 Mac, 화면 배율 1, 12d2703, 명령마다 20쌍). 배포용은 `cargo test --release`, 디버그는 `cargo test`로 만든 데몬이다:

| 명령 | 더해진 시간 중앙값, 배포용 빌드 (ms) | 더해진 시간 중앙값, 디버그 빌드 (ms) |
|---|---|---|
| `open` | 44 | 40 |
| `snapshot -i` | 26 | 26 |
| `click` | 48 | 49 |
| `fill` | 51 | 48 |
| `type` | 51 | 54 |
| `press Enter` | 32 | 32 |
| `get url` | 36 | 34 |
| `get text` | 37 | 34 |
| `eval` | 32 | 34 |
| `scroll down 200` | 30 | 32 |
| `wait 100` | 31 | 29 |
| `screenshot` | 40 | 34 |
| `tab new` | 41 | 40 |
| `tab list` | 33 | 28 |
| 최대 (모든 명령) | 87 | 88 |

그중 Chrome의 직접 캡처(CDP 왕복) 중앙값이 명령마다 16~41ms이고, 캡처를 writer에 넘기는 시간은 0.1ms 이하였다. 50ms를 넘은 것은 배포용의 `fill`, `type`(51ms)과 디버그의 `type`(54ms)이다.

**소유자 결정 (2026-11-18): 4.6절의 중앙값 기준을 60ms로 올린다.** 작업 4의 실제 녹화기(12d2703)를 두 번째 기계에서 잰 결과, 배포용 빌드에서 더해진 시간의 중앙값은 26~51ms(`fill`·`type` 51ms, `click` 48ms), 최대 87ms였다. 그중 Chrome의 직접 캡처 자체가 명령당 20~40ms를 차지하고, 파일 쓰기 대기는 0.1ms 이하, 나머지는 1ms 남짓이었다. 화질과 크기를 낮춰도 거의 줄지 않음은 S2에서 확인했다. 최악 1초 기준은 그대로다.

### 판정 줄

작업 3~5는 아래 줄을 따른다. 아직 결과가 없는 줄은 "보류"라고 적었다.

- F1: 스트림은 녹화기의 자기 연결에 건다(구성 B) (근거: V1, V2, V5. 잰 네 상태에서 A와 B의 프레임 수와 캡처가 같고, 에이전트 세션의 시작·중지가 B의 스트림에 영향이 없다. B를 고른 이유는 프레임이 포커스 유지 연결의 이벤트 방송을 채우지 않는다는 것이다. 다른 Space와 잠금에서의 A와 B 비교는 미측정)
- F2: 받자마자 확인한다 (근거: V4. 두 방식 모두 마지막 상태의 프레임이 남는다. 늦춘 확인은 브라우저 CPU를 한 코어의 약 4%만큼 줄이지만, 초당 2장으로 묶으므로 받자마자 확인해도 저장량은 같다)
- F3: `devicePixelRatio`가 1이면 직접 캡처는 그대로(`clip` 없이) 찍는다. **1보다 크면 `Page.getLayoutMetrics`로 구한 화면 영역을 `clip`으로 주고 `scale`을 가로가 1280 이하(스트림의 `maxWidth`와 같다)가 되게 준다.** 작업 4는 이 규칙을 넓혀 만들었다: 그대로 찍으면 가로가 1280을 넘을 때(배율이 1보다 크거나, 배율 1이어도 창이 1280보다 넓을 때) `clip`과 `scale`을 쓰고, 배율 2라도 창이 640 이하면 그대로 찍는다(위 "작업 4". 넓은 창의 `clip` 비용은 미측정) (근거: V3. 배율 1 화면에서 `clip`은 크기를 줄이지 않고 15ms 느리다. 배율 2 화면에서는 그대로 찍으면 가로 2560이 된다. 레티나 화면에서의 캡처 시간과 크기는 미측정이다. 쓸 수 있는 두 번째 레티나 기기가 없어 지금 재지 않는다)
- F4: 보이는 탭, 같은 창의 뒤쪽 탭, 최소화한 창, 다른 창에 가려진 창에서는 스트림과 직접 캡처가 모두 온다(뒤쪽 탭과 최소화는 초당 약 4장). 뒤쪽 탭 상태는 화면에서 확인하지 않았다. 다른 Space, 화면 잠금, 디스플레이 절전은 **보류(미측정)**. 재생 화면의 "화면 없음"은 기록된 프레임이 없는 구간에 보인다(어느 상태에서 생기는지는 보류한 상태의 측정 뒤에 정한다) (근거: V1, V2)
- F5: **들어갈 때**의 기준은 주 프레임의 `Page.frameNavigated`다. 그 주소가 끈 도메인이면 그때부터 스트림 프레임과 직접 캡처를 버린다. `frameStartedNavigating`도 늘 먼저 오지만, 302로 넘어간 곳의 주소는 `frameNavigated`에서야 안다. 탐색 시작부터 `frameNavigated`까지 온 프레임은 이전 문서의 것이었으므로 시작부터 버릴 필요가 없다(S6 두 실행, 새 문서가 먼저 온 적 0). **끈 도메인에서 나갈 때**는 다음을 따른다.
  - 직접 캡처: 새 주 프레임의 `frameNavigated`가 도착한 **뒤에 보낸** 캡처만 쓴다. 그 전에 보낸 캡처는 응답이 늦게 와도 버린다. 근거: 그 뒤에 보낸 캡처 1,437번 중 이전 문서 0(S6b 여섯 종류).
  - 스트림 프레임: 새 문서(`frameNavigated`의 `loaderId`)의 `Page.lifecycleEvent` `firstContentfulPaint`까지 버린다. 그 전에 온 새 문서 프레임은 잃고(탐색 하나에 약 1장, 첫 그림이 늦는 페이지에서는 그림이 나올 때까지), 그 구간은 재생 화면에 "화면 기록 꺼짐"으로 보인다. 근거: 그 뒤의 이전 문서 프레임 0(다섯 종류, 150번). `networkAlmostIdle`은 쓰지 않는다: 긴 폴링 페이지에서 30번 모두 오지 않았고 back/forward 캐시 복원에서도 오지 않는다. `firstContentfulPaint`가 오지 않는 문서(내용을 그리지 않는 페이지)는 기록되지 않은 채로 남는다(닫힌 쪽으로 실패).
  - back/forward 캐시 복원(`frameNavigated.type`이 `BackForwardCacheRestore`, lifecycle 이벤트가 오지 않는다): 스트림 프레임을 `frameNavigated`부터 **250ms** 동안 버리고, `frameNavigated` 뒤에 보낸 직접 캡처 한 장으로 그 구간의 그림을 남긴다(만든 것은 이 250ms 동안 직접 캡처도 하지 않는다: 닫힌 쪽. 작업 4). 250ms는 "잰 가장 긴 지연의 두 배와 250ms 중 큰 쪽"이다: 뒤로 가기만 30번 돌린 따로 한 실행(f80a503, `--only=s6b --kinds=history-back`. 위 표의 84eec45 실행과 다르다)에서 `frameNavigated` 뒤에 이전 문서의 스트림 프레임이 온 것은 3번, 마지막 것은 `frameNavigated` 뒤 최대 14ms, 중앙값 5ms였다(두 배 28ms). 가벼운 페이지에서만 쟀으므로 아래 한도를 250ms로 두었다. 같은 실행에서 `frameNavigated` 뒤에 보낸 캡처 236번 중 이전 문서 0, 실패한 캡처 22번은 모두 `frameNavigated` 전에 보낸 것이었다.
  - 모두 가벼운 시험 페이지에서 잰 것이다(종류마다 30번) (근거: S6, S6b)
- F6: 탐색 이벤트나 확장 신호에는 사람과 에이전트(또는 페이지 스크립트)를 확실히 가르는 신호가 없다. 판정은 시간으로 한다: 명령 실행 구간 밖에서 일어난 것만 사람 개입 후보다. 그리고 **어느 것도 확실한 것으로 보지 않는다. 모두 "사람 개입 가능성"이다.** 이유:
  - `frameRequestedNavigation` 없이 시작한 탐색(주소창, 뒤로·앞으로): 페이지 스크립트의 `history.back()`, `history.go(-1)`도 같은 모양이다(`frameStartedNavigating(historyDifferentDocument)`, `BackForwardCacheRestore`, `frameRequestedNavigation` 없음).
  - 링크 클릭(`anchorClick`): 스크립트의 `a.click()`도 `frameRequestedNavigation(anchorClick)`이다.
  - 탭 전환(`tabs.onActivated`): 페이지가 `window.open`으로 연 팝업이 열리고 닫힐 때도 두 번 온다(사람 없이). 이 단계의 `window.open`은 CDP가 준 사용자 제스처(`Runtime.evaluate`의 `userGesture`)로 열었다. 제스처 없이 연 팝업은 팝업 차단에 막혔을 것이다.
  - 앱 전환(`windows.onFocusChanged`): 이번에 사람 쪽 단계에서만 보였지만, 페이지가 새 창을 열 때 오는지는 재지 않았다.
  - 사람 개입이 아닌 것: `frameRequestedNavigation`의 `scriptInitiated`, `metaTagRefresh`, 그리고 `navigatedWithinDocument(historyApi)`.
  - 탭 전환은 CDP로는 보이지 않으므로 시험용 확장 방식의 신호를 브리지에 넣는다. 워커가 다시 시작되면 바인딩이 사라진다(두 실행 모두). 브리지는 워커를 다시 붙일 때마다 바인딩을 다시 걸고, 확장이 모아 둔 이벤트를 넘겨받는다: 다시 건 바인딩으로 모아 둔 2건을 넘겨 2건 모두 받았다(H8 재전달, [확인]).
  - (근거: H1~H8 두 실행. 사람 쪽 입력은 모두 합성 운영체제 입력이다. 둘째 실행(84eec45)에서는 H1~H3의 입력이 측정하던 탭에 닿지 않은 것으로 보이고(H1에 탐색 신호 없이 `tabs.onActivated`, H2와 H3는 신호 없음), 에이전트의 `click`도 탐색 신호가 없었다. 그래서 그 넷은 첫 실행의 결과를 쓴다. 이 어긋남의 원인은 조사하지 않았다)
- F7 (배율 1 화면의 결과): 설계 그대로(품질 60, 가로 1280, 명령 앞뒤 캡처)로는 4.6절의 중앙값 50ms를 못 지킨다(한 번 실행, 14개 명령 중 12개가 50ms 넘고 최대 73ms. 최악 1초는 지킨다). 직후 캡처만 하면(after-only, 품질과 가로는 그대로) 세 번 돌려 세 번 모두 지켰다: 첫 실행 20~46ms, 다시 돌린 두 번은 20~48ms와 20~43ms(최대 90ms), 실패한 캡처 0. **기준까지의 여유는 가장 좁을 때 2ms**(`tab new` 48ms)이다. 이 여유는 실행 사이의 흔들림(같은 명령의 중앙값이 실행마다 최대 9ms 달랐다: `fill` 45→36ms, `tab new` 48→39ms)보다 작다. 그래서 "after-only면 50ms를 지킨다"는 이 기계에서 아슬아슬하게 맞은 것으로 읽어야 한다. 흉내는 켜짐 실행마다 150ms 전에 스트림을 시작했으므로 오래 돈 스트림의 상태는 아니다. 직전 캡처를 뺄지(그러면 `frameBefore`는 그 탭의 마지막 스트림 프레임을 가리킨다)는 소유자가 정한다. 캡처 제한 시간은 500ms(잰 최대 183ms) (근거: S2). 소유자는 직전 캡처를 빼기로 했고(2026-11-17), 실제 녹화기를 잰 뒤 중앙값 기준을 60ms로 올렸다(2026-11-18, 위 "작업 4")
- F8 (배율 1 화면의 결과, 앞뒤 캡처를 넣은 상한): 30분 197MB(분당 6.6MB, 시간당 394MB). 14일 추정은 하루 24시간 녹화면 132GB, 8시간이면 44GB. 5GB 한도로는 녹화 약 12.7시간 분량의 화면이 남는다 (근거: D)

### 멈춤 조건 판정 (작업 1 6단계, 지금까지의 결과로)

- **M1: 잰 상태에서는 해당 없음, 보류 셋.** 뒤쪽 탭, 최소화, 가려진 창에서 스트림 프레임이 오고 캡처도 10번 모두 1초 안에 성공했다. 다른 Space, 화면 잠금, 디스플레이 절전은 미측정이다.
- **M2: 해당 없음, 단 설계 변경이 필요하다.** 설계 그대로(base)는 14개 명령 중 12개의 더해진 시간 중앙값이 50ms를 넘는다(48~73ms, 최대 139ms; 1초를 넘은 것은 없다). 그러나 가벼운 설정(품질 40, 가로 800, 직후만: 19~49ms, 최대 142ms)과 직후 캡처만 하는 설정(20~46ms, 최대 71ms)으로 모두 맞춘다. M2는 "가벼운 설정으로도 못 맞춘다"일 때만 멈추므로 해당 없다. 맞추는 방법은 직전 캡처를 빼는 것이다(F7). after-only를 두 번 더 돌려 두 번 모두 맞췄고(실패한 캡처 0), 여유는 가장 좁을 때 2ms다.
- **M3: 해당 없음.** S4를 e48efe8에서 다시 돌렸다(클립보드에 일반 텍스트만 둔 상태). 녹화기 흉내 옆에서 2a 방어가 모두 그대로였다: 클립보드 쓰기와 읽기 막힘, 사설 주소 막힘, 내려받기가 세션 파일로 감, 팝업의 내려받기가 그 세션 것으로 기록됨, 대화 상자 수락, 팝업이 세션에 들어옴. S4의 스크린캐스트 항목은 "녹화기의 스트림이 계속 온다"는 조건만 실패했는데, 그 항목의 페이지(`/form`)가 바뀌지 않는 정적 페이지라 프레임이 오지 않았기 때문이다(방어와의 충돌이 아니다). 에이전트가 세션 프록시로 보낸 `startScreencast`/`stopScreencast`의 거부 자체는 `e2e_proxy`의 `agent_cannot_start_or_stop_the_screencast`가 확인한다(작업 3). V5(프록시 없이)에서도 에이전트 세션은 녹화기의 스트림을 멈추지 못했다.
- **M4: 해당 없음.** 새 문서의 프레임(스트림 50번, 캡처 147번)이 `frameStartedNavigating`이나 `frameNavigated`보다 먼저 온 적이 없다. 다만 반대 방향(끈 도메인에서 나갈 때 이전 문서가 `frameNavigated` 뒤에도 찍히는 것)은 M4의 조건이 아니지만 화면 끄기에 영향이 있다(F5).
- **M5: 해당 없음(배율 1 화면).** 30분 197MB로 1GB 아래이고 보고 기준 250MB 아래다. 다만 5GB 한도에 화면 약 12.7시간 분량만 들어가므로, 화면을 보존하는 기간은 사실상 14일이 아니라 용량 한도가 정한다(설계 4.7절은 용량 한도로 지울 때 화면부터 지운다).

### 작업 8의 수동 확인으로 넘기는 것

소유자의 기계 시간이 필요한 아래 항목은 작업 8의 수동 확인에서 한다. 그동안 작업 3은 위의 판정 줄대로 진행한다. 작업 8이 [phase2b-manual-checks.md](./phase2b-manual-checks.md)의 P3, P4, P5로 옮겼다.

- 화면 잠금과 디스플레이 절전(사람이 잠금을 푼다): `cd spikes && node 40-screencast.mjs --auto --with-lock --with-sleep --only=locked,display-sleep`.
- 다른 Space(Space 두 개 이상, Control+←/→ 단축키 켬): `cd spikes && node 40-screencast.mjs --auto --only=other-space`.
- 사람이 직접 하는 H1~H5: `cd spikes && node 41-human-signals.mjs` (`--auto` 없이).
- 41 둘째 실행(84eec45)에서 H1~H3의 합성 입력이 측정하던 탭에 닿지 않은 것(그리고 에이전트 `click`에 탐색 신호가 없던 것)의 원인.

### 미측정 (2b)

- 다른 Space(이번 기계에서 상태를 만들지 못함), 화면 잠금과 디스플레이 절전(사람이 필요한 실행을 아직 안 함): V1, V2.
- 레티나 화면(배율 2)에서의 V3, S2, D: 캡처 시간, 프레임 크기, 디스크 사용량. 쓸 수 있는 두 번째 레티나 기기가 없어 재지 않는다. F3의 규칙(배율이 1보다 크면 `clip`으로 가로 1280 이하)은 측정 없이 정했다.
- 사람이 직접 한 H1~H5(이번은 합성 운영체제 입력), 뒤로 단추 클릭(Cmd+[로 대신함).
- F5: 무거운 페이지에서 back/forward 캐시 복원 뒤 이전 문서 프레임이 오는 시간(250ms 한도가 충분한지), 뒤로 가기 외 종류에서 실패한 캡처를 보낸 때, 내용을 그리지 않는 페이지, 같은 문서 안의 탐색(`pushState`)에서 나가는 경우, 실제 사이트.

## 3a단계 측정

### 작업 1. 웹소켓 하나 위의 브라우저 세션 둘 (2026-11-21)

3a 설계 F7의 전제(브라우저 세션 둘이 연결 둘처럼 독립적인가)를 순정 Chrome for Testing 157.0.8103.78로 확인했다. 두 번째 기계에서 `crates/pegboard-core/tests/e2e_link.rs`(6개, `#[ignore]`)를 돌렸고 모두 통과했다. 시험은 `CdpConn`을 쓰지 않고 웹소켓 하나에 JSON을 직접 보낸다. 표기는 위와 같다: [확인]은 직접 관찰한 것.

| 항목 | 관찰 | 중계 계층(작업 2)에 주는 결론 |
|---|---|---|
| 브라우저 세션 만들기 | `Target.attachToBrowserTarget`을 한 연결에서 두 번 부르면 세션 ID도 브라우저 타깃 ID도 서로 다른 세션이 생긴다. 응답보다 먼저 루트(`sessionId` 없음)에 `Target.attachedToTarget`이 온다 [확인] | 루트의 그 이벤트는 중계 계층 자신의 것이다. 어느 가상 연결에도 주지 않는다 |
| `setDiscoverTargets` | S1에서만 켜면 `targetCreated`는 S1에만 온다. S2와 루트에는 없다 [확인] | 세션 ID로만 라우팅하면 된다. 흉내 낼 상태가 없다 |
| `setAutoAttach`(브라우저 수준, flatten) | S1에서만 켜면 새 탭의 `attachedToTarget`은 S1에만, 그 자식 세션의 이벤트는 자식 세션 ID로만 온다 [확인] | 자식의 주인 = `attachedToTarget`을 실어 온 세션의 주인 |
| 같은 탭에 붙은 두 페이지 세션 | 한쪽만 `Runtime.enable`하면 다른 쪽에는 그 이벤트가 오지 않는다. 둘 다 켜면 둘 다 받는다 [확인] | 페이지 세션도 독립 |
| `Browser.setDownloadBehavior` | 컨텍스트별 값을 S1, S2에서 따로 걸어도 서로 덮지 않는다 [확인] | 다운로드 감시를 가상 연결로 옮겨도 된다 |
| `Fetch.enable` | 한 페이지 세션에서 요청을 멈춰도 다른 세션에는 `requestPaused`가 오지 않고 그 세션의 명령도 막히지 않는다. 요청 자체는 같은 것이라 멈춘 쪽이 풀어야 끝난다 [확인] | 방어 장치를 가상 연결로 옮겨도 된다 |
| `Page.startScreencast` | 같은 탭의 두 세션이 각자 스트림을 받고, 한쪽을 멈춰도 다른 쪽 프레임은 계속 온다(멈춘 뒤 3장) [확인] | 녹화기를 가상 연결로 옮겨도 된다 |
| 브라우저 세션 떼기 | 루트에서 S1을 떼면 S1에서 붙인 페이지 세션도 같이 떨어진다(그 뒤 명령은 `-32001 Session with given id not found.`) [확인] | 가상 연결을 닫을 때 브라우저 세션 하나만 떼면 된다. 표는 따로 지운다 |
| 프록시 허용 메서드 | 브라우저 수준 허용 메서드(`Browser.getVersion`, `Target.getTargets`, `setDiscoverTargets`, `setAutoAttach`, `getTargetInfo`, `closeTarget`)가 S1과 루트에서 같은 모양의 결과·오류를 낸다 [확인] | 세션 프록시는 가상 연결 위에서 그대로 동작한다 |

**결론**: F7의 전제가 맞다. 중계 계층은 연결별 상태를 흉내 낼 필요 없이 "세션 ID → 가상 연결" 표와 요청 ID 다시 매기기만 하면 된다. 포크(파이프)에서 같은 결과인지는 작업 7에서 다시 본다.

### 3a 작업 7. `browser/` 구조, 브랜딩, 첫 포크 빌드 (2026-11-24)

Chromium `156.0.8078.109`에 브랜딩 패치 하나를 얹어 `Pegboard.app`을 빌드했다. 빌드는 작업 기기(Apple M5 Pro, 15코어, 48GB)에서, 앱 실행과 시험은 두 번째 기기의 GUI 세션에서 했다.

| 항목 | 값 |
|---|---|
| 순정(패치 없음) 첫 빌드, `-j 8` | 2시간 23분. 그 전 시도가 기기 멈춤으로 끊긴 뒤 이어서 잰 것이라, 빈 상태부터는 2시간 반~3시간으로 본다 |
| 브랜딩 뒤 증분 빌드 | 약 1,180단계. 걸린 시간은 기기 재시작으로 로그를 잃었다. 파일 시각으로 본 마지막 브랜딩 재적용 뒤 빌드는 약 2분 20초(빌드 로그 생성부터 프레임워크 링크까지)인데, 1,180단계 빌드와 같은 것인지는 확인 못 했다 |
| `disable_fieldtrial_testing_config` 추가 뒤 증분 | 1분 58초(`build.sh` 출력) |
| `apply.sh` 재적용(같은 내용, 파일 시각만 바뀜) 뒤 증분 | 42초 |
| `out/Pegboard` 디스크 | 11GB(앱 698MB). 소스와 합쳐 74GB |
| 패치 예산(`budget.sh`) | 업스트림 파일 4개, 추가 8줄, 삭제 8줄, 합계 16줄 |

- **동시 작업은 8개로 묶는다.** 기본 병렬도(코어 수 전부)로 빌드하다 작업 기기가 두 번 커널 패닉으로 멈췄다. `build.sh`는 기본 `-j 8`에 `nice`로 돈다(`PEGBOARD_BUILD_JOBS`로 바꿀 수 있다).
- **`args.gn`에서 `enable_nacl`을 뺐다.** 156에서는 효과가 없다고 `gn`이 경고한다.
- **`disable_fieldtrial_testing_config = true`를 더했다.** Chromium 이름의 빌드는 기본으로 `testing/variations/fieldtrial_testing_config.json`의 실험을 켠다. 그중 `AperitifHelpers`의 도우미(`Pegboard Helper (Aperitif).app`)가 `aperitif: Failed to initialize sandbox`로 죽어 네트워크 서비스가 없었다(HTTP 요청이 서버에 닿지 않음). 실행 때 `--disable-field-trial-config`를 주면 도우미가 순정 이름으로 뜬다. 같은 실험이 켜진 Chrome for Testing의 Aperitif 도우미는 잘 돈다. 원인(임시 서명이나 빌드 차이)은 보지 않았다 [확인: 현상과 끄면 사라지는 것]. 실패를 본 앱은 `build.sh`가 만든 `out/Pegboard/Pegboard.app`을 그대로 복사한 것(링커 임시 서명, `package-dev.sh`를 거치지 않음)이다. 제대로 서명한 빌드에서 이 실험을 다시 켜 보는 것은 3b 또는 버전 올리기 때 할 일로 남긴다(계획 작업 10의 열린 항목).
- **키체인이 첫 요청을 막는다.** 새로 빌드한 앱은 쿠키 저장소를 열 때 키체인 항목 `Pegboard Safe Storage`를 만들며 사용자에게 묻는다. 답이 없으면(화면 잠금 등) 모든 HTTP 요청이 `URL_REQUEST_START_JOB` 뒤에서 멈춘다(넷로그). `--use-mock-keychain`을 주면 바로 된다 [확인]. 시험의 파이프 판 `RawLink`는 이 플래그를 준다. 포크 모드의 데몬 시험(작업 9, 10)도 같은 문제를 만날 것이다.
- **이름과 경로** [확인]: `CFBundleIdentifier` = `app.pegboard.browser`, `CFBundleName`·`CFBundleDisplayName` = `Pegboard`, 실행 파일 `Contents/MacOS/Pegboard`, 프레임워크 `Pegboard Framework.framework`, 도우미 `Pegboard Helper*.app`. 앞에 뜬 앱 이름(`lsappinfo front`)과 창 주인 이름(CGWindowList)이 `Pegboard`. 응용 프로그램 메뉴 제목은 `CFBundleName`에서 오고 메뉴 항목(`About/Hide/Quit Pegboard`)은 `IDS_PRODUCT_NAME`으로 채워진다(`main_menu_builder.mm`). 메뉴 자체는 손쉬운 사용 권한이 없어 읽지 못했다 [미확인]. 맥의 창 제목은 탭 제목이라 앱 이름이 들어가지 않는다.
- **기본 사용자 데이터**: `--user-data-dir` 없이 켜면 `~/Library/Application Support/Pegboard`에 `Default`, `Local State`가 생긴다 [확인]. 임시 `--user-data-dir`로 켜도 그 디렉터리에 `Crashpad/`가 생긴다. 업스트림이 충돌 보고 위치(`DIR_CRASH_DUMPS`)를 기본 사용자 데이터 디렉터리 아래로 정하기 때문이고(`chrome/common/chrome_paths.cc`), 프로필 데이터는 없다. 설계 F9와 어긋나지 않는다.
- 메뉴와 화면 곳곳의 다른 문자열(`About Chromium` 등)은 아직 Chromium이다. 이번 패치는 제품 이름 두 개만 바꿨다(3b에서).
- **패치 왕복** [확인]: `export.sh`로 뽑은 `branding.patch`를 `PEGBOARD_APPLY_FORCE=1 apply.sh`로 깨끗한 태그에 다시 얹었더니 `git apply --3way`가 네 파일 모두 깨끗하게 적용했고, 새 `pegboard-work`의 트리가 이전 것과 같았으며, 다시 뽑은 패치가 글자 하나 다르지 않았다.

#### 파이프 위 F7 전제 (작업 7 5단계)

작업 1의 `e2e_link.rs` 여섯 시험을 포크에 `--remote-debugging-pipe`(브라우저가 fd 3을 읽고 fd 4에 쓴다, NUL로 끝나는 JSON)로 돌렸다. `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<Pegboard.app> cargo test -p pegboard-core --test e2e_link -- --ignored --nocapture --test-threads=1 <여섯 이름>`. 여섯 모두 통과했다. 같은 파일로 순정 Chrome for Testing도 여섯 모두 통과했다.

```
OBSERVED discover_s1_only: s1_got=true s2_got=false root_got=false
OBSERVED auto_attach_s1_only: attached_on_s1=true attached_on_s2_or_root=false child_event_only_on_child=true
OBSERVED page_sessions_one_tab: p2_got_event_before_its_own_enable=false both_got_m2=true
OBSERVED per_session_download_fetch_screencast: download_a_in_a=true download_b_in_b=true download_crossed=false fetch_paused_on_p2=false p2_commands_free_while_paused=true paused_fetch_completes=true frames_p2_after_p1_stop=3 frames_p1_after_stop=false
OBSERVED child_after_parent_detach=gone root_detach_response={"id":6,"result":{}}
OBSERVED allowlist_root_vs_s1: same_shape=true Browser.getVersion=result Target.getTargets=result Target.setDiscoverTargets=result Target.setAutoAttach=result Target.getTargetInfo=result Target.getTargetInfo=error Target.closeTarget=error
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 4 filtered out; finished in 7.27s
```

- **결론**: 파이프 위에서도 F7의 전제가 맞다.
- 한 번(다섯 번 중) `download_behavior_fetch_and_screencast_are_per_session`이 `P1 still got frames after stopScreencast`로 실패했다. `stopScreencast` 응답 뒤에 이미 만들어진 P1 자신의 프레임이 하나 더 온 것으로 보인다. 다른 세션으로 샌 것이 아니라 F7과는 상관없지만, 녹화기가 멈춘 뒤 프레임 하나를 더 받을 수 있다고 보고 다뤄야 한다. 같은 시험을 네 번 더 돌린 것은 모두 통과했다. **후속**: 녹화기(`recorder`)는 `Page.stopScreencast` 뒤에 프레임이 하나 더 와도 견뎌야 한다(그 프레임을 버리거나 받아도 문제가 없어야 한다). 작업 10에서 녹화기 쪽 처리를 확인한다.
- 파이프 판은 첫 명령 전에 브라우저가 답할 때까지 30초까지 기다린다(웹소켓 판은 주소를 받은 뒤라 이미 떠 있다). 기다리지 않으면 첫 명령이 3초 안에 답을 못 받았다.

### 3a 작업 8. `Pegboard` CDP 도메인 (2026-11-24)

`//pegboard/devtools`(정의 `pegboard_protocol.pdl`, 핸들러 `pegboard_handler.{h,cc}`)와 업스트림 연결 패치 `pegboard-cdp-domain.patch`를 더했다. 빌드는 작업 기기, 시험은 두 번째 기기의 GUI 세션에서 했다.

| 항목 | 값 |
|---|---|
| 도메인 첫 빌드(새 소스, `chrome_devtools_session.h` 수정, `protocol.json`과 생성 코드 다시 만들기) | `build.sh` 47초. 그 전에 생성 단계(3초)와 새 `.o` 두 개를 따로 컴파일했다(따로 재지 않았다, 파일 하나에 수십 초) |
| 헤더 수정 증분(`chrome_devtools_session.h`, `pegboard_handler.h`를 `touch`) | 36초(`build.sh` 출력). 다시 컴파일되는 것은 두 `.cc`뿐이고 대부분이 프레임워크 링크다 |
| `.cc` 두 개의 서식만 바꾼 증분 | 37초 |
| 검토 반영(핸들러, `.pdl`, content 파일 하나) 증분 | 73초. `.pdl` 주석이 바뀌어 생성 코드도 다시 만들었다 |
| `dcheck_always_on = false` 뒤 빈 상태와 같은 다시 빌드(55,323단계) | 2시간 44분: 2시간 0분에 도구 시간 제한으로 끊긴 뒤(42,509단계) 이어서 43분 51초 |
| 패치 예산(`budget.sh`, 전체) | 업스트림 파일 9개, 추가 42줄, 삭제 11줄, 합계 53줄 |
| `branding.patch` | 파일 4개, +8 −8, 16줄(작업 7과 같다) |
| `pegboard-cdp-domain.patch` | 파일 5개, +34 −3, 37줄: `chrome/browser/devtools/BUILD.gn` +10 −1, `chrome_devtools_session.cc` +9, `chrome_devtools_session.h` +5, `inspector_protocol_config.json` +4, `content/browser/devtools/protocol/target_handler.cc` +6 −2 |

- **A10의 남은 항목(헤더 수정 증분)**: 0단계의 한 줄 수정 증분 89초보다 짧다. 이 헤더들은 포함하는 파일이 적어서다. 많이 포함되는 업스트림 헤더를 고치면 훨씬 길어질 수 있다. 그런 헤더는 재지 않았다.
- **도메인을 여는 조건**(`PegboardHandler::IsAvailable`): 핸들러는 `ChromeDevToolsSession`이 만든다. 세 가지를 모두 만족해야 한다.
  - 브라우저 타깃 세션이다.
  - 클라이언트가 `IsTrusted()`와 `AllowUnsafeOperations()`를 둘 다 참으로 답한다.
  - 클라이언트의 종류(`GetTypeForMetrics()`)가 `RemoteDebugger`(파이프 자신의 세션)나 `DevTools`(그 위에 `Target.attachToBrowserTarget`으로 연 content의 `TargetHandler::Session`)다.
  - content에는 검사할 형식이 없어(RTTI 없음) 종류는 측정용 이름으로 본다. 허용 목록이므로 모르는 종류는 막힌다.
  - 156에서 실제로 막는 것은 unsafe 조건이다. `IsTrusted()` 검사와 종류 검사는 방어용이고 156에서는 중복이라, 어느 변형으로도 결과를 바꿀 수 없다(그래서 고정하는 시험이 없다).
  - DevTools 화면(`DevToolsUIBindings`)도 종류가 `DevTools`다. unsafe 조건에서만 막히며, 직접 확인하는 e2e는 없다(간접적으로만 다룬다).
  - 156에서 `AllowUnsafeOperations()`가 참인 클라이언트는 파이프, 그 자식 세션, 그리고 파이프가 `Target.exposeDevToolsProtocol {inheritPermissions:true}`로 페이지에 준 바인딩(`BrowserConnectorHostClient`, 종류 `Other`)이다. TCP 원격 디버깅, DevTools 화면, `chrome.debugger`는 거짓이다.
  - **바인딩 구멍**(검토에서 나옴, 실측 [확인]): 바인딩 자신은 종류 검사로 막힌다. 하지만 바인딩이 `Target.attachToBrowserTarget`으로 연 세션은 종류가 `DevTools`이고, 권한은 루트인 바인딩을 따른다. 그래서 `IsAvailable`만으로는 막을 수 없었다. `pegboard-cdp-domain.patch`가 content의 `ExposeDevToolsProtocol`에서 `inheritPermissions: true`를 거부하게 했다(`"inheritPermissions is not supported in Pegboard"`).
    - 이 옵션이 물려주는 권한은 unsafe 하나뿐이다. 그래서 바인딩이 잃는 것은 PWA 도메인, `Page.addCompilationCache`, 그리고 여기서는 Pegboard 도메인이다.
    - 이 거부를 되돌린 빌드(그때는 조용히 권한만 낮추던 판)에서는 `exposed_protocol_binding_has_no_domain`의 자식 세션 `Pegboard.claim`이 성공했다.
  - 세션 프록시는 에이전트에게 이 메서드를 원래 막는다(`GUARD_METHODS`). 단위 시험 `expose_devtools_protocol_stays_refused`가 이것을 고정한다.
  - 파이프 세션 사이에서는 `Pegboard.claim`이 주인을 가린다. 주인이 아닌 세션의 `Pegboard.*`는 디스패처가 없는 메서드에 주는 것과 같은 `-32601 "'Pegboard.<m>' wasn't found"`를 받는다. 다만 생성된 디스패처가 매개변수를 먼저 보므로, 모양이 틀린 호출은 `-32602`를 받는다(도메인이 정의되어 있다는 것만 드러난다).
- **에이전트 프로필 판정**: 브라우저가 디렉터리 이름으로 직접 한다(`PegboardAgent` 또는 `PegboardAgent-` 접두). 거기에 더해 일반 프로필이어야 하고(시크릿·게스트·시스템이 아님) 사용자 데이터 디렉터리 바로 아래에 있어야 한다. 모르는 컨텍스트, 시크릿 컨텍스트, 사람 프로필의 컨텍스트는 `-32000`으로 거부한다. 타깃은 탭 자신의 페이지 타깃이어야 하고(프레임이나 미리 렌더링된 페이지의 타깃은 아님) 그 탭이 에이전트 프로필의 일반 창에 있어야 한다. `closeTargets`, `ungroupTargets`는 하나라도 에이전트 탭이 아니면 아무것도 하지 않고 거부한다.
- **`openProfileWindow`가 만드는 이름**은 더 좁다. 에이전트 이름이면서 ASCII 영숫자, `-`, `_`만 쓰고 128자 이하여야 한다(경로 구분자나 `..`는 받지 않는다). Rust가 만드는 이름(`[a-z0-9-]`)은 모두 들어간다.
  - `PegboardAgent-` 뒤는 소문자만 받는다. 그래서 두 에이전트 이름이 대소문자만 다를 수 없고, 동시에 두 프로필을 만들 때의 경쟁도 닫힌다.
  - 브라우저가 아는 프로필(불러온 것과 프로필 목록)의 디렉터리와 대소문자만 다른 이름도 거부한다. 맥의 기본 파일 시스템에서는 같은 디렉터리이기 때문이다.
  - 디스크에만 있고 목록에 없는 디렉터리는 보지 않는다(UI 스레드에서 파일 시스템을 읽지 않으려고) [미확인 위험]. 프로필은 `ProfileManager::CreateProfileAsync`로 만들고 창은 `Navigate`(`NEW_WINDOW`, `about:blank`)로 연다. 시작 브라우저를 거치지 않으므로 첫 실행 화면이 뜨지 않았다. 새 프로필의 페이지는 `about:blank` 하나다(시험이 단언한다). 이 창을 포함해 도메인이 여는 창과 탭은 모두 뒤에 열린다(`kShowWindowInactive`, 백그라운드 탭). 사람의 창에서 포커스를 가져가지 않는다.
- **그룹 ID**: 브라우저 프로세스 동안 도메인이 1부터 매기는 정수다(`TabGroupId` 대응표). 탭을 만들 때는 그룹이 없어졌는지 먼저 보고, 색 이름도 탭을 만들기 전에 확인한다. 그래서 `failed_tab_creation_leaves_no_orphan`의 경우 탭이 아예 생기지 않는다(확장 판은 만든 뒤 닫는다).
- **이벤트**: 주인 세션만 프로필(`ProfileManagerObserver`, `ProfileObserver`)과 탭 띠를 지켜본다. 탭 띠는 `BrowserTabStripTracker`로 보는데, 에이전트 프로필의 일반 창만 지켜보고(사람의 탭 띠는 아예 보지 않는다) `tabActivated`도 그 창의 탭만 알린다. 그래서 다른 세션으로는 이벤트가 갈 길이 없다. 주인이 된 순간 이미 열려 있던 창들의 "처음 상태" 알림은 보내지 않는다.
- **프로필 내리기** [확인]: 에이전트 프로필의 마지막 창을 닫으면 프로필이 내려가 `profileUnloaded`가 오고, 다시 열면 새 컨텍스트 ID로 `profileLoaded`가 온다(`profile_events_follow_unload_and_reload`, 시험 전체 10초 안).

#### 시험 결과 (두 번째 기기 GUI 세션, `--test-threads=1`)

포크 구성(`PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>`), 마지막 빌드로:

| 시험 | 결과 |
|---|---|
| `e2e_domain` | 11 passed. 검토 뒤 넷을 더했다: 원격 디버깅 포트, 페이지 세션, `exposeDevToolsProtocol` 바인딩, 새 프로필 직후의 탭. `tab_activated_reports_switches`가 가끔 실패하던 것을 고친 뒤(아래) 전체를 12번 이어 돌려 모두 통과했다 |
| `e2e_bridge` | 8 passed |
| `e2e_proxy` | 24 passed |
| `e2e_browser hosted_start_closes_leftover_agent_tabs` | 1 passed |
| `e2e_session` | 15 passed(DCHECK를 끈 빌드. 처음 빌드에서는 팝업 시험 둘이 아래 DCHECK로 실패했다) |

순정 구성 `e2e_bridge`: 8 passed(퇴행 없음, 검토 전 빌드 때).

변형 확인 [확인]. 하나씩 바꿔 빌드하고 새 시험을 돌렸다.
- `IsAvailable`에서 `AllowUnsafeOperations()`를 빼면 `remote_debugging_port_has_no_domain`과 `exposed_protocol_binding_has_no_domain`이 실패했다.
- `kTypeBrowser` 조건을 빼면 `page_sessions_have_no_domain`이 실패했다.
- content 줄을 되돌리면 `exposed_protocol_binding_has_no_domain`이 실패했다.
- `IsTrusted()` 검사와 종류(`GetTypeForMetrics`) 검사는 156에서 중복이라 변형으로 고정되지 않는다. DevTools 화면은 unsafe 조건으로만, 간접적으로 다룬다.

`chrome.debugger`로 본 것(`extension_debugger_cannot_see_domain`, 주인이 생기기 전과 뒤가 같다):

```
{"Pegboard.claim":{"error":"{\"code\":-32601,\"message\":\"'Pegboard.claim' wasn't found\"}"},
 "Pegboard.getProfiles":{"error":"{\"code\":-32601,\"message\":\"'Pegboard.getProfiles' wasn't found\"}"},
 "Target.attachToBrowserTarget":{"error":"{\"code\":-32000,\"message\":\"Not allowed\"}"}}
```

#### 포크 개발 빌드는 DCHECK가 켜져 있었다 (해결: `dcheck_always_on = false`)

`e2e_session`의 팝업 시험 둘에서 브라우저가 `SIGABRT`로 죽었다. 충돌 보고서의 스택은 `content::protocol::PageHandler::SetWebLifecycleState` → `WebContentsImpl::SetPageFrozen`의 `DCHECK_NE(Visibility::VISIBLE, GetVisibility())`다. 세션 관리자의 포커스 흉내(`session.rs`)가 앞에 보이는 팝업 탭에 `Page.setWebLifecycleState {state:"active"}`를 보내면 이 검사가 실패한다. `args.gn`에 `dcheck_always_on`이 없어서, 공식 빌드가 아닌 Chromium 빌드의 기본값(참)을 따른다. 순정 Chrome for Testing은 DCHECK가 꺼져 있어 같은 호출이 그냥 지나간다. 도메인과는 상관없다 [확인: 스택]. 도메인 패치 전 빌드에서도 같았을 것으로 보지만 돌려 보지는 않았다.

- 사람이 쓰는 브라우저가 DCHECK 하나로 죽을 수 있다는 뜻이다. 그래서 `args.gn`에 `dcheck_always_on = false`를 넣었다(Chrome 배포판과 같다). 모든 컴파일 인자가 바뀌어 다시 빌드에 2시간 44분이 걸렸다(위 표). 그 빌드에서 두 팝업 시험이 통과했다.

#### `tab_activated_reports_switches`가 가끔 실패하던 원인 (해결)

`Pegboard.createTab`이 돌려준 탭에 `Target.activateTarget`을 보내면 가끔 `-32602 "No target with given id found"`가 돌아왔다.

- **실측**: 실패 순간 그 탭은 대상 목록에도 그룹에도 없었다. 다른 ID로 남은 것도 아니어서, 에이전트 컨텍스트의 페이지는 창의 첫 탭과 `createGroup`의 탭뿐이었다. 도메인이 오래된 ID를 준 것이 아니다. `createTab` 응답 바로 뒤(5ms)에 탭이 닫혔다.
- **닫은 것**(임시 로그와 스택으로 확인): `TabGroupSyncServiceImpl::NotifyServiceInitialized` → `TabGroupSyncCoordinatorImpl::InitializeTabGroupSync` → `TabGroupSyncDelegateDesktop::ConnectLocalTabGroup` → `TabStripModel::CloseWebContents`.
  - 저장된 탭그룹 서비스는 프로필이 올라온 뒤 잠시 있다가 비동기로 시작한다.
  - 시작할 때 로컬 그룹을 저장된 사본에 잇는데, 사본에 없는 탭은 닫는다.
  - 새 에이전트 프로필에서 서비스가 시작되기 전에 만든 그룹의 탭이 닫혔다. 시작이 그룹을 만든 뒤에 오느냐에 따라 갈려서 가끔이었다.
- **고침**: `openProfileWindow`는 그 프로필의 서비스가 시작된 뒤에 답한다. 기다림은 15초이고, 넘으면 실패로 답한다(처음에는 30초였다. 데몬의 요청 제한 `REQUEST_TIMEOUT`도 30초이고 프로필을 만드는 시간이 그 위에 더해지므로, 데몬이 먼저 포기해 브라우저의 "did not start" 답이 버려졌다. 작업 9에서 15초로 낮췄다). 서비스가 자기 시작 일을 끝내도록 답은 다음 작업으로 미룬다. `createGroup`/`createTab`은 서비스가 아직 시작되지 않은 프로필에는 `-32000`으로 거부한다. 탭을 잃는 대신 실패로 알리는 것이다.
- **시험**: `tabs_made_right_after_a_new_profile_opens_stay`(새 프로필 넷에 그룹과 탭 넷씩)는 고치기 전에 세 번 모두 실패했다(두 번째 프로필이 탭 셋을 잃었다). 고친 뒤에는 `e2e_domain` 전체(11개)를 12번 이어 돌려 모두 통과했고, 포크 구성 `e2e_bridge`도 8 passed였다.
- **남은 것**: 프로필마다 저장된 탭그룹이 쌓인다. 156 코드를 읽은 검토 결과(실측 아님): 데스크톱은 로컬 그룹 ID를 저장하지 않는다(`AreLocalIdsPersisted()`가 데스크톱에서 거짓). 그래서 다음에 프로필을 올릴 때 서비스가 에이전트 탭을 다시 열지도, 닫지도 않는다. 저장된 사본이 에이전트 프로필마다 쌓이기만 하고, 자동 고정되면 화면(저장된 탭그룹 목록)에 보일 수 있다. 실제 확인은 F11의 남은 상태 정리와 함께 3b에서 한다.
- **3b 메모**: 세션 관리자(`session.rs`의 `runtime`)는 `runtimes` 뮤텍스를 쥔 채 `open_profile_window`를 기다린다. 이 기다림은 위의 서비스 시작 대기(최대 15초)까지 길어질 수 있고, 그동안 다른 프로필의 세션 만들기도 막힌다.

#### 그 밖에 본 것

- 포크에서 컨텍스트 없이 보낸 `Target.createTarget`은 마지막으로 쓴 프로필에 탭을 연다. 에이전트 창을 연 뒤라면 에이전트 프로필이다. 크롬의 `Target.createTarget`이 `browserContextId`로 아는 컨텍스트는 "마지막으로 쓴 프로필"과 DevTools가 만든 시크릿 컨텍스트뿐이다(`DevToolsBrowserContextManager::GetProfileById`). 그래서 사람 프로필을 고르려고 그 컨텍스트를 줘도 늘 되지는 않는다. 시험은 에이전트 창을 열기 전에 사람 탭을 만든다.
- `openProfileWindow`로 만든 에이전트 프로필은 보통 프로필처럼 프로필 목록(`ProfileAttributesStorage`)에 들어간다. 프로필 메뉴에 보이고, 프로필이 여럿이면 다음 시작 때 프로필 선택 화면이 뜰 수 있다 [미확인]. 순정 모드(`--profile-directory`)도 같다. 숨기는 것은 3b.

### 3a 작업 9. 브라우저가 `pegboardd`를 띄우고 DevTools 파이프를 넘긴다 (2026-11-24)

`//pegboard/bootstrap`(`DaemonLauncher`)과 업스트림 연결 패치 둘(`devtools-pipe-fds.patch`, `pegboard-bootstrap.patch`)을 더했다. 빌드는 작업 기기, 시험은 두 번째 기기의 GUI 세션에서 했다.

| 항목 | 값 |
|---|---|
| 첫 빌드(`devtools_agent_host.h` 수정 + 새 소스) | `build.sh` 2분 42초 |
| 리베이스(파일 시각만 바뀜) 뒤 증분 | 2분 48초 |
| `//pegboard/bootstrap`만 고친 증분 | 31~32초(네 번) |
| 패치 예산(`budget.sh`, 전체) | 업스트림 파일 13개, 추가 63줄, 삭제 12줄, 합계 75줄 |
| `devtools-pipe-fds.patch` | 파일 2개, +15 −0, 15줄: `content/public/browser/devtools_agent_host.h` +6, `content/browser/devtools/devtools_agent_host_impl.cc` +9 |
| `pegboard-bootstrap.patch` | 파일 2개, +6 −1, 7줄: `chrome/browser/chrome_browser_main.cc` +2, `chrome/browser/BUILD.gn` +4 −1 |
| `branding.patch`, `pegboard-cdp-domain.patch` | 작업 8과 같다(16줄, 37줄) |
| `//pegboard/bootstrap` | 471줄(`daemon_launcher.{h,cc}`, `BUILD.gn`) |

- **A6 확인** [확인]: 0단계 소스 읽기의 예상("업스트림 파일 2개에 십여 줄")대로 파일 2개, 15줄이다. 새 공개 함수 `DevToolsAgentHost::StartRemoteDebuggingPipeHandlerWithFds(read_fd, write_fd, on_disconnect)` 하나이고, 기존 파이프 핸들러를 주어진 fd로 만든다. 기존 `--remote-debugging-pipe`(fd 3, 4)는 그대로다.
- **파이프 다시 시작(설계 5절 위험 3)** [확인]: 된다. 핸들러는 프로세스에 하나인 정적 자리(`SetDevToolsPipeHandler`)에 들어가고, 멈추면(`StopRemoteDebuggingPipeHandler`) 지워지며, 다시 시작하면 새 브라우저 타깃 클라이언트가 붙는다. 남는 상태는 없었다: 데몬을 죽인 뒤 새 데몬이 `Pegboard.claim`부터 다시 해서 세션을 만들었다(`a_killed_daemon_is_restarted_and_cleans_up`). F8을 낮출 필요가 없다.
- **업스트림 핸들러는 fd를 닫지 않는다.** 멈출 때 `shutdown(SHUT_RDWR)`만 부르는데, 이것은 소켓에만 듣고 파이프에는 아무 일도 하지 않는다(실패를 무시한다). 읽는 스레드는 상대가 쓰는 끝을 닫을 때까지 `read`에 머문다. 그래서 fd는 부트스트랩이 쥐고 있다가, 핸들러를 멈춘 뒤 `/dev/null`을 `dup2`로 그 번호에 덮어 파이프 끝을 닫고(데몬은 EOF를 본다), 번호는 10초 뒤에 닫는다. 바로 닫으면 핸들러 스레드에 남은 쓰기가 다른 파일에 재사용된 번호로 갈 수 있기 때문이다. 패치에서 핸들러가 fd를 닫게 고치는 것보다 업스트림 줄이 적다.
- **연결 지점**: `ChromeBrowserMainExtraParts`의 하나로 맥의 메인 파츠에 더한다(`chrome_browser_main.cc`의 `AddParts` 한 줄). `PostBrowserStart`에서 데몬을 띄운다(프로필 관리자가 준비되어 있다). 이미 실행 중인 브라우저에 요청만 넘기고 끝나는 프로세스는 이 단계에 오지 않는다. `PostMainMessageLoopRun`에서 종료를 처리한다(프로필이 아직 살아 있어 DevTools 세션을 정리할 수 있다).
- **건너뛰는 조건**: `--remote-debugging-pipe`(F13, 부모가 파이프를 가졌다), `--pegboard-no-daemon`, 번들에 `Contents/Helpers/pegboard`가 없다(경고 한 줄).
- **데몬 실행**: `Contents/Helpers/pegboard daemon --cdp-pipe`, 자식 fd 3(데몬이 읽음)·4(데몬이 씀). 두 파이프의 네 끝은 만든 직후 close-on-exec 사본(번호 10 이상, `posix_spawn`이 3, 4로 차례로 옮기다 서로 덮지 않게)으로 바꾼다. `base::CreatePipe`는 플래그 없이 만들므로 그 사이 아주 짧게 플래그 없는 때가 있다. 그 순간 다른 스레드가 `fork()`하면 따라갈 수 있다(`base::LaunchProcess`의 자식은 아니다). 자식 쪽 끝은 실행 직후 브라우저에서 닫는다. 맥의 `base::LaunchProcess`는 `POSIX_SPAWN_CLOEXEC_DEFAULT`라 옮기지 않은 fd는 어차피 넘어가지 않는다. 데몬은 자기 프로세스 그룹에 둔다(터미널의 Ctrl-C가 데몬에 가지 않는다). 표준 입력은 `/dev/null`이다. 환경은 브라우저 것을 물려받되 둘을 바꾼다. `PEGBOARD_AGENT_BROWSER`를 번들의 `Contents/Helpers/agent-browser`로 두고, 브라우저 자신의 환경에 `PEGBOARD_TEST_HOOKS`가 없으면 `PEGBOARD_TEST_*` 변수를 모두 지운다. 데몬도 시험 변수를 `PEGBOARD_TEST_HOOKS`가 있을 때만 읽으므로 결과는 같다. 다만 데몬의 자식(agent-browser)에게도 넘어가지 않게 한 겹 더 막은 것이다. 시험은 앱을 `PEGBOARD_TEST_HOOKS=1`로 켜서 시험 변수를 데몬까지 보낸다. 데몬이 `daemon.log`를 직접 연다(작업 6).
- **데몬 끝 감지**: 두 길이 있다. 파이프 EOF(핸들러의 `on_disconnect`)와 프로세스 종료(스레드 풀에서 `WaitForExit`, 종료 코드를 가져온다). 다시 띄우기는 종료 코드를 안 뒤에만 한다. 파이프는 닫았는데 5초 안에 끝나지 않는 데몬에는 `SIGTERM`을, 그 뒤 3초 안에도 끝나지 않으면 `SIGKILL`을 보낸다(다시 띄우기가 영영 멈추지 않게).
- **F8**: 종료 코드 4면 다시 띄우지 않는다. 그 밖에는 1초 뒤 다시 띄우되, 최근 1분 안의 다시 띄우기가 이미 3번이면 포기하고 브라우저는 데몬 없이 계속 간다(로그 한 줄). 포기는 그 브라우저 프로세스가 끝날 때까지다.
- **종료**: 파이프를 닫고(데몬은 EOF를 받고 세션을 정리한 뒤 끝난다) 5초까지 50ms 간격으로 데몬이 끝났는지 본 뒤, 남아 있으면 `SIGTERM`, 다시 3초 뒤에도 남아 있으면 `SIGKILL`. 이때는 메인 루프가 끝난 뒤라 기다림은 UI 스레드의 짧은 `Sleep` 반복이다. 브라우저가 `SIGTERM`을 받으면 크롬은 `chrome::SessionEnding`으로 이 단계 없이 바로 끝나는데, 그때도 프로세스가 끝나며 파이프가 닫혀 데몬은 EOF로 끝난다.
- **검토 중 찾은 버그(고침)**: 프로세스 종료가 파이프 EOF보다 먼저 보고되면, 늦게 온 EOF 처리가 5초 `SIGTERM` 타이머를 걸었고 그 타이머가 그사이 새로 띄운 데몬을 죽였다(다시 띄운 데몬이 5초 뒤 죽고 재시작 횟수를 쓴다). `kMaxRestarts`를 4로 바꾼 변형 빌드에서 다섯 번째 데몬이 곧 사라지는 것으로 드러났다. 타이머와 EOF 처리를 그 실행 번호에 묶고, 프로세스가 이미 끝난 뒤의 EOF는 무시한다. 두 보고의 순서는 경합이라 시험으로 늘 재현되지는 않는다. `a_killed_daemon_is_restarted_and_cleans_up`에 "다시 띄운 데몬이 8초 뒤에도 그대로"를 넣었지만, 고치기 전 빌드에서 이 시험은 한 번 통과했다.
- **agent-browser 찾기**: 데몬은 `$PEGBOARD_AGENT_BROWSER`, 그다음 `vendor/agent-browser/agent-browser`를 실행 파일 옆과 빌드한 저장소에서 찾는다. 번들의 `Contents/Helpers/agent-browser`는 이 어디에도 없다(빌드한 기기의 저장소 경로는 다른 기기에 없다). 그래서 부트스트랩이 데몬 환경에 `PEGBOARD_AGENT_BROWSER`를 넣는다. 처음에는 `runner.rs`가 실행 파일 바로 옆의 `agent-browser`도 찾게 했는데 되돌렸다(검토에서 나옴). 그 자리가 고정한 vendor 0.42.0보다 먼저라, 순정 모드에서 `/usr/local/bin`의 `pegboard` 옆에 전역 설치된 다른 판 agent-browser를 고를 수 있었다(F4). 같은 이유로 CLI로 직접 띄운 순정 구성 데몬(`a_held_lock_is_not_retried`의 기존 데몬)은 번들의 agent-browser를 모르므로, 시험이 그 데몬에 `PEGBOARD_AGENT_BROWSER`를 준다.

#### 시험 결과 (두 번째 기기 GUI 세션, `--test-threads=1`)

`PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_APP=<package-dev.sh로 만든 Pegboard.app> cargo test -p pegboard-core --test e2e_bootstrap -- --ignored --test-threads=1`. 시험은 앱을 `open -n -a <앱> --env PEGBOARD_HOME=… --args --user-data-dir=<임시> --use-mock-keychain …`로 켜고, 앱 안의 `Contents/Helpers/pegboard`로 데몬에 말한다.

```
test a_daemon_that_hangs_up_is_replaced ... ok
test a_held_lock_is_not_retried ... ok
test a_killed_daemon_is_restarted_and_cleans_up ... ok
test app_start_spawns_the_daemon ... ok
test daemon_exits_when_the_browser_quits ... ok
test no_tcp_listener ... ok
test quit_sigterms_a_daemon_that_stays ... ok
test restarts_stop_after_three_in_a_minute ... ok
test starts_without_any_window ... ok
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 43.22s
```

검토 반영 뒤 마지막 빌드로 두 번 이어 돌려 두 번 다 9개가 통과했다(43.22초, 43.04초).

- `no_tcp_listener`는 브라우저 메인 프로세스와 그 아래 모든 도우미를 `lsof -iTCP -sTCP:LISTEN`으로 본다. 데몬과 그 아래는 뺀다: 세션 프록시가 agent-browser를 위해 루프백에서 듣는 것은 순정 모드와 같다.
- `daemon_exits_when_the_browser_quits`는 브라우저에 `SIGINT`를 보낸다(크롬의 점잖은 종료, Cmd-Q와 같은 `AttemptExit` 길). 데몬이 끝나고 세션 녹화의 `endedAt`이 채워진다.
- `a_killed_daemon_is_restarted_and_cleans_up`는 탭이 살아 있는지를 그 탭의 페이지가 시험 서버에 300ms마다 보내는 요청으로 본다(포크 모드에는 시험이 붙을 DevTools가 없다). 데몬을 `SIGKILL`하면 새 데몬이 에이전트 탭을 닫고(요청이 멈춘다), 사람 탭(앱을 켤 때 연 URL)의 요청은 이어진다. 이전 세션의 녹화는 마감되고 세션 목록은 비어 있다.
- `a_held_lock_is_not_retried`의 "다른 데몬"은 같은 홈의 순정 구성 데몬(`kind = "stock"`, 시험 구성으로 포크를 `--pegboard-no-daemon`으로 띄운다)이다. 앱의 데몬은 `daemon.log`에 "another daemon holds"를 한 번만 남기고, 기존 데몬은 같은 pid로 계속 답한다.

변형 확인 [확인]. 하나씩 바꿔 빌드하고 해당 시험을 돌렸다.
- 종료 코드 4 검사를 빼면 `a_held_lock_is_not_retried`가 실패했다(거부 줄이 여러 번).
- `kMaxRestarts`를 4로 하면 `restarts_stop_after_three_in_a_minute`가 "a fifth daemon started"로 실패했다(위 버그를 고친 뒤. 고치기 전에는 다섯 번째 데몬이 그 버그로 죽어 이 시험이 통과했다).
- `kQuitWait`를 30초로 하면 `quit_sigterms_a_daemon_that_stays`와 `a_daemon_that_hangs_up_is_replaced`가 둘 다 "15초 뒤에도 남아 있다"로 실패했다.
- 5초 뒤 `SIGTERM`은 시험 훅 두 개로 다룬다. `PEGBOARD_TEST_IGNORE_PIPE_EOF=1`을 주면 포크가 띄운 데몬이 파이프가 끝나도 남는다. `PEGBOARD_TEST_PIPE_CLOSE_ON_USR1=1`을 주면 데몬이 `SIGUSR1`을 받고 자기가 쓰는 끝(fd 4)만 닫는다(그 번호는 `/dev/null`이 잇는다). 둘 다 `PEGBOARD_TEST_HOOKS`가 있을 때만 듣는다.
  - `quit_sigterms_a_daemon_that_stays`: 브라우저를 끄면 데몬이 4.5~8초 사이에 사라지고, `daemon.log`에 `SIGTERM; stopping`이 남는다.
  - `a_daemon_that_hangs_up_is_replaced`: 데몬이 끊고 남으면 4.5~8초 사이에 `SIGTERM`으로 사라지고 새 데몬이 뜬다.
  - 3초 뒤 `SIGKILL`(`SIGTERM`도 견디는 데몬)은 시험이 다루지 않는다.

#### 남은 것

- **키체인** [미확인]: 시험은 언제나 `--use-mock-keychain`을 준다. 제품 실행(Dock, `open`)에는 이 플래그가 없으므로 `Pegboard Safe Storage` 확인 창이 사람 없는 화면에서 모든 HTTP 요청을 막는 문제가 그대로 있다. 데몬은 떠 있지만 세션의 첫 탐색이 멈춘다. `package-dev.sh`의 임시 서명을 다시 하면 이 확인이 다시 뜨는지는 보지 않았다. 첫 실행 안내나 데몬의 "요청이 멈췄다" 알림은 3b/3c에서 다룬다(계획 작업 9·10의 열린 항목).
- 사람이 `--remote-debugging-port`를 직접 주면 크롬의 `RemoteDebuggingServer`가 TCP로 듣는다(그 포트에는 `Pegboard` 도메인이 없다, 작업 8). 기본 사용자 데이터 디렉터리에서는 크롬 자체가 이 플래그를 거부한다. 부트스트랩은 이 플래그를 막지 않는다.
- 포기(1분에 4번째)는 브라우저가 끝날 때까지 이어진다. 사람에게 알리는 화면은 없다(로그 한 줄). 3b에서 본다.
- 데몬이 오래 살며 가끔 죽는 경우 파이프 fd는 다시 띄울 때마다 새로 만들고, 앞의 것은 10초 뒤 닫으므로 쌓이지 않는다.
- **죽은 데몬의 agent-browser** [확인]: agent-browser는 스스로 데몬이 되어 pegboard 데몬과 떨어진다. 관찰값은 데몬 `pgid`=자기 pid, agent-browser `pgid`=자기 pid, `ppid`=1이었다(`sess`는 맥에서 둘 다 0). 그래서 pegboard 데몬을 `SIGKILL`하면 그 세션의 agent-browser가 남는다.
  - 새 데몬은 시작할 때 이것을 이미 끝낸다. 순정·포크 공통으로 `Runner::cleanup_leftovers`(`service.rs`의 `Daemon::start`)가 이 홈의 `sessions/<id>`마다 `peg-<id>.pid`를 읽고, 그 프로세스가 우리 agent-browser 실행 파일이면 `SIGKILL`한다.
  - `a_killed_daemon_is_restarted_and_cleans_up`이 이제 "죽인 데몬의 agent-browser가 새 데몬 뒤에 사라진다"를 단언한다. 소켓 디렉터리는 사용자의 모든 홈이 함께 쓰므로 이 홈의 세션 디렉터리가 있는 것만 건드린다.
  - 처음 시험 돌리기에서 남은 것들은 시험 정리(마지막 데몬을 `SIGKILL`, 그 뒤 새 데몬이 없음)에서 생긴 것이었다. 시험의 정리가 이 홈 세션의 agent-browser를 함께 끝내게 고쳤고, 두 번 돌린 뒤 남은 프로세스가 없었다.
- 1분 창 자체(1분이 지나면 다시 세 번 띄울 수 있다)는 시험이 고정하지 않는다. 시험은 1분 안의 네 번째만 본다.
- `TerminateIfRunning`은 기다리는 스레드가 아직 거두지 않았는지 확인한 뒤 `kill`한다. 그 사이에 데몬이 끝나고 pid가 다른 프로세스에 다시 쓰일 틈은 무시할 만하다.
- 핸들러를 바깥에서 멈추면(다른 코드가 `StopRemoteDebuggingPipeHandler`를 부르면) 부트스트랩이 fd를 쥐고 있어서 데몬은 EOF를 받지 못하고 남는다. 지금은 종료 중의 `RemoteDebuggingServer` 소멸자만 부르고, 그 서버는 `--remote-debugging-port`/`--remote-debugging-pipe`를 줄 때만 생긴다.

### 3a 작업 10. 포크 모드 전체 확인, 측정, 정리 (2026-11-24)

포크 구성과 순정 구성의 실제 브라우저 시험 전체를 두 번째 기기의 GUI 세션에서 `--test-threads=1`로 돌렸다. 포크 구성은 `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<앱> PEGBOARD_TEST_APP=<앱>`, 앱은 작업 9의 마지막 Chromium 빌드에 이 커밋 시점의 `pegboard`를 `package-dev.sh`로 넣은 것이다.

#### 시험 결과 (마지막 전체 실행, 18:36~)

| 시험 묶음 | 포크 구성 | 순정 구성 |
|---|---|---|
| `pegboard-core` `e2e_actionlog` | 17 passed | 17 passed |
| `e2e_bootstrap` | 9 passed | 건너뜀(포크 전용, 9개가 바로 끝난다) |
| `e2e_bridge` | 8 passed | 8 passed |
| `e2e_browser` | 6 passed | 6 passed |
| `e2e_clipboard` | 16 passed, 3 failed (아래) | 19 passed |
| `e2e_domain` | 11 passed | 건너뜀(포크 전용) |
| `e2e_isolated_world` | 1 passed | 1 passed |
| `e2e_link` | 10 passed | 10 passed |
| `e2e_policy` | 17 passed | 17 passed |
| `e2e_proxy` | 24 passed | 24 passed |
| `e2e_replay` | 4 passed | 4 passed |
| `e2e_runner` | 17 passed | 17 passed |
| `e2e_session` | 15 passed | 15 passed |
| `pegboard-cli` 전체(`--skip diag_`) | 하네스가 포크를 지원하지 않는다(아래) | 마지막 실행은 `e2e_cli` 15 passed까지 확인하고 기기 연결이 끊겼다. 그 전 실행들: `e2e_cli` 15, `e2e_isolation` 16(동의 창을 닫은 뒤 `unattributed_download_is_deleted` 단독 통과), `e2e_mcp` 22, `e2e_mcp_isolation` 17(`mcp_agent_cannot_write_the_clipboard`는 클립보드에 서식 있는 내용이 남아 거부, 단독 통과), `e2e_policy` 29, `e2e_recording` 37 passed |

- **녹화가 명령에 더하는 시간, 포크·파이프 위** (`recording_overhead_meets_the_targets`, 배포용 빌드, 20쌍): 명령별 중앙값 27~48ms(가장 큰 것 `fill`, `type` 48ms), 가장 큰 단일 값 75ms. 기준(중앙값 60ms 이하, 최대 1초) 안이다. 같은 날 순정 구성은 28~49ms, 최대 74ms로 차이가 없다. 디버그 빌드 포크는 24~44ms. 물리 연결 하나에 모든 가상 연결을 실어도(설계 5절 위험 4) 지연이 늘지 않았다.

| 명령 | 포크 추가 중앙값 | 순정 추가 중앙값 |
|---|---|---|
| open | 44 | 46 |
| snapshot -i | 28 | 28 |
| click | 36 | 45 |
| fill | 48 | 44 |
| type | 48 | 49 |
| press Enter | 32 | 28 |
| get url | 31 | 29 |
| get text | 32 | 28 |
| eval | 32 | 33 |
| scroll down 200 | 34 | 34 |
| wait 100 | 28 | 30 |
| screenshot | 40 | 41 |
| tab new | 46 | 45 |
| tab list | 27 | 30 |

#### 찾은 것과 한 일

- **`e2e_link`의 두 시험이 포크에서 늘 실패했다(고침, d76ab9d).** `the_daemon_opens_one_browser_connection`과 `an_oversized_eval_does_not_cut_other_sessions`가 연결 수를 세려고 DevTools TCP 포트(`DevToolsActivePort`)를 읽어, 포트가 없는 포크에서 단언에 닿기 전에 끝났다. 포트가 없으면 파이프 하나를 연결로 세고, 브라우저가 TCP로 듣는 포트가 있으면 더하게 했다. 두 구성 모두 10 passed. 두 번째 시험의 본뜻(한 가상 연결의 너무 큰 응답이 그 연결만 끝내고 물리 연결은 산다)이 파이프 위에서도 맞다.
- **"알려진 실패" 둘은 시험 기기의 응답 없는 동의 창 때문이었다(고침, d9507fc).** `e2e_policy`의 `frontmost()`가 `osascript`로 System Events에 앞 앱을 물었다. GUI 세션의 터미널에서는 이것이 자동화 동의 창을 띄우고(`UserNotificationCenter`), 아무도 답하지 않으니 창이 앞에 남는다. 그 뒤로 브라우저가 프로필을 기본 컨텍스트로 만들지 못해(`the profile did not become the default context`) 클립보드와 정책 시험 대부분이 실패했다. 3a 전 기준선(716d1d6)부터 실패로 알던 `pegboard-cli` `e2e_policy::second_session_cannot_widen_a_pinned_profile`과 `e2e_isolation::unattributed_download_is_deleted`도 같은 원인이었다: 동의 창을 닫자 둘 다 통과했고, `pegboard-cli` `e2e_policy` 전체가 29 passed였다. `frontmost()`를 동의가 필요 없는 `lsappinfo`로 바꿨다. 그 뒤 전체 실행에서 동의 창은 다시 뜨지 않았다.
- **포크에서만 실패하는 것 하나: `allow_clipboard_opens_it`의 `Meta+v` 붙여넣기** [확인: 다섯 번 모두 포크만 실패, 순정은 통과]. 클립보드를 허용한 세션에서 `Meta+v`(`commands: ["paste"]`)가 텍스트 칸에 아무것도 붙이지 않았다. 처음에는 Cmd 조합이 창의 활성 탭으로 가는 격리 문제로 의심했으나 아니었다. 원인은 Chromium 156의 맥 클립보드 버그였고, 157의 수정을 패치로 들여와 고쳤다(아래 "3a 작업 10 후속").
- **포크에서만 실패하는 것 둘: 새 탭의 첫 탐색이 탐색 기록에 `navigated` 줄 없이 남는다** (`pegboard-cli` `e2e_recording::navigation_log_follows_tabs_and_popups`) [확인: 세 번 모두 포크만]. 확장 판은 탭을 `about:blank`로 만든 뒤 주소로 보내지만(`sw.js`), 도메인 판 `Pegboard.createTab`은 주소로 바로 연다. 녹화기가 붙을 때는 첫 페이지가 이미 들어와 있어 `created` 줄이 그 주소를 갖고 `navigated` 줄은 없다. 화면 기록은 영향이 없다: 녹화기는 붙을 때 `Page.getFrameTree`로 지금 문서를 보고, 화면을 끄는 도메인 판정도 그 값으로 한다(2b의 늦게 붙는 경우 처리). 다만 첫 페이지가 다시 보내기를 거쳤으면 중간 주소가 기록에 없다. 시험을 고칠지, 도메인 판도 `about:blank` 뒤 탐색으로 맞출지는 정하지 않았다(열린 항목).
- **`pegboard-cli` 시험 하네스는 포크 구성을 지원하지 않는다.** 사람 쪽 조작(`Human::attach`, `Person::connect`, `activate`, `own_ports`)이 순정 Chrome의 디버깅 포트(`chrome/DevToolsActivePort`)로 브라우저에 직접 붙는다. 포크 구성으로 돌리면 그 시험들(첫 실행에서 35개)이 `DevToolsActivePort`가 없다고 실패하고, 포트가 필요 없는 시험은 통과한다(`e2e_cli` 14, `e2e_mcp` 21, `e2e_mcp_isolation` 9, `e2e_policy` 27, `e2e_recording` 28 passed). 위의 `navigation_log_follows_tabs_and_popups` 말고는 포트 없이 도는 시험 중 포크에서만 실패하는 것이 없다. 포크용 사람 쪽 통로(예: 시험 전용 두 번째 파이프 연결)는 3b 이후.
- **시험이 agent-browser 데몬을 남긴다** (두 구성 모두). agent-browser는 스스로 데몬이 되어(`ppid` 1) 세션이 끝나도 일부가 남는다. `pegboard-core` 전체 실행 한 번에 포크 18개, 순정 19개가 남았다(`e2e_clipboard`만 따로 돌리면 3개, `e2e_policy`는 1~4개). 3a 전에도 같았을 것으로 보지만 기준선에서 세지 않았다. 매 실행 뒤 시험이 띄운 것만 지웠다.
- **시험 기기의 원격 데스크톱이 시스템 클립보드를 바꾼다.** 마지막 포크 실행의 `e2e_clipboard`에서 `zz_the_clipboard_is_as_it_was_before_the_run`이 "앞 시험의 복원 뒤 클립보드가 바뀌었다"(`"35330"`, 시험 표식이 아닌 값)로 실패했고, 같은 실행의 `new_tabs_popups_and_frames_are_covered`가 "거부된 세션의 새 탭이 클립보드를 바꿨다"로 실패했다. 그때 기기에는 원격 데스크톱(RustDesk) 연결이 열려 있었고 이것은 클립보드를 동기화한다. 이 시험은 "클립보드가 표식과 다른가"로 판정하므로 밖에서 쓴 값도 실패로 센다.
  `new_tabs_popups_and_frames_are_covered`는 첫 포크 전체 실행에서는 통과했다. 원격 연결이 없는 상태로 단독으로 다시 돌려 확인하는 것이 남았다(작업 기기와 두 번째 기기의 SSH 연결이 호스트 키 변경 경고로 막혀 더 돌리지 못했다).
- 포크 구성의 녹화기는 `Page.stopScreencast` 뒤에 프레임이 하나 더 와도 견딘다(작업 7의 후속) [확인: 코드]. 멈춤(`test.setScreen`, 상한)은 `paused`/`streaming`을 먼저 바꾸고 그 뒤 프레임은 버린다(`screencastFrame`의 "a frame still on its way after the stream stopped"). 세션 끝은 탭을 표에서 먼저 빼므로 늦은 프레임은 주인이 없어 버려진다. 이 경우를 고정하는 시험은 없다.
- 포크를 띄우는 모든 곳(`BrowserConfig::ForkLaunched`, `e2e_link`, `e2e_domain`, `e2e_browser`, `e2e_bootstrap`)이 `--use-mock-keychain`을 준다 [확인: 코드]. 제품 실행 경로에는 없다. 키체인 확인 창이 HTTP를 막는 문제는 제품에서 아직 다루지 않았다(설계 9절 열린 항목).

#### 측정 정리 (빌드는 작업 기기: Apple M5 Pro 15코어, 48GB, 동시 작업 8개)

| 항목 | 값 | 출처 |
|---|---|---|
| 빈 상태 빌드(패치 없음, `156.0.8078.109`) | 2시간 23분(앞 시도가 기기 멈춤으로 끊긴 뒤 이어서 잼. 빈 상태부터는 2시간 반~3시간으로 본다) | 작업 7 |
| 모든 컴파일 인자가 바뀐 다시 빌드(`dcheck_always_on = false`, 55,323단계) | 2시간 44분 | 작업 8 |
| 한 줄 증분(리소스·설정) | 42초~1분 58초 (0단계: 89초) | 작업 7 |
| 헤더 수정 증분 | 36초(`chrome_devtools_session.h`, `pegboard_handler.h`) ~ 2분 42초(`content/public/browser/devtools_agent_host.h`와 새 소스) | 작업 8, 9 |
| `//pegboard`만 고친 증분 | 31~32초(`bootstrap`), 37초(`devtools` `.cc`) | 작업 8, 9 |
| 디스크(2026-11-24) | `out/Pegboard` 9.4GB(앱 539MB), 소스 트리 전체 72GB(`.git` 1.8GB, 산출물 포함) | `du -sh` |
| 패치 예산 합계(`budget.sh`) | 업스트림 파일 13개, +63 −12, 75줄 | 아래 |
| 새 소스(`//pegboard`) | 약 1,730줄: `devtools` 1,251(핸들러 1,098, `.pdl` 116), `bootstrap` 471 | `wc -l` |

패치별 업스트림 줄 수(3a 기준선, 태그 대비):

| 패치 | 파일 | 추가 | 삭제 | 합계 |
|---|---|---|---|---|
| `branding.patch` | 4 (`chrome/BUILD.gn`, `chromium_strings.grd`, `BRANDING`, `chrome_paths_mac.mm`) | 8 | 8 | 16 |
| `pegboard-cdp-domain.patch` | 5 (`chrome/browser/devtools/BUILD.gn`, `chrome_devtools_session.{h,cc}`, `inspector_protocol_config.json`, `content/.../target_handler.cc`) | 34 | 3 | 37 |
| `devtools-pipe-fds.patch` | 2 (`devtools_agent_host.h`, `devtools_agent_host_impl.cc`) | 15 | 0 | 15 |
| `pegboard-bootstrap.patch` | 2 (`chrome/browser/BUILD.gn`, `chrome_browser_main.cc`) | 6 | 1 | 7 |
| 합계 | 13 | 63 | 12 | 75 |

- 0단계 A6의 예상(파이프 패치 "파일 2개, 십여 줄")과 설계의 예상(부트스트랩 "중간")에 비해 업스트림 쪽은 작다. 무게는 `//pegboard/` 새 파일에 있다.
- 디스크는 작업 7에 적은 11GB(소스와 합쳐 74GB)보다 작게 나왔다. 왜 다른지는 보지 않았다.

### 3a 작업 10 후속. 포크에서만 실패하던 `Meta+v` 붙여넣기 (2026-11-25)

`allow_clipboard_opens_it`의 `Meta+v` 실패 원인을 두 번째 기기의 GUI 세션에서 실측했다. 임시 진단 시험(세션 둘, 같은 에이전트 프로필)으로, 키를 보낸 탭과 다른 모든 페이지 타깃(다른 세션의 탭, 사람의 탭, 창의 빈 탭)에 `keydown`/`copy`/`cut`/`paste`/`beforeinput`/`input` 기록기를 심었다.

**세션 사이 누출: 없다** [확인: 포크, 순정]. 한 세션이 보낸 `Meta+v`, `Control+v`, `Meta+c`, `Control+c`, `Meta+x`는 그 세션의 탭에서만 이벤트를 냈다. 다른 세션의 탭(포커스된 텍스트 칸과 선택을 둔 상태), 사람의 탭, 창의 다른 탭에는 이벤트가 하나도 없었다. 다른 세션의 텍스트 칸도 그대로였고, `Meta+c`는 보낸 탭의 선택을 복사했다. 이것을 `clipboard_keys_reach_only_their_own_tab`으로 고정했다. 수정 전 포크 앱과 순정 모두 통과한다.

- **"활성 탭으로 간다" 가설이 틀린 이유** [확인: 코드]: `Input.dispatchKeyEvent`는 `nativeVirtualKeyCode`가 없으면 `skip_if_unhandled`를 켠다(`input_handler.cc`). 그런 키는 `PreHandleKeyboardEvent`(브라우저 단축키, 메뉴)를 거치지 않고 대상 타깃의 위젯으로만 간다(`RenderWidgetHostImpl::ForwardKeyboardEventWithCommands`). 붙여넣기는 그 렌더러가 `commands`를 실행해서 한다. 실제 키보드의 Cmd 조합과는 길이 다르다. 진단에서 포크의 에이전트 탭은 `visibilityState`가 `visible`, `hasFocus()`가 참이었다.
- **`Meta`와 상관없다** [확인]: 실패는 "페이지가 클립보드에 쓴 뒤의 첫 붙여넣기"였다. 시험에서는 쓰기 단계 다음의 첫 붙여넣기가 `Meta+v`라 그것만 실패했다. 순서를 바꾸면 `Control+v`가 같은 모양으로 실패하고 `Meta+v`는 통과했다. 쓰기 단계를 빼면 통과했고, 쓰기 단계 아무 하나(`writeText`, `execCommand('copy')`, `Meta+c`)만 넣어도 실패했다. `readText` 확인 창은 상관없다(빼도 실패).
- **무엇이 실패했나** [확인]: 실패한 붙여넣기에서도 `paste` 이벤트는 왔고 그 `clipboardData`에는 표식이 있었다. 그런데 이어지는 `beforeinput`(`insertFromPaste`)의 `data`가 `null`이었고 `input`은 없었다. Blink의 `ClipboardCommands::Paste`는 시작할 때 클립보드 순서 번호를 받아 두고, `beforeinput` 데이터를 만들 때와 넣기 직전에 다시 물어 다르면 조용히 그만둔다. 그동안 시스템 클립보드의 `changeCount`는 바뀌지 않았다(10ms 간격으로 지켜봄).
- **원인** [확인: 157의 수정과 같은 자리, 들여온 뒤 통과]: Chromium 156의 `ClipboardMac::ClipboardChanged()`는 비동기로 오는 페이스트보드 변경 알림을 받으면, 같은 `changeCount`에 대해 `GetSequenceNumber()`가 이미 토큰을 만들었어도 새 토큰을 만든다. 붙여넣기 도중에 알림이 오면 순서 번호가 바뀐 것처럼 보여 Blink가 붙여넣기를 버린다. 157은 이 경우 토큰을 다시 만들지 않는다(crbug.com/568453825, `ui/base/clipboard/clipboard_mac.{h,mm}`). 순정 구성의 Chrome for Testing은 `157.0.8103.78`이라 통과했다. 페이지가 쓴 뒤 어떤 관찰자가 알림 구독을 켜는지는 보지 않았다 [미확인]. 페이지가 `clipboardchange`를 들을 때는 알림이 표식을 쓴 뒤 18ms 안에 와서 경쟁이 생기지 않았다.
- **수정**: 157의 두 파일 변경을 그대로 들여온 `clipboard-mac-seqno.patch`(업스트림 파일 2개, +33 −12)를 더했다. 156용 임시 패치이고, 157 이상으로 올리면 지운다. 증분 빌드 34초. 데몬의 초점 흉내나 도메인의 탭 활성화와는 상관없으므로 거기는 바꾸지 않았다(사람의 창에서 초점을 가져가지 않는다는 조건도 그대로다).
- 패치 예산은 업스트림 파일 15개, +96 −24, 120줄이 되었다(3a 끝 기준선 75줄 + 이 패치 45줄).

시험 결과 (두 번째 기기 GUI 세션, `--test-threads=1`, 원격 데스크톱은 서비스만 떠 있고 연결 없음):

| 시험 | 결과 |
|---|---|
| 수정 전 포크: `allow_clipboard_opens_it`, `clipboard_keys_reach_only_their_own_tab` | 1 passed, 1 failed (`allow_clipboard_opens_it`의 `Meta+v`, 재현) |
| 순정: `clipboard_keys_reach_only_their_own_tab` | 1 passed |
| 수정 후 포크: `e2e_session` | 15 passed |
| 수정 후 포크: `e2e_domain` | 11 passed |
| 수정 후 포크·순정: `e2e_clipboard` 전체 | 첫 실행은 도중에 기기 화면이 잠겨(`CGSSessionScreenIsLocked`, 앞 앱 `loginwindow`) 두 구성 모두 같은 11개가 `the profile did not become the default context`로 실패했다. 화면을 푼 뒤 다시 돌려 **포크 20 passed, 순정 20 passed** (2026-11-25) |

## 3b단계 측정

### 3b 작업 6. 제품 이름 문자열(생성 커밋)과 아이콘 (2026-11-25)

`browser/scripts/rebrand-strings.py`를 `apply.sh`가 패치 뒤에 돌려 `rebrand-strings (generated)` 커밋을 만든다. 개발 기기의 Chromium 트리(`156.0.8078.109`)에서 잰 값이다.

| 항목 | 값 |
|---|---|
| 바꾼 메시지 | `chromium_strings.grd`(`settings_chromium_strings.grdp` 포함) 673개, `components_chromium_strings.grd` 20개 |
| 제외(바꾼 뒤에도 "Chromium"이 남은 메시지) | 18개(ChromiumOS 이름, "The Chromium Authors"). 다시 돌리면 오픈 소스 고지 2개가 더해져 20개·2개로 센다(남은 "Chromium"이 프로젝트 링크뿐) |
| 바꾼 번역 ID | 592개 + 20개. 언어 81개마다 번역 453+20개를 바꿨다(같은 원문을 가진 메시지는 ID가 같다). 새 ID를 받았지만 번역에 "Chromium"이 없던 것(번역가가 이름을 뺀 문장) 349+17개 |
| 생성 커밋 크기(`budget.sh`) | 파일 165개, 추가 47,447줄, 삭제 47,447줄 |
| 손 패치(`budget.sh`) | 파일 15개, 추가 96, 삭제 24, 합계 120줄. 3a 끝과 같다(증가 0) |
| 스크립트 실행 | 약 2초 |
| `PEGBOARD_APPLY_FORCE=1 apply.sh` 뒤 빌드 | 907단계, 4분 40초 / 5분 11초. 대부분은 다시 적용이 `BRANDING`과 `//pegboard/devtools`의 파일 시각을 바꿔 생긴 것이다 |
| 문자열만 바뀐 빌드(`.xtb` 162개) | 47초. 메시지 번호가 그대로라 `branded_strings.h`는 다시 쓰이지 않았다(파일 시각이 그 전 빌드의 것) [확인] |

- **번역 ID 확인**: 스크립트는 끝에 grit의 `.xtb` 읽기로 다시 세어, 번역이 있던 메시지가 번역을 잃으면 실패한다. 생성 커밋의 `.xtb` 변경 46,251줄은 모두 ID, 이름, 이름 바로 뒤 조사만 다르다(줄마다 되돌려 비교) [확인].
- **왕복** [확인]: `export.sh`는 생성 커밋을 건너뛰고 `browser/`를 한 글자도 바꾸지 않았다. `apply.sh`를 두 번 돌린 트리의 해시가 같다. 스크립트를 다시 돌리면 0개를 바꾼다.
- **한국어 조사**: "Chromium"은 받침이 있고 "Pegboard"(페그보드)는 없다. 한국어 번역에서 이름 바로 뒤 이/을/은/과/으로를 가/를/는/와/로로 바꾼다. 처음 판은 이름 뒤 첫 조사를 어디서나 바꿔 "액세스 권한를"을 만들었다(앱의 `InfoPlist.strings`에서 발견, 고침, 시험 추가).
- **오픈 소스 고지**: 메시지 전체를 빼는 대신 Chromium 프로젝트 링크(`BEGIN_LINK_CHROMIUM`~`END_LINK_CHROMIUM`) 안만 남겼다. "Pegboard는 Chromium 오픈소스 프로젝트를 비롯한…"이 된다. 계획은 고지 메시지를 통째로 빼는 것이었다.
- **맥미니 GUI 세션, `e2e_branding`** (`PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<앱>`): 2 passed. 영어 `chrome://settings/help`에 "About Pegboard", 한국어에 "Pegboard 정보", 둘 다 제품 이름 "Chromium" 없음. macOS에서는 `--lang`이 UI 언어를 바꾸지 않아 시험은 `-AppleLanguages (ko)`를 준다.
- **변형** [확인]: `.grd`는 바꾸고 `.xtb`는 그대로 둔(ID를 안 바꾼) 빌드에서 `about_page_says_pegboard_in_korean`이 실패했다. 한국어 화면이 "설정 - About Pegboard"로 영어로 돌아갔다. 영어 시험은 통과.
- **아이콘**: 주황색 둥근 판, 구멍 격자, 페그 하나. 맥미니의 앱 `Contents/Resources/app.icns`가 저장소 파일과 같다(SHA-1). Finder·Dock 화면은 SSH로 찍을 수 없어(배경만 찍힌다) 보지 못했다. 16·32px 렌더는 개발 기기에서 확대해 봤다.
- 남은 것: 설정 About 화면의 로고 그림, `chrome://version`의 로고는 Chromium 트리의 그림 그대로다. 설정 검색의 "Go to Google Chrome help" 같은 문구는 두 대상 `.grd` 밖(`settings_strings.grdp`, `generated_resources.grd` 소속)이라 그대로다.

### 3b 작업 7. 확인 창과 `Pegboard` 도메인의 확인 메서드 (2026-11-25)

`//pegboard/ui`(확인 창 `confirm_dialog`, 글 거르기 `display_text`, 시험 훅 `test_hooks`, 맥 부분 `platform_mac.mm`)와 도메인의 `requestConfirmation`, `cancelConfirmation`, 이벤트 `confirmationAnswered`를 더했다. 개발 기기의 Chromium 트리에서 빌드하고 두 번째 기기의 GUI 세션에서 시험했다.

| 항목 | 값 |
|---|---|
| 첫 빌드(새 `//pegboard/ui`, 핸들러, `.pdl`과 생성 코드) | 75초 |
| `//pegboard/ui` 증분(`.cc` 하나) | 45~72초, 변형 빌드 45~65초 |
| `PEGBOARD_APPLY_FORCE=1 apply.sh` 뒤 빌드 | 5분 8초(파일 시각이 바뀐 `//pegboard`와 생성 문자열) |
| 손 패치(`budget.sh`) | 업스트림 파일 15개, 추가 96, 삭제 24, 합계 120줄. 증가 0 |
| 새 `//pegboard/ui` | 1,053줄(파일 9개), `//pegboard/devtools` +396줄 |

- **초점: 시트는 초점을 가져간다** [확인]: 처음 판은 브라우저 모달(`CreateBrowserModalDialogViews`, `ModalType::kWindow`)이었다. 맥에서 그것은 에이전트 창의 시트이고, 사람의 `Default` 창이 키 창인 상태에서 띄우면 띄운 직후는 `Default`, 200ms 뒤 키 창이 `sheet:PegboardAgent`였다(AppKit이 `beginSheet`로 시트를 키 창으로 만든다). 브리지는 시트면 보이기 상태를 보지 않으므로 `ShowInactive`도 소용없다.
- **모달이 아닌 자식 창은 초점을 가져가지 않는다** [확인]: `ModalType::kNone`, 부모는 에이전트 창의 위젯, `ShowInactive`. 두 전제 모두 키 창과 앱 활성이 띄우기 전, 직후, 200ms 뒤에 같다: 사람 창이 키 창이고 앱이 앞이면 `Default` 그대로(Dock 튕김 없음), 다른 앱(Finder)이 앞이면 키 창 없음·앱 비활성 그대로이고 `requestUserAttention:NSInformationalRequest`를 한 번 부른다. `Show()`로 바꾼 변형에서는 키 창이 확인 창 자신(`other`)이 되어 시험이 실패했다.
- 대가: 자식 창은 에이전트 창을 막지 않는다(사람이 에이전트 탭을 쓸 수 있다). 한 창에는 확인 창을 하나씩만 띄우고 나머지는 요청 순서로 기다린다.
- **에이전트 입력** [확인]: 확인 창이 떠 있고 1초 잠금이 끝난 뒤, 파이프의 다른 브라우저 세션이 그 탭에 `Input.dispatchKeyEvent`(Enter, Space, Escape. `nativeVirtualKeyCode`가 있어 브라우저의 키 처리를 거치는 판 포함), 클릭, `Page.handleJavaScriptDialog {accept:true}`(오류: 대화상자 없음), `Pegboard.confirmationAnswered`라는 메서드(없는 메서드)를 보내도 답은 나가지 않았다. 확인 창은 웹 콘텐츠가 아닌 다른 창이라 탭의 렌더러로 가는 입력이 닿지 않는다.
- **경로 표시**: 라벨 방향 LTR 고정만으로는 오른쪽에서 왼쪽 글자 디렉터리 둘이 `/`로 이어지면 한 덩어리로 뒤집힌다(UBA에서 두 R 사이의 중립 문자). `/`마다 뒤에 U+200E를 넣는다. 1,000자 경로가 줄 바꿈으로 다 보인다(시험이 기록의 글을 원문과 비교).
- 글 거르기는 데몬과 같은 규칙이되 역슬래시는 두 번 바꾸지 않는다(데몬이 보낸 글은 그대로 보인다). 그래서 데몬을 거치는 시험으로는 `DisplayText` 변형을 잡지 못해, 도메인에 원문을 직접 보내는 시험으로 고정했다.
- 시험 훅의 기록 파일: `base::AppendToFile`은 파일을 만들지 않는다. 첫 실행에서 기록이 비어 모든 확인 창 시험이 실패했다(없으면 `WriteFile`로 고쳤다).

시험 결과 (두 번째 기기 GUI 세션, `--test-threads=1`):

| 시험 | 결과 |
|---|---|
| 포크: `e2e_domain` 전체(새 확인 창 시험 12개 포함) | 23 passed |
| 포크: `e2e_confirm` 전체(새 확인 창 시험 5개, 순정 전용 2개는 건너뜀) | 21 passed |
| 포크: `e2e_proxy` | 27 passed |
| 순정: `e2e_confirm` | 21 passed |

변형 (하나씩 빌드, 모두 그 시험이 실패) [확인]:

| 변형 | 실패한 시험 |
|---|---|
| `ShowInactive()` → `Show()` | `the_dialog_does_not_take_focus`(키 창이 확인 창으로) |
| 1초 잠금 제거 | `early_presses_are_ignored`(100ms 뒤 누름이 답이 됨) |
| `test_hooks::Enabled()`가 언제나 참 | `dialog_hooks_need_test_hooks`(브라우저 환경에 훅이 없는데 승인됨) |
| `requestConfirmation`의 주인 검사 제거 | `confirmation_methods_are_only_on_the_claiming_session` |
| 컨텍스트 검사를 아무 프로필이나 받게 | `domain_refuses_confirmations_for_human_contexts` |
| `DisplayText`가 거르지 않음 | `bidi_text_is_shown_escaped`(U+202E가 그대로) |

- `Enabled()` 검사는 두 겹이다(`Var()`와 확인 창의 훅 경로). `Var()`의 검사 하나만 뺀 변형은 시험을 통과했다(다른 겹이 막는다). 그래서 변형은 `Enabled()` 자체를 참으로 바꿨다.

#### 보안 검토 반영 (2026-11-25)

- **잠금이 조용한 시간을 요구한다**: 버튼이 꺼진 동안의 클릭은 아무 데도 닿지 않아, 처음 판에서는 1.0초 뒤의 첫 클릭이 받아들여졌다. 맥의 views 창은 첫 클릭을 받으므로(비활성 자식 창도) 페이지가 사람에게 같은 자리를 계속 누르게 만들면 승인이 될 수 있었다. 이제 잠금은 보인 뒤 최소 1초, 그리고 확인 창 위의 키·클릭이 500ms 동안 없을 때까지다(위젯 루트 뷰의 사전 처리기가 잠금 중 입력마다 다시 잰다). 버튼이 켜진 뒤 500ms 동안의 누름도 무시하고(`just_unlocked`), 그때 대화상자의 클릭 보호(`DialogClientView::TriggerInputProtection`)를 다시 시작한다. "이 세션에서 계속 허용" 버튼도 같은 보호(`InputEventActivationProtector::IsPossiblyUnintendedInteraction`)를 거친다. 답하는 훅의 기본 시각은 1,700ms가 되었다.
  - 시험: `input_during_the_lock_prolongs_it`(900ms의 클릭 → 1,700ms의 누름이 무시됨), `presses_right_at_unlock_are_ignored`(1,200ms의 누름이 `just_unlocked`). 시험 훅 `PEGBOARD_TEST_DIALOG_INPUT_AT_MS`는 위젯에 마우스 누름을 넘긴다(창 시스템이 넘기는 길). 키는 비활성 창에서 포커스된 뷰가 없어 대상이 없다(그래서 클릭).
- **머리줄 흉내**: 세션 이름에 `» (s_…) · 프로필 Default «`를 넣으면 진짜 ID와 프로필 앞에 가짜를 보일 수 있었다. 이제 첫 줄은 데몬과 브라우저가 아는 것만(`세션 <ID> · 프로필 <디렉터리>`, 굵게), 이름은 그다음 줄 `에이전트가 붙인 세션 이름: «…»`(흐린 글씨)이고 이름 안의 `« » ( ) ·`도 `\u{…}`로 바꾼다(`the_session_name_cannot_pass_for_the_header`).
- **빌드 플래그**: 브라우저 쪽 시험 훅은 GN 인자 `pegboard_test_hooks`(`//pegboard/ui/test_hooks.gni`, 기본 거짓)가 참인 빌드에만 있다. 개발·시험 빌드(`browser/args.gn`)가 켠다. 사람에게 줄 빌드(3c)는 켜지 않는다. 그러면 `launchctl setenv` 등으로 환경 변수를 넣어도 자동 답이 없다. 환경 변수 검사도 그대로 둔다.
- 값은 라벨 아래에 들여 써서(16px) 줄 바꿈된 긴 값이 다른 줄의 라벨처럼 보이지 않는다. 상세 줄 부분은 최소 160px(줄이 그보다 적으면 그 높이)이고 창이 작아도 줄이지 않는다(확인 창이 작은 창 밖으로 나갈 수 있다).
- 화면 속 화면 창이 확인 창을 가리는 동안의 누름은 무시하고(`occluded`, `ScopedPictureInPictureOcclusionObservation`), 가림이 풀리면 500ms 보호를 다시 시작한다.
- 세션의 탭(`targetIds` 모두)을 지켜본다. 하나라도 닫히거나 다른 창으로 옮겨지면 `deny`(`tab_closed`, `tab_moved`). 창이 닫히면 떠 있던 것과 기다리던 것 모두 `deny`(`closing_the_window_denies_shown_and_queued`). 기다리는 항목은 프로필을 포인터가 아닌 컨텍스트 ID로 기억한다(프로필이 사라진 뒤 매달린 포인터가 없게).
- **남는 위험**: 같은 사용자의 셸과 손쉬운 사용(Accessibility) 권한을 가진 에이전트는 확인 창 버튼을 직접 누를 수 있다(`AXPress`). 화면 속 화면이 아닌 다른 앞쪽 창(위치를 정한 팝업 등)으로 확인 창을 가리는 것은 막지 않는다. 에이전트 창이 전체 화면이거나 다른 Space에 있을 때 확인 창의 자리는 재지 않았다.

### 3b 작업 8. 에이전트 창 표시와 에이전트 프로필 숨기기 (2026-11-25)

`//pegboard/browser_parts`(`MainParts`, `AgentProfiles`)와 `//pegboard/common`(에이전트 프로필 규칙 하나)을 더했다. 부트스트랩 패치가 넣는 메인 파츠가 `DaemonLauncher`에서 `MainParts`로 바뀌었다(포함 경로, 클래스 이름, BUILD.gn 의존 이름만. 줄 수 같음). 개발 기기의 Chromium 트리에서 빌드하고 두 번째 기기의 GUI 세션에서 시험했다.

| 항목 | 값 |
|---|---|
| 첫 빌드(새 `//pegboard/browser_parts`, 패치 두 줄) | 49초 |
| 패치 접기·`export.sh` 뒤 빌드(파일 시각) | 3분 32초 |
| `agent_profiles.cc` 변형 빌드 | 30~59초 |
| 손 패치(`budget.sh`) | 업스트림 파일 15개, 추가 96, 삭제 24, 합계 120줄. 증가 0 |
| 새 `//pegboard/browser_parts` + `//pegboard/common` | 473줄 |

- **생략은 저장되지 않는다** [확인]: `ProfileAttributesEntry::SetIsOmitted`는 메모리의 값(`is_omitted_`)이고 `Local State`에 쓰지 않는다. 또 업스트림은 임시(ephemeral) 프로필만 생략한다(`DCHECK(IsEphemeral())`, 이 빌드는 DCHECK가 꺼져 있다). 에이전트 프로필을 임시로 만들 수는 없다(시작할 때 지워진다). 그래서 도메인이 프로필을 올릴 때가 아니라 브라우저가 시작할 때마다(`PreProfileInit`, 첫 프로필 전) 목록의 에이전트 항목을 모두 생략으로 두고, 그 뒤 더해지는 항목도 바로 생략한다(`ProfileAttributesStorage` 관찰자). 데몬이 없어도(`--pegboard-no-daemon`) 된다. 생략의 효과는 업스트림 그대로다: 프로필 메뉴, 프로필 선택 화면, "다른 프로필로 링크 열기"에서 빠진다.
- **생략은 시작 때 선택 화면을 막지 못한다** [확인]: `ProfilePicker::GetStartupMode`는 프로필 목록의 항목 수(`GetNumberOfProfiles`, 생략 포함)가 2 이상이면 선택 화면을 띄운다. 설계 4.6의 대안으로 Local State의 `browser.profile_picker_availability_on_startup`(정책 `ProfilePickerOnStartupAvailability`의 설정)의 **기본값**을, 사람 프로필이 하나 이하면 "사용 안 함"(1), 둘 이상이면 업스트림 기본(0)으로 둔다. 프로필이 더해지거나 지워질 때마다 다시 정한다(Dock을 눌러 창을 다시 여는 길 `app_controller_mac.mm`도 같은 함수를 본다). 기본값만 바꾸므로 정책이 이긴다. 사람이 두 번째 프로필을 만들면 선택 화면이 다시 뜬다(`a_second_persons_profile_still_brings_the_picker`). 대가: 사람 프로필이 하나일 때 선택 화면의 "시작할 때 표시" 선택이 보이지 않고, `--profile-email`+`--create-profile-email-if-not-exists`로 선택 화면을 여는 길이 막힌다.
- **지난번 에이전트 창이 다시 열린다** [확인, 고침]: 에이전트 창을 마지막으로 활성화하고 끄면 Local State의 `profile.last_used`가 `PegboardAgent`가 되어, 다음 시작이 사람 창과 함께 에이전트 프로필 창을 연다(고치기 전 변형 빌드에서 시작 직후 올라온 프로필 `["Default", "PegboardAgent"]`). `AgentProfiles`가 시작할 때(`PreProfileInit`) `profile.last_used`가 에이전트 디렉터리면 가장 최근에 활성이던 사람 프로필(없으면 기본)로 바꾸고, `profile.last_active_profiles`에서 에이전트 이름을 뺀다.
  - 처음 판은 실행 중에도 `profile.last_used`가 에이전트가 되면 곧 되돌렸다. 그러자 포크의 `session create`가 "the profile did not become the default context"로 실패했다(`e2e_bootstrap`에서 발견): DevTools의 기본 브라우저 컨텍스트(`Target.getBrowserContexts`의 `defaultBrowserContextId`)가 마지막으로 쓴 프로필이고, 데몬은 에이전트 탭을 활성화해 그 프로필을 기본으로 만든 뒤 다운로드 정책(`Browser.setDownloadBehavior`)을 건다(2a E3). 그래서 되돌리기는 시작 때만 한다. 실행 중 창이 하나도 없을 때 Dock을 누르면 마지막으로 쓴 에이전트 프로필의 창이 열릴 수 있다(남는 위험).
- **테마**: 에이전트 프로필에 사용자 색 테마 `#B45309`(짙은 호박색), 변형 `kVibrant`를 건다(`ThemeService::SetUserColorAndBrowserColorVariant`, 설정 `browser.theme.user_color2` = -4959479, `browser.theme.color_variant2` = 3). 프로필이 초기화될 때마다(`PostProfileInit`, 첫 창보다 먼저) 다르면 건다. 사람이 에이전트 프로필의 테마를 바꿔도 다음 시작에 돌아온다.
- **창 제목**: 에이전트 프로필의 일반 창이 생길 때마다(`BrowserCollectionObserver::OnBrowserCreated`) 창 사용자 제목 "Pegboard 에이전트"(`WindowMetadataController::SetWindowUserTitle`, "창 이름 지정"과 같은 값). 맥에서는 사용자 제목이 페이지 제목을 대신한다(창 메뉴와 Mission Control에 "Pegboard 에이전트"만 보인다). 도메인이 여는 창만이 아니라 그 프로필의 모든 일반 창이다.
- 시험 훅 기록 `{"kind":"window","profile","userTitle"}`은 모든 일반 창마다 한 줄이다(사람 창은 빈 제목).
- `chrome://profile-internals`는 내부 디버그 페이지라 Local State의 `internal_only_uis_enabled`가 참이어야 열린다. 시험이 처음 켤 때 `Local State`에 그 값만 써 둔다.

시험 결과 (두 번째 기기 GUI 세션, 포크, `--test-threads=1`): `e2e_domain`의 새 시험 6개 통과(`agent_profiles_get_the_agent_theme_and_title`, `agent_profiles_are_omitted_from_the_profile_list`, `human_profiles_are_not_marked_or_hidden`, `no_profile_picker_at_launch_with_agent_profiles`, `a_second_persons_profile_still_brings_the_picker`, `agent_windows_from_the_last_run`). 전체는 작업 10 뒤에 다시 돌렸다(아래).

변형 (하나씩 빌드, 모두 그 시험이 실패) [확인]:

| 변형 | 실패한 시험 |
|---|---|
| 테마를 거는 곳의 에이전트 검사 제거 | `human_profiles_are_not_marked_or_hidden`(`Default`의 `user_color2` = -4959479) |
| 창 제목을 거는 곳의 에이전트 검사 제거 | `human_profiles_are_not_marked_or_hidden`(사람 창 제목이 "Pegboard 에이전트") |
| `SetIsOmitted(true)` 제거 | `agent_profiles_are_omitted_from_the_profile_list`, `no_profile_picker_at_launch_with_agent_profiles`(다시 켠 뒤 생략 false) |
| 선택 화면 기본값을 언제나 "사용" | `no_profile_picker_at_launch_with_agent_profiles`(`chrome://profile-picker/?startup`) |
| `profile.last_used` 되돌리기 제거 | `agent_windows_from_the_last_run`(에이전트 프로필이 다시 열림) |

- 계획의 변형 "생략 줄을 빼면 선택 화면 시험도 실패"는 생략과 선택 화면이 다른 줄이라 둘로 나눴다.
- 남는 위험: 사람이 사람 프로필에 같은 색을 고를 수 있다(창 제목은 다르다). 에이전트 창의 프로필 메뉴에는 그 에이전트 프로필 자신이 보인다(생략은 "다른 프로필" 목록에만 걸린다). 임시가 아닌 프로필의 생략은 업스트림이 의도하지 않은 조합이다(DCHECK). 버전을 올릴 때 생략을 읽는 곳(`IsOmitted()` 호출 열 곳 남짓)을 다시 본다.

### 3b 작업 9. 로그인·비밀번호 관리자 기본값 (2026-11-25)

`//pegboard/browser_parts/profile_defaults.{h,cc}`(`ProfileDefaults`)를 더했다. 업스트림 줄은 늘지 않았다(작업 8에서 바꾼 `MainParts`가 `PreProfileInit`에 등록한다).

| 항목 | 값 |
|---|---|
| 첫 빌드(새 `profile_defaults.cc`) | 1분 30초 |
| 변형 빌드 | 34~46초 |
| 손 패치(`budget.sh`) | 업스트림 파일 15개, 합계 120줄. 증가 0 |

끈 설정(156의 이름, 기본값만 `false`로. 괄호는 참고한 정책):

| 설정 | 뜻 |
|---|---|
| `signin.allowed_on_next_startup` | 설정의 "Pegboard 로그인 허용". 시작할 때마다 `signin.allowed`로 옮겨진다 (`BrowserSignin`) |
| `signin.allowed` | 이번 실행의 로그인 허용 |
| `credentials_enable_service` | 비밀번호 저장 제안 (`PasswordManagerEnabled`) |
| `credentials_enable_autosignin` | 자동 로그인 (`AutoSignInEnabled`) |
| `credentials_enable_passkeys` | 비밀번호 관리자의 패스키 저장 (`PasswordManagerPasskeysEnabled`) |

- **거는 시점** [확인]: 로그인 허용은 프로필의 서비스를 만들 때 한 번 정해진다(`AccountConsistencyModeManager`의 생성자가 `signin.allowed_on_next_startup`을 읽어 `signin.allowed`에 쓴다). `PostProfileInit`이나 `ProfileManagerObserver::OnProfileAdded`는 그 뒤라 첫 실행에 늦는다(설계 5절 위험 5). 그래서 서비스가 없는 키드 서비스 팩토리를 하나 두고, 그 `RegisterProfilePrefs`에서 레지스트리의 기본값을 바꾼다(`PrefRegistry::SetDefaultPrefValue`). 팩토리의 설정 등록은 의존 순서대로 돌므로 그 설정을 등록하는 `AccountConsistencyModeManagerFactory`, `IdentityManagerFactory`에 `DependsOn`을 건다(비밀번호 설정은 그보다 먼저 `RegisterUserProfilePrefs`가 등록한다). 등록은 팩토리 등록이 닫히기 전(`MainParts::PreProfileInit`)이다. 모든 프로필(사람, 에이전트)에 같다.
- 기본값만 바꾸므로 사람이 고른 값(설정 화면, 이전 실행의 값)이 이긴다. 정책이 아니므로 `chrome://management`는 "Your browser is not managed"다.
- **이 빌드는 원래 로그인을 못 한다** [확인]: 구글 OAuth 클라이언트가 없는 빌드(`args.gn`의 `google_default_client_id = ""`)는 업스트림이 로그인을 막는다(`CanEnableDiceForBuild`). `signin.allowed_on_next_startup`을 사람이 켜도 `signin.allowed`는 거짓이다. 그래서 설정 화면 시험(로그인 행이 없음)은 이 빌드에서 우리 기본값 없이도 통과하고, 로그인 기본값을 지키는 것은 설정 값 시험이다. 비밀번호 관리자 설정은 키와 상관없다.
- 설정 "나와 Google" 화면의 본문 글에는 동기화 하위 화면의 숨은 "This setting is managed by your administrator" 글이 늘 들어 있다(관리 표시가 아니다). 관리 여부는 `chrome://management`로 본다.

시험 결과 (두 번째 기기 GUI 세션, 포크): `e2e_branding` 6 passed(작업 6의 2개 + `signin_and_password_saving_are_off_by_default`, `the_first_window_sees_the_defaults`, `the_people_page_offers_no_sign_in`, `a_chosen_value_wins_over_the_default`). 메인 파츠를 바꿨으므로 `e2e_bootstrap` 9 passed.

변형 [확인]:

| 변형 | 실패한 시험 |
|---|---|
| `credentials_enable_service` 줄 제거 | `signin_and_password_saving_are_off_by_default`(`Default`의 값 `true`) |
| `MainParts`가 `PostMainMessageLoopRun`을 넘기지 않음 | `quit_sigterms_a_daemon_that_stays`(데몬이 15초 뒤에도 남음) |

- 계획은 두 번째 변형으로 `daemon_exits_when_the_browser_quits`가 실패한다고 했지만 통과했다. 브라우저 프로세스가 끝나면 파이프가 닫혀 데몬이 EOF로 스스로 끝나기 때문이다(3a 작업 9의 "브라우저가 `SIGTERM`을 받을 때"와 같은 길). 종료 처리가 빠진 것을 보이는 것은 파이프 EOF를 무시하는 데몬(시험 훅)에 5초 뒤 `SIGTERM`이 가는지다.

### 3b 작업 10. 데몬 포기 알림 (2026-11-25)

`//pegboard/ui/daemon_notice.{h,cc}`(`DaemonNotice`)와 `window_focus.{h,cc}`(시험 훅 기록의 키 창 함수, 확인 창과 같이 쓴다)를 더하고, `DaemonLauncher`가 포기할 때 알림을 띄운다. 업스트림 줄은 늘지 않았다.

| 항목 | 값 |
|---|---|
| 첫 빌드 | 49초 |
| 변형 빌드(`daemon_launcher.cc`) | 28~31초 |
| 세 작업의 `//pegboard` 접기 뒤 마지막 빌드(파일 시각) | 4분 26초 |
| 손 패치(`budget.sh`) | 업스트림 파일 15개, 추가 96, 삭제 24, 합계 120줄. 3b 손 패치 증가 0 |
| 새 `daemon_notice` + `window_focus` | 475줄 |

- **알림**: 제목 "Pegboard 에이전트 데몬이 멈췄습니다", 본문 "데몬이 1분 안에 네 번 끝나서 다시 띄우지 않습니다. 에이전트 기능을 다시 쓰려면 다시 시작하세요.", 버튼 "다시 시작" / "닫기"(기본 버튼과 Esc는 닫기). 확인 창처럼 모달이 아닌 자식 창을 비활성으로 띄우고(시트는 키 창을 가져간다, 작업 7), 앱이 앞에 없으면 Dock을 한 번 튕긴다. 자리는 사람 프로필(에이전트 규칙이 아닌 프로필, 시크릿 창 포함)의 가장 최근에 활성이던 일반 창이고, 화면에 없으면(막 만든 창) 250ms마다 5초까지 다시 본 뒤 그 창에 띄운다. 사람 창이 하나도 없으면 다음에 열리는 사람 창에 띄운다. 계획의 "아무 프로필의 창"은 설계 B16의 "사람 창"에 맞췄다.
- **다시 시작**: 재시작 기록(`restarts_`)을 비우고 데몬을 띄운다. 그 뒤로는 F8이 처음부터 다시 센다(세 번 다시 띄우고 네 번째에 다시 알림). 데몬이 뜨면(`Launch`) 열려 있던 알림은 닫힌다. 종료 코드 4(다른 데몬이 잠금을 쥠)와 브라우저 종료에는 알림이 없다. 다시 시작 버튼에는 확인 창의 1초 잠금이 없다(누르면 데몬이 다시 뜰 뿐이다).
- 계획의 정적 함수(`DaemonNotice::Show`, `CloseIfShown`) 대신 `DaemonLauncher`가 알림 객체를 쥔다(`notice_`, 지우면 닫힘). 수명이 실행기와 같아 종료 때(`PostMainMessageLoopRun`) 함께 닫힌다.
- 시험 훅 기록: 띄우고 200ms 뒤 `{"kind":"daemon_stopped","profile","keyWindowProfile{Before,At0,At200ms}","appActive{Before,At0,At200ms}","attention"}`, 닫힐 때 `{"kind":"daemon_notice_closed","pressed","by","closed"}`. 답하는 훅은 `PEGBOARD_TEST_DIALOG_ANSWER`의 `*=restart`/`*=close`.
- 사람이 알림이 떠 있는 창을 닫으면 알림도 닫히고 다시 뜨지 않는다(데몬은 없는 채로. 남는 위험).

시험 결과 (두 번째 기기 GUI 세션, `--test-threads=1`): `e2e_bootstrap` 12 passed(기존 9 + `giving_up_shows_a_notice_without_taking_focus`, `restart_from_the_notice_starts_a_daemon`, `a_held_lock_shows_no_notice`). 알림 기록: 키 창 `Default`가 띄우기 전·직후·200ms 뒤 그대로, 앱 활성 그대로, Dock 튕김 없음(앱이 앞).

변형 [확인]:

| 변형 | 실패한 시험 |
|---|---|
| 포기 분기의 알림 만들기 제거 | `giving_up_shows_a_notice_without_taking_focus`(기록 없음) |
| 다시 시작이 `restarts_`를 비우지 않음 | `restart_from_the_notice_starts_a_daemon`(첫 죽음마다 알림, 다섯 줄) |
| `kExitLockHeld` 분기에 알림 | `a_held_lock_shows_no_notice` |

#### 작업 8~10 뒤 퇴행 확인 (두 번째 기기 GUI 세션, `--test-threads=1`)

마지막 Chromium 빌드에 이 브랜치의 `pegboard`를 넣은 앱으로:

| 구성 | 시험 | 결과 |
|---|---|---|
| 포크 | `e2e_bootstrap` | 12 passed |
| 포크 | `e2e_branding` | 6 passed |
| 포크 | `e2e_confirm` | 21 passed |
| 포크 | `e2e_domain` | 34 passed |
| 포크 | `e2e_session` | 15 passed |
| 순정 | `e2e_confirm` | 21 passed |

- 처음 전체 실행에서 `e2e_domain`의 작업 7 시험 둘(`confirmation_methods_are_only_on_the_claiming_session`, `domain_refuses_confirmations_for_human_contexts`)이 "확인 창 기록이 비어 있다"를 기록 전체로 단언해서, 작업 8의 `window` 줄 때문에 실패했다. 확인 창 줄만 보게 고친 뒤 통과(`DialogLog::dialogs`).
- 작업 8의 처음 판(실행 중 `profile.last_used` 되돌리기)은 포크의 세션 만들기를 깨뜨렸다(위 작업 8). `e2e_bootstrap`이 잡았다.

#### 작업 8~10 검토 반영 (2026-11-25)

- **사람의 링크가 에이전트 프로필로 간다** [확인, 고침. 3a부터]: 맥의 `AppController`는 마지막 주 창의 프로필(`_lastProfile`)을 창이 없는 길에 쓴다: 다른 앱에서 연 링크(`application:openURLs:`), 앱 메뉴의 설정과 새 창, 창이 없을 때의 Dock 클릭(`RunInLastProfileSafely`). 데몬이 다운로드 정책 때문에 에이전트 탭을 활성화하면 에이전트 창이 주 창이 된다. 실측: 세션을 만든 뒤 `open -a <앱> <URL>`로 연 링크가 에이전트 프로필에서 열렸다(그 페이지 요청의 쿠키가 에이전트 프로필의 것). 사람이 메일에서 누른 로그인 링크를 에이전트가 읽을 수 있었다.
  - 고침(`//pegboard`만, 업스트림 줄 0): `AgentProfiles`가 `NSWindowDidBecomeMainNotification`을 지켜보다(`app_last_profile_mac.mm`, 알림 뒤 작업으로) 마지막 프로필이 에이전트 것이면 가장 최근 사람 창의 프로필로 `[AppController setLastProfile:]`을 부른다. 사람 창이 없으면 올라와 있는 마지막 사람 프로필, 그것도 없으면 그 프로필을 올려서 건다. 메뉴 막대(방문 기록, 북마크 메뉴)도 사람 프로필의 것이 된다.
  - 창이 없을 때의 Dock 클릭과 프로필이 내려간 뒤의 길은 Local State `profile.last_used`로 간다. 실행 중에는 그 값이 DevTools의 기본 컨텍스트라 에이전트 창이 있는 동안은 두고, 마지막 에이전트 창이 닫히면 사람 프로필로 되돌린다.
  - 시험 `e2e_bootstrap::an_external_link_opens_in_a_persons_profile`(고치기 전 빌드에서 실패, 쿠키 `who=agent`). 변형: `setLastProfile:` 호출 제거 → 같은 시험 실패.
- `DaemonNotice`: 알림이 떠 있던 사람 창이 닫히면(종료가 아니면) 다음 사람 창에 다시 뜬다. "다시 시작"은 뜬 뒤 1초 동안 비활성이다. 답하는 훅은 키 창 기록(200ms) 뒤에 누르고, 기록이 그 전에 닫히면 닫기 전에 `daemon_stopped`를 쓴다.
- `ProfileDefaults`: 설정이 없거나 불리언이 아니면 `CHECK`(버전을 올려 이름이 바뀌면 조용히 다시 켜지지 않게 시작부터 멈춘다).
- `AgentProfiles`: DCHECK 빌드에서는 생략하지 않는다(업스트림이 임시 프로필만 생략된다고 DCHECK한다). 로그 한 줄.
- 남는 위험: 사람의 유일한 프로필을 지우면 업스트림이 다음 프로필(에이전트 프로필일 수 있다)로 넘어간다(`delete_profile_helper.cc`). 에이전트 프로필의 시크릿 창에는 창 제목 표시가 없다(테마는 따른다).

### 3b 작업 11. 전체 확인, 측정, 정리 (2026-11-25)

포크 구성과 순정 구성의 실제 브라우저 시험 전체를 두 번째 기기의 GUI 세션에서 `--test-threads=1 --no-fail-fast`로 돌렸다. 앱은 작업 8~10 검토 반영(`28cc4cc`)까지의 마지막 Chromium 빌드에 이 브랜치의 `pegboard`를 `package-dev.sh`로 넣은 것이다(두 기기의 프레임워크 UUID가 같음을 확인). 화면 잠금 풀림, 원격 데스크톱 연결 없음, 각 묶음 전에 클립보드를 일반 텍스트로 바꿨다.

- 포크 구성: `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<앱> PEGBOARD_TEST_APP=<앱> cargo test -p pegboard-core --no-fail-fast -- --ignored --test-threads=1`
- 순정 구성: `cargo test --workspace --no-fail-fast -- --ignored --test-threads=1 --skip diag_`(`diag_bridge_worker_stop_and_wake`는 판정하지 않는 진단이라 뺀다. README "시험")

#### 시험 결과

| 시험 묶음 | 포크 구성 | 순정 구성 |
|---|---|---|
| `pegboard-core` `e2e_actionlog` | 17 passed | 17 passed |
| `e2e_bootstrap` | 13 passed | 건너뜀(포크 전용, 13개가 바로 끝난다) |
| `e2e_branding` | 6 passed | 건너뜀(포크 전용, 6개) |
| `e2e_bridge` | 8 passed | 8 passed |
| `e2e_browser` | 6 passed | 6 passed |
| `e2e_clipboard` | 20 passed | 20 passed |
| `e2e_confirm` | 21 passed | 21 passed(확인 창 시험은 건너뛰고 API 시험만 돈다) |
| `e2e_domain` | 34 passed | 건너뜀(포크 전용, 34개) |
| `e2e_isolated_world` | 1 passed | 1 passed |
| `e2e_link` | 10 passed | 10 passed |
| `e2e_policy` | 17 passed | 17 passed |
| `e2e_proxy` | 27 passed | 27 passed |
| `e2e_replay` | 4 passed | 4 passed |
| `e2e_runner` | 17 passed | 17 passed |
| `e2e_session` | 15 passed | 15 passed |
| `pegboard-core` 합계 | **216 passed, 0 failed** (11분 48초) | **216 passed, 0 failed** (그중 53개는 포크 전용이라 바로 끝남) |
| `pegboard-cli` | (포크는 녹화 지연만, 아래) | `e2e_cli` 15, `e2e_isolation` 16, `e2e_mcp` 23, `e2e_mcp_isolation` 17, `e2e_policy` 30, `e2e_recording` 36 passed: **137 passed, 0 failed** |

- 순정 구성 전체(두 패키지)는 18분 14초, 포크 구성(`pegboard-core`)은 11분 48초. 두 구성 모두 다시 돌릴 실패가 없었다(포크에서만 실패하는 것 없음).
- 3a 때 알려진 실패 둘(`e2e_isolation::unattributed_download_is_deleted`, `e2e_policy::second_session_cannot_widen_a_pinned_profile`)도 이번 전체 실행에서 통과했다.
- **남은 프로세스**: 전체 실행 뒤 시험이 남긴 agent-browser 데몬이 구성마다 19개(그중 15개는 같은 분에 시작한 한 묶음) 남아 손으로 껐다(3a부터 열린 항목). 기본 사용자 데이터 디렉터리(`Crashpad/`만)도 다시 생겨 지웠다(README "확인").

#### 녹화가 명령에 더하는 시간 (포크, 배포용 빌드, 20쌍)

`PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<앱> cargo test --release -p pegboard-cli --test e2e_recording recording_overhead_meets_the_targets -- --ignored --nocapture`. 시험이 띄운 브라우저가 포크(`--remote-debugging-pipe --pegboard-no-daemon`)인 것을 프로세스 목록으로 확인했다. **통과**: 명령별 추가 중앙값 24~52ms(기준 60ms 이하), 가장 큰 단일 값 76ms(기준 1초). 3a 끝(27~48ms, 최대 75ms)과 같은 수준이다.

| 명령 | 켜짐 중앙값 | 추가 중앙값 | 추가 최대 | 3a 끝 추가 중앙값 |
|---|---|---|---|---|
| open | 62 | 44 | 65 | 44 |
| snapshot -i | 38 | 28 | 45 | 28 |
| click | 58 | 45 | 76 | 36 |
| fill | 69 | 50 | 58 | 48 |
| type | 74 | 52 | 72 | 48 |
| press Enter | 44 | 35 | 63 | 32 |
| get url | 42 | 34 | 45 | 31 |
| get text | 40 | 30 | 50 | 32 |
| eval | 39 | 30 | 47 | 32 |
| scroll down 200 | 44 | 34 | 51 | 34 |
| wait 100 | 136 | 24 | 47 | 28 |
| screenshot | 66 | 38 | 53 | 40 |
| tab new | 82 | 35 | 52 | 46 |
| tab list | 40 | 34 | 50 | 27 |

- 포크인지 확인하려고 한 쌍(`PEGBOARD_OVERHEAD_REPS=1`)으로 다시 돌린 것은 `type` 70ms로 시험이 실패했다. 한 쌍의 값이라 중앙값이 아니다(기준은 20쌍의 중앙값).

#### 확인 창이 뜨기까지

포크 앱을 브라우저 시험 훅(기록만, 자동 답 없음)으로 켜고, API 구독자가 `confirm.required`를 받은 때부터 브라우저의 `confirm_shown` 기록 줄이 생길 때까지(2ms 간격으로 파일을 봄) `cookies set`으로 10번씩 두 번 쟀다. 답은 API로 거부.

| 구간 | 중앙값 | 범위 |
|---|---|---|
| `confirm.required` → 창이 뜸 | 20ms, 23ms | 9~26ms |
| CLI가 명령을 보냄 → 창이 뜸 | 33ms, 35ms | 17~40ms |

#### 3b 측정 정리 (빌드는 작업 기기, 동시 작업 8개)

| 항목 | 값 | 출처 |
|---|---|---|
| 빈 상태 빌드 | 없음(3b는 업스트림 파일과 컴파일 인자를 바꾸지 않았다) | |
| 문자열 생성 커밋 첫 빌드(`apply.sh` 다시 적용 포함) | 907단계, 4분 40초 / 5분 11초. 문자열만 바뀐 빌드 47초 | 작업 6 |
| `//pegboard/ui` 첫 빌드 | 75초 | 작업 7 |
| `//pegboard`의 `.cc` 하나 증분 | 28~72초(`ui` 45~72, `browser_parts` 30~59, `profile_defaults` 34~46, `daemon_launcher` 28~31) | 작업 7~10 변형 빌드 |
| 새 디렉터리 첫 빌드 | `browser_parts` 49초, `profile_defaults` 1분 30초, `daemon_notice` 49초 | 작업 8~10 |
| `PEGBOARD_APPLY_FORCE=1 apply.sh`·`export.sh` 뒤 빌드(파일 시각) | 3분 32초 ~ 5분 8초 | 작업 7, 8, 10 |
| 디스크(2026-11-25) | `out/Pegboard` 9.4GB(앱 541MB), 소스 트리 전체 72GB. 3a 끝과 같다 | `du -sh` |
| 손 패치(`budget.sh`) | 업스트림 파일 15개, +96 −24, **120줄. 3b 증가 0줄**(목표 15줄 이하) | 아래 |
| 생성 커밋(`budget.sh`) | 업스트림 파일 165개, +47,447 −47,447 | 작업 6 |
| 새 소스(`//pegboard`, `.cc/.h/.mm/.gn/.gni/.pdl`) | 4,805줄: `ui` 1,850, `devtools` 1,648, `browser_parts` 751, `bootstrap` 500, `common` 47. 3b에서 +3,094 −18(파일 34개) | `wc -l`, `git diff --shortstat` |
| 실제 브라우저 시험 | 포크 `pegboard-core` 216개 11분 48초, 순정 전체 353개 18분 14초 | 위 |

패치별 업스트림 줄 수(태그 대비, 3b 끝. 3a 작업 10의 표에 3a 끝에 더한 `clipboard-mac-seqno.patch`가 있다):

| 패치 | 파일 | 추가 | 삭제 | 합계 |
|---|---|---|---|---|
| `branding.patch` | 4 | 8 | 8 | 16 |
| `pegboard-cdp-domain.patch` | 5 | 34 | 3 | 37 |
| `devtools-pipe-fds.patch` | 2 | 15 | 0 | 15 |
| `pegboard-bootstrap.patch` | 2 | 6 | 1 | 7 |
| `clipboard-mac-seqno.patch`(157 이상에서 지움) | 2 | 33 | 12 | 45 |
| 손 패치 합계 | 15 | 96 | 24 | 120 |
| `rebrand-strings (generated)` | 165 | 47,447 | 47,447 | 94,894 |

- 3b의 다섯 패치 작업(6~10)은 모두 업스트림 손 패치를 늘리지 않았다. 부트스트랩 패치가 넣는 메인 파츠 이름이 `MainParts`로 바뀐 것은 줄 수가 같다(작업 8).

#### 사람이 본 확인

[phase3b-notes/manual-check.md](./plans/phase3b-notes/manual-check.md)의 순서(약 10분). 도우미 스크립트 `manual-3b.sh`가 앱을 임시 홈·임시 브라우저 데이터로 켜고 확인 창과 알림을 하나씩 띄운다. 스크립트는 사람 없이 끝까지 돌려 확인했다: 업로드(API로 허용 → 올라감), `--upload-dir` 업로드(이 세션에서 계속 허용 → 두 번째는 묻지 않음), 쿠키(거부 → `reason: denied`), 저장소(허용), 구독자가 네 결과(`approved`, `approvedForSession`, `denied`, `approved`)를 받음, 데몬 네 번 죽이기 → 데몬 없음, 끄면 프로세스와 임시 파일이 남지 않음.

확인은 2026-11-26에 시험 기기의 화면 앞에서 했다. 사용자가 업로드·쿠키 확인 창을 직접 한 번씩 허용했고, 체크리스트 전체는 시험 기기에서 띄운 에이전트가 agent-desktop(화면 사진, 마우스 클릭, 접근성 값)으로 진행했다. 확인 창 버튼은 마우스로 눌렀다. **누른 버튼과 실제 결과(터미널 출력, 동작 기록의 `confirm.outcome`/`by`)는 모든 경우에 같았다.**

| 번호 | 결과 |
|---|---|
| 1 | 맞음. 사람 창 하나, 프로필 선택 화면 없음. Dock·Finder 목록 보기에서 새 아이콘. 앱 메뉴 "Pegboard", "Pegboard 정보", "Pegboard 종료" |
| 2 | 맞음, 한 가지 어긋남. 에이전트 창은 짙은 호박색 틀과 "Pegboard 에이전트" 제목. 확인 창은 에이전트 창 위쪽 가운데에 떴고, 뜨기 전후로 사람 창 주소창에 친 글자가 모두 들어갔다(앞 앱·초점 창 그대로). 문구 전부 보임. 허용 → `uploaded: 1`, `approved/by browser`. **어긋남**: "거부"가 기본 버튼으로 구별되어 보이지 않고(두 버튼 모양이 같다), 뜬 직후 잠긴 버튼이 흐리게 보이지도 않는다. 잠금 자체는 동작한다(뜬 직후 포인터를 올려도 호버 표시가 없다가 2초쯤에 생김). 확인 창이 키 창이 아니라서 맥 views가 기본 버튼 강조와 비활성 모양을 그리지 않는 것으로 본다 [추정] |
| 3 | 맞음. Finder가 앞인 채 Dock 아이콘이 한 번 튀고 Finder가 계속 앞. 쿠키 창에 호스트, 이름, 값, URL, 경로 `/`. "거부"를 마우스로 누르면 `(reason: denied)`, `denied/by browser` |
| 4 | 맞음. 버튼 셋, "이 세션에서 계속 허용" → `approvedForSession`, 두 번째는 묻지 않고 `approved/by session` |
| 5 | 맞음. 약 60초 뒤 창이 닫히고 `(reason: timed_out)` |
| 6 | 맞음. 사람 창 프로필 메뉴에 에이전트 프로필 없음 |
| 7 | 맞음. 구글 로그인·동기화 단추 없음, 비밀번호·패스키 저장 제안과 자동 로그인 꺼짐, "Pegboard 정보", 어디에도 "조직에서 관리" 없음. 도움말 화면에 "업데이트 확인 중 오류" 줄이 있다(업데이트는 3c) |
| 8 | 맞음. 사람 창 위에 알림, 뜨기 전후 입력이 끊기지 않음, "다시 시작" → 데몬이 다시 뜸 |
| 9 | 맞음. 끄면 남은 프로세스와 임시 파일 없음 |

함께 본 것:
- 쿠키(`state`) 확인 창에도 "이 세션에서 계속 허용"이 있다. 설계대로다(그 선택을 업로드 폴더가 있을 때로 제한한 것은 업로드뿐). 체크리스트 3번에는 이 버튼이 빠져 있었다.
- 확인 창 버튼을 누르면 Pegboard가 앞 앱이 된다. 앱의 창을 누르면 그 앱이 앞으로 오는 맥의 보통 동작이고, 사람이 누른 다음의 일이라 초점 규칙(띄울 때 빼앗지 않는다)과 어긋나지 않는다.
- 데몬이 죽으면 에이전트 창이 닫히고, 다시 시작한 데몬에는 세션이 없다(F11의 남은 탭 정리, 3a부터의 동작).
- 체크리스트 3번의 "Esc로 거부"는 맞지 않는다. 확인 창은 초점을 받지 않으므로 키보드가 닿지 않는다. 버튼을 마우스로 누르도록 고쳤다.

#### 찾은 것

- **코어 API는 쓰기 쪽을 닫은 클라이언트에 답하지 않는다** [확인]. README에 처음 적은 예(`printf … | nc -U <소켓>`)는 `confirm.list`, `confirm.respond`, `confirm.subscribe` 모두 아무 답도 받지 못했다. `nc`는 입력이 끝나면 쓰기 쪽을 닫고(EOF), 서버는 답을 쓰기 전에 EOF를 보면 클라이언트가 떠난 것으로 보고 답을 버린다(`api.rs`, 전달 실패로 처리해 `session.create`의 세션을 치우는 2a 규칙). 구독 연결도 EOF에서 끝난다. 의도한 동작이라 코드는 두고, README의 예를 쓰기 쪽을 열어 두는 꼴(`{ printf …; sleep 1; } | nc -U`, 구독은 `cat`)로 고치고 이 규칙을 적었다. 고친 꼴로 실제 앱에 답해 확인했다.

## 3c단계 측정

### 3c 작업 6/7: 묶기·서명, 공증·DMG (2026-12-01, 개발 기기)

리허설 빌드(`release.sh canary 1 --feed rehearsal`, 작업 디렉터리 `target/release-pegboard/rehearsal-1/`, `SUFeedURL`은 `…/rehearsal/appcast.xml`)로 `PEGBOARD_RELEASE_TO=package`, 이어서 `PEGBOARD_RELEASE_FROM=notarize PEGBOARD_RELEASE_TO=dmg`. 아무것도 게시하지 않았다(`publish` 단계 없음, 깃허브 릴리스·`gh-pages` 손대지 않음). 배포 빌드 `out/Release`는 그대로였다(`build` 단계 ninja "no work to do", 8초).

| 항목 | 값 |
|---|---|
| `preflight` | 4초, PASS(키체인 창 없음) |
| `package` 전체 | 43초: `pegboard` 배포 빌드 16초(증분), 동봉물 다시 받기와 확인, cargo-about 고지 두 개, 서명 21번 35초(시작부터), 검증 |
| 앱 크기 | 568 MB |
| 서명한 Mach-O | 21개, 모두 같은 팀의 Developer ID, 보안 타임스탬프, 실행 파일 16개 모두 hardened runtime, 문제 0 |
| 앱 공증 | 올리기 23초 + 기다림 52초, `Accepted`, 로그 문제 0개 |
| DMG 공증 | 올리기 17초 + 기다림 69초, `Accepted`, 로그 문제 0개 |
| `notarize` / `dmg` 단계 | 89초 / 100초 |
| DMG | ULFO 186 MB, `Pegboard.app` + `Applications` 링크 |
| 다시 하기 | 같은 코드의 제출이 `Accepted`로 기록돼 있으면 다시 내지 않는다(실제로 다시 돌려 13초·6초, 새 제출 없음) |

- **서명 도구(설계 3절 A/B)**: B로 갔다. 트리의 `chrome/installer/mac/signing`(`sign_chrome.py`)은 `//chrome/installer/mac` 타깃이 만드는 `Pegboard Packaging/`에 들어가는데, 그 타깃은 이 빌드(`chrome` 타깃)에서 만들지 않는다. `release-sign.sh`가 `parts.py`의 부품 목록·옵션을 그대로 따른다: 안쪽 도우미·`app_mode_loader`·`web_app_shortcut_copier`(식별자 지정)·`chrome_crashpad_handler`는 `kill,library,restrict,runtime`, Renderer/GPU 도우미(Aperitif 짝 포함)는 `library` 없이 `allow-jit` 엔타이틀먼트, dylib 세 개와 프레임워크는 옵션 없음, 바깥 앱은 `kill,library,restrict,runtime` + `app-entitlements.plist`. 그 전에 Sparkle(`Autoupdate` → `Updater.app` → 프레임워크, `runtime`)과 `Helpers/agent-browser`, `Helpers/pegboard`(`runtime`, 엔타이틀먼트 없음). `--deep` 없음.
- **엔타이틀먼트**: Chromium 이름 빌드는 `app-entitlements.plist`만 쓴다(`app-entitlements-chrome.plist`는 `is_chrome_branded`에서만 합쳐진다). 그래서 뺀 키는 **없다**. 프로필이 필요한 키(`com.apple.application-identifier`, `keychain-access-groups`, `com.apple.developer.associated-domains.applinks.read-write`, `com.apple.developer.web-browser.public-key-credential`)는 그 크롬 전용 파일에만 있다: 패스키 플랫폼 인증기·기기 신뢰·결제 확인 키체인 그룹을 이 앱은 쓰지 못한다(설계 5절 위험 1, 156 확인). 남긴 것: 앱 `device.{audio-input,bluetooth,camera,print,usb}`, `personal-information.{location,photos-library}`, 도우미 `cs.allow-jit`. 목록 밖의 키가 트리 파일에 생기면 `release_check.py entitlements`가 멈춘다.
- **Sparkle**: 배포물(2.10.1)은 임시 서명이고 `Autoupdate`에 `com.apple.application-identifier = org.sparkle-project.Sparkle.Autoupdate`가 있다. 메타데이터를 보존하지 않고 다시 서명해 그 키를 버렸다(서명 뒤 엔타이틀먼트 비어 있음). 앱은 샌드박스가 아니므로 `XPCServices/`(Downloader, Installer)를 지웠다(Sparkle 문서가 허용). 서명 뒤 `Autoupdate`를 인자 없이 켜면 자기 코드로 종료 코드 1(실행 거부면 137). 참고: 이 개발 기기에서는 그 키를 보존한 사본도 종료 코드 1로 돌았다(바로 죽지 않음). 버리는 쪽이 공증·다른 기기에서 안전하므로 그대로 둔다.
- **`spctl`**: 공증 전 `rejected / source=Unnotarized Developer ID`, 스테이플 뒤 앱 `accepted / source=Notarized Developer ID`, DMG(`-t open --context context:primary-signature`) `accepted / source=Notarized Developer ID`. `stapler validate`는 둘 다 "The validate action worked!".
- **고지**: `Contents/Resources/Notices/`에 `Pegboard-LICENSE.txt`, `Pegboard-crates.txt`(크레이트 119개, 라이선스 본문 55개), `agent-browser/`(꾸러미 라이선스 파일 + `rust-crates.txt`: 태그 v0.42.0 커밋의 `Cargo.lock`, 크레이트 235개), `Sparkle/LICENSE`, `README.txt`. 실행 파일이 이름을 가진 crates.io 크레이트(`pegboard` 40개, agent-browser 88개)가 모두 목록에 있다. cargo-about 0.9.2(mise로 고정).
- `Helpers/pegboard --version` = `pegboard 156.0.8078.109-pb.1`(서명 전과 뒤), 실행 파일에 `/Users/` 문자열 없음(`--remap-path-prefix`). 브라우저 프레임워크에 `PEGBOARD_TEST_DIALOG_ANSWER` 없음.
- 공증 로그에서 고칠 것은 없었다(두 제출 모두 `issues` 없음).

### 3c 작업 9: Sparkle 업데이터 (2026-12-01)

`//pegboard/updater`(`updater.h`, `updater_mac.mm`, `sparkle_interface.h`, `BUILD.gn`)를 `MainParts::PostBrowserStart`에서 시작하고 `PostMainMessageLoopRun`에서 지운다. 업스트림 손 패치는 그대로다(`budget.sh`: 업스트림 파일 15개, 120줄, **증가 0줄**). 시험은 시험 기기의 GUI 세션에서 `PEGBOARD_DEV_SPARKLE=1 package-dev.sh`로 만든 개발 앱(시험 훅 빌드)으로 돌렸다.

- **읽기**: 앱의 `Contents/Frameworks/Sparkle.framework`를 `NSBundle` `loadAndReturnError:`로 읽고 `NSClassFromString(@"SPUStandardUpdaterController")`로 만든다(링크하지 않는다). `startingUpdater:NO`로 만든 뒤 `updater.startUpdater:`를 직접 불러, 실패하면 Sparkle의 "개발자에게 문의" 창 대신 로그(`start-failed`)를 남긴다. 시작 조건: 프레임워크가 있음, 명령줄에 `--user-data-dir` 없음(시험 훅 빌드의 `PEGBOARD_TEST_UPDATER=1`만 이 조건을 푼다), `Info.plist`에 `https://` `SUFeedURL`과 `SUPublicEDKey`.
- **[미확인] → 측정: 사용자 기본값의 `SUFeedURL`은 Sparkle 2가 읽는다.** Sparkle 2.10.1 소스(`SPUUpdater.m` `retrieveFeedURL:`, `SUHost objectForKey:`)는 사용자 기본값을 `Info.plist`보다 먼저 보고, 위임자의 `feedURLStringForUpdater:`를 그 둘보다 먼저 본다. 시험 기기에서 위임자가 `nil`을 돌려주게 한 변형 빌드는 `defaults write app.pegboard.browser SUFeedURL https://evil.invalid/appcast.xml` 뒤 피드가 `https://evil.invalid/appcast.xml`이 되었다. 그래서 설계의 "위임자 `feedURLStringForUpdater:`를 만들지 않는다"를 바꿨다: 위임자가 **앱 `Info.plist`의 `SUFeedURL`**(`objectForInfoDictionaryKey:`, 기본값을 보지 않음)을 언제나 돌려준다. 시작 전에 기본값의 키를 지우는 길(설계의 대안)은 시작 뒤에 다시 쓰면 막지 못해 쓰지 않았다. `SUPublicEDKey`, `SURequireSignedFeed`, `SUVerifyUpdateBeforeExtraction`은 Sparkle이 `Info.plist`에서만 읽고(`boolForInfoDictionaryKey:`), 내리기는 설치기(`SUPlainInstaller`)가 조건 없이 거부한다(2.10.1에는 `SUAllowsDowngrades`가 없다). 기본값으로 바뀌는 것은 확인 주기·자동 확인·자동 받기(사용자 설정)뿐이다.
- **[미확인] → 측정: 앱 메뉴는 다시 만들어지지 않는다.** 156의 `chrome::BuildMainMenu`는 `ChromeBrowserMainPartsMac::PreCreateThreads`에서 한 번 불리고(`PostBrowserStart`보다 앞), 트리에서 `mainMenu`를 바꾸는 곳은 그것과 시험뿐이다. 시험 기록: 시작 때와 8초 뒤(첫 창이 뜬 뒤) 모두 "Pegboard 정보" 아래 두 항목이 있고 `NSApp.mainMenu`가 같은 객체다(`sameMainMenu: true`).
- **메뉴**: "Pegboard 정보" 아래 "업데이트 확인…"(대상 `SPUStandardUpdaterController`, `checkForUpdates:`, Sparkle의 `validateMenuItem:`이 진행 중이면 끈다), "업데이트 채널" ▸ "안정"/"카나리"(고른 것에 체크). 제목은 데몬 알림처럼 한국어 하나다. 고르면 사용자 기본값 `PegboardUpdateChannel`을 `stable`/`canary`로 쓰고, 위임자 `allowedChannelsForUpdater:`가 `canary`일 때만 `{"canary"}`(아니면 빈 집합 = 기본 채널만).
- **다시 시작 뒤 세션 복원**: 위임자 `updaterWillRelaunchApplication:`가 Local State의 `was.restarted`(`prefs::kWasRestarted`)를 켜고 `CommitPendingWrite`한다. 설계는 "`chrome::AttemptRestart`가 켜는 값"이라고만 했는데, 그 함수는 `restart.last.session.on.shutdown`도 켜고 그 값은 종료 마지막에 브라우저가 **자기를 다시 띄우게** 한다(`browser_shutdown::ShutdownPostThreadsStop`). Sparkle도 새 앱을 띄우므로 두 번 뜨거나 설치와 겹친다. 그래서 다음 시작의 세션 복원을 정하는 `was.restarted`만 켠다(`StartupBrowserCreator::WasRestarted` → `SessionStartupPref::LAST`). 실제 탭 복원은 작업 14의 왕복이 본다.
- **보안 검토 뒤(작업 9 검토)**: 채널은 앱의 영구 영역(`persistentDomainForName:`)에서만 읽는다(명령줄의 `-PegboardUpdateChannel canary`, 즉 인자 영역은 무시, 시험 `channel_from_the_command_line_is_ignored`). 채널을 바꾸면 `resetUpdateCycle`로 다음 예정 확인이 새 채널을 쓴다. 남는 것 둘: (1) `was.restarted`는 Sparkle이 종료를 시작한 뒤 Chromium이 종료 자체를 받기 전에 취소되면(예: 종료 확인 창) 남을 수 있다. Chromium의 종료 취소(`SetTryingToQuit(false)`)는 그 값을 지우지만 그 전 단계에서 멈추면 지우지 않는다. 그러면 다음 보통 시작 한 번이 지난 세션을 복원한다(해는 그뿐). (2) `--user-data-dir` 판정은 명령줄 스위치만 본다. 정책 `UserDataDir`로 다른 디렉터리를 쓰는 인스턴스는 업데이터가 선다. 피드와 키가 `Info.plist`에 고정이라 그 인스턴스도 같은 검증을 거친 업데이트만 받으므로 해가 없다고 본다.
- **종료**: `~Updater`는 메뉴 항목을 빼고 Sparkle 객체를 놓는다. 종료 때 설치는 Sparkle의 설치기(`Autoupdate`)가 앱 프로세스의 끝을 기다려 하므로(설치기는 설치가 시작된 뒤에는 연결이 끊겨도 계속한다, `AppInstaller.m`) 앱 안에서 할 일이 없다. 실제로는 작업 14가 본다.
- **시험 훅**(시험 훅 빌드에만, `//pegboard/ui/test_hooks`): `PEGBOARD_TEST_UPDATER`, `PEGBOARD_TEST_UPDATER_LOG`, `PEGBOARD_TEST_UPDATER_RELAUNCH`, 계획에 없던 `PEGBOARD_TEST_UPDATER_CHOOSE=<stable|canary>`(채널 메뉴 항목의 동작을 `performActionForItemAtIndex:`로 누른다. 메뉴를 누르는 길 그대로를 시험하려고). 배포 빌드(`out/Release`)의 브라우저 프레임워크에 `PEGBOARD_TEST_UPDATER` 문자열 0개(개발 빌드 1개).

| 시험(`e2e_updater`, 시험 기기) | 결과 | 변형(한 빌드에 넷을 함께 넣음) → 결과 |
|---|---|---|
| `updater_starts_with_sparkle_and_reads_the_plist` | PASS | (변형 빌드에서도 PASS: 넷 중 어느 것도 이 시험의 값을 바꾸지 않는다) |
| `no_updater_with_a_user_data_dir` | PASS | `--user-data-dir` 검사를 끔 → FAIL(`started: true`) |
| `no_updater_without_sparkle` | PASS(데몬이 답함) | 해당 없음, PASS |
| `user_defaults_feed_url_is_ignored` | PASS | 위임자가 `nil` → FAIL(피드 `https://evil.invalid/appcast.xml`) |
| `channel_menu_sets_the_default_and_the_channels` | PASS | 채널 위임자가 언제나 `{"canary"}` → FAIL(첫 시작 `["canary"]`) |
| `relaunch_sets_session_restore` | PASS | `was.restarted` 쓰기를 뺌 → FAIL(`false`) |

- 6개 53초(검토 반영 뒤 7개 59초, 인자 영역 변형은 `channel_from_the_command_line_is_ignored` FAIL). 퇴행으로 같은 앱(Sparkle 있음)의 `e2e_bootstrap` 13개 PASS(74초): 시험 실행은 `--user-data-dir`가 있어 업데이터가 서지 않는다.
- 빌드(작업 기기, `-j 8`): 새 `//pegboard/updater` 첫 증분 41초, 변형 증분 약 40초, `PEGBOARD_APPLY_FORCE=1 apply.sh` 뒤 개발 2분 31초, 배포 2분 40초.

### 3c 작업 10: 도움말 화면의 업데이트 줄 (2026-12-01)

- 원인: 맥의 `VersionUpdaterMac`은 Chromium 업데이터(`//chrome/browser/updater`)로 확인한다. Chromium 이름 빌드는 `enable_updater = false`라 `updater_no_updater.cc`가 언제나 `kUpdateError`를 돌려주고, 화면은 "업데이트를 확인하는 동안 오류가 발생했습니다. 0(오류 코드: 0)" / "An error occurred while checking for updates"를 보였다(시험 기기에서 고치기 전 두 시험 모두 FAIL로 확인).
- 설계 4.7의 (1)은 없다: 상태를 "사용 안 함"(`DISABLED`, 화면이 줄을 숨김)으로 만드는 스위치·정책·빌드 인자가 맥에는 없다. 정책으로 끄는 길(`DISABLED_BY_ADMIN`)은 업데이터가 돌려주는 오류 코드로만 생기고, `enable_updater`를 바꿔도 같은 오류다.
- (2): `pegboard-about-update.patch`가 `VersionUpdater::Create`(맥)를 `pegboard::CreateDisabledVersionUpdater()`(`//pegboard/updater/version_updater_disabled.{h,cc}`, 모든 확인에 `DISABLED`)로 바꾼다. 업스트림 `version_updater_mac.mm` +3 −1, `help/BUILD.gn` +1, **5줄**(목표 10줄 이하). `budget.sh`: 업스트림 파일 17개, +100 −25, 125줄.
- 시험(`e2e_branding`, 시험 기기): `help_page_has_no_update_error_in_{korean,english}` 고치기 전 FAIL, 고친 뒤 PASS, `e2e_branding` 전체 8개 PASS. 시험 기기(macOS 12)에서는 화면에 Chromium의 "향후 업데이트를 받으려면 macOS 13 이상이 필요합니다" 안내가 남는다(오래된 OS 알림, 업데이트 상태 줄과 별개).

### 3c 작업 11: 확인 창의 버튼 모양, 배포 빌드의 데몬 환경 (2026-12-01)

- 원인(3b 손 확인에서 기본 버튼도 잠김도 안 보였다): 맥의 views는 활성이 아닌 창(그리고 그 부모도 활성이 아님)의 버튼을 상태와 상관없이 **흐리게(disabled)** 그린다(`LabelButton::GetVisualState`, `PlatformStyle::kInactiveWidgetControlsAppearDisabled`). 확인 창은 키 창이 되지 않으므로 사람이 다른 앱에 있으면 버튼이 언제나 잠긴 것처럼 같은 모양이었다. 또 맥에서는 취소 버튼이 기본 버튼이 될 수 없어(`kDialogDefaultButtonCanBeCancel = false`) 거부가 허용과 같은 `tonal` 모양이었다.
- 고침: 버튼마다 `SetAppearDisabledInInactiveWidget(false)`(자기 상태대로: 잠긴 동안만 흐림), 거부에 `SetButtonStyle(kCancel, kProminent)`. 데몬 포기 알림(닫기 기본, 다시 시작 잠금)도 같은 문제라 같이 고쳤다(공용 `//pegboard/ui/button_look`). 맥 규칙대로 거부의 `IsDefault`는 여전히 거짓이다: Return은 아무 버튼도 누르지 않고, Esc와 클릭이 거부를 누른다(3b와 같음).
- 시험 훅 기록: `confirm_shown`에 `defaultButtonStyle`, `defaultButtonIsDefault`, `buttonsLookLocked`, `paintsAsActive`, 새 줄 `confirm_unlocked`에 `buttonsLookUnlocked`; 알림의 `daemon_stopped`에 `buttonsLook`(각 버튼의 `style`, `enabled`, `visualState`).
- 시험(시험 기기): `e2e_confirm` 23개(새 `deny_is_drawn_as_the_default_button`, `locked_buttons_look_locked`), `e2e_bootstrap` 13개(알림 모양 단언 추가), `e2e_branding` 8개 PASS. `locked_buttons_look_locked`는 Finder를 앞에 두어 창이 활성이 아닌 경우(`paintsAsActive: false`)를 본다.
- 변형(고치기 전 모양): 거부 강조 지정 제거 → `deny_is_drawn_as_the_default_button` FAIL(거부 `tonal`, 허용과 같음). 버튼의 비활성 창 흐림 해제 제거 → `locked_buttons_look_locked` FAIL(잠금이 풀린 뒤에도 세 버튼 `visualState: disabled`). 처음 시험은 창이 활성인 채 돌아 이 변형을 못 잡았고, 그래서 Finder 활성화와 `paintsAsActive` 단언을 더했다.
- `DaemonEnvironment`: `!BUILDFLAG(PEGBOARD_TEST_HOOKS)`이면 브라우저 환경과 상관없이 `PEGBOARD_TEST_HOOKS`와 모든 `PEGBOARD_TEST_*`를 데몬 환경에서 지운다. 시험 기기에서 `out/Release` 앱(임시 서명)을 `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_IDLE_SECS=1 PEGBOARD_TEST_DIALOG_ANSWER=*=approve`로 켜고 `ps eww`: 브라우저에는 넷 다 있고 데몬에는 `PEGBOARD_HOME`, `PEGBOARD_AGENT_BROWSER`뿐. 개발 빌드는 그대로 넘긴다. 변형(그 `#if` 제거한 배포 빌드) → 데몬에 넷 다 넘어감. 정식 시험(`a_release_launcher_passes_no_test_env`)은 작업 12.
- 빌드(`-j 8`): 작업 10 패치 뒤 개발 3분 4초(트리 다시 쓰기 포함), 작업 11 증분 26~70초, 배포 증분 2분 58초. 마지막 `PEGBOARD_APPLY_FORCE=1 apply.sh` 뒤 개발 2분 26초, 배포 2분 20초. 배포 프레임워크에 시험 훅의 환경 변수 이름(`PEGBOARD_TEST_UPDATER`, `PEGBOARD_TEST_DIALOG_ANSWER`) 0개. 기록 줄의 필드 이름(`buttonsLook` 등)은 남는다: 기록 코드는 배포 빌드에서 언제나 거짓인 `test_hooks::Enabled()` 뒤에 있어 돌지 않는다(3b의 `keyWindowProfileBefore`와 같다). `PEGBOARD_TEST_` 한 개는 `DaemonEnvironment`가 지울 이름을 찾는 접두사다.

### 3c 작업 12: 서명·공증한 배포 빌드의 측정 (2026-12-01)

배포 빌드는 운영 피드로 `PEGBOARD_RELEASE_TO=dmg release.sh canary 1`(게시하지 않음, `N=1`은 나중에 다시 쓸 수 있다). `preflight` 4초, `build` 8초(ninja 할 일 없음), `package` 26초, `notarize` 82초(앱 공증 Accepted), `dmg` 92초(DMG 공증 Accepted), DMG 186 MB, 앱 568 MB. 시험 기기에는 DMG를 옮겨(SHA-256 확인) `/Applications/Pegboard.app`에 설치했다: `spctl` `accepted / source=Notarized Developer ID`, `codesign --verify --strict --deep` 통과. 키체인 측정을 위해 같은 Chromium으로 `N=2`도 `package`까지만 묶었다(서명만, 공증 없음). 두 판의 지정 요구 사항(`codesign -d -r -`)은 같다: 식별자와 Developer ID 팀(`certificate leaf[subject.OU]`).

| 항목 | 결과 |
|---|---|
| 배포 실행 파일의 시험 훅 이름 | 브라우저 프레임워크·`Helpers/pegboard`·agent-browser·`MacOS/Pegboard`에 `PEGBOARD_TEST_<이름>` 0개. 프레임워크의 `PEGBOARD_TEST_` 접두사 하나는 데몬 환경에서 지울 이름을 찾는 것 |
| Sparkle(보통 실행, hardened runtime) | `lsof`에 `Sparkle.framework/Versions/B/Sparkle`, 크롬 로그에 "Sparkle did not start" 없음, Sparkle os_log에 시작 실패 없음. 시작한 업데이터가 실제 피드(`https://<소유자>.github.io/<저장소>/appcast.xml`)를 받으러 갔고 404(아직 appcast 없음)를 기록했다: 라이브러리 검증을 지나 읽혔고 설정 확인(`startUpdater:`)도 지났다. 앱 메뉴를 System Events로 읽는 것은 손쉬운 사용 권한 창에 막혀 하지 못했다(메뉴는 작업 9의 시험 훅 시험이 본다) |
| 데몬(보통 실행) | 새 기본 홈 `Pegboard Agent`의 데몬이 `version 156.0.8078.109-pb.1`로 답함 |
| 코드 서명 사본(4b) | 실행 중 `…/X/app.pegboard.browser.code_sign_clone`에 568 MB. 종료(Apple 이벤트 quit, ⌘Q와 같은 `terminate:`) 뒤 브라우저·데몬 끝, 사본 내용은 지워지고 **빈 디렉터리 하나(0 B)**가 남는다 |
| 홈 옮기기(사본) | 시험 기기의 옛 기본 디렉터리 사본(짧은 임시 `HOME`)에서 `pegboard session list` 한 번: `recordings, chrome, agent-browser-home, daemon.log`가 `Pegboard Agent`(0700)로 옮겨짐, 브라우저 항목(`Default`, `Local State`, `Crashpad`)은 그대로, 안내 파일과 `daemon.log` 줄. 두 번째 실행은 아무것도 하지 않음. 옛 홈의 `agent-browser.json`, `downloads`(데몬이 다시 만드는 것)는 그때 코드에서 옮기지 않고 지웠다(이 측정의 목록에는 빠져 있었다). 측정 뒤 고침: 둘도 `LEGACY_ENTRIES`로 옮기고, 그 자리가 심볼릭 링크면 옮기지 않고 링크만 지운다(따라가지 않음, 시험 `migration_moves_remade_entries_and_drops_links_in_their_place`) |
| `e2e_release` | 5개 모두 PASS(102초): 공증·버전·데몬 버전, 확인 창 자동 답 훅 없음(60초 뒤 `timed_out`, 2초 시험 훅 무시, 기록 파일 없음), 데몬 환경에 `PEGBOARD_TEST_*` 없음(`PEGBOARD_HOME`, `PEGBOARD_AGENT_BROWSER`만, `IDLE_SECS=1`에도 세션 유지), 로컬 시험 서버와 인터넷 페이지 열림·사설 주소 `10.255.255.1` 거부("private network address"), 고지 다섯 항목 |
| `e2e_release` 변형 | 같은 묶음을 시험 훅 빌드(개발 앱)에 돌리면 5개 중 4개 FAIL: 데몬 환경에 `PEGBOARD_TEST_*` 일곱, 확인이 2초 시험 훅으로 끝남, `spctl` rejected, 고지 없음 |
| `AperitifHelpers`(R14) | 서명한 배포 앱을 `--enable-features=AperitifHelpers`로 켜고 세션으로 `https://example.com/`을 열었다: 제목 "Example Domain", `Pegboard Helper (Aperitif)` 3개와 `(Aperitif Renderer)` 7개가 돌았고 `aperitif: Failed to initialize sandbox`는 0번. 3a의 실패(개발 빌드, 임시 서명, 실험 묶음이 켠 것)는 서명한 배포 빌드에서는 나지 않는다. `disable_fieldtrial_testing_config = true`는 그대로 둔다(설계 R14) |

#### 퇴행 (같은 커밋의 개발 앱, `package-dev.sh`)

포크 구성(`PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<앱> PEGBOARD_TEST_APP=<앱> cargo test -p pegboard-core --no-fail-fast -- --ignored --test-threads=1`)은 209개 통과, 23개 실패. 순정 구성(`cargo test --workspace --no-fail-fast -- --ignored --test-threads=1 --skip diag_`)은 366개 통과, 3개 실패. 실패는 모두 시험 환경 때문이었고, 다시 돌려 통과했다:

- 클립보드 18개(포크 15, 순정 2, MCP 1): 시험 기기에 원격 데스크톱(RustDesk) 연결이 있어 다른 기기의 클립보드가 시험 중에 들어왔다("system clipboard holds non-text data", "changed after the previous test's restore"). 다시: 포크 `e2e_clipboard` 20/20, 순정 `e2e_clipboard` 20/20, `e2e_mcp` 23/23.
- `e2e_link::download_behavior_fetch_and_screencast_are_per_session` 1개: 화면 송출을 멈춘 뒤 이미 오던 프레임 하나(타이밍). 다시: `e2e_link` 10/10.
- `e2e_updater` 7개: 포크 묶음에 Sparkle 없는 앱을 줬다(이 시험은 `PEGBOARD_DEV_SPARKLE=1` 앱을 요구하고 없으면 실패한다). Sparkle을 넣은 같은 커밋의 앱으로 다시: 7/7.

녹화가 명령에 더하는 시간(포크, 20쌍): 추가 중앙값 30~50ms(기준 60ms 이하), 가장 큰 값 80ms(기준 1초). 3b 끝(24~52ms, 최대 76ms)과 같은 수준.

#### 키체인(R15)과 ⌘Q의 코드 서명 사본: 사람이 할 일

시험 기기의 화면 앞에서 터미널로 `~/p3a-logs/t3c12-keychain.sh`를 돌린다(작업 12 단계 4, 4b). 스크립트가 단계마다 앱을 켜고, 사람은 키체인 창에 답하고(로그인 키체인 암호, "항상 허용") ⌘Q로 끈다. 기록은 `~/p3a-logs/t3c12/keychain.log`. 결과는 이 절에 더한다.

사람이 돌린 결과(2026-12-02, 시험 기기):

| 단계 | 키체인 창 |
|---|---|
| 1. 개발 빌드(임시 서명) 첫 보통 실행 | 떴다 |
| 2. 배포 `N=1` 첫 실행(개발 빌드가 쓴 항목이 있음) | 떴다, "항상 허용" |
| 3. 배포 `N=1` 다시 실행 | 없음 |
| 4. 항목을 지우고 배포 실행 | 없음(아래: 측정이 틀렸다) |
| 5. 같은 지정 요구 사항으로 `N=2`만 다시 서명한 앱으로 바꿔 끼움 | 없음 |

- **5단계(업데이트 뒤)는 성립한다**: 2단계의 "항상 허용"이 접근 목록에 배포 앱의 지정 요구 사항(식별자와 Developer ID 팀)을 넣었고, 같은 요구 사항의 `N=2`는 묻지 않았다(R15의 멈춤 조건에 걸리지 않음).
- **4단계는 무효**: 스크립트는 "Pegboard Safe Storage"를 지웠는데 그런 항목은 없다. Chromium 이름 빌드의 키체인 항목 이름은 소스에 박힌 **"Chromium Safe Storage"**(계정 "Chromium", `components/os_crypt/common/keychain_password_mac.mm`의 `kDefaultServiceName`, 크롬 브랜딩이 아니면 이 값)이고, 시험 기기에는 2026-11-17에 다른 Chromium 이름 브라우저(2b의 순정 구성이 띄운 것으로 보인다)가 만든 그 항목이 있었다. 그래서 4단계에서도 항목은 그대로였고, 1단계의 창은 그 기존 항목에 개발 빌드가 처음 접근해서 뜬 것이다. 항목을 게으르게 만드는지는 이 측정으로는 답이 없다(항목이 내내 있었다).
- **결정할 것(멈춤)**: Pegboard가 다른 Chromium 이름 브라우저와 같은 키체인 항목, 즉 같은 암호화 키를 쓴다. 그 항목에 접근이 허락된 다른 앱(예: 에이전트 쪽 Chromium 이름 브라우저)이 사람 프로필의 쿠키·비밀번호를 푸는 키를 읽을 수 있다는 뜻이다. 제안: 업스트림 두 줄(`kDefaultServiceName` "Pegboard Safe Storage", `kDefaultAccountName` "Pegboard")을 패치에 더하고 1~5단계를 다시 잰다. 지금까지의 개발 빌드 프로필은 새 키로 쿠키를 읽지 못하지만 배포 전이라 영향이 없다.
- **코드 서명 사본**: 기록의 "종료 뒤 사본 1개, 565M"은 남은 사본 하나가 1단계(개발 빌드 첫 실행, 00:11:19에 만들어짐)의 것이었다. 2~5단계의 배포 앱 사본은 모두 지워졌다(3단계 실행 중 두 개, 끝나면 다시 하나). 따로 다시 잰 네 번(배포·개발 × 데몬 있음·없음, 보통 종료)은 모두 브라우저가 끝나고 1초 안에 자기 사본을 지웠다(Chromium의 `--type=code-sign-clone-cleanup` 도우미). 1단계 사본이 남은 이유는 재현되지 않았다(그 종료도 정상 종료로 기록됨). 남더라도 그 디렉터리(`DIRHELPER_USER_LOCAL_TRANSLOCATION`, `/var/folders/…/X`)는 재부팅 때 비워지고, 사본은 APFS 복제라 `du`의 565M은 실제로 디스크를 그만큼 쓰지 않는다(공유 블록). 남은 사본은 지웠다.

#### 키체인 항목 이름 바꾸기(결정 뒤, 2026-12-02)

- `pegboard-keychain-name.patch`(업스트림 +2 −2, `components/os_crypt/common/keychain_password_mac.mm`): 항목은 서비스 "Pegboard Safe Storage", 계정 "Pegboard". 156에서 이 이름을 쓰는 곳은 `KeychainPassword` 하나이고 OSCrypt와 os_crypt_async의 키체인 키 공급자가 둘 다 그것을 쓴다(리눅스용 freedesktop 이름은 맥 빌드에 없다). 3c 손 패치 합계 +9줄(129줄, 목표 15줄 이하).
- `e2e_release::the_keychain_item_is_pegboards_own`: 배포 프레임워크에 "Pegboard Safe Storage"가 있고 "Chromium Safe Storage"가 없다. 시험 기기에서 새 `N=1`로 PASS, 이름을 바꾸기 전 앱으로 FAIL.
- 같은 커밋으로 `N=1`(서명·공증·DMG)과 `N=2`(`package`까지)를 다시 묶어 시험 기기에 설치했다. 키체인 1~5단계는 고친 스크립트(`docs/plans/phase3c-notes/keychain-check.sh`, 4단계가 Pegboard 항목만 지우고 쿠키를 쓰는 로컬 페이지를 연다)로 사람이 다시 잰다. 결과는 아래에 더한다.

다시 잰 결과(2026-12-02, 이름 바꾼 빌드, 시험 기기, 사람):

| 단계 | 키체인 창 | 항목 |
|---|---|---|
| 1. 개발 빌드(임시 서명) 첫 실행, Pegboard 항목 없음 | 없음 | 실행하자 생김 |
| 2. 배포 `N=1` 첫 실행(개발 빌드가 만든 항목) | 떴다, "항상 허용" | |
| 3. 배포 `N=1` 다시 실행 | 없음 | |
| 4. 항목을 지우고 배포 실행, 쿠키를 쓰는 로컬 페이지 | 없음 | 쿠키 전, 실행하자 생김 |
| 5. 같은 지정 요구 사항의 `N=2`로 바꿔 끼움(업데이트 흉내) | 없음 | |

- 항목은 게으르게 만들지 않는다: 브라우저가 시작하며(os_crypt_async 초기화) 없으면 만든다. 새 항목을 만드는 것은 묻지 않는다.
- 창은 다른 서명의 앱이 만든 항목을 처음 읽을 때만 뜬다(2단계: 개발 빌드가 만든 것을 배포 앱이). 사람이 처음부터 배포 앱만 쓰면 창이 없고(4단계와 같음), 업데이트 뒤에도 없다(5단계, R15 성립). 개발 빌드를 쓴 적 있는 기기에서는 첫 실행에 한 번 묻는다: README 첫 실행 안내에 적을 것(작업 14).
- 다른 Chromium 이름 브라우저의 "Chromium Safe Storage" 항목은 그대로였다(Pegboard는 읽지도 만들지도 않음).
- 매 종료(⌘Q) 뒤 코드 서명 사본 디렉터리는 비어 있었다(0개).

### 3c 작업 13: 리허설 — 나쁜 업데이트 (2026-12-02, 멈춤)

사용자 승인을 받아 리허설 프리릴리스 4개(`rehearsal-v156.0.8078.109-pb.2`~`pb.5`, 올린 자산의 SHA-256이 로컬 DMG와 같음)를 올리고, `gh-pages`의 `rehearsal/appcast.xml`을 경우마다 바꿔 푸시했다(`docs/plans/phase3c-notes/rehearsal.sh`). 시험 기기에는 리허설 앱 `R1`(`N=1`, 리허설 피드·리허설 키, 공증)을 설치하고 Sparkle의 자동 확인으로 재었다(`rehearsal-check.sh`: 마지막 확인 시각만 이틀 전으로, 보통 실행 90초, 종료, 45초 뒤 설치된 판).

| 경우 | 결과 | Sparkle 기록 |
|---|---|---|
| wrongkey: `N=2` DMG의 EdDSA가 다른 키(운영 키) | **거부**, 8078.109.1 그대로 | 피드 서명은 맞음("EdDSA signature is correct for appcast"). 업데이트에 "EdDSA signature does not match", Apple 코드 서명으로 대신 검증하려다 "the public key shipped with the update doesn't match the signature" → "Update validation was a failure" |
| adhoc: `N=3`, EdDSA는 맞고 안의 앱은 임시 서명 | **설치됨**(종료 뒤 8078.109.3, `codesign`: `Signature=adhoc`, 팀 없음) | "EdDSA signature is correct for appcast", "EdDSA signature is correct for update", 거부 없음 |
| lower: 항목의 `sparkle:version` 8078.109.0(맞는 서명, enclosure는 `N=5` DMG) | **업데이트로 보지 않음**, 8078.109.1 그대로 | "EdDSA signature is correct for appcast"뿐, 내려받기 없음 |
| badfeed: 맞는 `N=4` 항목, 서명 뒤 피드의 한 글자를 고침 | **거부**, 8078.109.1 그대로 | "EdDSA signature does not match. Data of the appcast being checked is different than data that has been signed", "The update feed is improperly signed and could not be validated" |
| good: 맞는 `N=5`(모두 맞음, Developer ID·공증) | **설치됨**(대조): 내려받아 두었다가 종료 때 설치, 8078.109.5, `spctl` "Notarized Developer ID" | "EdDSA signature is correct for appcast", "EdDSA signature is correct for update" |

- **원인(Sparkle 2.10.1 `SUUpdateValidator.m`)**: Sparkle 2는 "EdDSA가 맞거나, 또는 Apple 코드 서명이 옛 앱과 맞거나" 둘 중 하나면 받아들인다(키 바꾸기를 위한 설계, `validateUpdateForHost`: `if (passedDSACheck || passedCodeSigning) return YES`). `SUVerifyUpdateBeforeExtraction`으로 미리 검증한 경로는 새 앱의 코드 서명이 *유효한지*만 보고(임시 서명도 유효), 옛 앱과 같은 팀인지는 보지 않는다. 그래서 설계 2절의 실패 조건("맞는 EdDSA에 임시 서명 앱을 받아들인다")과 설계 8절의 "팀 서명 확인이 둘째 벽"은 Sparkle 2에서 성립하지 않는다: **EdDSA 비밀 키 하나가 업데이트의 유일한 신뢰 근거**다.
- **결정(사용자, 2026-12-02)**: EdDSA 비밀 키를 업데이트의 유일한 신뢰 근거로 받아들인다. 설계 2절·8절, 계획 작업 13의 기대(adhoc은 "설치된다"), `browser/release/README.md` "업데이트 키 보관"(보관 규칙, 잃었을 때, 새었을 때의 키 바꾸기 절차), architecture.md 위험 4를 고쳤다. 남은 세 경우(lower, badfeed, good)는 같은 승인 범위로 `pb.4`, `pb.5` 프리릴리스만 다시 올려 이어서 재었다.
- 정리(두 번 모두): `rehearsal.sh clean`으로 리허설 프리릴리스와 태그를 지우고 `gh-pages`에서 `rehearsal/`을 지웠다(운영 `appcast.xml`과 다른 릴리스는 손대지 않음). 시험 기기의 임시 서명 앱(켜지 않았다)과 Sparkle 내려받기 캐시를 지우고, `/Applications`를 운영 `N=2`로, 앱 기본값을 시험 전으로 되돌렸다.
- 그 사이 한 번 시험 기기로의 SSH가 "REMOTE HOST IDENTIFICATION HAS CHANGED"(다른 ED25519 키)로 거부되었다. 몇 분 뒤 같은 이름이 원래 키로 다시 확인되어(엄격한 확인 그대로) 이어 갔다. 그 순간 이름이 다른 호스트로 풀렸던 것으로 보인다.
- 두 번째 묶음 뒤에도 정리했다: 프리릴리스 `pb.4`, `pb.5`와 태그 삭제(`gh release list` 비어 있음, 원격 리허설 태그 0), `gh-pages`는 `index.html`만, 시험 기기는 운영 `N=2`(운영 피드)와 시험 전 앱 기본값, Sparkle 캐시 삭제. 두 번째 묶음에서는 SSH 호스트 키 문제가 다시 나지 않았다(엄격한 확인으로 접속).
- 다섯 경우 종합: 다른 키의 EdDSA, 낮은 버전, 서명이 틀린 피드는 받아들이지 않았고, 모두 맞는 업데이트는 같은 앱이 설치했다(검증이 꺼져서 통과한 것이 아님). 맞는 EdDSA에 임시 서명한 앱은 설치되며, 이는 문서화한 신뢰 모델(EdDSA 키 하나)이다.

### 3c 작업 14: 첫 canary, 업데이트 왕복, stable (2026-12-02)

현재 HEAD(기록 재작성 뒤)에서 운영 피드의 `N=1`, `2`, `3`을 서명·공증·DMG까지 만들고(`build`는 할 일 없음 7~8초, `package` 35~38초, 앱 공증 99~118초, DMG 단계 112~115초), 사용자 승인을 받아 하나씩 냈다. 왕복은 계획의 시험 기기가 아니라 **개발 기기**에서 했다: 사용자가 릴리스 페이지에서 받아 개발 기기에 설치했고, 그대로 이어 가기로 했다(사용자 선택). 그래서 사용자의 실제 기본 프로필이 업데이트를 겪었다.

| 릴리스 | DMG | SHA-256 | `publish` |
|---|---|---|---|
| `v156.0.8078.109-pb.1` | 195,523,978 B | `65eff2f8…88caa2` | 96초(Pages 45초) |
| `v156.0.8078.109-pb.2` | 195,509,273 B | `ce2c6bf0…58c7ca` | 104초(Pages 46초) |
| `v156.0.8078.109-pb.3` | 195,501,074 B | `4f27a131…c8e77a` | 87초(Pages 46초) |
| `stable 3` | | 같은 바이트 확인 | 60초(Pages 45초) |

매번 내보내진 `appcast.xml`을 다시 받아 푸시한 파일과 바이트가 같고 `appcast.py check --signed`가 통과하는 것을 봤다. 마지막 피드: `highest n=3`, 항목 `8078.109.3`(채널 표시 없음 = stable), `.2`, `.1`(canary). 릴리스 `pb.3`은 정식·Latest, `pb.1`, `pb.2`는 프리릴리스.

| 확인 | 결과 |
|---|---|
| 설치 경로 | Chrome으로 받은 DMG(격리 속성) → `/Applications`. `spctl` "Notarized Developer ID". 사용자는 다른 경고를 보지 못했다 |
| 첫 실행 키체인 | 항목 `Pegboard Safe Storage`(계정 `Pegboard`)를 첫 실행 때 새로 만들었다(02:07:49Z). 창 없음 |
| CLI | `~/.local/bin/pegboard` → `Contents/Helpers/pegboard`(이미 `PATH`, sudo 없음). `pegboard --version`, `browser status`가 `pb.1` |
| 사람이 고르는 업데이트(`pb.1` → `pb.2`) | "업데이트 확인…" → 설치 후 다시 시작. 옛 브라우저 끝 → 새 브라우저 14:53:00, 데몬 `pb.2` 14:53:03(3초). 종료 코드 4 없음. 세션 만들기와 `example.com` 열기 성공. 키체인 수정 시각 그대로, 사용자도 창을 보지 못함. 북마크 그대로, 쿠키 27→24(빠진 3개는 업데이트 전에 이미 만료). 탭: 끄기 직전 세션의 열린 탭 하나(`chrome://password-manager/passwords`)가 새 세션의 첫 기록으로 복원됨(세션 파일의 명령을 읽어 비교) |
| 자동 업데이트(`pb.2` → `pb.3`) | `SULastCheckTime`을 이틀 전으로 두고 사용자가 Cmd-Q 후 다시 켬(15:02:07) → 조용히 내려받음 → 15:02:35 종료 때 설치 → 15:02:37 `8078.109.3`, 데몬 `pb.3` 3초. 다시 껐다 켜도(15:05:21) 데몬 2초. 탭: 창 둘(설정 창, 탭 셋)이 두 번의 실행 모두 복원됨. 사용자도 눈으로 확인 |
| stable 뒤 채널 바꾸기 | 앱 메뉴 → 업데이트 채널 → 안정(`PegboardUpdateChannel = stable`, 영구 기본값) → "업데이트 확인…"이 최신이라고 답함. `8078.109.3` 그대로 |
| 코드 서명 사본 | 매번 끈 판의 사본이 지워지고 실행 중인 판의 것 하나만 남음 |

- **버전 표시**: 사용자가 About 화면에서 `156.0.8078.109(개발자 빌드)`만 보고 업데이트가 됐는지 알 수 없었다. 판정은 `CFBundleVersion`, `PegboardVersion`, 실행 중인 프로세스 시작 시각, 데몬 판으로 했다. `-pb.<N>`과 "공식 빌드" 표시, 로고는 canary 4의 후속(설계 10절).
- 데몬 로그에 종료 때 한 줄 "setting the download policy (or clipboard denial) again failed: the browser connection has ended"가 있다(브라우저가 끝나는 순간의 무해한 실패).
- 기록 재작성: 게시 전에 `main..phase3c-release`의 커밋 47개에서 `browser/scripts/__pycache__`를 지웠다(`git filter-branch --index-filter`). 옛 HEAD와 새 HEAD의 트리는 같고(`.pyc`는 이미 인덱스에서 빠져 있었다), 남은 `/Users/` 줄은 문서의 일반 설명과 시험의 가짜 경로뿐이다. 옛 머리는 로컬 브랜치로 남겼다.
- 측정 중 시험 기기에 12월 1일 퇴행 시험이 남긴 `agent-browser` 고아 프로세스 46개가 있어 지웠다(작업 12 정리에서 놓침).
- 패치 예산(`budget.sh`): 손 패치 업스트림 파일 18개, +102 −27, 129줄(3b 끝 120줄에서 +9). `//pegboard` 3c 변경 +934 −24(파일 20개). 배포 빌드 빈 상태(작업 3): 2시간 2분에 컴파일 오류(배포 빌드에서 쓰지 않는 상수)로 멈춘 뒤 고쳐 이어서 25분 27초, 합해 약 2시간 28분. `out/Release` 7.3 GB.

## 3d단계 측정

### 3d 작업 1: 버전 표시와 로고 (2026-12-02, `156.0.8078.109` 트리)

- `pegboard-version-ui.patch`: `version_ui.cc`의 네 자리(판 두 곳, 공식 여부 두 곳)와 `#include` 한 줄, `BUILD.gn`의 의존 한 줄. +6 −4, 10줄. `budget.sh`: 손 패치 업스트림 파일 20개, +108 −31, **139줄**(3c 끝 129줄에서 +10). 생성 커밋은 파일 179개(문자열 165 + 로고 PNG 14), 줄 수 그대로(그림은 줄로 세지 않는다).
- `//pegboard/common:product_version`: 앱 `Info.plist`의 `PegboardVersion`을 `OuterBundle`에서 한 번 읽고, `<1~6자리 숫자 넷>-pb.<1~6자리 숫자>` 꼴일 때만 쓴다.
- 로고 파일(트리의 `theme_resources.grd`, `version_ui_scaled_resources.grdp`에서 정함, 100%·200% 각각): `chrome/app/theme/default_*_percent/chromium/`의 `product_logo_32`(도움말 화면 `chrome://theme/current-channel-logo` = `IDR_PRODUCT_LOGO_32`, 32/64px), `product_logo_16`(16/32), `product_logo_name_22`와 `_white`(97×22/194×44), `components/resources/default_*_percent/chromium/`의 `product_logo`와 `_white`(`chrome://version`의 `IDR_PRODUCT_LOGO`, 어두운 화면이면 흰 것, 171×32/342×64), `favicon_product`(16/32). 정사각 아이콘은 `icon.swift`의 앱 아이콘과 같은 그림이다(옛 스크립트와 16·32·64·1024px 출력이 바이트까지 같음). 설정 화면 왼쪽 위와 메뉴의 단색 로고는 SVG(`chrome://resources/images/chrome_logo_dark.svg`)라 이번에 바꾸지 않았다.
- 증분 빌드(떼어 돌림, `-j 8`): `apply.sh` 22초, 개발 2분 29초, 배포 2분 28초. 변형마다 `product_version.cc` 한 줄을 바꾼 개발 빌드는 26초.
- 시험 기기 `e2e_branding`(시험 훅 개발 앱, Sparkle 포함): 13/13 통과. 새 시험 다섯: `dev_build_says_developer_build`, `release_plist_shows_the_release_version`(APFS 사본에 `PegboardVersion=<판>-pb.99`, 임시 서명; 한국어·영어), `a_malformed_plist_version_is_ignored`(`evil<b>`, 꼬리 뒤 글, 빈 번호, 숫자 다섯), `user_agent_is_unchanged`, `about_logo_is_pegboards`(제공된 그림과 커밋한 PNG를 같은 페이지에서 그려 픽셀 비교, 시험 기기는 1배 화면·어두운 모양이라 `current-channel-logo@1x`와 `IDR_PRODUCT_LOGO_WHITE`가 골라짐, 다른 픽셀 0).
- 변형(시험 기기, 각각 다시 빌드): `VersionForUi`가 언제나 업스트림 값 + 생성 커밋의 로고 14개를 Chromium 것으로 되돌림 → `release_plist_shows_the_release_version`, `about_logo_is_pegboards` 실패(나머지 11 통과). `IsOfficialForUi`가 언제나 참 → `dev_build_says_developer_build`, `a_malformed_plist_version_is_ignored` 실패. 꼴 검사를 빈 값 아님으로 약하게 → `a_malformed_plist_version_is_ignored`만 실패. `copy-webui-logos.py`의 검사 제거 → 파이썬 시험 4개 실패, 크기 검사 제거 → `test_logo_copy_fails_on_a_size_mismatch` 실패, 복사 제거 → `test_logo_copy_replaces_only_listed_files` 실패.
- 화면(시험 기기, 배포 꼴 사본, 한국어): 도움말 화면 "Pegboard" 옆에 Pegboard 아이콘, "버전 156.0.8078.109-pb.99(공식 빌드) (arm64)". `chrome://version` 오른쪽 위에 아이콘과 "Pegboard" 글자, "156.0.8078.109-pb.99 (공식 빌드) (arm64)". 개발 앱은 "(개발자 빌드)". 사용자 에이전트는 둘 다 `Chrome/156.0.0.0`.
- 시험에서 겪은 것: 이미지 문서에서 `Image.decode()`가 끝나지 않아 `onload`로 기다린다. `chrome://version`의 글은 "( 공식 빌드 )"처럼 노드가 나뉘어 괄호째로 찾지 않는다. 도움말 화면 글에 보이지 않는 macOS 12 지원 종료 문구가 DOM에 있다(업스트림의 숨은 요소, 화면에는 없음).

### 3d 작업 2: Chromium `156.0.8078.129`로 손으로 옮기기 (2026-12-02, 기준 측정)

- 대상: chromiumdash `fetch_releases`(Extended, Mac)와 VersionHistory(mac/extended) 모두 가장 새 판이 `156.0.8078.129`(12-01 19:43 UTC, 25% 배포, 나머지 75%는 `.114`). `git ls-remote`의 태그 커밋 `1a2e4e6fe632…`이 chromiumdash `hashes.chromium`과 같다. 태그 `.142`, `.143`도 있지만 Extended(맥) 목록에는 없다(그 판들은 고르지 않는다).
- 미리 보기(빌드 없이, 설계 5.3의 3번을 손으로): 태그만 받기(`git fetch --depth 1`) 8초. 임시 인덱스에 새 태그 읽기 0.9초, 패치 8개 모두 `git apply --cached --3way`로 깨끗이(각 0.33~0.41초, 합 약 4초).
- `.109`→`.129` 차이: 파일 905개(그중 절반 넘게 `infra/config/generated`), `DEPS`의 v8, skia, angle, dawn, libvpx 등 7줄, `chrome/VERSION`.
- `fetch.sh`(태그로 옮기기 + `gclient sync -D`, 다시 시도 없음) **55초**, 디스크 +0.6 GiB. `PEGBOARD_APPLY_FORCE=1 apply.sh` **21초**, 충돌 0, 3-way로 떨어진 패치 0. 패치 파일은 바꾸지 않았다(`export.sh` 불필요). `budget.sh` 그대로 139줄.
- **개발 빌드 1시간 39분 10초**(5950초, `-j 8`): 패치 판 하나가 거의 빈 상태 빌드다. `out/Pegboard/obj`의 `.o` 46,895개 중 대부분을 다시 만들었다(`third_party`, `chrome`, `v8`, `content`, `skia` 순). `chrome/VERSION`과 v8·skia가 바뀌므로 증분의 이득이 거의 없다. 빈 상태 첫 빌드(3a, 2시간 23분)보다 44분 빨랐다. 바뀌지 않은 도구·생성 단계를 건너뛴 몫으로 보이지만 나눠 재지는 않았다 [미확인]. 설계 6절 위험 1의 답: 패치 판도 개발·배포 각 약 1시간 40분으로 계획한다.
- **배포 빌드 1시간 25분 20초**(5120초, `-j 8`, 개발 빌드 뒤 차례로). 두 빌드 합 3시간 4분 30초, 받기·얹기까지 약 3시간 6분. `out/Pegboard` 9.5 GB, `out/Release` 7.5 GB. 배포 앱의 `CFBundleShortVersionString` `156.0.8078.129`.
- 시험 기기(개발 앱 `.129`, Sparkle 포함): 포크 구성 `pegboard-core` 전체(`PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<앱> PEGBOARD_TEST_APP=<앱> cargo test -p pegboard-core --no-fail-fast -- --ignored --test-threads=1`) **238 통과, 0 실패**(`e2e_updater` 7/7, `e2e_branding` 13/13, `e2e_clipboard` 20/20 포함. `e2e_release`는 배포 앱이 아니라 건너뜀). 순정 구성(`cargo test --workspace --no-fail-fast -- --ignored --test-threads=1 --skip diag_`, Chrome for Testing이라 Chromium 판과 상관없음, 같은 날 같은 코드) **375 통과, 0 실패**. 끝난 뒤 남은 `agent-browser` 19개를 지웠다.
- 배포 빌드 정적 확인(서명 전, 시험 기기 시험은 canary 4의 서명한 앱으로 `e2e_release`): 프레임워크에 시험 훅 이름이 없고(`PEGBOARD_TEST_` 접두어 하나만, 개발 빌드에는 `PEGBOARD_TEST_DIALOG_*`·`PEGBOARD_TEST_UPDATER_*` 등), "Pegboard Safe Storage" 있음, "Chromium Safe Storage" 없음, `PegboardVersion` 읽기 있음.
- `test_release.sh`의 가짜 저장소가 실제 `CHROMIUM_VERSION`을 복사해 쓰던 탓에 판을 올리자 14개가 실패했다(시험 값이 `156.0.8078.109`로 적혀 있음). 가짜 저장소의 판을 시험 값으로 고정했다(63/63).
- 되돌리기(선택 6단계)는 재지 않았다: 주 트리를 `.109`로 옮겼다가 돌아오면 `gclient sync`가 바뀐 의존을 다시 써서 두 산출 디렉터리를 또 거의 빈 상태로 빌드해야 한다(canary 4 직전이라 하지 않음). 되돌리는 명령은 `CHROMIUM_VERSION`을 옛 판으로, `fetch.sh`, `PEGBOARD_APPLY_FORCE=1 apply.sh`(또는 `git -C <src> checkout pegboard-work-prev` 뒤 `gclient sync -D`), 그리고 두 빌드(각 약 1시간 40분으로 본다).
- 사람 시간: 손 절차 자체는 몇 분(태그 확인, 미리 보기, 명령 넷). 기계 시간은 빌드 둘이 거의 전부다.

### 3d 작업 3: canary 4 준비 (2026-12-03, 게시 전)

- `release.sh preflight 4`: 6초, PASS, 키체인 창 없음(3c에서 "항상 허용").
- `PEGBOARD_RELEASE_TO=dmg release.sh canary 4`(떼어 돌림, 브랜치 `phase3d-rebase` 커밋 `b82d9b2`): preflight 4초, build 8초(작업 2의 `out/Release` 그대로), package 45초(서명 21개), notarize 98초(`Accepted`, 문제 0), dmg 141초(DMG 공증 `Accepted`, 문제 0). 합 약 5분.
- DMG `Pegboard-156.0.8078.129-pb.4.dmg` 195,577,137바이트, SHA-256 `4b356bd73ffa0ce8efc94dfd268b9ae19885f353bb538a02a1af1c08bcea444e`. 안의 앱: `PegboardVersion` `156.0.8078.129-pb.4`, `CFBundleVersion` `8078.129.4`, 운영 피드 `SUFeedURL`, 운영 공개 키. 앱과 DMG 모두 `spctl` "Notarized Developer ID", 스테이플 확인.
- 시험 기기 `e2e_release`(DMG에서 꺼낸 서명 앱): 6/6 통과(79초). 데몬 판 `156.0.8078.129-pb.4`, `Chrome/156.0.8078.129`, 데몬 환경에 `PEGBOARD_HOME`·`PEGBOARD_AGENT_BROWSER`만, 확인 창 시험 훅 없음(60초 뒤 `timed_out`), 사설 주소 거부, 고지, 키체인 이름.
- `PEGBOARD_RELEASE_FROM=publish release.sh canary 4 --dry-run`: GitHub에 아무것도 바꾸지 않음. 만들 것: 프리릴리스 `v156.0.8078.129-pb.4`(제목 `156.0.8078.129-pb.4`, 대상 커밋 `b82d9b2`, 자산은 위 DMG 하나), appcast에 항목 4(`canary` 채널, `8078.129.4`)를 더하고 `pegboard:highest`를 3 → 4로. 항목 1~3은 그대로(3은 stable).
- 게시(사용자 승인 2026-12-03): `PEGBOARD_RELEASE_FROM=publish release.sh canary 4` 114초(Pages 46초 포함). 프리릴리스 `v156.0.8078.129-pb.4`(대상 커밋 `2a216de`), 자산 195,577,137바이트. 따로 확인: 공개 주소에서 다시 받은 DMG의 SHA-256이 같음, Pages의 `appcast.xml`이 푸시한 것과 바이트까지 같고 `appcast.py check --signed` 통과, `pegboard:highest` n 4, 항목 4 canary, 항목 3 stable 그대로.

### 3d 작업 4: `upstream.py` (2026-12-03)

- VersionHistory API 문서(`https://developer.chrome.com/docs/web-platform/versionhistory/guide`, `…/reference`): 주소 `https://versionhistory.googleapis.com/v1/{product}/platforms/{platform}/channels/{channel}/versions`(와 `…/versions/{version}/releases`), `filter`(`version`, `starttime`, `endtime`, `fraction` 등, `endtime=none`은 지금 배포 중), `order_by`(`version desc` 등). 인증·API 키·사용 조건·요청 제한은 문서에 없다. 그래서 하루 한 번(`check`) 20개만 묻는다.
- 블로그 Atom(`chromereleases.googleblog.com/feeds/posts/default`)은 그대로 부르면 다른 호스트로 HTTP 리다이렉트(302 → `feeds.feedburner.com`)한다. `?redirect=false`를 붙이면 같은 주소에서 HTTPS로 준다(약 1.2 MB, 글 25개). 글의 `alternate` 링크는 `http://`라 같은 호스트일 때만 `https://`로 바꿔 적는다.
- 실제 호출(읽기만, 넷 합 6초): `releases`는 20개(156 판 11개, 152 판 9개), 두 출처가 모두 맞고 `pending` 없음. `newer --than 156.0.8078.109` → `.114`(11-23), `.129`(12-01). `advisory --version 156.0.8078.129` → Critical 15, High 126, Medium 6, Low 4. `.114` → Critical 1.
- 시험 11개(`python3 browser/scripts/test_upstream.py`). 변형: 판 정규식 제거 → 4개 실패, 교집합을 합집합으로 → `test_sources_must_agree`, 커밋 정규식 제거·시각 범위 제거 → `test_rejects_malformed_commits_and_times`, 크기 상한 제거·다른 호스트 리다이렉트 허용 → `test_only_https_and_size_limit`, 블로그 아닌 링크 허용 → `test_advisory_url_only_from_the_blog`, Extended 아닌 글 허용 → `test_advisory_missing_post_is_empty`.

### 3d 작업 5: `rebase.sh check` (2026-12-03, 보안 검토 전)

- 하는 일: `upstream.py releases`(값을 셸에서 다시 검사) → 새 판이면 주 트리 git에 태그만 받기(`fetch --no-tags --depth 1`, 작업 트리·HEAD·브랜치 그대로) → 태그 커밋과 chromiumdash 커밋 비교(다르면 "tag mismatch", 아무것도 얹지 않음) → 임시 패치 판정 → `target/rebase/<V>/index`의 임시 인덱스에서 패치 차례로(`clean`, `merged`, `conflict`면 그 패치를 빼고 다음, 임시 패치가 "지움"이면 `dropped`) → 옛 태그..V의 `numstat`(패치가 건드리는 파일 + `browser/rebase/watch`)과 `mac_min_system_version` → 피드(`upstream.py feed`, 저장소의 GitHub 원격에서 주소, `gh`를 부르지 않음) → `report.md`, `state.json`, `latest.json` → 알림(새 판, 충돌, 태그 불일치, 7일 넘음, 피드 상태 10일 넘음, 조회 실패 사흘; 같은 글은 하루 한 번; 글은 `osascript`의 인자로만).
- `target/dev.env`는 읽기만 하고(`source` 하지 않음) 아는 키 넷, 값은 `[A-Za-z0-9@._/~:+-]`만.
- 시험 17개(`bash browser/scripts/test_rebase.sh`, 가짜 업스트림·트리·도구). 변형: 태그 비교 제거 → `tag_commit_mismatch_stops`, "사람이 볼 것"을 "지움"으로 → 2개, 임시 인덱스 대신 실제 인덱스·작업 트리 → 3개(`dry_run_does_not_touch_the_worktree_or_branches` 포함), 하루 한 번 제거 → `notifies_once_a_day`, 잠금 무시 → `build_lock_skips_the_tree_steps`, 충돌 뒤 인덱스 되돌리기 제거 → `dry_run_marks_clean_merged_and_conflict`, 주 버전을 패치 판으로 → `major_release_is_classified_major`, 알림 제거 → 4개.
- 실제 실행(개발 기기, 주 트리): 지금 판 `.129`로 2초, "No new release", 피드 최고 N 4. 저장소 사본의 판을 `.109`로 두고 같은 트리로 6초: `patch`, 2판 뒤·8일, 블로그 글과 CVE 수, 패치 8개 모두 `clean`, `clipboard-mac-seqno.patch`는 `keep`(156 < 157), 기대는 파일 변화 없음, 최소 macOS 13.0 → 13.0. 트리의 HEAD·상태·`.git/index`는 그대로였다. 이때 개발 기기에 알림 하나가 실제로 떴다("New Extended Stable 156.0.8078.129 (patch); 8 days behind …").
- 보안 검토 반영(Critical 없음): `check`가 어디서 끝나든 끝나지 못하면 `latest.json`에 `tree: "error"`, `sourcesOk: false`, 고정된 이유를 남기고 "rebase check failed"를 알린다(종료 트랩). 한쪽 출처에만 있는 판은 `pendingSince`로 세어 이틀이면 알리고 보고서에 "Pending"으로 적는다. 가장 새 Extended 판이 21일 넘게 그대로면 출처가 멈췄는지 알린다. `upstream.py`의 실패 이유는 출처 이름과 고정 문구뿐이고, 보고서는 `[A-Za-z0-9 .:/_()-]`만 코드 블록에 넣는다. 검사한 `$commit`만 쓰고, 트리 단계 동안 `build.lock`을 잡고, git은 `--literal-pathspecs`와 gc·maintenance·hooks·fsmonitor 끔, 서브모듈 받지 않음, `GIT_DIR` 등 환경을 지우고 부른다. `upstream.py`: 응답 하나 60초 상한, XML의 DOCTYPE·ENTITY 거부, 너무 깊은 중첩은 종료 2, 미래(+1일 넘음)의 피드 서명 시각 거부, 보고서에 "피드 서명은 확인하지 않음". `check`가 트리 git에 더하는 것은 태그 하나, 그 커밋의 객체, `.git/shallow`의 그 커밋이다. 시험: `test_rebase.sh` 23개, `test_upstream.py` 16개. 보고서 걸러내기만 지우는 변형은 시험이 잡지 못한다(`upstream.py`가 이미 받은 글을 내보내지 않아 두 겹 중 안쪽만으로 막힘).

### 3d 작업 6: `rebase.sh run`과 `adopt` (2026-12-03)

- `run <V>` 단계: `preflight`(V가 `latest.json`의 가장 새 판이고 지금 판보다 큼, 종류에 맞는 트리, 디스크 30 GiB·새 둘째 트리 100 GiB, 잠금 없음, `-j` 8 이하) → `repo`(`target/rebase/<V>/repo`에 `main`에서 브랜치 `rebase/<V>` worktree, `CHROMIUM_VERSION` = V, "지움" 판정의 임시 패치를 `series`·파일·`temporary`에서 빼고 커밋 하나) → `tree`(worktree의 `fetch.sh`, 주 버전이면 지금 태그도 받아 3-way 원본 블롭) → `apply`(충돌이면 이어 가는 명령 셋을 남기고 멈춤) → `build-dev`(트리가 `pegboard-work`, V 위, 생성 커밋이 맨 끝일 때만) → `package-dev`(Sparkle 포함) → `test`(작업 7 전까지는 건너뛰고 명령을 남김) → `build-release` → `report`(`run-report.md`: 단계 시간, 예산 전후, 생성 커밋 수, 디스크). `tree`, `apply`, 두 빌드는 `build.lock`을 잡는다. `release.sh build`는 잠금이 잡혀 있으면 멈추고, `PEGBOARD_SRC`가 없으면 `target/dev.env`에서 읽는다.
- `adopt <V>`: `apply`가 끝난 뒤에만. worktree의 `export.sh`로 패치를 되돌려 쓰고 `build(browser): Chromium <V>` 커밋. 주 버전이면 `target/dev.env`의 두 트리를 바꾸고, 옛 트리 산출 디렉터리 지우기는 명령만 보여 준다(지우지 않음). 다음 N과 `release.sh` 명령, 게시는 승인 뒤라는 줄을 낸다. 푸시·병합·게시는 하지 않는다.
- 시험: `test_rebase.sh` 38개(작업 6 15개, 가짜 `fetch/apply/build/package-dev/export/budget.sh`와 `df`), `test_release.sh` 65개(dev.env 읽기, 잠금 둘 더함). 변형: build-dev 잠금 제거, 디스크 검사 제거, 트리 머리 검사 제거, "지움" 무시, 주 버전을 주 트리로, 트리 바꾸기 제거, 확인한 판이 아닌 것 허용 → 각각 해당 시험 실패(마지막은 시험을 보강한 뒤).
- 개발 기기에서 실제로: `latest.json`이 새 판 없음이라 `run 156.0.8078.129`, `run 156.0.8078.140` 모두 preflight 전에 거부, worktree·브랜치 생기지 않음. 새 판이 나오면 `PEGBOARD_REBASE_TO=repo`로 worktree를 한 번 본다(작업 11).

### 3d 작업 7: `remote-test.sh` (2026-12-03)

- 시험(가짜 ssh가 원격 스크립트를 이 기기에서 가짜 `ioreg`·`osascript`·`pgrep`·`open`·`cargo`로 돌림) 9개. 변형: 사전 확인 멈춤 제거 → 3개, 이전부터 있던 agent-browser까지 죽임 → 1개, 시간 상한 표시 제거 → 1개, 터미널 대신 바로 실행 → 1개, 언제나 통과 → 2개.
- 시험 기기에서 실제로(작업 2의 `.129` 개발 앱, 원격 디렉터리는 따로 둔 새 체크아웃): 사전 확인 `locked=0 running=0 clipboard=plain`. `fork-core` 238 통과 0 실패 849초(작업 2 손 실행과 같은 수). 처음 정한 `fork-cli`(pegboard-cli 전체)는 94 통과 43 실패였다: 실패는 모두 `Human`이 스톡 Chrome의 `DevToolsActivePort`로 붙는 시험(포크는 파이프라 그 파일이 없음)이라 묶음을 `e2e_cli`로 줄였다. 줄인 `fork-cli`: 15 통과 0 실패 61초. 그 사이 사전 확인이 클립보드에 HTML이 남은 것(앞 묶음의 클립보드 시험이 남김)을 보고 한 번 멈췄다(종료 3, 맞는 동작). 그래서 정리 단계가 끝에 서식 없는 글을 다시 넣는다.
- 화면 잠김: `ioreg -n Root -d1 -a`에 잠기지 않았을 때는 `CGSSessionScreenIsLocked` 키가 없다. 잠긴 화면에서 멈추는지는 사용자가 잠가 준 때 한 번 볼 일로 남긴다 [미확인].
- 시험 기기의 cargo는 `~/.cargo/bin/cargo`(있을 때)를 쓴다. 원격 체크아웃에 고정한 agent-browser가 없으면 명령 파일이 `scripts/fetch-agent-browser.sh`로 받는다(잠금 파일로 확인).

### 3d 작업 8: launchd (2026-12-03)

- `rebase.sh schedule install`이 `~/Library/LaunchAgents/app.pegboard.rebase-check.plist`를 쓰고 `launchctl bootstrap gui/<uid> <plist>`를 출력만 한다. 프로그램은 `rebase.sh check` 하나, 환경은 `PATH`(시스템 디렉터리와 git·python3의 디렉터리)뿐, 09:30과 로그인 때, 기록 `target/rebase/check.log`. 시험 3개. 등록은 main 병합 뒤 main 체크아웃에서 사용자가 한다(지금 worktree 경로로 등록하면 병합 뒤 엉뚱한 곳을 가리킴).

### 3d 작업 9: 피드 상태와 `advisory` (2026-12-03, 보안 검토 전)

- 0단계, Sparkle 2.10.1 소스(`Sparkle/SUAppcastDriver.m`, `SUAppcast.m`, 태그 2.10.1):
  1. `SURequireSignedFeed`면 받은 피드의 EdDSA 확인(`SUAppcastDriver.m` 95~181행)이 해석(`SUAppcast initWithXMLData`, 185행)과 `didFinishLoadingAppcast:`(201행)보다 먼저다. **단 예외**: 확인 실패가 `SUSignedFeedFailureExpirationInterval`(없으면 20일, 39행) 넘게 이어지면 키 바꾸기 대비 "안전 모드"로 서명 없는 피드를 해석해 위임자에게 넘기고, 그때 `SUAppcast.signingValidationStatus`가 `Failed`다(공개 헤더 `SUAppcast.h` 48행, `SUAppcastItem.h` 293행). 그래서 브라우저(작업 10)는 `signingValidationStatus == SPUAppcastSigningValidationStatusSucceeded`인 appcast에서만 상태를 읽는다. 대안: `Info.plist`에 `SUSignedFeedFailureExpirationInterval = 0`(안전 모드 끔; 키 바꾸기 길도 막혀 사용자 결정이 필요).
  2. 이름공간 요소는 접두어째 이름(`[node name]` = `pegboard:status`, 호환을 위해 URI가 아닌 접두어)으로, 값은 앞뒤 공백을 뺀 글(`stringValue`)로 `propertiesDictionary`에 들어간다(`SUAppcast.m` 60~70, 205~211행). `appcast.py`는 언제나 `xmlns:pegboard`로 쓴다.
  3. 위임자는 채널로 거르기(221행) 전의 appcast 전체를 받는다(채널이 다른 항목도 옴).
- `appcast.py status`: 모든 항목에 같은 상태(정해진 JSON 한 꼴, 업스트림 1~20개, UTC 시각), 새 `signedAt`은 지금 것보다 늦고 하루 넘는 미래가 아니어야 한다. `check`는 모든 항목이 같은 상태이거나 아무도 없을 때(3d 전 피드)만 통과. `add`는 지금 상태를 새 항목에 복사. 상태는 요소의 글이라 `render`가 그대로 쓰고 서명은 그 바이트를 덮는다.
- `release.sh`: `package`가 `PegboardUpdateStatus`를 넣고(`plist-check`가 있는지·꼴을 봄), `publish`·`promote`가 서명 전에 상태를 새로 쓰고, `advisory [--feed rehearsal] [--dry-run]`가 상태만 새로 써 서명·검사·푸시·Pages 확인. 시험: `test_appcast.py` 26개(새 6), `test_release.sh` 71개(새 6, promote 시험은 "채널과 상태만"으로). 변형: publish의 상태 갱신 제거, `signedAt` 단조 검사 제거, 같은 상태 검사 제거 → 각각 해당 시험 실패.
- 리허설 피드에서 실제 한 번(4단계)은 아직: 리허설 피드도 공개 Pages라 게시다. `advisory`는 미리 허락됐지만 리허설은 보안 검토 뒤에 한다.

### 3d 작업 10: 구버전 경고 (2026-12-03, 보안 검토 전)

- 업스트림 줄 0(`budget.sh` 139줄 그대로). `//pegboard` 안에서만: `updater/update_status.{h,cc}`(꼴 검사: 키 둘, UTC `Z` 시각, 업스트림 1~20개, 네 숫자 판에 앞자리 0 없음, 업스트림 시각 ≤ `signedAt`; 판정 `Evaluate`: 내 판보다 큰 판 중 가장 이른 것의 나온 때로, 순서에 기대지 않음; 저장소: `signedAt`이 엄격히 늦을 때만, 하루 넘는 미래는 버림), `updater/outdated_watch.{h,cc}`(기준값 `Info.plist` `PegboardUpdateStatus`, 저장한 상태, 검증된 피드; 시작·피드 뒤·한 시간마다 판정; 14일 늦음·21일 오래됨; 닫기 24시간), `ui/outdated_notice.{h,cc}`(문구), `ui/daemon_notice`를 글·버튼·기록 종류를 받게 넓힘(데몬 알림은 그대로), `updater_mac.mm`(위임자 `updater:didFinishLoadingAppcast:`, `signingValidationStatus == Succeeded`일 때만 상태를 넘김; 아니면 아무것도 바꾸지 않음).
- 설계와 다름: 상태와 닫은 시각을 Local State가 아니라 사용자 데이터 디렉터리의 파일 `Pegboard Update Status`(JSON)에 둔다. Local State 설정 등록은 업스트림 `browser_prefs.cc`를 고쳐야 해서(목표 0줄). 페이지·에이전트·CDP가 쓸 수 없는 것은 같다. 다시 읽은 상태도 꼴 검사와 "더 늦은 것만"을 다시 거친다.
- 시험 훅(시험 훅 빌드에만): `PEGBOARD_TEST_UPDATE_STATUS`(한 줄에 하나, 검증된 피드의 상태로; `unverified <상태>`는 검증 안 된 피드), `PEGBOARD_TEST_NOW`, `PEGBOARD_TEST_OUTDATED_DAYS`. 배포 프레임워크의 `PEGBOARD_TEST_` 이름은 접두어 하나뿐(개발 빌드에는 위 셋 포함 12개).
- 시험 기기 `e2e_outdated` 15/15(새 시험 15: 계획의 13 + `the_plist_baseline_counts`, `unverified_feeds_are_ignored_and_stale_still_shows`). 퇴행 `e2e_updater` 7/7, `e2e_bootstrap` 13/13, `e2e_branding` 13/13.
- 변형(시험 기기, 두 번 빌드): `late_after` 비교 무력화 + 에이전트 창 제외 무력화 + 검증 여부 무시 → `not_late_before_w_days`, `agent_windows_never_get_the_notice`, `unverified_feeds_are_ignored_and_stale_still_shows`만 실패. 저장소의 `signedAt` 비교 무력화 + 닫은 시각 저장 제거 → `an_older_status_does_not_replace_a_newer_one`, `close_snoozes_for_a_day`만 실패.
- 화면(시험 기기): 사람 창 도구 막대 아래 "Pegboard 보안 업데이트가 늦어지고 있습니다 / 이 Pegboard(Chromium 156.0.8078.129)에는 20일 전에 나온 Chromium 보안 수정이 들어 있지 않습니다. …", 버튼 닫기(기본)·업데이트 확인(처음 1초 잠금), 키 창·앞 앱 그대로.
- 증분 빌드: 개발 2분 20초~2분 33초(`apply.sh` 뒤), 한 파일 변형 26초, 배포 2분 12초.
- 함께 고침: 작업 1부터 생성 커밋에 로고 PNG가 들어가 `export.sh`가 "strings 아닌 파일"로 거부했다. `browser/branding/webui`의 파일만 더 허용한다.
- 아직: 배포 빌드 리허설(5단계: 리허설 피드에 상태를 실어 설치본이 저장하는지, 서명 뒤 고친 피드·옛 `signedAt` 피드가 무시되는지)은 리허설 피드 게시가 필요해 하지 않았다.

### 3d 작업 6~9 보안 검토 반영 (2026-12-03)

- `advisory`: 피드의 최고 N이 깃허브 릴리스의 최고 N 이상이어야 하고, 이 기기가 마지막으로 푸시한 `gh-pages` 커밋(`target/release-pegboard/feed-<kind>.last`, 푸시마다 기록)의 자손이어야 하며, 새 `signedAt`이 그때 것보다 늦어야 한다. 상태를 다시 쓴 앞뒤 피드가 상태 말고는 같아야 한다(`appcast.py only-status-differs`).
- 빌드 잠금: `lib.sh`의 `mkdir` 잠금(`target/rebase/build.lock/owner`), 주인이 없는 잠금은 지우고 한 번 다시. `rebase.sh`와 `release.sh build`가 같은 잠금을 잡는다. 여섯 프로세스가 한꺼번에 잡으면 하나만 이긴다(시험).
- `adopt`: 주 버전을 다시 받아들여도 트리를 되돌리지 않고(이미 `PEGBOARD_SRC`가 V의 트리면 그대로), 내보내기 전에 트리가 V 위 `pegboard-work`이고 생성 커밋이 맨 끝인지 본다. 시험 결과가 없거나 실패가 있으면 크게 경고한다.
- `remote-test.sh`: rsync도 `ssh -o BatchMode=yes -o StrictHostKeyChecking=yes`, `-`로 시작하는 사용자 거부, agent-browser 정리는 그 체크아웃 경로의 것만.
- 그 밖: 상태 꼴(새것부터·중복 없음·`signedAt` 이전·앞자리 0 없음), 가장 새 업스트림 판이 낮아지는 상태 거부, `worktree add -b`(남은 브랜치면 멈춤), `grep -vxF`, 실행 보고서에 주 트리 되돌리기 명령, launchd `PATH` 주석 바로잡음, `schedule install`은 main 체크아웃에서만·`status`가 경로를 확인, `check.log` 1 MB 넘으면 끝 2000줄만.
- 시험: rebase 47, release 72, remote-test 9, appcast 29, upstream 16 통과, shellcheck 깨끗. 변형: advisory의 N 비교 제거·자손 검사 제거, 체크아웃 밖 agent-browser까지 정리 → 해당 시험 실패.

### 3d 작업 10 보안 검토 반영 (2026-12-03)

- I-1: 저장 파일은 `O_NONBLOCK|O_NOFOLLOW`로 열어 `fstat`으로 작은 일반 파일일 때만 읽는다(FIFO·장치·링크 거부). 읽기 작업은 `SKIP_ON_SHUTDOWN`(쓰기는 `BLOCK_SHUTDOWN` 그대로), 우선순위 `USER_VISIBLE`(BEST_EFFORT는 시작 동안 미뤄져 판정이 늦었다). 판정과 한 시간 타이머는 생성자에서 기준값으로 바로 시작하고 파일 읽기와 상관없다.
- I-2: 늦음은 기준값과 받아들인 모든 상태의 업스트림 판을 합친 것(판마다 가장 이른 때, 줄지 않음)으로 판정한다. 파일에서 읽은 상태는 `signedAt ≤ 지금`(여유 없음)이어야 한다.
- 그 밖: 닫은 시각은 지금 이전만, 미룸은 `closed_at ≤ now < closed_at + 24h`, 시계가 뒤로 가도 저장된 앞선 값은 파일에 남기고 판정에서만 뺀다, 일수가 바뀌면 알림을 새 문구로 다시 띄운다, `kFutureSlack` 하나, 같은 키가 두 번 있는 상태 거부.
- 시험 기기: `e2e_outdated` 17/17(새 시험 `a_fifo_in_place_of_the_saved_file_blocks_nothing`: FIFO가 있어도 기준값으로 판정하고 SIGTERM으로 끝남; `a_forged_saved_status_does_not_hide_a_known_release`), `e2e_updater` 7/7, `e2e_bootstrap` 13/13. 변형(한 번 빌드): 막히는 읽기 + 읽기를 `BLOCK_SHUTDOWN`으로, 그리고 합치기 대신 지금 상태만 → 새 두 시험만 실패. 배포 프레임워크의 시험 훅 이름은 접두어뿐. 업스트림 줄 0(139).

### 3d 작업 9 4단계 + 작업 10 5단계: 리허설 (2026-12-03, 사용자 승인)

리허설 피드와 리허설 키만 썼다. 운영 appcast와 운영 릴리스는 그대로(`pegboard:highest` n 4).

- `release.sh preflight 6 --feed rehearsal` PASS, 키체인 창 없음. `canary 6 --feed rehearsal`을 dmg까지: build 12초(산출물 그대로), 공증 포함 약 7분, DMG 203M.
- 게시: 프리릴리스 `rehearsal-v156.0.8078.129-pb.6`(자산 SHA-256 확인), `rehearsal/appcast.xml` 새 피드(항목 6, `pegboard:status` 00:41:06Z), Pages 75초.
- 시험 기기(GUI 세션, 기본 사용자 데이터 디렉터리, 앞선 Pegboard 데이터와 `defaults`는 옮겨 두었다가 되돌림): 단계마다 `SULastCheckTime`을 이틀 전으로 두고 실행 → 75초 → 종료. 3c와 같은 방식이라 사람이 누를 것이 없었다. Terminal의 `open -a … --args`는 스크립트에 인자를 넘기지 않아 단계마다 `.command` 감싸개를 썼다.

| 단계 | 피드 | Sparkle | `Pegboard Update Status` |
|---|---|---|---|
| 3 첫 확인 | 게시한 피드(00:41:06Z, 앱 기준값 00:30:45Z) | 서명 OK | 없음 → 00:41:06Z |
| 4 advisory | `release.sh advisory --feed rehearsal`(dry-run 뒤 실행) → 00:58:12Z | 서명 OK | → 00:58:12Z |
| 5 서명 뒤 고침 | 상태의 `signedAt`을 00:59:12Z로 바꾼 피드(`sign_update --verify` 실패 확인 뒤 푸시) | "EdDSA signature does not match", 피드 거부 | 00:58:12Z 그대로 |
| 6 옛 상태 | 리허설 키로 올바르게 서명한, `signedAt` 00:50:00Z인 피드(`appcast.py check --signed` 통과) | 서명 OK | 00:58:12Z 그대로 |
| 7 되돌림 | advisory → 01:05:44Z | 서명 OK | → 01:05:44Z |

- 알림 창은 뜨지 않았다(.129가 가장 새 판이라 늦음 아님). 5단계의 서명 실패도 자동 확인이라 창이 없었다.
- 정리: 프리릴리스와 태그 삭제, `rehearsal/`을 지우는 `gh-pages` 커밋(트리가 시작 커밋 `eb56f25`과 같음), 리허설 피드 404 확인, 시험 기기의 리허설 앱·데이터·`defaults`·스크립트 삭제와 원래 데이터 복원, 로컬 `feed-rehearsal.last` 삭제. `gh-pages` 커밋은 게시 1 + advisory 2 + 손으로 만든 피드 2 + 정리 1 = 6개.

### 3d: canary 4를 stable로 (2026-12-03, 사용자 승인)

- `release.sh stable 4 --dry-run` 뒤 `release.sh stable 4`(worktree, 작업 디렉터리 `target/release-pegboard/4/`): 56초(Pages 45초 포함). 올린 자산이 canary 항목 서명과 같은 바이트(SHA-256 `4b356bd7…a444e`, 공개 주소에서 다시 받아 같음).
- 내보내는 appcast(`gh-pages` `7fb91d2`): `check --signed`와 `sign_update --verify` 통과, `pegboard:highest` n 4. 바뀐 것은 항목 4의 `<sparkle:channel>canary` 줄 삭제, 네 항목에 같은 `pegboard:status`(signedAt 03:58:07Z, 운영 피드에 처음 들어감), 서명뿐. 항목 1~3은 그대로(3 stable, 1·2 canary).
- 릴리스 `v156.0.8078.129-pb.4`: 프리릴리스 아님, Latest. pb.3은 Latest가 아니게 됨.
- pb.4 자체는 작업 9·10 전 코드라 구버전 경고가 없고 피드의 `pegboard:status`를 읽지 않는다. 경고는 다음 판(pb.5)부터.

### 3d: 남은 Chromium 로고를 벡터 로고로 (2026-12-03)

- `branding/vector-logos.py`가 `branding/webui/`에 SVG 3개(`chrome_logo_dark.svg`, `IDR_PRODUCT_LOGO_SVG`와 애니메이션)와 제품 벡터 아이콘 8개(`.icon`, 단색 7, 컬러 1)를 쓴다. `copy-webui-logos.py`가 viewBox·CANVAS_DIMENSIONS를 트리와 맞춰 본 뒤 복사(실제 트리 25개 모두 맞음). 손 패치 0줄(139 그대로), 생성 커밋 파일 179 → 187.
- 버그(같은 날 고침): `apply.sh`가 생성 커밋에 `chrome/app`과 `components`만 넣어, `ui/` 아래 로고 3개는 작업 트리에만 있었다(빌드에는 들어감). 로고는 경로마다 넣고, 생성 커밋 뒤 작업 트리에 변경이 남으면 멈춘다. 고친 `apply.sh`의 결과 트리가 "옛 생성 커밋 + 그 3개"와 같은 트리 해시였다.
- 빌드: 첫 적용 뒤 개발 7분 53초, 배포 6분 38초. 고친 `apply.sh`로 다시 적용한 뒤 다시 빌드(아래).
- 시험 기기 시험(`e2e_branding`의 `vector_logos_are_pegboards`, 변형, 화면 사진)은 아직: 다른 세션이 끝난 뒤 화면이 잠겨 있어 `remote-test.sh` 사전 확인이 멈췄다(종료 3, "unlock the test machine's screen"). 잠긴 화면의 사전 확인을 실제로 본 첫 경우다.
- 시험 기기(화면이 풀린 뒤, `remote-test.sh` fork-core, 벡터 로고 빌드): **256 통과, 0 실패**(Task 2의 238 + `e2e_outdated` 17 + `vector_logos_are_pegboards`). 첫 실행은 앱을 `PEGBOARD_DEV_SPARKLE=1` 없이 패키지해 `e2e_outdated` 17·`e2e_updater` 7이 0초에 실패했다("no Sparkle.framework", 내 실수). Chromium 트리를 phase 3-2가 쓰고 있어 패키지를 다시 하지 않고 같은 사본에 `vendor/sparkle`의 Sparkle을 넣고 다시 서명해 돌렸다.
- 새 시험 관찰: 어두운 화면 설정 도구 막대가 `chrome://resources/images/chrome_logo_dark.svg`를 고르고, 그것과 `picker_logo.svg`(`IDR_PRODUCT_LOGO_SVG`)가 커밋한 SVG와 96×96에서 픽셀 차이 0. 변형(시험 기기 사본의 커밋 SVG만 구멍 반지름 1.7 → 1.2, 다시 빌드 없음): `differing` 93으로 실패.
- 화면 사진(어두운 화면, 새 프로필)에서 **새 탭의 탭 아이콘이 아직 Chromium 바퀴**인 것을 찾았다: `IDR_NTP_FAVICON` = `chrome/app/theme/default_{100,200}_percent/common/favicon_ntp.png`(브랜딩과 상관없는 `common/`, 단색이고 테마 색으로 다시 칠해진다). `icon.swift mono`로 단색 Pegboard 로고 16·32px을 만들어 같은 경로에 두었다(트리 검사 통과, 27개). 적용과 빌드는 phase 3-2가 Chromium 트리를 쓰고 있어 다음 `apply.sh` 때다(생성 커밋 파일 187 → 189). 그때 눈으로 확인할 것: 새 탭의 탭 아이콘. 같은 사진의 주소창 아이콘은 검색 아이콘이었고(새 탭), 설정 화면은 인자로 열리지 않아 사진이 없다.
- 시험 기기 정리: 실행 디렉터리 둘과 앱 사본 삭제, 남은 프로세스 0, 클립보드 서식 없는 글.

## 3-2단계 측정

주 트리 `156.0.8078.129`, 개발 기기 빌드(`-j 8`, 떼어 돌림), 시험 기기 GUI 세션(`remote-test.sh`, 3-2의 원격 체크아웃은 3d 시험과 따로 두었다). 시험 묶음 `bookmark-sets`(`e2e_bookmark_sets`만)는 3-2 동안 손으로 더해 쓴 임시 줄이고 저장소의 `browser/rebase/suites`에는 넣지 않았다(`fork-core`가 이미 포함한다).

### 3-2 작업 1 0단계: 조사 (2026-12-03)

- 제안자의 부작용 [확인]: `BookmarkClientBase`는 제안한 폴더에 새 북마크가 들어오면 그 폴더에 메타 정보 `was_folder_suggested: true`를 붙이고(`bookmark_client_base.cc` 159행), 제안이 없을 때의 규칙은 이 표시가 있는 폴더를 건너뛴다. `bookmark_codec.cc`는 고정 폴더를 포함해 모든 노드의 메타 정보를 쓰고 읽는다(204, 388행). 그래서 기본일 때 언제나 폴더를 돌려주면 세트를 만들기 전에도 북마크바 폴더에 표시가 붙어 "세트 전에는 데이터가 한 바이트도 바뀌지 않는다"를 어긴다. 설계 5.2의 대안을 좁혀 썼다: 기본일 때는 묶음이 없거나 업스트림 규칙이 고를 폴더가 묶음 밖이면 `nullptr`(업스트림에 맡김), 묶음 안을 고를 때만 묶음 밖의 가장 최근 폴더.
- CDP [확인]: 156의 `protocol.json`에 북마크 메서드·이벤트가 없다(`Page.TransitionType`의 `auto_bookmark` 값 하나). `Pegboard` 도메인에도 없다. 3-2는 아무것도 더하지 않았다.
- "모든 탭 북마크"(`ShowBookmarkAllTabsDialog`)는 `GetParentForNewNodes(model)`(빈 URL)로 같은 제안자를 거친다 [확인].
- 설계와 다른 소스 사실: 컨텍스트 메뉴의 "북마크바에 추가/삭제"(`IDC_BOOKMARK_BAR_ADD_TO_BOOKMARKS_BAR` 등)는 북마크바의 오른쪽 클릭 메뉴(`BuildMenu`)에 없고 북마크 **사이드 패널**(`bookmarks_page_handler.cc` 613, 620행)만 쓴다 [확인]. 아래 작업 2.

### 3-2 작업 1: 세트 규칙과 서비스 (2026-12-03)

- `//pegboard/bookmarks`(`sets_model`, `bookmark_sets`, `strings.h`, `test_commands`), `MainParts`가 `PreProfileInit`에서 factory를 만든다. 업스트림 줄 0(`budget.sh` 139 그대로).
- factory는 `BuildRedirectedInIncognito`(게스트·시스템 없음), 에이전트 디렉터리면 서비스 `nullptr`, `DependsOn(BookmarkModelFactory, BookmarkMergedSurfaceServiceFactory)`(막대의 데이터 층이 이 서비스보다 늦게 사라지게), `ServiceIsCreatedWithBrowserContext`. 조회는 만들지 않는 조회(`create=false`)라 끝날 때도 안전하다.
- 바뀜 알림은 상태 없이 다시 푼 결과(보이는 세트 UUID와 이름)를 지난번 알린 값과 비교해 다를 때만 보낸다. 다른 북마크 바뀜(파비콘, 메타 정보, 순서)에는 알리지 않는다. 보이는 세트나 그 조상이 지워지기 직전(`OnWillRemoveBookmarks`)에는 설정을 먼저 비우고(설정 관찰이 알림) 노드가 살아 있는 동안 막대를 비운다.
- 시험 기기 `e2e_bookmark_sets` 작업 1의 21개: 처음 바퀴에서 시험 쪽 잘못 셋(창 상태를 기록 전체에서 찾음, 에이전트 탭을 `Target.createTarget`으로 엶 → 에이전트 프로필은 `Pegboard.createGroup`으로, 가장 최근 사람 창이 두 번째 프로필인데 프로필을 적지 않음)을 고친 뒤 통과.
- 증분 빌드: 생성 커밋을 뺀 첫 빌드가 문자열 되돌림까지 다시 만들어 약 10분(컴파일 오류 넷으로 네 번 나눠짐), 그 뒤 `//pegboard`만 고친 빌드 44~91초.

### 3-2 작업 2: `pegboard-bookmark-sets.patch` (2026-12-03)

- 패치: `bookmark_bar_view.cc`의 17자리를 `pegboard::BarFolder(browser_)`(1459행은 `BarNodeId`, 1594행은 람다 안이라 `bar->browser()`)로, `Layout`에 갈고리 한 줄, `#include` 한 줄, `views/bookmarks/BUILD.gn` 의존 한 줄. clang-format을 따르니 1681행과 2023행이 2줄씩 늘었다. **+21 −21, 42줄**. `budget.sh`: 업스트림 파일 22개, +129 −52, **181줄**(139에서 +42, 예산 60 안).
- 설계와 다름: `bookmark_context_menu_controller.cc`는 고치지 않았다(설계 K13의 4자리 + 2줄). 그 명령을 쓰는 곳이 사이드 패널뿐이고 사이드 패널은 K14로 업스트림 그대로다. 고치면 세트가 보이는 동안 사이드 패널이 보이는 "북마크바에서 삭제"가 아무 일도 하지 않는다(사이드 패널 TS가 실제 부모로 보이기를 정하고, 핸들러는 꺼진 명령을 실행하지 않음). 시험 `add_to_bar_stays_upstream`이 업스트림 동작을 고정한다. 그래서 "별표와 북마크바에 추가"(roadmap 할 일 4) 중 "북마크바에 추가"는 바꾸지 않았다.
- 대상: `//pegboard/bookmarks:bar_hooks`(`bar_hooks`, `set_selector`)를 막대 타깃만 의존한다. 서비스·시험 훅과 순환이 없게 타깃을 셋(`bookmarks`, `bar_hooks`, `test_commands`)으로 나눴다.
- 빌드: 두 `BUILD.gn`을 바꾼 첫 빌드(`apply.sh` 뒤, main의 로고 작업 포함) **14분 8초**, 그 뒤 패치·`//pegboard` 변형 빌드 44초~1분 31초, `package-dev.sh` 약 45초.
- 시험 기기 `e2e_bookmark_sets` 37개(작업 1·2): 작업 1 앱으로 작업 2 시험 16개가 실패함을 먼저 봤고(계획 2단계), 작업 2 앱으로 36 통과 1 실패(에이전트 별표가 활성 탭이 아닌 탭을 북마크, 시험이 그 탭을 활성화하게 고침) 뒤 전부 통과.
- 변형(업스트림 줄을 원래 식으로, 묶음마다 한 번 빌드, 시험 기기):

| 묶음 | 되돌린 줄 | 실패한 시험 |
|---|---|---|
| A | 754(배치) | `bar_shows_selected_set` 외 9개(막대가 기본만 보임) |
| B | 1782, 1804~1805, 1245, 1830 | `added_bookmark_appears_in_place`, `moved_within_set_reorders`, `removed_bookmark_disappears`, `renamed_bookmark_updates` 외 4개 |
| C | 1291, 1681, 2023, 543, 550 | `sorted_set_reorders_bar`, `overflow_menu_starts_at_first_hidden`, `folder_menu_of_a_set_folder` (정확히 이 셋) |
| E | 갈고리 한 줄 | `selector_is_leftmost_and_first_in_focus`, `removing_the_shown_set_falls_back` 외 17개(선택기가 없음) |
| 사람 확인 | 524, 1045, 1459, 1594, 1864, 2004, 2236 | `docs/plans/phase3-2-notes/manual-check.md` 1~4번 |

- **잡히지 않은 변형**: `OnWillRemoveBookmarks`의 알림을 없애도(지운 뒤 `BookmarkNodeRemoved`의 다시 풀기만 남김) 50개가 모두 통과했다. 지운 뒤 막대가 받는 `BookmarkNodesRemoved(묶음)`은 막대 폴더가 아니라 무시되고, 알림이 오면 `RemoveAllBookmarkButtons`가 해제된 노드를 읽지 않고 버튼만 지우기 때문으로 본다 [미확인]. 그 사이 막대가 동기 배치를 하거나 버튼의 노드를 읽는 길이 생기면 해제된 노드를 읽는다. 지우기 전 알림은 그 틈을 없애는 방어이고, 시험으로는 고정하지 못했다: 안전 검토가 볼 것.

### 3-2 작업 3: 선택기 메뉴와 창 (2026-12-03)

- 메뉴(`ui::SimpleMenuModel`, 기본과 세트는 체크 항목), 이름 창·삭제 창(`views::DialogDelegate`를 직접 가진 `SetDialog`, `CLIENT_OWNS_WIDGET`, 브라우저 모달: 맥에서는 사람 창의 시트). `DialogDelegateView`는 이 판에서 새 사용처를 막아 두었다. 업스트림 줄 0.
- 삭제 창의 "함께 삭제"는 보조 버튼(`MdTextButton`)이고 주의 색은 넣지 않았다(3b `button_look`에 주의 모양이 없음).
- 시험 기기 `e2e_bookmark_sets` **50 통과, 0 실패**(약 2분). 변형(한 번 빌드, 작업 1·3 변형 7개를 함께): 해석의 "묶음 바로 아래" 검사 제거, 묶음을 이름으로 찾기, 에이전트에도 서비스, 저장 위치 언제나 업스트림, 삭제의 옮기기를 자식만 옮기고 폴더 삭제로, 메뉴 체크를 언제나 기본, 이름 창이 규칙을 건너뜀 → 16개 실패, 변형마다 계획이 적은 시험이 그 안에 있다(`moved_out_set_is_not_a_set`, `nested_folder_is_not_a_set`, `container_found_after_rename_and_move`, `agent_profile_has_no_service`, `agent_window_has_no_selector`, `star_ignores_recent_folder_in_other_set`, `delete_move_keeps_every_bookmark`, `delete_dialog_moves_by_default`, `menu_lists_default_and_sets_in_order`, `dialog_rejects_bad_names`). `star_saves_into_selected_set`은 저장 위치 변형에서도 통과했다(최근 폴더가 마침 그 세트라서).
- 설정을 동기화 표시로 등록하는 변형은 시험 대신 코드로 본다: `RegisterStringPref(kSelectedSetPref, "")`에 플래그가 없다.

### 3-2 작업 4: 전체 확인과 배포 빌드 (2026-12-03)

- 배포 빌드 증분 **13분 33초**. 정적 확인: 프레임워크에 `PEGBOARD_TEST_BOOKMARK_`·명령 이름(`sets.create` 등) 없음, `PEGBOARD_TEST_` 접두어 하나뿐(3d와 같음), `pegboard.bookmark_sets.selected`와 묶음 UUID 있음, "Pegboard Safe Storage" 있고 "Chromium Safe Storage" 없음. 개발 빌드에는 `PEGBOARD_TEST_BOOKMARK_` 이름 둘.
- 표준 묶음(`remote-test.sh`, 작업 3 끝의 Sparkle 포함 개발 앱, main의 로고 작업 포함): `fork-core` **306 통과, 0 실패**(1,131초, `e2e_bookmark_sets` 50 포함), `fork-cli` **15 통과, 0 실패**(63초).
- 사람 확인: `docs/plans/phase3-2-notes/manual-check.md`(사람 확인 전).

### 3-2 작업 5: 감시와 159 미리 보기 (2026-12-03)

- `browser/rebase/watch`에 3-2가 기대는 업스트림 파일 14개. `rebase.sh check`가 패치를 얹은 막대 파일에 남은 자리 수를 `state.json`의 `barSitesLeft`와 보고서 한 줄로 내고, 0이 아니면 알린다. `test_rebase.sh` 48개(새 `bar_sites_left_reported`; 세기를 없애거나 알림을 없애는 변형이 실패), shellcheck 깨끗.
- 미리 보기: Extended(맥)는 아직 156(`.129`)이고 가장 새 Stable(맥)은 `159.0.8154.59`(태그 커밋 `feb46ee8…`이 chromiumdash와 같음). 태그만 받기 36초. 임시 인덱스에 차례로 얹은 결과: `branding` clean, `pegboard-cdp-domain` merged, `devtools-pipe-fds` clean, `pegboard-bootstrap` **conflict**(`chrome/browser/BUILD.gn`), `clipboard-mac-seqno` **conflict**(`clipboard_mac.mm`, 157 이상이면 지울 임시 패치), `pegboard-about-update` clean, `pegboard-keychain-name` clean, `pegboard-version-ui` clean, `pegboard-bookmark-sets` **conflict**.
- `pegboard-bookmark-sets`의 충돌은 한 자리: 159가 `ShowFolderMenuForFolder`를 `ShowFolderMenu(const bookmark_bar_api::mojom::NodeId&)`에 합쳤다(막대 파일 2,337 → 2,501줄). 손으로 3-way 합친 결과 남은 자리는 그 함수의 `kBookmarkBarNode` 하나(같은 한 줄 바꿈으로 풀린다). 함께 볼 것: `ShowFolderMenu`의 인자가 mojom 형이 되어 시험 훅 `test_commands_bar.cc`의 `ShowFolderMenu(node->id())`가 159에서 컴파일되지 않는다(배경 메뉴 대상 1459행은 159에서도 `bookmarks::BookmarkNodeId`라 `BarNodeId` 그대로). 고치지 않았다(실제 옮기기는 3d 작업 12).

### 3-2 안전 검토 반영 (2026-12-04)

- 검토: 치명 없음, 해제된 노드·`CHECK`로 가는 길 없음. 반영: I1 막대 배경·넘침 메뉴가 세트 자체를 대상으로 이름 바꾸기·잘라내기·삭제를 켜던 것 → 컨텍스트 메뉴가 보이는 세트를 고정 폴더처럼 센다(`bookmark_context_menu_controller.cc` 한 줄 + `#include` + `BUILD.gn`). I2 `bookmark_menu_delegate.cc`의 닫기 판정 두 자리를 `BarFolder`로, 막대의 넘침 시작 번호 알림을 보이는 폴더의 메뉴로 한정(1681행 조건 한 줄). 잔손질: `ClearPref`, `kUnavailable`, 시험 훅 메뉴 명령의 버튼 확인, 창 하나·앞으로, 창 시험 함수는 시험 훅 빌드에만, 물러섬 1ms.
- `budget.sh`: 업스트림 파일 25개, +137 −60, **197줄**(3d 끝 139에서 +58, 예산 60 안).
- 지우기 불변식 시험: 시험 훅 빌드에서 모델마다 서비스 뒤에 등록한 관찰자가 `OnWillRemoveBookmarks`에서 막대 버튼 중 지울 노드 **아래**의 것을 세고(지울 노드 자신의 버튼은 업스트림대로 지운 뒤 빠진다), 지운 뒤(`PostTask`) 모든 버튼 노드가 루트 아래인지 센다(지운 노드는 실행 취소 서비스가 붙잡고 있다. 그 비우기 `RemoveAllOperations`는 비공개라 하지 않았다). 막대 버튼의 노드는 `BookmarkBarView`의 friend 이름(`BookmarkBarViewTestHelper`)을 시험 훅 빌드에서만 다른 멤버로 정의해 읽는다. 새 시험 `removal_never_leaves_a_button_on_a_removed_node`, `background_menu_spares_the_shown_set`: 52 통과.
- 변형(한 번 빌드): 지우기 전 알림 제거 + `AnyPermanent`가 세트를 세지 않음 → 그 두 시험만 실패. 작업 2에서 잡히지 않던 변형이 이제 잡힌다.
- 시험으로 고정하지 않은 것: I2(메뉴 닫힘과 하위 메뉴 시작 번호)는 사람 확인 13번. 묶음 UUID가 다른 노드에 쓰인 경우의 `kUnavailable`은 시험 훅이 UUID를 정해 노드를 만들 수 없어 코드로만 본다.
- 검토 반영 뒤 배포 빌드 증분 8분 31초. 정적 확인 그대로: 프레임워크의 `PEGBOARD_TEST_` 문자열은 접두어 하나뿐, 북마크 시험 훅·명령 이름(`PEGBOARD_TEST_BOOKMARK_`, `sets.create`, `bar.backgroundMenu`, `selector.press`, `dialog.press`) 없음, 설정 이름·묶음 UUID·"Pegboard Safe Storage" 있음, "Chromium Safe Storage" 없음.
- 사람 확인 준비: `manual-check.md`를 혼자 따라 할 수 있게 다시 쓰고(항목 0~13, 명령, 기대, 사진·결과 자리, 정리), 도우미 `manual.sh`(임시 프로필, 가짜 키체인, 데몬 없음, 시험 훅으로 세트 채우기·상태 읽기, 에이전트 창)를 더했다. 시험 기기에서 `start`·`agent`·`cmd state`·`clean`을 한 번 돌려 봤다(막대 [폴더, 업무북마크01…], 에이전트 창 선택기 없음).

### 3-2 사람 확인 (2026-12-04)

- 시험 기기에서 화면을 다루는 에이전트가 `manual-check.md` 항목 0~13을 했다. 통과 1, 3, 4, 8, 9, 10, 11, 13; 관찰 0, 5, 6(예상대로); 일부 2(넘침 메뉴 안으로 끌기는 도구로 못 함); 확인 못 함 7(키보드 탐색 꺼짐, 접근성 트리는 설계대로); **실패 12** → 고침.
- 12: 이름 창의 글자 칸이 높이 0(`SetPreferredSize(가로, 0)`). 고친 뒤 새 시험 `name_field_has_room_for_its_text`, 되돌리는 변형은 실패(`fieldHeight` 0). `e2e_bookmark_sets` 53 통과. 증분 빌드 42초~1분 32초.
- 사이드 패널의 "(13명)"은 업스트림 한국어 번역(`(<COUNT>명)`, 156 태그 그대로)이다.
- `remote-test.sh`: 앞 실행의 rsync가 끝나지 않고 1시간 49분 남아 있었다(사람이 끔). 이제 ssh는 `ConnectTimeout=20`, `ServerAliveInterval=15`, `ServerAliveCountMax=4`, rsync는 `--timeout=300`. `test_remote_test.sh` 9개(rsync 하나에서 시간 제한을 빼면 실패).

## 3-3단계 측정

설계는 [3-3 설계](./plans/2026-12-04-phase3-3-builtin-ui-design.md), 계획은 [3-3 계획](./plans/2026-12-04-phase3-3-builtin-ui.md). 작업 1~9, 11, 13을 2026-12-04에 했다. 12(canary)는 사용자 승인을 기다리고, 10(사이드 패널)은 관문에서 멈췄다.

### 3-3 작업 1·2·7: 재생 고치기, 데몬 화면 통로, 설정 적용 (2026-12-04)

- 0단계 재현(P1과 같은 녹화를 모델에 심음): 끈 페이지를 **떠나는** 명령의 직후와 사람 링크 클릭의 직전이 "화면 없음"이었고, 끈 도메인에 머문 명령은 앞뒤 모두 이미 "화면 기록 꺼짐"이었다. 사용자가 본 "화면 없음"은 떠나는 경우다.
- 경계를 `< at`로 바꾸는 것만으로는 사람 탐색의 직전이 고쳐지지 않았다(녹화기가 사람 개입 항목을 탐색 줄보다 마이크로초 늦게 따로 찍음). 모델은 "같은 탭, 같은 주소, 1초 안에 앞선 탐색 줄"의 시각으로 판정하고, 녹화기는 두 줄에 같은 시각을 쓴다. 끈 페이지를 떠나는 명령의 직후 캡처는 첫 그림 이벤트를 기다린다(500ms 한도, 넘으면 30초 건너뜀).
- 변형(Rust 단위 시험): 경계를 `<= at` → 4개, 사람 탐색 시각 맞추기 끔 → 3개, 늦은 프레임의 끈 호스트 검사 제거 → `the_late_frame_is_never_from_an_off_page`, 늦은 프레임 끔 → 2개, 탭 이름을 ID로 → `every_tab_has_a_label_that_is_not_its_id`, 녹화기가 두 줄 시각을 따로 → 1개, 보류 중 캡처를 Never로·보류 무시 → 각 2개. 화면 통로: 메서드 검사 제거, `sessionId` 붙은 이벤트 처리, 판 확인 제거, 소켓에 ui 메서드, 동시 처리 한도·답 크기 한도·대기 한도 제거 → 각각 해당 시험 실패. 프레임 이름 검사는 `ui::read_frame`과 `replay::read_frame` 두 겹이라 한쪽만 빼면 잡히지 않는다. 설정 적용: 더할 때 열린 탭 판정 제거, 뺄 때 바로 문 열기, `keep_capture`의 탐색 대기 검사 제거(검토 I1), 저장 락 제거(검토 I2, 세 번 모두 실패) → 각각 해당 시험 실패.
- 시험 기기(순정 모드): `e2e_replay` 10/10, `e2e_recording` 42/42(설정 적용 4개 포함. `a_capture_in_flight_when_closing_is_dropped`는 시간에 기대는 시험).

### 3-3 작업 3·4: 브라우저 통로, WebUI 뼈대, 여는 길 (2026-12-04)

- 업스트림 0줄. 등록은 `MainParts::PreProfileInit`, 리소스는 `embed_resources.py`(grit 없음). PDL에 `uiRequest`/`uiRespond`/`uiNotify`/`openUi`를 더하고 새 `BUILD.gn`을 넣은 첫 증분 빌드 8분 39초(어림 10~20분 안).
- 캐시 머리글은 `no-cache`(데이터 소스의 `no-store`는 업스트림 줄이 든다. `chrome://` 응답은 HTTP 캐시에 들어가지 않는다).
- 파이프 부하(`measure_pipe_load`, 시험이 데몬 노릇, 시험 기기): 다른 세션의 `Runtime.evaluate 1+1` 왕복이 쉴 때 중앙값 0.8ms·최대 2.6ms(128번). 프레임 400 KB 100번 왕복 2,567ms(하나 25.7ms), 모델 JSON 5 MB 548ms·20 MB 2,196ms. 그동안 evaluate 중앙값 3.1ms·**최대 667.7ms**(107번, 20 MB 모델이 지나가는 동안). 중앙값은 2b 기준(60ms) 안이라 미리 읽기 끄기·모델 나눠 읽기는 하지 않았다. 아주 큰 녹화를 여는 순간에는 에이전트 명령 하나가 0.7초쯤 늦을 수 있다.
- 확장 프로그램의 다시 여는 길(`extension_reopen_paths_change_nothing`): 이미 열린 화면 탭의 `tabs.duplicate`와 `tabs.reload`는 된다(`{"duplicate":"ok","reload":"ok"}`). 다시 열린 화면은 읽기만 하고 바꾸는 요청은 나가지 않는다(사람 입력이 없으므로).
- `e2e_webui` 41개 통과(124초).

### 3-3 작업 5: `pegboard-ui.patch` (2026-12-04)

- `chrome://feedback`과 같은 두 자리에 한 줄씩: `ExtensionTabUtil::PrepareURLForNavigation`(`tabs.create`·`update`, `windows.create`)과 `ChromeExtensionsClient::IsCapturableURL`(`captureVisibleTab`). 업스트림 2파일 6줄, **손 패치 합계 27파일 203줄**(3-2의 197에서 +6). 패치를 얹은 뒤(`apply.sh`) 빌드 14분 21초. 스크립트와 `chrome.debugger`는 업스트림이 이미 막는다(`Cannot access a chrome:// URL`).

### 3-3 작업 3~6 변형 (2026-12-04, 시험 기기, 묶음마다 한 번 빌드)

- 묶음 A(12개 실패): 설정의 에이전트 디렉터리 검사 제거(A1) → `agent_profile_gets_no_webui`; 브라우저의 메서드 목록 검사 무력화(A2) → `browser_refuses_methods_off_its_list`, `method_lists_match`; 바꾸는 요청의 사람 입력 검사 무력화(A3) → `changes_need_a_gesture`, `one_gesture_sends_one_change`, `confirmation_buttons_answer_with_a_click`, `keep_and_delete_need_a_click`; 주인 검사(A4) → `only_the_owner_may_answer_or_notify`; 프레임 경로 꼴 검사(A5) → `frames_load_by_well_formed_names_only`; `openUi` 경로 검사(A7) → `open_ui_accepts_only_its_paths`; `showSession`의 에이전트 탭 검사(A8) → `show_session_focuses_agent_tabs_only`; 패치의 열기 줄(A9) → `extension_cannot_open_the_page`. A6(`trusted-types` 지시어 줄 지움)은 실패를 내지 않았다: WebUI 데이터 소스의 기본값이 같은 `trusted-types;`라 같은 동작이다(같은 변형).
- 묶음 B: 시크릿 검사 제거(B1) → `incognito_and_guest_get_no_webui`; 사용자 활성화를 소비 대신 보기만(B2) → `one_gesture_sends_one_change`; 주인이 떠날 때 기다리던 요청 실패 제거(B3) → `pending_requests_end_when_the_owner_goes`; `openUi`가 사람 프로필이 아닌 창도 고름(B4) → `agent_session_cannot_see_or_open_the_page`; 패치의 찍기 줄(B5) → `extension_cannot_capture_the_page`.
- 묶음 C: Trusted Types 두 지시어를 모두 비움(C1) → `every_response_has_the_csp_and_no_store`.
- **주의(빌드)**: 변형을 되돌릴 때 `rsync -a`로 원본을 다시 덮으면 원본의 옛 수정 시각이 남아 빌드가 그 파일을 다시 컴파일하지 않는다. 그래서 묶음 B·C와 그 뒤 첫 일반 빌드에는 앞 묶음의 변형이 남아 있었다(B·C의 실패 목록에 앞 묶음 시험이 섞임, 일반 빌드 `e2e_webui` 33/41). 위 목록은 묶음마다 새로 넣은 변형의 시험만 적었다. 되돌린 뒤 `//pegboard`와 패치 파일을 모두 `touch`하고 다시 빌드하니 41/41이다. 변형을 되돌릴 때는 `rsync`에 `--no-times`를 주거나 `touch`한다.

### 3-3 작업 6·8 (2026-12-04)

- 화면 시험(`e2e_webui`의 작업 6 시험 11개, 시험이 데몬 노릇): 지금·확인 카드의 클릭 답, 머리글 흉내 막기, 녹화 거르기와 열기, 첫 사고에서 시작하는 재생과 다섯 고침, 방문한 페이지는 글과 복사, 보존·삭제의 클릭, 설정 왕복과 충돌, 데몬 없음 띠와 회복, 녹화 중 녹화의 2초 다시 읽기, 데몬 글이 링크·HTML이 되지 않음.
- 작업 8: `e2e_bootstrap`의 `daemon_listens_only_for_session_proxies`(포크의 데몬이 듣는 TCP는 세션 프록시 하나), `recording_open_shows_the_builtin_page`. 뒤의 시험은 처음 전체 묶음에서 한 번 실패했다: 시험 훅의 `tabs`가 창의 활성 탭을 두 번 적었다(활성 탭이 목록의 첫 탭이 아니면). 시험 훅을 고쳤다.

### 3-3 작업 9: 전체 확인과 배포 빌드 (2026-12-04)

- 개발 빌드 증분(위 두 번 말고) 16초~2분 48초(`//pegboard` 전체 `touch` 뒤 1분 59초), `package-dev.sh` 약 1~2분. 배포 빌드 증분 **15분 20초**.
- 배포 빌드 정적 확인: 프레임워크에 `PEGBOARD_TEST_UI_`와 시험 명령 이름 없음(개발 빌드에는 `PEGBOARD_TEST_UI_COMMANDS`·`LOG`), `PEGBOARD_TEST_` 문자열은 접두어 하나뿐(3d와 같음), 호스트 `pegboard`와 CSP 글(`trusted-types;`, `frame-ancestors 'none'`) 있음, "Pegboard Safe Storage" 있고 "Chromium Safe Storage" 없음.
- 표준 묶음(Sparkle 포함 개발 앱): `fork-cli` 15/15(62초), `webui` 41/41(124초), `fork-core` 356 통과·2 실패(1,276초): `recording_open_shows_the_builtin_page`(시험 훅 결함, 작업 6·8 절)와 `e2e_link`의 `download_behavior_fetch_and_screencast_are_per_session`("P1 still got frames after stopScreencast", 3a부터 있던 시험으로 3-3과 닿는 곳이 없다). 시험 훅을 고친 앱으로 다시 돌린 `fork-core` **358 통과, 0 실패**(1,241초, `e2e_webui` 41 포함). 시간에 기대는 흔들림으로 보고 따로 고치지 않았다.
- 사람 확인 목록: [phase3-3-notes/manual-check.md](./plans/phase3-3-notes/manual-check.md)(아직 안 함).

### 3-3 작업 10: 사이드 패널 관문 (2026-12-04, 멈춤)

- 156 소스 읽기. 사이드 패널 항목은 `SidePanelEntryId`(`side_panel_entry_id.h`의 `V(...)` 한 줄)와, 머리글이 `CHECK(action_item_)`로 요구하는 동작 ID(`chrome_action_id.h` 한 줄과 실행 중 동작 항목 만들기)가 있어야 한다. 보기 `SidePanelWebUIViewT`/`WebUIContentsWrapperT<T>`는 `TopChromeWebUIConfig::From`과 `static_assert(IsValidWebUIName(".Pegboard"))`(목록은 `tools/metrics/histograms/metadata/ui/histograms.xml`의 `TopChromeWebUIName`에서 생성) 때문에 WebUI 이름 한 줄과 `TopChromeWebUIController`·`TopChromeWebUIConfig`를 요구한다. 업스트림은 3줄 안팎으로 관문(10줄) 안이다.
- 멈춘 이유: 같은 호스트의 탭 화면도 `TopChromeWebUIController`가 되어 `WebUIPrimaryPageChanged`가 확대를 끄고(`ZoomDisableLock`, 100% 고정) 표시 방식이 `kUIElement`가 된다. 탭 화면의 확대는 접근성 항목이다. 피하려면 탭에서는 그 처리를 건너뛰는 덮어쓰기나 패널 전용 호스트(그러면 확장 막기 패치가 는다)가 필요해 설계를 다시 정해야 한다. 열린 항목으로 넘겼다.

### 3-3 작업 11: 감시와 159 미리 보기 (2026-12-04)

- `rebase/watch`에 화면이 기대는 업스트림 파일(WebUI 설정·데이터 소스·CSP, 확장 열기·찍기, 사용자 활성화). `rebase.sh check` 보고서에 "chrome://pegboard host upstream"(패치 뒤 `webui_url_constants.cc`의 `"pegboard"` 수). `test_rebase.sh` 49개(새 `pegboard_host_collision_reported`, 세기를 없애는 변형이 실패).
- 159 미리 보기(빌드 없이 임시 인덱스): `pegboard-ui.patch`는 `159.0.8154.59`에 깨끗이 얹힌다. 159에 `pegboard` 호스트는 없다.

### 3-3 보안 검토 반영 (2026-12-04)

- **I-1 클릭 보호.** 브라우저: `UiHandler`가 100ms마다(그리고 클릭이 셀 때) 탭을 보고, 탭이 앞으로 나오거나(보임 + 활성 탭) 창이 활성화되거나 문서가 뜬(`ready`) 뒤 1초 동안 바꾸는 요청·`showSession`·`copy`를 `too_soon`으로 거부한다(확인 창 `kLock` 1초와 같음). 페이지: 확인 카드는 확인마다 한 번 만들어 자리를 지키고(같은 목록이면 다시 만들지 않음, 새 카드는 뒤에), 같은 자리(문서 좌표와 폭)에 1초 머문 뒤에야 단추가 켜진다. 지금 화면에서 확인을 세션 위로. 녹화 삭제는 두 번(600ms~5초 사이의 두 번째 클릭). 카드는 확인 창처럼 세션·프로필, 분류와 문장, 남은 시간(1초마다).
  - 관찰: 거부 알림(`#notice`)이 뜨면 카드가 밀려 다시 1초를 기다린다(의도한 동작. `confirmation_buttons_answer_with_a_click`가 그것을 기다리게 고침).
  - 창 활성화를 따로 세는 까닭: 테스트 기기처럼 창이 비활성인 채로 합성 입력이 오면 탭 바뀜만 센다. 비활성 창으로의 실제 클릭은 먼저 창을 활성화하므로 보호된다.
- **I-2 캡처.** 탭 캡처는 탭을 따라간다: 웹 페이지(탭 B)의 `getDisplayMedia`가 고른 탭 A가 웹 페이지에서 뒤로 가기로 `chrome://pegboard`에 와도 트랙은 `live`였다(`a_captured_tab_shows_no_data`, 소스는 `--auto-select-tab-capture-source-by-title`). 대책: `IsBeingCaptured`이면 읽기 거부(`being_captured`), 프레임 안 내줌, 페이지는 "화면 공유 중"만. 트랙을 멈추면 페이지가 다시 읽는다. 바뀜 알림이 없어 100ms마다 본다. `IsBeingCaptured`는 썸네일·공유 선택 창의 탭 미리 보기에도 켜지므로 그동안도 내용이 사라진다(그쪽이 안전하다). 화면 전체·창 공유는 알아채지 못한다(M-3, architecture 11절 남는 위험).
- **작은 것.** 데몬이 개요의 세션 이름·프로필, 녹화 목록, 재생 모델의 manifest, 지난 결정의 세션 이름을 `display_text`로 넘긴다. `plain()`의 글자 집합을 데몬의 `is_format`·`is_invisible`과 맞췄다. `copy`는 제어·서식·안 보이는 글자가 든 글을 거부하고 페이지는 보이는 주소 그대로일 때만 복사 단추를 켠다. 데이터 소스를 `WebUIDataSource`에서 `URLDataSource`로 바꿔 프레임 요청의 화면을 `wc_getter`로 알고, 페이지마다 한도(16)를 그 화면에 세고 화면이 닫히면 기다리던 것을 실패로 끝낸다(`page_gone`). 모든 응답에 `Cross-Origin-Resource-Policy: same-origin`. `URLDataSource`의 기본값은 `Content-Type`을 보내지 않아 모듈 스크립트가 안 떴다(첫 실행 45개 중 34개 실패) → `ShouldServeMimeTypeAsContentTypeHeader`.
- 시험 기기 `webui` 45/45(새 시험 4개: `a_click_right_after_the_tab_comes_back_changes_nothing`, `a_card_that_comes_under_the_pointer_is_not_answered`, `frames_count_against_their_own_page`, `a_captured_tab_shows_no_data`).
- 변형(묶음마다 한 번 빌드, 되돌린 뒤 `//pegboard` 전체 `touch`):
  - 묶음 X(6개 실패, 변형마다 하나): 브라우저의 1초 검사 → `a_click_right_after_the_tab_comes_back_changes_nothing`; 캡처 중 읽기 거부 → `a_captured_tab_shows_no_data`(읽기 단언); `copy`의 글자 검사 → `copy_needs_a_gesture_and_a_short_text`; 프레임을 모두 한 페이지 번호로 → `frames_count_against_their_own_page`; CORP 빼기 → `every_response_has_the_csp_and_no_store`; 페이지 카드의 1초 → `a_card_that_comes_under_the_pointer_is_not_answered`.
  - 묶음 Y(3개 실패): 캡처 중 프레임 거부 → `a_captured_tab_shows_no_data`(프레임 단언); 카드를 늘 다시 만들기 → `a_card_that_comes_under_the_pointer_is_not_answered`; 삭제 한 번에 → `keep_and_delete_need_a_click`.
  - Rust: 목록·manifest의 `display_text` 빼기 → `recording_names_are_escaped_for_the_page`, `the_session_name_is_escaped`.
- 반영 뒤(깨끗한 트리에서 다시 빌드한 Sparkle 포함 개발 앱): `fork-core` **362 통과, 0 실패**(1,355초, `e2e_webui` 45 포함), `fork-cli` **15 통과, 0 실패**(63초). 배포 빌드 증분 2분 29초, 정적 확인 그대로(`PEGBOARD_TEST_` 접두어 하나, `PEGBOARD_TEST_UI_`·시험 명령 이름 없음, `frame-ancestors 'none'`·`same-origin` 있음, "Pegboard Safe Storage" 있고 "Chromium Safe Storage" 없음). 개발 증분 1분 37초~2분 44초. Rust 단위 시험 `pegboard-core` 553.

## 4단계 측정

### 4단계 작업 1: 의존성 (2026-12-04)

- 고른 판: `snow` 0.10.3, `spake2` 0.4.0(0.5는 아직 pre), `ed25519-dalek` 2.2, `x25519-dalek` 2.0.1, `sha2` 0.10, `hkdf` 0.12, `rustls` 0.23(공급자 `aws-lc-rs`, `ring`은 rustls가 더는 권하지 않음), `tokio-rustls` 0.26, `axum` 0.8, `rusqlite` 0.37(`bundled`), `security-framework` 3, 시험 `rcgen` 0.14, `proptest` 1. 툴체인 1.99에서 모두 빌드된다.
- 라이선스: 계획은 MIT/Apache-2.0만이라 했으나 dalek 계열과 `subtle`은 BSD-3-Clause, `aws-lc-sys`는 ISC·OpenSSL 섞임. `snow`, `spake2`가 이미 `curve25519-dalek`에 기대므로 피할 수 없다. `THIRD_PARTY.md`에 적었다.
- `snow` 0.10은 `curve25519-dalek` 5와 `digest` 0.11을, `spake2` 0.4와 dalek 2는 4와 0.10을 쓴다. 두 판이 함께 들어간다(크기 문제일 뿐).

### 4단계 작업 11: 명령마다 덧붙는 시간 (2026-12-04, 개발 기기 루프백)

- `per_call_overhead_is_measured`(가짜 데몬, 시험 서버, 릴레이 모두 한 프로세스): 새 스트림마다(CLI, 토큰 캐시 있음) p50 **9.3ms**, 붙든 스트림(MCP) p50 **0.86ms**, 데몬만 0.09ms. 루프백이라 TLS 왕복 지연이 0에 가깝다. 실제 서버를 거치면 새 스트림은 TLS·웹소켓 연결 2왕복 + Noise 1왕복이 더해진다(설계 7절 위험 5의 목표 p50 1초 안은 같은 지역이면 넉넉할 것으로 본다 [미확인: 두 기기 측정은 작업 16]).

### 4단계 작업 14: 이미지 (2026-12-04, 개발 기기, colima)

- `docker build -f server/Dockerfile -t pegboard-server:local .`(linux/arm64, 빈 캐시): **4분 47초**, 이미지 **62.7MB**(distroless `cc-debian12:nonroot` + 9.7MB 실행 파일).
- 컨테이너 확인: 인증서 파일로 띄운 이미지에 `account add` → 바깥의 `pegboard login --bootstrap --ca-file` → `whoami`, 감사 `account.add`, `bootstrap`, `auth.ok`, `check` 0, `backup` 0. 기본 CMD(`--plain-http --trust-proxy`)는 경고 줄을 내고 `health`가 0. 사용자는 `nonroot`.
- `docker compose config`, `caddy validate`(caddy 2.8.4) 통과.
- linux/amd64: 개발 기기의 docker CLI에 buildx가 없어 옛 빌더가 `--platform`의 중간 이미지를 찾지 못했고(`does not provide the specified platform`), amd64 컨테이너 안의 직접 빌드는 qemu 에뮬레이션에서 `aws-lc-sys`를 컴파일하던 `cc`가 SIGSEGV로 죽었다. 코드 문제가 아니라 에뮬레이션 문제로 보고, amd64 이미지는 서버 머신에서 직접 빌드한다(그 머신의 아키텍처로 된다).

### canary 5: Chromium `156.0.8078.157`로 손으로 옮기기와 canary 5a (2026-12-17)

- 대상: VersionHistory(mac/extended)에 156 판(`.149` 12-08, `.157` 12-15)과 160 판(`.20` 12-09, `.45` 12-16)이 함께 있다. `rebase.sh run`의 `preflight`는 `latest.json`의 가장 새 판(160)만 받으므로 `.157`은 3d 작업 2처럼 손으로 옮겼다(브랜치 `rebase/156.0.8078.157`, `CHROMIUM_VERSION` 커밋 하나). 블로그의 CVE: `.149` Critical 3·High 21·Medium 1, `.157` Critical 1·High 7·Medium 1.
- 날마다의 `check`가 트리를 보지 못했다(`tree: no-tree`): 저장소 본 사본에 `target/dev.env`가 없었다. 판 조회와 늦음 알림만 됐다.
- `fetch.sh` **365초**(태그 받기 + `gclient sync -D`), `PEGBOARD_APPLY_FORCE=1 apply.sh` **34초**, 패치 12커밋 모두 깨끗이(충돌 0, 3-way 0). `budget.sh` 그대로(업스트림 파일 27, 203줄). `clipboard-mac-seqno.patch`는 유지(156).
- **개발 빌드 1시간 52분 16초**(6736초, `-j 8`), **배포 빌드 2시간 0분 5초**(7205초, `-j 8`). 작업 2(1시간 39분 + 1시간 25분)보다 길다: 이 기기의 OS 업데이트로 macOS SDK 경로가 바뀌어 배포 산출 디렉터리도 거의 빈 상태로 다시 만들었다.
- 시험 기기(개발 앱 `.157`, Sparkle 포함, `remote-test.sh`): `fork-core` **392 통과, 0 실패**(1485초), `fork-cli` **16 통과, 0 실패**(61초). 저장소 스크립트 시험: `test_release.sh` 72/72, `test_rebase.sh` 49/49, `test_remote_test.sh` 9/9, `test_release_args.sh`, `test_appcast.py`, `test_upstream.py`, `test_rebrand_strings.py`, `test_copy_webui_logos.py` 통과.
- `release.sh preflight 5`: 처음에 4개 실패. 본 사본의 `vendor/`(Sparkle, agent-browser)가 비어 있었고, 그 탓에 업데이트 키 서명 두 항목도 실패로 나왔다. `scripts/fetch-sparkle.sh`, `scripts/fetch-agent-browser.sh --locked`(체크섬 맞음) 뒤 PASS, 키체인 창 없음.
- `PEGBOARD_RELEASE_TO=dmg release.sh canary 5`: package 55초, notarize 84초(`Accepted`, 문제 0), dmg 104초(`Accepted`, 문제 0). DMG `Pegboard-156.0.8078.157-pb.5.dmg` 206 MB, SHA-256 `e08ef6becdffa3a345f7bc8177b4e3a5bf052c973341d4b65446bdef35bb236e`. 안의 앱 `PegboardVersion` `156.0.8078.157-pb.5`, `spctl` "Notarized Developer ID".
- 시험 기기 `e2e_release`(DMG에서 꺼낸 서명 앱, `browser/rebase/suites`에 한 줄을 임시로 더해 `remote-test.sh`로): **6/6 통과**(92초).
- `--dry-run` 뒤 게시(사용자 승인 2026-12-17): 107초(Pages 46초 포함). 프리릴리스 `v156.0.8078.157-pb.5`(대상 커밋 `2c77836`), appcast 항목 5 `canary`, `pegboard:highest` 4 → 5, 항목 4(stable) 그대로. 따로 확인: 공개 주소에서 다시 받은 DMG의 SHA-256이 같음, Pages의 `appcast.xml`이 `gh-pages`와 바이트까지 같고 `appcast.py check --signed` 통과.

### 5b 작업 10: 원격 화면과 조작 (2026-12-18)

- 개발 증분 빌드: `//pegboard`만 바뀌어 29초(링크 포함). 손 패치 그대로(업스트림 파일 27, 203줄, 증가 0).
- 시험 기기(개발 앱): 첫 바퀴 `fork-core` 393 통과·3 실패, `fork-cli` 16/16. 실패 셋: (1) `e2e_screen`이 "10초 안에 그림 없음": 가만히 있는 페이지는 screencast가 첫 그림 뒤에 새 그림을 내지 않는데 시험이 두 번째 그림을 기다렸다(고친 뒤 첫 그림 10ms, 다시 그리기 0번. 첫 그림이 안 오면 `Page.captureScreenshot`으로 세 번까지 다시 그리게 하는 보강은 남김). (2) 페이지가 `/remote/…`에 있어 상대 경로 `live/…`가 `index.html`로 풀림. (3) 페이지 자신의 blur 처리기가 먼저 `release`를 보내 브라우저가 거둘 조작이 없었음(시험이 페이지 쪽 release를 막고 브라우저의 것을 본다). 고친 뒤 `webui` 48/48, `remote-ui` 26/26, `screen` 1/1.
- 변형(시험 기기, 하나씩 넣고 증분 빌드): C++ 9개(활성화 검사, 탭이 물러날 때 거두기, 조작 없을 때 입력 거절, `remote.screen.control`의 ★, JPEG만, 앞자리 0, 스트림 ID 꼴), JS 3개(사람 사건만, 고정 오류 문구, 입력의 그림 번호), 안내 문구, 데몬 `command.exec`의 `human_control` 검사 두 줄 모두 이름 붙인 시험이 잡았다. `if (false)`는 `-Wunreachable-code`, 쓰이지 않는 변수는 `-Wunused-variable`로 빌드가 막히므로 변형은 런타임에 거짓인 조건(`&& method.empty()`)으로 넣는다.
- 정한 값(설계 3a 81~99): 조작은 6초 임대이고 스트림이 끝나면 곧바로 꺼짐, 화면 스트림은 릴레이에서 기기당 2·전체 4, 보는 쪽 2, 입력은 어느 1초에도 60개, 프레임 한 변 4096 이하, 가만히 있는 화면은 60초마다 빈 신용으로 스트림 유지, 입력은 보여 준 그림 번호와 그 탭 ID를 싣고 원격이 탭이 다르면 거절.
- G7(서버를 거친 두 기기의 지연과 대역폭)은 작업 11의 두 기기 확인에서 잰다.

