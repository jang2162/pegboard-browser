<!-- source: docs/manual/en/configuration.md @ v156.0.8078.157-pb.5 -->
# 설정

설정 파일과 환경 변수를 찾아봅니다. Pegboard의 기본값을 바꾸는 사람을 위한 문서입니다.

두 파일은 Pegboard 홈인 `~/Library/Application Support/Pegboard Agent`에 있습니다. 직접 만들기 전에는 없고, 그때는 아래 기본값을 씁니다. 모르는 키는 오류입니다.

## config.toml

데몬이 시작할 때 이 파일을 읽습니다. 카나리 `156.0.8078.157-pb.5`부터는 실행 중에 바뀐 `[recording]`과 `[policy]`도 반영합니다. 안정판에서는 파일을 고친 뒤 브라우저를 다시 시작하세요.

```bash
pegboard browser stop
pegboard browser start
```

> [!NOTE]
> `pegboard browser stop`은 내 창을 포함해 모든 Pegboard 창을 닫습니다. 닫기 전에 먼저 묻습니다.

그 카나리 버전에서는 `chrome://pegboard`의 설정 화면에서도 두 표를 바꿀 수 있습니다.

### recording

| 키 | 타입 | 기본값 | 설명 |
| --- | --- | --- | --- |
| `max_age_days` | 정수, 1~3650 | `14` | 끝난 지 이 일수가 지난 녹화를 지웁니다 |
| `max_total_gb` | 수, 0.001 이상 | `5` | 전체가 이 크기를 넘으면 오래된 그림부터 지웁니다 |
| `max_per_recording_gb` | 수, 0.001 이상 | `1` | 녹화 하나가 이 크기를 넘으면 그림을 더 남기지 않습니다 |
| `screen_off_domains` | 호스트 이름이나 IP 주소의 목록 | `[]` | 이 사이트와 하위 도메인의 그림을 남기지 않습니다 |

1 GB는 10^9바이트입니다. 한글 도메인은 `xn--` 꼴로 쓰세요.

```toml
[recording]
max_age_days = 30
screen_off_domains = ["bank.example", "mail.example"]
```

`screen_off_domains`는 그림만 멈춥니다. 동작 기록과 방문한 페이지 목록은 계속 남습니다.

### policy

카나리 `156.0.8078.157-pb.5`부터 씁니다. 그 전 버전은 이 표가 있으면 시작하지 않습니다. 이 규칙은 세션 자신의 정책과 상관없이 이 맥의 모든 세션에 걸립니다.

| 키 | 타입 | 기본값 | 설명 |
| --- | --- | --- | --- |
| `deny` | 분류의 목록 | `[]` | 모든 세션에서 이 분류를 거부합니다 |
| `never_skip_confirm` | `upload`, `state`의 목록 | `[]` | `--allow`를 줘도 늘 묻습니다 |
| `force_no_localhost` | 불리언 | `false` | 모든 세션에서 `localhost`를 닫습니다 |
| `forbid_private_network` | 불리언 | `false` | `--allow-private-network`를 거절합니다 |
| `forbid_clipboard` | 불리언 | `false` | `--allow clipboard`를 거절합니다 |
| `require_allow_domain` | 불리언 | `false` | `--allow-domain`이 없는 세션을 거절합니다 |
| `forbid_record_extras` | `network`, `console`의 목록 | `[]` | `--record`의 이 값을 거절합니다 |

분류는 [세션이 할 수 있는 일 제한하기](how-to/limit-a-session.md#명령의-종류로-막기)에 있습니다.

### browser

| 키 | 타입 | 기본값 | 설명 |
| --- | --- | --- | --- |
| `kind` | `"fork"` 또는 `"stock"` | `Pegboard.app`이 설치돼 있으면 `"fork"` | `pegboard browser start`가 실행할 브라우저. `"stock"`은 개발용입니다 |

## relay.toml

릴레이인 맥에서 원격 세션의 한도를 정합니다. 릴레이가 시작할 때 읽습니다. 키는 `[remote]` 표에 넣으세요.

| 키 | 타입 | 기본값 | 설명 |
| --- | --- | --- | --- |
| `profiles` | 이름의 목록 | `["default"]` | 원격 세션이 쓸 수 있는 에이전트 프로필 |
| `deny` | 분류의 목록 | `["upload"]` | 늘 거부하는 분류 |
| `allow_skip_confirm` | `upload`, `state`의 목록 | `[]` | `--allow`로 묻지 않고 실행할 수 있는 분류 |
| `allow_clipboard` | 불리언 | `false` | 클립보드 세션을 허용합니다 |
| `allow_private_network` | 불리언 | `false` | 사설망 주소를 허용합니다 |
| `allow_localhost` | 불리언 | `false` | `localhost`를 허용합니다 |
| `upload_dirs` | 절대 경로의 목록 | `[]` | `--upload-dir`에 쓸 수 있는 폴더 |
| `max_sessions` | 정수 | `8` | 동시에 여는 원격 세션 수 |
| `require_allow_domain` | 불리언 | `false` | `--allow-domain`이 없는 세션을 거절합니다 |
| `allow_quit` | 불리언 | `true` | 기기가 이 브라우저를 끌 수 있습니다 |
| `allow_no_expire` | 불리언 | `false` | `--no-expire`를 허용합니다 |
| `allow_login_help` | 불리언 | `true` | 로그인 도움을 위한 자리입니다. 아직 어느 릴리스에도 없습니다 |
| `confirm_on_relay_screen` | 불리언 | `true` | 요청을 이 맥에도 보입니다. `false`는 아직 지원하지 않습니다 |

```toml
[remote]
profiles = ["default", "work"]
max_sessions = 4
require_allow_domain = true
```

바꾼 것을 적용하려면 `pegboard relay uninstall` 다음에 `pegboard relay install`을 실행하세요.

## 환경 변수

| 변수 | 설명 |
| --- | --- |
| `PEGBOARD_SESSION` | 브라우저 명령에 쓸 세션 핸들, 또는 `pegboard mcp`에 넘길 세션 |
| `PEGBOARD_BROWSER` | `--browser`의 기본값 |
| `PEGBOARD_HOME` | 다른 Pegboard 홈. 유닉스 소켓이 들어가므로 짧은 경로를 쓰세요 |
| `PEGBOARD_SSH_REMOTE_BIN` | `ssh://`에서 다른 맥의 `pegboard` 경로. `/Applications`에 없을 때 씁니다 |

다음: [명령과 도구](reference.md)
