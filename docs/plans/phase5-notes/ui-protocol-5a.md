# `chrome://pegboard` 5a 화면 통로 프로토콜 (작업 8)

데몬 쪽(Rust)은 작업 8에서 만들었다. 이 문서는 브라우저 쪽(C++ `//pegboard/webui`, `//pegboard/devtools`, 확인 창, 페이지 JS)을 짤 사람이 이것만 보고 짤 수 있게 꼴을 정한다. 데몬 코드: `crates/pegboard-core/src/ui/{remote.rs,policy.rs,methods.rs}`, `service.rs`의 `ui_call`, 계정 일은 `crates/pegboard-remote/src/agent/page.rs`.

## 1. 바뀌지 않는 것

- 통로는 3-3 그대로다: 페이지 → `chrome.send("request", [cb, method, paramsJson])` → `UiBroker` → 이벤트 `Pegboard.uiRequest {requestId, method, params}` → 데몬이 `Pegboard.uiRespond {requestId, result | data | error, message}`. 알림은 `Pegboard.uiNotify {topics}`(내용 없음).
- 메서드 목록과 ★는 `browser/pegboard/webui/pegboard_ui_methods.h`와 `crates/pegboard-core/src/ui/methods.rs` 두 곳. 작업 8에서 **헤더 사본에 15개와 토픽 `devices`를 이미 더했다**(27개, 토픽 5개). 시험 `ui_remote::method_lists_match_including_phase5`가 헤더 파일을 읽어 둘을 비교한다.
- ★(바꾸는 요청)는 브라우저가 `TakeClick()`(1초 안정 + 사용자 활성화 소비)을 통과할 때만 보낸다. 아니면 `too_soon`·`needs_click`. 데몬은 활성화를 볼 수 없다.
- 읽기 요청은 탭이 캡처 중이면 `being_captured`(브라우저). 원격 화면·기기 화면도 같다(3a-11).
- 이 메서드들은 **코어 API 소켓에 없다**(`service.rs` 시험 `socket_offers_no_viewer_methods`). MCP에도 없다.

## 2. 공통 규칙

**계정 없음.** 이 기기가 계정에 없으면(데몬이 시작할 때 `remote.json`이 없었음) 아래 5a 메서드는 모두 오류 `no_account`로 답한다(`policy.local.*`는 계정과 상관없이 답한다). 페이지는 `remote.browsers`가 `no_account`면 원격·기기·"모든 기기" 설정을 숨긴다. 로그인 뒤에는 데몬(브라우저)을 다시 띄워야 보인다.

**원격 글.** 원격 머신·서버·기록에서 온 모든 글(릴레이·기기 이름, 세션 이름, 주소, 확인 내용, 감사 줄, 오류 메시지)은 JSON 문자열 그대로 온다. 이름과 확인 내용은 데몬이 제어·서식·방향·보이지 않는 문자를 `\u{…}`로 바꾸고 길이를 자른다(`display_text`, 3b와 같음). 페이지는 **`textContent`로만** 넣고 링크·HTML로 만들지 않는다(3-3 U15). 원격 녹화 모델(`remote.recordings.get`)의 글은 로컬 모델과 같은 취급(이미 `replay_view.js`가 글로만 쓴다).

**프로필 이름.** 원격 세션·확인의 `profile`은 원격 머신의 브라우저 프로필 디렉터리 이름(`PegboardAgent`, `PegboardAgent-<이름>`, 3a-8)이다. 릴레이 상한의 pegboard 프로필 이름(`default`)과 섞지 않는다.

**`browser` 값.** 원격 브라우저는 릴레이의 구성원 ID(`r_` + 소문자 base32 16자, 예 `r_cccccccccccccccc`). 이 머신은 `local`(페이지 안에서의 이름). 원격 메서드는 `local`을 받지 않는다(로컬은 3-3 메서드). 녹화 ID(`r_` + 8자)와는 길이로 구별된다.

**오류 코드** (`uiRespond.error`, `message`는 짧은 영어; 원격에서 온 메시지는 이스케이프되어 300자 이하):

| 코드 | 뜻 | 화면 |
|---|---|---|
| `no_account` | 계정 없음(또는 이 기기가 계정에서 빠짐) | 원격 부분을 숨김 |
| `not_allowed` | 이 기기에 그 수준이 없음(`manage` 없이 grant·감사, 릴레이가 거절) | "권한 없음" |
| `denied` | 사람이 확인 창에서 거절하거나 창을 닫음 | 조용히(바뀐 것 없음) |
| `timeout` | 확인 창에 60초 안에 답 없음(데몬), 또는 브라우저 시간 한도 | "시간 초과" |
| `no_dialog` | 확인 창을 띄울 수 없음(사람 프로필 창 없음, 순정 모드) | "Pegboard 창을 열 수 없음" |
| `busy` | 다른 계정 바꾸기가 답을 기다림(한 번에 하나) | 잠시 뒤 |
| `conflict` | 동기화 설정: 다른 기기가 먼저 바꿈(409). `policy.local.set`: 파일이 바뀜 | 다시 읽고 보여 줌 |
| `offline` | 릴레이에 닿지 않음 | "릴레이 꺼짐" |
| `outdated` | 릴레이·구성원이 옛 판(S3) | "릴레이 X가 옛 판이다. 업데이트 뒤 다시" |
| `not_found` | 없는 녹화·세션·확인·구성원·프레임(남의 것도 같은 답) | |
| `bad_params`, `too_large`, `remote_failed`, `internal` | | |
| `too_soon`, `needs_click`, `being_captured`, `daemon_unavailable` | 브라우저가 만드는 것(3-3 그대로) | |

**시간 한도(브라우저 `UiBroker`).** 지금은 15초(`recordings.get`만 30초). 바꿀 것:
- `remote.recordings.get`: 30초(`recordings.get`과 같이).
- `account.grant`, `account.ungrant`, `account.rename`, `account.remove`, `settings.sync.set`: **90초**. 데몬은 이 요청 안에서 확인 창을 띄우고 사람의 답을 60초까지 기다린 뒤 서명·기록한다(망 포함). 15초면 사람이 답하기 전에 페이지가 `timeout`을 보고, 그 뒤 승인되면 화면과 기록이 어긋난다.

## 3. 메서드

★는 바꾸는 요청. ✔는 그 위에 네이티브 확인 창(4절)을 데몬이 띄운다.

### `remote.browsers {}`
계정의 살아 있는 릴레이와 이 기기의 수준. 검증한 기록을 이 요청 때 다시 읽는다.
```json
{"me": {"id": "d_aaaaaaaaaaaaaaaa", "name": "this-mac"},
 "browsers": [
   {"browser": "r_cccccccccccccccc", "name": "office-mac", "os": "macos",
    "online": true, "version": "0.5.0",
    "levels": ["use", "manage", "recording.read", "confirm"],
    "confirm": "connected"}]}
```
- `online`, `version`: 서버가 말한 것(못 물으면 `null`). 그렇게 표시한다("서버가 본 상태").
- `levels`: 이 기기가 그 릴레이에 가진 것. 기록 화면의 브라우저 선택은 `recording.read`(또는 `manage`)가 있는 것만, 지금 화면의 원격 묶음은 `use`가 있는 것만.
- `confirm`: 확인 스트림 `connected` · `connecting` · `off`(수준 없음).

### `remote.sessions {browser}`
그 릴레이에서 **이 기기가 만든** 원격 세션(`core` 채널 `session.list`; 릴레이가 거르고 데몬이 `origin.device`로 한 번 더 거른다). 3-3 `overview.sessions`와 같은 `SessionInfo` 꼴, `name`·`profile`(디렉터리 이름)·`origin.deviceName`은 이스케이프, `token` 없음.
```json
{"sessions": [{"id": "s_abcdefgh", "name": "shopping", "profile": "PegboardAgent", "tabGroupId": 3,
  "targets": ["…"], "state": "active", "recordingId": "r_abcdefgh", "createdAt": "…",
  "lastActivityAt": "…", "policy": {…}, "allowedForSession": [],
  "origin": {"via": "relay", "device": "d_aaaaaaaaaaaaaaaa", "deviceName": "this-mac"}}]}
```

### `remote.recordings.list {browser, filter?, cursor?, limit?}`
3-3 `recordings.list`와 같은 인자(`filter` `all`·`failed`·`kept`, 기본 `all`; `limit` 1~100, 기본 50)와 같은 답 꼴(`recordings`, `total`, `next`, `totalBytes`, `keptBytes`). 원격의 `recording` 채널(`recording.read` 또는 `manage`, S10). keep·삭제는 없다(하지 않는 것).

### `remote.recordings.get {browser, recordingId}`
재생 모델. `recordings.get`과 같은 함수가 원격에서 만든 것(작업 7 `recording.model`)이라 꼴이 같다. 16 MiB 넘으면 `too_large`. 프레임 주소는 5절.

### ★`remote.confirm.respond {confirmId, answer}`
원격 확인 카드의 답. `confirmId`는 카드의 것(**보는 데몬이 만든 ID**, 릴레이의 ID가 아님). `answer`: `approve` · `deny` · `allowForSession`(카드의 `offerAllowForSession`이 참일 때만, 아니면 `bad_params`). 답 `{}`. 이미 답했거나(네이티브 창이 먼저) 끝난 것은 `not_found`(먼저 답한 쪽이 이김, 3-3 U20). 이 답으로 네이티브 창은 닫힌다(데몬이 `cancelConfirmation`).

### `account.members {}`
"기기" 화면. 검증한 기록에서.
```json
{"me": "d_aaaaaaaaaaaaaaaa",
 "members": [{"id": "d_bbbbbbbbbbbbbbbb", "kind": "device", "name": "laptop-2", "os": "macos",
              "alive": true, "addedBy": "d_aaaaaaaaaaaaaaaa", "addedSeq": 4}, …],
 "grants": [{"relay": "r_cccccccccccccccc", "device": "d_bbbbbbbbbbbbbbbb", "levels": ["use"]}],
 "presence": [{"relay": "r_cccccccccccccccc", "online": true, "lastSeen": "…", "version": "0.5.0"}],
 "manages": ["r_cccccccccccccccc"]}
```
- `members`에는 폐기된 것도 있다(`alive: false`, 흐리게 또는 숨김).
- `presence`는 서버의 말(못 물으면 `null`).
- **`manages`에 있는 릴레이의 줄에만** 권한 주기·빼기 단추를 보인다. 데몬이 요청 때 다시 검사한다. 빼기는 자기 기기 줄이면 `manage` 없이도 보인다(기록 검증기와 같음).
- 새 구성원 승인은 단추 없이 "터미널에서 `pegboard approve <코드>`" 안내만(K22).

### ★✔`account.grant {relay, device, levels}` / ★✔`account.ungrant {relay, device, levels}`
`levels`: `use`, `manage`, `recording.read`, `screen.view`, `screen.input`, `confirm`, `credential.provide` 중 하나 이상(모르는 이름은 `bad_params`). grant는 이 기기가 그 릴레이에 `manage`가 있어야 하고, ungrant는 그것 또는 `device`가 이 기기. 아니면 확인 창 없이 `not_allowed`. 사람이 승인하면 서명·기록하고 `{}`, 토픽 `devices`. 옛 판 구성원이 있으면 `outdated`.

### ★✔`account.rename {member, name}`
`name`: 앞뒤 공백 뺀 1~64자, 제어·보이지 않는 문자 없음(기록 규칙이 다시 본다). `{}`.

### ★✔`account.remove {member}`
기기나 릴레이를 폐기. 이 기기 자신은 `bad_params`(터미널의 `pegboard logout`). `{}`. 폐기 뒤 계정 키 세대 교체는 계정 역할이 한다.

### `account.audit {browser, limit?}`
릴레이 감사 꼬리(`admin` 채널 `relay.audit.tail`, S19). `limit` 1~500, 기본 100. `manage`가 없으면 데몬이 `not_allowed`(그때는 "감사 보기" 단추를 숨긴다). 답은 릴레이의 답 그대로(작업 6 꼴: 감사 줄들, 값 없음).

### `settings.sync.get {}`
```json
{"settings": {"v": 1, "version": 3,
   "policy": {"deny": ["eval"], "neverSkipConfirm": [], "forceNoLocalhost": false,
              "forbidPrivateNetwork": false, "forbidClipboard": true, "requireAllowDomain": false},
   "recording": {"maxAgeDays": 14, "screenOffDomains": ["bank.example"], "forbidRecordExtras": []},
   "relays": {"r_cccccccccccccccc": {"profiles": null, "deny": [], "maxSessions": 2}}},
 "version": 3}
```
아직 없으면 `{"settings": null, "version": null}`. 이 기기가 계정 키를 못 받았거나 설정을 지금 읽을 수 없으면 `remote_failed`(메시지로 이유).

### ★✔`settings.sync.set {settings, basedOn}`
`settings`: `{policy?, recording?, relays?}`(위 꼴, `v`·`version`은 보내지 않는다; 모르는 칸은 `bad_params`). `basedOn`: 읽은 `version`(없었으면 `null`). 읽은 판이 지금과 다르면 확인 창 없이 `conflict`(다시 읽어 보인다). 바뀐 것이 없으면 `bad_params`. 승인 뒤 서명·봉인·기록, 답 `{"settings": {...}, "version": 4}`, 토픽 `settings`. 서명 사이에 다른 기기가 앞서면 `conflict`.

### `policy.local.get {}`
이 기기의 `config.toml` `[policy]`(S17, "이 기기").
```json
{"policy": {"deny": ["eval"], "neverSkipConfirm": ["upload"], "forceNoLocalhost": false,
            "forbidPrivateNetwork": true, "forbidClipboard": false, "requireAllowDomain": false,
            "forbidRecordExtras": ["network"]},
 "version": "142-0123456789abcdef",
 "classDefaults": {"navigate": "allow", …}}
```

### ★`policy.local.set {policy, expectedVersion}`
`policy`는 위 일곱 칸 모두. `neverSkipConfirm`은 `upload`·`state`만(`bad_params`). `settings.set`처럼 다른 표·주석을 지키고, 읽은 뒤 파일이 바뀌었으면 `conflict`, 심볼릭 링크면 거부. 저장 뒤 곧바로 적용(조이는 것은 열린 세션에, 푸는 것은 열린 세션이 모두 닫힌 뒤), 토픽 `settings`. 답 `{"policy": {...}, "version": "…"}`. 로컬 설정이라 네이티브 확인 창은 없다(★ 활성화만).

### `overview`에 더한 것
`"remotePending": [...]`: 기다리는 원격 확인 카드. 각 항목은 `pending`의 항목(3b `ConfirmRequired`)과 같은 꼴에 `remote` 칸이 붙는다.
```json
{"confirmId": "<보는 데몬의 32자>", "sessionId": "s_abcdefgh", "sessionName": "shopping",
 "profile": "PegboardAgent", "class": "upload", "details": [{"label": "…", "value": "…"}],
 "offerAllowForSession": false, "expiresAt": "2026-12-07T00:01:00Z",
 "remote": {"relay": "r_dddddddddddddddd", "relayName": "home-mac"}}
```
카드 머리는 "원격: home-mac", 세션 ID 먼저(3-3 U20), 답은 `remote.confirm.respond`. 새로 올라온 카드의 단추는 1초 흐림(3a-10, `too_soon`).

## 4. 네이티브 확인 창 요청 (`Pegboard.requestConfirmation`에 더함)

데몬→브라우저 명령은 3b의 `Pegboard.requestConfirmation`/`cancelConfirmation`/이벤트 `confirmationAnswered`를 그대로 쓰고, 인자 `kind`와 `remote`·`summary`를 더한다. 답 이벤트는 그대로 `{confirmId, answer}`(`approve`·`deny`·`allowForSession`; 창이 닫히면 `deny`).

**PDL 변경(제안).** `browserContextId`, `targetIds`, `sessionId`, `sessionName`, `profileDirectory`, `actionClass`를 `optional`로, 새 `optional string kind`, `optional string summary`, `optional RemoteHead remote`(`type RemoteHead extends object properties string relay; string relayName`). 어떤 칸이 있어야 하는지는 `kind`로 브라우저가 검사한다:

| `kind` | 있어야 하는 칸 | 없어야 하는 칸 | 창이 뜨는 곳 |
|---|---|---|---|
| 없음 또는 `command`, `remote` 없음 | 3b 그대로 | `summary` | 3b 그대로(에이전트 프로필 창) |
| `command` + `remote` (원격 확인, S13) | `sessionId`, `sessionName`, `profileDirectory`, `actionClass`(`upload`·`state`), `details`, `offerAllowForSession`, `remote{relay, relayName}` | `browserContextId`, `targetIds`, `summary` | 사람 일반 프로필의 가장 최근 창(`openUi`의 U23 규칙). 에이전트 프로필 검사는 하지 않는다(`profileDirectory`는 원격 머신의 이름, 보이기만) |
| `account` (S8, 6.8) | `summary`, `details`, `offerAllowForSession: false` | `browserContextId`, `targetIds`, `sessionId`, `sessionName`, `profileDirectory`, `actionClass`, `remote` | 위와 같음 |

예:
```json
{"confirmId": "9f…(32자)", "kind": "account",
 "summary": "laptop-2에게 office-mac의 화면 조작 권한을 준다",
 "details": [{"label": "릴레이", "value": "office-mac (r_cccccccccccccccc)"},
             {"label": "기기", "value": "laptop-2 (d_bbbbbbbbbbbbbbbb)"},
             {"label": "권한", "value": "screen.input"}],
 "offerAllowForSession": false}
```
```json
{"confirmId": "4a…(32자)", "kind": "command",
 "remote": {"relay": "r_dddddddddddddddd", "relayName": "home-mac"},
 "sessionId": "s_abcdefgh", "sessionName": "shopping", "profileDirectory": "PegboardAgent",
 "actionClass": "upload", "details": [{"label": "…", "value": "…"}], "offerAllowForSession": false}
```

- **그리기.** `account`: 제목 "Pegboard 계정 바꾸기", 큰 글로 `summary`, 아래 `label: value` 줄, 단추 [승인]·[취소]. 원격: 머리 "원격: <relayName>", 그 아래는 3b 확인 창 그대로(세션 ID 먼저, 이름 흐린 둘째 줄, 분류 문장, 줄들, 남은 시간). 모든 글은 글로만(뷰의 라벨), 기본 포커스 [취소], 1초 뒤 활성(3b·S22와 같은 잠금), 75초 뒤 스스로 닫힘(이벤트 없음; 데몬은 60초 뒤 `cancelConfirmation`).
- **검사(브라우저).** 3b 한도 그대로(`confirmId` 소문자 16진 32자, 줄 40개, 라벨 40자, 값 1000자, 열린 창 16개), `summary` 300자 이하, `relayName` 61자 이하(60자와 `…`), `relay`는 `r_`+16자. `kind`가 모르는 값이거나 표의 칸 규칙을 어기면 -32000. 문장은 데몬이 검증한 기록의 이름으로 만들었고 이미 이스케이프되어 있다.
- **ID.** 원격 확인의 `confirmId`는 보는 데몬이 새로 만든 것이다. 릴레이·원격의 ID는 브라우저에 가지 않는다.
- **답의 길.** 데몬은 컨트롤 연결의 `confirmationAnswered`를 3b 중개자와 이 화면 둘 다에 넘기고, 각자 자기 ID만 받는다. `account` 질문은 `approve`만 승인으로 친다.

## 5. 원격 녹화 프레임 경로

- 로컬(그대로): `chrome://pegboard/frame/<녹화 ID>/<타깃 32자 대문자 16진>/<숫자 6~10>.jpg` → `recordings.frame {recordingId, name}`.
- 원격(새로): `chrome://pegboard/frame/<릴레이 ID>/<녹화 ID>/<타깃>/<숫자>.jpg` → **같은 메서드** `recordings.frame {recordingId, name, browser}`. 첫 칸이 `r_` + 소문자 base32 16자(18자)면 원격, `r_` + 8자(10자)면 로컬. 새 메서드는 없다(목록 그대로).
- C++ 할 일: `ParseFramePath`가 선택적 첫 칸을 받아 `browser`를 돌려주고, `UiBroker::RequestFrame`이 `browser`가 있을 때만 params에 넣는다. 원격 프레임도 `recordings.frame`으로 가므로 시간 한도는 15초.
- 머리: 데이터 소스가 이미 `AllowCaching() == false`(응답 `Cache-Control: no-cache`, 3-3 9a와 같음; `chrome://` 응답은 HTTP 캐시에 들어가지 않는다). 캡처 중이거나 이 페이지가 아니면 404(그대로). 새 머리는 없다.
- 데몬은 원격 프레임을 **메모리에만** 둔다: 최근 64 MiB(가장 오래 안 쓴 것부터 버림), 한 장 8 MiB 이하. 보는 기기의 디스크에 쓰지 않는다(시험 `remote_recording_frames_never_touch_disk`).
- 페이지: 원격 녹화의 재생 보기는 `replay_view.js`에 프레임 주소 함수만 다르게 준다(`frame/${browser}/${id}/${name}`).

## 6. 알림 토픽

`kUiTopics`에 `devices`를 더했다(헤더 사본 수정 완료, 5개). 페이지는 받으면 다시 읽는다:

| 토픽 | 언제 | 다시 읽을 것 |
|---|---|---|
| `confirmations` | 원격 확인이 오고 감(답, 끝남, 스트림 끊김) — 로컬과 같은 토픽 | `overview` (`pending`, `remotePending`) |
| `devices` | 이 화면이 계정을 바꿨을 때(성공·실패 모두) | `account.members`, `remote.browsers` |
| `settings` | `settings.sync.set`, `policy.local.set` 저장 | `settings.sync.get`, `policy.local.get`, `settings.get` |

다른 기기가 기록을 바꾼 것은 알림이 오지 않는다(데몬이 기록 변화를 화면에 알리지 않음). 기기 화면은 보이는 동안 30초마다 다시 읽는다.

## 7. 페이지에 남은 일 (브라우저 쪽, 다른 에이전트)

1. `pegboard_ui_methods.h`는 이미 27개·토픽 5개. `ui_broker.cc`의 시간 한도: `remote.recordings.get` 30초, 2절의 다섯 메서드 90초.
2. `pegboard_ui.cc` `ParseFramePath`·`ServeFrame`과 `ui_broker` `RequestFrame`에 `browser`(5절). 단위 시험(로컬 경로 그대로, 18자 릴레이 칸, 그 밖 404).
3. `pegboard_protocol.pdl`과 `pegboard_handler.cc`의 `requestConfirmation`에 `kind`·`summary`·`remote`(4절 표의 검사), 사람 프로필 창에 띄우기(`open_ui`의 창 고르기 재사용).
4. 확인 창(`//pegboard/ui` 확인 창): `account` 모양, 원격 머리줄. 3b 잠금·포커스·75초 그대로.
5. 리소스: `devices.js`(`/devices`, 왼쪽 링크 다섯째, `manages`로 단추), `remote.js`(지금 화면의 릴레이별 원격 묶음), `recordings.js`(브라우저 선택, 원격 목록·재생), `confirmations.js`(`remotePending` 카드, 머리 "원격"), `settings.js`("이 기기" = 3-3 녹화 + `policy.local.*`, "모든 기기" = `settings.sync.*`, 계정 없으면 숨김, `conflict`면 다시 읽어 보임).
6. `no_account`면 원격·기기·모든 기기를 숨김. 원격 글은 `textContent`만. 1초 흐림(`too_soon`)을 원격 카드·기기 단추·"모든 기기" 저장에. 캡처 중 띠만.
7. 시험(`e2e_remote_ui.rs`, 시험 기기): 계획 작업 8의 목록 그대로. 데몬 노릇을 하는 시험은 이 문서의 답 꼴을 쓴다.
