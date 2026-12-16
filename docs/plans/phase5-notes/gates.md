# 5단계 관문 G1~G7 (작업 1)

설계 7절의 관문. 측정 기준: Chromium `156.0.8078.129`(주 트리 `pegboard-work`), pegboard `main` `50c2193`.

## 결과

| 관문 | 상태 | 결과 |
|---|---|---|
| G4 WebAuthn 대리 갈고리 | **측정함 (소스, 2026-12-07)** | 아래 |
| G3 가로채기의 빈틈 | **측정함 (시험 기기, 2026-12-07)**, TLS·세션 복원·기록 지우기는 못 잼 | 아래. 빈틈 둘: 방문 기록, 서비스 워커 갱신 요청 |
| G5 에이전트 쪽 초기 스크립트 | **측정함 (시험 기기, 2026-12-07)** | 아래. agent-browser는 초기 스크립트 없이도 기본 명령이 모두 됨 |
| G7 화면 스트림 | **같은 기기만 측정 (시험 기기, 2026-12-07)**, 서버 경유 지연은 못 잼 | 아래. 숨은 탭은 그림 0장 |
| G6 키체인(데몬이 기기 키 읽기) | 시험 기기 배포 앱. 키체인 창이 뜨면 사람 | 작업 5에서 |
| G1 Bitwarden 채우기 | **사람 필요** | 아래 "사람에게 부탁할 것" |
| G2 패스키 창 | **사람 필요** | 아래 |

G3, G5, G7은 5a의 어느 결정에도 영향이 없다(5b·5c의 결정만 바꾼다). 그래서 5a의 첫 시험 기기 바퀴(작업 4 단계 5)에 측정용 `#[ignore]` 시험을 함께 실어 기계 시간을 한 번에 쓴다.

## G4 (소스 읽기)

- 갈고리는 `content::WebAuthenticationDelegate::MaybeGetRequestProxy(BrowserContext*, const url::Origin& caller_origin)`이다(`content/public/browser/web_authentication_delegate.h` 105~110행). Chrome의 구현 `ChromeWebAuthenticationDelegate::MaybeGetRequestProxy`(`chrome/browser/webauthn/chrome_web_authentication_delegate.cc` 324행)가 프로필의 `WebAuthenticationProxyService`(확장 API `webAuthenticationProxy`)를 돌려준다. 대리 인터페이스는 `content/public/browser/web_authentication_request_proxy.h`(`IsActive(origin)`, `SignalCreateRequest`, `SignalGetRequest`, `SignalIsUvpaaRequest`, `CancelRequest`)로 공개다.
- **갈고리가 받는 것은 프로필과 호출자 출처뿐이다.** 어느 탭·문서·프레임의 요청인지는 대리에게 오지 않는다. 설계 S29의 "도움 탭의 같은 문서만"은 이 갈고리만으로는 판정할 수 없다(설계를 고쳤다, 아래).
- 대리에 넘기기 전에 브라우저가 이미 하는 것(`authenticator_common_impl.cc` 1880~1975행): 보안 수준(TLS) 검사, rpId 검증(`ContinueGetAssertionAfterRpIdCheck`), appid 검사. 대리가 붙어 있으면 **조건부 요청과 이미 대리된 요청(`remoteDesktopClientOverride`, `remoteClientDataJSON`)은 `NotAllowedError`**로 끝낸다. 넘기는 요청에는 브라우저가 `remoteDesktopClientOverride {origin: 호출자 출처, sameOriginWithAncestors: !다른 출처 iframe}`을 채워 넣는다.
- 가상 인증기(CDP `WebAuthn`)가 그 프레임에 켜져 있으면 대리를 쓰지 않는다(3555행). 시험에서 원격 쪽에 가상 인증기를 켜면 대리 시험이 안 된다(보는 쪽에만 켠다. 설계 6.12 그대로).
- 업스트림 줄: `chrome/browser/webauthn/BUILD.gn` 의존 1줄, `chrome_web_authentication_delegate.cc`의 `#include` 1줄과 앞머리 호출 1~2줄 = **3~4줄**. 3c의 `pegboard-about-update.patch`와 같은 꼴(의존 + include + 호출). `//pegboard/webauthn`의 갈고리 대상은 `chrome/browser`에 의존하지 않는 작은 등록 함수로 둬 의존 순환을 피한다. 예산(10줄) 안.

## 설계에 준 바뀜 (G4)

- S29: 도움 탭·같은 문서의 판정은 갈고리 대신 **잡아 두기 동안 그 프로필의 다른 모든 페이지 타깃을 얼린다**(`Page.setWebLifecycleState frozen`, 원격 데몬 자신의 연결)로 한다. 얼린 페이지의 자바스크립트는 돌지 않으므로 요청을 낼 수 있는 페이지는 도움 탭뿐이다. 대리의 `IsActive`는 도움 출처에만 참이다. 다른 출처 iframe의 요청은 넘어온 `sameOriginWithAncestors`가 거짓이면 거절한다.
- 조건부 요청: 대리가 붙은 동안 업스트림이 `NotAllowedError`로 끝낸다. 띠의 "패스키로 로그인 가능" 표시는 없앤다. 사이트가 조건부 요청만 쓰면 사람이 페이지의 "패스키로 로그인" 단추를 눌러야 한다.

## G3·G5·G7 (시험 기기, 2026-12-07)

측정: `crates/pegboard-core/tests/e2e_gates5.rs`(묶음 `gates5`), 개발 앱(phase5-sync `a69f0aa` 위 G5·G7 고침), 공유 시험 브라우저. 원자료는 실행 로그 `target/rebase/<판>/test/gates5.log`의 `GATE ` 줄(커밋하지 않음).

**G3 가로채기의 빈틈.** 사람 프로필에 `Target.createTarget(browserContextId, newWindow)`로 창을 열 수 있었다(팝업 대체 불필요).
- 이름 있는 출처(호스트 규칙으로 루프백), `Fetch.enable` + `setBypassServiceWorker` + `setCacheDisabled`: 문서는 고정 바이트로 채워지고 **시험 서버에 닿은 요청 0**. 하위 자원(이미지·스크립트)은 Request 단계에서 실패시켜 0.
- Request 단계의 문서 요청 머리에 **`Cookie`가 실려 있다**(심어 둔 쿠키). 가로채는 쪽(데몬)이 그 출처의 쿠키를 본다는 뜻이다. 5c는 이 머리를 기록·전달하지 않아야 한다.
- 서비스 워커가 있는 출처: 우회를 켜면 탐색은 가로채기가 답하지만(`answeredBy: interception`), **워커 스크립트 갱신 요청 `GET /sw/sw.js` 하나가 서버에 닿았다**(대조군과 같음). 쿠키는 없음. 빈틈: 서비스 워커가 등록된 출처를 가로채면 그 출처에 갱신 요청이 간다.
- **방문 기록에 남는다**: 가로챈 이름 있는 URL과 우회 탐색 URL 모두 프로필 `History`에 기록됐다. CDP에는 기록 항목을 지우는 메서드가 없다.
- 못 잰 것: https(시험 CA·TLS 루프백 서버가 이 묶음에 없음, HSTS·인증서 머리 미확인), 창을 닫고 다시 켤 때의 세션 복원(공유 브라우저를 다시 켜야 함), 기록 지우기.

**G5 에이전트 쪽 초기 스크립트.** agent-browser(고정 판)는 세션 연결에서 `Page.addScriptToEvaluateOnNewDocument`를 한 번 등록한다(`Runtime.addBinding` 없음).
- 클립보드 닫힌 정책: 프록시가 거절해도 `open`·`snapshot`·`click`·`fill`·`vitals`가 모두 되고 효과도 맞다.
- 클립보드 연 정책: 등록이 브라우저에 닿는다(`identifier 1`). 에이전트 연결로 지우기(`removeScriptToEvaluateOnNewDocument`)는 세션 프록시가 허용하지 않는다(`-32601`). 지운 뒤 명령도 그대로 된다.
- 탭이 성공으로 속이고 삼킨 경우: 명령이 모두 된다.
- 결론: 5c가 도움 탭에서 에이전트 쪽 초기 스크립트를 막거나 없애도 agent-browser의 기본 명령은 깨지지 않는다.

**G7 화면 스트림**(같은 기기, 데몬 자신의 연결, 1200×1203 dpr 1, JPEG q60, 스크롤 중 10초).
- **숨은(뒤에 있는) 탭은 그림 0장**이다. `Page.bringToFront`로 보이게 한 뒤: 59.8 fps, 프레임 평균 118 KB(p95 125 KB), **약 7 MB/s**.
- 지연(메타데이터 시각 → 받음): 같은 기기라 ≈0(시계 차이 −5 ms). 서버 경유 지연은 배포가 없어 못 쟀다.
- 5b에 주는 것: (1) 원격 화면은 보는 탭을 앞으로 가져와야 한다(또는 숨으면 "그림 없음" 표시). (2) 신용 없이 흘리면 7 MB/s라 신용(`0x10`)·`everyNthFrame`로 줄이는 것이 필수다.

## 사람에게 부탁할 것 (한 번에)

5c 전에 모아서 부탁한다. 시험 기기, 시험 프로필, 시험 사이트(`login.example.test`, 시험 CA)만 쓴다. 실제 계정은 쓰지 않는다.

1. **G1**: 시험 프로필에 Bitwarden 확장을 깔고 잠금을 풀고, 시험 사이트의 시험 아이디·비밀번호를 하나 넣는다. 데몬이 가로채 만든 시험 양식 창에서 (가) 인라인 메뉴로 채우기, (나) 단축키(⌘⇧L), (다) 확장 팝업의 채우기가 되는지. (라) URI 매칭을 "기본 도메인"과 "정확히"로 바꿔 각각.
2. **G2**: 같은 창의 패스키 판에서 (가) Bitwarden 패스키 창, (나) USB 보안 키, (다) 휴대폰 QR(하이브리드), (라) iCloud 키체인 선택지가 뜨는지.
3. **G6**(뜨면): 배포 앱의 데몬이 "Pegboard Device Key"를 처음 읽을 때 키체인 창이 뜨면 "항상 허용"을 누르고, 그다음 앱 업데이트 뒤 다시 묻는지.
