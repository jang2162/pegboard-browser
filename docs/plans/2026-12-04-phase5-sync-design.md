# 5단계 설계: 설정 동기화와 원격 편의

- 작성일: 2026-12-04
- 상태: **설계 확정(2026-12-07), 5a 구현 중.** 9절의 질문에 사용자가 따로 답하지 않아 모두 제안대로 확정했다. 4단계와 3-3이 `main`에 병합된 뒤(`50c2193`) 그 위로 다시 얹고 병합된 코드에 맞춰 고쳤다(3a절). 구현하며 처음 제안과 달라지는 곳은 3a~4처럼 그 자리에 "처음 제안은 …"으로 적는다.
- 기반: [roadmap.md 5단계](../roadmap.md#5단계-설정-동기화와-원격-편의) 할 일 1~6, [architecture.md](../architecture.md) 결정 4(원격은 명령 단위), 10절(Pegboard 설정 동기화 "서버 정책은 조이기만", 비밀번호와 확장 프로그램), 11절(녹화 데이터 접근 통제, 남는 위험), [4단계 설계](./2026-12-04-phase4-relay-design.md)(종단 간 채널 K1·K2, 계정 기록 K3, 수준 K4, 상한 K9, 허용목록 K10, 출처 K11, 5단계 자리 6.13), [3-3 설계](./2026-12-04-phase3-3-builtin-ui-design.md)(`chrome://pegboard`, 화면 통로 U4·U5, 활성화 U9, 프레임 U7, 설정 U19, 확인 U20), [3b 설계](./2026-11-25-phase3b-browser-ui-design.md)(확인 창), [2b 설계](./2026-11-17-phase2b-recording-design.md)(녹화, 화면 끄기, 사람 개입), [2a 설계](./2026-11-13-phase2a-mcp-and-policy-design.md)(정책, 동작 분류)
- 조사 기준: 처음 `main` `9c0df61`, `phase4-relay` `c59d2a4`, `phase3-3-builtin-ui` `bfee288`. 고친 기준: `main` `50c2193`(4단계와 3-3 병합 뒤).

## 용어

4단계 용어(기기, 릴레이, 구성원, 서버, 계정 기록, 종단 간 채널, 상한, 원격 세션)를 그대로 쓴다. 더하는 것:

- **보는 기기**: 원격 세션을 `chrome://pegboard`로 보는 사람의 기기. 보통 그 세션을 만든 기기와 같다(노트북).
- **로컬 데몬의 계정 역할**: 보는 기기의 `pegboardd`가 기기 키로 서버와 릴레이에 붙는 일(6.2). 4단계에서는 CLI와 MCP 서버만 붙었다.
- **동기화 설정**: 계정의 모든 구성원에게 가는 설정 묶음. 각 머신의 로컬 설정을 조이기만 한다(6.4).
- **계정 키**: 계정 구성원만 아는 대칭 키. 세대(epoch)가 있고, 구성원이 빠지면 새 세대로 바뀐다(6.4.3).
- **로그인 도움**: 원격 세션의 로그인 페이지에 보는 기기의 비밀번호 관리 확장이나 패스키가 로그인 정보를 주는 일(6.9).
- **도움 탭**: 로그인 도움을 하는 동안 원격 데몬이 새로 연 깨끗한 탭(6.9.3).
- **잡아 두기**(hold): 로그인 도움 동안 그 에이전트 프로필의 에이전트 명령을 모두 멈춰 두는 것(6.9.3).
- **대리 양식 창**: 보는 기기의 사람 프로필에 Pegboard가 띄우는 작은 창. 주소는 원격 로그인 페이지의 출처이고, 내용은 Pegboard가 만든 고정 양식이다(6.9.4).

## 1. 의도

4단계가 끝나면 원격 머신의 브라우저를 로컬과 같은 명령으로 부릴 수 있다. 그러나 사람은 원격에서 무슨 일이 일어나는지 보지 못하고, 원격 세션의 확인 창은 아무도 없는 원격 화면에 뜨고, 녹화는 원격 디스크에 갇혀 있고, 에이전트가 로그인 페이지를 만나면 거기서 멈춘다. 5단계는 이 빈칸을 채운다.

- 한 머신에서 바꾼 Pegboard 설정(정책, 녹화)이 다른 머신에 적용된다. 동기화 설정은 각 머신의 설정을 **조이기만** 한다.
- 사람은 `chrome://pegboard`에서 원격 세션의 녹화를 재생하고, 원격 화면을 실시간으로 보고(필요하면 손을 대고), 원격 확인에 답하고, 기기와 릴레이를 관리한다.
- 원격 페이지에 로그인이 필요하면, 그 화면을 보고 있는 사람의 로컬 Bitwarden(또는 다른 비밀번호 관리 확장)과 패스키가 로그인 정보를 준다. 원격 에이전트 프로필에는 로그인 정보가 없다.

마지막 것이 이 단계에서 가장 위험하다. 비밀번호가 사람의 금고를 떠나 다른 머신으로 간다. 설계의 판단 하나: **보는 기기는 원격이 하는 말을 출처 판정의 근거로 쓰되, 넘길지는 언제나 보는 기기의 사람이 보는 기기의 신뢰 화면에서 정하고, 넘기는 것은 요청 하나에 로그인 정보 한 벌(또는 서명 하나)뿐이다.** 원격 머신이 장악되면 그 머신이 받은 로그인 정보는 새 나간다. 이것은 원격 데스크톱 제품의 WebAuthn 전달이 모두 안고 있는 한계이고(3절 "조사"), 이 설계는 그 범위를 좁히고 사람이 알게 하는 데까지 한다.

## 2. 목표, 하지 않는 것, 실패 조건

**목표** (로드맵 5단계 "동작하는 것")
1. 보는 기기의 `chrome://pegboard` 설정 화면에서 "모든 기기" 설정을 바꾸면, 계정의 다른 기기와 릴레이의 새 세션·녹화에 적용된다. 조이는 바뀜은 곧바로, 푸는 바뀜은 다음 세션부터(3-3 U19 규칙).
2. `chrome://pegboard`의 기록 화면에서 원격 브라우저를 골라 원격 세션의 녹화를 재생한다. 녹화는 원격에 남고 보는 기기의 디스크에는 쓰지 않는다.
3. `chrome://pegboard`의 지금 화면에서 원격 세션의 화면을 실시간으로 본다. 사람이 켜면 마우스와 키보드로 그 탭을 조작한다(그동안 에이전트는 멈춘다).
4. 원격 세션의 확인 요청이 그 세션을 만든 기기의 확인 창과 `chrome://pegboard`에 뜨고, 거기서 답한다.
5. `chrome://pegboard`의 기기 화면에서 구성원, 접속 상태, 권한을 보고, 권한 주기·빼기, 이름 바꾸기, 폐기를 한다.
6. 원격 세션이 로그인 페이지를 만나면, 사람이 보는 기기에서 Bitwarden으로 채운 아이디·비밀번호(와 일회용 코드)나 보는 기기의 패스키로 원격 페이지에 로그인한다. 에이전트에게는 로그인된 세션이 남고 비밀번호는 보이지 않는다(6.9.3의 한계 안에서).

**하지 않는 것** (5단계 범위 밖)
- 브라우저 동기화(북마크, 방문 기록, 탭, 확장 프로그램, 6단계). 계정 키(6.4.3)는 6단계가 이어 쓰도록 만들지만 브라우저 자료는 다루지 않는다.
- 서버가 띄우는 웹 관리 화면(9절 질문 2의 제안). 관리는 `chrome://pegboard`에서.
- 직접 연결(WebRTC, 홀 펀칭). 화면 스트림도 서버를 거친다(S14). 대역폭을 재고 열린 항목으로.
- 원격 패스키 **만들기**(`navigator.credentials.create`). 원격 로그인은 이미 있는 패스키로만(9절 질문 4).
- 원격 녹화의 keep·삭제, 원격 녹화를 보는 기기로 옮겨 저장하기.
- 원격 에이전트 프로필에 비밀번호 관리 확장 설치, 원격에 비밀번호 저장(architecture 10절 그대로).
- 화면 없는 서버, Linux·Windows 릴레이(7단계).
- 팀, 여러 사람의 계정(7단계).

**실패 조건** (하나라도 생기면 5단계는 끝난 것이 아니다)
1. 4단계 실패 조건 1~10 중 하나가 약해진다(서버가 키 없이 원격에 닿음, 다른 계정, 폐기 10초, 상한, 허용목록, 남의 원격 세션, 비밀 누출, 듣는 포트, 기존 보장, 짝짓기 코드). 새 채널도 같은 기준이다.
2. 동기화 설정이 어느 머신의 로컬 설정이나 릴레이 상한보다 넓은 세션·녹화를 만든다. 서버, 릴레이, 폐기된 기기가 동기화 설정을 바꾸거나 되돌린다. 서버가 동기화 설정의 내용을 읽는다(9절 질문 1의 제안대로면).
3. 수준(`recording.read`, `screen.view`, `screen.input`, `confirm`, `credential.provide`)이 없는 기기가 그 채널을 연다. 한 기기가 자기 원격 세션이 아닌 세션의 화면, 확인, 로그인 도움에 닿는다(`manage`의 녹화 열람은 예외, S10).
4. 원격 녹화, 원격 화면 프레임, 로그인 정보가 보는 기기의 디스크(캐시, 방문 기록, 로그, 크래시 덤프 제외)나 서버에 남는다.
5. **로그인 정보가 사람의 행동 없이 보는 기기를 떠난다.** 사람의 행동 = 보는 기기의 Pegboard 신뢰 화면(확인 창)에서 그 요청 하나에 대한 "보내기"·"패스키 사용". 웹 페이지, 확장 프로그램, 에이전트(보는 기기의 MCP 포함), 원격 머신, 서버가 그 행동을 만들거나 건너뛸 수 있다.
6. 보는 기기가 넘기는 것이 요청 하나에 아이디·비밀번호·일회용 코드 한 벌 또는 WebAuthn 응답 하나를 넘는다(6.9.1 "보는 기기를 떠나지 않는 것").
7. 로그인 정보가 확인 창에 보인 출처와 다른 출처의 원격 문서에 들어간다. 로그인 도움 중 도움 탭의 출처나 문서가 바뀌었는데 채운다.
8. 로그인 도움 동안 그 프로필의 에이전트 명령이 하나라도 실행되거나, 에이전트가 도움 탭에 붙는다. 비밀번호가 원격의 동작 기록, 녹화(화면 포함), 감사, 릴레이 로그, 데몬 로그에 들어간다.
9. 대리 양식 창이 Pegboard가 만든 고정 바이트 말고 다른 내용을 그 출처로 보이거나, 네트워크로 요청을 하나라도 내보내거나, 사람 프로필의 쿠키·저장소에 쓰거나, 방문 기록에 남는다.
10. 원격 화면 조작(`screen.input`)이 사람의 입력 없이(사용자 활성화 없이) 시작되거나, 에이전트가 그 길로 입력을 보낸다.
11. 보는 기기의 에이전트(MCP 기본 모드)가 새 기능(원격 화면, 원격 확인 답, 로그인 도움 승인, 기록 항목 서명)에 닿는다. 코어 API 소켓에 이런 일을 하는 메서드가 생긴다(로컬 데몬 쪽. 원격 데몬 쪽 소켓의 새 메서드는 S12).
12. 업스트림 손 패치 증가가 10줄을 넘는다. 패치가 `//pegboard` 밖에 새 파일을 만든다.
13. 1~4단계와 3-x의 보장이 약해진다(3-3 실패 조건 목록 포함: `chrome://pegboard`에 웹 페이지·확장·에이전트가 닿지 못함, 새 리스너 없음, 페이지 글은 글로만, 바꾸는 요청은 활성화).

## 3. 지금 상황 (조사)

**4단계가 남긴 자리** [확인: `phase4-relay` 설계 6.13]
- 채널 이름 `recording`, `screen`, `confirm`, `credential`과 수준 `recording.read`, `screen.view`, `confirm`, `credential.provide`가 이름만 예약되어 있다. 4단계 기록 검증기는 예약 수준이 든 항목을 **거부**한다(K4, 6.3) → 5단계 항목이 든 기록을 4단계 판 구성원은 받아들이지 못한다(S3).
- 레코드 머리 `0x10`(흐름 제어 신용)이 예약되어 있고 4단계는 받으면 끊는다.
- 종단 간 채널은 기기가 열고 릴레이가 받는다. 릴레이는 기기에 스트림을 열 수 없다(서버가 릴레이에 클라이언트 끝점을 주지 않는다). 따라서 원격에서 오는 알림(확인, 로그인 요청)은 기기가 미리 열어 둔 스트림으로만 온다.
- 원격 세션에는 출처 `{via, device, deviceName}`가 있고 릴레이가 채운다(K11). 기기는 자기가 만든 원격 세션만 본다.
- 4단계 6.13은 원격 로그인 도움에 대해 "입력란의 출처는 원격 데몬이 탭에서 읽어 보여야 한다", "사람 기기만 그 수준을 받게 `human` 표시를 더한다(그때 정한다)"고 남겼다. 이 설계는 `human` 표시 대신 "신뢰 화면에서만 쓸 수 있는 수준"으로 정한다(S9).
- 4단계는 CLI와 MCP 서버만 터널 클라이언트다. 키는 키체인 "Pegboard Device Key"(K8).

**3-3이 남긴 자리** [확인: `phase3-3-builtin-ui` 설계 4, 5, 9a, 10절]
- `chrome://pegboard`는 사람 일반 프로필에만 열리고, 데이터는 파이프 위 `Pegboard` 도메인의 `uiRequest`/`uiRespond`/`uiNotify`로 데몬과 오간다. 메서드 목록은 브라우저와 데몬이 각자 검사하고 코어 API 소켓에는 새 메서드가 없다(U5). 바꾸는 요청은 사용자 활성화를 소비할 때만(U9). 프레임은 데이터 소스 요청 필터 `frame/…`로(U7). 확장 프로그램은 이 페이지를 열거나 찍지 못한다(U10, 업스트림 6줄).
- 3-3 열린 항목: "원격 녹화 열람과 원격 화면 실시간 보기를 이 화면에 붙이기: 화면 통로의 메서드에 릴레이 대상을 더하는 꼴", "기본 정책 편집(5단계 설정 동기화와 함께)".
- 3-3 끝의 손 패치: 27파일 203줄(9a).

**pegboard 쪽** [확인: `main` `9c0df61`]
- 코어 API: `confirm.list`, `confirm.respond`, `confirm.subscribe`(연결 자체가 구독, `service.rs` 745행), `recording.list`/`get`/`open`/`keep`/`delete`/`prune`(810~849행). 재생 모델과 프레임은 3-3에서 화면 통로에만 있다(`recordings.get`, `recordings.frame`).
- `SessionPolicy`: `allow`, `deny`, `allow_domains`, `allow_private_network`, `no_localhost`, `upload_dir`, `no_expire`, `record`(`pegboard-protocol/src/lib.rs` 179행). 동작 분류 14개에 `eval`이 있다(97행). `RecordingConfig`: `max_age_days`, `max_total_gb`, `max_per_recording_gb`, `screen_off_domains`(`recording/config.rs`).
- 기본 정책 파일이 없다(architecture 11절, 3-3 "하지 않는 것"). 5단계가 처음 만든다(S17).
- architecture 10절: 내장 비밀번호 관리자는 끄고 확장에 맡긴다. 에이전트 프로필에는 비밀번호 관리 확장을 설치하지 않는다. 비밀번호·패스키는 동기화하지 않는다.

**조사: 원격 WebAuthn과 로그인 정보 전달** (2026-12-04 웹 조사)
- WebAuthn 응답의 `clientDataJSON.origin`은 호출한 문서의 출처이고, iframe이면 `crossOrigin`과 `topOrigin`이 붙는다. rpId는 호출자 유효 도메인과 같거나 그 등록 가능한 접미사여야 한다. 그래서 평범한 로컬 페이지는 원격 사이트용 서명을 받을 수 없다([WebAuthn ED §5.1.3, §5.1.4, §7](https://w3c.github.io/webauthn/)).
- Chromium의 `remoteDesktopClientOverride {origin, sameOriginWithAncestors}`는 허락된 호출자(원격 데스크톱 웹 앱)가 다른 출처를 대신해 요청하게 한다. 브라우저가 그 출처로 `clientDataJSON`을 만든다. 허락은 기업 정책 `WebAuthenticationRemoteDesktopAllowedOrigins`(Chrome 136+, https, 와일드카드 없음, 관리되는 프로필)나 Google 내부용 `WebAuthenticationRemoteProxiedRequestsAllowed`로만 난다(`OriginMayUseRemoteDesktopClientOverride`, [소스](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/browser/webauthn/chrome_web_authentication_delegate_base.cc), [정책 1](https://chromium.googlesource.com/chromium/src/+/main/components/policy/resources/templates/policy_definitions/Miscellaneous/WebAuthenticationRemoteDesktopAllowedOrigins.yaml), [정책 2](https://chromium.googlesource.com/chromium/src/+/main/components/policy/resources/templates/policy_definitions/Miscellaneous/WebAuthenticationRemoteProxiedRequestsAllowed.yaml)). 설명서 스스로 "피싱 저항을 일부러 약하게 한다"고 적는다([explainer](https://github.com/w3c/webauthn/blob/main/explainers/remote-desktop-support.md)). 후속 표준 `remoteClientDataJSON`은 원격이 만든 `clientDataJSON`을 그대로 해시하고, "출처 바꿔치기"를 보안 고려로 들며 대리 요청 중임을 사용자에게 알리라고 권한다([WebAuthn ED §10.1.6, §13.4.1](https://w3c.github.io/webauthn/), [Edge explainer](https://microsoftedge.github.io/MSEdgeExplainers/WebAuthnRemoteClientDataJSON/explainer.html)). Chromium 출시 판은 [미확인].
- Chrome Remote Desktop은 원격 쪽에서 확장 API `chrome.webAuthenticationProxy`로 요청을 가로채(`attach`, `onGetRequest`, `completeGetRequest`, 한 번에 확장 하나) 로컬로 보내고, 로컬은 위 override로 키를 부른다([API](https://developer.chrome.com/docs/extensions/reference/api/webAuthenticationProxy)). AWS WorkSpaces Secure Browser도 같은 정책을 쓴다([AWS](https://docs.aws.amazon.com/workspaces-web/latest/adminguide/web-authentication.html)). 이 설계와 가장 가까운 선례다.
- Windows RDP의 WebAuthn 전달은 옛 판에서 `clientDataHash` 32바이트만 보내 로컬이 출처를 볼 수 없었고, 새 판(API v9)에서 `clientDataJSON`과 원격 출처를 함께 보낸다([Unit 42](https://unit42.paloaltonetworks.com/webauthn-added-to-browser-based-rdp/), [MS Learn](https://learn.microsoft.com/is-is/azure/virtual-desktop/redirection-configure-webauthn)). 교훈: **로컬이 출처를 보고 사람에게 보여야 한다.** Bitwarden 확장이 요청을 가로채 RDP 전달이 깨진 사례도 있다([bitwarden/clients#6808](https://github.com/bitwarden/clients/issues/6808)).
- 하이브리드(caBLE v2)는 휴대폰이 BLE 광고로 **보는 기기 곁에 있음**을 증명한다. 근접 확인이 없으면 웹사이트가 QR을 보여 주고 원격에서 중계할 수 있기 때문이다([FIDO 근접 교환 초안](https://fidoalliance.org/specs/hybrid/proximity-exchange-protocol-v1.0-wd-20260717.html), [CTAP 2.2 §11.5](https://fidoalliance.org/specs/fido-v2.2-ps-20250714/fido-client-to-authenticator-protocol-v2.2-ps-20250714.html#sctn-hybrid)). 이 설계에서 휴대폰의 근접은 보는 기기까지만 보장되고 원격 머신까지는 아니다.
- 비밀번호 관리 확장의 금고를 다른 확장이나 브라우저가 프로그램으로 꺼낼 공개 API는 없다. `chrome.passwordsPrivate`는 내장 비밀번호 관리자 화면 전용이다([_api_features.json](https://chromium.googlesource.com/chromium/src/+/main/chrome/common/extensions/api/_api_features.json)). Bitwarden은 탭 주소를 저장된 URI와 맞춰(기본 "기본 도메인") 콘텐츠 스크립트로 페이지 DOM에 채운다. "페이지 로드 시 자동 채우기"는 기본 꺼짐이고 위험 경고가 붙어 있다([URI 매칭](https://bitwarden.com/help/uri-match-detection/), [자동 채우기](https://bitwarden.com/help/auto-fill-browser/)). Bitwarden의 패스키 제공은 페이지에 넣은 스크립트가 `navigator.credentials.get/create`를 바꿔 끼우고, 사람이 거절하면 원래 구현으로 넘긴다([Bitwarden 문서](https://contributing.bitwarden.com/architecture/deep-dives/passkeys/implementations/provider/browser-extension)).
- 알려진 공격: DOM 기반 확장 클릭재킹(2025)은 페이지가 확장의 채우기 UI를 숨겨 클릭 한 번에 비밀번호·TOTP를 빼냈다(11개 중 10개 제품). 연구자는 별도 팝업 창이 가장 안전하다고 권한다([원문](https://marektoth.com/blog/dom-based-extension-clickjacking/)). AutoSpill(2023)은 웹 내용을 품은 로컬 앱으로 자동 채우기가 새는 문제다([TechCrunch](https://techcrunch.com/2023/12/06/your-mobile-password-manager-might-be-exposing-your-credentials/)). 원격 화면을 품은 `chrome://pegboard`가 같은 꼴이 되지 않아야 한다.
- 보는 기기의 패스키 출처 [미확인]: 보안 키(USB·NFC), 휴대폰(하이브리드), Bitwarden 패스키는 될 것으로 본다. iCloud 키체인 패스키는 브라우저 앱에 Apple의 별도 권한(entitlement)이 필요한 것으로 알아 Pegboard에서는 안 될 것으로 본다. 작업 1에서 잰다.

## 3a. 병합된 코드에 맞춘 것 (2026-12-07)

4단계 설계 13절과 3-3 설계 9a절의 "만든 그대로"가 이 설계에 주는 영향. 아래가 앞 절과 다르면 아래가 맞다.

**4단계**
1. **주장(claims)과 닫힌 쪽 실패.** 서버가 기록 꼬리를 숨기면 `use`를 가진 기기가 종단 간 채널 안에서 빠진 항목을 가져오고(`relay.log`), 릴레이는 그것을 기기별 주장으로 따로 둔다. 주장이 기다리는 동안이나 사슬이 어긋난 동안 릴레이는 아무 스트림도 처리하지 않는다. 5단계의 새 채널도 같다: `confirm`·`recording`·`screen`·`credential`·`admin` 스트림 모두 그동안 처리되지 않는다. 로컬 데몬의 계정 역할(S2)은 CLI와 같은 코드(`client::RemoteCore`의 가져오기)로 `log_withheld`에 답한다.
2. **가져온 사슬의 5단계 항목.** 가져온 사슬은 수준을 줄이기만 한다(정본과 사슬들의 교집합). 새 수준에도 같은 규칙을 쓴다. `settings.set`, `key.epoch`, `key.wrap`은 **정본 기록에서만** 읽는다(가져온 사슬의 것은 무시). 그래서 서버가 조이는 `settings.set`을 숨기면 그 머신은 옛 설정을 쓴다(꼬리 숨기기의 남는 위험, 11절).
3. **키 삭제 조건.** 릴레이는 자기 제거가 기록으로 증명될 때만 키를 지운다(13절). 계정 키는 디스크에 따로 두지 않는다: 필요할 때 검증한 기록의 감싼 것을 자기 X25519 키로 풀어 메모리에만 둔다. 그러니 지울 것도 없다.
4. **허용목록.** 원격이 부를 수 있는 소켓 메서드는 `relay::filter::ALLOWED`의 11개다. 5단계는 `core` 목록을 바꾸지 않고(5c의 `assist.request`만 더함), 새 채널마다 따로 목록을 둔다(6.3).
5. **예약 이름.** 4단계 코드는 `log::RESERVED_LEVELS`(4개)와 `channel::RESERVED_CHANNELS`를 거부한다. 5단계는 그 이름을 `Level`·`Channel` 열거로 옮기고, 예약 목록에 없던 `screen.input`과 `admin` 채널을 새로 더한다. 4단계 판 구성원에게는 어느 쪽이든 "모르는 값"이라 닫힌 쪽으로 실패한다(S3 그대로).
6. **배포(K25).** 지원하는 서버 배포는 서버 머신의 `git clone` + `.env` + `docker compose up -d --build` 하나다. 동기화 덩어리 표와 끝점(S5)은 같은 SQLite와 같은 이미지에 들어가고, `scripts/compose-e2e.sh`에 동기화 설정 왕복을 더한다. 실제 서버 배포는 하지 않는다(시험은 로컬 compose와 루프백 하네스).
7. **시험 기기 묶음.** 4단계는 `relay` 대신 `phase4-remote`를 썼다. 이 설계와 계획의 `relay` 묶음은 `phase4-remote`를 뜻한다.

**3-3**
8. **프로필 이름은 브라우저 프로필 디렉터리**(`PegboardAgent`, `PegboardAgent-<이름>`). 원격 확인 카드, 원격 세션 줄, 원격 녹화 목록도 원격 머신의 디렉터리 이름을 쓴다(확인 창과 같은 글). 릴레이 상한의 `profiles = ["default"]`는 pegboard 프로필 이름이라 다른 말이다. 화면은 둘을 섞지 않는다.
9. **왼쪽 탭은 고정 경로의 링크**이고 지금 것에 `aria-current="page"`. 5단계는 링크 하나(`/devices` "기기")를 더해 다섯이 된다. 원격 화면 보기(`/remote/<브라우저>/<세션>`)는 왼쪽 링크가 아니고 "지금"이 `aria-current`다. 3-3의 "링크 수" 시험은 다섯으로 바꾼다.
10. **클릭 보호 1초.** 새로 뜨거나 올라온 카드의 단추는 약 1초 흐리고 그동안의 답은 `too_soon`. 원격 확인 카드, 기기 화면의 바꾸기 단추, "모든 기기" 설정 저장도 같은 장치를 쓴다. S22의 확인 창 1초와 같은 값이다.
11. **캡처 중 숨김.** 탭이 캡처·공유되는 동안 화면은 띠만 보인다. 원격 화면 보기와 기기 화면도 같다(전체 화면·창 공유는 알아채지 못하는 3-3의 한계 M-3 그대로).
12. **데몬 재시작 때 다시 읽기**(2초부터 15초까지). 원격 화면도 같은 규칙으로 다시 붙는다.

**작업 2 검토로 바뀐 것 (2026-12-07)**
13. **채널은 종단 간 핸드셰이크 안의 것으로 판정한다.** 서버 프레임의 채널 이름은 서버가 바꿀 수 있다. 릴레이는 안쪽 `open.channel`만 본다. 지금(작업 6 전)은 안쪽이 `core`가 아니면 거절하고, 작업 6에서 안쪽 채널의 `Channel::allowed(수준)`로 판정한다.
14. **accept의 수준은 연 채널의 것만.** `core`에는 `use`, `manage`만 싣는다(4단계 기기가 모르는 값을 받아 역직렬화에 실패하지 않게). 다른 채널에는 그 채널이 요구하는 수준만.
15. **`key.wrap`·`settings.set`의 서명자는 현재 세대 키를 가진 기기여야 한다.** 새로 들어온 기기가 자기가 만든 열쇠를 먼저 감싸 넣는 일을 막는다. `key.epoch`는 키가 없는 기기도 서명할 수 있다(되살리기).
16. **구성원 상한 20**(살아 있는 기기와 릴레이 합). 20명 몫의 `key.epoch`가 항목 상한 4096바이트 안에 든다. 4단계 검증기는 이 상한을 모르므로 4단계 기기가 21번째를 더하면 5단계 구성원은 그 기록에서 닫힌 쪽으로 실패한다.
**작업 3 검토로 바뀐 것 (2026-12-07)**
17. **설정 덩어리는 기록의 `settings.set`과 먼저 대조한다.** 열기 전에 세대가 키와 같은지, 크기와 SHA-256이 기록과 같은지 본다. 평문 JSON의 `version`도 기록의 판과 같아야 한다(작업 4의 읽기에서).
18. **설정 AEAD 키는 계정 키에서 유도한다**(HKDF-SHA256, 용도 `pegboard-settings-v1`). 6단계는 같은 계정 키에서 다른 용도의 키를 유도한다. 릴레이도 계정 키를 받으므로 6단계 데이터를 이 키로 덮으면 장악된 릴레이가 읽는다: 6단계는 기기만 받는 세대를 따로 두거나 릴레이를 빼고 감싸야 한다(6단계 설계에서 정함).
19. **세대를 바꾼 뒤 다시 봉인하기 전의 틈.** 기존 구성원은 기록에 남은 옛 세대의 감싼 키로 옛 덩어리를 읽는다(`key_for`). 그 틈에 들어와 새 세대만 받은 구성원은 옛 덩어리를 열 수 없다: 그 머신은 동기화 설정을 아직 못 연 것으로 보고 **가장 엄격한 기본값**(설계 6.4.2 표의 각 칸에서 가장 좁은 쪽)을 쓴다(작업 4). "`key.epoch` 바로 다음은 새 세대의 `settings.set`이어야 한다"는 규칙은 두지 않는다: 다시 봉인하던 기기가 멈추면 기록 전체가 막히기 때문이다.
20. **덩어리는 평문을 1 KiB 단위로 채운다.** 서버가 보는 크기로 도메인 목록의 길이를 덜 알게 한다. 최대 평문은 63 KiB 남짓(`MAX_PLAIN`).
21. **`wrap`은 쓸 수 없는 키(낮은 차수)에 오류를 돌려준다**(패닉 없음).

## 4. 위협 모델

4단계 4절(T1~T10, A1~A7)을 그대로 이어받는다. 여기에는 5단계가 더하는 것만 적는다.

### 4.1 지킬 것 (더함)

| 자산 | 왜 중요한가 |
|---|---|
| A8. 사람의 금고 | 보는 기기의 비밀번호 관리 확장에 든 모든 계정, 보는 기기의 패스키. 가장 큰 자산. 원격에 가는 것은 요청 하나의 한 벌뿐이어야 한다 |
| A9. 넘긴 로그인 정보 | 원격에 간 한 벌. 원격 머신은 볼 수밖에 없지만 에이전트, 녹화, 서버는 보면 안 된다 |
| A10. 사람 프로필 | 대리 양식 창이 사람 프로필 안에서 실제 출처로 뜬다. 그 출처의 쿠키·저장소·서비스 워커가 있다 |
| A11. 동기화 설정의 무결성과 내용 | 무결성: 모든 머신의 정책을 정한다. 내용: 허용·화면 끄기 도메인 목록은 사람의 관심사를 드러낸다 |
| A12. 원격 화면과 녹화 | 로그인된 페이지의 내용 |
| A13. 원격 조작권 | `screen.input`은 사람의 손으로 에이전트 프로필을 부리는 것. `use`와 같은 무게 |

### 4.2 공격자 (더함)

| # | 공격자 | 할 수 있는 것 |
|---|---|---|
| T11 | 조종당한 원격 에이전트(원격 페이지의 프롬프트 주입) | 원격 세션 안에서 어디로든 가고(상한 안), `eval`로 페이지에 스크립트를 넣고, 로그인 도움을 요청하고, 로그인 페이지를 흉내 낸 사이트로 간다 |
| T12 | 원격 웹 페이지 자체(악성 사이트, XSS가 있는 정상 사이트) | 자기 출처의 문서 안에서 무엇이든. 패스키 요청의 인자(challenge, 확장)를 고른다 |
| T13 | 장악된 원격 머신(T5의 확장) | 릴레이 키, 원격 데몬, 원격 브라우저. **출처를 거짓으로 말한다**: 아무 사이트의 로그인 요청인 척한다 |
| T14 | 보는 기기의 사람 프로필에 깔린 다른 확장 | 자기 권한 안에서 대리 양식 창의 DOM을 읽는다(실제 사이트에서도 읽는다) |
| T15 | 보는 기기의 에이전트 | MCP 기본 모드: MCP 도구만. 셸이 있으면 그 사람과 같다(4단계 11절 그대로) |
| T16 | 사람의 피로 | 반복된 요청에 생각 없이 "보내기" |

### 4.3 위협과 대응

| 위협 | 대응 | 남는 것 |
|---|---|---|
| **T11 에이전트가 가짜 로그인 사이트로 가서 비밀번호를 받는다** | 대리 양식 창의 주소가 원격 문서의 실제 출처다. Bitwarden은 그 주소로 계정을 맞추므로 가짜 사이트에는 채울 계정이 없다. 확인 창은 원격 브라우저가 계산한 출처를 Chromium의 보안 표시 형식(퓨니코드)으로 크게 보인다(S20, S22) | 사람이 금고를 거치지 않고 손으로 쳐 넣는 것 |
| **T11 에이전트가 정상 사이트에 미리 심은 스크립트로 채운 비밀번호를 읽는다** | 도움은 원격 데몬이 새로 연 도움 탭에서만(열린 쪽 없음, 에이전트가 붙지 않음, 서비스 워커 우회). 잡아 두기 동안 그 프로필의 에이전트 명령을 모두 거부하고, 에이전트가 등록한 초기 스크립트를 뗀다(S24~S26) | 도움이 끝난 뒤 사이트 자신의 자바스크립트 메모리에 남은 값(S27). 에이전트가 고른 주소의 반사형 XSS(사이트의 버그) |
| **T11·T12 더럽혀진 페이지의 패스키 요청으로 "공격자 로그인"을 만든다**(에이전트가 다른 곳에서 얻은 challenge로 `get()`을 부르고 응답을 빼낸다) | 원격 브라우저는 도움 탭의, 도움이 진행 중인 문서의 요청만 넘긴다. 다른 탭·문서의 요청은 넘기지 않고 `NotAllowedError`(S29) | 도움 탭의 사이트 자신이 악성일 때(T12): 그 사이트용 서명 하나가 그 사이트에 간다. 정상 동작과 같다 |
| **T12 패스키 요청의 확장으로 비밀을 끌어낸다**(`prf`, `largeBlob`, `hmac-secret`) | 보는 기기가 요청을 허용목록으로 다시 만든다: challenge, rpId, allowCredentials, userVerification, timeout, 확장은 `credProps`만. 그 밖은 버린다(S31) | 없음 |
| **T13 장악된 원격 머신이 거짓 출처로 비밀번호를 받는다** | 막을 수 없다(원격 데스크톱 전달의 공통 한계, 3절). 좁히기: 릴레이마다 기기마다 `credential.provide`는 기본 없음(S9). 요청은 사람이 그 세션의 화면을 보고 있을 때만(S21). 확인 창은 릴레이 이름과 출처를 보이고, 비밀번호보다 패스키를 먼저 권한다. 자동 승인·"기억하기" 없음. 요청 수 제한(S23). 선택: 릴레이마다 허용 사이트 목록(9절 질문 6) | 사람이 그럴듯한 출처를 승인하면 그 한 벌이 샌다. 패스키면 그 challenge의 로그인 한 번 |
| **T13 장악된 원격 머신이 금고의 다른 계정을 노린다** | 보는 기기는 요청에 답할 뿐 목록을 내주지 않는다. 대리 양식 창은 원격 글을 하나도 담지 않는다(S35). 보는 기기를 떠나는 것은 사람이 고른 한 벌뿐 | 없음 |
| **웹 페이지·확장·에이전트가 "보내기"를 누른다** | 보내기는 Pegboard 확인 창(브라우저 네이티브 창, 3b 규칙, 1초 뒤 활성, 기본 포커스 취소)에서만. 대리 양식 창의 제출은 준비일 뿐(S22). 확장은 네이티브 창을 누를 수 없다. 보는 기기의 MCP 도구, 코어 API 소켓에 승인 길이 없다(S8) | 셸과 손쉬운 사용 권한을 가진 에이전트의 `AXPress`(3b 기존 위험) |
| **대리 양식 창이 사람 프로필의 진짜 출처에서 위험한 문서가 된다**(A10) | 내용은 데몬에 컴파일된 고정 바이트. 원격 글을 하나도 넣지 않고, 패스키 인자는 base64url로만 넣어 고정 스크립트가 읽는다(해시 고정 CSP). 모든 요청을 `Fetch`로 가로채 네트워크에 하나도 보내지 않는다. `Set-Cookie` 없음, `no-store`, COOP `same-origin`, 서비스 워커 우회, 방문 기록에서 지움, 세션 복원 제외(S33~S37) | 그 출처의 비 HttpOnly 쿠키·저장소를 고정 스크립트가 읽을 수 있는 자리에 있다(읽지 않는다). 다른 확장(T14)은 실제 사이트에서와 같이 읽는다 |
| **클릭재킹·AutoSpill 꼴** | 확장의 채우기 UI는 Pegboard 고정 양식만 있는 별도 팝업 창에만 뜬다. 원격 화면은 그림(`img`)으로만 `chrome://pegboard`에 들어가고 확장 스크립트가 돌지 않는 페이지다(3-3 U10) | 없음 |
| **넘긴 비밀번호가 원격의 기록에 남는다**(A9) | 채우기는 원격 데몬 자신의 CDP 연결이 하고 동작 기록에는 "로그인 도움: 채움(출처)"만. 잡아 두기 동안 그 탭의 화면 프레임을 찍지 않는다. 감사·로그에 값 없음. 비밀 버퍼는 `zeroize`(S27, S28) | 원격 머신 자체(T13) |
| **T16 피로** | 세션마다 대기 요청 하나, 릴레이마다 10분에 5번, 거절하면 그 세션은 5분 동안 요청 못 함. 요청은 에이전트가 MCP로 "부탁"만 할 수 있고 시작은 사람이 한다(S21, S23) | 사람이 대충 본다 |
| **T1 서버가 동기화 설정을 바꾸거나 읽는다**(A11) | 동기화 설정은 기기가 서명한 기록 항목이 해시로 묶고, 내용은 계정 키로 암호화해 서버에 둔다(S5, S6). 서버가 되돌리면 4단계 머리 맞대기가 잡는다 | 서버가 새 설정을 숨기는 것(4단계 꼬리 숨기기와 같다). 조이는 설정이 늦게 퍼진다 |
| **T4 장악된 기기가 동기화 설정을 푼다** | 동기화 설정은 각 머신의 로컬 설정과 릴레이 상한을 넘지 못한다(S7). 바뀌면 모든 기기가 알린다(4단계 K16) | 로컬 설정까지 푼다 |
| **T4·T6 수준 없는 기기가 새 채널을 연다** | 릴레이가 Noise 정적 키와 검증한 기록으로 채널마다 수준을 본다(4단계 K2·K4 그대로, S9) | 없음 |
| **장악된 릴레이가 보는 기기를 공격한다** | 화면 프레임은 JPEG만, 크기 상한, 브라우저의 이미지 디코더로(샌드박스 렌더러). 녹화 모델은 3-3처럼 글로만. 확인 내용은 3b 꼴로 다시 그리고 "원격"을 붙인다 | 거짓 화면, 거짓 확인 내용(그 머신의 에이전트는 어차피 그 머신의 것) |
| **T15 보는 기기의 에이전트가 원격 화면·조작·승인에 닿는다** | 로컬 데몬의 계정 역할은 `chrome://pegboard` 화면 통로(파이프)에서만 부른다. 코어 API 소켓과 MCP에는 새 메서드·도구가 없다. 예외 하나: 원격 세션에서 로그인 도움을 **부탁**하는 MCP 도구(S21) | 셸 있는 에이전트는 사람과 같다 |

### 4.4 보는 기기를 떠나지 않는 것

로그인 도움에서 보는 기기 밖으로 나가는 것은 표의 "나가는 것" 칸뿐이다. 시험이 이 목록을 고정한다(실패 조건 6).

| 나가지 않는 것 | 나가는 것 |
|---|---|
| 금고의 내용과 계정 목록, 마스터 비밀번호, 잠금 해제 상태 | 사람이 고르고 "보내기"를 누른 아이디·비밀번호·일회용 코드 한 벌(그 요청 ID에 묶임) |
| 패스키 개인 키, 사용자 확인(PIN, 지문) 데이터, 인증기 목록 | WebAuthn 응답 하나(`clientDataJSON`, `authenticatorData`, `signature`, `userHandle`, `credentialId`) |
| `prf`·`largeBlob`·`hmac-secret` 출력, 증명(attestation) | (없음. 요청에서 지운다) |
| 사람 프로필의 쿠키, 저장소, 방문 기록, 다른 탭 | (없음) |
| 대리 양식 창에 사람이 쳤다 지운 글, 제출하지 않은 값 | (없음) |
| 거절하거나 시간이 지난 요청의 값 | (없음. 메모리에서 지운다) |

### 4.5 신뢰 경계 (로그인 도움)

```mermaid
flowchart LR
  subgraph V["보는 기기 (신뢰: 그 사람)"]
    PB["chrome://pegboard<br/>원격 화면(그림)"]
    CW["Pegboard 확인 창<br/>(네이티브, 보내기)"]
    SW["대리 양식 창<br/>사람 프로필, 실제 출처<br/>고정 바이트"]
    BW["Bitwarden 확장<br/>보안 키 / 휴대폰"]
    LD["로컬 pegboardd<br/>기기 키, Fetch 가로채기"]
  end
  subgraph S["서버 (암호문만)"]
    BR["터널 중개"]
  end
  subgraph R["원격 머신 (신뢰: 그 사람. 장악되면 받은 것은 샌다)"]
    RL["릴레이<br/>수준 확인"]
    RD["원격 pegboardd<br/>잡아 두기, 채우기"]
    RB["원격 브라우저<br/>도움 탭, WebAuthn 가로채기"]
    AG["에이전트<br/>(잡아 두기 동안 멈춤)"]
  end
  BW -- "채움 / 서명" --> SW
  SW -- "제출(가로챔, 네트워크 없음)" --> LD
  LD -- "확인 요청" --> CW
  CW -- "보내기" --> LD
  LD == "Noise: credential 채널" ==> RL
  LD -. 암호문 .-> BR -. 암호문 .-> RL
  RL --> RD --> RB
  AG -. "거부" .-x RD
```

## 5. 결정 사항

| # | 결정 | 이유 | 버린 대안 |
|---|---|---|---|
| S1 | **순서: 4단계와 3-3이 `main`에 병합된 뒤 시작. 셋으로 나눠 낸다**: 5a(설정 동기화, 원격 녹화, 원격 확인, 기기 관리), 5b(원격 화면 보기와 조작), 5c(로그인 도움). 각각 canary(9절 질문 10) | 5a는 위험이 작고 4단계 위에 바로 선다. 5c는 5b(화면, 조작)가 있어야 쓸 수 있다. 나눠 내면 5c의 측정(작업 1 관문)이 틀려도 5a·5b는 쓴다 | *한 번에*: 5c 관문에서 전부 멈춘다 |
| S2 | **로컬 데몬이 계정 역할을 한다**(포크 모드만). 기기 키를 키체인에서 읽고, 토큰·기록 동기화·채널을 가진다. `chrome://pegboard`의 원격 기능은 모두 이 길로. CLI와 MCP는 4단계 그대로 자기 연결을 쓴다 | 화면은 데몬과만 말한다(3-3 U4). 확인·로그인 요청은 릴레이가 기기로 스트림을 열 수 없으므로 기기 쪽에 오래 사는 연결이 필요하다. 데몬은 브라우저가 떠 있는 동안 산다. `pegboard`와 `pegboardd`는 같은 서명 바이너리다(결정 5) | *브라우저 C++이 터널*: 암호를 C++로 다시. *CLI 상주 프로세스*: 새 상주물. *화면이 CLI를 부름*: 화면은 프로세스를 띄울 수 없다 |
| S3 | **판 관문**: 5단계 항목(새 `op`, 새 수준)을 서명하기 전에 기기는 살아 있는 모든 구성원이 5단계 판인지 본다(서버의 `/v1/features`: 구성원마다 자기가 쓰는 기록 규칙 `logFeatures`를 처음 기록을 읽을 때 알린다. 알리지 않은 구성원은 4단계로 친다. 편의 검사). 빼앗기(`ungrant`)는 관문을 거치지 않는다(4단계 구성원이 닫힌 쪽으로 실패하는 것이 안전한 쪽). 4단계 판 구성원은 5단계 항목을 보면 기록 오류로 닫힌 쪽으로 실패한다(안전한 쪽). 화면은 "릴레이 home-mac이 옛 판이다. 업데이트 뒤 다시"를 보인다 | 4단계 검증기는 모르는 `op`·수준을 거부한다(3절). 업데이트가 자동이라 대부분 같은 판이다 | *4단계 검증기가 예약 수준을 받아 무시*: 4단계 설계를 바꾸고, 모르는 것을 받아들이는 길을 연다 |
| S4 | **새 수준 다섯**: `recording.read`, `screen.view`, `screen.input`(새로), `confirm`, `credential.provide`. 릴레이마다 기기마다, `manage`가 있는 기기가 `grant`로 준다. `relay.add` 항목 자체는 4단계 규칙 그대로 서명한 기기에게 `use`, `manage`만 준다. 승인한 5단계 기기는 바로 뒤에 자기에게 `recording.read`, `screen.view`, `confirm`을 주는 `grant` 항목을 따로 붙인다(판 관문을 거침. 릴레이가 판을 알릴 때까지 20초 기다리고, 안 되면 `relay grant --level defaults`를 안내). 옛 `relay.add`를 5단계 코드가 다시 읽어 수준이 늘어나는 일이 없다(작업 2 검토 I1). `screen.input`, `credential.provide`는 언제나 따로 준다(9절 질문 3) | 최소 권한. 보기·확인은 원격 머신 주인에게 자연스럽고, 조작과 로그인 정보는 따로 무게가 있다 | *`use`에 모두 포함*: 에이전트용 기기가 화면과 로그인 도움까지 받는다 |
| S5 | **동기화 설정은 기록 항목 `settings.set {epoch, version, hash, size}` + 서버의 암호문 덩어리**. 항목은 살아 있는 기기가 서명한다(릴레이 불가). 덩어리는 계정 키 세대 `epoch`로 XChaCha20-Poly1305(연관 데이터: 계정, 세대, 판). 기록 순서가 곧 순서이고 마지막이 이긴다(9절 질문 1) | 무결성은 4단계 기록이 이미 준다(서버가 만들 수 없음). 내용(도메인 목록)을 서버와 VPS에서 숨긴다. 6단계 브라우저 동기화가 같은 열쇠 배포를 쓴다(4단계 K1의 "한 번만 설계") | *서명한 평문을 기록에*: 가장 싸다(약 −2일). 서버가 도메인 목록을 본다. *로컬 파일을 손으로*: 동기화가 아니다 |
| S6 | **계정 키**: 32바이트 난수, 세대 번호. 구성원마다 HPKE(RFC 9180, X25519·HKDF-SHA256·ChaCha20-Poly1305, base 모드, `info = "pegboard-acct-key-v1" ‖ 계정 ‖ 세대 ‖ 구성원`)로 감싼 것을 기록 항목에 싣는다. `key.epoch {epoch, wraps[]}`(새 세대, 살아 있는 모든 구성원에게), `key.wrap {epoch, member, enc, ct}`(새 구성원에게, 승인한 기기가 `device.add`/`relay.add`에 이어서). `remove` 뒤에는 그 기기가 곧바로 `key.epoch`를 더하고 동기화 설정을 새 세대로 다시 올린다 | 서버를 거치지 않는 열쇠 배포. 감싼 열쇠는 공개되어도 된다. 빠진 구성원은 새 세대를 모른다(앞으로의 비밀). 구현은 `hpke` 크레이트로 조립만(4단계 "암호는 조립만") | *짝짓기 때 직접 건넴*: 릴레이와 나중 세대에 다시 건넬 길이 없다. *서버가 열쇠를 보관*: 서버를 믿는 것 |
| S7 | **조이기만**: 각 머신의 실효 설정 = 조임(로컬 설정, 동기화 설정). 칸마다 조이는 방향이 정해져 있다(6.4.2 표). 세션을 만들 때 요청이 실효 설정보다 넓으면 `policy_denied`(`data.syncCap`)로 거절하고 조용히 좁히지 않는다(4단계 K9와 같음). 예외: `deny` 합치기, `no_localhost` 강제 | architecture 10절 원칙. 조용히 좁히면 에이전트가 왜 안 되는지 모른다 | *동기화가 로컬을 덮어씀*: 장악된 기기 하나가 모든 머신을 푼다 |
| S8 | **보는 기기의 새 기능은 코어 API 소켓과 MCP에 없다.** 원격 화면·조작·확인 답·로그인 도움 승인·기록 서명은 `chrome://pegboard` 화면 통로와 Pegboard 확인 창에서만. 바꾸는 요청은 사용자 활성화(3-3 U9). 로그인 도움 승인과 기록 바꾸기는 그 위에 네이티브 확인 창 한 번 더 | 셸 없는 에이전트(MCP 기본 모드)는 닿을 길이 없다(T15). 3-3 U5 원칙 그대로 | *CLI 명령도*: `relay grant` 같은 4단계 CLI는 남긴다(사람의 터미널). 새 것은 화면만 |
| S9 | **`human` 표시를 두지 않는다.** `screen.input`, `confirm`, `credential.provide`는 S8 때문에 사람이 앞에 있는 포크 브라우저에서만 쓸 수 있다. 기본으로 주지 않는다(S4) | 표시는 서명한 기기가 스스로 붙이는 말이라 검증할 수 없다. 실제 보호는 "신뢰 화면 + 사용자 활성화 + 확인 창"에서 온다 | *4단계 6.13의 `human` 표시*: 검증할 수 없는 말이 권한처럼 보인다 |
| S10 | **원격 녹화 열람**: 채널 `recording`, 수준 `recording.read`. 그 기기가 만든 원격 세션의 녹화만. `manage`가 있으면 그 릴레이 머신의 모든 녹화(그 머신 앞의 사람이 만든 것 포함)(9절 질문 11). 읽기만(목록, 재생 모델, 프레임) | 4단계 K11(자기 세션만)과 같은 결. 머신 주인은 전부 볼 수 있어야 디버깅이 된다 | *모두 `recording.read`로*: 에이전트 기기가 남의 녹화를 본다 |
| S11 | **원격 녹화는 보는 기기에서 메모리에만**. 화면의 프레임 주소 `chrome://pegboard/frame/<브라우저>/<녹화>/<이름>`. 데몬은 최근 64 MiB만 메모리에 두고 디스크에 쓰지 않는다 | 실패 조건 4. 3-3 U7과 같은 길 | *내려받아 보관*: 녹화가 두 곳에 산다 |
| S12 | **원격 데몬의 소켓에 읽기·도움 메서드를 더한다**: `recording.model`, `recording.frame`, `screen.next`, `screen.input`, `assist.*`. 릴레이만 부르는 것은 아니지만(소켓에 호출자 구분이 없다) 같은 uid만 닿는다. 릴레이는 채널마다 허용목록으로 거른다 | 릴레이는 소켓으로만 데몬과 말한다(4단계 K18). 같은 uid의 프로세스는 녹화 파일을 어차피 읽는다. 3-3 U5는 보는 기기(사람 화면)의 원칙이고, 원격 데몬의 이 메서드들은 원격 머신 사람의 권한 안이다 | *릴레이가 파일을 직접 읽음*: 재생 판정(`model.rs`)을 두 곳에서 |
| S13 | **원격 확인**: 보는 기기의 데몬은 `confirm`이 있는 릴레이마다 `confirm` 스트림 하나를 열어 둔다. 릴레이는 원격 데몬의 `confirm.subscribe`를 구독하고 출처 기기가 그 스트림 기기인 확인만 보낸다. 답은 `confirm.respond`에 `by: "remote:<기기 ID>"`. 보는 기기는 3b 확인 창을 "원격: <릴레이 이름>" 머리로, `chrome://pegboard` 확인 화면에도 띄운다. 원격 화면의 확인 창도 그대로 뜨고 먼저 답한 쪽이 이긴다(3-3 U20 규칙) | 원격 머신 앞에 사람이 없을 때가 많다. 출처(K11)로 "그 세션을 만든 기기"에 보낸다 | *원격 확인 창을 끈다*: 원격 앞의 사람이 답할 길이 없어진다. `relay.toml`로 끌 수 있게만(`confirm_on_relay_screen`) |
| S14 | **원격 화면은 서버를 거친다.** 원격 데몬이 자기 CDP 연결로 그 세션의 탭에 `Page.startScreencast`(JPEG 품질 60, 가로 1280 이하, 초당 10장 이하), 프레임마다 확인 응답. 채널 `screen`, 레코드 머리 `0x10` 신용으로 흐름 제어(기기가 한 장씩 신용). 직접 연결은 5단계에 없다(9절 질문 9) | 종단 간 채널을 그대로 쓴다(키·검증 같음). 대역폭(대략 초당 수백 KB)을 재고 필요하면 그때 | *WebRTC*: STUN·TURN·코덱, 새 공격면. *녹화 프레임을 그대로 흘림*: 변화 프레임이라 느리다 |
| S15 | **원격 화면은 화면 끄기 도메인도 보인다**(실시간 보기는 저장이 아니다). 녹화는 2b 규칙 그대로. 도움 탭은 언제나 보인다(9절 질문 7) | 화면 끄기의 뜻은 "저장하지 않는다"(2b R7). 은행 로그인을 도우려면 보여야 한다 | *실시간에도 끔*: 로그인 도움이 그 도메인에서 안 된다 |
| S16 | **원격 조작**(`screen.input`): 화면 위 "조작" 단추(사용자 활성화)로 켜고, 켠 동안 그 세션의 에이전트 명령은 `human_control`로 거부(9절 질문 8). 입력은 원격 데몬의 CDP 연결로 `Input.dispatchMouseEvent`/`KeyEvent`. 초당 60개, 끄면 곧바로 원래대로. 동작 기록에 "사람 개입(원격 laptop)": 클릭은 좌표, 키는 개수만 | 사람과 에이전트가 같은 탭을 두고 다투지 않는다. 키 글(일회용 코드)이 기록에 남지 않는다 | *조작 없이 보기만*: 다단계 로그인(아이디 → 다음 → 비밀번호, 보안 문자)을 도울 수 없다 |
| S17 | **로컬 기본 정책 파일**: `config.toml`에 `[policy]`(기본 `deny`, 묻기를 건너뛸 수 없는 분류, `no_localhost`, 사설망, 클립보드, `require_allow_domain`). CLI·MCP가 정책을 주지 않으면 이 값, 주면 이 값으로 검사(S7). `chrome://pegboard` 설정에서 "이 기기"로 고친다 | 3-3이 5단계로 미룬 것. 동기화 설정이 조일 바탕이 필요하다 | *정책은 세션마다만*: 동기화할 대상이 없다 |
| S18 | **기기 관리는 `chrome://pegboard` "기기" 화면.** 서버 웹 화면은 만들지 않는다(9절 질문 2). 권한 바꾸기·이름·폐기는 로컬 데몬이 기기 키로 서명한 기록 항목. 새 구성원 승인은 4단계 그대로 터미널의 `pegboard approve`만 | 서버가 내준 자바스크립트는 서버를 믿는 것(T1). 서명 키가 브라우저에 없다. 4단계 K6의 "기기가 서명한 로그인 링크"보다 공격면이 작다 | *서버 웹 화면 + 서명 링크*: 서버가 화면을 바꿔 사람을 속일 수 있다(바꾸기는 못 해도). 상태 보기만이라도 필요하면 나중 |
| S19 | **릴레이 감사 보기**: `manage` 기기가 `admin` 채널로 `relay.audit.tail {limit≤500}`과 `relay.status`. 채널 `admin`, 수준 `manage` | 원격 머신에 가지 않고 누가 무엇을 했는지 본다 | *서버 감사만*: 서버는 종단 간 내용을 모른다 |
| S20 | **로그인 도움의 출처는 원격 브라우저가 계산한 것.** 원격 데몬이 도움 탭의 확정된 주소를 CDP(`Target.getTargetInfo`, 프레임 트리)로 읽어 보낸다. 에이전트나 페이지가 고른 글이 아니다. 보는 기기는 https만, 사용자 정보 없음, `GURL`로 다시 정규화해 보인다. 최상위 문서의 입력란만(다른 출처 iframe의 입력란과 패스키 요청은 5단계에 없다) | 3b의 "보일 내용은 데몬이 만든다". 장악되지 않은 원격에서는 이것이 참이다(T11, T12를 막음). 장악된 원격(T13)은 4.3의 남는 것 | *에이전트가 출처를 알림*: 조종당한 에이전트가 거짓을 말한다 |
| S21 | **시작은 언제나 보는 기기의 사람.** 원격 화면을 보는 동안 "로그인 도움" 단추(사용자 활성화). 에이전트는 MCP `pegboard_login_help {reason}`(원격 세션)으로 **부탁**만 하고, 그 부탁은 보는 기기의 화면에 띠로 뜬다. 띠를 누르면 그 세션의 원격 화면이 열린다. 원격 화면을 보고 있지 않은 기기에는 로그인 정보 요청이 가지 않는다 | 피로(T16)와 원격 흉내(T13)를 줄인다. 로드맵 문구 "그 원격 화면을 보고 있는 사람" | *에이전트 요청이 곧바로 확인 창*: 사람이 보지 않는 맥락에서 창이 뜬다 |
| S22 | **보내기는 Pegboard 확인 창에서만.** 확인 창(3b와 같은 네이티브 창, 새 종류 `credential`·`passkey`)은 릴레이 이름(검증한 기록에서), 세션 ID, 출처(보안 표시 형식, 크게), 아이디(비밀번호는 보이지 않는다)를 보이고 [보내기]·[취소]. 기본 포커스 취소, 1초 뒤 활성 | 웹 페이지·확장은 네이티브 창을 누를 수 없다. 클릭재킹 연구의 권고(별도 창)와 같은 방향 | *대리 양식의 제출만으로*: 확장의 자동 제출이 사람 없이 보낸다 |
| S23 | **한도**: 세션마다 대기 요청 하나, 릴레이마다 10분에 5번, 사람이 거절하면 그 세션 5분 쉼. 도움 하나는 3분, 패스키 요청은 페이지 시간 한도와 120초 중 짧은 것. 자동 승인·"이 사이트 기억" 없음 | T16 | *허용 사이트면 자동*: 장악된 원격(T13)에게 금고를 여는 것 |
| S24 | **도움 탭**: 사람이 도움을 시작하면 원격 데몬이 그 세션의 지금 탭 주소(쿼리 포함, 조각 제외)로 **새 탭**을 연다. 열린 쪽 없음(`noopener`), 에이전트에게 보이지 않음(잡아 두기 동안 프록시가 감춘다), 그 탭에 `Network.setBypassServiceWorker`. 원래 탭은 그대로 | 에이전트가 미리 심은 스크립트, 창 참조, 서비스 워커가 닿지 않는 문서(T11). 다단계 로그인은 도움 탭 안에서 사람이 조작해 이어 간다 | *지금 탭에서 바로*: 에이전트가 `eval`로 심은 입력 감시가 값을 가져간다. *지금 탭을 다시 읽기*: 열린 쪽 참조와 초기 스크립트가 남는다 |
| S25 | **잡아 두기**: 도움이 시작되면 그 에이전트 프로필의 모든 세션 명령을 `login_help_in_progress`로 거부하고, 에이전트가 그 프로필에 등록한 초기 스크립트(`Page.addScriptToEvaluateOnNewDocument`, `Runtime.addBinding`)를 프록시가 뗀다. 끝나는 때: 도움 탭의 최상위 문서가 로그인 출처를 떠나는 탐색(제출 뒤), 사람의 "끝", 3분. 끝날 때 도움 탭에 비밀번호 입력란이 남아 있으면 값을 지운 뒤 푼다. 그 뒤 도움 탭은 세션의 탭그룹에 들어가 에이전트에게 보인다 | 같은 프로필의 다른 세션도 같은 출처의 저장소와 창을 나눈다. 프로필 단위가 단순하고 빈틈이 적다 | *그 세션만*: 같은 프로필의 다른 세션이 같은 출처 문서로 닿는다 |
| S26 | **채우기는 원격 데몬 자신의 CDP 연결**: 도움 탭의 출처·문서(`loaderId`)가 시작 때와 같은지 다시 보고, 보이는 `input[type=password]`와 아이디 칸(`autocomplete=username`·`email`, 그 앞의 글 칸)을 찾아 `DOM.focus` + `Input.insertText`. 일회용 코드는 `autocomplete=one-time-code` 칸. 제출은 사람이 원격 화면에서 누르거나 "제출" 단추(원격 데몬이 비밀번호 칸에서 Enter) | 에이전트의 연결을 거치지 않는다. 입력 이벤트가 실제 타자와 같아 프레임워크 페이지에서도 된다 | *`value` 직접 대입*: React 등에서 상태가 안 바뀐다 |
| S27 | **원격의 기록**: 동작 기록에 `login_help {origin, kind, outcome}`만. 잡아 두기 동안 도움 탭의 화면 프레임을 찍지 않고 "로그인 도움 중"을 표시. 릴레이 감사에 `assist.start/fill/passkey/end {origin, outcome}`, 값과 아이디 없음. 비밀 값은 `zeroize` 타입으로만 옮긴다 | 실패 조건 8. 아이디도 개인정보라 감사에 넣지 않는다 | *녹화 끔 없이 가림*: 비밀번호 칸은 점으로 보이지만 "보기" 단추와 아이디가 찍힌다 |
| S28 | **원격 브라우저의 WebAuthn 가로채기**(포크 C++, 에이전트 프로필만): `content`의 WebAuthn 요청 대리 갈고리를 `//pegboard`가 구현한다(Chrome Remote Desktop이 확장 API로 하는 일). 도움이 진행 중일 때만 붙고, 붙은 동안 그 프로필의 요청은 `Pegboard.webauthnRequest`로 데몬에 간다. 업스트림 갈고리 줄은 작업 1에서 정확히 잰다(예산 안, S40) | 원격에서 WebAuthn을 보는 기기로 보내는 검증된 꼴. 확장 API를 쓰면 에이전트 프로필에 확장을 깔아야 한다 | *가상 인증기(CDP `WebAuthn`)에 보는 기기의 키를 복사*: 개인 키가 원격으로 간다(4.4 위반) |
| S29 | **넘기는 패스키 요청**(G4로 고침, `phase5-notes/gates.md`): 갈고리는 프로필과 호출자 출처만 받는다. 그래서 대리의 `IsActive`는 도움 출처에만 참이고, 잡아 두기 동안 원격 데몬이 그 프로필의 다른 모든 페이지 타깃을 얼린다(`Page.setWebLifecycleState frozen`). 다른 출처 iframe(`sameOriginWithAncestors` 거짓)과 `create()`는 거절. 조건부 요청은 대리가 붙은 동안 업스트림이 `NotAllowedError`로 끝낸다. 처음 제안은: 도움 탭의, 시작 때와 같은 문서의, 최상위 프레임의 `get()`만. 다른 탭·문서·iframe, `create()`는 `NotAllowedError`(가로채기가 붙은 동안). 조건부(`mediation: "conditional"`) 요청은 넘기지 않고 띠에 "패스키로 로그인 가능"을 보인다. 사람이 그것을 누르면 보통 요청으로 넘긴다. `isUserVerifyingPlatformAuthenticatorAvailable`은 붙은 동안 참 | T11의 "공격자 로그인"을 막는 핵심. 조건부 요청은 페이지가 열리자마자 와서 사람 행동이 아니다 | *모든 탭의 요청*: 에이전트가 더럽힌 문서의 challenge로 서명을 받는다 |
| S30 | **보는 기기의 패스키는 대리 양식 창에서**: 확인 창에서 "패스키 사용"을 누르면 대리 양식 창(패스키 판)이 그 출처로 열리고, 고정 스크립트가 다시 만든 인자로 `navigator.credentials.get()`을 부른다. 그 창에서 Chrome의 패스키 창(보안 키, 휴대폰)이나 Bitwarden의 패스키 창이 뜬다. 응답은 숨은 칸으로 제출 → 가로챔 → 원격 | 비밀번호와 같은 길 하나로 Bitwarden 패스키까지 된다. 응답의 `clientDataJSON`은 그 출처의 최상위 문서가 만든 것과 같다(S29가 최상위만 넘기므로) | *Chromium 내부 `remoteDesktopClientOverride`*: 표준에 가깝고 가짜 문서가 없지만 Bitwarden 패스키가 끼지 못한다. 작업 1 관문 G2가 틀리면 이쪽으로(보안 키·휴대폰만) |
| S31 | **패스키 인자는 허용목록으로 다시 만든다**: `challenge`, `rpId`(원격 출처의 접미사인지 보는 기기가 다시 검사), `allowCredentials`(최대 64), `userVerification`, `timeout`, 확장은 `credProps`만. 응답도 허용목록(`id`, `rawId`, `type`, `response{clientDataJSON, authenticatorData, signature, userHandle}`, `authenticatorAttachment`). `clientDataJSON`의 `type`·`origin`·`challenge`를 보는 기기가 요청과 대조한 뒤 보낸다 | T12가 `prf` 같은 확장으로 비밀을 끌어내지 못하게. 응답에 다른 것이 섞이지 않게 | *받은 그대로*: 원격 페이지가 무엇이든 요청한다 |
| S32 | **비밀번호 도움의 대리 양식**: 아이디, 비밀번호, 일회용 코드(선택) 칸, `autocomplete` 속성, "원격에 보낼 준비" 제출 단추. 사람은 Bitwarden(인라인 메뉴·단축키·팝업)이나 손으로 채운다. 제출은 가로채져 확인 창을 띄운다(S22) | Bitwarden은 탭 주소로 계정을 고르고 DOM에 채운다(3절). 그 동작을 그대로 쓴다 | *클립보드로 복사해 원격 조작으로 붙여넣기*: 클립보드가 OS 전체에 열린다. 수동 대안으로만 남는다(아래 접근 방식) |
| S33 | **대리 양식 창은 로컬 데몬이 CDP `Fetch`로 가로채 만든다**: 브라우저가 사람 프로필에 팝업 창을 `about:blank`로 열고(`Pegboard.openAssistWindow`), 데몬이 그 타깃에 붙어 `Fetch.enable`(모든 주소, 요청 단계), 서비스 워커 우회, 캐시 끔 뒤 탐색. 첫 GET → 고정 바이트로 `fulfillRequest`, 같은 주소의 POST → 본문을 읽고 "보냈습니다/취소" 고정 문서, 그 밖의 모든 요청 → `failRequest`. 네트워크에 아무것도 가지 않는다 | 업스트림 0줄. 데몬이 2a부터 문서를 다시 내려 주는 기술(요청 가드)과 같다 | *브라우저 C++ URL 가로채기*: 업스트림 줄이 든다. *오류 페이지에 내용*: 불투명 출처라 Bitwarden이 채우지 않는다 |
| S34 | **고정 바이트**: 데몬에 컴파일된 HTML·CSS(와 패스키 판의 스크립트 하나). 바꿔 넣는 글은 없다. 패스키 판만 다시 만든 인자를 base64url로 `<meta>`에 넣는다(문자 집합이 HTML을 깰 수 없다). 머리: `Content-Security-Policy: default-src 'none'; script-src 'sha256-<고정 스크립트>'; style-src 'sha256-<고정 CSS>'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'`, `Cache-Control: no-store`, `Cross-Origin-Opener-Policy: same-origin`, `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`. `Set-Cookie`·`Clear-Site-Data` 없음 | A10. 그 출처에서 우리 것 말고 아무것도 돌지 않게 | *원격 페이지의 제목·아이디를 보임*: 원격 글이 사람 프로필의 진짜 출처 문서에 들어간다 |
| S35 | **대리 양식 창의 뒷정리**: 창은 팝업 종류(주소는 읽기만), 세션 복원 제외, 닫을 때 그 주소를 사람 프로필의 방문 기록에서 지운다(`//pegboard`에서 `HistoryService`). 3분 또는 보내기·취소 뒤 닫는다. 데몬은 가로챈 요청의 머리(쿠키 포함 가능)를 읽지 않고 버린다 | 실패 조건 9 | *창을 남김*: 사람이 그 창으로 다른 곳에 간다(그래도 모든 요청이 실패한다) |
| S36 | **대리 양식 창의 프로필 = 도움을 시작한 `chrome://pegboard`의 프로필.** 그 프로필에 비밀번호 관리 확장이 있어야 한다 | 사람의 금고가 있는 곳 | *따로 만든 도움 전용 프로필*: 확장을 거기에도 깔고 잠금을 풀어야 한다 |
| S37 | **보는 기기의 확인**: 원격이 보낸 출처가 https가 아니거나, IP 주소이거나(9절 질문 6에서 바꿀 수 있음), 사용자 정보가 있거나, 패스키 `rpId`가 그 출처의 접미사가 아니면 사람에게 묻지 않고 거절한다 | 사람에게 판단을 넘기기 전에 기계가 할 수 있는 판단 | *모두 사람에게*: 이상한 요청이 사람을 지치게 한다 |
| S38 | **화면 통로 메서드를 더한다**(3-3 5.2 표에 더함, 브라우저와 데몬 목록 둘 다): `remote.browsers`, `remote.sessions`, `remote.recordings.list/get`, `remote.screen.open/close`, `remote.screen.input`★, `remote.confirm.respond`★, `remote.login.start`★, `remote.login.end`★, `remote.login.passkey`★, `account.members`, `account.grant`★, `account.ungrant`★, `account.rename`★, `account.remove`★, `account.audit`, `settings.sync.get`, `settings.sync.set`★, `policy.local.get`, `policy.local.set`★. ★는 바꾸는 요청(활성화). 실시간 프레임은 데이터 소스 요청 필터 `live/<스트림>/<순번>`(긴 기다림 2초) | 3-3 열린 항목 그대로("화면 통로의 메서드에 릴레이 대상을 더하는 꼴") | *새 WebUI 호스트*: 확장 막기 패치가 는다 |
| S39 | **원격 화면은 그림으로만 `chrome://pegboard`에 들어간다.** 화면 위 입력은 그림 좌표를 원격 좌표로 바꾼 입력 사건일 뿐, 원격 페이지의 글이나 입력란은 이 페이지의 DOM이 되지 않는다 | AutoSpill 꼴 차단: 이 페이지에는 확장이 돌지 않고(3-3 U10), 채울 입력란도 없다 | *원격 DOM을 다시 그림*: 확장이 로컬 페이지로 보고 채운다 |
| S40 | **패치 예산: 5단계 증가 10줄 이하.** 어림: WebAuthn 대리 갈고리 2~4줄(S28), 나머지는 `//pegboard` 안(대리 양식 창 열기, 확인 창 새 종류, 방문 기록 지우기, 화면 통로 메서드). 넘으면 멈추고 보고 | 3-x와 같은 규칙. 리베이스 비용 | — |

### 접근 방식

**로그인 도움: 비밀번호를 어떻게 건너게 하나**

| 길 | 장점 | 단점 |
|---|---|---|
| **A. 대리 양식 창 + 확인 창 + 종단 간 채널 (선택, S30~S35)** | 사람의 확장이 평소대로(탭 주소로 계정 고름) 동작한다. 넘기는 것이 한 벌. 출처가 브라우저 주소 막대와 확인 창 둘에 보인다 | 사람 프로필에 진짜 출처의 가짜 문서를 만든다(A10). Bitwarden이 가로챈 문서에서도 채우는지 재야 한다(작업 1 관문 G1) |
| B. 클립보드 + 원격 조작 | 새 기술 없음(원격 데스크톱과 같다). A가 안 될 때의 수동 길로 남는다 | 클립보드는 OS 전체에 열리고, 금고의 출처 맞추기가 빠져 피싱 저항이 사람 눈에만 기댄다 |
| C. 원격 에이전트 프로필에 Bitwarden을 깔고 잠금을 사람이 원격에서 품 | 확장이 원격 페이지에 직접 채운다 | 잠금이 풀린 금고가 에이전트 곁에 있다(architecture 10절이 금지). 금고 전체가 원격 머신에 |
| D. 확장 API로 금고에서 꺼내기 | 깔끔 | 그런 공개 API가 없다(3절) |

**로그인 도움: 패스키**

| 길 | 장점 | 단점 |
|---|---|---|
| **A. 원격 가로채기(S28) + 보는 기기의 대리 양식 창에서 `get()` (선택, S30)** | 보안 키, 휴대폰, Bitwarden 패스키가 모두 평소의 Chrome 창으로. 비밀번호와 같은 길 | 고정 스크립트가 그 출처에서 돈다(해시 고정). 최상위 요청만 |
| B. 원격 가로채기 + 보는 기기의 Chromium 내부 override 길 | 표준 방향(`remoteDesktopClientOverride`·`remoteClientDataJSON`), 가짜 문서 없음, iframe(`crossOrigin`)도 맞게 | Bitwarden 패스키(페이지 스크립트로 동작)가 끼지 못한다. 내부 길을 여는 업스트림 줄. A의 관문이 틀리면 이것 |
| C. 보는 기기의 키를 원격 가상 인증기에 | 원격에서 바로 된다 | 개인 키가 원격으로. 금지(4.4) |
| D. 하이브리드 QR을 원격 화면에 띄워 휴대폰으로 | 표준 그대로 | 휴대폰이 원격 머신 곁에 없어 BLE 근접 확인이 실패한다(3절). 근접 확인의 목적이 바로 이것을 막는 것 |

**계정 역할을 누가 가지나 (S2)**: 로컬 데몬(선택) / 브라우저 C++ / CLI 상주 프로세스. 4.3 표와 S2 이유.

**동기화 설정의 내용 (S5)**: 계정 키로 암호화(선택, 약 +2일) / 서명한 평문을 기록에(서버와 VPS가 도메인 목록을 본다).

**관리 화면 (S18)**: `chrome://pegboard`(선택) / 서버 웹 화면.

## 6. 설계

### 6.1 구성

```
crates/pegboard-tunnel
  levels.rs     수준 다섯 더함, 판 관문 상수
  log.rs        op 더함: settings.set, key.epoch, key.wrap. 검증 규칙(6.4)
  acctkey.rs    계정 키 세대, HPKE 감싸기·풀기(입출력 없음)
  channel.rs    채널 이름 더함(recording, screen, confirm, credential, admin), 신용 0x10
  sync.rs       동기화 설정 꼴, 조이기 함수(입출력 없음)
crates/pegboard-remote
  agent/        로컬 데몬의 계정 역할: 토큰, 기록, 채널 묶음, 다시 붙기(S2)
  relay/        새 채널의 걸러냄과 중계(recording, screen, confirm, credential, admin)
  settings.rs   덩어리 올리기·받기, synced.json 쓰기
crates/pegboard-server
  blobs.rs      PUT/GET /v1/blobs/settings (암호문, 계정마다 하나, 64 KiB)
crates/pegboard-core
  ui/remote.rs  화면 통로의 remote.*, account.*, settings.sync.*, policy.local.*
  screen.rs     실시간 화면(screen.next), 조작(screen.input)
  assist/       잡아 두기, 도움 탭, 채우기, WebAuthn 중계, 대리 양식 창 가로채기
  policy_defaults.rs  [policy], 조임 적용
  recording/    recording.model, recording.frame(소켓)
browser/pegboard
  webui/        화면 통로 메서드, live/ 요청 필터, 새 화면(원격 화면, 기기), 리소스
  confirm/      확인 창 새 종류(credential, passkey, account, 원격 머리)
  assist/       openAssistWindow, 방문 기록 지우기, 세션 복원 제외
  webauthn/     에이전트 프로필의 WebAuthn 대리(S28)
  devtools/     PDL: openAssistWindow, assistWindowClosed, webauthnRequest, webauthnComplete, setWebAuthnForwarding
patches/pegboard-webauthn-proxy.patch   (S40)
```

새 의존성: `hpke`(RFC 9180), `chacha20poly1305`(XChaCha, 덩어리). MIT/Apache-2.0만, 판은 작업 2에서 고정.

### 6.2 로컬 데몬의 계정 역할 (S2)

- 포크 모드의 `pegboardd`가 시작할 때 `remote.json`(4단계)이 있으면 계정 역할을 켠다. 키는 키체인 "Pegboard Device Key"에서(묻지 않고 읽는지 [미확인], 작업 1 G6).
- 하는 일: 토큰(4단계 15분), 기록 받기와 검증(60초마다와 화면이 열릴 때), 릴레이별 오래 사는 스트림(`confirm`: 수준이 있는 릴레이마다 하나), 요청할 때 여는 스트림(`recording`, `screen`, `credential`, `admin`, `core`), 끊기면 4단계 백오프.
- 스트림 수: 4단계 한도(기기당 16) 안. `screen`은 한 번에 둘까지, `credential`은 도움 하나에 하나.
- CLI·MCP와 같은 기기 키를 쓴다. 기록 머리는 `remote.json`을 함께 쓰므로 파일 잠금(`flock`)으로 쓴다.
- 이 역할의 모든 일은 화면 통로(파이프)에서만 시작된다. 소켓 메서드가 없다(S8). 확인 스트림만 화면 없이도 산다(확인 창은 3b의 네이티브 창이므로).

### 6.3 수준과 채널

| 채널 | 수준 | 방향 | 메시지 |
|---|---|---|---|
| `core` | `use` | 요청→응답 | 4단계. 더함: `assist.request`(MCP 부탁, S21) |
| `recording` | `recording.read` | 요청→응답 | `recording.list`, `recording.model`, `recording.frame` |
| `screen` | `screen.view`(+ `screen.input`) | 열기 뒤 릴레이→기기 프레임, 기기→릴레이 신용·입력 | `open {sessionId, targetId?}`, 프레임 `{seq, w, h, jpeg}`, `input {events[]}`(수준 `screen.input`), `targets`(세션의 탭 목록 바뀜) |
| `confirm` | `confirm` | 릴레이→기기 알림, 기기→릴레이 답 | `confirm.pending {…3b 내용, sessionId, deadline}`, `confirm.gone`, `confirm.respond {confirmId, answer}` |
| `credential` | `credential.provide`(+ `screen.view`) | 양쪽 | 6.9 |
| `admin` | `manage` | 요청→응답 | `relay.audit.tail`, `relay.status` |

- 첫 Noise 메시지의 `channel`로 고르고 릴레이가 수준을 본다(4단계 6.6). 수준 없는 채널 → `CLOSE not_allowed`.
- 신용(`0x10`): `screen`만. 기기가 처음 2, 프레임을 그린 뒤 1씩. 신용이 없으면 원격 데몬은 프레임을 버린다(최신만 남김).
- 모든 채널의 출처 검사(4단계 K11)는 `session` 인자가 있는 메시지마다. `recording`은 S10.

### 6.4 설정 동기화

#### 6.4.1 꼴

```json
{"v":1,"version":12,
 "policy":{"deny":["eval"],"neverSkipConfirm":["upload","state"],"forceNoLocalhost":true,
           "forbidPrivateNetwork":true,"forbidClipboard":true,"requireAllowDomain":false},
 "recording":{"maxAgeDays":7,"screenOffDomains":["bank.example"],"forbidRecordExtras":["console"]},
 "relays":{"r_…":{"profiles":["default"],"deny":["upload"],"maxSessions":4}}}
```

모르는 필드는 거부한다(받은 쪽이 옛 판이면 S3과 같이 닫힌 쪽: 동기화 설정을 쓰지 못하면 그 머신은 마지막으로 받은 것을 쓰고 경고).

#### 6.4.2 조이는 방향

| 칸 | 조임(로컬 L, 동기화 S) | 동기화하지 않는 것 |
|---|---|---|
| `policy.deny` | L ∪ S | |
| `neverSkipConfirm` | L ∪ S (`--allow`로 그 분류를 건너뛰는 요청 거절) | |
| `forceNoLocalhost`, `forbidPrivateNetwork`, `forbidClipboard`, `requireAllowDomain` | L 또는 S | |
| `recording.maxAgeDays` | min(L, S) | `maxTotalGb`, `maxPerRecordingGb`(머신마다 디스크가 다르다) |
| `recording.screenOffDomains` | L ∪ S | |
| `forbidRecordExtras` | L ∪ S | |
| `relays.<id>.profiles` | L ∩ S(릴레이의 `relay.toml` 상한과) | `upload_dirs`(경로는 머신마다) |
| `relays.<id>.deny`, `maxSessions` | ∪, min | |
| (동기화하지 않음) | | 허용 도메인 목록(작업마다 다르다), 경로, 프로필 이름 목록, 키, 서버 주소 |

조임 함수는 하나(`sync::tighten`)이고 `proptest`로 "결과는 언제나 L보다 넓지 않다", "결과는 언제나 S보다 넓지 않다"를 고정한다.

#### 6.4.3 계정 키

- `key.epoch {epoch, wraps:[{member, enc, ct}]}`: 살아 있는 기기가 서명. 살아 있는 모든 구성원(기기와 릴레이)의 X25519 키로 감싼다. 빠진 구성원이 있으면 검증 실패.
- `key.wrap {epoch, member, enc, ct}`: 지금 세대를 새 구성원 하나에. `device.add`/`relay.add` 바로 뒤에 같은 승인자가.
- 첫 세대: 5단계 판 기기가 처음 동기화 설정을 쓸 때 `key.epoch 1`.
- `remove` 뒤: 폐기한 기기가 곧바로 새 세대를 더하고 덩어리를 다시 암호화해 올린다. 실패하면 화면이 "다시 시도"를 보인다(그동안 빠진 구성원은 옛 세대의 옛 설정만 안다).
- 검증 규칙: 세대는 1씩 는다. `settings.set`의 `epoch`는 그 시점의 최신 세대. 릴레이는 감쌈을 받기만 한다.

#### 6.4.4 적용

- 기기: 로컬 데몬(S2)이 기록에서 마지막 `settings.set`을 보고 덩어리를 받아(`GET /v1/blobs/settings`) 해시를 대조하고 풀어 `synced.json`(0600)에 쓴다. 데몬이 없는 기기(순정 모드)는 CLI가 원격 명령 때 같은 일을 한다.
- 릴레이 머신: 릴레이가 같은 일을 하고 `synced.json`을 쓴다. 그 머신의 데몬이 읽는다.
- 데몬은 `synced.json`이 바뀌면 다시 읽는다. 조이는 바뀜은 곧바로(열린 세션에 새 `deny`를 더하고, 끄는 도메인의 탭은 화면을 바로 닫는다: 3-3 U19), 푸는 바뀜은 다음 세션부터.
- 쓰기: `chrome://pegboard` 설정 "모든 기기"(★). 읽은 판에 바꿔 올리고, 기록 409면 다시 받아 사람에게 보인다.

### 6.5 원격 녹화 열람 (S10, S11)

- 화면: 기록 화면 위 "브라우저" 선택(로컬, 릴레이 이름들). 원격을 고르면 `remote.recordings.list {browser}`.
- 원격 데몬의 소켓: `recording.model {recordingId}`(3-3의 `recordings.get`과 같은 함수), `recording.frame {recordingId, name}`(같은 이름 검사). 릴레이가 출처를 거른다: 녹화의 세션 출처 기기 = 스트림 기기, 또는 스트림 기기가 `manage`.
- 크기: 모델 16 MiB(4단계 응용 메시지 한도), 프레임 8 MiB. 넘으면 그 요청만 실패.

### 6.6 원격 화면 (S14~S16, S39)

- 지금 화면의 원격 세션 줄에 "화면 보기". `remote.screen.open {browser, sessionId}` → 데몬이 `screen` 스트림 → 원격 데몬 `screen.next`(긴 기다림)로 그 세션의 활성 탭(세션 안 탭을 고를 수 있음).
- 페이지는 `chrome://pegboard/live/<스트림>/<순번>`을 `img`로 읽는다. 데이터 소스가 다음 프레임을 2초까지 기다린다. 화면을 닫거나 탭을 숨기면 스트림을 닫는다.
- 조작: "조작" 단추(★) → `remote.screen.input {stream, events}`. 브라우저는 그 프레임에 사용자 활성화가 있을 때만 켜기를 받고, 켠 뒤의 입력은 페이지가 그림 위에서 받은 사건만 넘긴다(포커스 잃으면 끔). 원격 데몬은 켜는 순간 그 세션을 `human_control`로 묶는다(S16).
- 원격 화면 위에 "[원격] office-mac · s_ab12cd34"를 늘 보인다(원격 페이지가 Pegboard 화면을 흉내 내도 이 줄은 그림 밖).

### 6.7 원격 확인 (S13)

- 보는 기기: 확인 스트림에서 `confirm.pending`이 오면 데몬이 3b 확인 창을 띄운다(브라우저에 Pegboard 도메인 확인 요청, 머리 "원격: office-mac", 세션 ID 먼저, 내용은 3b 꼴로 다시 그림). 3-3 확인 화면에도 같은 카드. 답은 `confirm.respond`(★ 또는 네이티브 창 단추).
- 원격: 릴레이가 원격 데몬의 `confirm.subscribe`(소켓 연결 하나)를 듣고 출처 기기의 스트림으로. 기기가 붙어 있지 않으면 보내지 않는다(원격 화면의 창과 60초 시간 한도는 그대로).
- 기록: `confirmed.by = "remote:d_…"`(새 값).

### 6.8 기기 관리 (S18, S19)

- "기기" 화면: 검증한 기록에서 구성원(이름, 종류, 지문, 언제 누가 더했나), 서버가 본 접속 상태와 판(그렇게 표시), 릴레이×기기 수준 표.
- 바꾸기(★ + 네이티브 확인 창, 항목을 문장으로: "laptop-2에게 office-mac의 화면 조작 권한을 준다"): `grant`, `ungrant`, `rename`, `remove`. 이 기기가 그 릴레이에 `manage`가 있을 때만 단추가 보인다(데몬이 다시 검사, 기록 검증기가 세 번째로).
- 릴레이 감사: `manage`면 "감사 보기" → `admin` 채널.
- 새 구성원 승인: "터미널에서 `pegboard approve <코드>`" 안내만(4단계 K22).

### 6.9 원격 로그인 도움

#### 6.9.1 비밀번호

```mermaid
sequenceDiagram
  participant A as 원격 에이전트
  participant RD as 원격 pegboardd·브라우저
  participant RL as 릴레이
  participant LD as 보는 기기 pegboardd
  participant UI as chrome://pegboard
  participant W as 대리 양식 창 (사람 프로필)
  participant C as 확인 창 (네이티브)
  A->>RD: (선택) MCP pegboard_login_help {reason}
  RD-->>LD: (core 응답·화면 띠) 로그인 도움 부탁
  Note over UI: 사람이 원격 화면을 보고 있다
  UI->>LD: remote.login.start (활성화)
  LD->>RL: credential 채널 열기 (credential.provide, screen.view)
  RL->>RD: assist.begin {sessionId}
  RD->>RD: 잡아 두기, 초기 스크립트 떼기, 도움 탭 열기
  RD-->>LD: assist.ready {assistId, origin, url, fields}
  LD->>LD: 출처 검사 (https, 사용자 정보 없음)
  LD->>W: openAssistWindow(url), Fetch로 고정 양식
  Note over W: 사람이 Bitwarden으로 채우고 "원격에 보낼 준비"
  W->>LD: POST (가로챔, 네트워크 없음)
  LD->>C: 릴레이·세션·출처·아이디
  C->>LD: 보내기 (사람)
  LD->>RL: assist.fill {assistId, username, password, otp?}
  LD->>W: 닫기, 방문 기록 지움, 값 지움
  RL->>RD: assist.fill
  RD->>RD: 출처·문서 같음 확인, 채우기 (자기 CDP)
  Note over RD: 사람이 원격 화면에서 로그인 누름 (또는 "제출")
  RD->>RD: 탐색 → 잡아 두기 끝, 도움 탭을 세션에
  RD-->>LD: assist.end {outcome}
```

- `fields`: 원격 데몬이 찾은 칸의 종류(아이디, 비밀번호, 일회용 코드)만. 칸 이름·라벨·페이지 글은 보내지 않는다(S34).
- 다단계(아이디 다음 화면에 비밀번호): 첫 채우기 뒤 도움은 이어지고, 도움 탭이 같은 출처 안에서 탐색하면 잡아 두기를 유지한 채 "다음 칸"을 다시 알린다. 출처가 바뀌면(예: 계정 서버로 넘어감) 새 출처로 다시 묻는다.

#### 6.9.2 패스키

```mermaid
sequenceDiagram
  participant P as 도움 탭의 페이지
  participant RB as 원격 브라우저 (WebAuthn 대리)
  participant RD as 원격 pegboardd
  participant LD as 보는 기기 pegboardd
  participant C as 확인 창
  participant W as 대리 양식 창 (패스키 판)
  participant K as 보안 키 / 휴대폰 / Bitwarden
  P->>RB: navigator.credentials.get(options)
  RB->>RB: 도움 탭·같은 문서·최상위·get인가 (아니면 NotAllowedError)
  RB->>RD: Pegboard.webauthnRequest {origin, requestJson}
  RD->>LD: assist.passkey.request (credential 채널)
  LD->>LD: 출처·rpId 접미사 검사, 인자 허용목록으로 다시 만듦
  LD->>C: "office-mac 세션의 nid.example.com 패스키 로그인"
  C->>LD: 패스키 사용 (사람)
  LD->>W: 대리 양식 창(패스키 판), 고정 스크립트가 get()
  W->>K: Chrome 패스키 창 / Bitwarden 창, 사용자 확인
  K-->>W: 응답
  W->>LD: 숨은 칸 POST (가로챔)
  LD->>LD: 응답 허용목록, clientDataJSON 대조
  LD->>RD: assist.passkey.response
  RD->>RB: Pegboard.webauthnComplete
  RB-->>P: PublicKeyCredential
```

- 보는 기기의 Chrome 패스키 창이 "nid.example.com에 로그인"을 다시 보인다(출처가 두 번 보인다).
- 응답 `clientDataJSON`은 그 출처의 최상위 문서가 만든 꼴과 같다. 원격 페이지가 받는 것은 그 바이트 그대로다(원격 브라우저가 다시 만들지 않는다).

#### 6.9.3 도움 탭과 잡아 두기 (S24~S27)

- 시작: 원격 데몬이 (1) 그 프로필의 모든 세션을 잡아 두고(진행 중인 명령은 끝까지, 새 명령 거부), (2) 프록시가 에이전트 연결이 등록한 초기 스크립트를 떼고, (3) 지금 탭 주소로 새 탭을 열어(`Target.createTarget`, 열린 쪽 없음) 프록시가 그 타깃을 에이전트에게 감추고, (4) 서비스 워커 우회를 걸고, (5) 첫 탐색이 끝나면 출처를 읽어 `assist.ready`.
- 동안: 원격 화면은 도움 탭을 보인다. 사람의 조작(`screen.input`)은 도움 탭에만.
- 끝: S25. 끝나면 도움 탭을 세션의 탭그룹에 넣고(에이전트에게 보임), 동작 기록 `login_help {origin, kind, outcome}`, 녹화의 화면을 다시 찍는다.
- 남는 것: 끝난 뒤 사이트의 자바스크립트가 비밀번호를 메모리에 쥐고 있으면 에이전트의 `eval`이 그것을 찾을 수 있다. 단일 페이지 앱의 로그인 뒤에 흔하지 않지만 없다고 할 수 없다(11절).

#### 6.9.4 대리 양식 창 (S33~S37)

- `Pegboard.openAssistWindow {assistId, url}`(소유자만): 브라우저가 URL을 다시 검사(https, 사용자 정보 없음), 사람 일반 프로필(S36)에 팝업 창을 `about:blank`로 열고 `targetId`를 돌려준다. 창 제목 앞에 "Pegboard 로그인 도움 · "을 붙인다. 닫히면 `assistWindowClosed`.
- 데몬: 붙기 → `Fetch.enable [{urlPattern:"*", requestStage:"Request"}]`, `Network.setBypassServiceWorker`, `Network.setCacheDisabled` → `Page.navigate url`. 요청마다 S33 규칙. 가로챈 요청의 머리는 읽지 않는다(`Cookie`가 그 자리에 있는지 [미확인], G3).
- 고정 양식(비밀번호 판): 제목 "원격 로그인 도움"(그 출처의 문서 제목이 된다. 원격 글 없음), 설명 "이 양식에 넣은 값은 확인 뒤 원격 브라우저로 보내집니다", 칸 셋, 단추 하나.
- 고정 양식(패스키 판): 설명, "패스키 선택" 단추(누르면 고정 스크립트가 `get()`), 숨은 칸, 자동 제출.
- 3분 뒤, 보냄·취소 뒤, 데몬이 다시 뜨면 창을 닫는다. 닫을 때 방문 기록에서 그 URL을 지운다.

#### 6.9.5 한도와 시간

세션당 대기 요청 1, 릴레이당 10분 5번, 거절 뒤 그 세션 5분, 도움 3분, 패스키 요청 min(페이지 timeout, 120초), 대리 양식 창 3분, 아이디 256자, 비밀번호 1024자, 일회용 코드 16자, `allowCredentials` 64개, 패스키 요청 JSON 64 KiB.

### 6.10 `chrome://pegboard`의 바뀜

- 지금: 로컬 세션 아래에 릴레이별 "원격" 묶음(그 기기가 만든 원격 세션, `core` 채널의 `session.list`). 원격 세션마다 화면 보기, 로그인 도움 띠.
- 원격 화면 보기(새 경로 `/remote/<브라우저>/<세션>`): 그림, 머리줄(S39), 조작, 로그인 도움, 끝.
- 기록: 브라우저 선택.
- 확인: 원격 확인 카드(머리 "원격").
- 기기(새 경로 `/devices`).
- 설정: "이 기기"(3-3 녹화 설정 + 기본 정책), "모든 기기"(동기화 설정, 계정이 없으면 숨김).
- 모든 원격 글(세션 이름, 주소, 확인 내용)은 3-3 그대로 `textContent`로만. 탭 제목은 언제나 "Pegboard".

### 6.11 Chromium 변경

| 무엇 | 어디 | 업스트림 줄 |
|---|---|---|
| PDL: `openAssistWindow`, `assistWindowClosed`, `webauthnRequest`, `webauthnComplete`, `setWebAuthnForwarding`, 확인 요청의 새 종류 | `//pegboard/devtools` | 0 |
| 대리 양식 창(팝업, 제목, 세션 복원 제외, 방문 기록 지우기) | `//pegboard/assist` | 0 [미확인: 세션 복원 제외를 공개 API로 할 수 있는지, G3] |
| 확인 창 새 종류(`credential`, `passkey`, `account`), 원격 머리 | `//pegboard/confirm` | 0 |
| 화면 통로 메서드 목록, `live/` 요청 필터, 새 화면 | `//pegboard/webui` | 0 |
| 에이전트 프로필의 WebAuthn 대리 | `//pegboard/webauthn` + 갈고리 | 2~4 [미확인: `ContentBrowserClient`의 WebAuthn 대리 갈고리 이름과 프로필별 등록 방법, G4] |

패치 머리말에 목적과 업스트림 파일을 적고 리베이스 감시(`browser/rebase/watch`)에 갈고리 파일을 더한다.

### 6.12 시험

- **입출력 없는 단위 시험**(`pegboard-tunnel`): 새 `op` 검증(릴레이의 `settings.set`, 세대 건너뜀, 빠진 구성원에게 감싼 세대, `key.epoch`에 살아 있는 구성원이 빠짐, 4단계 판 검증기는 5단계 항목에 실패), HPKE 감싸기 왕복과 다른 구성원 키로 풀기 실패, 덩어리 연관 데이터(다른 계정·세대·판으로 옮기면 실패), `tighten`의 `proptest`.
- **한 프로세스 전체 왕복**(4단계 하네스에 더함): 채널마다 수준 없음 거절, 출처 검사, 확인 왕복, 녹화 모델과 프레임, 화면 신용, 도움 흐름(가짜 원격 데몬), 공격자 서버(덩어리 바꾸기·되돌리기·숨기기).
- **공격자 원격**(새 묶음): 가짜 릴레이·원격 데몬이 (가) http 출처, (나) 사용자 정보가 든 URL, (다) rpId가 접미사가 아님, (라) `prf` 확장, (마) 응답에 없는 필드를 요구, (바) 같은 `assistId`로 두 번 채우기 요구, (사) 사람이 보지 않는 세션의 요청, (아) 한도 넘는 요청을 한다. 매번 확인 창이 뜨지 않거나(가~다, 사, 아) 보내는 것이 허용목록뿐이다(라, 마), 두 번째는 거절(바).
- **실제 브라우저**(시험 기기): 대리 양식 창(가로채기, 네트워크 요청 0, 방문 기록 없음, `Set-Cookie` 없음, 캐시 없음, 서비스 워커 우회), 시험 확장(시험용 비밀번호 관리 확장 흉내: 탭 주소로 채우기)으로 채우기 → 확인 창 시험 훅 → 원격 채우기, 잡아 두기 동안 에이전트 명령 거부, 도움 탭이 에이전트에게 안 보임, WebAuthn 가로채기(CDP 가상 인증기를 **보는 쪽**에 두고 원격 쪽 요청을 넘김), 다른 탭의 패스키 요청 거절, 원격 화면·조작, 원격 확인. 두 기기 시험과 실제 Bitwarden·보안 키·휴대폰은 사람 확인 목록.
- 모든 보안 판정 줄에 변형 확인(계획의 작업마다).

## 7. 위험과 측정할 것

작업 1이 관문 G1~G7을 잰다. 틀리면 그 결정을 고친 뒤 진행한다.

1. **G1 Bitwarden이 가로챈 문서에 채우는가** [미확인]: 인라인 메뉴, 단축키, 팝업의 "채우기", URI 매칭(기본 도메인, 정확히). 안 되면 비밀번호 도움은 "클립보드 + 원격 조작"의 수동 길만(접근 방식 B)으로 줄이고 9절에 다시 묻는다.
2. **G2 Bitwarden 패스키와 Chrome 패스키 창이 대리 양식 창에서 뜨는가** [미확인]. 보안 키, 휴대폰(하이브리드는 우리 빌드에서 터널 서버에 닿는지), Bitwarden 패스키, iCloud 키체인(안 될 것으로 본다). Bitwarden이 안 되면 S30을 접근 방식 B(내부 override)로.
3. **G3 가로채기의 빈틈** [미확인]: 요청 단계 머리에 `Cookie`가 보이는지, 서비스 워커 우회가 탐색에 듣는지, 방문 기록 지우기, 세션 복원 제외를 업스트림 0줄로 할 수 있는지, `Fetch`가 붙기 전에 요청이 나가는 틈이 없는지(창을 `about:blank`로 연 뒤 붙고 탐색).
4. **G4 WebAuthn 대리 갈고리** [미확인]: `156.0.8078.129`에서 확장 API `webAuthenticationProxy`가 쓰는 `content` 갈고리의 이름, 프로필별로 다른 대리를 붙일 수 있는지, 업스트림 줄 수. 예산(S40)을 넘으면 멈추고 보고.
5. **G5 에이전트 쪽 초기 스크립트** [미확인]: agent-browser가 스스로 등록하는 초기 스크립트(`vitals` 등)를 떼어도 동작하는지, 프록시가 에이전트 연결의 등록을 모두 추적하는지.
6. **G6 키체인** [미확인]: 포크 앱이 띄운 `pegboardd`가 "Pegboard Device Key"를 묻지 않고 읽는지(4단계 7절 2와 같은 질문의 데몬 판).
7. **G7 화면 스트림** [측정]: 같은 지역 서버에서 초당 장수, 지연 p50, 서버 대역폭. 목표 지연 500ms 이하, 5 fps 이상. 못 미치면 품질·크기를 낮추고, 그래도 안 되면 직접 연결을 열린 항목에서 당긴다(9절 질문 9).
8. **다단계 로그인의 칸 찾기**: 칸을 못 찾는 사이트가 있다. 못 찾으면 원격 화면에서 사람이 그 칸을 누른 뒤 "이 칸에 채우기"를 누르는 길(포커스된 칸).
9. **원격 확인 시간**: 60초 안에 사람이 보지 못하는 일이 늘 수 있다. 재고 필요하면 원격 출처 세션만 늘린다.
10. **계정 키 세대 바꾸기 실패**: 폐기한 기기가 새 세대를 올리기 전에 꺼지면 빠진 구성원이 옛 설정을 계속 안다(새 설정은 모른다). 화면이 다시 시도를 보인다.
11. **판 섞임**: S3. 자동 업데이트 순서에 따라 잠깐 5단계 항목을 못 쓴다.

## 8. 정한 값

| 항목 | 값 |
|---|---|
| 새 수준 | `recording.read`, `screen.view`, `screen.input`, `confirm`, `credential.provide` |
| 새 채널 | `recording`, `screen`, `confirm`, `credential`, `admin` |
| 새 기록 `op` | `settings.set`, `key.epoch`, `key.wrap` |
| 동기화 덩어리 | 계정마다 하나, 64 KiB, XChaCha20-Poly1305 |
| 계정 키 | 32바이트, HPKE X25519-HKDF-SHA256-ChaCha20Poly1305, 용도 `pegboard-acct-key-v1` |
| 화면 | JPEG 60, 가로 1280 이하, 10 fps 이하, 신용 처음 2 |
| 조작 | 초당 60 사건 |
| 원격 녹화 메모리 | 64 MiB |
| 로그인 도움 | 6.9.5 |
| 확인 창 | 1초 뒤 활성, 기본 포커스 취소 |
| 패치 증가 | 10줄 이하 |

## 9. 사용자에게 물은 것

**확정 (2026-12-07)**: 사용자가 따로 답하지 않아 아래 제안대로 확정했다. 게시(canary)만은 그때 따로 승인받는다.

1. **동기화 설정을 암호화할까** — 제안: 한다(계정 키, 약 +2일, 6단계가 이어 씀). 안 하면 서명한 평문을 기록에 두고 서버가 도메인 목록을 본다.
2. **관리 화면을 어디에** — 제안: `chrome://pegboard`의 "기기" 화면만. 서버 웹 화면은 만들지 않는다(로드맵의 "웹"을 바꾼다).
3. **새 릴레이의 기본 권한** — 제안: 릴레이를 승인한 기기는 보기·녹화·확인을 함께 받고, 화면 조작과 로그인 도움은 따로 준다.
4. **로그인 도움의 범위** — 제안: 비밀번호, 일회용 코드, 패스키 로그인(`get`)까지. 원격에서 새 패스키 만들기는 하지 않는다.
5. **원격 머신 쪽 끄개** — 제안: 권한(`credential.provide`)만으로 켜지고, `relay.toml`의 `allow_login_help = false`로 그 머신에서 끌 수 있다.
6. **허용 사이트 목록** — 제안: 목록 없이 매번 확인 창에서 묻는다. 자동 승인과 "기억하기"는 없다. IP 주소 출처는 거절.
7. **실시간 화면과 화면 끄기 도메인** — 제안: 실시간으로는 보인다(저장하지 않으므로). 녹화는 지금처럼 끈다.
8. **원격 조작 중 에이전트** — 제안: 그 세션의 에이전트 명령을 멈춘다(`human_control`).
9. **직접 연결** — 제안: 5단계에 넣지 않는다. 서버를 거친 화면의 지연과 대역폭을 재고 모자라면 그때.
10. **나눠 내기** — 제안: 5a(동기화, 녹화, 확인, 기기) → 5b(화면) → 5c(로그인 도움), 각각 canary. 4단계와 3-3 병합 뒤 시작.
11. **원격 녹화를 누가 보나** — 제안: 그 기기가 만든 세션의 녹화. 그 릴레이에 `manage`가 있으면 그 머신의 모든 녹화.
12. **iCloud 키체인 패스키** — 제안: 되지 않는 것을 받아들인다(보안 키, 휴대폰, Bitwarden 패스키를 쓴다). 작업 1에서 확인한다.

## 10. 끝나는 조건

1. 2절 목표 1~6이 시험 기기와 개발 기기에서 실제로 된다. 사람 확인 목록(실제 Bitwarden, 보안 키, 휴대폰 포함) 통과.
2. 2절 실패 조건마다 자동 시험이나 검토가 있고, 보안 판정 줄마다 변형 확인이 하나 이상 있다.
3. `cargo test --workspace`, `clippy -D warnings`, `fmt --check`, 기존 시험 기기 묶음(`fork-core`, `fork-cli`, `phase4-remote`)과 새 묶음 `remote-ui`, `login-help` 통과.
4. 보안 검토(계획의 표시한 작업)와 처음 보는 검토자의 전체 검토(4절만 들고) 지적을 고치고 재검토까지.
5. 관문 G1~G7의 결과를 spike-findings에 적었다. 패치 예산(`budget.sh`) 안.
6. 5a·5b·5c를 사용자 승인으로 canary로 냈다.
7. 문서: 이 설계의 "만든 그대로", architecture 9~11절(계정 역할, 동기화, 남는 위험), 로드맵 5단계(관리 화면을 바꾼 것), README의 원격 절, `docs/self-hosting.md`(덩어리 저장).

## 11. 남는 위험

- **장악된 원격 머신은 출처를 속인다**(T13). 사람이 그럴듯한 출처를 승인하면 그 비밀번호가 샌다. WebAuthn 원격 데스크톱 지원이 스스로 "피싱 저항을 약하게 한다"고 밝힌 것과 같은 한계다. 패스키를 쓰면 그 로그인 한 번으로 줄어든다. 사람에게 "원격 머신이 안전할 때만"을 확인 창 문구로 알린다.
- **도움 뒤 페이지 메모리**: 끝난 뒤 사이트의 자바스크립트가 쥔 비밀번호를 에이전트의 `eval`이 찾을 수 있다(6.9.3).
- **에이전트가 고른 주소**: 도움 탭은 에이전트가 있던 주소(쿼리 포함)로 열린다. 정상 사이트의 반사형 XSS가 그 쿼리에 있으면 도움 탭에서 돈다.
- **사람 프로필의 다른 확장**(T14): 대리 양식 창의 값을 실제 사이트에서와 같이 읽는다.
- **대리 양식 창은 진짜 출처의 문서다.** 고정 스크립트(패스키 판)가 그 출처의 비 HttpOnly 쿠키와 저장소에 닿을 수 있는 자리에서 돈다(읽지 않는다). 이 바이트에 원격 글이 섞이는 버그는 사람 프로필의 그 출처에 대한 XSS와 같다. 그래서 바꿔 넣는 글이 없게 만들었고 시험이 바이트를 고정한다.
- **하이브리드의 근접**: 휴대폰의 근접 확인은 보는 기기까지다. 원격까지의 길은 종단 간 채널과 사람의 판단이 지킨다.
- **셸과 손쉬운 사용 권한이 있는 보는 기기의 에이전트**는 확인 창을 누를 수 있다(3b 기존 위험). 보는 기기의 에이전트에게는 MCP만 준다.
- **서버의 꼬리 숨기기**(4단계 11절): 새 동기화 설정과 폐기 뒤 새 세대가 일부 구성원에게 늦게 간다.
- **원격 조작은 `use`와 같은 무게다**: `screen.input`을 받은 기기는 사람 손으로 에이전트 프로필의 계정을 쓴다.
- **메타데이터**: 서버는 화면 스트림의 크기와 시간, 동기화 덩어리의 크기와 바뀐 시각을 본다.
- **수준 없는 장악된 기기도 동기화 설정을 바꾼다**: `settings.set`과 `key.epoch`는 릴레이 수준과 상관없이 살아 있는 기기면 서명한다. 장악된 기기는 모든 머신을 지나치게 조일 수 있다(조이기만 하므로 새는 것은 없다). 기록에 누가 바꿨는지 남고, 그 기기를 빼면 끝난다.
- **판 알림은 서버의 말이다**: `/v1/features`는 편의 검사일 뿐이다. 서버가 거짓말하면 4단계 구성원이 5단계 항목을 받고 닫힌 쪽으로 실패한다(가용성만 잃는다).

## 12. 열린 항목 (5단계 뒤)

- 직접 연결(WebRTC)로 화면 스트림.
- 원격 패스키 만들기.
- 다른 출처 iframe의 입력란과 패스키 요청(`crossOrigin`, `topOrigin`): 내부 override 길(접근 방식 B)과 함께.
- 구성원 시드에서 HPKE 전용 X25519 키를 따로 유도할지(지금은 Noise 정적 키와 같은 키. 키 유도가 달라 섞이지 않는다).
- `remoteClientDataJSON`이 Chromium에 나오면 패스키 길을 그쪽으로 옮길지 다시 본다.
- 원격 녹화 keep·삭제.
- 화면에서 새 구성원 승인(지금은 터미널).
- 허용 사이트 목록(9절 질문 6에서 원하면).
- MCP 에이전트가 자기 원격 세션의 녹화를 글로 읽기(로컬 `pegboard_recording_get`과 같게).
