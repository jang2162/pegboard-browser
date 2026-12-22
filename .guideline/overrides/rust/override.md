# rust 바꿈

## 린트는 `cargo clippy --workspace --tests` 로 돌린다

바꾸는 절: `rust/00-fmt-lint.md` 「코드를 쓴 뒤 `cargo fmt` 와 `cargo clippy` 를 돌린다 — 스타일을 손으로 맞추지 않는다」

코드를 고친 뒤 포매터와 린터를 돌리고, 린터 경고는 `#[allow]` 로 덮기 전에 코드를 고친다.

- **Why:** rustfmt 가 강제하는 들여쓰기·줄바꿈·`use` 정렬을 손으로 맞추면 다음 `cargo fmt` 에서 되돌려져 불필요한 diff 만 남는다. clippy 경고를 쌓아 두면 새 경고가 묻힌다.
- **How to apply:**
  ```bash
  cargo fmt --all                                   # 포맷 적용
  cargo fmt --all --check                           # 검사만 (적용하지 않고 diff 출력)
  cargo clippy --workspace --tests -- -D warnings   # 린트. 경고도 실패로 본다
  ```
  - `--workspace` 가 모든 멤버를 본다. 안 붙이면 현재 패키지만 검사된다.
  - `--tests` 가 라이브러리·바이너리와 시험 코드를 본다. 예제와 벤치는 보지 않는다(이 저장소에는 없다).
  - 린트 수준은 `Cargo.toml` 의 `[lints]` 와 `clippy.toml` 이 정본이다. 어느 린트를 끌 때는 코드 한 곳에 `#[allow(clippy::<린트>)]` 와 이유 주석을 둔다. `[lints]` 에서 크레이트 전체로 끄는 것은 팀이 그렇게 정했을 때만 한다 — 눈앞의 경고를 없애려고 하지 않는다.
