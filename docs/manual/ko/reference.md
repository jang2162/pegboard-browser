<!-- source: docs/manual/en/reference.md @ v156.0.8078.157-pb.5 -->
# 명령과 도구

명령, MCP 도구, 종료 코드, 파일 위치를 찾아봅니다. Pegboard를 이미 쓰고 있는 사람을 위한 문서입니다.

`pegboard <command> --help`는 명령 묶음마다 옵션을 출력합니다. 명령 앞에 `--json`을 주면 JSON 한 줄로 출력합니다.

## 명령

### 브라우저

| 명령 | 설명 |
| --- | --- |
| `pegboard browser start` | Pegboard를 열고 데몬이 답할 때까지 기다립니다 |
| `pegboard browser stop [--yes]` | 모든 창과 함께 Pegboard를 끕니다. `--yes`는 묻지 않습니다 |
| `pegboard browser status` | 실행 중인지, 버전, 세션 수를 보여 줍니다 |
| `pegboard browser list [--details]` | 이 맥의 브라우저와 계정의 릴레이를 보여 줍니다(카나리) |

### 세션과 파일

| 명령 | 설명 |
| --- | --- |
| `pegboard session create` | 세션을 만들고 핸들을 출력합니다 |
| `pegboard session list` | 열린 세션을 보여 줍니다. 토큰은 나오지 않습니다 |
| `pegboard session info <id>` | 세션과 정책을 보여 줍니다 |
| `pegboard session close <id> [--keep-tabs]` | 세션을 닫습니다. `--keep-tabs`는 탭을 그룹 없이 남깁니다 |
| `pegboard files list` | 세션이 받은 파일, 스크린샷, PDF를 보여 줍니다 |

`session create`의 옵션:

| 옵션 | 설명 |
| --- | --- |
| `--name <name>` | 세션을 알아볼 이름 |
| `--url <url>` | 첫 페이지 |
| `--profile <name>` | 에이전트 프로필. 기본은 `default` |
| `--browser <browser>` | `local`, 릴레이, `ssh://[user@]host[:port]`(카나리) |

`session create`와 `mcp`의 정책 옵션:

| 옵션 | 설명 |
| --- | --- |
| `--allow <class,...>` | `upload`나 `state`를 묻지 않고 실행하거나 `clipboard`를 엽니다 |
| `--deny <class,...>` | 분류를 묻지 않고 거부합니다 |
| `--allow-domain <domain,...>` | 이 도메인과 하위 도메인만 엽니다 |
| `--allow-private-network` | 사설망 주소를 엽니다 |
| `--no-localhost` | `localhost`를 닫습니다 |
| `--upload-dir <dir>` | 업로드할 파일이 있는 폴더 |
| `--no-expire` | 쉬는 세션을 닫지 않습니다 |
| `--record <network,console>` | 네트워크 요청이나 콘솔 메시지도 기록합니다 |

### 프로필

| 명령 | 설명 |
| --- | --- |
| `pegboard profile list` | 에이전트 프로필을 보여 줍니다 |
| `pegboard profile create <name>` | 에이전트 프로필을 만듭니다 |
| `pegboard profile open <name>` | 그 프로필의 창을 엽니다 |
| `pegboard profile delete <name>` | 세션이 쓰지 않는 프로필을 지웁니다 |

### 녹화

| 명령 | 설명 |
| --- | --- |
| `pegboard recording list` | 녹화를 보여 줍니다. `--session <id>`, `--failed`, `--kept`로 거릅니다 |
| `pegboard recording show <id>` | 동작 기록을 출력합니다 |
| `pegboard recording open <id>` | 재생 화면을 엽니다 |
| `pegboard recording keep <id>`, `unkeep <id>` | 녹화가 지워지지 않게 하거나, 그것을 되돌립니다 |
| `pegboard recording delete <id>` | 끝난 녹화를 지웁니다 |
| `pegboard recording prune [--dry-run]` | 보존 한도를 지금 적용합니다 |

`--json`을 주면 `recording list`는 `recordings`, `totalBytes`, `keptBytes`를 출력합니다. 거르는 옵션은 `recordings`만 바꿉니다.

### 원격 제어(카나리)

| 명령 | 설명 |
| --- | --- |
| `pegboard login --server <url>` | 계정에 들어갑니다. 첫 기기는 `--bootstrap <code>`를 더합니다 |
| `pegboard logout`, `pegboard whoami` | 계정에서 나오거나, 계정을 보여 줍니다 |
| `pegboard approve <code>` | 새 기기나 릴레이를 승인합니다. 터미널에서만 됩니다 |
| `pegboard device list`, `log`, `remove <device>` | 기기를 보여 주고, 계정 기록을 보여 주고, 기기를 뺍니다 |
| `pegboard relay enroll --server <url>` | 이 맥을 릴레이로 만듭니다 |
| `pegboard relay install`, `uninstall`, `run`, `status`, `forget` | 이 맥의 릴레이를 관리합니다 |
| `pegboard relay grant`, `ungrant <relay> <device> [--level <level>]` | 릴레이를 쓸 권한을 주거나 뺍니다 |
| `pegboard relay rename <relay> <name>`, `remove <relay>` | 릴레이의 이름을 바꾸거나 뺍니다 |

지금 쓰이는 권한은 `use`, `manage`, `recording-read`, `confirm`이고, 카나리 `156.0.8078.157-pb.6`부터는 `screen-view`와 `screen-input`도 쓰입니다. `credential-provide`는 아직 어느 릴리스에도 없는 기능을 위한 자리입니다.

## 브라우저 명령

그 밖의 명령은 `PEGBOARD_SESSION`이 가리키는 세션에서 실행됩니다. Pegboard는 명령을 내장된 [agent-browser](https://github.com/vercel-labs/agent-browser) 0.42.0에 넘깁니다. 허용되는 명령은 아래뿐입니다.

| 목적 | 명령 |
| --- | --- |
| 이동 | `open`, `back`, `forward`, `reload`, `frame` |
| 읽기 | `snapshot`, `get`, `is`, `screenshot`, `pdf`, `highlight` |
| 조작 | `click`, `dblclick`, `hover`, `focus`, `check`, `uncheck`, `select`, `drag`, `mouse`, `find`, `dialog` |
| 입력 | `fill`, `type`, `press`, `keyboard` |
| 스크롤과 기다리기 | `scroll`, `scrollintoview`, `wait` |
| 탭 | `tab`, `tab list`, `tab new`, `tab close` |
| 스크립트와 파일 | `eval`, `upload` |
| 상태 | `cookies`, `cookies get`, `cookies set`, `storage local`, `storage session` |
| 진단 | `console`, `errors`, `network requests`, `vitals`, `a11y`, `set viewport` |

페이지 주소는 `http:`, `https:`, `data:`, `about:blank`만 됩니다. `file:`이나 `chrome:` 같은 다른 주소는 거부됩니다.

## MCP 도구

| 묶음 | 도구 | 언제 있나 |
| --- | --- | --- |
| 세션 | `pegboard_session_create`, `_list`, `_info`, `_close` | 늘 |
| 녹화 | `pegboard_recording_list`, `_get` | 늘 |
| 파일과 브라우저 | `pegboard_files_list`, `pegboard_browser_status` | 늘 |
| 브라우저 동작 | `pegboard_open`, `pegboard_snapshot`, `pegboard_click`과 다른 명령마다 하나씩 | `--tools`에 따라 |
| 운영자 | `pegboard_profile_list`, `_create`, `_delete`, `pegboard_browser_stop`, `pegboard_recording_keep`, `_delete` | `--operator`에서만 |

페이지에서 온 글은 무작위 값이 든 `AGENT_BROWSER_PAGE_CONTENT` 표시 사이에 담겨 나옵니다. 그래서 에이전트가 Pegboard 자신의 글과 구별할 수 있습니다.

## 종료 코드

| 코드 | 뜻 |
| --- | --- |
| `0` | 성공 |
| `1` | 명령이 실패했거나 정책이 거부했습니다 |
| `2` | 사용법이 틀렸거나 Pegboard가 허용하지 않는 명령입니다 |
| `3` | Pegboard가 실행 중이 아닙니다 |

## 한도

| 대상 | 한도 |
| --- | --- |
| 요청에 답하는 시간 | 60초 |
| 쉬는 세션 | 1시간 |
| MCP 서버 하나의 세션 | 16개 |
| 받은 파일 하나 | 200 MiB, 세션 합계 1 GiB |
| 묻는 업로드 한 번의 파일 | 16개, 하나에 200 MiB |
| MCP로 돌려주는 스크린샷 | 5 MiB |

## 파일

| 경로 | 내용 |
| --- | --- |
| `~/Library/Application Support/Pegboard` | 브라우저 데이터: 내 프로필과 에이전트 프로필 |
| `~/Library/Application Support/Pegboard Agent` | Pegboard 홈: 설정, 녹화, 세션 파일, `daemon.log` |

다음: [문제 해결](troubleshooting.md)
