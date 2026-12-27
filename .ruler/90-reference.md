# 작업별로 읽을 문서

| 언제 | 읽을 문서 |
| --- | --- |
| 세션·프록시·정책·녹화·릴레이의 설계를 파악하거나 바꿀 때 | `docs/architecture.md` |
| 다음에 할 일이나 단계의 범위를 정할 때 | `docs/roadmap.md`, 그 단계의 `docs/plans/*-design.md` 와 계획 |
| 진행 중인 단계를 구현할 때 | 그 계획의 「Global Constraints」 |
| CLI 명령·MCP 도구·세션 정책·`config.toml` 의 동작을 확인하거나 바꿀 때 | `docs/manual/en/reference.md`, `docs/manual/en/configuration.md` |
| 세션이나 녹화가 막지 못하는 것, 알려진 한계를 확인하거나 더할 때 | `docs/guides/known-limits.md` |
| 시험 묶음과 시험용 환경 변수를 고를 때, 순정 Chrome 구성으로 돌릴 때 | `docs/guides/development.md` |
| Chromium 을 빌드하거나, 패치를 고치거나, Chromium 판을 올릴 때 | `browser/README.md` |
| 화면을 찍어 Capturebound 에 올리거나, 캡처 스크립트(`browser/webui/test/captures.mjs`)나 `capturebound.yaml` 을 고칠 때 | `docs/guides/captures.md` |
| 앱을 서명·공증하거나 릴리스할 때 | `browser/release/README.md` |
| 서버 이미지·compose·`.env.example` 을 고칠 때 | `docs/self-hosting.md`(확인은 `scripts/compose-e2e.sh`) |
| 브라우저나 macOS 의 동작을 가정하기 전에 | `docs/spike-findings.md` |
