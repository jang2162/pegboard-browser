# 4단계 설계: 릴레이와 호스팅 서버

- 작성일: 2026-12-04
- 상태: **구현됨(작업 1~15, 2026-12-07), 작업 16(두 기기·사람 확인)과 실제 서버 배포는 남음.** 만든 그대로는 13절. 처음 상태: 설계 초안. 사용자가 결정을 작성자에게 맡겼다(2026-12-04). 아래 "결정"은 작성자가 정한 것이고 사용자가 고칠 수 있다. 사용자가 정해야 하는 것은 9절에 따로 모았다. 구현하며 처음 제안과 달라지는 곳은 3a~3-2처럼 그 자리에 "처음 제안은 …"으로 적는다.
- 기반: [roadmap.md 4단계](../roadmap.md#4단계-릴레이와-호스팅-서버) 할 일 1~9와 5단계 할 일 1~6(특히 3 원격 화면 보기, 4 원격 확인, 6 원격 로그인 도움), [architecture.md](../architecture.md) 결정 4(원격은 명령 단위로 중계), 결정 5(Rust 단일 바이너리), 9절(릴레이), 10절(호스팅 서버, 자체 호스팅 사용자 결정), 11절(보안, "릴레이와 서버 간 인증과 암호화", 남는 위험), [open-questions.md](../open-questions.md) Q5(화면 있는 데스크톱), Q8(직접 띄우는 서버, 개인 계정, 종단 간 암호화는 나중), [2a 설계](./2026-11-13-phase2a-mcp-and-policy-design.md)(MCP 모드와 세션 정책), [3b 설계](./2026-11-25-phase3b-browser-ui-design.md)(확인 중개자), [3c 설계](./2026-11-26-phase3c-release-design.md)(앱 안의 `pegboard`, 키체인), [3d 설계](./2026-12-02-phase3d-rebase-design.md)(`remote-test.sh`와 시험 묶음), [spike-findings.md](../spike-findings.md) "1단계 M1"(화면 잠금 중 자동화), "3c 작업 12"(키체인 항목, 사람 없는 화면에서 멈추는 요청)
- 코드 조사 기준: 이 문서를 쓴 때의 main(`9c0df61`).

## 용어

- **클라이언트 기기**(줄여 기기): CLI와 MCP를 쓰는 머신. 보통 에이전트가 도는 노트북. 계정에 등록된 키 쌍을 가진다.
- **릴레이**: 원격 머신에서 도는 `pegboard relay run`. 그 머신의 `pegboardd`에 코어 API를 중계하고 브라우저를 띄운다. 계정에 등록된 키 쌍을 가진다.
- **구성원**: 계정에 등록된 기기와 릴레이를 함께 부르는 말. ID는 기기 `d_…`, 릴레이 `r_…`, 계정 `a_…`.
- **서버**: `pegboard-server`. 계정, 계정 기록 보관, 짝짓기 중개, 터널 중개를 한다. 사용자가 직접 띄운다(10절 사용자 결정).
- **계정 기록**: 계정의 구성원과 권한을 정하는 서명된 항목의 줄. 서버가 보관하지만 서버가 만들 수 없다(6.3).
- **짝짓기**: 새 구성원을 이미 있는 기기가 승인하는 절차. 짧은 코드로 하는 PAKE(비밀번호 인증 키 합의)다(6.4).
- **종단 간 채널**: 클라이언트 기기와 릴레이 사이의 Noise 세션. 서버는 암호문만 옮긴다(6.6).
- **상한**: 릴레이 머신의 `relay.toml`이 원격 세션에 거는 정책의 상한. 클라이언트가 무엇을 요청하든 이보다 넓어지지 않는다(6.7).
- **원격 세션**: 릴레이를 거쳐 만든 세션. 원격 머신의 `pegboardd`에 있다.

## 1. 의도

지금까지 Pegboard는 자기 머신의 브라우저만 다룬다. 4단계는 사무실 맥이나 집의 맥처럼 다른 머신의 Pegboard 브라우저에 로컬과 같은 명령으로 세션을 만들고 제어하게 한다. 원격 머신은 NAT 뒤에 있어도 되고, 사용자가 띄운 서버 하나가 둘을 잇는다.

이것은 지금까지 만든 것 중 가장 위험한 기능이다. 원격 머신의 브라우저에는 사람이 로그인해 둔 에이전트 프로필이 있고, 4단계가 끝나면 인터넷 어딘가의 서버를 거쳐 그 브라우저를 조종하는 길이 생긴다. 그래서 설계를 위협 모델에서 시작한다(4절). 핵심 판단은 하나다: **서버는 길을 잇기만 하고, 브라우저를 조종할 권한은 서버를 거치지 않는 키에서만 나온다.** 서버가 통째로 뚫려도 공격자가 얻는 것은 서비스 거부와 메타데이터뿐이어야 한다.

명령은 결정 4대로 코어 API 메시지 단위로 건넌다. 원격 머신에서도 정책, 격리, 녹화, 확인은 그 머신의 `pegboardd`가 집행하고, 릴레이는 그 앞에 원격 전용 상한과 허용목록을 하나 더 둔다.

## 2. 목표, 하지 않는 것, 실패 조건

**목표** (로드맵 4단계 "동작하는 것")
1. 원격 맥에서 `pegboard relay enroll`과 `pegboard relay install`을 하고, 클라이언트 기기에서 `pegboard approve <코드>`를 하면 그 머신이 `pegboard browser list`에 나타난다.
2. `pegboard session create --browser office-mac`으로 그 머신에 탭그룹이 생기고, 이후 명령은 `--session`(또는 `PEGBOARD_SESSION`)만으로 로컬과 똑같이 쓴다. MCP에서도 같다.
3. 원격 머신이 NAT 뒤에 있어도 된다. 원격 머신은 어떤 포트도 열지 않는다.
4. 서버를 직접 띄워 쓸 수 있다: 컨테이너 이미지와 문서.
5. 원격 세션의 녹화는 원격 머신에 남는다.
6. 서버 없이 쓰는 보조 길: `--browser ssh://user@host`.
7. 기기와 릴레이를 폐기할 수 있고, 폐기는 몇 초 안에 열린 연결까지 끊는다.

**하지 않는 것** (5단계 이후)
- 원격 녹화 열람, 원격 화면 보기, 원격 확인 승인, 원격 로그인 도움, 설정 동기화, 웹 관리 화면(5단계 2~6). 4단계는 그 자리를 비워 두되 형식은 받을 수 있게 만든다(6.13).
- 팀, 역할, 여러 사람의 계정 공유(7단계). 서버는 여러 계정을 담을 수 있지만 계정 사이에 공유는 없다.
- Linux와 Windows의 릴레이 서비스 설치(7단계). 릴레이 코드는 맥 전용 부분(키체인, LaunchAgent)만 나눠 둔다.
- 화면 없는 서버에서의 원격 실행(Q5, 7단계).
- 직접 연결(홀 펀칭, WebRTC). 모든 트래픽이 서버를 거친다(9절 결정).
- 공개 호스팅 서비스 운영. 여러 사람이 가입하는 서비스는 만들지 않는다(10절 사용자 결정). 9절 질문 4.
- Chromium 패치. 4단계에는 브라우저 쪽 변경이 없다(K21).

**실패 조건** (하나라도 생기면 4단계는 끝난 것이 아니다)
1. 서버(또는 서버와 클라이언트 사이 TLS를 깬 쪽)가 등록된 기기의 개인 키 없이 원격 브라우저에 코어 API 메시지 하나라도 보내거나, 종단 간 채널의 평문을 읽거나 바꾼다.
2. 다른 계정의 기기가 이 계정의 릴레이에 스트림을 연다. 다른 계정의 구성원, 기록, 상태를 읽는다.
3. 폐기된 기기나 릴레이가 폐기가 서버에 기록된 뒤 10초 넘게 스트림을 유지하거나 새로 연다.
4. 원격 세션이 릴레이 머신의 상한보다 넓은 정책으로 만들어진다. 원격에서 상한 밖의 프로필, 사설망, 로컬호스트, 클립보드, 업로드 폴더에 닿는다.
5. 원격에서 허용목록 밖의 코어 API 메서드(`session.info_any`, `session.close_any`, `confirm.*`, `recording.*`, `profile.create`, `profile.delete`, `profile.open`, `test.*` 등)가 원격 `pegboardd`에 닿는다.
6. 한 기기가 다른 기기가 만든 원격 세션을 보거나 조종한다.
7. 개인 키, 서버 토큰, 세션 토큰, 짝짓기 코드가 로그, 감사 기록, 오류 메시지, URL 쿼리, 저장소에 들어간다.
8. 원격 머신에서 릴레이가 TCP나 UDP로 듣는 포트를 연다. 릴레이에 관리자 권한이 필요하다.
9. 지금까지의 보장(프로필 격리, 프록시 기본 거부, 요청 가드, 확인 창 규칙, 시험 훅은 배포 빌드에 없음, 키체인 항목 이름)이 약해진다.
10. 짝짓기 코드를 한 번 틀리면 그 코드로 다시 시도할 수 있다. 서버가 짝짓기 코드를 알거나 오프라인으로 맞혀 볼 수 있다.

## 3. 지금 상황 (코드 조사)

- **CLI에 대상 브라우저가 없다.** `--browser`, `PEGBOARD_BROWSER`, `login`, `relay`는 아직 없다(`crates/pegboard-cli/src/main.rs`의 `Cmd`). 아키텍처 7절의 초안에만 있다.
- **코어 API 클라이언트는 하나다.** `pegboard_core::api::Client`는 유닉스 소켓 위의 블로킹 JSON-RPC 한 줄 프로토콜이고 메서드마다 시간 한도가 있다(`call_limit`: `command.exec`은 `timeoutMs` + 15초 + 확인 60초). CLI는 부를 때마다 새로 연결한다(`call`). 서버는 같은 uid의 상대만 받고(`peer_cred`), 요청 없이 10초 지난 연결을 닫는다(`ServeOptions::idle_timeout`).
- **MCP 서버는 `Core` 트레이트로 데몬을 부른다**(`crates/pegboard-cli/src/mcp/mod.rs`). `files_dir`로 세션 파일 디렉터리를 직접 읽어 스크린샷 그림(5 MiB까지, `MAX_IMAGE_BYTES`)을 결과에 넣는다. 원격 세션에는 이 길이 없다.
- **세션 핸들은 `<id>.<token>`이다**(`parse_handle`, `session_of`). ID는 `s_` + 8자, 토큰은 26자 소문자 base32(`new_token`, 128비트). 토큰은 `session.create` 결과에 한 번만 나온다.
- **세션 만들기 인자와 정책은 모르는 필드를 거부한다**(`SessionCreateParams`, `SessionPolicy`의 `deny_unknown_fields`). 클라이언트와 데몬의 판이 다르면 실패한다(11절 남는 위험). 세션에는 출처(누가 어디서 만들었나)를 담는 칸이 없다(`SessionInfo`).
- **브라우저 실행은 CLI 안에 있다**(`browser_start`, `start_app`, `start_daemon`). 포크는 `open -b app.pegboard.browser`로 앱을 열고 앱이 데몬을 띄운다. 릴레이가 같은 일을 하려면 이 코드를 코어로 옮겨야 한다.
- **`config.toml`은 모르는 표를 거부한다**(`settings.rs`, `recording::config`). 원격 설정은 따로 두는 편이 기존 검사를 건드리지 않는다(K17).
- **암호와 네트워크 의존성이 거의 없다.** 워크스페이스에는 `tokio-tungstenite`(TLS 기능 없음), `rand`, `subtle`, `data-encoding`이 있고 TLS, 서명, Noise, SQLite, HTTP 서버는 없다.
- **CI가 없다.** 시험은 개발 기기의 `cargo test --workspace`와 시험 기기의 `remote-test.sh` 묶음(`browser/rebase/suites`)으로 돈다.
- **화면 잠금 중 자동화는 된다** [확인: 1단계 M1, 실패 0]. 원격 머신이 잠겨 있어도 명령은 동작한다. 잠자기는 다르다(7절 위험 6).
- **키체인 창이 사람 없는 화면에서 요청을 막을 수 있다** [확인: spike-findings "3c 작업 12" 이전 기록]. 원격 머신에서 처음 브라우저를 띄울 때 아무도 답하지 않으면 첫 탐색이 멈춘다(7절 위험 3).

## 4. 위협 모델

### 4.1 지킬 것

| 자산 | 왜 중요한가 |
|---|---|
| A1. 원격 브라우저의 조종권 | 에이전트 프로필에 로그인된 계정으로 무엇이든 할 수 있다. 가장 큰 자산 |
| A2. 오가는 명령과 결과의 내용 | 스냅샷과 스크린샷에는 로그인된 페이지의 내용이, `fill`에는 입력값(5단계 로그인 도움에서는 비밀번호)이 들어간다 |
| A3. 구성원 개인 키 | 기기 키는 A1로 가는 열쇠, 릴레이 키는 A2를 가로챌 수 있는 열쇠 |
| A4. 계정 기록의 무결성 | 누가 구성원이고 누가 어느 릴레이를 쓸 수 있는지 |
| A5. 원격 머신 자체 | 릴레이는 사용자 권한으로 돈다. 릴레이를 통해 그 머신의 파일, 사설망, 로컬호스트 서비스에 닿으면 안 된다 |
| A6. 가용성 | 원격 제어가 멈추는 것. 위 다섯보다 덜 중요하다 |
| A7. 메타데이터 | 어느 기기가 언제 어느 릴레이를 썼는지, 이름, IP. 서버가 볼 수밖에 없는 것을 최소로 |

### 4.2 공격자

| # | 공격자 | 할 수 있는 것 |
|---|---|---|
| T1 | 서버를 장악한 자(VPS 업체, 서버 취약점, 관리자 실수) | 서버 프로세스와 SQLite를 마음대로. 모든 터널 바이트를 보고, 바꾸고, 지어내고, 막는다 |
| T2 | 네트워크 공격자 | TLS 밖의 바이트. 잘못 발급된 인증서나 사용자가 넣은 CA 실수로 TLS 가로채기 |
| T3 | 서버 토큰을 훔친 자 | 15분 동안 그 구성원으로서 서버 API를 부른다 |
| T4 | 클라이언트 기기를 장악한 자(에이전트가 셸을 쓰는 경우 포함) | 그 기기의 키와 CLI. 그 기기가 받은 권한 안의 모든 것 |
| T5 | 릴레이 머신을 훔치거나 장악한 자 | 그 머신의 브라우저(어차피 손에 있다)와 릴레이 키 |
| T6 | 같은 서버의 다른 계정 | 자기 계정의 정상 구성원으로서 서버 API |
| T7 | 아무나(인증 없음) | 서버의 인증 없는 끝점: 짝짓기 시작, 인증 시작, 상태 |
| T8 | 사람을 속이는 자 | 자기 짝짓기 코드를 사용자에게 승인하게 만든다 |
| T9 | 원격 머신의 다른 OS 사용자 | 같은 머신, 다른 uid |
| T10 | 조종당한 에이전트(페이지 내용의 프롬프트 주입) | MCP 도구로 할 수 있는 모든 것. 지금까지의 위협 그대로이고 원격이 더해진다 |

### 4.3 위협과 대응

| 위협 | 대응 | 남는 것 |
|---|---|---|
| **T1 서버가 원격 브라우저를 조종한다** | 릴레이는 종단 간 채널(Noise IK)로 상대 기기의 정적 키를 직접 확인하고, 그 키가 계정 기록에서 이 릴레이에 권한을 받았는지 본다(K2, K4). 서버가 보낸 "이 기기가 연다"는 말은 빠른 거절에만 쓰고 믿지 않는다 | 없음(키가 안전한 동안) |
| **T1 서버가 명령과 결과를 읽거나 바꾼다** | 종단 간 채널 안의 AEAD. 서버는 크기와 시각만 본다 | 메타데이터(A7) |
| **T1 서버가 가짜 구성원을 넣는다** | 계정 기록의 모든 항목은 기존 기기의 서명이 있어야 하고, 모든 기기와 릴레이가 뿌리 키부터 직접 검증한다(K3). 뿌리 키는 짝짓기로 기기에서 기기로 건너가고 서버를 거치지 않는다 | 첫 기기 만들기(부트스트랩)는 서버를 믿는다. 그 순간 서버가 이미 장악되어 있으면 계정 전체가 공격자의 것이 된다(11절) |
| **T1 서버가 폐기를 숨긴다** | 기록은 해시 사슬이라 중간을 빼거나 바꿀 수 없고, 앞부분을 되돌리면 각자 기억한 머리와 어긋나 경보가 난다. 클라이언트는 종단 간 채널을 열 때 자기가 아는 머리를 릴레이에 알린다(K3 끝) | 서버가 새 항목을 보여 주지 않는 것(꼬리 숨기기)은 막지 못한다. 훔친 기기 + 장악한 서버가 함께 있어야 한다(11절) |
| **T1 서버가 짝짓기를 가로챈다** | SPAKE2: 서버는 코드를 모르고 한 번 맞혀 볼 기회만 있다. 틀리면 짝짓기가 깨지고 양쪽에 보인다(K5) | 30비트 코드를 한 번에 맞힐 확률 2^-30 |
| **T2 TLS 가로채기** | 종단 간 채널이 T1과 같은 이유로 막는다. TLS는 토큰과 메타데이터를 지킨다 | 토큰 유출 → T3 |
| **T3 토큰 도둑** | 토큰은 15분짜리 불투명 값이고 서버에는 해시만 있다. 토큰으로는 종단 간 채널을 열 수 없고(기기 정적 키 필요), 기록에 항목을 더할 수 없다(서명 필요). 할 수 있는 것은 구성원 목록과 접속 상태 읽기, 짝짓기 채널 차지(서비스 거부) | 15분 동안의 메타데이터 |
| **T4 기기 장악** | 릴레이마다 기기마다 권한(`use`, `manage`)을 따로 준다(K4). 원격 세션은 릴레이 상한 안에서만(K9). 기기는 자기가 만든 원격 세션만 본다(K11). 폐기는 다른 기기 어디서든 한다 | 장악한 동안 그 기기가 받은 릴레이를 상한 안에서 조종한다. 새 기기를 승인할 수 있다(모든 기기는 승인할 수 있다: 다른 기기들에 알림이 뜬다, K16) |
| **T5 릴레이 도둑** | 릴레이 키는 OS 키체인에 있다. 폐기하면 서버가 연결을 끊고, 클라이언트는 기록에서 빠진 릴레이로 채널을 열지 않는다. 릴레이는 다른 릴레이나 기기에 스트림을 열 수 없다(서버가 릴레이에게 클라이언트 끝점을 주지 않는다) | 폐기 전까지 기기들이 보낸 명령 내용은 그 머신이 본다. 그 머신의 브라우저는 어차피 도둑의 손에 있다 |
| **T6 다른 계정** | 서버의 모든 질의는 토큰의 계정으로 묶는다(구성원, 기록, 상태, 짝짓기 채널, 스트림). 스트림 중개는 릴레이와 기기의 계정이 같을 때만. 그래도 뚫리면 종단 간 확인에서 막힌다(서로 다른 뿌리) | 없음 |
| **T7 인증 없는 자원 고갈** | IP별 속도 제한, 전체 동시 짝짓기 채널 상한, 메시지 크기와 수 상한, 짧은 수명 | 서비스 거부는 서버 앞단(프록시) 수준의 문제로 남긴다 |
| **T8 남의 코드를 승인하게 만들기** | 승인 화면은 상대가 스스로 밝힌 이름·종류·OS·판, 서버가 본 상대 IP, 지문을 보이고 y/N을 묻는다. 터미널이 아니면 승인하지 않는다. 새 구성원이 생기면 다른 모든 기기에 알림이 뜬다(K16) | 사람이 속으면 막을 수 없다 |
| **T9 다른 OS 사용자** | 릴레이와 데몬은 사용자 단위, 코어 API 소켓은 uid 검사, 키는 그 사용자의 키체인, 상태 파일은 0600/0700 | 없음(관리자는 예외) |
| **T10 조종당한 에이전트** | MCP 기본 모드는 `pegboard mcp --browser`로 사람이 허락한 브라우저만 고를 수 있다(기본 `local`, K13). 원격 세션은 릴레이 상한이 기본으로 더 좁다(로컬호스트·사설망·업로드·클립보드 거부, 기본 프로필만) | 허락한 원격 브라우저의 상한 안에서는 로컬과 같다 |
| **악의적 릴레이가 클라이언트를 공격한다** | 응답 크기 상한(16 MiB), 요청 ID 일치, 알림과 서버 쪽 메서드는 받지 않는다. MCP의 페이지 내용 표식은 클라이언트 쪽 MCP 서버가 붙인다(원격이 고를 수 없다) | 거짓 결과 |
| **재전송** | 서버 인증은 한 번 쓰는 난수(60초)에 서명. 종단 간 채널은 매번 새 임시 키(Noise)라 이전 스트림을 되풀이할 수 없고 스트림 안은 순번 논스다. 기록 항목은 순번과 이전 해시를 담는다. 짝짓기 채널은 한 번 쓰고 닫는다 | 없음 |
| **서명을 다른 서버나 용도로 옮겨 쓰기** | 모든 서명 앞에 용도 문자열(`pegboard-auth-v1`, `pegboard-log-v1`), 서버 인증 서명에는 서버의 공개 주소, 짝짓기 PAKE에는 서버 주소와 채널 번호를 넣는다 | 없음 |

### 4.4 신뢰 경계

```mermaid
flowchart LR
  subgraph Dev["클라이언트 기기 (신뢰: 그 사용자)"]
    CLI["pegboard CLI / MCP"]
    DK[("기기 키<br/>키체인")]
  end
  subgraph Srv["서버 (반쯤 신뢰: 가용성과 중개만)"]
    API["HTTP API<br/>인증·기록 보관"]
    Broker["터널 중개"]
    DB[("SQLite")]
  end
  subgraph Rem["원격 머신 (신뢰: 그 사용자)"]
    Relay["pegboard relay run<br/>허용목록·상한·감사"]
    RK[("릴레이 키<br/>키체인")]
    D["pegboardd<br/>정책·격리·녹화"]
    B["Pegboard 브라우저"]
  end
  CLI -- "TLS: 토큰, 기록 읽기·더하기" --> API
  CLI == "Noise IK (종단 간): 코어 API" ==> Relay
  CLI -. "TLS 웹소켓 (암호문만)" .-> Broker
  Relay -. "TLS 웹소켓, 바깥 방향 (암호문만)" .-> Broker
  Relay -- "코어 API (유닉스 소켓, uid 검사)" --> D --> B
```

서버는 굵은 선(종단 간 채널) 안을 보지 못한다. 서버가 하는 판단(같은 계정인가, 폐기되지 않았나)은 릴레이가 종단 간 채널에서 다시 한다. "권한 확인은 두 번"(아키텍처 9절)은 그대로이되, 두 번째 확인이 서버의 말이 아니라 키로 한다는 점이 다르다.

## 5. 결정 사항

| # | 결정 | 이유 | 버린 대안 |
|---|---|---|---|
| K1 | **종단 간 채널을 4단계에 넣는다** (Q8과 로드맵 7단계를 앞당김. 9절 질문 1) | 서버는 인터넷에 열린 유일한 구성요소이고 VPS 업체도 볼 수 있다. 종단 간 채널이 없으면 서버 장악 = 로그인된 원격 브라우저 조종(A1)이다. 서버가 본인 것이어도 서버의 공격면은 본인 노트북보다 넓다. 5단계의 원격 로그인 도움은 비밀번호가 터널을 건너므로 그때는 반드시 필요하고, 6단계 브라우저 동기화의 암호화 키 배포도 같은 기기 키와 계정 기록에 얹힌다. 지금 하면 키 배포를 한 번만 설계한다. 비용은 약 2일(작업 2~4의 일부) | *TLS만 (Q8 그대로)*: 서버 장악이 곧 원격 조종. 릴레이의 "로컬 허용목록"이 서버가 말한 신원을 믿는 것이라 서버 장악 앞에서 아무 일도 하지 않는다. *인증만 종단 간(스트림 열기 서명)*: 서버가 열린 스트림 중간에 명령을 끼워 넣을 수 있다. 메시지마다 무결성이 필요하면 그것이 곧 AEAD다 |
| K2 | **종단 간 채널은 Noise `IK_25519_ChaChaPoly_BLAKE2s`, 구현은 `snow`** | 클라이언트는 릴레이의 정적 키를 계정 기록에서 미리 안다(IK의 전제). 1왕복, 기기 신원을 숨긴 채 보낸다. 검증된 프레임워크와 성숙한 Rust 구현. 직접 만든 AEAD 프로토콜보다 실수 여지가 적다 | *TLS 상호 인증서를 종단 간에*: 인증서 발급과 이름 검증이 짐이다. *XX*: 1.5왕복, 서로 모를 때의 패턴. *직접 X25519 + AEAD*: 재협상, 논스, 키 분리를 직접 해야 한다 |
| K3 | **계정 기록: 서명된 해시 사슬. 모든 구성원이 뿌리 키부터 직접 검증한다** | 서버를 믿지 않고 "누가 구성원이고 누가 무엇을 쓸 수 있나"를 정할 방법이 필요하다(K1의 전제). 항목 수가 수십 개라 매번 처음부터 검증해도 싸다. 5단계 설정 동기화("서버 정책은 조이기만")와 6단계 동기화 키 배포가 같은 기록을 쓴다 | *서버가 구성원 목록을 말한다*: K1을 무의미하게 만든다. *릴레이마다 따로 허용 키 목록을 손으로*: 기기를 하나 더할 때마다 모든 원격 머신에 가야 한다. *투명성 로그·가십 프로토콜*: 혼자 개발하는 규모를 넘는다 |
| K4 | **권한은 릴레이마다 기기마다: `use`(코어 채널), `manage`(권한 주고 빼기, 브라우저 끄기)**. 릴레이를 승인한 기기가 처음 `manage`를 받는다. 5단계 수준(`confirm`, `recording.read`, `screen.view`, `credential.provide`)은 이름만 예약한다 | 최소 권한. 에이전트용 기기는 `use`만 받는다. 아키텍처 10절 팀 초안의 "보기/사용/관리"와 같은 결이다 | *계정 전체 권한*: 에이전트가 도는 기기 하나가 장악되면 모든 원격 머신이 열린다 |
| K5 | **짝짓기는 SPAKE2(`spake2` 크레이트, Ed25519 군) + Noise `NNpsk0`**. 코드는 `NNNN-XXXXXX`(서버가 준 4자리 채널 번호 + 새 구성원이 만든 6자 base32, 30비트). 채널은 한 번 쓰고 10분 뒤 사라진다 | PAKE는 낮은 엔트로피 코드로도 서버가 오프라인으로 맞혀 볼 수 없다(한 번에 한 번). 짝짓기 뒤의 메시지(뿌리 키, 공개 키 교환)를 Noise로 감싸면 AEAD를 직접 짜지 않는다. 사람은 코드를 한 번 옮겨 적기만 하면 된다(지문 비교 없음) | *코드를 Noise PSK로 직접*: 서버가 첫 메시지를 보고 2^30을 오프라인으로 맞혀 본다. *지문 비교(SAS)만*: 양쪽에서 두 번 비교해야 하고 사람이 대충 본다. *서버가 코드를 발급하고 확인*: 서버를 믿는 것 |
| K6 | **첫 기기는 서버 관리자가 만든 부트스트랩 코드로 계정의 뿌리가 된다**. 그 뒤 모든 구성원은 기존 기기가 짝짓기로 승인한다. 사람용 비밀번호와 웹 로그인은 4단계에 없다 | 비밀번호, 웹 세션, CSRF, 비밀번호 재설정이라는 공격면이 통째로 없다. 서버 셸에 닿는 관리자가 신뢰의 시작점인 것은 자체 호스팅에서 자연스럽다. 웹 관리 화면은 5단계 5에서 같은 기기 키로 로그인하게 만든다 | *비밀번호 + TOTP*: 4단계에 쓸 곳은 기기 승인뿐인데 그 일은 기존 기기가 더 안전하게 한다. *패스키(WebAuthn)*: 웹 화면이 생기는 5단계에서 다시 본다 |
| K7 | **서버 인증은 구성원 Ed25519 키로 난수에 서명 → 15분짜리 불투명 토큰.** 갱신 토큰 없음(다시 서명). 서버는 토큰의 SHA-256만 저장 | 재사용 가능한 긴 비밀이 디스크와 서버에 없다. 토큰을 훔쳐도 할 수 있는 일이 적다(4.3 T3) | *오래가는 API 키*: 유출이 곧 장기 접근. *요청마다 서명*: 웹소켓과 HTTP 모두에 서명 형식을 맞추는 비용 |
| K8 | **구성원 키는 둘: Ed25519(서명: 서버 인증, 계정 기록)와 X25519(Noise 정적 키)**. 둘의 시드 64바이트를 macOS 키체인 항목 하나에 둔다(기기 "Pegboard Device Key", 릴레이 "Pegboard Relay Key", 계정 이름은 서버 주소). 개발·시험 빌드만 시험 훅으로 파일 저장소를 쓴다 | 한 키를 두 용도로 바꿔 쓰는 변환은 피한다. 키체인 항목 하나라 접근 확인도 한 번. 시험 훅 규칙은 3c 그대로(배포 빌드는 무시) | *Ed25519 하나에서 X25519로 변환*: 동작하지만 용도 분리가 흐려진다. *파일 0600*: 같은 사용자의 다른 프로세스가 읽는다. 키체인은 적어도 다른 앱에 묻는다 |
| K9 | **원격 세션의 정책 상한은 릴레이 머신의 `relay.toml`이 정한다.** 기본: 기본 에이전트 프로필만, 로컬호스트 거부(`no_localhost` 강제), 사설망 요청 거부, 업로드 거부, 클립보드 허용 거부, `--allow state`·`--allow upload`(묻지 않고 허용) 거부, 원격 세션 8개. 상한을 넘는 요청은 조용히 좁히지 않고 `policy_denied`로 거절한다 | 원격 머신의 로컬 서비스와 사설망, 파일은 원격에서 가장 쉽게 노리는 곳이다(A5). 로컬과 달리 확인 창에 답할 사람이 없을 때가 많다. 조용히 좁히면 에이전트가 왜 안 되는지 모른다 | *클라이언트 정책을 그대로*: 원격 머신의 LAN이 클라이언트 쪽 에이전트에게 열린다. *서버가 상한을 내려준다*: 서버를 믿는 것(5단계 동기화는 "조이기만"으로 이 위에 얹는다) |
| K10 | **릴레이는 메서드 허용목록으로만 중계한다**: `browser.status`, `browser.start`(릴레이가 직접), `browser.stop`(`manage`), `profile.list`, `session.create`, `session.list`, `session.info`, `session.close`, `command.exec`, `files.list`, `files.get`. 그 밖은 `unknown_method`와 똑같이 답한다 | 2a의 "모르는 것은 거부" 원칙. 운영자 메서드, 확인, 녹화, 프로필 바꾸기는 원격에서 쓸 이유가 4단계에 없다 | *데몬에 다 넘기고 데몬이 판단*: 데몬에는 호출자 구분이 없다(아키텍처 11절) |
| K11 | **원격 세션에 출처를 단다**: `SessionCreateParams.origin`은 릴레이만 채운다(클라이언트가 보낸 것은 거부). 출처 = `{via: relay|ssh, device, deviceName}`. 릴레이는 `session.list`를 그 기기의 세션으로 거르고, 세션 메서드마다 출처 기기와 스트림 기기가 같은지 본다. 원격 세션의 탭그룹 이름 앞에 "[원격] "을 붙인다 | 한 기기는 자기 원격 세션만 본다(실패 조건 6). 세션 토큰이 다른 기기로 새도 쓸 수 없다. 원격 머신 앞의 사람은 어느 탭그룹이 원격인지 안다. 동작 기록과 녹화에 누가 했는지 남는다 | *릴레이가 세션→기기 표를 메모리에*: 릴레이가 다시 뜨면 잃는다 |
| K12 | **세션 핸들에 브라우저를 넣는다**: 원격은 `<id>.<token>@<브라우저>`(`@r_…` 또는 `@ssh-<8자>`). 로컬은 지금 그대로 | `PEGBOARD_SESSION` 하나로 어디로 보낼지가 정해진다. 클라이언트에 세션 표를 둘 필요가 없고 다른 터미널, 다른 MCP 서버에 넘겨도 된다. 릴레이 ID는 이름이 바뀌어도 그대로다 | *클라이언트의 세션→브라우저 표*: 로드맵 문구("대응 기억")에 가깝지만 파일이 어긋나고 넘겨받은 핸들이 안 풀린다 |
| K13 | **MCP는 `pegboard mcp --browser local,office-mac`으로 사람이 허락한 브라우저만 쓴다.** 기본 `local`. 두 모드 모두 같다 | 조종당한 에이전트가 사람이 모르는 원격 머신으로 가지 못한다(T10). 정책을 서버 옵션으로 고정하는 2a 원칙과 같다 | *모든 릴레이 허용*: 원격 머신이 늘수록 에이전트의 손이 넓어진다 |
| K14 | **서버: `pegboard-server` 단일 바이너리. axum, rustls, rusqlite(bundled), 메모리 속도 제한.** TLS는 인증서 파일로 직접 하거나, `--plain-http`를 명시해 앞단 프록시(Caddy)에 맡긴다. 공개 주소(`--public-url`)는 https여야 한다 | 결정 5와 10절 사용자 결정(단일 바이너리, SQLite). 종단 간 채널 덕에 서버와 프록시 사이의 평문 구간은 메타데이터만 드러낸다. 인증서 자동 발급(ACME)은 Caddy가 잘한다 | *sqlx·Postgres*: 혼자 띄우는 서버에 무겁다. *ACME 내장*: 코드와 상태가 는다 |
| K15 | **연결은 릴레이의 바깥 방향 웹소켓 하나와 클라이언트의 스트림마다 웹소켓 하나**. 서버는 스트림 ID로 둘을 잇는다. 핑 20초, 60초 무응답이면 끊고, 릴레이는 1초부터 60초까지 지터를 넣은 지수 백오프로 다시 붙는다 | NAT와 대부분의 방화벽을 지난다(9절 결정 그대로). 클라이언트 쪽 다중화가 없어 단순하다. 프록시의 유휴 끊기(흔히 60~100초)보다 핑이 짧다 | *클라이언트도 하나의 연결에 다중화*: 4단계 요청-응답에는 이득이 작다. 5단계 화면 스트림에서 다시 본다 |
| K16 | **계정 기록이 바뀌면 모든 기기가 다음 명령 때 한 번 알린다**("새 기기 laptop-2가 계정에 들어왔다, 승인: laptop") | 훔친 기기로 새 기기를 더하는 공격(T4, T8)을 사람이 알아챌 기회 | *알림 없음*: 조용한 계정 탈취 |
| K17 | **원격 설정과 상태는 새 파일에**: 클라이언트 `remote.json`(서버 주소, CA, 내 ID, 뿌리 키, 기록 머리, ssh 별칭), 릴레이 `relay.json`(같은 꼴)과 사람이 고치는 `relay.toml`(상한, 허용목록 덧붙임), 감사 `relay-audit.jsonl`. 모두 pegboard 홈 안, 0600 | `config.toml`의 모르는 표 거부(3절)를 건드리지 않는다. 기계가 쓰는 것과 사람이 쓰는 것을 나눈다 | *`config.toml`에 `[remote]`*: 두 검사기를 함께 고쳐야 하고 기계가 사람 파일을 다시 쓴다 |
| K18 | **릴레이는 요청마다 로컬 데몬에 새로 연결한다** | 데몬은 10초 유휴 연결을 닫는다. 유닉스 소켓 연결은 싸다. `command.exec`이 길어도 다른 스트림을 막지 않는다 | *스트림마다 연결 하나 유지*: 유휴 끊김 처리를 따로 해야 한다 |
| K19 | **`pegboard relay install`은 `~/Library/LaunchAgents/app.pegboard.relay.plist`**: `LimitLoadToSessionType=Aqua`, `RunAtLoad`, `KeepAlive={SuccessfulExit=false}`, 실행 파일은 앱 안의 `pegboard`(심볼릭 링크를 푼 경로), 로그는 pegboard 홈의 `relay.log`. 앱이 업데이트되어 실행 파일이 바뀌면 릴레이는 1을 내고 끝나 launchd가 새 판으로 다시 띄운다. 폐기되면 0으로 끝나 다시 뜨지 않는다 | 사용자 단위, 관리자 권한 없음(9절 결정). 브라우저는 로그인한 사용자의 화면 세션에 떠야 하므로 Aqua 세션 한정 | *LaunchDaemon*: 관리자 권한, 화면 세션 밖. *로그인 항목(SMAppService)*: 앱 번들 안의 plist와 서명 요구가 늘고 CLI에서 다루기 어렵다 |
| K20 | **SSH 보조 전송은 `ssh <대상> <원격 pegboard> relay stdio`**: 원격 `pegboard`가 표준 입출력을 로컬 데몬에 잇되, 릴레이와 같은 허용목록·상한·출처를 건다(`via: ssh`). 원격 실행 파일 기본값은 앱 안의 절대 경로 | ssh가 인증과 암호화를 한다. 같은 걸러냄을 거쳐야 MCP와 CLI의 동작이 릴레이와 같다. 비대화형 ssh의 `PATH`에 `/usr/local/bin`이 없을 수 있다 [미확인] | *원격 데몬 소켓을 ssh로 포워딩*: 걸러냄이 없고 소켓 경로가 원격 홈에 묶인다 |
| K21 | **4단계는 Chromium을 바꾸지 않는다** | 패치 예산과 리베이스 비용을 늘리지 않는다. 원격 표시는 탭그룹 이름(K11)으로 충분하다 | *원격 세션 표시 패치*: 5단계 원격 화면과 함께 본다 |
| K22 | **명령줄의 승인은 하나: `pegboard approve <코드>`**. 짝짓기 상대가 기기인지 릴레이인지는 짝짓기 안에서 밝혀진다. 터미널(TTY)에서만 묻고 `--yes`는 없다 | 사람이 기억할 명령이 하나. 자동 승인 플래그가 없으면 셸을 쓰는 에이전트가 스스로 승인하기 조금 더 번거롭다(막지는 못한다: 11절) | *`device approve`와 `relay approve` 둘*: 아키텍처 9절 초안. 차이가 없다 |
| K23 | **새 크레이트 셋**: `pegboard-tunnel`(신원, 키, 계정 기록, 짝짓기, Noise 채널, 프레임. 입출력 없음), `pegboard-remote`(클라이언트 전송, 릴레이 실행, 키 저장소, LaunchAgent), `pegboard-server`(바이너리) | 서버와 클라이언트·릴레이가 같은 검증 코드를 쓴다. 입출력이 없는 쪽은 빠른 단위 시험과 변형 확인이 쉽다. `pegboard-cli`의 `main.rs`(2,078줄)를 더 키우지 않는다 | *`pegboard-cli` 안 모듈*: 서버가 CLI 크레이트에 의존하게 된다 |
| K24 | **사용자 답(2026-12-04, 9절)**: 종단 간 채널은 4단계에(K1 그대로). 서버는 사용자의 Ubuntu 머신에서 컨테이너로. 도메인은 사용자 도메인의 하위 이름이고 저장소에는 적지 않는다(배포 값은 git이 무시하는 `.env`, 문서·시험은 `example.invalid`). 공개 서버 운영 없음, 이미지 게시 없음 | 사용자 결정 | VPS, 개발 기기만, 사설 CA |
| K25 | **사용자 답(2026-12-06)**: 지금은 Ubuntu 머신에 배포하지 않는다. 지원하는 길은 하나: 서버 머신에서 저장소를 `git clone`, `.env.example`을 `.env`로 복사해 값을 넣고 `docker compose up -d --build`. compose가 그 머신에서 이미지를 빌드한다(amd64·arm64, 미리 만든 이미지 없음). Caddy는 compose 프로필(`caddy`), 없으면 서버가 루프백 포트로 그 머신의 기존 프록시를 받는다. 이 길은 개발 기기에서 새 클론으로 끝까지 시험한다(`scripts/compose-e2e.sh`) | 사용자 결정. 서버 머신에 필요한 것이 git과 Docker뿐이고, 배포 값이 한 파일에 모인다 | 개발 기기에서 이미지를 빌드해 옮기기(qemu amd64 빌드가 깨진다), 이미지 게시(K24) |

### 접근 방식

세 가지를 견주었다.

- **A. 서버 신뢰(TLS만) + 서버가 말한 신원으로 릴레이 허용목록** (Q8 그대로). 가장 싸다(작업 약 15일). 서버 장악이 곧 원격 조종이고, 5단계 로그인 도움 전에 결국 B를 해야 한다. 그때는 이미 배포된 릴레이와 기기의 신뢰 모델을 바꾸는 이전 작업까지 붙는다.
- **B. 종단 간 채널 + 서명된 계정 기록 + PAKE 짝짓기** (이 문서). 약 20일. 서버는 길만 잇는다. 5, 6단계가 같은 키와 기록에 얹힌다.
- **C. 서버 없이 SSH(또는 Tailscale 같은 VPN)만**. 가장 싸고 서버 위험이 없다. 그러나 NAT 뒤 머신에 닿으려면 사용자가 VPN을 따로 꾸려야 하고, 상태 표시, 폐기, 권한 모델이 없다. 로드맵이 바라는 것이 아니다. 보조 길로 남긴다(K20).

B를 고른다. A와의 차이(약 5일)는 작업 2~4에 몰려 있고, 그 셋은 입출력 없는 코드라 시험하기 좋다.

## 6. 설계

### 6.1 구성

```
crates/pegboard-tunnel   (lib, 입출력 없음)
  id.rs        MemberId(d_/r_), AccountId(a_), 지문
  keys.rs      MemberKeys{ed25519, x25519}, 공개 키 꼴, 직렬화
  log.rs       계정 기록 항목, 서명, 검증, 상태(구성원·권한), 머리 비교
  pair.rs      SPAKE2 + NNpsk0 상태 기계, 코드 꼴, 주고받는 메시지
  channel.rs   Noise IK 상태 기계, 레코드(조각내기, 16 MiB 상한), 열기·답 payload
  frame.rs     서버↔릴레이, 서버↔클라이언트 웹소켓 프레임
crates/pegboard-remote   (lib)
  keystore.rs  KeyStore 트레이트, macOS 키체인, 시험용 파일 저장소
  server_api.rs  HTTPS 클라이언트(토큰, 기록, 상태, 짝짓기 웹소켓)
  client.rs    원격 코어 API 전송(Noise 위의 JSON-RPC), remote.json
  relay/       run(연결 유지, 스트림, 걸러냄, 상한, 출처, 감사), enroll, install(LaunchAgent), stdio
crates/pegboard-server   (bin pegboard-server)
  store.rs  http.rs  auth.rs  pair.rs  tunnel.rs  limits.rs  audit.rs  admin.rs  tls.rs
crates/pegboard-core     세션 출처, files.get, 브라우저 실행(launcher.rs, CLI에서 옮김)
crates/pegboard-cli      명령(login, logout, whoami, approve, device, relay, browser list, --browser), MCP 라우팅
compose.yaml, .env.example  지원하는 배포(K25)
server/                  Dockerfile, Caddyfile
scripts/compose-e2e.sh   새 클론에서 compose로 띄우고 CLI로 끝까지 시험
docs/self-hosting.md
```

의존성(판은 작업 1에서 고정한다 [미확인: 그때의 최신 판과 감사 상태]): `snow`, `spake2`, `ed25519-dalek`, `x25519-dalek`, `sha2`, `hkdf`, `axum`, `tokio-rustls`/`rustls`, `rustls-pemfile`, `webpki-roots`, `rusqlite`(`bundled`, `backup`), `security-framework`(맥), `tokio-tungstenite`(rustls 기능), 시험에 `rcgen`, `proptest`. 모두 MIT 또는 Apache-2.0이어야 하고 `THIRD_PARTY.md`에 적는다.

### 6.2 신원과 키

- 구성원 ID = 접두사 + Ed25519 공개 키 SHA-256의 앞 80비트를 소문자 base32 16자(`d_k3j9…`, `r_…`). 계정 ID는 뿌리 항목 해시에서 같은 방식(`a_…`).
- 지문(사람에게 보이는 것) = 두 공개 키를 이은 것의 SHA-256 앞 100비트를 대문자 base32 20자, 4자씩 끊음(`K7QM-2XPA-…`).
- 키 저장소(`KeyStore`): `load(kind, server) -> Option<MemberKeys>`, `create(kind, server)`, `delete(kind, server)`. 맥은 `security-framework`의 일반 암호 항목(서비스 이름은 K8, 계정 = 서버 공개 주소, 값 = 시드 64바이트). 만든 앱(서명)만 묻지 않고 읽는다 [미확인: LaunchAgent로 뜬 릴레이, 업데이트 뒤 같은 Developer ID의 새 판에서 묻지 않는지. 7절 위험 2]. 시험 훅 `PEGBOARD_TEST_KEYSTORE_DIR`(개발·시험 빌드만, 3c의 `testenv` 규칙)이 있으면 그 디렉터리의 0600 파일.
- 한 머신이 기기이자 릴레이일 수 있다. 두 키는 따로다.

### 6.3 계정 기록

**항목** (서명하는 바이트 그대로 보관한다. 정규화하지 않는다)

```json
{"v":1,"account":"a_…","seq":7,"prev":"<앞 항목 바이트의 SHA-256, base64url>",
 "ts":"2026-12-04T09:00:00Z","by":"d_…","op":"relay.add",
 "member":{"id":"r_…","kind":"relay","name":"office-mac","os":"macos-arm64",
           "ed25519":"<base64url>","x25519":"<base64url>"}}
```

보관 꼴: `{"entry":"<항목 바이트 base64url>","sig":"<Ed25519 서명>"}`. 서명 대상은 `"pegboard-log-v1\0" || 항목 바이트`.

| `op` | 내용 | 누가 서명할 수 있나 |
|---|---|---|
| `root` | `seq` 0, 첫 기기 자신(`member`) | 그 기기 자신 |
| `device.add` | 새 기기 | 살아 있는 기기 누구나 |
| `relay.add` | 새 릴레이. 서명한 기기에게 그 릴레이의 `use`, `manage`를 함께 준다 | 살아 있는 기기 누구나 |
| `grant` | `{relay, device, levels}` 더하기 | 그 릴레이에 `manage`가 있는 기기 |
| `ungrant` | `{relay, device, levels}` 빼기 | 그 릴레이에 `manage`가 있는 기기, 또는 그 기기 자신 |
| `remove` | `{id, reason}` 구성원 빼기(기기, 릴레이, 자기 자신) | 살아 있는 기기 누구나(빼기는 언제나 조이는 쪽이다) |
| `rename` | `{id, name}` | 살아 있는 기기 누구나 |

규칙: 릴레이는 아무것도 서명하지 못한다. 빠진 구성원은 다시 들어오지 못한다(새 키로 새로 짝짓는다). 이름은 1~40자, 제어 문자 없음, 계정 안에서 겹치지 않음. 항목 4 KiB, 기록 1만 항목까지. `levels`는 알려진 값만(`use`, `manage`, 그리고 6.13의 예약 값은 4단계에서 거부).

**검증** (`log::replay(root_key, entries) -> State | Error`): 0번이 `root`이고 그 서명 키가 고정한 뿌리 키인지, 순번이 1씩 늘고 `prev`가 앞 항목 해시인지, 서명자가 그 시점에 권한이 있는지, 모든 꼴이 맞는지 처음부터 끝까지 본다. 결과 `State`는 구성원(이름, 종류, 키, 살아 있나), 권한(릴레이×기기→수준), 머리(`seq`, 해시).

**누가 무엇을 기억하나**: 기기와 릴레이는 `remote.json`/`relay.json`에 뿌리 공개 키와 마지막으로 검증한 머리를 둔다. 서버에서 새 기록을 받으면 (1) 앞부분이 기억한 머리와 같은지(같은 `seq`의 해시가 다르면 `log_fork` 경보: 서버가 기록을 갈랐다), (2) 처음부터 다시 검증한다. 머리가 줄어들면(서버가 되돌림) 거부한다.

**머리 맞대기**: 클라이언트는 종단 간 채널을 열 때 자기 머리를 첫 메시지에 싣는다. 릴레이는 자기 머리와 비교해 클라이언트 것이 더 새것이면 서버에서 기록을 다시 받는다. 릴레이의 정본 기록은 언제나 서버가 준 것을 릴레이가 검증한 것뿐이다. 서버가 그 머리를 내주지 못하면(`log_withheld`) 이 릴레이에 `use`가 있는 기기만 *주장*(claim)을 남긴다(`relay.stale`, 기기마다 가장 높은 것 하나, 낮은 주장은 아무것도 바꾸지 않음, `relay-claims.json`에 릴레이 ID와 계정에 묶여 저장되어 재시작해도 남음. 사슬은 저장하지 않아 재시작 뒤에는 기기가 다시 가져올 때까지 기다림. 64개가 차면 기억하지 못한 주장 대신 닫힌 쪽으로 실패. 릴레이가 제거되면 함께 지움). 주장이 기다리는 동안 릴레이는 연결을 유지한 채 아무것도 처리하지 않는다(닫힌 쪽으로 실패: 처리 중이던 스트림을 닫고 `fail_closed`를 감사). 주장한 스트림에서만 기기가 모자란 항목을 종단 간 채널 안으로 가져올 수 있다(`relay.log`, 호출당 1000개, 주장당 10000개). 릴레이는 그 항목을 정본 상태에서 검증하되 정본으로 삼지 않고 옆에 둔다. 그 항목은 접근을 줄이기만 한다: 기기의 수준은 정본의 수준과 가져온 모든 사슬의 수준의 교집합이다. 새 구성원이나 새 수준은 생기지 않는다(K16 알림 우회 없음). 사슬이 주장한 머리(같은 해시)에 닿으면(`log.brought`) 릴레이는 다시 처리한다. 주장이 끝나는 때는 정본이 같은 해시로 그 머리를 가질 때, 또는 정본에서 주장한 기기가 `use`를 잃을 때다(`relay.fresh`). 순번만 같은 것으로는 끝나지 않는다. 주장할 자격과 그 스트림은 정본의 수준으로만 판단한다(가져온 사슬이 정직한 기기를 막지 못하게). 정본 밖에서 다른 사슬과 어긋나는 머리는 `log_fork`로 거절하지 않고 새 주장이 된다. 사슬이 정본이나 다른 사슬과 어긋나면 `claim.disputed`가 되어, 주장한 기기가 `use`를 잃을 때까지 닫힌 쪽으로 실패한다(연결은 유지). 서버의 `member_removed` 답은 그 구성원이 아는 머리(`known`) 뒤부터 제거 항목까지만 싣고, 릴레이는 그것을 정본 상태에 이어 검증해 자기가 제거되었을 때만 키를 지운다. 감사의 `stream.open`은 첫 레코드가 복호화된 뒤에 쓴다. 릴레이는 60초마다 기록을 다시 받고, 서버가 조용한 시간은 마지막 메시지부터 따로 잰다. 같은 순번에 해시가 다르면 양쪽 모두 `log_fork`. 둘이 서로 다른 서버 주소를 쓰는 일은 없다(같은 계정은 서버 하나).

**서버의 역할**: 항목을 받으면 같은 `replay`로 검증하고 `seq`가 지금 머리 + 1일 때만 붙인다(아니면 409, 클라이언트가 다시 받아 다시 서명). 서버는 검증 결과로 토큰 발급 대상(살아 있는 구성원)을 정한다. 서버가 검증을 빼먹어도 구성원들이 다시 검증하므로 서버의 검증은 편의(나쁜 항목을 일찍 거절)다.

### 6.4 짝짓기와 부트스트랩

**부트스트랩** (계정의 첫 기기)
1. 서버 관리자: `pegboard-server account add <이름>` → 계정을 만들고 부트스트랩 코드(128비트, base32 26자, 24시간, 한 번)를 한 번 보인다. 서버에는 해시만.
2. 첫 기기: `pegboard login --server https://pegboard.example.invalid --bootstrap <코드> [--name laptop]` → 키를 만들고 `root` 항목에 서명해 `POST /v1/bootstrap`. 서버는 코드가 맞고 그 계정에 기록이 없을 때만 받는다. 기기는 자기 키를 뿌리로 고정한다.

**짝짓기** (그 뒤의 모든 구성원)

```mermaid
sequenceDiagram
  participant N as 새 구성원 (기기 또는 릴레이)
  participant S as 서버
  participant A as 승인하는 기기
  N->>S: POST /v1/pair (인증 없음) → 채널 4821
  N->>N: 비밀 K7QM2X를 만든다. 화면에 "4821-K7QM2X"
  N->>S: WSS /v1/pair/4821?role=newcomer
  Note over A: 사람이 코드를 옮겨 적는다: pegboard approve 4821-K7QM2X
  A->>S: WSS /v1/pair/4821?role=approver (토큰)
  S->>S: 채널을 A의 계정에 묶는다. 다른 승인자는 더 받지 않는다
  N->>A: SPAKE2 메시지 (S 경유)
  A->>N: SPAKE2 메시지 (S 경유)
  Note over N,A: 키 = SPAKE2(비밀, 신원 = 서버 주소 + 채널 + 역할)
  N->>A: Noise NNpsk0 (psk = HKDF(키)) 1
  A->>N: Noise NNpsk0 2 — psk가 다르면 여기서 깨진다
  N->>A: hello {kind, name, os, version, ed25519, x25519}
  A->>A: 사람에게 보이고 y/N (이름, 종류, OS, 판, 지문, 서버가 본 상대 IP)
  A->>S: POST /v1/log (device.add 또는 relay.add, A의 서명)
  A->>N: welcome {account, root, head(seq, hash), approver}
  N->>S: 토큰 받기(자기 키 서명), GET /v1/log
  N->>N: 뿌리부터 검증, head까지 같고 자기가 들어 있는지 확인
```

- 코드 꼴: 채널 4자리 숫자(서버가 고른다, 열린 채널 사이에서 겹치지 않게) + `-` + 6자 base32(새 구성원이 OS 난수로). 사람이 칠 때 대소문자, `0/O`, `1/I/L`을 바로잡는다.
- 서버는 채널 하나에 메시지 8개, 각 64 KiB, 10분, 승인자 한 번만 받는다. SPAKE2나 Noise가 실패하면 양쪽이 `pair_failed`("코드가 틀렸거나 누군가 끼어들었다")를 보이고 채널은 닫히며 같은 코드로 다시 할 수 없다. 사람은 새 코드를 받는다.
- 채널은 인증 없이 열리므로 IP당 시간당 10개, 서버 전체 동시 100개.
- 승인하는 기기는 새 구성원에 대해 짝짓기로 받은 공개 키만 쓴다. 서버가 다른 키를 넣을 자리가 없다.
- 새 기기를 승인할 때 묻는 줄 뒤에, 승인자가 `manage`를 가진 릴레이 목록을 보이고 "이 기기에 `use`를 줄까"를 릴레이마다 묻는다(기본 아니오). 주면 `grant` 항목을 함께 더한다.

### 6.5 서버

**HTTP API** (모두 JSON, 토큰은 `Authorization: Bearer`. URL 쿼리에 비밀을 넣지 않는다)

```
GET  /v1/health                       인증 없음. {"ok":true,"version":…}
POST /v1/auth/challenge               {member} → {nonce, expiresIn:60}
POST /v1/auth/token                   {member, nonce, sig} → {token, expiresIn:900}
POST /v1/bootstrap                    {code, entry, sig} → {account}
GET  /v1/log?after=<seq>              → {entries:[…], head:{seq,hash}}
POST /v1/log                          {entry, sig} → {seq}   (409: 머리가 아님)
GET  /v1/presence                     → [{relay, online, lastSeen, version, os}]
POST /v1/pair                         인증 없음 → {channel, expiresIn}
WSS  /v1/pair/{channel}?role=newcomer|approver
WSS  /v1/tunnel/relay                 릴레이 토큰
WSS  /v1/tunnel/client?relay=r_…      기기 토큰
```

아키텍처 10절 초안과의 차이: 기기 승인(`/v1/auth/device/*`)과 릴레이 등록(`/v1/relays/enroll*`)이 짝짓기 하나로 합쳐졌고, 별명·폐기·권한(`PATCH`, `DELETE /v1/relays/{id}`)은 기록 항목(`rename`, `remove`, `grant`)이 됐다. 설정(`/v1/config`)과 동기화는 5, 6단계.

- 서버 인증 서명 대상: `"pegboard-auth-v1\0" || 공개 주소 || "\0" || 구성원 ID || "\0" || 난수`. 난수는 32바이트, 60초, 한 번.
- 웹소켓은 하위 프로토콜 `pegboard.v1`을 요구한다(브라우저 페이지가 여는 웹소켓과 섞이지 않게).
- **SQLite 표**: `accounts(id, name, created_at, bootstrap_hash, bootstrap_expires)`, `log(account_id, seq, hash, entry, sig)`, `members(account_id, id, kind, ed25519, removed_seq)`(기록에서 다시 만들 수 있는 캐시), `tokens(hash, account_id, member_id, expires_at)`, `presence(relay_id, account_id, last_seen, version, os)`, `audit(ts, account_id, member_id, ip, event, detail)`. WAL, `user_version`으로 판 올리기. 쓰기는 한 연결.
- **감사**: `auth.ok/fail`, `bootstrap`, `log.append/reject`, `pair.open/claim/fail/done`, `tunnel.relay.connect/close`, `stream.open/refuse/close`(바이트 수와 시간), `member.kicked`. 내용(payload)은 볼 수 없으므로 없다. 90일 지나면 지운다. `pegboard-server audit [--account] [--since]`.
- **속도 제한** (메모리, IP별 토큰 통): 짝짓기 시작 10/시간, 인증 시작 60/분, 인증 실패 20번이면 15분 막음, 기록 더하기 계정당 30/시간. `X-Forwarded-For`는 `--trust-proxy`일 때만 믿는다.
- **폐기의 즉시성**: `remove` 항목이 붙으면 그 구성원의 토큰을 지우고, 그 구성원의 웹소켓과 그 구성원이 낀 스트림을 닫고, 계정의 연결된 릴레이에 `log.updated` 알림을 보낸다. 릴레이는 기록을 받아 그 기기의 스트림을 닫는다(두 겹. 실패 조건 3).
- **실행**: `pegboard-server serve --data /data --listen 0.0.0.0:8443 --public-url https://… (--tls-cert … --tls-key … | --plain-http) [--trust-proxy]`. `--plain-http`는 명시해야 하고 시작할 때 경고한다. 관리 명령 `account add|list|remove|bootstrap`, `audit`, `backup <파일>`(SQLite 온라인 백업), `check`(모든 계정 기록 다시 검증).

### 6.6 터널

**프레임** (웹소켓 바이너리 메시지 하나 = 프레임 하나)

서버↔릴레이: `[u8 종류][u32 스트림][내용]`

| 종류 | 방향 | 내용 |
|---|---|---|
| `OPEN` | 서버→릴레이 | `{device, channel}`(JSON). 서버의 말이므로 릴레이는 빠른 거절에만 쓴다 |
| `ACCEPT`, `REFUSE` | 릴레이→서버 | `REFUSE {reason}`: `not_allowed`, `busy`, `version` |
| `DATA` | 양쪽 | Noise 메시지 하나(65,535바이트 이하) |
| `CLOSE` | 양쪽 | `{reason}` |
| `NOTICE` | 서버→릴레이 | `log.updated {seq}`, `relay.removed` |
| `STATUS` | 릴레이→서버 | `{version, os}`(접속 때 한 번) |
| `PING`, `PONG` | 양쪽 | 없음 |

서버↔클라이언트: 연결 하나가 스트림 하나. `DATA`, `CLOSE`, `PING`, `PONG`만.

**중개**: 클라이언트가 `/v1/tunnel/client?relay=r_x`로 오면 서버는 (1) 토큰의 계정과 `r_x`의 계정이 같은지, (2) 그 기기와 릴레이가 살아 있는지, (3) 그 릴레이가 연결돼 있는지, (4) 한도(릴레이당 동시 스트림 32, 기기당 16, 계정당 64)를 보고 스트림 ID를 정해 `OPEN`. 기다리는 동안의 클라이언트 프레임은 1 MiB까지 쌓고 넘으면 닫는다. 스트림마다 방향별 버퍼 8 MiB, 넘으면 `CLOSE overflow`. 같은 릴레이 키로 두 번째 연결이 오면 앞의 것을 닫고 감사에 `relay.duplicate`를 남긴다(키가 두 곳에 있다는 신호).

**종단 간 채널** (Noise IK)
- 첫 메시지 payload(암호화되지만 릴레이 정적 키가 새면 뒤늦게 풀릴 수 있으므로 비밀을 넣지 않는다): `{"v":1,"channel":"core","device":"d_…","head":{"seq":…,"hash":…},"client":"<pegboard 판>"}`.
- 릴레이 검사: Noise가 밝힌 상대 정적 키 == 기록에서 `device`의 X25519 키, 그 기기가 살아 있고 이 릴레이에 `channel`에 맞는 수준(`core` → `use`)이 있음, 머리 맞대기(6.3). 실패하면 두 번째 메시지 대신 `CLOSE not_allowed`(이유는 감사에만).
- 둘째 메시지 payload: `{"v":1,"relay":"r_…","version":"<pegboard 판>","levels":["use",…]}`.
- 그 뒤 **레코드**: 평문 앞에 머리 1바이트(`0x00` 마지막 조각, `0x01` 조각이 더 있음, `0x10` 흐름 제어 신용(5단계 예약, 4단계는 받으면 끊음)). 응용 메시지 하나는 16 MiB까지, 조각은 Noise 한 메시지(평문 65,519바이트 이하)씩.
- `core` 채널의 응용 메시지 = 코어 API JSON-RPC 한 줄. 4단계는 엄격하게 요청 하나 → 응답 하나(알림 없음). 응답 ID가 요청과 다르면 클라이언트가 끊는다.
- 재협상은 하지 않는다(스트림 수명이 짧다). 스트림은 쉬면 10분 뒤 닫힌다.

**재접속**: 릴레이는 끊기면 백오프(K15)로 토큰부터 다시 받는다. 끊길 때 열려 있던 스트림의 클라이언트는 `relay_disconnected`를 받는다. 원격 세션은 데몬에 살아 있으므로 다음 명령이 새 스트림으로 이어 쓴다. 끊길 때 실행 중이던 `command.exec`은 결과를 모른다("the command may still have run on the relay").

### 6.7 릴레이

**등록**: `pegboard relay enroll --server <주소> [--name office-mac] [--ca-file F]` → 키 만들기, 짝짓기(6.4)의 새 구성원, 끝나면 `relay.json`. 이미 등록돼 있으면 거부(먼저 `pegboard relay forget`).

**실행** `pegboard relay run`: 키를 읽고(없으면 2로 끝), 토큰, `/v1/tunnel/relay`, `STATUS`, 기록 받기와 검증. 그 뒤 프레임 고리. 스트림마다 작업 하나: Noise 응답 → 요청 읽기 → 걸러냄 → 데몬 또는 릴레이 자신이 처리 → 응답.

**걸러냄** (K9, K10, K11). 스트림의 기기 = `dev`, 그 수준 = `lv`.

| 메서드 | 처리 |
|---|---|
| `browser.status` | 데몬에 넘긴다. 데몬이 없으면 `{running:false}` |
| `browser.start` | 릴레이가 코어의 `launcher::browser_start`로(포크는 `open -b`, 순정은 데몬). `use` |
| `browser.stop` | `manage`. 포크면 `browser.quit`, 순정이면 `browser.stop`을 데몬에. 사람의 창도 닫히므로 `relay.toml` `allow_quit`(기본 참)가 거짓이면 거절 |
| `profile.list` | 결과를 상한의 `profiles`로 거른다 |
| `session.create` | 인자에 `origin`이 있으면 거절. 상한 검사(아래) 뒤 `origin = {via:"relay", device:dev, deviceName}`을 채워 넘긴다. 원격 세션 수 상한 |
| `session.list` | 결과에서 `origin.device == dev`만 |
| `session.info`, `session.close`, `command.exec`, `files.list`, `files.get` | 먼저 그 세션의 출처를 데몬에 물어(`session.info_any`는 릴레이만 쓰는 내부 호출) `origin.device == dev`가 아니면 `session_not_found`와 똑같이 답한다. 그 뒤 원래 인자(토큰 포함)로 넘긴다. `session.close`의 `keepTabs: true`는 거절(남은 탭은 상한 밖에 놓인다. MCP 기본 모드와 같은 이유) |
| 그 밖 | `unknown_method`와 글자 하나 다르지 않게 |

**상한 검사** (`relay.toml`의 `[remote]`, 없으면 기본값)

```toml
[remote]
profiles = ["default"]          # 원격 세션이 쓸 수 있는 에이전트 프로필
deny = ["upload"]               # 원격 세션에 언제나 더하는 거부 분류
allow_skip_confirm = []         # --allow로 묻기를 건너뛸 수 있는 분류 (기본 없음)
allow_clipboard = false
allow_private_network = false
allow_localhost = false         # 거짓이면 no_localhost를 강제
upload_dirs = []                # --upload-dir로 줄 수 있는 폴더(이 안만)
max_sessions = 8
require_allow_domain = false    # 참이면 --allow-domain 없는 세션을 거절
allow_quit = true
```

- 클라이언트 정책을 상한으로 **검사**한다: 상한 밖을 요청하면 `policy_denied`와 `data.relayCap = "<항목>"`("the relay does not allow --allow-private-network"). 조용히 좁히는 것은 둘뿐이다: `deny` 합치기와 `allow_localhost = false`일 때 `no_localhost = true`.
- `upload_dirs`의 비교는 정규화한 실제 경로로, 데몬이 세션을 만들 때 하는 검사(2a)와 같은 함수를 쓴다.
- 프로필 이름은 `profile` 인자가 없으면 기본(`default`). 임시 프로필(`--temp-profile`)은 4단계에 원격으로 열지 않는다(코어 API에 아직 없다).
- `relay.toml`을 읽지 못하면(꼴 틀림) 릴레이는 시작하지 않는다(넓은 기본값으로 떨어지지 않게).

**감사** (`relay-audit.jsonl`, 0600, 10 MiB에서 돌려 둘 보관): `stream.open`, `stream.refuse {reason}`, `stream.close {bytes, ms}`, `call {method, sessionId, outcome}`(인자 없음. `command.exec`은 `argv[0]`만), `session.create {sessionId, profile}`, `log.updated {seq}`, `log.fork`, `log.withheld`, `grant.changed`. 기기는 ID와 이름으로. 원격 데몬의 동작 기록이 명령의 내용을 이미 남기고(세션 출처 포함) 녹화도 그쪽에 있다.

**폐기와 판 바뀜**: `relay.removed` 알림이나 인증이 `member_removed`로 실패하면 키와 `relay.json`을 지우고 `relay-audit.jsonl`에 남긴 뒤 0으로 끝난다. 실행 파일의 판이 바뀌면(시작 때 기억한 실행 파일의 `mtime`과 크기를 1분마다 본다) 새 스트림을 받지 않고 열린 스트림이 끝나기를 30초 기다린 뒤 1로 끝난다(launchd가 새 판을 띄운다).

**잠자기**: 4단계는 원격 머신의 잠자기를 막지 않는다. `relay status`와 문서가 "원격 맥의 잠자기를 끄거나 전원 연결 시 잠자기 방지"를 안내한다(12절 열린 항목).

### 6.8 `pegboard relay install`

- `relay.json`이 있어야 한다(먼저 `enroll`). 실행 파일 = 자기 자신의 실제 경로(3c R20의 심볼릭 링크 풀기). 앱 번들 밖(`cargo` 빌드)이면 경고하고 `--allow-dev-binary` 없이는 거부(업데이트를 따라가지 못하고 키체인이 빌드마다 묻는다).
- plist를 0644로 쓰고 `launchctl bootstrap gui/<uid> <plist>`, 이미 있으면 `bootout` 뒤 다시. `pegboard relay uninstall`은 `bootout`과 파일 지우기. `pegboard relay status`는 `launchctl print gui/<uid>/app.pegboard.relay`의 상태, `relay.json`, 마지막 연결 시각과 오류(릴레이가 `relay-state.json`에 쓴다).
- macOS 13 이후 "백그라운드 항목이 추가됨" 알림이 뜨고 시스템 설정의 로그인 항목에서 끌 수 있다 [미확인: 서명한 앱 안의 실행 파일을 가리키는 사용자 plist에서 표시되는 이름]. 꺼져 있으면 `status`가 알린다.

### 6.9 클라이언트

**명령**

```
pegboard login --server URL [--bootstrap CODE] [--name NAME] [--ca-file F]
                                    부트스트랩이 없으면: 짝짓기 새 구성원 (코드를 보이고 승인을 기다림)
pegboard logout                     이 기기를 계정에서 뺀다(remove 자기 자신), 키와 remote.json을 지운다
pegboard whoami                     계정, 이 기기, 서버, 기록 머리
pegboard approve CODE               기기나 릴레이 승인 (K22)
pegboard device list | log          구성원과 권한 / 기록을 사람이 읽는 꼴로
pegboard device remove NAME|ID      기기 폐기
pegboard relay enroll|install|uninstall|run|status|forget   원격 머신에서
pegboard relay grant RELAY DEVICE [--level use|manage]
pegboard relay ungrant RELAY DEVICE [--level …]
pegboard relay remove RELAY         릴레이 폐기
pegboard relay rename RELAY NAME
pegboard browser list [--json]
--browser B   browser start|stop|status, session create|list, profile list 에. 환경 변수 PEGBOARD_BROWSER
```

**`--browser` 값**: `local`(기본), 릴레이 이름 또는 `r_…`, `ssh://[user@]host[:port]`. 이름은 검증한 기록에서 푼다(서버의 말이 아니다). 세션 핸들(K12)이 있는 명령은 핸들의 브라우저로 간다. `--browser`와 핸들이 다르면 사용 오류.

**원격 호출** (`pegboard_remote::client::RemoteCore`): 토큰(캐시: `remote-token` 0600, 만료 1분 전까지) → `/v1/tunnel/client?relay=…` → Noise IK(릴레이 키는 기록에서) → JSON-RPC 한 줄 → 응답. CLI는 부를 때마다 새 스트림, MCP는 브라우저마다 스트림 하나를 쉬는 동안(10분) 붙든다. 시간 한도는 `api::call_limit`과 같은 식에 15초를 더한다. 오류 코드 더함: `not_logged_in`, `relay_unknown`, `relay_offline`, `relay_refused`, `relay_disconnected`, `relay_version`, `log_fork`, `log_withheld`.

**판 맞춤**: 둘째 Noise 메시지의 릴레이 판이 클라이언트와 주·부 판이 다르면 `relay_version`("the relay runs pegboard X, this is Y; update one of them")으로 멈춘다. 코어 API 타입이 모르는 필드를 거부하기 때문이다(3절).

**`pegboard browser list`**

```
NAME        KIND   STATE     SEEN              VERSION              ACCESS
local       local  running   -                 156.0.8078.129-pb.9  -
office-mac  relay  online    -                 156.0.8078.129-pb.9  use,manage
home-mac    relay  offline   2026-12-04 09:12  156.0.8078.129-pb.8  use
```

구성원과 권한은 기록에서, 접속 여부·판·마지막 시각은 서버의 `/v1/presence`(서버의 말이라 "서버가 본" 값이다)에서. `--details`면 접속한 릴레이마다 종단 간 `browser.status`를 5초 한도로 나란히 물어 브라우저 실행 여부와 그 기기의 원격 세션 수를 더한다.

**MCP**: `pegboard mcp --browser local,office-mac`(K13). `pegboard_session_create`에 `browser?`(목록 중 하나, 기본은 첫째), `pegboard_browser_status`에 `browser?`. 서버는 브라우저마다 `Core`를 하나씩 두고 세션 핸들의 브라우저로 고른다. 원격 세션의 스크린샷 그림은 `files.get`으로 받는다(5 MiB 한도 그대로). 서버가 끝날 때 자기 원격 세션도 닫는다(연결이 안 되면 원격의 1시간 유휴 닫기에 맡긴다).

**알림** (K16): 명령이 기록을 받을 때 기억한 머리 뒤의 항목을 stderr에 한 줄씩(`pegboard: account: relay office-mac added by laptop`). MCP 서버는 stderr에.

### 6.10 코어 변경

- `SessionCreateParams.origin: Option<SessionOrigin>`, `SessionInfo.origin: Option<SessionOrigin>`(`{via, device, deviceName}`). 데몬은 받은 그대로 저장하고 동작 기록의 세션 시작 줄과 `session.info`에 싣는다. 출처가 있으면 탭그룹 이름 앞에 "[원격] ".
- `files.get {sessionId, token, name}` → `{name, bytes, data(base64)}`. 세션 파일 디렉터리 바로 안의 일반 파일, 링크 따라가지 않음(`O_NOFOLLOW`), 5 MiB 한도. MCP의 로컬 스크린샷 읽기와 같은 검사를 공유한다.
- `launcher`: CLI의 `browser_start`, `start_app`, `start_daemon`, `daemon_is_usable`을 `pegboard-core`로 옮긴다(동작 그대로, CLI는 그것을 부른다).
- 원격 쪽 데몬은 바뀌지 않는다: 정책, 확인, 녹화는 로컬 세션과 같다. 원격 세션의 `upload`·`state` 확인은 원격 머신의 확인 창에 뜨고 답이 없으면 60초 뒤 `timed_out`이다(5단계 4가 로컬로 가져온다). 상한 기본이 `upload`를 거부한다.

### 6.11 SSH 보조 전송

- `--browser ssh://user@host[:port]`: 클라이언트가 `ssh -T -o BatchMode=yes [-p port] user@host -- <원격 실행 파일> relay stdio`를 띄우고 그 표준 입출력에 코어 API 줄을 쓴다. 원격 실행 파일 기본값 `/Applications/Pegboard.app/Contents/Helpers/pegboard`, 바꾸려면 `PEGBOARD_SSH_REMOTE_BIN`.
- `pegboard relay stdio`: 릴레이의 걸러냄과 상한(`relay.toml`이 있으면 그것, 없으면 기본)을 그대로 쓰고 `origin = {via:"ssh", device:"ssh", deviceName:<SSH_CLIENT의 주소>}`. 줄 하나 4 MiB(코어 API와 같은 한도), 입력이 끝나면 끝난다. 계정이 없어도 된다(서버 없이 쓰는 길).
- 세션 핸들은 `@ssh-<URL의 SHA-256 앞 8자>`이고, 그 별칭 → URL을 `remote.json`의 `ssh` 표에 둔다.
- ssh가 하는 일(호스트 키 확인, 인증)은 ssh에 맡긴다. 셸이 있는 사용자는 걸러냄을 우회할 수 있다(어차피 그 사용자다). 걸러냄은 동작을 릴레이와 같게 하려는 것이다.

### 6.12 컨테이너와 자체 호스팅

- `server/Dockerfile`: 두 단계. `rust:<고정 판>-bookworm`에서 `cargo build --locked --release -p pegboard-server`, 실행 단계는 `gcr.io/distroless/cc-debian12:nonroot`, `/data` 볼륨, 포트 8443, `HEALTHCHECK` 없음(distroless에 셸이 없다. compose의 healthcheck는 `pegboard-server health`로). linux/amd64와 arm64.
- `compose.yaml`(저장소 맨 위, K25): 서버 이미지를 그 머신에서 빌드하고 `pegboard-server --plain-http --trust-proxy`로 띄운다(`--trust-proxy`는 compose에만, 이미지 기본 명령에는 없다). 프로필 `caddy`면 Caddy(자동 인증서, 다이제스트 고정)가 앞에 서고 둘 사이는 compose 내부망만. 서버의 평문 포트는 루프백에만 낸다(기존 프록시용). 두 서비스 모두 `read_only`, `cap_drop: ALL`, `no-new-privileges`. 배포 값은 git이 무시하는 `.env`에서만 읽는다(`.env.example`은 `example.invalid`). `server/Caddyfile`: `reverse_proxy`, 웹소켓 그대로, 유휴 시간 넉넉히, `tls`는 ACME 이메일 또는 `internal`(로컬 시험).
- `docs/self-hosting.md`: 필요한 것(바깥에서 닿는 주소, 도메인 또는 사설 CA), 두 가지 띄우기(Caddy와 함께 / 인증서 파일로 직접), 첫 계정과 부트스트랩, 백업(`backup`)과 되살리기, 판 올리기, 방화벽(443만), 서버가 볼 수 있는 것과 없는 것(4절 요약), 로그와 감사 보존, 서버가 장악됐다고 의심될 때(계정 초기화 → 릴레이 재등록), 집 머신에서 띄울 때 터널 서비스(예: Cloudflare Tunnel)를 앞단으로 쓰는 법과 그때 웹소켓 유휴 한도 [미확인].
- 이미지 게시는 하지 않는다(9절 질문 5). 문서는 저장소에서 직접 빌드하는 법을 적는다.

### 6.13 5단계가 얹을 자리

| 5단계 할 일 | 4단계가 미리 둔 것 |
|---|---|
| 1. 설정 동기화("서버 정책은 조이기만") | 계정 기록에 새 `op`(`policy.set`)를 더하면 서버를 믿지 않는 서명된 정책이 된다. 릴레이 상한과 같은 "검사 후 거절" 규칙 |
| 2. 원격 녹화 열람 | 채널 이름 `recording`, 수준 `recording.read` 예약. 레코드 16 MiB와 조각내기 |
| 3. 원격 화면 실시간 보기 | 채널 `screen`, 수준 `screen.view` 예약, 레코드 머리의 흐름 제어 신용(`0x10`). Noise 세션은 전송과 무관하므로 직접 연결(WebRTC·UDP)로 옮겨도 키와 검증이 같다. 서버 대역폭이 문제면 그때 직접 연결 |
| 4. 원격 확인을 로컬에서 승인 | 채널 `confirm`, 수준 `confirm` 예약. 원격 데몬의 `confirm.subscribe`를 릴레이가 그 채널로 중계한다. 세션 출처(K11)로 "이 세션을 만든 기기"에 보낸다 |
| 5. 릴레이 관리 화면(웹) | 서버 인증이 키 서명이므로 웹 화면은 기기가 서명한 로그인 링크(한 번, 짧게)로 연다. 권한 바꾸기는 웹이 아니라 기기가 서명한 기록 항목 |
| 6. 원격 로그인 도움 | 채널 `credential`, 수준 `credential.provide` 예약. 비밀번호가 서버를 지나도 읽히지 않는다(K1). 입력란의 출처는 클라이언트나 에이전트가 아니라 원격 데몬이 탭에서 읽어 보여야 한다(3b 확인 창의 "보일 내용은 데몬이 만든다" 원칙). 원격 쪽 요청을 흉내 낸 비밀번호 빼내기를 막으려면 사람 기기만 그 수준을 받게 기록의 기기 항목에 `human` 표시를 더한다(그때 정한다) |

### 6.14 시험

- **입출력 없는 단위 시험** (`pegboard-tunnel`): 기록 검증(정상, 서명 틀림, 권한 없는 서명자, 순번 건너뜀, `prev` 틀림, 빠진 구성원의 서명, 릴레이의 서명, 갈라짐, 되돌림), 짝짓기(맞는 코드, 틀린 코드, 중간자가 다른 코드로 양쪽과 짝짓기, 같은 채널 두 번), Noise(정상, 다른 정적 키, 첫 메시지 되풀이, 바뀐 바이트, 조각 경계, 16 MiB 넘음), 프레임 해독은 아무 바이트에도 패닉하지 않음(`proptest`).
- **한 프로세스 전체 왕복** (`pegboard-remote/tests`, `pegboard-server/tests`): 루프백에 서버(임시 SQLite, `rcgen` CA), 릴레이(임시 홈, 파일 키 저장소), 가짜 데몬(`api::serve_with`와 기록하는 `Handler`), 클라이언트. 계정 둘. 브라우저 없이 `cargo test --workspace`에서 돈다.
- **서버를 공격자로**: 시험용 서버 변형(`#[cfg(test)]` 갈고리)이 `OPEN`의 기기를 바꾸고, `DATA`를 지어내고, 바이트를 바꾸고, 기록에 지어낸 항목을 넣고, 꼬리를 숨기고, 짝짓기의 SPAKE 메시지를 바꾼다. 매번 릴레이의 데몬에 아무 요청도 닿지 않아야 한다.
- **실제 브라우저** (시험 기기, `#[ignore]`, 새 묶음 `relay`): 시험 기기 하나에서 서버·릴레이·클라이언트를 모두 띄워 실제 포크 앱으로 세션 만들기, 열기, 스냅샷, 스크린샷 그림, 닫기, 상한 거절. 두 기기 시험(개발 기기에 서버와 클라이언트, 시험 기기에 릴레이)은 사람 확인 목록으로.
- 모든 보안 시험에 변형 확인("이 검사를 빼면 시험 X가 실패한다")을 붙인다(계획의 작업마다).

## 7. 위험과 측정할 것

1. **크레이트의 성숙도** [미확인]: `spake2`는 감사를 받지 않았다고 스스로 밝혔던 것으로 안다. `snow`도 감사 여부를 작업 1에서 확인한다. 감사가 없으면 결정을 바꾸지는 않되(대안도 같다) 보안 검토에서 쓰는 방식(군, 신원 문자열, 키 확인)을 더 본다. 버전과 MSRV가 지금 툴체인과 맞는지.
2. **키체인** [미확인]: (가) LaunchAgent로 뜬 릴레이가 사람 없는 화면에서 묻지 않고 키를 읽는지, (나) 앱 업데이트 뒤(같은 Developer ID와 식별자) 묻지 않는지, (다) 화면이 잠긴 상태에서 로그인 키체인이 열려 있는지. 묻는 창이 뜨면 릴레이가 멈춘다. 측정: 작업 12와 16. 틀리면 항목의 접근 목록에 앱의 지정 요구 사항을 넣거나 데이터 보호 키체인을 쓴다.
3. **원격 첫 실행의 키체인 창** [확인된 문제, 3c 기록]: 원격 머신에서 브라우저가 처음 뜰 때 "Pegboard Safe Storage" 창에 아무도 답하지 않으면 첫 탐색이 멈춘다. 4단계에서 고치지 않는다. `relay status`와 문서가 "릴레이로 쓰기 전에 그 머신에서 브라우저를 한 번 켜서 키체인에 답하라"고 안내하고, 사람 확인 항목으로 잰다.
4. **`open -b`가 LaunchAgent에서 앱을 화면 세션에 띄우는지** [미확인]. 띄우지 못하면 `launchctl asuser` 대신 앱을 직접 실행하는 길을 잰다.
5. **명령마다 드는 시간** [측정]: CLI는 부를 때마다 토큰 캐시 + TLS + 웹소켓 + Noise. 목표: 같은 지역 서버에서 원격 명령의 덧붙는 시간 p50 1초 이하, MCP(붙든 스트림) 왕복 지연 + 50ms 이하. 넘으면 클라이언트 상주 연결을 열린 항목에서 당긴다.
6. **원격 맥의 잠자기**: 잠들면 릴레이가 끊긴다. 4단계에서 막지 않는다(6.7). 쓸 수 없을 만큼 자주면 5단계 전에 "세션이 있는 동안 잠자기 막기"를 넣는다.
7. **앞단 프록시와 터널 서비스의 웹소켓 한도** [미확인]: 유휴 끊기(핑 20초로 대응), 메시지 크기, 연결 수명 상한. Caddy는 문제없을 것으로 본다. Cloudflare Tunnel은 문서에서 확인한다.
8. **회사망의 HTTP 프록시**: 릴레이가 `HTTPS_PROXY`의 CONNECT를 따르지 않는다. 4단계 범위 밖(12절).
9. **비대화형 ssh의 `PATH`** [미확인]: 기본 원격 실행 파일을 절대 경로로 둔 이유.
10. **판이 섞인 기기들**: 코어 API 타입이 모르는 필드를 거부해 릴레이와 클라이언트의 판이 다르면 `relay_version`. 업데이트가 자동이라 대부분 같겠지만 순서에 따라 잠깐 어긋난다. 주·부 판 비교만 한다.
11. **macOS 백그라운드 항목 표시** [미확인]: 사용자가 알림에서 끄면 릴레이가 뜨지 않는다. `status`가 알린다.
12. **계정 기록 동시 더하기**: 두 기기가 같은 순번으로 더하면 하나가 409를 받고 다시 서명한다. 흔하지 않다.

## 8. 만드는 쪽에 맡긴 것과 정한 값

| 항목 | 정한 값 |
|---|---|
| 토큰 수명 / 인증 난수 수명 | 15분 / 60초 |
| 짝짓기 채널 수명, 메시지 수, 크기 | 10분, 8개, 64 KiB |
| 짝짓기 코드 | 4자리 채널 + 6자 base32(30비트) |
| 부트스트랩 코드 | 128비트, 24시간, 한 번 |
| 핑 / 끊김 판정 / 백오프 | 20초 / 60초 / 1~60초 지터 |
| 동시 스트림 | 릴레이당 32, 기기당 16, 계정당 64 |
| 응용 메시지 / 스트림 버퍼 | 16 MiB / 방향별 8 MiB |
| 스트림 유휴 닫기 | 10분 |
| 원격 세션 상한 기본 | 8개, `default` 프로필만, 업로드·클립보드·사설망·로컬호스트 거부 |
| 감사 보존 | 서버 90일, 릴레이 10 MiB × 2 |
| 속도 제한 | 짝짓기 10/시간/IP, 인증 시작 60/분/IP, 실패 20번 → 15분, 기록 30/시간/계정 |
| 탭그룹 표시 | "[원격] " 앞붙임 |
| 서버 포트 | 컨테이너 안 8443 |
| 키체인 항목 | "Pegboard Device Key", "Pegboard Relay Key", 계정 = 서버 공개 주소 |
| LaunchAgent 이름 | `app.pegboard.relay` |

## 9. 사용자에게 물을 것

**답 (2026-12-04)**: 1 그대로(종단 간 채널을 4단계에, K1). 2 사용자의 Ubuntu 머신에서 컨테이너로(바깥에서 닿는 길, 앞단 프록시, TLS는 그 머신의 사정을 듣고 정한다). 3 사용자 도메인의 하위 이름 하나(실제 이름은 저장소에 적지 않는다: 배포 값은 git이 무시하는 `deploy/.env.local`에만, 문서와 시험은 `example.invalid`). 4 운영하지 않는다. 5 게시하지 않는다. [open-questions Q13](../open-questions.md#q13-원격-제어의-서버와-암호화-결정됨)

처음 물은 것:


1. **Q8 변경**: 2026-11-10에 "터널 종단 간 암호화는 형식만 대비하고 미룬다"로 정했다. 이 문서는 4단계에 넣는다(K1, 약 +5일). 이의가 없으면 그대로 간다. 원래대로 하려면 작업 2~4를 줄이고 K3·K4의 검증을 서버에 맡기는 판으로 다시 쓴다.
2. **서버를 어디에 띄울까**: (가) 작은 VPS(월 수천 원 대, 공개 IP, 이 문서의 기본 가정), (나) 집에 늘 켜 둔 머신 + 터널 서비스(공개 IP 없이, 무료 등급이 있는 곳이 많다 [미확인]), (다) 당분간 개발 기기에서만(두 기기 시험까지만 하고 NAT 밖 사용은 나중). 고르는 것이 작업 16의 두 기기 시험 방식과 비용을 정한다.
3. **도메인**: 가진 도메인의 하위 이름 하나(`pegboard.<도메인>`)를 쓸 수 있는지. 없으면 새로 사거나(연 1~2만 원 대) 사설 CA(`--ca-file`)로 IP에 띄운다. 사설 CA는 기기마다 CA 파일을 옮겨야 한다.
4. **남에게 여는 공개 서버**: 운영하지 않는 것을 제안한다(10절 사용자 결정 유지). 다른 사람은 자기 서버를 띄운다. 운영하려면 가입, 남용, 비용, 개인정보 처리 방침이 새 일감이 된다.
5. **컨테이너 이미지 게시**: 깃허브 컨테이너 저장소에 올리면 이미지 주소에 저장소 소유자가 드러나고 CI가 필요하다. 제안: 4단계는 Dockerfile과 직접 빌드 문서만, 게시는 쓰는 사람이 생기면.

## 10. 끝나는 조건

1. 2절 목표 1~7이 시험 기기와 개발 기기(또는 9절 2의 답에 따른 서버)에서 실제로 된다. 사람 확인 목록 통과.
2. 2절 실패 조건 1~10마다 자동 시험이 있고, 그 시험마다 변형 확인이 하나 이상 있다.
3. `cargo test --workspace`, `clippy -D warnings`, `fmt --check`, 기존 시험 기기 묶음(`fork-core`, `fork-cli`)이 그대로 통과. 새 묶음 `relay` 통과.
4. 보안 검토(작업 2, 3, 4, 6, 10, 15)의 지적을 고치고 재검토까지.
5. 명령마다 덧붙는 시간(7절 5)을 쟀다.
6. 문서: 이 설계의 "만든 그대로", `docs/self-hosting.md`, 아키텍처 9·10·11절, 로드맵 4단계와 7단계(종단 간 암호화를 당겼다), open-questions Q8, README의 원격 절.

## 11. 남는 위험

- **부트스트랩 순간의 서버**: 첫 기기가 뿌리가 될 때 서버가 이미 장악되어 있으면 공격자가 그 계정의 뿌리를 가로챌 수 있다(공격자가 코드를 먼저 쓴다). 사람은 첫 기기의 `login`이 실패하는 것으로 알아챈다. 처음부터 장악된 서버는 막지 못한다.
- **꼬리 숨기기**: 장악한 서버는 새 기록 항목(폐기 포함)을 일부 구성원에게 보여 주지 않을 수 있다. 머리 맞대기는 그 구성원들이 서로 말할 때만 드러낸다. 훔친 기기 + 장악한 서버가 함께면 폐기된 기기가 릴레이에 붙을 수 있다. 줄이는 법: `pegboard device remove`와 `relay ungrant`는 기록을 더한 뒤, 그 기기가 `use`를 가진 접속 중인 릴레이마다 종단 간 채널을 하나 열어 새 머리를 직접 알린다(머리 맞대기, 작업 9). 그때 접속하지 않은 릴레이에는 남는다.
- **계정의 모든 기기는 새 기기를 승인할 수 있다.** 장악된 기기는 공격자의 기기를 더할 수 있다. 알림(K16)이 사람에게 보이고 다른 기기에서 지울 수 있지만, 그 사이에 공격자 기기는 승인자가 준 릴레이 권한을 받는다(승인자가 `grant`를 했을 때만).
- **사람이 남의 코드를 승인한다**(T8). 화면이 많은 것을 보여 줘도 사람이 속으면 막을 수 없다.
- **셸을 쓰는 에이전트는 그 기기의 사람과 같다**(아키텍처 11절의 기존 위험). 키체인 항목은 `pegboard`가 묻지 않고 읽으므로 에이전트가 `pegboard approve`, `relay grant`를 부를 수 있다. 승인에 TTY를 요구하지만 가상 터미널로 넘을 수 있다. 원격을 쓰는 에이전트에게는 MCP만 준다.
- **릴레이 머신 앞의 사람**: 원격 세션의 탭이 그 머신 화면에 보이고, 그 사람(같은 OS 사용자)은 녹화를 볼 수 있다. 원격 머신은 본인의 것이라는 전제다.
- **메타데이터**: 서버는 구성원 이름, OS, 판, IP, 언제 어느 기기가 어느 릴레이에 얼마나 보냈는지를 본다.
- **원격 확인**: 원격 세션의 `state`(그리고 상한을 연 `upload`) 확인은 원격 화면에 뜬다. 원격 머신 앞의 다른 사람이 답할 수 있다. 5단계 4까지.
- **종단 간 채널의 첫 메시지**: Noise IK의 첫 payload는 릴레이 정적 키가 나중에 새면 풀린다. 비밀을 넣지 않는다(채널 이름, 기기 ID, 머리, 판).

## 12. 열린 항목 (4단계 뒤)

- 클라이언트 상주 연결(CLI 명령마다의 연결 비용이 크면).
- 세션이 있는 동안 원격 맥의 잠자기 막기.
- 회사망 HTTP 프록시 지원.
- Linux systemd 사용자 서비스, Windows 로그온 작업(7단계).
- 임시 프로필(`--temp-profile`)을 원격에서.
- 원격 세션 표시를 브라우저 UI에(5단계 원격 화면과 함께).
- 에이전트 전용 기기 표시와 그 기기의 권한 상한(5단계 6의 `human` 표시와 함께).
- 서버 이미지 게시와 CI.

## 13. 만든 그대로 (작업 1~15, 2026-12-07)

측정은 spike-findings.md "4단계 측정". 3-3(`9f6850e`) 위로 다시 얹었다.

- **작업 1~7, 9~13**: 설계대로. 크레이트 셋(K23), 계정 기록, SPAKE2 짝짓기, Noise IK 채널, 서버(SQLite, 토큰, 감사, 속도 제한, 짝짓기, 터널 중개, TLS, 관리 명령), 클라이언트 계정 명령, 릴레이(걸러냄, 상한, 출처, 감사, LaunchAgent), `--browser`(릴레이 이름, `r_…`, `ssh://`), MCP, `browser list`.
- **작업 8**: 설계대로. 3-3 병합 뒤에도 원격이 부를 수 있는 것은 소켓 API의 11개 메서드뿐이다(`relay::filter::ALLOWED`). 3-3의 화면 메서드(`recordings.*`, `confirmations.*`, `sessions.*`, `settings.*`)는 브라우저를 거치는 화면 통로(`ui_call`)라 릴레이에서 닿지 않는다. 원격 녹화 열람은 여전히 5단계다.
- **보안 검토 반영(작업 2, 3, 4, 6, 10, 15와 재검토 세 번)**: 설계(6.6 머리 맞대기)보다 릴레이가 더 많은 일을 한다.
  - 서버가 기록 꼬리를 숨기면, `use`를 가진 기기가 종단 간 채널 안에서 빠진 항목을 릴레이에 가져온다(`relay.log`). 릴레이는 그 항목을 고정한 뿌리에서 검증하지만 정본으로 삼지 않고 기기별 "주장"으로 따로 둔다(`relay/claims.rs`, `relay-claims.json`, 릴레이 ID와 계정에 묶임). 가져온 항목은 권한을 줄이기만 한다(정본과 가져온 사슬들의 교집합). 주장 자격과 아직 처리 중이 아닌 스트림은 정본 수준으로만 판단한다.
  - 정본보다 앞선 머리를 보인 기기의 항목을 받기 전, 또는 사슬끼리 어긋나면(`Disputed`), 릴레이는 연결을 유지한 채 아무 스트림도 처리하지 않는다(닫힌 쪽으로 실패). 주장은 정본이 같은 해시로 따라오거나 주장한 기기가 `use`를 잃으면 끝난다. 64개가 차면 그것도 닫힌 쪽이다.
  - 릴레이는 서버의 `member_removed` 답만으로 키를 지우지 않는다. 함께 온 기록이 자기 머리에서 이어지고 자기 제거를 보일 때만 지운다. 서버는 릴레이가 알린 머리(`known`) 뒤부터 제거 항목까지만 싣는다.
  - 그 밖: 60초마다 기록 다시 받기, 원격 코어의 스트림마다 동기화, 감사 `stream.open`은 첫 레코드 복호화 뒤, 저차수 X25519 키 거절, 한 번 실패한 짝짓기 코드 다시 안 함, 서버의 짝짓기 가입 속도 제한(계정·구성원별)과 실패 집계, 업그레이드 실패 때 스트림 자리 돌려주기(guard), 릴레이 연결 세대별 스트림, Pong 제한, IPv6 `/64` 단위 제한, TLS 직접 모드의 머리글 시간 제한과 연결 상한.
- **작업 13**: ssh 답 한 줄의 한도는 16 MiB(요청은 4 MiB). `files.get`의 base64 답(약 6.7 MiB)이 들어가게.
- **작업 14 (K25)**: 지원하는 배포는 서버 머신에서 `git clone`, `.env`, `docker compose up -d --build` 하나다. 처음 제안은 `server/compose.example.yaml`과 `deploy/.env.local`이었다. 맨 위 `compose.yaml`(Caddy는 `caddy` 프로필, 없으면 루프백 포트), `.env.example`, `server/Caddyfile`. Dockerfile은 빌드 단계에서 `target`을 지운다. amd64 이미지는 개발 기기의 qemu에서 빌드되지 않아(`aws-lc-sys`의 `cc`가 SIGSEGV) 서버 머신에서 빌드한다. `scripts/compose-e2e.sh`가 새 클론에서 띄우고 CLI로 로그인·짝짓기·릴레이·원격 세션까지 시험한다.
- **작업 15**: 공격자 서버 시험(`--features pegboard-server/hostile-test`의 훅 `hide_tail`, `no_kick`, `no_notices`, `say_removed`, `fail_upgrade` 등)과 전체 왕복.
- **CLI**: 세션 핸들은 `<id>.<token>[@r_…|@ssh-…]`. `session info`·`close`는 id만도 받는다(3-2까지처럼 데몬이 없는 세션으로 거절). 잘못된 id는 `"…" is not a session id`.
- **시험 기기 묶음**: 설계의 `relay` 묶음 대신 `phase4-remote`(키체인 왕복, LaunchAgent, 명령당 시간)를 그때그때 `suites`에 더해 돌렸다. 시험 하네스가 agent-browser 데몬을 남기던 것을 고쳤다(공용 브라우저의 종료 훅과 감시 프로세스가 홈의 세션 데몬을 멈춘다).
- **남은 것**: 작업 16(두 기기 실측, 사람 확인), 실제 Ubuntu 서버 배포(사용자가 나중에), 작업 17 중 이 절에 없는 문서 손질.

