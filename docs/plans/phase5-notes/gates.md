# 5단계 관문 G1~G7 (작업 1)

설계 7절의 관문. 측정 기준: Chromium `156.0.8078.129`(주 트리 `pegboard-work`), pegboard `main` `50c2193`.

## 결과

| 관문 | 상태 | 결과 |
|---|---|---|
| G4 WebAuthn 대리 갈고리 | **측정함 (소스, 2026-12-07)** | 아래 |
| G3 가로채기의 빈틈 | 시험 기기, 사람 없음. 5c 전 첫 시험 기기 바퀴에 함께 | — |
| G5 에이전트 쪽 초기 스크립트 | 시험 기기, 사람 없음. 5c 전 | — |
| G7 화면 스트림 | 시험 기기 + 개발 기기, 사람 없음. 5b 전 | — |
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

## 사람에게 부탁할 것 (한 번에)

5c 전에 모아서 부탁한다. 시험 기기, 시험 프로필, 시험 사이트(`login.example.test`, 시험 CA)만 쓴다. 실제 계정은 쓰지 않는다.

1. **G1**: 시험 프로필에 Bitwarden 확장을 깔고 잠금을 풀고, 시험 사이트의 시험 아이디·비밀번호를 하나 넣는다. 데몬이 가로채 만든 시험 양식 창에서 (가) 인라인 메뉴로 채우기, (나) 단축키(⌘⇧L), (다) 확장 팝업의 채우기가 되는지. (라) URI 매칭을 "기본 도메인"과 "정확히"로 바꿔 각각.
2. **G2**: 같은 창의 패스키 판에서 (가) Bitwarden 패스키 창, (나) USB 보안 키, (다) 휴대폰 QR(하이브리드), (라) iCloud 키체인 선택지가 뜨는지.
3. **G6**(뜨면): 배포 앱의 데몬이 "Pegboard Device Key"를 처음 읽을 때 키체인 창이 뜨면 "항상 허용"을 누르고, 그다음 앱 업데이트 뒤 다시 묻는지.
