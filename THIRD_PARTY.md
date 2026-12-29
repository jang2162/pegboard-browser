# 서드파티 소프트웨어

배포 앱(`Pegboard.app`)은 아래 둘을 함께 싣고, 그 고지를 `Contents/Resources/Notices/`에 둔다(`browser/release/notices.sh`). Chromium과 그 안의 제3자 코드의 고지는 앱의 `chrome://credits`에 있다(빌드가 만든다).

## agent-browser

- 버전: 0.42.0 (고정)
- 라이선스: Apache-2.0 (전문은 `vendor/agent-browser/LICENSE`, 받을 때 함께 내려받는다). 꾸러미 안의 다른 라이선스 파일(예: axe-core의 `LICENSE-axe-core.txt`, `LICENSE-axe-core-THIRD-PARTY.txt`)도 `vendor/agent-browser/licenses/`에 같은 경로로 받는다.
- 출처: https://registry.npmjs.org/agent-browser/-/agent-browser-0.42.0.tgz (npm 꾸러미 `agent-browser`의 `bin/agent-browser-darwin-arm64`)
- 받는 방법: `scripts/fetch-agent-browser.sh`. `vendor/agent-browser.lock`에 꾸러미(`.tgz`)와 실행 파일의 sha256을 한 줄씩 고정한다. 꾸러미는 풀기 전에 확인한다. 배포는 `--locked`로만 부르고, 그때 잠금 줄이 없으면 받은 값을 적지 않고 실패한다.

## Sparkle

- 버전: 2.10.1 (고정, `scripts/fetch-sparkle.sh`의 `SPARKLE_VERSION`)
- 라이선스: MIT와 그 안에 적힌 외부 라이선스들 (전문은 `vendor/sparkle/LICENSE`, 받을 때 함께 내려받는다)
- 출처: https://github.com/sparkle-project/Sparkle/releases/download/2.10.1/Sparkle-2.10.1.tar.xz
- 받는 방법: `scripts/fetch-sparkle.sh`. `vendor/sparkle.lock`에 압축 파일의 sha256 한 줄을 고정한다(깃허브 릴리스 페이지가 보이는 값과 같다). 잠금이 비어 있으면 값을 적고 실패한다(처음 고정은 사람이 보고 커밋한다). 앱에는 `Sparkle.framework`만 들어가고 `bin/`(`generate_keys`, `sign_update`)은 개발 기기에서만 쓴다.

## 4단계의 Rust 크레이트 (원격 제어)

`Cargo.lock`이 판을 고정한다. 암호는 아래 크레이트를 조립만 한다(직접 짠 AEAD, 논스, 키 유도가 없다).

| 크레이트 | 판 | 라이선스 | 쓰는 곳 | 감사·주의 |
|---|---|---|---|---|
| `snow` | 0.10 | Apache-2.0 OR MIT | Noise `IK`(종단 간 채널), `NNpsk0`(짝짓기) | 공개된 제3자 감사는 없다고 알려져 있다. RUSTSEC-2024-0011(0.9.4 이하)은 이 판과 무관 |
| `spake2` | 0.4 | MIT OR Apache-2.0 | 짝짓기 PAKE(Ed25519 군) | RustCrypto. 크레이트 문서가 "감사받지 않았다"고 밝힌다 |
| `ed25519-dalek` | 2.2 | BSD-3-Clause | 서명(서버 인증, 계정 기록) | dalek 계열은 2019년 Quarkslab 감사(curve25519-dalek). `verify_strict`만 쓴다 |
| `x25519-dalek` | 2.0 | BSD-3-Clause | Noise 정적 키의 공개 키 계산 | 위와 같다 |
| `sha2`, `hkdf` | 0.10, 0.12 | MIT OR Apache-2.0 | 해시, ID, 짝짓기 PSK 유도 | RustCrypto |
| `zeroize`, `subtle` | 1, 2.6 | Apache-2.0 OR MIT / BSD-3-Clause | 비밀 지우기, 상수 시간 비교 | |
| `security-framework` | 3 | MIT OR Apache-2.0 | macOS 키체인(구성원 키) | |
| `rustls`, `tokio-rustls` | 0.23, 0.26 | Apache-2.0 OR ISC OR MIT / MIT OR Apache-2.0 | 서버와 클라이언트의 TLS | 2020년 Cure53 감사. 암호 공급자는 `aws-lc-rs`(기본값, 양자 내성 키 교환). `ring` 공급자는 rustls가 더는 권하지 않는다 |
| `aws-lc-rs`, `aws-lc-sys` | 1 | ISC AND (Apache-2.0 OR ISC), 일부 OpenSSL | rustls의 암호 공급자 | AWS-LC(BoringSSL 계열), FIPS 검증 판이 따로 있다. C 코드를 함께 빌드한다 |
| `rustls-native-certs`, `rustls-pki-types` | 0.8, 1 | Apache-2.0 OR ISC OR MIT / MIT OR Apache-2.0 | OS의 루트 인증서, PEM 읽기 | |
| `axum`, `hyper`, `hyper-util`, `tower` | 0.8, 1, 0.1, 0.5 | MIT | 서버 HTTP와 웹소켓, 클라이언트 HTTP | |
| `rusqlite`(`bundled`) | 0.37 | MIT(SQLite는 퍼블릭 도메인) | 서버 저장소 | |
| `rcgen` | 0.14 | MIT OR Apache-2.0 | 시험 CA(시험에서만) | |

## 5단계의 Rust 크레이트 (계정 키, 동기화 설정)

| 크레이트 | 판 | 라이선스 | 쓰는 곳 | 감사·주의 |
|---|---|---|---|---|
| `hpke` | =0.15.2 | MIT OR Apache-2.0 | 계정 키를 구성원마다 감싸기(RFC 9180 base, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256, ChaCha20-Poly1305). 기능은 `alloc`, `x25519`, `chacha`, `getrandom`만(ML-KEM, NIST 곡선 끔) | 크레이트 README: 유료 감사는 없고, Cloudflare가 0.8을 내부 검토했다. 판을 `=`로 고정하고 RFC 9180 A.2.1 시험 벡터를 시험에 둔다. 안에서 `x25519-dalek` 3, `curve25519-dalek` 5, `hkdf` 0.13, `sha2` 0.11을 쓴다(4단계 판과 두 벌). MSRV 1.87 |
| `chacha20poly1305` | 0.11 | Apache-2.0 OR MIT | 동기화 설정 덩어리(XChaCha20-Poly1305, 무작위 24바이트 논스) | RustCrypto. 크레이트 README: NCC Group 감사 한 번, 큰 발견 없음(옛 판) |

계획은 "MIT/Apache-2.0만"이라 했지만 dalek 계열(`curve25519-dalek`, `ed25519-dalek`, `x25519-dalek`)과 `subtle`은 BSD-3-Clause다. `snow`와 `spake2`가 이미 `curve25519-dalek`에 기대므로 피할 길이 없고, BSD-3-Clause는 고지만 남기면 되는 허용형이라 받아들였다.

## `chrome://pegboard` 와 재생 화면의 React

`browser/pegboard/webui/resources/react/` 의 `ui_vendor.js` 와 `pilot.css` 에 아래 패키지의 코드가 묶여 있다. 판은 `browser/webui/pnpm-lock.yaml` 이 고정하고, 라이선스 전문은 같은 폴더의 `NOTICES.txt` 에 있다(빌드가 만든다). 앱에는 `Notices/Pegboard-webui.txt` 로 싣는다(`browser/release/notices.sh`). GN 인자 `pegboard_react_ui` 와 cargo feature `react-replay` 를 켜지 않은 앱과 실행 파일에는 이 코드가 들어가지 않는다.

| 패키지 | 판 | 라이선스 |
|---|---|---|
| `react`, `react-dom`(HTML 문자열을 다루는 코드를 뺐다: `browser/webui/build.mjs`) | 19.3.1 | MIT |
| `scheduler` | 0.28.0 | MIT |
| `@develma/ui`(아이콘은 lucide, ISC) | 0.12.0 | MIT |
| `react-aria`, `react-aria-components`, `react-stately` | 3.54.0, 1.23.0, 3.52.0 | Apache-2.0 |
| `@internationalized/number`, `@internationalized/string` | 3.6.10, 3.2.10 | Apache-2.0 |
| `use-sync-external-store` | 1.7.0 | MIT |
| `cva` | 1.0.0-beta.12 | Apache-2.0 |
| `clsx`, `tailwind-merge` | 2.1.1, 3.7.3 | MIT |

`pilot.css` 는 Tailwind CSS 4.3.5(MIT)가 만든 규칙을 담고 있다. 빌드와 시험에만 쓰는 것은 `esbuild`, `typescript`, `@playwright/test` 다. `capturebound` 와 `capturebound-mcp`(0.6.1, MIT)는 화면을 찍어 올릴 때만 쓰고 앱에 들어가지 않는다(`docs/guides/captures.md`).
