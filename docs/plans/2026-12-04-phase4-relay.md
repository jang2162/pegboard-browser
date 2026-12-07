# 4단계: 릴레이와 호스팅 서버 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 원격 맥에서 `pegboard relay enroll`·`install`, 클라이언트 기기에서 `pegboard approve <코드>`를 하면 그 머신이 `pegboard browser list`에 나타나고, `pegboard session create --browser <릴레이>`로 만든 세션을 CLI와 MCP가 로컬과 같은 명령으로 쓴다. 사용자가 띄운 `pegboard-server`는 길만 잇고, 명령과 결과는 기기와 릴레이 사이의 종단 간 채널 안에 있다. 서버 없이 쓰는 `--browser ssh://…`도 같은 걸러냄을 거친다.

**Architecture:** 새 크레이트 셋(설계 K23). `pegboard-tunnel`(입출력 없음)이 신원, 키, 서명된 계정 기록(해시 사슬, 뿌리부터 검증), SPAKE2 + Noise `NNpsk0` 짝짓기, Noise `IK` 종단 간 채널과 레코드, 웹소켓 프레임을 정의하고 서버·클라이언트·릴레이가 같은 코드로 검증한다. `pegboard-server`(axum, rustls, rusqlite)는 키 서명으로 15분 토큰을 주고, 기록을 검증해 보관하고, 짝짓기 메시지와 터널 스트림을 같은 계정 안에서만 잇는다. `pegboard-remote`는 키 저장소(맥 키체인), 원격 코어 API 전송, 릴레이 실행(허용목록·상한·출처·감사), LaunchAgent 설치를 맡는다. 원격 머신의 정책·격리·녹화는 그 머신의 `pegboardd`가 지금처럼 집행한다(결정 4).

**Tech Stack:** Rust(기존 워크스페이스, tokio), `snow`, `spake2`, `ed25519-dalek`, `x25519-dalek`, `sha2`, `hkdf`, `axum`, `rustls`/`tokio-rustls`, `webpki-roots`, `rusqlite`(bundled), `tokio-tungstenite`(rustls), `security-framework`(맥), 시험에 `rcgen`, `proptest`. Docker(이미지 빌드), Caddy(예시), launchd. Chromium 변경 없음.

**Spec:** [2026-12-04-phase4-relay-design.md](./2026-12-04-phase4-relay-design.md). 앞 문서: [architecture.md](../architecture.md) 결정 4·5, 9~11절, [2a 설계](./2026-11-13-phase2a-mcp-and-policy-design.md), [3c 계획](./2026-11-26-phase3c-release.md)(시험 훅 규칙, 앱 안의 `pegboard`), [3d 계획](./2026-12-02-phase3d-rebase.md)(`remote-test.sh`, 묶음).

## Global Constraints

- 설계 2절의 실패 조건이 하나라도 생기면 그 작업은 끝난 것이 아니다: 서버가 키 없이 원격 데몬에 닿거나 평문을 본다, 다른 계정에 닿는다, 폐기 뒤 10초 넘게 산다, 상한보다 넓은 원격 세션, 허용목록 밖 메서드가 데몬에 닿는다, 남의 원격 세션을 본다, 비밀이 로그·감사·오류·URL·저장소에, 릴레이가 포트를 듣는다, 기존 보장이 약해진다, 짝짓기 코드를 다시 쓸 수 있다.
- 3d와 3-2 계획 Global Constraints의 보장 목록을 약하게 만들지 않는다(프로필 격리, 프록시 기본 거부, 요청 가드, 확인 창 규칙, `argv::check`, 가림 규칙, 시험 훅은 배포 빌드에 없음, 배포 빌드 데몬에 `PEGBOARD_TEST_*` 없음, 키체인 항목 `Pegboard Safe Storage`).
- **암호는 조립만 한다.** Noise는 `snow`, PAKE는 `spake2`, 서명은 `ed25519-dalek`, 해시·KDF는 `sha2`·`hkdf`. 직접 AEAD, 논스, 키 유도를 짜지 않는다(설계 K2, K5). 비밀 비교는 `subtle`. 비밀 값을 담는 타입은 `Debug`를 가린다(`zeroize`를 쓸 수 있으면 쓴다).
- **모든 서명에 용도 문자열**: `pegboard-auth-v1`, `pegboard-log-v1`, 짝짓기 신원 `pegboard-pair-v1|<서버 주소>|<채널>|<역할>`. 서명 대상은 받은 바이트 그대로이고 다시 직렬화하지 않는다.
- **비밀이 나가지 않는다**: 개인 키, 토큰, 세션 토큰, 부트스트랩·짝짓기 코드는 로그(`daemon.log`, `relay.log`, 서버 표준 출력), 감사, 오류 메시지, URL 쿼리, 패닉 메시지에 없다. 작업마다 "비밀 꼴 문자열이 출력에 없다" 시험을 하나씩 둔다.
- **시험 훅**: 개발·시험 빌드만(`testenv`의 3c 규칙: 배포 빌드에서는 환경과 상관없이 없음). 이 계획의 새 훅: `PEGBOARD_TEST_KEYSTORE_DIR`(파일 키 저장소), `PEGBOARD_TEST_SERVER_CA`(시험 CA 믿기). 서버의 공격자 갈고리는 `#[cfg(test)]`나 시험 전용 기능 플래그로만 컴파일된다.
- **저장소에 쓰지 않는 것**: 서버의 실제 주소와 도메인, 인증서, 부트스트랩 코드, 키, 홈 디렉터리 경로, 사용자·기기 이름, 시험 기기의 SSH 대상과 디렉터리. 문서와 시험에는 `pegboard.example.invalid`, "개발 기기", "시험 기기". 기기 값은 `target/dev.env`와 환경 변수로만.
- **에이전트는 사람의 승인을 대신하지 않는다.** 실제 계정의 부트스트랩, 실제 서버 띄우기, 실제 기기의 `pegboard approve`(지문과 이름을 보고 y), 키체인 창, 로그인 항목 허용은 사용자가 한다. 그 단계에서 에이전트는 멈추고 정확한 명령을 주고 답을 기다린다. 시험은 언제나 임시 홈, 임시 SQLite, 시험 CA, 파일 키 저장소.
- **개발 기기에서 브라우저를 켜지 않는다.** 실제 브라우저 시험은 시험 기기의 GUI 세션에서 `browser/scripts/remote-test.sh`로(3d 작업 7의 준비 그대로: 화면 잠금 풀림, 원격 데스크톱 끊음, 남은 Pegboard 끔, `--test-threads=1`). 릴레이 실행 파일과 키체인을 재는 실행만 배포 앱으로 한다(작업 12, 16).
- **구현 에이전트**는 코드, 브라우저 없는 시험(`cargo test --workspace`), `cargo fmt --check`, `cargo clippy --workspace --tests -- -D warnings`까지 하고, 보고서에 새 보안 시험마다 변형 확인(바꾼 줄, 실패한 시험 이름)을 적는다. 변형은 돌려 본 뒤 되돌린다. 시험 기기 명령은 보고서에 그대로 적고 컨트롤러가 돌린다.
- **보안 검토**: 작업 2, 3, 4, 6, 10은 구현 검토와 따로 보안 검토자가 본다(관점: 설계 4.3 표의 해당 줄). 작업 15는 전체를 처음 보는 검토자가 설계 4절만 들고 본다.
- **의존성**: 작업 1에서 판을 고정하고 `Cargo.lock`을 커밋한다. MIT/Apache-2.0만. `THIRD_PARTY.md`에 더한다. 크레이트 문서의 감사 여부와 알려진 주의 사항을 보고서에 적는다.
- 문서는 한국어. 커밋 메시지는 영어, 끝에 `Co-Authored-By: <구현한 모델 이름> <noreply@anthropic.com>`. 푸시와 main 병합은 컨트롤러가 한다.

## Review Focus

설계가 암시하지만 시험이 놓치기 쉬운 것. 각 줄의 시험은 괄호 안 작업에 넣었다.

1. **서버의 말을 믿는다.** 릴레이가 `OPEN`의 `device`를 Noise가 밝힌 정적 키와 대조하지 않거나, 클라이언트가 릴레이 키를 서버의 `/v1/presence`에서 가져오거나, 이름 → ID 풀이를 서버 응답으로 하는 곳이 하나라도 있다(작업 4 `ik_rejects_*`, 10 `relay_checks_the_noise_key_not_the_open_frame`, 11 `names_resolve_from_the_verified_log`, 15 공격자 서버 묶음).
2. **기록 검증의 빈틈.** 빠진 구성원이 그 뒤에 서명한 항목, 릴레이가 서명한 항목, `grant`를 `manage` 없이, `root`가 둘, `seq` 건너뜀, 같은 이름, 알려지지 않은 `op`·`levels`(5단계 예약 값 포함) 어느 것도 받아들이지 않는다(작업 2).
3. **다른 계정.** 서버의 모든 질의와 웹소켓 중개가 토큰의 계정으로 묶인다. 남의 계정의 릴레이 ID, 짝짓기 채널, 기록 순번을 넣어 본다(작업 5 `cross_account_*`, 6 `client_cannot_reach_another_accounts_relay`, `approver_cannot_claim_a_channel_twice`).
4. **폐기가 늦다.** `remove` 뒤 토큰, 열린 클라이언트 웹소켓, 열린 스트림, 릴레이의 캐시된 기록, 클라이언트의 토큰 캐시 파일이 모두 10초 안에 죽는다(작업 6 `remove_kicks_*`, 10 `log_update_closes_streams_of_removed_device`, 15).
5. **상한 우회.** 정책 필드의 다른 철자, 모르는 필드, `allow`와 `deny`의 겹침, `upload_dir`의 `..`·심볼릭 링크, 프로필 이름의 대소문자, `origin`을 클라이언트가 보냄, `keepTabs: true`, `session.info_any` 직접 부르기(작업 10 `cap_*`, `origin_from_client_is_refused`).
6. **남의 원격 세션.** 같은 계정의 다른 기기가 세션 ID와 토큰을 알아도 `session.info`, `command.exec`, `files.get`, `session.close`가 `session_not_found`와 같은 답(작업 10 `another_device_sees_no_session`).
7. **비밀 누출.** 토큰이 URL 쿼리에, 세션 토큰이 릴레이 감사에, 짝짓기 비밀이 서버 감사에, 키가 `Debug` 출력에(작업 1, 5, 9, 10의 `*_never_logs_secrets`).
8. **인증 없는 끝점.** `/v1/pair`, `/v1/auth/challenge`, 짝짓기 웹소켓의 새 구성원 쪽에서 메시지 수·크기·수명·IP 속도 제한이 걸린다(작업 5, 6).
9. **판과 재시작.** 실행 파일이 바뀌면 릴레이가 1로 끝나고, 폐기되면 0으로 끝나며, `relay.toml`이 틀리면 시작하지 않는다(작업 10, 12).

## 파일 구조

| 파일 | 할 일 | 작업 |
|---|---|---|
| `crates/pegboard-tunnel/{Cargo.toml,src/lib.rs,id.rs,keys.rs}` | ID, 지문, 키 꼴, 서명 도우미 | 1 |
| `crates/pegboard-tunnel/src/log.rs` | 계정 기록 항목, 검증, 상태, 머리 비교 | 2 |
| `crates/pegboard-tunnel/src/pair.rs` | 짝짓기 상태 기계, 코드 꼴 | 3 |
| `crates/pegboard-tunnel/src/{channel.rs,frame.rs}` | Noise IK, 레코드, 프레임 | 4 |
| `crates/pegboard-remote/{Cargo.toml,src/lib.rs,keystore.rs}` | 키 저장소(키체인, 파일) | 1 |
| `crates/pegboard-server/{Cargo.toml,src/main.rs,store.rs,auth.rs,http.rs,limits.rs,audit.rs}` | 저장소, 인증, 기록 API, 감사, 속도 제한 | 5 |
| `crates/pegboard-server/src/{pair.rs,tunnel.rs}` | 짝짓기 중개, 터널 중개 | 6 |
| `crates/pegboard-server/src/{tls.rs,admin.rs}` | 실행, TLS, 관리 명령 | 7 |
| `crates/pegboard-server/tests/*` | 서버 통합 시험 | 5, 6, 7 |
| `crates/pegboard-protocol/src/lib.rs` | `SessionOrigin`, `FileData`, 새 오류 코드 | 8 |
| `crates/pegboard-core/src/{service.rs,session.rs,actionlog.rs,launcher.rs}` | 출처 저장·표시, `files.get`, 브라우저 실행 옮기기 | 8 |
| `crates/pegboard-remote/src/{server_api.rs,account.rs,state.rs}` | 서버 HTTPS 클라이언트, `remote.json`, 로그인·승인·폐기 | 9 |
| `crates/pegboard-remote/src/relay/{mod.rs,run.rs,filter.rs,caps.rs,audit.rs}` | 릴레이 실행과 걸러냄 | 10 |
| `crates/pegboard-remote/src/client.rs`, `crates/pegboard-cli/src/{main.rs,remote.rs,mcp/mod.rs,mcp/tools.rs}` | 원격 전송, `--browser`, 핸들, MCP, `browser list` | 9, 11 |
| `crates/pegboard-remote/src/relay/install.rs` | LaunchAgent | 12 |
| `crates/pegboard-remote/src/{ssh.rs,relay/stdio.rs}` | SSH 보조 전송 | 13 |
| `server/{Dockerfile,compose.example.yaml,Caddyfile.example}`, `.dockerignore`, `docs/self-hosting.md` | 이미지와 자체 호스팅 | 14 |
| `crates/pegboard-remote/tests/{e2e_roundtrip.rs,e2e_hostile_server.rs}` | 한 프로세스 전체 왕복과 공격자 서버 | 15 |
| `crates/pegboard-cli/tests/e2e_relay.rs`, `browser/rebase/suites` | 실제 브라우저 시험, 묶음 `relay` | 16 |
| `docs/plans/phase4-notes/manual-check.md` | 사람 확인 목록과 결과 | 16 |
| `docs/…`, `README.md`, `THIRD_PARTY.md` | 결과 | 14, 17 |

## 예산 한눈에

| 작업 | 예산(일) | 기계 시간과 기다림 |
|---|---|---|
| 1 크레이트 뼈대, 신원, 키 저장소 | 1 | 의존성 첫 빌드 몇 분 |
| 2 계정 기록 | 1.5 | 없음 |
| 3 짝짓기 | 1 | 없음 |
| 4 종단 간 채널과 프레임 | 1 | 없음 |
| 5 서버: 저장소, 인증, 기록 API, 감사, 속도 제한 | 2 | 없음 |
| 6 서버: 짝짓기와 터널 중개 | 1.5 | 없음 |
| 7 서버: 실행, TLS, 관리 명령 | 0.5 | 없음 |
| 8 코어: 출처, `files.get`, 실행 옮기기 | 1 | 시험 기기 `fork-core`·`fork-cli` 한 바퀴(약 1~1.5시간) |
| 9 클라이언트 계정 명령 | 1.5 | 없음 |
| 10 릴레이 실행과 걸러냄 | 2 | 없음 |
| 11 클라이언트 전송, `--browser`, MCP, `browser list` | 2 | 없음 |
| 12 `relay install` | 0.5 | 시험 기기에서 launchd와 키체인(사람이 볼 창이 있으면 사용자) |
| 13 SSH 보조 전송 | 0.5 | 시험 기기 ssh 한 번 |
| 14 이미지와 자체 호스팅 문서 | 1 | 이미지 빌드 두 아키텍처(각 10~20분 [미확인]) |
| 15 전체 왕복, 공격자 서버, 전체 보안 검토 | 1.5 | 없음 |
| 16 실제 브라우저 시험, 두 기기, 사람 확인 | 1 | 묶음 `relay` 약 30분, 사람 확인 약 1시간(사용자) |
| 17 문서 | 0.5 | 없음 |
| 합계 | **약 20.5일** | 빈 상태 Chromium 빌드 없음 |

로드맵의 어림(2~4주) 안이다. 지금까지의 속도(3c: 작업 14개, 7일)로 보면 달력으로 약 2~3주이고, 서버를 어디에 띄울지(설계 9절 2, 3)와 사람 확인이 끝을 정한다. 종단 간 채널을 빼면(설계 9절 1에서 사용자가 Q8을 유지하면) 작업 2~4가 약 1.5일로 줄고 작업 9·10·15의 검사 일부가 서버 신뢰로 바뀌어 모두 약 4~5일 줄어든다.

---

### Task 1: 크레이트 뼈대, 신원, 키 저장소

**Files:**
- Create: `crates/pegboard-tunnel/{Cargo.toml,src/lib.rs,src/id.rs,src/keys.rs}`, `crates/pegboard-remote/{Cargo.toml,src/lib.rs,src/keystore.rs}`, `crates/pegboard-server/{Cargo.toml,src/main.rs}`(빈 `main`)
- Modify: `Cargo.toml`(작업공간 의존성), `THIRD_PARTY.md`, `crates/pegboard-core/src/testenv.rs`(새 훅 이름)

**Interfaces:**
- Produces:

```rust
// pegboard-tunnel::id
pub enum Kind { Device, Relay }
pub struct MemberId(String);       // "d_" | "r_" + 16 lowercase base32 (SHA-256(ed25519 pub)[..10])
pub struct AccountId(String);      // "a_" + same, from the root entry's hash
impl MemberId { pub fn of(kind: Kind, ed: &VerifyingKey) -> MemberId; pub fn parse(s: &str) -> Option<MemberId>; }
pub fn fingerprint(ed: &[u8; 32], x: &[u8; 32]) -> String;   // "K7QM-2XPA-…" 20 chars in groups of 4
// pegboard-tunnel::keys
pub struct MemberKeys { /* ed25519 SigningKey, x25519 StaticSecret; Debug prints "MemberKeys(<fingerprint>)" */ }
pub struct PublicKeys { pub ed25519: [u8; 32], pub x25519: [u8; 32] }
impl MemberKeys {
    pub fn generate() -> MemberKeys;                  // OsRng
    pub fn from_seed(seed: &[u8; 64]) -> MemberKeys;
    pub fn seed(&self) -> Zeroizing<[u8; 64]>;
    pub fn public(&self) -> PublicKeys;
    pub fn sign(&self, purpose: &str, msg: &[u8]) -> [u8; 64];   // over purpose || 0 || msg
}
pub fn verify(ed: &[u8; 32], purpose: &str, msg: &[u8], sig: &[u8; 64]) -> bool;
// pegboard-remote::keystore
pub trait KeyStore { fn load(&self, kind: Kind, server: &str) -> io::Result<Option<MemberKeys>>;
                     fn create(&self, kind: Kind, server: &str) -> io::Result<MemberKeys>;   // fails if present
                     fn delete(&self, kind: Kind, server: &str) -> io::Result<()>; }
pub fn default_store() -> Box<dyn KeyStore>;   // keychain; file store under PEGBOARD_TEST_KEYSTORE_DIR (dev/test builds only)
```

- [ ] **Step 1: 의존성 판 고정.** 설계 6.1 목록의 그때 최신 판을 고르고 각 크레이트의 감사 여부, MSRV, 라이선스를 보고서에 적는다. `spake2`와 `snow`의 문서에서 군·패턴 이름이 설계와 맞는지 본다.
- [ ] **Step 2: 실패하는 시험을 쓴다.**

```rust
#[test] fn member_id_is_stable_and_prefixed()           // 같은 키 → 같은 ID, d_/r_, 18자, parse 왕복
#[test] fn member_id_parse_rejects_bad_forms()          // 대문자, 길이, 다른 접두사, base32 밖 글자
#[test] fn fingerprint_groups_and_differs_per_key()
#[test] fn seed_roundtrip_gives_same_public_keys()
#[test] fn signature_is_bound_to_its_purpose()          // sign("a", m)이 verify("b", m)에서 거짓
#[test] fn debug_never_shows_secret_bytes()             // format!("{:?}") 에 시드 base64·hex가 없다
#[test] fn file_store_creates_0600_and_refuses_overwrite()
#[test] fn file_store_is_ignored_in_a_release_build()   // testenv::var_in(release=true…) 규칙
#[test] #[ignore] fn keychain_store_roundtrip()         // 맥, 시험 기기에서 한 번(사람이 창을 볼 수 있을 때)
```

- [ ] **Step 3: 구현한다.** 키체인 항목: 일반 암호, 서비스 "Pegboard Device Key"/"Pegboard Relay Key", 계정 = 서버 공개 주소(`https://host[:port]`), 값 = 시드 64바이트. 레이블에 서버 주소. 접근 목록은 기본값(만든 앱)으로 두고 작업 12에서 잰다.
- [ ] **Step 4: 변형 확인**: `sign`이 용도 문자열을 빼면 `signature_is_bound_to_its_purpose` 실패.
- [ ] **Step 5: 시험, clippy, fmt. 커밋** `feat(tunnel): member identities, keys and the key store`

**예산:** 1일.

---

### Task 2: 계정 기록 (보안 검토)

**Files:**
- Create: `crates/pegboard-tunnel/src/log.rs`

**Interfaces:**
- Produces:

```rust
pub const LOG_PURPOSE: &str = "pegboard-log-v1";
pub enum Op { Root{member}, DeviceAdd{member}, RelayAdd{member}, Grant{relay, device, levels},
              Ungrant{relay, device, levels}, Remove{id, reason}, Rename{id, name} }
pub enum Level { Use, Manage }                   // "confirm", "recording.read", "screen.view",
                                                 // "credential.provide" parse as Reserved → rejected in v1
pub struct SignedEntry { pub entry: Vec<u8>, pub sig: [u8; 64] }   // stored as base64url JSON
pub struct Head { pub seq: u64, pub hash: [u8; 32] }
pub struct State { pub account: AccountId, pub head: Head, members: …, grants: … }
impl State {
    pub fn member(&self, id: &MemberId) -> Option<&Member>;        // alive or removed
    pub fn alive(&self, id: &MemberId) -> bool;
    pub fn levels(&self, relay: &MemberId, device: &MemberId) -> Vec<Level>;
    pub fn by_name(&self, name: &str) -> Option<&Member>;
}
pub fn replay(root_ed25519: &[u8; 32], entries: &[SignedEntry]) -> Result<State, LogError>;
pub fn compare(known: &Head, fetched: &[SignedEntry]) -> Result<(), LogError>;  // Fork | Rollback
pub fn build(state: Option<&State>, by: &MemberKeys, op: Op, ts: OffsetDateTime) -> SignedEntry;
```

규칙은 설계 6.3 표 그대로. 항목 4 KiB, 1만 항목, 이름 1~40자(제어·서식·양방향 문자 없음, 계정 안 대소문자 무시 유일).

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn root_only_log_replays()
#[test] fn root_must_be_signed_by_the_pinned_key()
#[test] fn device_add_by_a_device_is_accepted()
#[test] fn relay_cannot_sign_anything()                 // 릴레이 키로 device.add → Err
#[test] fn removed_member_cannot_sign_later()           // remove d2 뒤 d2의 rename → Err
#[test] fn removed_member_cannot_come_back()            // 같은 키로 device.add → Err
#[test] fn grant_needs_manage_on_that_relay()           // use만 가진 기기의 grant → Err
#[test] fn relay_add_gives_its_signer_use_and_manage()
#[test] fn ungrant_by_the_device_itself_is_allowed()
#[test] fn seq_gap_or_repeat_is_rejected()
#[test] fn prev_hash_mismatch_is_rejected()
#[test] fn second_root_is_rejected()
#[test] fn unknown_op_and_reserved_levels_are_rejected()
#[test] fn duplicate_names_are_rejected_case_insensitively()
#[test] fn names_with_control_or_bidi_chars_are_rejected()
#[test] fn entry_over_4_kib_is_rejected()
#[test] fn signature_over_reserialized_bytes_does_not_verify() // 같은 JSON의 다른 공백 → 서명 실패
#[test] fn compare_detects_fork_and_rollback()
#[test] fn any_device_may_remove_any_member()
#[test] fn bit_flip_anywhere_fails()                    // proptest: 항목 바이트·서명 아무 비트 → Err
```

- [ ] **Step 2: FAIL 확인. Step 3: 구현.** 항목 JSON은 `serde_json`으로 만들되 서명·해시는 만든 바이트 그대로, 읽을 때는 `deny_unknown_fields`.
- [ ] **Step 4: 변형 확인** (보고서 표): 서명자 권한 검사 제거 → `grant_needs_manage_on_that_relay`; 빠진 구성원 검사 제거 → `removed_member_cannot_sign_later`; `prev` 검사 제거 → `prev_hash_mismatch_is_rejected`; 릴레이 서명 허용 → `relay_cannot_sign_anything`.
- [ ] **Step 5: 보안 검토**(관점: 설계 4.3 "가짜 구성원", "폐기를 숨긴다", Review Focus 2). **Step 6: 커밋** `feat(tunnel): the signed account log and its verification`

**예산:** 1.5일.

---

### Task 3: 짝짓기 (보안 검토)

**Files:**
- Create: `crates/pegboard-tunnel/src/pair.rs`

**Interfaces:**
- Produces:

```rust
pub struct PairCode { pub channel: u16, secret: [u8; 4] /* 30 bits used */ }
impl PairCode { pub fn new(channel: u16) -> PairCode; pub fn parse(s: &str) -> Option<PairCode>;  // fixes case, 0/O, 1/I/L
                pub fn display(&self) -> String; }                                                    // "4821-K7QM2X"
pub enum Role { Newcomer, Approver }
pub struct Pairing { … }    // one per side; sans-IO state machine
impl Pairing {
    pub fn start(role: Role, server_origin: &str, code: &PairCode) -> (Pairing, Vec<u8> /* spake msg */);
    pub fn receive(&mut self, msg: &[u8]) -> Result<Option<Vec<u8>>, PairError>; // next message to send, if any
    pub fn send_sealed(&mut self, payload: &[u8]) -> Result<Vec<u8>, PairError>;   // after the NNpsk0 handshake
    pub fn open_sealed(&mut self, msg: &[u8]) -> Result<Vec<u8>, PairError>;
}
pub struct Hello { pub kind: Kind, pub name: String, pub os: String, pub version: String, pub keys: PublicKeys }
pub struct Welcome { pub account: AccountId, pub root: [u8; 32], pub head: Head, pub approver: MemberId }
```

순서(설계 6.4 그림): SPAKE2 한 번씩 → psk = HKDF-SHA256(SPAKE2 키, "pegboard-pair-psk-v1") → Noise `NNpsk0` 두 메시지 → 새 구성원 `Hello` → 승인자 `Welcome`(또는 `Declined`). 상태 기계는 순서 밖 메시지, 두 번째 시작, 실패 뒤 사용을 거부한다.

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn same_code_pairs_and_exchanges_hello_and_welcome()
#[test] fn wrong_secret_fails_at_the_noise_handshake()
#[test] fn different_server_origin_or_channel_fails()       // 신원 문자열에 묶였다
#[test] fn man_in_the_middle_with_its_own_codes_fails()     // 서버가 양쪽과 따로 짝짓기 → 둘 다 Err
#[test] fn failed_pairing_cannot_be_retried()               // 실패 뒤 receive/send_sealed → Err
#[test] fn messages_out_of_order_are_rejected()
#[test] fn code_parse_fixes_lookalikes_and_rejects_bad()     // "4821-k7qm2x", "4821-K7QMZX"(Z?) 등
#[test] fn code_secret_has_30_bits_from_the_os_rng()
#[test] fn sealed_messages_cannot_be_replayed_or_swapped()
```

- [ ] **Step 2~3: FAIL 확인, 구현.** **Step 4: 변형**: 신원 문자열에서 채널을 빼면 `different_server_origin_or_channel_fails`; psk 대신 고정값 → `wrong_secret_fails_at_the_noise_handshake`.
- [ ] **Step 5: 보안 검토**(관점: 설계 4.3 "짝짓기를 가로챈다", 실패 조건 10, `spake2` 크레이트의 사용법). **Step 6: 커밋** `feat(tunnel): pairing with a short code (SPAKE2 and Noise NNpsk0)`

**예산:** 1일.

---

### Task 4: 종단 간 채널과 프레임 (보안 검토)

**Files:**
- Create: `crates/pegboard-tunnel/src/{channel.rs,frame.rs}`

**Interfaces:**
- Produces:

```rust
// channel.rs — Noise_IK_25519_ChaChaPoly_BLAKE2s, sans-IO
pub enum Channel { Core }                    // "recording", "screen", "confirm", "credential": Reserved → refused in v1
pub struct OpenPayload { pub v: u8, pub channel: Channel, pub device: MemberId, pub head: Head, pub client: String }
pub struct AcceptPayload { pub v: u8, pub relay: MemberId, pub version: String, pub levels: Vec<Level> }
pub fn initiate(me: &MemberKeys, relay_x25519: &[u8; 32], open: &OpenPayload) -> (Initiator, Vec<u8>);
pub fn respond(me: &MemberKeys, msg1: &[u8]) -> Result<(Responder, PeerStatic, OpenPayload), ChannelError>;
impl Responder { pub fn accept(self, a: &AcceptPayload) -> (Session, Vec<u8>); }
impl Initiator { pub fn finish(self, msg2: &[u8]) -> Result<(Session, AcceptPayload), ChannelError>; }
pub const MAX_MESSAGE: usize = 16 << 20;
impl Session { pub fn seal(&mut self, app_msg: &[u8]) -> Result<Vec<Vec<u8>>, ChannelError>;  // records ≤ 65535
               pub fn open(&mut self, record: &[u8]) -> Result<Option<Vec<u8>>, ChannelError>; } // Some on the last piece
// frame.rs
pub enum RelayFrame { Open{stream, device, channel}, Accept{stream}, Refuse{stream, reason}, Data{stream, bytes},
                      Close{stream, reason}, Notice(Notice), Status{version, os}, Ping, Pong }
pub enum ClientFrame { Data(Vec<u8>), Close{reason}, Ping, Pong }
impl RelayFrame { pub fn encode(&self) -> Vec<u8>; pub fn decode(b: &[u8]) -> Result<Self, FrameError>; }
```

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn ik_handshake_and_both_directions()
#[test] fn ik_rejects_a_responder_with_another_static_key()  // 클라이언트가 기대한 릴레이 키가 아님 → finish Err
#[test] fn responder_learns_the_true_initiator_static()      // PeerStatic == 기기 x25519
#[test] fn replayed_first_message_gives_a_new_session_that_cannot_read_old_records()
#[test] fn tampered_record_fails()
#[test] fn records_reassemble_across_pieces()                // 1바이트, 65519, 65520, 16 MiB
#[test] fn message_over_16_mib_is_refused()
#[test] fn credit_record_is_refused_in_v1()                  // 머리 0x10
#[test] fn reserved_channels_are_refused_in_v1()
#[test] fn frame_decode_never_panics()                       // proptest 아무 바이트
#[test] fn frame_roundtrip()
```

- [ ] **Step 2~3: FAIL 확인, 구현.** **Step 4: 변형**: `finish`가 상대 정적 키를 확인하지 않으면 `ik_rejects_a_responder_with_another_static_key`.
- [ ] **Step 5: 보안 검토**(관점: 4.3 "서버가 명령과 결과를 읽거나 바꾼다", "재전송", 첫 메시지에 비밀 없음). **Step 6: 커밋** `feat(tunnel): the end-to-end channel (Noise IK) and the tunnel frames`

**예산:** 1일.

---

### Task 5: 서버 — 저장소, 인증, 기록 API, 감사, 속도 제한

**Files:**
- Create: `crates/pegboard-server/src/{store.rs,auth.rs,http.rs,limits.rs,audit.rs}`, `crates/pegboard-server/tests/{common/mod.rs,api.rs}`

**Interfaces:**
- Produces: 설계 6.5의 `/v1/health`, `/v1/auth/challenge`, `/v1/auth/token`, `/v1/bootstrap`, `GET/POST /v1/log`, `GET /v1/presence`. 시험 도우미 `common::TestServer::start() -> (url, ca_pem, admin)`(임시 디렉터리, `rcgen` CA, 루프백 무작위 포트).
- 저장소: 설계 6.5 표, WAL, `user_version` 1. 토큰은 32바이트 OS 난수, 저장은 SHA-256. 오류 본문은 `{"error":{"code","message"}}`이고 남의 계정의 것은 없는 것과 같게.

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[tokio::test] async fn bootstrap_once_then_the_code_is_spent()
#[tokio::test] async fn bootstrap_code_expires()
#[tokio::test] async fn bootstrap_refused_when_the_account_has_a_log()
#[tokio::test] async fn token_needs_a_signature_over_this_servers_origin()  // 다른 origin으로 서명 → 401
#[tokio::test] async fn challenge_is_single_use_and_expires()
#[tokio::test] async fn removed_member_gets_no_token()
#[tokio::test] async fn token_expires_after_15_minutes()                    // 시계 주입
#[tokio::test] async fn log_append_verifies_and_needs_the_next_seq()        // 나쁜 서명 422, 옛 seq 409
#[tokio::test] async fn cross_account_log_and_presence_are_invisible()      // 계정 둘
#[tokio::test] async fn cross_account_member_id_in_token_request_fails()
#[tokio::test] async fn token_in_query_string_is_ignored()                  // ?token=… → 401
#[tokio::test] async fn rate_limits_on_unauthenticated_endpoints()
#[tokio::test] async fn forwarded_for_only_with_trust_proxy()
#[tokio::test] async fn audit_records_events_without_secrets()              // 감사 표 전체에 토큰·코드·시드 꼴 없음
#[tokio::test] async fn server_never_logs_secrets()                         // 표준 출력·오류 잡아 같은 검사
```

- [ ] **Step 2~3: FAIL 확인, 구현.** 서버의 기록 검증은 작업 2의 `replay`를 그대로 부른다. `members` 표는 기록에서 다시 만들 수 있는 캐시이고, 어긋나면 기록이 이긴다.
- [ ] **Step 4: 변형**: 질의의 `account_id` 조건 하나를 빼면 `cross_account_log_and_presence_are_invisible`; `removed_seq` 검사 제거 → `removed_member_gets_no_token`.
- [ ] **Step 5: 커밋** `feat(server): accounts, key-signed tokens, the account log API, audit and rate limits`

**예산:** 2일.

---

### Task 6: 서버 — 짝짓기와 터널 중개 (보안 검토)

**Files:**
- Create: `crates/pegboard-server/src/{pair.rs,tunnel.rs}`, `crates/pegboard-server/tests/{pairing.rs,tunnel.rs}`

**Interfaces:**
- Produces: `POST /v1/pair`, `WSS /v1/pair/{channel}`, `WSS /v1/tunnel/relay`, `WSS /v1/tunnel/client?relay=` (설계 6.5, 6.6). 하위 프로토콜 `pegboard.v1` 필수. 한도는 설계 8절 표.
- 서버는 짝짓기 메시지와 `DATA`를 해석하지 않고 옮긴다. `OPEN`에는 토큰의 기기 ID를 넣는다.

- [ ] **Step 1: 실패하는 시험을 쓴다.** (시험은 작업 3, 4의 상태 기계로 실제 짝짓기와 Noise를 한다)

```rust
#[tokio::test] async fn pairing_end_to_end_through_the_server()
#[tokio::test] async fn approver_cannot_claim_a_channel_twice()
#[tokio::test] async fn channel_closes_after_failure_and_after_10_minutes()
#[tokio::test] async fn pairing_channel_limits_messages_and_sizes()
#[tokio::test] async fn newcomer_side_needs_no_token_but_approver_does()
#[tokio::test] async fn client_stream_reaches_the_relay_and_back()
#[tokio::test] async fn client_cannot_reach_another_accounts_relay()
#[tokio::test] async fn relay_cannot_open_client_streams()                  // 릴레이 토큰으로 /tunnel/client → 403
#[tokio::test] async fn offline_relay_answers_relay_offline()
#[tokio::test] async fn stream_limits_per_relay_device_and_account()
#[tokio::test] async fn slow_reader_overflow_closes_only_that_stream()
#[tokio::test] async fn second_relay_connection_replaces_the_first_and_is_audited()
#[tokio::test] async fn remove_kicks_tokens_sockets_and_streams_within_a_second()
#[tokio::test] async fn log_append_notifies_connected_relays()
#[tokio::test] async fn ping_timeout_drops_a_silent_peer()
#[tokio::test] async fn missing_subprotocol_is_refused()
```

- [ ] **Step 2~3: FAIL 확인, 구현.** **Step 4: 변형**: 스트림 중개의 계정 비교 제거 → `client_cannot_reach_another_accounts_relay`; `remove` 뒤 소켓 닫기 제거 → `remove_kicks_*`.
- [ ] **Step 5: 보안 검토**(관점: 4.3 T6, T7, 실패 조건 2·3, 자원 고갈). **Step 6: 커밋** `feat(server): pairing rendezvous and tunnel brokering`

**예산:** 1.5일.

---

### Task 7: 서버 — 실행, TLS, 관리 명령

**Files:**
- Create: `crates/pegboard-server/src/{tls.rs,admin.rs}`, `crates/pegboard-server/tests/cli.rs`
- Modify: `crates/pegboard-server/src/main.rs`

**Interfaces:**
- Produces: `pegboard-server serve --data DIR --listen ADDR --public-url URL (--tls-cert F --tls-key F | --plain-http) [--trust-proxy]`, `account add NAME`(부트스트랩 코드를 표준 출력에 한 번), `account list`, `account remove NAME`, `account bootstrap NAME`(기록이 없는 계정에 새 코드), `account reset NAME`(기록을 지운다: 경고, 확인 문자열 입력), `audit [--account NAME] [--since RFC3339]`, `backup FILE`, `check`, `health --url URL`(compose의 상태 확인용).

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn serve_refuses_no_tls_without_plain_http()
#[test] fn serve_refuses_an_http_public_url()            // 루프백만 예외(시험)
#[test] fn plain_http_warns_on_start()
#[test] fn account_add_prints_the_code_once_and_stores_its_hash()
#[test] fn backup_is_a_consistent_sqlite_file()          // 쓰는 중 백업 → integrity_check ok
#[test] fn check_reports_a_tampered_log()                // SQLite 항목 바이트 하나 바꿈 → 0 아닌 종료
#[test] fn reset_needs_the_confirmation_string()
```

- [ ] **Step 2~3: FAIL 확인, 구현.** TLS는 rustls, TLS 1.2 이상(1.3 우선), PEM 파일을 시작 때 읽고 `SIGHUP`에 다시 읽는다.
- [ ] **Step 4: 커밋** `feat(server): serve with TLS or behind a proxy; admin commands`

**예산:** 0.5일.

---

### Task 8: 코어 — 세션 출처, `files.get`, 브라우저 실행 옮기기

**Files:**
- Modify: `crates/pegboard-protocol/src/lib.rs`, `crates/pegboard-core/src/{service.rs,session.rs,actionlog.rs}`, `crates/pegboard-cli/src/main.rs`, `crates/pegboard-cli/src/mcp/tools.rs`(스크린샷 읽기 공유)
- Create: `crates/pegboard-core/src/launcher.rs`

**Interfaces:**
- Produces:

```rust
// pegboard-protocol
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionOrigin { pub via: OriginVia /* relay | ssh */, pub device: String, pub device_name: String }
// SessionCreateParams: #[serde(default)] pub origin: Option<SessionOrigin>
// SessionInfo:         #[serde(default, skip_serializing_if = "Option::is_none")] pub origin: Option<SessionOrigin>
#[serde(rename_all = "camelCase")] pub struct FileData { pub name: String, pub bytes: u64, pub data: String /* base64 */ }
pub mod codes { NOT_LOGGED_IN, RELAY_UNKNOWN, RELAY_OFFLINE, RELAY_REFUSED, RELAY_DISCONNECTED,
                RELAY_VERSION, LOG_FORK, LOG_WITHHELD }
// pegboard-core::launcher (moved from pegboard-cli, behaviour unchanged)
pub fn browser_start(paths: &Paths) -> Result<bool, RpcError>;
pub fn daemon_is_usable(paths: &Paths) -> bool;
// core API: "files.get" {sessionId, token, name} -> FileData (5 MiB, regular file directly inside, O_NOFOLLOW)
```

- 출처가 있는 세션: 탭그룹 이름 앞 "[원격] "(이름 길이 한도 안에서 자른 뒤), 동작 기록 세션 시작 줄에 `origin`. 출처 글(`deviceName`)은 기존 거른 글 규칙(제어·서식·양방향 문자 `\u{…}`, 60자).

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn session_create_params_accept_origin_and_still_refuse_unknown_fields()
#[test] fn session_info_carries_origin_only_when_set()
#[test] fn files_get_returns_a_file_of_the_session()
#[test] fn files_get_refuses_symlinks_dirs_dotdot_and_big_files()
#[test] fn files_get_needs_the_session_token()
#[test] fn origin_is_in_the_action_log_and_filtered()
#[test] fn launcher_moved_without_behaviour_change()        // CLI 기존 시험 그대로 통과(이름만 확인)
#[tokio::test] #[ignore] async fn remote_origin_prefixes_the_tab_group_title()   // 시험 기기 fork-core
```

- [ ] **Step 2~3: FAIL 확인, 구현.** **Step 4: 시험 기기 `fork-core`, `fork-cli` 한 바퀴**(컨트롤러). 기대: 이전 수 + 새 시험, 실패 0.
- [ ] **Step 5: 커밋** `feat(core): session origin, files.get, and the browser launcher in the core`

**예산:** 1일.

---

### Task 9: 클라이언트 계정 명령

**Files:**
- Create: `crates/pegboard-remote/src/{server_api.rs,account.rs,state.rs}`, `crates/pegboard-remote/tests/account.rs`
- Modify: `crates/pegboard-cli/src/main.rs`(명령 연결), `crates/pegboard-cli/src/remote.rs`(새: 출력 꼴)

**Interfaces:**
- Produces: 설계 6.9의 `login`, `logout`, `whoami`, `approve`, `device list|log|remove`, `relay grant|ungrant|remove|rename`. `remote.json`(0600):

```json
{"v":1,"server":"https://pegboard.example.invalid","caFile":null,"account":"a_…","me":"d_…",
 "root":"<base64url>","head":{"seq":12,"hash":"…"},"ssh":{}}
```

```rust
pub struct ServerApi { … }  // rustls (webpki roots + optional CA file), token cache file "remote-token" (0600)
impl ServerApi { pub async fn token(&self) -> Result<String, RemoteError>;
                 pub async fn log_after(&self, seq: u64) -> Result<Vec<SignedEntry>, RemoteError>;
                 pub async fn append(&self, e: SignedEntry) -> Result<u64, RemoteError>;   // retries once on 409
                 pub async fn presence(&self) -> Result<Vec<Presence>, RemoteError>;
                 pub async fn pair(&self, role: Role, code: &PairCode) -> Result<PairSocket, RemoteError>; }
pub async fn sync_log(api: &ServerApi, st: &mut RemoteState) -> Result<Vec<Notice>, RemoteError>; // compare + replay + notices
```

- `approve`: TTY가 아니면 거부. 보일 것: 종류, 이름, OS, 판, 지문, 서버가 본 상대 IP. 기기면 승인자가 `manage`를 가진 릴레이마다 `use`를 줄지 따로 묻는다(기본 아니오).
- `device remove`, `relay ungrant`: 기록을 더한 뒤 이 기기가 `use`를 가진 접속 중인 릴레이마다 채널을 열어 머리를 알린다(설계 11절).
- 서버 주소는 `https://`만(시험 훅 CA가 있을 때 루프백 `https`). 사용자 지정 CA는 `--ca-file`의 PEM을 홈 안에 복사해 둔다.

- [ ] **Step 1: 실패하는 시험을 쓴다.** (작업 5~7의 시험 서버로)

```rust
#[tokio::test] async fn bootstrap_login_pins_its_own_key_as_root()
#[tokio::test] async fn second_device_pairs_and_verifies_the_log_from_root()
#[tokio::test] async fn approve_refuses_without_a_tty()
#[tokio::test] async fn approve_shows_kind_name_os_fingerprint_and_peer_ip()
#[tokio::test] async fn declined_approval_adds_nothing()
#[tokio::test] async fn log_changes_are_told_once()
#[tokio::test] async fn rollback_and_fork_are_refused()               // 시험 서버가 옛 기록/갈린 기록
#[tokio::test] async fn logout_removes_itself_and_forgets_keys()
#[tokio::test] async fn device_remove_by_name_and_id()
#[tokio::test] async fn http_server_url_is_refused()
#[tokio::test] async fn token_cache_is_0600_and_dropped_on_401()
#[tokio::test] async fn client_never_logs_secrets()
```

- [ ] **Step 2~3: FAIL 확인, 구현.** **Step 4: 변형**: `sync_log`가 `compare`를 건너뛰면 `rollback_and_fork_are_refused`.
- [ ] **Step 5: 커밋** `feat(cli): login, approve, devices and the account log on the client`

**예산:** 1.5일.

---

### Task 10: 릴레이 실행과 걸러냄 (보안 검토)

**Files:**
- Create: `crates/pegboard-remote/src/relay/{mod.rs,run.rs,filter.rs,caps.rs,audit.rs,enroll.rs}`, `crates/pegboard-remote/tests/relay.rs`
- Modify: `crates/pegboard-cli/src/main.rs`(`relay enroll|run|status|forget`)

**Interfaces:**
- Produces:

```rust
pub struct Caps { … }                                 // relay.toml [remote], design 6.7; deny_unknown_fields
pub fn load_caps(paths: &Paths) -> Result<Caps, String>;   // missing file → defaults; bad file → Err (relay won't start)
pub fn check_create(caps: &Caps, p: &SessionCreateParams, open_remote: usize) -> Result<SessionCreateParams, RpcError>;
pub enum Decision { Forward(Request), Handle(Local), Refuse(RpcError) }
pub fn filter(req: &Request, dev: &MemberId, levels: &[Level], caps: &Caps) -> Decision;
pub async fn run(paths: &Paths, store: &dyn KeyStore) -> ExitCode;  // 0 removed, 1 binary changed / fatal, 2 not enrolled
```

- 걸러냄과 상한은 설계 6.7 표 그대로. 세션 메서드는 먼저 `session.info_any`(릴레이 내부)로 출처를 보고, 아니면 `session_not_found`와 글자까지 같게. 데몬에는 요청마다 새로 연결(K18), 시간 한도는 `api::call_limit`.
- `relay-state.json`(마지막 연결, 마지막 오류)과 `relay-audit.jsonl`(설계 6.7)을 쓴다.

- [ ] **Step 1: 실패하는 시험을 쓴다.** (가짜 데몬 = `api::serve_with` + 기록하는 `Handler`, 시험 서버, 파일 키 저장소)

```rust
#[tokio::test] async fn enroll_pairs_and_writes_relay_json()
#[tokio::test] async fn relay_checks_the_noise_key_not_the_open_frame()   // OPEN의 device와 다른 기기 키 → 거절, 데몬 요청 0
#[tokio::test] async fn device_without_use_is_refused()
#[tokio::test] async fn only_allowed_methods_reach_the_daemon()           // 모든 코어 API 메서드 이름을 돌려 본다
#[tokio::test] async fn unknown_and_refused_methods_answer_identically()
#[tokio::test] async fn origin_from_client_is_refused()
#[tokio::test] async fn origin_is_stamped_by_the_relay()
#[tokio::test] async fn another_device_sees_no_session()                  // list, info, exec, files.get, close
#[tokio::test] async fn cap_profiles_private_network_localhost_clipboard_upload()
#[tokio::test] async fn cap_skip_confirm_and_upload_dirs_with_dotdot_and_symlinks()
#[tokio::test] async fn cap_policy_field_spellings_and_unknown_fields()
#[tokio::test] async fn cap_max_sessions()
#[tokio::test] async fn cap_keep_tabs_refused()
#[tokio::test] async fn bad_relay_toml_stops_the_relay()
#[tokio::test] async fn browser_stop_needs_manage_and_allow_quit()
#[tokio::test] async fn log_update_closes_streams_of_removed_device()
#[tokio::test] async fn newer_client_head_makes_the_relay_refetch()
#[tokio::test] async fn withheld_head_is_refused_and_audited()
#[tokio::test] async fn reconnects_with_backoff_and_sessions_survive()
#[tokio::test] async fn removed_relay_deletes_its_key_and_exits_0()
#[tokio::test] async fn changed_binary_exits_1_after_draining()
#[tokio::test] async fn relay_listens_on_no_port()                        // 프로세스의 듣는 소켓 없음(lsof 대신 시험 갈고리로 바인드 목록)
#[tokio::test] async fn relay_audit_has_no_tokens_or_args()
```

- [ ] **Step 2~3: FAIL 확인, 구현.** **Step 4: 변형**(보고서 표): 정적 키 대조 제거 → `relay_checks_the_noise_key_not_the_open_frame`; 출처 비교 제거 → `another_device_sees_no_session`; `no_localhost` 강제 제거 → `cap_profiles_…`; 허용목록에 `session.close_any` 추가 → `only_allowed_methods_reach_the_daemon`.
- [ ] **Step 5: 보안 검토**(관점: 실패 조건 1, 4, 5, 6, Review Focus 1·5·6). **Step 6: 커밋** `feat(relay): enroll and run the relay: allow-list, caps, origin, audit`

**예산:** 2일.

---

### Task 11: 클라이언트 전송, `--browser`, MCP, `browser list`

**Files:**
- Create: `crates/pegboard-remote/src/client.rs`, `crates/pegboard-remote/tests/client.rs`
- Modify: `crates/pegboard-cli/src/main.rs`(`--browser`, `PEGBOARD_BROWSER`, 핸들 풀이, `browser list`), `crates/pegboard-cli/src/mcp/{mod.rs,tools.rs}`(`--browser`, 브라우저별 `Core`, `browser` 인자, 원격 스크린샷), `crates/pegboard-cli/tests/e2e_cli.rs`(핸들 꼴)

**Interfaces:**
- Produces:

```rust
pub enum Target { Local, Relay(MemberId), Ssh(SshTarget) }
pub fn parse_browser(s: &str, st: &RemoteState) -> Result<Target, String>; // name from the verified log, r_…, ssh://
pub struct Handle { pub id: SessionId, pub token: String, pub target: Target }   // "<id>.<token>[@r_…|@ssh-xxxxxxxx]"
pub fn parse_handle(s: &str, st: &RemoteState) -> Result<Handle, String>;
pub struct RemoteCore { … }   // one Noise stream per call (CLI) or kept while used (MCP, 10 min idle)
impl RemoteCore { pub fn call(&mut self, method: &str, params: Value) -> Result<Value, RpcError>; }  // blocking face over a runtime
```

- CLI: `session create`의 첫 줄은 원격이면 `<id>.<token>@r_…`. `--browser`와 핸들이 어긋나면 사용 오류. `session list --browser B`, `profile list --browser B`, `browser start|stop|status --browser B`.
- MCP: `pegboard mcp --browser local,office-mac`(기본 `local`). 스키마의 `browser`는 그 목록의 enum. 원격 세션의 스크린샷은 `files.get`.
- `browser list`(설계 6.9). `--details`는 접속한 릴레이에 나란히 5초 한도.

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn handle_forms_parse_and_local_handles_are_unchanged()
#[test] fn browser_flag_and_handle_must_agree()
#[tokio::test] async fn names_resolve_from_the_verified_log()            // 서버 presence가 다른 이름을 말해도 무시
#[tokio::test] async fn cli_session_create_and_exec_through_a_relay()     // 가짜 데몬까지 왕복
#[tokio::test] async fn relay_version_mismatch_is_reported()
#[tokio::test] async fn relay_disconnect_mid_call_says_it_may_have_run()
#[tokio::test] async fn mcp_refuses_a_browser_outside_its_list()
#[tokio::test] async fn mcp_default_is_local_only()
#[tokio::test] async fn mcp_remote_screenshot_comes_back_as_an_image()
#[tokio::test] async fn mcp_closes_its_remote_sessions_on_exit()
#[tokio::test] async fn browser_list_shows_log_members_and_server_presence()
#[tokio::test] async fn per_call_overhead_is_measured()                   // #[ignore], 보고서에 숫자
```

- [ ] **Step 2~3: FAIL 확인, 구현.** **Step 4: 변형**: 이름 풀이를 presence로 바꾸면 `names_resolve_from_the_verified_log`; MCP 브라우저 목록 검사 제거 → `mcp_refuses_a_browser_outside_its_list`.
- [ ] **Step 5: 커밋** `feat(cli): --browser, remote session handles, MCP browsers and browser list`

**예산:** 2일.

---

### Task 12: `pegboard relay install` (시험 기기)

**Files:**
- Create: `crates/pegboard-remote/src/relay/install.rs`
- Modify: `crates/pegboard-cli/src/main.rs`(`relay install|uninstall`, `status`에 launchd 상태)

**Interfaces:**
- Produces: 설계 K19, 6.8. plist 생성은 순수 함수(`plist_for(exe, home) -> String`)로 시험하고, `launchctl`은 얇은 감쌈.

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn plist_has_aqua_keepalive_and_the_real_executable()
#[test] fn install_refuses_a_cargo_binary_without_the_flag()
#[test] fn install_needs_enrollment()
#[test] #[ignore] fn install_bootstraps_and_uninstall_boots_out()   // 시험 기기
```

- [ ] **Step 2~3: FAIL 확인, 구현.**
- [ ] **Step 4: 시험 기기에서 잰다(컨트롤러, 사람이 볼 창이 있으면 사용자에게 부탁)**: 배포 앱(또는 `package-dev.sh`로 묶은 앱 안의 `pegboard`)으로 `relay enroll`(시험 서버) → `install` → (가) 로그인 항목 알림과 표시 이름, (나) 키체인 창이 뜨는지, (다) 로그아웃·로그인 뒤 다시 뜨는지, (라) 화면 잠금 중 계속 붙어 있는지, (마) 앱을 다른 판으로 바꿔 넣으면 1로 끝나고 새 판으로 다시 뜨는지, (바) `relay remove` 뒤 0으로 끝나고 다시 뜨지 않는지, (사) 릴레이가 띄운 `open -b`로 앱이 화면에 뜨는지(설계 7절 위험 2, 4, 11). 결과를 spike-findings "4단계 작업 12"에.
- [ ] **Step 5: 커밋** `feat(relay): install the relay as a per-user LaunchAgent`

**예산:** 0.5일.

---

### Task 13: SSH 보조 전송

**Files:**
- Create: `crates/pegboard-remote/src/{ssh.rs,relay/stdio.rs}`
- Modify: `crates/pegboard-cli/src/main.rs`(`relay stdio` 숨은 명령)

**Interfaces:**
- Produces: 설계 6.11. `pegboard relay stdio`는 작업 10의 `filter`와 `check_create`를 그대로, 출처 `via: ssh`.

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn ssh_url_parsing_and_alias()                      // ssh://u@h:2222 → 별칭 ssh-xxxxxxxx, remote.json에 저장
#[test] fn ssh_command_line_has_batchmode_and_no_shell_words() // 사용자·호스트에 공백·;·$ → 거부
#[tokio::test] async fn stdio_applies_the_same_filter_and_caps() // 표준 입출력에 직접 요청 → 작업 10과 같은 결과
#[tokio::test] async fn stdio_line_limit_and_eof()
#[test] #[ignore] fn ssh_roundtrip_to_the_test_machine()    // 시험 기기
```

- [ ] **Step 2~3: FAIL 확인, 구현. Step 4: 시험 기기 ssh 왕복**(비대화형 `PATH` 결과를 적는다, 설계 7절 위험 9). **Step 5: 커밋** `feat(cli): --browser ssh:// through pegboard relay stdio`

**예산:** 0.5일.

---

### Task 14: 이미지와 자체 호스팅 문서

**Files:**
- Create: `server/Dockerfile`, `server/compose.example.yaml`, `server/Caddyfile.example`, `.dockerignore`, `docs/self-hosting.md`
- Modify: `README.md`(원격 절 링크)

- [ ] **Step 1: Dockerfile**(설계 6.12): 빌드 단계의 Rust 판 고정, `--locked`, 실행 단계 distroless `nonroot`, `/data`, `EXPOSE 8443`, `ENTRYPOINT ["pegboard-server"]`, 기본 `CMD ["serve","--data","/data","--listen","0.0.0.0:8443","--plain-http","--trust-proxy"]`(compose와 짝). 비밀은 이미지에 없다.
- [ ] **Step 2: compose 예시와 Caddyfile**: 서버 포트는 바깥에 내지 않고 Caddy만 443. 데이터 볼륨, 재시작 정책, `pegboard-server health` 상태 확인.
- [ ] **Step 3: 빌드 확인(개발 기기, 컨테이너 도구가 있을 때)**: amd64와 arm64 빌드, 컨테이너 안에서 `account add` → 바깥의 `pegboard login --bootstrap`(시험 CA 대신 Caddy의 내부 CA나 `--ca-file`) → `/v1/health`. 이미지 크기와 빌드 시간을 적는다. 도구가 없으면 사람이 하는 일로 넘긴다.
- [ ] **Step 4: `docs/self-hosting.md`**(설계 6.12의 목차). 실제 도메인, IP, 계정 이름을 쓰지 않는다.
- [ ] **Step 5: 커밋** `build(server): container image, compose example and the self-hosting guide`

**예산:** 1일.

---

### Task 15: 전체 왕복, 공격자 서버, 전체 보안 검토

**Files:**
- Create: `crates/pegboard-remote/tests/{e2e_roundtrip.rs,e2e_hostile_server.rs}`
- Modify: `crates/pegboard-server/src/tunnel.rs`, `pair.rs`(시험 전용 공격자 갈고리, `#[cfg(feature = "hostile-test")]`)

- [ ] **Step 1: 왕복 묶음**: 계정 둘, 기기 셋(뿌리, 두 번째, 다른 계정), 릴레이 둘, 가짜 데몬 둘. 부트스트랩 → 짝짓기 → 권한 → 세션 만들기 → 명령 → 파일 → 닫기 → 폐기 → 재접속.

```rust
#[tokio::test] async fn full_flow_two_accounts_three_devices_two_relays()
#[tokio::test] async fn revocation_matrix_is_effective_within_10_seconds() // 기기·릴레이·권한 빼기 × 열린 스트림·새 스트림·토큰 캐시
#[tokio::test] async fn agent_device_with_use_only_cannot_grant_or_stop()
```

- [ ] **Step 2: 공격자 서버 묶음** (매번 "가짜 데몬에 닿은 요청 0"과 "클라이언트가 평문을 서버에 보낸 적 없음"(서버 쪽에서 본 바이트에 JSON-RPC 꼴이 없음)을 함께 본다)

```rust
#[tokio::test] async fn hostile_open_with_another_device_id()
#[tokio::test] async fn hostile_injected_data_frames()
#[tokio::test] async fn hostile_bit_flips_in_data()
#[tokio::test] async fn hostile_forged_log_entry_served_to_relay_and_client()
#[tokio::test] async fn hostile_withheld_tail_detected_by_head_exchange()
#[tokio::test] async fn hostile_pairing_substitution()
#[tokio::test] async fn hostile_presence_lies_do_not_change_names_or_keys()
#[tokio::test] async fn hostile_replayed_stream()
```

- [ ] **Step 3: 전체 보안 검토**: 처음 보는 검토자가 설계 4절과 이 계획의 Review Focus만 들고 코드 전체를 본다. 지적을 고치고 재검토. 결과를 설계의 "만든 그대로"에.
- [ ] **Step 4: 커밋** `test(remote): full round trip and a hostile server`

**예산:** 1.5일.

---

### Task 16: 실제 브라우저 시험, 두 기기, 사람 확인

**Files:**
- Create: `crates/pegboard-cli/tests/e2e_relay.rs`, `docs/plans/phase4-notes/manual-check.md`
- Modify: `browser/rebase/suites`(묶음 `relay`), `docs/spike-findings.md`("4단계 작업 16")

- [ ] **Step 1: 묶음 `relay`** (시험 기기 하나에서 서버·릴레이·클라이언트를 모두 띄움, 포크 앱, 파일 키 저장소, 시험 CA)

```rust
#[tokio::test] #[ignore] async fn remote_session_opens_a_tab_group_marked_remote()
#[tokio::test] #[ignore] async fn remote_open_snapshot_click_and_close()
#[tokio::test] #[ignore] async fn remote_screenshot_image_over_mcp()
#[tokio::test] #[ignore] async fn remote_localhost_and_private_network_are_refused_by_caps()
#[tokio::test] #[ignore] async fn remote_recording_stays_on_the_relay_machine()
#[tokio::test] #[ignore] async fn relay_starts_the_browser_when_it_is_not_running()
```

- [ ] **Step 2: `remote-test.sh <앱> relay`**(컨트롤러). 기대 실패 0. `fork-core`, `fork-cli`도 한 바퀴.
- [ ] **Step 3: 사람 확인 목록을 쓰고 사용자와 한다** (서버는 설계 9절 2의 답에 따른 곳. 답이 없으면 개발 기기에서 시험 CA로):
  1. 서버 띄우기와 `account add`(서버 셸), 개발 기기 `pegboard login --bootstrap`.
  2. 시험 기기 `pegboard relay enroll` → 화면의 코드를 개발 기기 `pegboard approve`에 → 승인 화면의 이름·OS·지문이 시험 기기 화면과 같은지.
  3. 시험 기기 `pegboard relay install` → 로그인 항목 알림, 키체인 창 여부, 로그아웃·로그인 뒤 다시 뜸.
  4. 시험 기기에서 브라우저를 한 번 켜서 키체인에 답(설계 7절 위험 3) → 끈 상태에서 개발 기기 `session create --browser <이름>` → 시험 기기 화면에 "[원격]" 탭그룹.
  5. 개발 기기에서 열기·스냅샷·클릭, MCP(`pegboard mcp --browser local,<이름>`)로 같은 일. 명령마다 덧붙는 시간(설계 7절 위험 5).
  6. 시험 기기 화면 잠금 중 명령. 시험 기기의 네트워크를 끊었다 붙임 → 릴레이 재접속, 세션 이어 쓰기.
  7. 틀린 코드로 승인 → 양쪽에 실패, 같은 코드로 다시 안 됨.
  8. `pegboard device remove`(두 번째 기기를 만든 경우)·`pegboard relay remove` → 10초 안에 끊김, 시험 기기의 릴레이가 0으로 끝나고 다시 뜨지 않음.
  9. `--browser ssh://<시험 기기>`로 세션 하나.
  10. 서버 감사(`pegboard-server audit`)와 시험 기기 `relay-audit.jsonl`에 비밀이 없는지 눈으로.
- [ ] **Step 4: 결과를 `manual-check.md`와 spike-findings에. 커밋** `docs: phase 4 relay suite and manual checks`

**예산:** 1일(사람 확인 약 1시간은 사용자 일정).

---

### Task 17: 문서

**Files:**
- Modify: `docs/plans/2026-12-04-phase4-relay-design.md`(만든 그대로 절), `docs/architecture.md`(3절 구성 요소에 새 크레이트, 9절 인증·터널 메시지를 만든 그대로, 10절 서버 API, 11절 위협 표와 "릴레이와 서버 간 인증과 암호화", 남는 위험), `docs/roadmap.md`(4단계 할 일과 진행 현황, 7단계에서 종단 간 암호화 줄을 "4단계로 당김"), `docs/open-questions.md`(Q8 변경 기록, 설계 9절 답), `README.md`(원격 사용법), `THIRD_PARTY.md`

- [ ] **Step 1: 만든 그대로를 적는다**(처음 제안과 다른 곳은 "처음 제안은 …"). **Step 2: 숫자 확인**: 시험 수, 측정값이 spike-findings와 같다. **Step 3: 커밋** `docs: phase 4 as built (relay and hosted server)`

**예산:** 0.5일.

## 작업 순서와 의존

```
1 ─┬─ 2 ─┬─ 3 ─┐
   │     └─ 4 ─┼─ 5 ── 6 ── 7
   │           │        │
   └───────────┴── 9 ───┼── 10 ── 11 ─┬─ 12
8 (언제든, 10 전) ──────┘             ├─ 13
                                       └─ 15 ── 16 ── 17
14 (7 뒤 언제든)
```

2·3·4는 1 뒤에 나란히 할 수 있다(파일이 겹치지 않는다). 8은 Rust 코어 변경이라 다른 작업과 따로 해도 되지만 시험 기기 한 바퀴가 필요하므로 일찍 한다.

## 사람이 하는 일 (모아 보기)

- 설계 9절의 답: 1(Q8 변경)은 작업 2 전에, 2·3(서버 자리, 도메인)은 작업 16 전에 있으면 좋다. 4·5는 작업 14 전에.
- 컨테이너 도구(Docker Desktop, OrbStack, colima 중 하나)가 개발 기기에 있는지 [미확인]. 없으면 작업 14의 빌드 확인을 서버를 띄울 곳에서 사람이 한다.
- 실제 서버를 띄운다면: VPS나 집 머신 준비, DNS, 방화벽(443), `account add`.
- 시험 기기 준비(화면 잠금 풀기, 원격 데스크톱 끊기): 작업 8, 12, 13, 16.
- 키체인 창과 로그인 항목 알림에 답하기(작업 12, 16).
- 실제 계정의 `pegboard approve`(지문 비교 뒤 y)와 사람 확인 10항목(작업 16): 약 1시간.
