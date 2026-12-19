# pegboard-browser 에이전트 지침

AI 에이전트가 사람의 브라우저 데이터와 섞이지 않는 세션 안에서만 탭을 조작하게 하는 도구다. Rust 데몬·CLI·MCP, Chromium 포크(`Pegboard.app`), 원격 제어용 자체 호스팅 서버로 이뤄진다. 이 파일은 **이 저장소만의 규칙**을 담고, 공용 규칙은 받은 스택(`.guideline/`)이 갖는다.

## 구조

| 경로 | 내용 |
| --- | --- |
| `crates/pegboard-core`, `crates/pegboard-cli` | 데몬의 세션·프록시·정책·녹화와, CLI·MCP(`pegboard`) |
| `crates/pegboard-remote`, `crates/pegboard-tunnel`, `crates/pegboard-protocol` | 릴레이와 서버 클라이언트, 신원·계정 기록·종단 간 채널(I/O 없음), 공용 프로토콜 |
| `crates/pegboard-server`, `server/`, `compose.yaml` | 자체 호스팅 서버와 그 이미지·Caddy·compose |
| `crates/pegboard-testkit` | 원격 제어 크레이트의 시험 도구 |
| `browser/` | Chromium 포크: 판 고정, 패치, 새 소스(`pegboard/`), 빌드·릴리스 스크립트. Chromium 소스는 넣지 않는다 |
| `extension/bridge` | 순정 Chrome 구성에서 쓰는 브리지 확장 |
| `spikes/` | 검증 실험. 제품 코드가 아니다 |

## 명령

```bash
cargo build --release                                   # target/release/pegboard
cargo test --workspace                                  # 브라우저 없이 도는 시험
cargo fmt --all --check
cargo clippy --workspace --tests -- -D warnings
bash browser/scripts/test_release.sh                    # 고친 스크립트의 시험. test_*.sh 는 bash, test_*.py 는 python3
```

## 지킬 것

- **개발 기기에서 브라우저를 켜지 않는다.** `#[ignore]` 시험은 실제 브라우저를 띄운다. 시험 기기의 GUI 세션에서 `browser/scripts/remote-test.sh` 로 돌리고, SSH 로 직접 띄우지 않는다. `browser` 스택의 「로그인된 브라우저에 붙는다」 는 Pegboard 시험에 쓰지 않는다: 시험은 임시 `PEGBOARD_HOME` 과 `--use-mock-keychain` 으로 돈다.
- **사람의 승인을 대신하지 않는다.** 키체인 창, 공증 프로필과 업데이트 키, 실제 기기의 `pegboard approve`, 릴리스 게시는 사람이 하거나 사람이 허락한 뒤에만 한다. 낸 릴리스는 되돌릴 수 없다.
- **격리를 약하게 만들지 않는다.** 에이전트가 사람 프로필이나 다른 세션에 닿는 것, 녹화에 비밀번호가 평문으로 남는 것은 실패다(`docs/architecture.md` 1절). 격리 시험 묶음(`e2e_isolation`, `e2e_mcp_isolation`)은 모든 단계에서 유지한다.
- **비밀 값은 로그·감사·오류·녹화에 남기지 않는다.** 암호는 크레이트를 조립만 하고 AEAD·논스·키 유도를 직접 짜지 않는다.
- **저장소에 쓰지 않는 것:** 서버 주소와 도메인, 인증서와 키, 홈 디렉터리 경로, 사용자·기기 이름, 시험 기기의 SSH 대상. 문서와 시험에는 `pegboard.example.invalid`, 「개발 기기」, 「시험 기기」 를 쓴다. 기기 값은 `target/dev.env` 와 `.env` 에만 둔다.
- **업스트림 패치는 작게 유지한다.** 새 코드는 업스트림 파일이 아니라 `//pegboard` 에 둔다. 패치는 Chromium 트리의 커밋에서 고치고 `export.sh` 로 `browser/patches/`·`browser/pegboard/` 에 되돌려 쓴다. 줄 수는 `budget.sh` 로 잰다.
- **Chromium 빌드는 `build.sh` 로 한 번에 하나, 동시 작업 8개까지.** 몇 시간 걸리므로 떼어 돌린다.
- 의존성을 더하거나 판을 바꾸면 `THIRD_PARTY.md` 도 고친다.
- 문서는 한국어, 코드의 식별자·주석과 CLI 메시지는 영어로 쓴다. 커밋 메시지는 영어 `<type>(<scope>): <요약>` 이다.

## 작업별로 읽을 문서

| 언제 | 읽을 문서 |
| --- | --- |
| 세션·프록시·정책·녹화·릴레이의 설계를 파악하거나 바꿀 때 | `docs/architecture.md` |
| 다음에 할 일이나 단계의 범위를 정할 때 | `docs/roadmap.md`, 그 단계의 `docs/plans/*-design.md` 와 계획 |
| 진행 중인 단계를 구현할 때 | 그 계획의 「Global Constraints」 |
| CLI·MCP·세션 정책의 동작이나 알려진 한계를 확인할 때, 시험 묶음과 시험용 환경 변수를 고를 때 | `README.md` |
| Chromium 을 빌드하거나, 패치를 고치거나, Chromium 판을 올릴 때 | `browser/README.md` |
| 앱을 서명·공증하거나 릴리스할 때 | `browser/release/README.md` |
| 서버 이미지·compose·`.env.example` 을 고칠 때 | `docs/self-hosting.md`(확인은 `scripts/compose-e2e.sh`) |
| 브라우저나 macOS 의 동작을 가정하기 전에 | `docs/spike-findings.md` |
