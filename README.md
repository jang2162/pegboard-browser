<picture>
  <source media="(prefers-color-scheme: dark)" srcset="browser/branding/source/logo-dark.svg">
  <img src="browser/branding/source/logo-light.svg" height="40" alt="Pegboard">
</picture>

# pegboard-browser

AI 에이전트가 브라우저를 쓰되, 사람이 쓰는 브라우저 데이터와 섞이지 않게 하는 도구다. 에이전트는 격리된 세션 안에서만 탭을 열고 조작한다. 사람은 같은 브라우저를 별도 프로필로 그대로 쓴다. 세션마다 CDP 프록시가 붙어 그 세션의 탭만 보이게 하고, 세션에서 한 동작은 비밀번호 같은 값을 가린 채 기록으로 남는다. 조작 엔진으로는 [agent-browser](https://github.com/vercel-labs/agent-browser) 0.42.0을 동봉해 그대로 쓴다.

설계는 [docs/architecture.md](docs/architecture.md), 단계별 계획은 [docs/roadmap.md](docs/roadmap.md).

## 상태

**2a단계(MCP와 세션 정책).** 1단계(로컬 MVP) 위에 `pegboard mcp`(MCP 서버), 세션 정책(동작 분류, 주소 규칙), 세션별 다운로드 폴더, 업로드, 클립보드 차단, 쉬는 세션 닫기를 더했다. 자동 시험은 끝났다(2026-11-14). 순정 Chrome for Testing 위에서 동작한다. 설치해서 쓰는 브라우저가 아니고, Chromium 포크는 3단계 계획이다. macOS(arm64)에서만 동작한다. 1단계의 손으로 하는 확인 9개(M1~M7, M8, M8b)는 2026-11-13에 수행했다([docs/phase1-manual-checks.md](docs/phase1-manual-checks.md)). 그때 다운로드 경로(M5) 하나가 기대와 달랐고(에이전트가 받은 파일이 `~/Downloads`에 저장됨) 2a에서 세션 폴더로 받게 고쳤다. 2a의 손으로 하는 확인은 [docs/phase2a-manual-checks.md](docs/phase2a-manual-checks.md)에 있다(아직 수행하지 않았다).

**2b단계(녹화와 재생).** 세션 탭의 화면, 탐색 기록, 사람 개입 가능성, 선택 기록(네트워크, 콘솔)을 남기고, 보존 정리와 `pegboard recording open`(재생 화면)을 더했다(아래 "녹화"). 자동 시험은 끝났다(2026-11-18). 손으로 하는 확인은 [docs/phase2b-manual-checks.md](docs/phase2b-manual-checks.md)에 있다(아직 수행하지 않았다).

**3a단계(Chromium 포크 뼈대).** Chromium `156.0.8078.109`에 패치 넷을 얹은 `Pegboard.app`을 빌드할 수 있다(`browser/`). 앱을 켜면 앱이 `pegboard` 데몬을 자식으로 띄우고 DevTools를 파이프로 넘긴다. TCP 디버깅 포트는 열리지 않는다. 탭그룹과 에이전트 프로필은 확장 프로그램 대신 브라우저 안의 `Pegboard` CDP 도메인이 다룬다. 1~2단계의 실제 브라우저 시험 전체가 포크 구성과 순정 구성 양쪽에서 통과했다(2026-11-24, 알려진 실패 둘 제외. 그 둘은 3b 끝에 통과했다: 아래 "시험"). 순정 Chrome 구성은 개발·시험용으로 남는다.

**3b단계(브라우저 화면).** `upload`와 `state`(쿠키·저장소 쓰기)가 거부 대신 **사람에게 묻는다**(아래 "확인"). 포크에서는 그 세션의 에이전트 창에 브라우저 자체의 확인 창이 뜨고, 어느 구성에서든 코어 API(`confirm.*`)로 답할 수 있다. 에이전트 창은 짙은 호박색 테마와 창 제목 "Pegboard 에이전트"로 구분되고, 에이전트 프로필은 프로필 메뉴에 나오지 않는다. 구글 로그인과 내장 비밀번호 관리자는 기본으로 꺼져 있고, 메뉴와 설정의 제품 이름이 Pegboard이며 앱 아이콘이 생겼다. 데몬 다시 띄우기를 포기하면 알림이 뜬다. 실제 브라우저 시험 전체가 두 구성에서 통과했다(2026-11-25). 업스트림 손 패치는 3a와 같다(파일 15개, 120줄). 아직 개발용 빌드다: 임시 서명이고 설치 패키지와 자동 업데이트가 없다(3c). 사람이 직접 보는 확인은 [docs/plans/phase3b-notes/manual-check.md](docs/plans/phase3b-notes/manual-check.md)(2026-11-26에 수행했다. 확인 창의 기본 버튼과 잠금 모양이 보이지 않던 것은 3c 작업 11에서 고쳤다).

**3c단계(배포).** 서명·공증한 `Pegboard.app`을 깃허브 릴리스의 DMG로 설치하고, 앱이 Sparkle로 스스로 업데이트한다(채널 `stable`, `canary`). 첫 배포 빌드 `156.0.8078.109-pb.1`~`pb.3`을 2026-12-02에 냈고 `pb.3`이 첫 안정판이다. 사람이 고르는 업데이트와 종료 때 설치되는 자동 업데이트를 실제 피드로 왕복해 확인했다. 업스트림 손 패치는 파일 18개, 129줄(3c에서 +9줄: 도움말 화면의 업데이트 줄, 키체인 항목 이름). 배포는 CI가 아니라 개발 기기의 `browser/scripts/release.sh`로 한다([browser/release/README.md](browser/release/README.md)).

**3-3단계(내장 Pegboard 화면).** 포크에 브라우저 안의 `chrome://pegboard`가 생겼다(아래 "Pegboard 화면"): 지금 세션과 확인, 녹화 목록과 그 자리의 재생, 지난 결정, 녹화 설정. `recording open`은 포크에서 이 화면으로 열고 루프백 재생 서버를 띄우지 않는다. 사람 프로필에서만 열리고 데이터는 파이프로만 오간다. 업스트림 손 패치는 파일 27개, 203줄(3-3에서 +6줄: 확장 프로그램이 이 페이지를 열거나 찍지 못하게). 자동 시험은 끝났고(2026-12-04) 사람 확인은 [목록](docs/plans/phase3-3-notes/manual-check.md)만 있다(아직 안 함). 사이드 패널은 하지 않았다.

## 준비

- Rust (stable). `cargo build --release`로 `target/release/pegboard`를 만든다.
- agent-browser 0.42.0: `scripts/fetch-agent-browser.sh`가 npm 레지스트리에서 받아 `vendor/agent-browser/`에 두고 sha256을 확인한다. 라이선스는 [THIRD_PARTY.md](THIRD_PARTY.md).
- Chrome for Testing: `~/.agent-browser/browsers/chrome-*` 아래의 가장 새 것을 쓴다. 없으면 `vendor/agent-browser/agent-browser install`로 받거나, 실행 파일 경로를 `PEGBOARD_CHROME`에 준다.

```bash
cargo build --release
scripts/fetch-agent-browser.sh
export PATH="$PWD/target/release:$PATH"
```

데이터는 `~/Library/Application Support/Pegboard Agent`에 쌓인다(3c 전에는 `.../Pegboard`였고 처음 켤 때 옮겨진다). 다른 곳을 쓰려면 `PEGBOARD_HOME`을 지정한다(소켓 경로 길이 때문에 짧아야 한다).

## 설치 (Pegboard.app)

macOS 13 이상, Apple 실리콘(arm64)만 지원한다.

1. 이 저장소의 깃허브 릴리스(Releases)에서 "Latest" 릴리스의 `Pegboard-<버전>.dmg`를 브라우저로 받는다. 버전은 `<Chromium 버전>-pb.<N>`이다.
2. DMG를 열어 `Pegboard`를 `Applications`로 끌어다 놓고 DMG를 꺼낸다. **DMG 안에서 바로 켜지 않는다**: 그러면 macOS가 임시 경로에서 돌려(App Translocation) 업데이트가 되지 않는다.
3. 응용 프로그램 폴더에서 켠다. "인터넷에서 다운로드한 앱" 확인이 한 번 뜬다(Developer ID 서명, Apple 공증).

**CLI를 `PATH`에.** CLI는 앱 안에 있다. 셸이 이미 보는 디렉터리에 심볼릭 링크를 건다(sudo가 필요 없는 곳이면 아무 데나):

```bash
mkdir -p ~/.local/bin
ln -s /Applications/Pegboard.app/Contents/Helpers/pegboard ~/.local/bin/pegboard   # ~/.local/bin이 PATH에 있어야 한다
pegboard --version          # pegboard 156.0.8078.109-pb.<N>
pegboard browser status     # 앱이 켜져 있으면 daemon 156.0.8078.109-pb.<N>
```

링크라서 앱이 업데이트되면 CLI도 같이 바뀐다(데몬과 판이 어긋나지 않는다). MCP 클라이언트 설정의 `command`에는 `PATH`를 보지 않는 클라이언트가 많으므로 절대 경로 `/Applications/Pegboard.app/Contents/Helpers/pegboard`를 쓴다(아래 "MCP").

**업데이트.** 앱이 하루에 한 번(그리고 켤 때) 업데이트를 확인해 조용히 내려받고, 앱을 끌 때(Cmd-Q) 설치한다. 다음에 켜면 새 판이고 열려 있던 탭이 복원된다. 바로 받으려면 앱 메뉴 **Pegboard → 업데이트 확인…**에서 "설치 후 다시 시작"을 누른다. 업데이트는 개발자의 업데이트 키(EdDSA)로 서명된 것만 받고, 더 낮은 판으로 내려가지 않는다.

**채널.** 앱 메뉴 **Pegboard → 업데이트 채널**에서 고른다. **안정**(기본)은 안정판만, **카나리**는 먼저 나오는 시험판(깃허브의 "Pre-release")까지 받는다. 카나리에서 안정으로 바꾸면 더 높은 안정판이 나올 때까지 지금 판에 머문다(내려가지 않는다).

**키체인.** 처음 켜면 쿠키·비밀번호 암호화 키를 키체인 항목 `Pegboard Safe Storage`(계정 `Pegboard`)에 만든다. 새로 만들 때는 묻지 않는다. 직접 빌드한 개발 빌드(임시 서명)를 이 Mac에서 켠 적이 있으면 그 항목은 개발 빌드의 것이라, 배포 앱을 처음 켤 때 한 번 "Pegboard Safe Storage에 접근하려고 합니다" 창이 뜬다. 로그인 키체인 암호를 넣고 **항상 허용**을 누르면 그 뒤로는(업데이트 뒤에도) 묻지 않는다. 답할 때까지 모든 HTTP 요청이 멈춘다.

**데이터 위치.** 브라우저 데이터(사람과 에이전트 프로필)는 `~/Library/Application Support/Pegboard`, pegboard 데이터(세션, 녹화, 설정 `config.toml`, `daemon.log`, 소켓)는 `~/Library/Application Support/Pegboard Agent`에 있다. 3c 전의 pegboard가 브라우저 데이터 디렉터리에 둔 것은 처음 켤 때 새 위치로 옮겨지고, 옛 자리에 `pegboard-home-moved.txt`가 남는다.

**지우기.** Pegboard를 끄고 `/Applications/Pegboard.app`, 위 두 디렉터리, `~/.local/bin/pegboard` 링크, 키체인의 `Pegboard Safe Storage` 항목을 지운다.

## 포크 모드 (Pegboard.app)

설치해서 쓰려면 위 "설치". 아래는 직접 빌드하는 개발용 구성이다. Chromium을 받아 패치를 얹고 빌드하는 방법은 [browser/README.md](browser/README.md), 배포 빌드와 릴리스는 [browser/release/README.md](browser/release/README.md). 디스크 100GB 이상, Xcode와 Metal 도구 모음이 있어야 하고, 빈 상태 빌드는 동시 작업 8개로 2시간 반 안팎이다.

```bash
browser/scripts/fetch.sh <src>                            # Chromium 소스 받기 (<src>는 .../chromium/src)
browser/scripts/apply.sh <src>                            # 패치 얹기
browser/scripts/build.sh <src>                            # <src>/out/Pegboard/Pegboard.app
browser/scripts/package-dev.sh <src> ~/Applications/Pegboard.app   # pegboard와 agent-browser를 넣고 임시 서명
```

- `package-dev.sh`는 이 저장소의 `pegboard`를 배포용으로 빌드해 `Contents/Helpers/pegboard`에, agent-browser를 `Contents/Helpers/agent-browser`에 넣는다. Rust만 고쳤으면 Chromium을 다시 빌드하지 않고 이것만 다시 돌린다.
- 켜기: Dock이나 Finder, `open -a Pegboard`, 또는 `pegboard browser start`(앱이 `/Applications`나 `~/Applications`에 있으면 기본이 포크다. 아래 "설정"의 `[browser] kind`). 브라우저 데이터는 `~/Library/Application Support/Pegboard`, pegboard 데이터는 `.../Pegboard Agent`에 있다.
- 앱이 켜지면 데몬(`pegboard daemon --cdp-pipe`)이 따라 뜬다. CLI와 MCP는 순정 모드와 똑같이 쓴다. CLI는 앱 안의 `Contents/Helpers/pegboard`를 쓰거나 같은 판으로 빌드한 것을 쓴다(데몬과 판이 다르면 세션 만들기가 거부될 수 있다).
- 데몬이 죽으면 앱이 1초 뒤 다시 띄운다. 1분 안에 3번까지이고, 넘으면 다시 띄우지 않고 사람 창에 알림 "Pegboard 에이전트 데몬이 멈췄습니다"를 띄운다(초점을 가져가지 않는다). **다시 시작**을 누르면 횟수를 비우고 데몬을 띄운다. 닫기를 누르면 브라우저를 다시 켤 때까지 데몬 없이 간다. 다른 데몬(순정 모드 데몬 등)이 이미 같은 홈을 쥐고 있으면 앱의 데몬은 종료 코드 4로 끝나고 다시 띄우지 않는다.
- 새 데몬은 시작할 때 에이전트 프로필에 남은 탭을 닫고 이전 세션의 녹화를 마감한다. 세션은 이어지지 않으므로 에이전트는 세션을 다시 만든다.
- 브라우저를 끄면(Cmd-Q, `pegboard browser stop`) 데몬은 파이프가 끝난 것을 보고 세션을 정리한 뒤 끝난다. 5초 안에 끝나지 않으면 브라우저가 `SIGTERM`을, 다시 3초 뒤 `SIGKILL`을 보낸다.
- 에이전트 프로필은 디렉터리 이름이 `PegboardAgent` 또는 `PegboardAgent-`로 시작하는 프로필이다. 그 밖의 모든 프로필(사람이 더 만든 프로필 포함)은 사람 것이고, 브라우저의 `Pegboard` 도메인이 그 컨텍스트와 탭을 거부한다.
- 에이전트 프로필의 창은 짙은 호박색 테마이고 제목이 "Pegboard 에이전트"다(창 메뉴, Mission Control). 에이전트 프로필은 프로필 메뉴와 프로필 선택 화면에 나오지 않고, 그 때문에 시작할 때 선택 화면이 뜨지 않는다(사람 프로필이 둘 이상이면 업스트림대로 뜬다). 지난번에 열려 있던 에이전트 창은 다시 열리지 않고, 다른 앱에서 연 링크는 사람 프로필에서 열린다.
- 구글 로그인 허용, 비밀번호 저장 제안, 자동 로그인, 패스키 저장은 모든 프로필에서 기본으로 꺼져 있다. 기본값만 바꾼 것이라 설정에서 다시 켤 수 있다. 비밀번호는 Bitwarden 같은 확장으로 관리한다.
- **키체인**: 브라우저는 키체인 항목 `Pegboard Safe Storage`(계정 `Pegboard`)를 쓴다(3c 전에는 다른 Chromium 이름 브라우저와 같은 `Chromium Safe Storage`였다). 항목을 새로 만들 때는 묻지 않고, 다른 서명의 앱이 만든 항목을 처음 읽을 때 한 번 묻는다(임시 서명한 개발 빌드는 다시 서명할 때마다 다른 앱이다). 답할 때까지 모든 HTTP 요청이 멈춘다(에이전트 세션의 탐색도). 사람이 화면 앞에서 "항상 허용"으로 답한다. 시험은 `--use-mock-keychain`으로 피한다.
- 시험·개발용으로 데몬이 포크를 직접 띄우는 구성도 있다: `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>`(아래 "시험").

## 빠른 시작

### CLI

```bash
pegboard browser start                                   # 브라우저와 pegboard 데몬 시작
pegboard session create --name "조사" --url https://example.com
```

`session create`는 첫 줄에 세션 핸들 `<id>.<토큰>`을 찍는다. 이 핸들이 그 세션의 열쇠다. 명령줄 인자는 같은 사용자의 `ps`에 보이므로 환경변수로 넘긴다.

```bash
export PEGBOARD_SESSION='s_xxxxxxxx.yyyyyyyyyyyyyyyyyyyyyyyyyy'   # 위에서 찍힌 핸들

pegboard snapshot -i          # 접근성 트리와 요소 ref
pegboard click @e1            # ref로 클릭
pegboard get url
pegboard eval "document.title"

pegboard files list           # 세션 파일 디렉터리의 파일 (받은 파일, 스크린숏)
pegboard session info "$PEGBOARD_SESSION"   # 세션과 정책
pegboard session list         # 세션 목록 (토큰은 나오지 않는다)
pegboard recording list       # 녹화 목록 (크기, 화면, keep, 실패 수; --session, --failed, --kept)
pegboard recording show <기록 id>     # 동작 기록 (텍스트)
pegboard recording open <기록 id>     # 포크: 사람 창의 Pegboard 화면에서, 순정: 기본 브라우저로 (링크는 30분)
pegboard recording keep <기록 id>     # 보존 정리에서 빼기 (unkeep으로 되돌림)
pegboard recording delete <기록 id>   # 진행 중인 녹화는 recording_running
pegboard recording prune --dry-run    # 지금 정리하면 지울 것

pegboard session close "$PEGBOARD_SESSION"   # 탭을 닫고 기록을 마감한다
pegboard browser stop          # 포크(Pegboard.app)면 브라우저 전체를 끈다: 터미널에서 확인을 받고, 아니면 --yes
```

`recording list --json`은 배열이 아니라 객체다: `{"recordings": [...], "totalBytes": …, "keptBytes": …}`. `--session`, `--failed`, `--kept`는 `recordings`만 거르고, `totalBytes`와 `keptBytes`는 거르지 않은 전체 녹화의 크기다.

`--session <핸들>` 플래그로도 줄 수 있지만 `ps`에 노출되므로 권하지 않는다. 핸들이 없으면 종료 코드 2, 틀린 핸들이면 `session_not_found`와 종료 코드 1이다. 종료 코드: 0 성공, 1 명령 실패(정책 거부 `policy_denied` 포함), 2 사용법 오류나 거부된 명령(프로필 설정 충돌 `profile_policy_conflict` 포함), 3 pegboard가 떠 있지 않음.

### MCP

MCP 클라이언트 설정에 `pegboard mcp`를 stdio 서버로 넣는다. `args`의 옵션이 그 서버가 만드는 모든 세션의 정책이다(아래 "세션 정책"). `pegboard`가 `PATH`에 없으면 `command`에 절대 경로를 쓴다(설치한 앱이면 `/Applications/Pegboard.app/Contents/Helpers/pegboard`).

```json
{
  "mcpServers": {
    "pegboard": {
      "command": "pegboard",
      "args": ["mcp", "--allow-domain", "example.com"]
    }
  }
}
```

데몬이 떠 있지 않으면 `pegboard mcp`가 띄운다. 설정하기 전에 손으로 확인하려면(세션 하나를 만들고, 입력이 끝나면 그 세션을 닫고 끝난다):

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"pegboard_session_create","arguments":{"url":"https://example.com"}}}' | pegboard mcp --allow-domain example.com
```

- 에이전트는 `pegboard_session_create`로 세션을 만들고, 받은 세션 ID(`s_xxxxxxxx`)를 다른 도구의 `sessionId`에 준다. 토큰은 MCP 서버 프로세스만 쥐고 도구 결과에는 나오지 않는다.
- 기본 모드의 서버는 자기가 만들었거나 넘겨받은 세션만 보고 다룬다. 사람이 CLI로 만든 세션을 넘기려면 서버를 띄울 때 환경 변수 `PEGBOARD_SESSION`에 핸들을 준다(클라이언트 설정의 `env`). 넘겨받은 세션은 그 세션의 정책을 그대로 쓴다.
- 서버가 끝나면(stdin이 닫히거나 SIGTERM, SIGINT, SIGHUP) 자기가 만든 세션을 닫는다. 넘겨받은 세션은 닫지 않는다. 한 서버가 동시에 열어 둘 수 있는 세션은 16개다.
- 도구: 관리 도구(`pegboard_session_*`, `pegboard_recording_*`, `pegboard_files_list`, `pegboard_browser_status`)와, 허용 명령 문법의 첫 단어마다 하나씩인 브라우저 동작 도구(`pegboard_open`, `pegboard_snapshot`, `pegboard_click`, `pegboard_tab` 등). `--tools`로 동작 도구 묶음을 고른다: `core`(페이지 동작), `tabs`(`tab`), `state`(`cookies`, `storage`), `network`(`network`, `console`, `errors`, `vitals`, `a11y`), `all`. 기본은 `core,tabs`.
- 동작 도구는 인자를 CLI와 같은 명령줄로 바꿔 데몬에 보낸다. 허용목록 검사, 정책, 주소 규칙, 동작 기록이 CLI와 같다. 페이지에서 온 글은 결과에서 `--- AGENT_BROWSER_PAGE_CONTENT nonce=<난수> ---`와 `--- END_AGENT_BROWSER_PAGE_CONTENT nonce=<난수> ---` 사이에 들어간다(난수는 결과마다 pegboard가 새로 고른다). `pegboard_screenshot`은 그림도 돌려준다(5 MiB까지).
- `--operator`로 띄운 서버는 모든 세션을 보고, 닫고, 기록을 읽고, 프로필을 만들고 지우고, 브라우저를 끌 수 있으며, 세션을 만들 때 `policy` 인자로 정책을 줄 수 있다. 그래도 조종은 자기가 만들었거나 넘겨받은 세션만 한다(토큰이 필요하다). 에이전트에게 주는 설정에는 넣지 않는다.

## 세션과 프로필

- 세션은 에이전트 프로필의 창에 만든 탭그룹 하나다. 세션의 명령은 그 탭그룹의 탭에만 닿는다. 다른 세션의 탭과 사람 프로필의 탭은 목록에도 나타나지 않고 타깃 ID로 지정해도 닿지 않는다.
- 사람의 프로필(순정 모드는 `Default`, 포크는 에이전트 프로필이 아닌 모든 프로필)과 에이전트 프로필은 쿠키, 저장소, 설정이 나뉜다. 에이전트가 만든 탭은 항상 에이전트 프로필에 열린다.
- 같은 프로필의 세션끼리는 쿠키와 저장소를 공유한다(의도한 동작). 세션 사이는 탭 수준 격리다. 데이터까지 나누려면 프로필을 나눈다.

```bash
pegboard profile create work
pegboard session create --name 업무 --profile work     # 기본 프로필과 로그인 상태가 섞이지 않는다
pegboard profile list
pegboard profile delete work                            # 열린 세션이 있으면 거부된다
```

- 세션에서 쓸 수 있는 agent-browser 명령은 허용목록(`crates/pegboard-core/src/argv.rs`)에 있는 것뿐이다. 목록 밖의 명령, 연결을 바꾸는 플래그(`--cdp`, `--profile`, `--auto-connect` 등), 다른 세션을 가리키는 인자는 종료 코드 2로 거부된다. 거부된 시도도 기록에 남는다(인자는 가려진다).
- 열 수 있는 주소는 http(s), `data:`, `about:blank`뿐이다. `file:`, `chrome:` 같은 다른 스킴은 거부된다.
- 마지막 명령(실행 중이면 그 끝) 뒤 1시간 동안 명령이 없는 세션은 닫힌다(기록은 마감되고 탭과 파일은 지워진다). `--no-expire`로 만든 세션은 닫히지 않는다.

## 세션 정책

세션마다 정책 하나가 붙는다. 세션을 만들 때 정해지고 바뀌지 않는다. 판정은 데몬이 한다. 정책을 주는 곳은 `pegboard session create`의 옵션, `pegboard mcp`의 옵션(그 서버가 만드는 모든 세션), `--operator` 서버의 `pegboard_session_create`의 `policy` 인자다. 기본 모드 MCP 서버의 도구로는 정책을 주거나 바꿀 수 없다. 옵션 이름은 `session create`와 `mcp`가 같다.

| 옵션 | 뜻 | 기본 |
|---|---|---|
| `--allow <분류,...>` | `upload`, `state`를 묻지 않고 허용한다. 기본이 거부인 `clipboard`를 연다 | 없음 |
| `--deny <분류,...>` | 분류를 묻지 않고 거부한다(예: `eval`, `download`, `upload`, `state`) | 없음 |
| `--allow-domain <도메인,...>` | 주소 허용목록. 목록의 도메인과 하위 도메인만 열린다(루프백도 목록에 있어야 열린다) | 목록 없음 |
| `--allow-private-network` | 사설망 주소(RFC 1918, 링크 로컬, CGNAT, IPv6 ULA)를 연다 | 닫힘 |
| `--no-localhost` | localhost와 루프백 주소를 닫는다(허용목록에 있어도) | 열림 |
| `--upload-dir <폴더>` | 업로드할 파일이 있는 폴더(절대 경로. pegboard 데이터 디렉터리와 겹치면 거부). `--allow upload`에는 꼭 있어야 하고, 묻는 세션에서는 파일을 그 폴더의 맨 이름으로만 고르게 묶는다 | 없음 |
| `--no-expire` | 쉬어도 1시간 뒤에 닫지 않는다 | 닫음 |
| `--record <network,console>` | 녹화에 네트워크 요청(`network.jsonl`: 방법, 주소, 상태, 크기, 시간, 오류만. 헤더와 본문은 남기지 않는다)과 콘솔 메시지·페이지 오류(`console.jsonl`)를 더한다. **콘솔 기록에는 비밀이 들어갈 수 있다**(아래 "알려진 한계"의 녹화). 세션마다 정하며 프로필에 고정되지 않는다 | 끔 |

| 동작 분류 | 기본 | 예 |
|---|---|---|
| `navigate`, `click`, `fill`, `snapshot`, `scroll`, `wait`, `read`, `get`, `interact` | 허용 | `open`, `click`, `fill`, `snapshot`, `get`, `tab`, `cookies`(읽기) |
| `eval` | 허용 | `eval`, `wait --fn` |
| `download` | 허용, 세션 파일 디렉터리로만 | 페이지에서 시작된 다운로드 |
| `upload` | **묻기** (`--allow upload --upload-dir`이면 묻지 않고 허용, `--deny upload`면 거부) | `upload <선택자> <파일>...` |
| `state` | **묻기** (`--allow state`면 묻지 않고 허용, `--deny state`면 거부) | `cookies set`, `storage local set`, `storage session clear` |
| `clipboard` | 거부 | 페이지의 복사·잘라내기·붙여넣기, `navigator.clipboard`, `press Control+c` 같은 키 |

- 분류는 명령마다 붙는다. `eval`이 허용된 세션에서는 스크립트로 쿠키와 저장소를 쓰고(`document.cookie`, `localStorage`) 다른 주소로 탐색할 수 있다(주소 규칙은 그대로 적용된다). `state`를 거부하거나 `navigate`를 `--deny`해도 스크립트로 하는 같은 일은 막히지 않는다. 막으려면 `--deny eval`도 준다.

- 거부된 명령은 `policy_denied`와 함께 어떤 분류가 막혔는지, 사람이 어떤 옵션으로 열 수 있는지를 알려 준다.
- pegboard 자신의 포트(브라우저 디버깅 포트, 세션 프록시)로 가는 HTTP 요청은 어떤 정책에서도 요청 가드가 거부한다. CSP가 붙지 않는 문서(`data:`, `about:blank`, 정책이 허용한 로컬 주소의 문서)에서 연 웹소켓은 가드를 거치지 않고, 세션 프록시의 베어러 토큰과 Chrome 디버깅 포트의 Origin 검사가 막는다. 자세한 주소 규칙과 닿지 않는 곳은 아래 "알려진 한계"의 주소 규칙 항목.
- 클립보드 허용 여부와 주소 정책(`--allow-domain`, `--allow-private-network`, `--no-localhost`)은 프로필 단위로만 걸린다. 그 프로필에 열린 세션이 있는 동안 첫 세션의 값으로 고정되고, 다른 값을 원하는 세션은 `profile_policy_conflict`로 거부된다. 다른 값이 필요하면 다른 프로필(`--profile`)을 쓴다.
- 묻지 않는 업로드(`--allow upload`)는 `--upload-dir`이 있어야 한다(없으면 세션을 만들 때 거부된다). 파일은 맨 파일 이름으로만 고르며, `--upload-dir` 폴더에서 먼저 찾고 거기 없으면 세션 파일 디렉터리(받은 파일, 스크린샷)에서 찾는다. 경로, 심볼릭 링크, 폴더 밖의 파일은 거부한다. 프록시도 `DOM.setFileInputFiles`의 경로가 그 두 폴더 바로 안의 파일인지 다시 검사한다.
- 받은 파일은 `<PEGBOARD_HOME>/sessions/<id>/files`에 생기고(파일 하나 200 MiB, 세션 합계 1 GiB까지) `pegboard files list`나 `pegboard_files_list`로 본다. 세션을 닫으면 지워진다.

## 확인 (3b)

`upload`와 `state`(쿠키·저장소 쓰기) 명령은 기본으로 **사람에게 묻는다**. 명령은 답을 기다리고(명령 시간 제한과 따로), 60초 안에 답이 없으면 거부된다.

**무엇을 묻나**
- 업로드: 대상 페이지의 호스트와 출처, 파일마다 실제 경로 전체(심볼릭 링크를 푼 것)와 크기, "허용하면 이 파일의 내용을 에이전트와 그 페이지가 읽을 수 있다". 데몬은 묻기 전에 파일의 사본을 떠 두고, 허용하면 그 사본이 올라간다(묻는 동안 원본이 바뀌어도 보인 내용이 올라간다).
- `cookies set`: 호스트, 쿠키 이름과 값(200자까지), 도메인·경로, 플래그. `--url`·`--domain`이 없으면 물을 때의 탭 주소에 쓴다.
- `storage local|session set|clear`: 출처, 저장소, 키와 값. 허용한 뒤 탭이 다른 출처로 갔으면 쓰지 않는다(`stale`).
- 묻는 곳을 알 수 없으면 묻지 않고 거부한다(`unknown_origin`): `frame <선택자>`로 프레임을 고른 동안의 저장소 쓰기와 업로드(먼저 `frame main`), 탭이 여럿인데 고른 탭이 없을 때, `about:blank`·`data:` 같은 출처.
- 업로드 파일: 폴더가 없는 세션에서는 에이전트가 절대 경로를 줄 수 있고 사람이 그 경로를 보고 승인한다. pegboard 홈, 브라우저 데이터와 캐시, `/dev` 등의 파일, 심볼릭 링크, 일반 파일이 아닌 것, 200 MiB를 넘는 파일은 묻기 전에 거부한다. 한 명령 16개까지. `--upload-dir`이 있는 세션에서는 그 폴더(와 세션 파일 디렉터리)의 맨 이름만 된다.

**답하는 법**
- **포크(Pegboard.app)**: 그 세션의 에이전트 창 위에 확인 창이 뜬다. 첫 줄은 세션 ID와 프로필이고, 에이전트가 붙인 세션 이름은 그 아래 따로 보인다(이름은 에이전트가 정하므로 ID로 확인한다). 버튼은 **허용**, **거부**(기본 버튼, Esc, 창 닫기도 거부), **이 세션에서 계속 허용**(그 세션의 그 분류만 이후 묻지 않는다. 업로드는 `--upload-dir`이 있는 세션에만 나온다). 버튼은 뜬 뒤 1초, 그리고 창 위의 입력이 0.5초 멈출 때까지 눌리지 않는다. 창은 초점을 가져가지 않으므로 사람 창에서 치던 글은 그대로이고, 앱이 뒤에 있으면 Dock 아이콘이 한 번 튄다. 탭이나 에이전트 창을 닫으면 거부다.
- **어느 구성이든: 코어 API**. 데몬 소켓(`<PEGBOARD_HOME>/pegboardd.sock`)에 JSON-RPC 한 줄로 `confirm.subscribe`를 보내면 그 연결로 `confirm.required`(`{confirmId, sessionId, sessionName, profile, class, details, offerAllowForSession, expiresAt}`)와 `confirm.resolved` 알림이 한 줄씩 온다. 지금 기다리는 것은 `confirm.list`, 답은 `confirm.respond {"confirmId": …, "answer": "approve" | "deny" | "allowForSession"}`. 먼저 온 답(확인 창이든 API든)이 이기고, 늦은 답은 `confirm_not_found`다. 순정 모드에는 확인 창이 없으므로 구독자가 없으면 바로 거부된다("confirmation needs the Pegboard browser").

```bash
sock="$HOME/Library/Application Support/Pegboard/pegboardd.sock"   # PEGBOARD_HOME을 쓰면 그 아래
# 알림을 계속 읽는다(Ctrl-C로 끝). cat이 쓰기 쪽을 열어 둔다
{ printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"confirm.subscribe","params":{}}'; cat; } | nc -U "$sock"
# 답 하나. 응답이 올 때까지 쓰기 쪽을 열어 둔다(sleep 1)
{ printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"confirm.respond","params":{"confirmId":"<32자>","answer":"deny"}}'; sleep 1; } | nc -U "$sock"
```

- 서버는 요청을 보낸 연결의 쓰기 쪽이 닫히면(EOF) 클라이언트가 떠난 것으로 보고 답을 보내지 않는다. 그래서 `printf … | nc -U`처럼 보내자마자 입력을 닫는 클라이언트는 답을 못 받는다(위처럼 열어 둔다). 구독 연결도 EOF에서 끝난다.
- 묻지 않으려면 세션을 만들 때 `--allow upload --upload-dir <폴더>`, `--allow state`(묻지 않고 허용) 또는 `--deny upload`, `--deny state`(묻지 않고 거부)를 준다. MCP 기본 모드에서는 `pegboard mcp`의 옵션이 그 서버의 모든 세션에 걸린다. 에이전트는 어떤 도구로도 답하거나 정책을 넓힐 수 없다(MCP 도구에 `confirm`이 없다). `pegboard confirm` 같은 CLI 명령은 없다(셸을 가진 에이전트가 스스로 승인하기 쉬워질 뿐이라서).
- 결과: 거부는 `policy_denied`이고 `data.reason`이 이유다: `denied`(사람이 거부), `timed_out`(60초), `no_responder`(답할 곳 없음), `cancelled`(세션 닫기, 데몬 종료), `stale`(허용 뒤 출처가 바뀜), `unknown_origin`. CLI는 `(reason: …)`를 붙인다. 허용된 명령의 결과에는 `"confirmed": {"by": "browser" | "api" | "session"}`(MCP는 "confirmed by …")가 붙고, 동작 기록 줄에는 `confirm: {outcome, by, waitMs}`가 남는다(창에 보인 값은 남기지 않는다). `session info`는 사람이 "이 세션에서 계속 허용"한 분류를 정책과 따로 보인다.
- 같은 사용자의 프로세스는 소켓으로 답할 수 있다(지금도 더 넓은 세션을 만들 수 있는 것과 같은 수준. 아래 "알려진 한계"). 도구 호출을 60초 안팎에서 끊는 MCP 클라이언트는 확인을 기다린 명령의 결과를 못 볼 수 있다.

## 녹화

세션마다 녹화 하나가 자동차 블랙박스처럼 늘 남는다. 설정하지 않아도 켜져 있고, 오래된 것부터 저절로 지워지고, 무슨 일이 있었을 때 사람이 꺼내 본다(`pegboard recording open`). 설계는 [docs/plans/2026-11-17-phase2b-recording-design.md](docs/plans/2026-11-17-phase2b-recording-design.md).

### 무엇을 남기나

| 종류 | 기본 | 파일 | 내용 |
|---|---|---|---|
| 동작 기록 | 켜짐 | `actions.jsonl` | 명령, 인자(비밀은 가림), 결과, 시각, 소요 시간, 탭과 주소, 직전·직후 화면 이름. 사람 개입 가능성 항목(`kind: human`)도 여기 들어간다 |
| 화면 | 켜짐 | `screen/<탭>/index.jsonl`, `000001.jpg` … | 세션 탭의 화면. 바뀔 때 초당 최대 2장(멈추면 마지막 그림), 명령이 끝날 때마다 한 장. JPEG 품질 60, 가로 최대 1280 |
| 탐색 기록 | 켜짐 | `navigation.jsonl` | 세션 탭의 열림(팝업이면 연 탭), 주 프레임 주소 변화, 닫힘 |
| 네트워크 | 꺼짐 | `network.jsonl` | `--record network`: 요청의 방법, 주소, 상태, 크기, 시간, 오류. 헤더와 본문은 남기지 않는다 |
| 콘솔 | 꺼짐 | `console.jsonl` | `--record console`: 콘솔 메시지와 페이지 오류(한 줄 1000자) |

- 녹화는 `<PEGBOARD_HOME>/recordings/<기록 id>/`에 있다. 디렉터리는 소유자 전용(0700), 파일은 0600이다. 이 머신 밖으로 나가지 않는다.
- 기록에 남는 주소는 모두 쿼리, 조각(`#…`), 계정 정보를 지운 꼴이다.
- 명령의 "직전" 화면은 따로 찍지 않는다. 명령이 시작할 때 그 탭에 마지막으로 저장된 그림(화면이 바뀔 때 받은 것이거나 앞 명령의 직후 화면)이다. "직후" 화면은 명령이 끝날 때 그 탭을 찍은 것이고, 500ms 안에 못 찍으면 없이 간다. 녹화 때문에 명령이 실패하지는 않는다. 거부된 명령에는 화면이 없다.
- 사람 개입: 세션의 명령이 실행되는 동안과 끝난 뒤 1초 밖에서 세션 탭이 다른 주소로 가거나(주소창 입력, 뒤로·앞으로, 링크 클릭, 폼 제출) 앞 탭으로 바뀌면 `human` 항목으로 남는다. 사람과 에이전트, 페이지 스크립트를 확실히 가를 신호가 없어 모든 항목은 "사람 개입 가능성"(`certain: false`)이다. 스크립트가 직접 주소를 바꾼 것(`location=`), 새로 고침 태그, 같은 문서 안의 이동(`pushState`, `#`)은 남지 않는다. `seq`는 쓴 순서이고 `ts`는 일이 일어난 때다(탭 전환은 늦게 전해질 수 있다). 시간 순서로 읽을 때는 `ts`로 정렬한다.
- `navigation.jsonl`, `network.jsonl`, `console.jsonl`은 녹화 하나에 파일마다 64 MiB까지다. 넘으면 `{"ts":…,"capped":true}` 한 줄로 끝난다.

### 설정 (`config.toml`)

`<PEGBOARD_HOME>/config.toml`(기본 위치면 `~/Library/Application Support/Pegboard/config.toml`). 파일이 없으면 아래 기본값이다.

```toml
[recording]
max_age_days = 14            # 끝난 지 이만큼 지난 녹화는 통째로 지운다 (1~3650)
max_total_gb = 5             # 전체가 넘으면 오래된 녹화의 화면부터 지운다
max_per_recording_gb = 1     # 녹화 하나의 화면이 닿으면 그 녹화의 화면 기록만 멈춘다
screen_off_domains = ["bank.example", "mail.example"]   # 화면을 찍지 않는 도메인 (기본은 빈 목록)
```

- GB는 10^9바이트다. 크기는 0.001(1 MB) 이상.
- `screen_off_domains`는 그 도메인과 하위 도메인이다(IP 주소도 된다. 한글 도메인은 `xn--` 꼴로 쓴다). 탭의 주 프레임이 그 주소에 있는 동안 화면을 찍지 않고, 재생 화면에는 "화면 기록 꺼짐"으로 보인다(화면만 끈다: 아래 "알려진 한계"의 녹화). 그 주소에서 나온 뒤에는 새 페이지가 처음 그려질 때까지 찍지 않는다(그 사이 몇 장은 잃는다).
```toml
[browser]
kind = "fork"                # "fork"(Pegboard.app) 또는 "stock"(순정 Chrome)
```

- `[browser] kind`는 `pegboard browser start`/`stop`이 어느 브라우저를 다루는지 정한다. 없으면 `/Applications` 또는 `~/Applications`에 `Pegboard.app`이 있을 때 `fork`, 없으면 `stock`.
  - `fork`: `browser start`는 앱을 켜고(`open -b app.pegboard.browser`) 앱이 띄운 데몬이 응답할 때까지 20초 기다린다. 앱이 없으면 `Pegboard.app not found; set [browser] kind = "stock"`. `browser stop`은 브라우저에 종료를 요청한다(`browser.quit`). 사람이 쓰던 창도 모두 닫히므로 터미널에서는 확인을 묻고, 터미널이 아니면 `--yes`가 있어야 한다(없으면 종료 코드 2). MCP에는 이 동작이 없다.
  - `stock`: 지금까지처럼 데몬이 순정 Chrome을 띄우고 끈다.
- 포크에서는 브라우저가 데몬을 `pegboard daemon --cdp-pipe`로 띄우고 DevTools 파이프(fd 3 읽기, fd 4 쓰기)를 넘긴다. 이 데몬은 `<PEGBOARD_HOME>/daemon.log`에 기록하고, 다른 데몬이 잠금을 쥐고 있으면 종료 코드 4로 끝난다(브라우저는 다시 띄우지 않는다). 시작할 때 에이전트 프로필에 남은 탭을 모두 닫고, 파이프가 끝나면 세션을 정리하고 끝난다. 어느 구성이든 데몬은 브라우저와의 연결이 끊기면 세션을 정리하고 끝난다. 브라우저가 띄운 데몬은 `browser.stop` API(MCP 운영자 도구 포함)를 거부한다: 데몬만 끄면 브라우저가 다시 띄우기 때문이다. 브라우저를 끄거나 `pegboard browser stop`을 쓴다. `config.toml`을 읽을 수 없어도 `browser stop`은 떠 있는 데몬에게 물어 그에 맞게 끈다.
- 데몬이 시작할 때 한 번 읽는다. 바꾸면 `pegboard browser stop`, `pegboard browser start`로 데몬을 다시 띄운다.
- 잘못 쓰면 `pegboard browser start`가 `invalid_params`와 종료 코드 2로 끝나고(파일 경로와 키를 알려 준다) 데몬이 뜨지 않는다.

### 선택 기록 (`--record network,console`)

`session create`나 `pegboard mcp`의 정책 옵션이다(위 "세션 정책" 표). 세션마다 정하며 프로필에 고정되지 않는다. MCP 기본 모드의 도구로는 켤 수 없다. `session info`의 정책 끝에 `record network,console`(또는 `record -`)로 보인다.

### 보존, `keep`, `delete`, `prune`

- 데몬이 시작할 때, 1시간마다, 세션이 끝날 때마다 정리한다. 끝난 지 14일이 지난 녹화는 통째로 지운다. 그다음 전체가 5 GB를 넘으면 끝난 녹화 중 오래된 것부터 **화면만** 지운다(`recording list`에 "screen pruned", 재생 화면에 "화면 지워짐"). 동작 기록은 크기 때문에 지우지 않고 14일까지 남는다.
- 진행 중인 녹화는 지우지 않는다(전체 크기에는 센다). `pegboard recording keep <id>`로 표시한 녹화는 지우지 않고 전체 크기에도 세지 않는다. `unkeep`으로 되돌린다. keep한 녹화는 쌓이면 사람이 `pegboard recording delete <id>`로 지운다(진행 중인 녹화는 `recording_running`으로 거부).
- `pegboard recording prune`은 지금 정리한다. `--dry-run`은 지울 것만 보여 준다.
- `recording list`는 녹화마다 끝 시각(또는 running), 크기, 화면 상태(screen, no screen, screen capped, screen pruned), kept, 실패·거부 수를 보이고, 마지막 줄에 전체와 keep 용량을 보인다. `--failed`, `--kept`, `--session`으로 거른다.
- 앞선 데몬이 끝을 적지 못하고 멈춘 녹화는 다음 시작 때 마지막으로 파일을 쓴 시각을 끝으로 적는다. `manifest.json`을 읽을 수 없는 녹화 디렉터리는 건드리지 않고 `daemon.log`에 한 줄 남긴다(데몬이 뜰 때마다 녹화 하나에 한 번). 녹화를 통째로 지울 때는 먼저 `recordings/.deleting-<id>-…`로 이름을 바꾼 뒤 지우므로, 지우다 끊기면 그 디렉터리만 남고 다음 정리(데몬 시작 포함) 때 지워진다.

### 재생 (`recording open`)

```bash
pegboard recording list --failed      # 실패가 있는 녹화
pegboard recording open <기록 id>      # 녹화 하나를 재생 화면으로 연다
```

- **포크(3단계 앱)**: 사람 창의 Pegboard 화면(`chrome://pegboard/recordings/<id>`)에서 연다(아래 "Pegboard 화면"). 데몬은 루프백 재생 서버를 띄우지 않고, CLI는 `opened <id> in Pegboard`를 찍는다(`--json`: `{"opened":"pegboard"}`). 사람 창이 없으면 새로 연다. 에이전트 창에서는 열지 않는다.
- **순정 모드(개발·시험용)**: 데몬이 루프백(`127.0.0.1`)의 자기 포트에 그 녹화 하나에만 쓰는 일회용 링크를 만들고, CLI가 macOS `open`으로 기본 브라우저에서 연다(에이전트 창에서 열지 않는다). 링크는 30분 동안, 또는 데몬이 끝날 때까지 쓸 수 있다. 끝나면 다시 `recording open`을 한다. `open`에 실패하면 링크를 찍고 종료 코드 1로 끝난다.
- 머리글에 세션 이름, 시간, 명령·실패·거부·사람 개입 수. 가운데에 그 시점의 탭 화면, 오른쪽에 동작 목록, 아래에 시간축이 있다.
- 열면 첫 사고(실패, 거부, 사람 개입) 직전 화면에서 시작한다. 시간축의 사고 표시(✗ 실패, ⛔ 거부, 👤 사람 개입)를 누르면 그 동작의 직전 화면, 한 번 더 누르면 직후 화면이다. "◀ 직전", "직후 ▶" 단추와 좌우 화살표 키(앞·다음 동작)로도 옮긴다. 탭이 여럿이면 화면 아래의 탭 단추로 고른다. 선택 기록이 있으면 "네트워크 · 콘솔" 칸에 그 동작 앞뒤의 줄이 나온다.
- 화면 대신 나오는 말: "화면 기록 꺼짐"(끈 도메인), "화면 없음"(그 시각의 그림이 없다), "화면 기록 멈춤(녹화 하나 1GB)", "화면 지워짐"(보존 정리). 동작 목록의 값은 동작 기록 그대로 가려진 채 보이고(가린 항목 끝에 🔒), 페이지에서 온 글은 글로만 보인다.

### Pegboard 화면 (`chrome://pegboard`, 3-3)

포크에는 브라우저 안의 전용 화면이 있다. 주소창에 `chrome://pegboard`, 앱 메뉴의 "Pegboard 열기"(에이전트 창이 앞에 있어도 사람 창에서 연다), 또는 `recording open`으로 연다. 설계는 [3-3 설계](docs/plans/2026-12-04-phase3-3-builtin-ui-design.md).

- **지금**: 열린 세션(데몬의 세션 ID가 먼저, 에이전트가 붙인 이름은 흐린 둘째 줄), 그 세션의 탭(누르면 그 에이전트 탭이 앞으로), 대기 중인 확인(누르면 답한다. 확인 창과 같은 확인이고 한쪽에서 답하면 다른 쪽이 닫힌다).
- **기록**: 녹화 목록(전체·실패·보존·글 찾기), 녹화 하나를 그 자리에서 재생(재생 화면과 같은 보기), 방문한 페이지(글로만, 링크가 아니다. 복사 단추), 보존·삭제.
- **확인**: 대기 중인 확인과 지난 결정(최근 200개, 녹화로 가는 링크).
- **설정**: 녹화 설정(보존 일수, 전체·녹화 하나 GB, 화면 끄는 도메인)을 고쳐 `config.toml`에 쓴다. 바로 적용된다: 끄는 도메인을 더하면 지금 그 도메인에 있는 탭의 화면 기록이 곧바로 꺼지고, 빼면 그 탭의 다음 탐색부터 찍는다. 보존이 줄면 곧바로 정리한다. 녹화 하나 GB는 새 녹화부터. 다른 곳에서 파일을 고쳤으면 "다른 곳에서 바뀜"으로 다시 읽는다. 기본 정책은 읽기만 한다.
- 사람 프로필의 일반 창에서만 열린다. 에이전트 프로필, 시크릿·게스트 창, 웹 페이지, 확장 프로그램(열기·화면 찍기·스크립트), 에이전트의 CDP는 열거나 읽을 수 없다. 바꾸는 동작(답하기, 보존·삭제, 세션 닫기, 설정 저장)은 사람의 클릭이 있어야 한다.
- 데이터는 브라우저와 데몬 사이의 파이프로만 오간다(새 포트 없음). 데몬이 없으면 위에 띠가 뜨고, 데몬이 다시 붙으면 저절로 다시 읽는다.

### 에이전트가 보는 것과 보지 못하는 것

- MCP 기본 모드의 에이전트는 자기 세션의 녹화를 텍스트로만 읽는다(`pegboard_recording_list`, `pegboard_recording_get`. 사람 개입 항목과 프레임 이름까지). 화면 그림은 받을 길이 없다: 재생 화면과 Pegboard 화면을 여는 도구가 없고(에이전트 프로필에서는 `chrome://pegboard`가 열리지 않는다), 순정 모드 재생 서버의 포트는 "pegboard 자신의 포트"라 세션에서 어떤 정책으로도 닿지 않으며, 세션은 화면 스트림(`Page.startScreencast` 등)을 시작하거나 멈출 수 없다.
- `pegboard_recording_keep`, `pegboard_recording_delete`는 운영자 모드에만 있다. 보존과 삭제는 사람이 정한다. `recording prune`과 `recording open`은 MCP에 없다.

## 원격 제어 (4단계)

다른 맥의 Pegboard 브라우저를 같은 명령으로 쓴다. 사용자가 띄운 서버가 길을 잇고, 명령과 결과는 기기와 원격 맥 사이의 종단 간 채널 안에 있다. 서버 띄우기는 [docs/self-hosting.md](docs/self-hosting.md).

```sh
pegboard login --server https://pegboard.example.invalid --bootstrap <코드>   # 첫 기기
# 원격 맥에서: pegboard relay enroll --server https://pegboard.example.invalid → 코드를 아래에
pegboard approve <코드>                                                     # 터미널에서만
# 원격 맥에서: pegboard relay install
pegboard browser list
export PEGBOARD_SESSION=$(pegboard session create --browser office-mac)    # 핸들 끝에 @r_…
pegboard snapshot -i
pegboard mcp --browser local,office-mac                                    # 에이전트가 쓸 브라우저를 사람이 정한다
pegboard session create --browser ssh://me@office.example.invalid          # 서버 없이 ssh로
```

원격 세션은 원격 맥의 `relay.toml` 상한 안에서만 만들어진다(기본: 기본 프로필만, 로컬호스트·사설망·업로드·클립보드 거부). 녹화는 원격 맥에 남는다.

## 아직 안 되는 것

- 원격 녹화 열람·원격 화면·원격 확인(5단계), 프로필 복사(`profile create --from`, 임시 프로필). `network` 분류의 확인(요청 가로채기를 에이전트에게 주면 데몬의 요청 가드보다 먼저 판정할 수 있어서 넣지 않았다).
- 녹화의 동영상 내보내기(`recording export`), 네트워크 본문 기록, 화면 기록 전체를 끄는 설정(도메인 단위로만 끈다).
- 허용목록에서 뺀 명령. 허용목록(`crates/pegboard-core/src/argv.rs`)에 없는 것은 모두 거부되며, 아래는 그중 알려 둘 만한 것이다.
  - `cookies clear`, `set media`, `set geo`, `set offline`: 필요한 CDP 메서드(`Network.clearBrowserCookies`, 에뮬레이션·네트워크 조건 계열)를 프록시가 허용하지 않는다.
  - `network route`: 요청 가로채기는 데몬의 요청 가드가 쓰므로, 에이전트용 규칙을 따로 설계해야 한다.
  - `read`, `flow`, `diff`, `download`, `network har`, `trace`, `profiler`, `inspect`, `webmcp`, `clipboard`, `react`, `pushstate`, `wait --download`: 세션 밖(로컬 파일, CLI 자체의 네트워크 접근, 인증 없는 DevTools 프록시)에 닿는다.
  - `batch`: 명령 여러 개를 묶어 한 번에 보내므로 명령별 필터를 지나치게 된다.
  - `set credentials`, `set headers`: 인자에 비밀이 들어가거나 요청 전체에 영향을 준다.

## 알려진 한계

### 연결과 권한

- 에이전트에 대한 정책 강제는 MCP 기본 모드에서만 성립한다. CLI(`pegboard`)를 쓸 수 있는 에이전트는 사람과 같은 권한을 가진다: 더 넓은 정책의 세션을 만들고, `browser stop`, `profile delete`, 운영자용 메서드를 부를 수 있다. 에이전트에게는 CLI가 아니라 MCP 서버(`pegboard mcp`, `--operator` 없이)를 준다.
- MCP 기본 모드의 에이전트는 `pegboard_session_create`의 `profile`로 이미 있는 에이전트 프로필을 이름으로 아무것이나 고를 수 있다(로그인해 둔 프로필 포함). 사람 프로필은 고를 수 없다. 로그인해 둔 프로필이 있으면 그 계정은 에이전트가 쓸 수 있는 것으로 본다.
- 세션 정책(`SessionPolicy`)은 모르는 필드를 거부한다. CLI(또는 MCP 서버)와 데몬은 같은 버전이어야 하고, 버전이 다르면 세션 만들기가 `invalid_params`로 거부될 수 있다. 바꾼 뒤에는 `pegboard browser stop`으로 옛 데몬을 끈다.
- 순정 모드는 루프백 디버깅 포트를 쓴다. 같은 사용자로 도는 로컬 프로세스는 브라우저 전체에 붙을 수 있다. 격리가 막는 것은 제공된 도구(CLI, MCP)를 통해 조종당한 에이전트이고, 셸을 가진 악의적 프로세스가 아니다. 순정 모드 브라우저의 데이터 디렉터리에는 실제 계정을 넣지 않는다.
- 포크 모드는 TCP 포트를 열지 않고 DevTools는 앱이 띄운 데몬의 파이프로만 간다. 다만 사람이 `--remote-debugging-port`를 직접 주고 켜면 크롬이 그 포트로 듣는다(그 포트에는 `Pegboard` 도메인이 없다. 기본 사용자 데이터 디렉터리에서는 크롬 자체가 이 플래그를 거부한다). 데몬의 유닉스 소켓은 순정 모드와 같다: 같은 사용자의 로컬 프로세스는 데몬에 말할 수 있다.
- `--session`으로 넘긴 핸들은 프로세스 목록에 보인다. `PEGBOARD_SESSION`을 쓴다.
- `session list`, 기록 조회(가려진 로그), 녹화의 `recording.keep`/`delete`/`prune`/`open`(재생 링크 만들기), `profile delete`, `browser stop`, 운영자용 `session.info_any`/`session.close_any`는 토큰이 필요 없다. 소켓에 닿는 로컬 클라이언트는 누구나 다른 세션을 닫거나, 그 (가려진) 기록과 정책(업로드 폴더, 허용 도메인 포함)을 읽거나, 녹화를 지우거나 화면을 열어 보거나, 브라우저를 끌 수 있다. MCP 기본 모드는 이 메서드들을 자기 세션에만 쓰고, keep·delete·prune·open은 쓰지 않는다.
- Chrome을 `--remote-allow-origins`로 띄우지 않는다. 열면 웹 페이지가 브라우저의 디버깅 포트에 붙을 수 있다.
- 순정 모드에서 데몬이 강제로 죽으면(`kill -9` 등) 브라우저는 그대로 떠 있을 것으로 보인다(코드를 읽고 한 판단이다). 같은 데이터 디렉터리로 다시 `browser start`를 하기 전에 그 Chrome을 직접 닫아야 한다. 포크 모드에서는 앱이 데몬을 다시 띄운다(위 "포크 모드").
- `pegboard browser start`가 `pegboard browser stop`과 겹치면 브라우저가 다시 살아날 수 있다.

### MCP

- 도구 호출은 한 번에 하나씩 처리한다. 오래 걸리는 명령은 다른 세션의 호출까지 늦춘다.
- 사람이 `browser stop`으로 데몬을 끈 뒤에는 MCP 서버가 다시 띄우지 않는다(`not_running`). 서버를 다시 띄운다.
- 강제로 죽은(`kill -9`) MCP 서버가 만든 세션은 닫히지 않고, 쉬는 세션 닫기(1시간)로 닫힌다(시험 `killed_mcp_server_leaves_sessions_that_expire`).
- `pegboard_session_close`의 `keepTabs`는 기본 모드에서 `invalid_params`로 거부된다(운영자 모드와 CLI의 `--keep-tabs`만 된다). 아래 "세션, 탭, 기록"의 남긴 탭 항목.
- 결과 안에서 세션 핸들처럼 생긴 글(`s_` 8자, 점, base32 26자)은 페이지의 글이라도 토큰 부분이 `[redacted]`로 바뀐다.
- 이름이 `list`, `new`, `close`인 탭은 `pegboard_tab`에서 이름으로 고를 수 없다(`tab list` 같은 다른 명령으로 읽히므로 거부한다). `t1` 같은 탭 ID를 쓴다.

### 주소 규칙 (2a)

- 에이전트 프로필의 요청은 데몬의 요청 가드가 판정한다. pegboard 자신의 포트는 늘 막히고, 사설망은 `--allow-private-network`가 있어야, localhost는 `--no-localhost`가 없어야 열린다. `--allow-domain`이 있으면 목록만 열리고, 목록의 이름이 루프백으로 풀려도 루프백 이름이나 주소가 함께 목록에 없으면 막힌다. 막힌 탐색은 `policy_denied`로 끝나고, 페이지 안의 막힌 요청은 그 요청의 실패로 보인다.
- 호스트 이름은 데몬이 따로 풀어 판정한다. 브라우저가 다르게 풀면(DNS-over-HTTPS, DNS rebinding) 공개 이름으로 사설 주소에 닿을 수 있고, 그 요청의 부작용은 막지 못한다. 데몬이 2초 안에 풀지 못한 이름은 막는다.
- 웹소켓과 EventSource는 요청 가로채기에 보이지 않아 문서에 붙이는 CSP(`connect-src`)로만 막는다. 허용목록이 없으면 `wss:`는 어디로든 열리고(유효한 인증서가 있는 사설망 이름 포함), 평문 `ws:`는 자기 출처와 localhost(`--allow-private-network`이면 어디로든)로만 열린다. 그래서 공개 사이트의 평문 `ws:`는 막힌다.
- 정책이 허용한 루프백이나 사설망 주소의 문서(localhost 개발 서버, 사내 http 사이트)는 CSP 없이 넘긴다(다시 내려 준 문서는 Chrome이 로컬 요청을 거절한다). 그 문서가 연 웹소켓에는 주소 규칙이 적용되지 않는다.
- 최상위 `data:` 문서와 `about:blank` 탭, 서비스 워커가 응답한 문서, 스크립트 주소로 만든 전용 워커에는 CSP가 붙지 않아, 거기서 연 웹소켓(에이전트가 `eval`로 연 것 포함)은 주소 규칙 밖이다. WebTransport와 WebRTC는 재지 않았다.
- 공개 주소의 문서는 형식과 상관없이 다시 내려 주며, 16 MiB(압축을 푼 크기)까지만 된다. 동시에 다시 내려 주는 본문은 전체 128 MiB, 프로필당 32 MiB, 문서당 20초까지이고 넘으면 그 문서가 열리지 않는다. 그래서 한 페이지가 같은 프로필의 다른 문서를 늦추거나 열리지 않게 할 수 있다(막히는 쪽으로 실패한다). 다운로드는 해당하지 않는다.
- 공개 주소의 페이지는 정책이 허용해도 localhost와 사설망에 닿지 못한다(Chrome 자체의 로컬 네트워크 보호, 순정 Chrome과 같다).
- 서비스 워커의 주 스크립트 요청은 판정되지 않는다(측정에서 10번 중 0~1번만 잡혔다). 그 워커의 `importScripts`와 `fetch`는 판정된다. 공유 워커와 서비스 워커 안에서 다시 만든 워커의 요청은 판정되지 않을 수 있다.
- 에이전트 쪽 연결이 새 팝업에 붙어 가드가 가로채기를 켜기 전에 탐색을 보낼 수 있는지(경주)는 재지 않았다.
- 판정하는 브라우저 연결이 끊기면 Chrome이 가로채기를 푼다. 다시 붙을 때까지 데몬은 명령을 거부하지만, 이미 열린 페이지의 스크립트는 그동안 판정 없이 요청을 낼 수 있다. 연결이 끊기는 마지막 약 0.5초 사이에 사람 쪽에서 연 팝업은 멈춘 채로 남을 수 있다.
- 사람 프로필의 새 탭, 팝업, 워커도 시작할 때 데몬이 한 번 응답할 동안(보통 1ms 안팎) 멈춘다. 사람의 요청은 판정하지도 바꾸지도 않는다.

### 다운로드 (2a)

- 받은 파일의 이름은 페이지가 정한다. MCP 결과(다운로드 알림, `pegboard_files_list`)에서는 페이지 내용 표식 안에 넣는다.
- 받는 동안에는 데몬만 아는 프로필별 임시 폴더(`<PEGBOARD_HOME>/downloads/<프로필 디렉터리>`)에 있다. 어느 세션의 탭에서 시작됐는지 알 수 없는 것, `--deny download` 세션의 것, 한도를 넘은 것, 받는 사이 세션이 닫힌 것은 지운다. 결과는 그 세션의 다음 명령 결과와 동작 기록에 한 번 남는다. 사람 프로필의 다운로드는 그대로다.
- 한도는 진행 이벤트(약 0.5초 간격)마다 검사하므로 넘은 뒤 그만큼 더 받을 수 있다(파일은 지워진다). 한 프로필에서 동시에 받는 중인 다운로드는 합쳐 2 GiB까지라, 한 세션이 같은 프로필의 다른 세션 몫을 다 쓸 수 있다.
- Chrome은 그 순간 기본 컨텍스트인 프로필의 다운로드만 취소한다. 에이전트 창을 앞으로 가져오지 않고 기본으로 만드는 방법을 찾지 못해, 사람이 자기 창을 쓰는 동안 지우기로 한 다운로드는 임시 폴더에 끝까지 받아진 뒤 지워진다(디스크와 대역폭을 쓴다).
- 다운로드 정책을 건 연결이 끊기면 데몬은 그 프로필의 명령을 `browser_failed`로 거부하고, 정책을 다시 걸려고 그 프로필의 탭 하나를 활성화한다. **이때 에이전트 창이 앞으로 나와 사람의 키보드 초점을 가져갈 수 있다**(페이지가 일으킬 수 없는 드문 경우다). 5초 안에 못 걸면 그 프로필의 세션을 닫는다. 그 사이 남은 탭이나 이미 열린 페이지가 시작한 다운로드는 `~/Downloads`로 갈 수 있다.
- 시험용 데몬 메서드 `test.dropDownloadPolicy`는 `PEGBOARD_TEST_HOOKS`를 준 데몬에만 있다(실제 사용에서는 주지 않는다).

### 업로드 (2a, 3b)

- 3b: 확인 창의 업로드를 허용하면 그 파일의 내용을 에이전트와 그 페이지가 읽을 수 있다(창이 말한다). 허용한 업로드의 사본은 세션이 닫힐 때까지 `<PEGBOARD_HOME>/sessions/<id>/confirm/` 아래에 남는다(브라우저가 폼을 보낼 때 파일을 읽기 때문이다. 세션 4 GiB, 전체 8 GiB까지). 경로가 묻기 전에 거부되었는지는 에이전트가 알 수 있어, 그 경로에 받을 만한 파일이 있는지는 숨겨지지 않는다(이유는 가린다).

- 파일 이름은 영문자, 숫자, `.`, `_`, `-`만 된다(공백이 든 이름은 업로드할 수 없다).
- 프록시의 경로 검사는 맨 이름 규칙을 다시 적용하지 않는다. 세션 엔드포인트에 직접 붙은 클라이언트는 업로드 폴더 바로 안의 점 파일이나 공백이 든 이름의 파일을 올릴 수 있다(폴더 밖은 안 된다).
- 명령 결과에 나온 업로드 파일의 경로는 이름으로 바꾸지만, URL 인코딩되거나 이스케이프된 경로와 폴더만 가리키는 경로는 바꾸지 못한다. 업로드 폴더의 경로 자체는 비밀이 아니다(`session info`의 정책에 보인다). 에이전트가 넘길 수 있는 것은 맨 이름뿐이다.
- 업로드 폴더가 pegboard 데이터 디렉터리와 겹치는지는 세션을 만들 때 한 번 본다. 그 뒤 사람이 폴더의 심볼릭 링크를 바꾸면 넓어진다. 검사와 Chrome이 파일을 읽는 사이에 폴더의 파일이 바뀔 수도 있다(사람의 폴더다).

### 클립보드 (2a)

- `--allow clipboard`가 없는 세션의 프로필에는 세 가지를 건다: 데몬의 전용 연결로 `clipboard-read`/`clipboard-write` 권한 거부(`navigator.clipboard`), 요청 가드가 모든 탭과 프레임의 첫 스크립트보다 먼저 넣는 `copy`/`cut`/`paste` 캡처 리스너(`execCommand`, 키의 편집 명령, 페이지의 `copy` 처리기), `press`의 복사·잘라내기·붙여넣기 조합 거부(`Meta`/`Control` + `c`/`x`/`v`, `Control+Insert`, `Shift+Insert`, `Shift+Delete`). 방법은 architecture.md 11절.
- 클립보드 권한 거부를 걸거나 풀 때 그 프로필이 기본 컨텍스트가 아니면 그 프로필의 탭 하나를 활성화한다. **이때 에이전트 창이 앞으로 나와 사람의 키보드 초점을 가져갈 수 있다.** 그런 때는 넷이다: 거부를 건 연결이 끊겨 다시 걸 때, 세션을 만들 때 그 프로필에 거부가 아직 걸려 있지 않을 때(그 프로필의 첫 거부 세션, 앞의 거부를 잃은 뒤), 클립보드를 허용하는 세션을 만들 때 그 프로필에 거부가 걸려 있을 때, 처음 보는 프로필에 클립보드를 허용하는 첫 세션이 올 때(이전 데몬의 거부가 남았을 수 있어 초기화한다). 아직 창이 없는 프로필에 세션을 만들면 새 창이 열린다. 페이지는 이 중 어느 것도 일으킬 수 없지만, MCP 에이전트는 세션을 만들어 일으킬 수 있다(운영자 모드에서 클립보드를 허용하는 세션과 거부하는 세션을 번갈아 만들면 매번). 세션 만들기의 횟수 제한은 없다.
- 가드가 다시 붙으면 클립보드를 거부하는 세션들의 에이전트 연결을 먼저 끊고(에이전트는 다시 붙는다) 그 세션들의 옛 탭에 리스너를 넣은 뒤 새로 고친다. 그 탭의 입력 중이던 내용은 사라진다. 옛 탭의 처리가 끝날 때까지 그 프로필의 모든 세션(클립보드를 허용하는 세션 포함)의 명령은 거부된다.
- 클립보드를 거부하는 세션(기본)에서는 에이전트 연결의 `Page.addScriptToEvaluateOnNewDocument`(페이지보다 먼저 도는 스크립트)를 프록시가 거부한다. agent-browser의 `vitals`는 이것을 한 번 보내지만 거부되어도 결과를 낸다(측정). `--allow clipboard` 세션은 쓸 수 있다. 그래도 새 탭과 프레임에서는 가드가 먼저 붙어 리스너가 먼저 돈다(두 번째 방어).
- 실행 중인 채로 붙는 프레임(`sandbox`의 `srcdoc` iframe)은 리스너를 넣은 뒤 그 프레임을 다시 읽게 하므로 그 프레임의 상태가 사라진다. 같은 프레임이 3번을 넘거나 리스너를 넣지 못하면 그 탭을 닫는다.
- `document.open()`은 리스너를 지운다. 리스너 스크립트가 `open`/`write`를 감싸 다시 달고, 가드가 `Page.documentOpened`마다 첫 리스너가 자기 것인지 확인해 아니면 문서를 새로 고치거나 탭을 닫는다. 이 확인은 비동기라 그 사이(한 번의 `eval` 안에서 `open`, `write`, 복사를 다 하는 경우)는 감싼 함수만 지킨다. 읽기가 끝난 뒤에도 계속 `document.write`를 하는 페이지에서는 그때마다 클립보드를 거부하는 세션의 명령이 잠깐씩 거부된다.
- 가드는 새 탭과 팝업에 리스너를 넣는 명령을 재개 전에 보내고 답은 재개 뒤에 기다린다(15초 안에 답이 없으면 그 탭을 닫는다). 브라우저가 그 명령을 첫 스크립트보다 먼저 처리한다는 것은 시험 `new_tabs_popups_and_frames_are_covered`로 확인한다.
- 오른쪽 클릭 메뉴의 복사/붙여넣기와 사람이 에이전트 창에서 직접 누른 키는 재지 않았다(수동 확인 N1, N2). 리스너는 사람의 복사도 막을 것으로 보인다.
- 시험용 환경 변수 `PEGBOARD_TEST_NO_CLIPBOARD_SHIELD`는 `PEGBOARD_TEST_HOOKS`와 함께 줄 때만 리스너를 끈다(실제 사용에서는 주지 않는다).

### 세션, 탭, 기록

- 세션의 탭이 하나도 남지 않으면 `open`과 `tab` 명령만 실행되고, 나머지 명령은 `tab_gone` 오류로 끝난다. `tab new <url>`이나 `open <url>`로 탭을 다시 연다. 그때 새 탭그룹이 생기고, 에이전트 프로필 창이 여럿이면 원래 창이 아닌 창에 생길 수 있다.
- 탭을 사람이 다른 세션의 그룹으로 끌어도 소속은 바뀌지 않는다(소속은 탭을 따라간다). 그 그룹의 세션을 닫아도 그 탭은 닫히지 않고 그룹에 남는다.
- 주소 정책(`--allow-domain` 허용목록 포함)은 세션별이 아니라 프로필 단위로 걸린다. 그 프로필을 고정한(pin) 세션이 하나라도 열려 있는 동안만 그 값이고, 마지막 세션이 닫히면 그 프로필은 기본 주소 정책으로 돌아간다. 세션을 닫을 때는 탭을 다 닫거나(`--keep-tabs`면 그룹에서 뺀) 뒤에 고정을 푼다. 그래서 `--keep-tabs`(CLI, 운영자 모드 MCP)로 남긴 탭은 그 뒤 그 프로필의 기본 주소 정책을 따른다(허용목록 밖에 닿을 수 있다). 사람이 고르는 일이라 MCP 기본 모드는 `keepTabs`를 거부한다.
- 세션 닫기가 실패하면 세션 없이 탭만 에이전트 창에 남을 수 있다. 그 탭도 고정이 풀린 뒤에는 기본 주소 정책을 따른다. 두 세션을 동시에 닫으면 한쪽의 `--keep-tabs`가 지켜지지 않을 수 있다.
- 브리지가 세션의 프로필이 아닌 곳에 탭을 만들면 프록시는 그 탭을 닫고 확인한 뒤 요청을 거부한다(2초까지 재시도). 그래도 닫히지 않으면 오류 메시지와 데몬 로그에 남기며, 다른 프로필에 탭이 남을 수 있다.
- `screenshot`과 `pdf`가 쓴 파일과 받은 파일은 세션을 닫을 때 지워진다. 필요하면 닫기 전에 가져간다.
- 동작 기록은 공격적으로 가린다. 실패한 입력 명령, 거부된 명령, `/`나 템플릿 치환이 든 `eval`은 내용 없이 기록된다. 반대로 그 밖의 `eval`, `wait --url`, `wait --text`, `network requests --filter`의 인자는 준 그대로 기록되므로 비밀을 넣지 않는다.
- 크기 상한(인자 하나 64 KiB, 전체 256 KiB, 단어 256개)을 넘어 거부된 명령(`limit_exceeded`)은 동작 기록에 전혀 남지 않는다.

### 녹화 (2b)

- **화면은 가리지 못한다.** 카드 번호와 일회용 코드 입력란의 숫자(동작 기록에서는 가린다), 사람이 에이전트 창에서 직접 로그인하는 과정, "비밀번호 보기"를 누른 화면은 그대로 찍힌다(사용자 결정). 녹화는 로컬에만 있고 14일 뒤 지워진다. 피하려면 그 사이트를 `screen_off_domains`에 넣는다.
- 화면 끄기는 탭의 주 프레임 주소로만 판정한다. 다른 페이지 안의 iframe으로 뜬 끈 도메인은 찍힌다.
- 화면을 끈 도메인에서도 동작 기록, 탐색 기록, (켰다면) 네트워크·콘솔 기록은 남는다.
- 끈 도메인에서 나온 뒤 새 페이지가 내용을 그리지 않으면(그림 없는 페이지, 처음 그림 신호가 오지 않는 뒤쪽 탭) 그 탭은 다음 탐색까지 찍히지 않는다(찍지 않는 쪽으로 실패한다).
- **콘솔 기록은 페이지가 찍은 글을 그대로 남겨 토큰, 입력값 같은 비밀이 들어갈 수 있다.** 글 속에서 `http://`, `https://`, `ws://`, `wss://`, `blob:`, `data:`로 시작하는 주소만 쿼리, 조각, 계정 정보를 지우고 `data:` 주소는 내용을 지운다. 상대 주소, 스킴 없는 주소, `file:`, `chrome-extension:` 주소는 그대로 남는다.
- 사람 개입은 시간으로만 가린 추정이다. 잘못 남는 것: 페이지 스크립트의 `history.back()`·`a.click()`, 페이지가 연 팝업이 닫힐 때 돌아오는 탭 전환, 명령이 끝나고 1초 넘게 걸려 끝난 느린 탐색.
- 남지 않는 사람의 동작: 새로 연 빈 탭에 처음 주소를 친 것(탭의 첫 페이지는 탭이 열린 것으로 본다), Ctrl·가운데 클릭으로 세션 탭에서 새 탭을 연 것(탐색 기록에 `created`로만), 사람이 세션 탭을 닫은 것(`closed`로만), 브리지가 탭을 닫은 뒤 2초 안의 탭 전환, pegboard가 앞으로 가져오겠다고 알린 탭(5초 안)으로의 전환, 요청 가드가 페이지를 스스로 다시 불러온 것, 같은 문서 안의 이동.
- 같은 프로필의 한 세션이 명령을 실행하는 동안(과 끝난 뒤 1초)에는 그 프로필의 다른 세션 탭에서 일어난 탭 전환도 남지 않는다(어느 세션의 것인지 가를 수 없다).
- 탭 전환은 브리지 확장의 서비스 워커가 알려 준다. 워커가 다시 뜨면 데몬이 다시 붙어 그동안 모아 둔 전환을 넘겨받게 되어 있지만, 실제 브라우저에서 브리지 워커가 다시 뜨는 것은 본 적이 없어 이 경로는 단위 시험으로만 확인했다.
- Chrome이 브리지의 서비스 워커를 멈추면(강제로 멈추지 않고는 본 적이 없다) 새 탭 열기(`tab new`), 세션 만들기와 닫기가 `bridge_asleep`으로 곧바로 실패한다. 이미 있는 탭의 명령은 그대로 된다. 브라우저를 다시 시작하면(`pegboard browser stop`, `pegboard browser start`) 돌아온다.
- agent-browser의 `record`, `stream` 명령은 쓸 수 없다(허용목록 밖, 세션 프록시도 화면 스트림 메서드를 거부한다).
- **2b를 처음 켜는 날, 끝난 지 14일이 지난 기존(2b 이전) 동작 기록이 지워진다.** 같은 14일 규칙을 따르기 때문이다. 남길 것은 지워지기 전에 `recording keep`으로 표시해야 하는데, 표시하려면 데몬이 떠 있어야 하고 데몬은 뜨자마자 정리한다. 남기려면 2b를 켜기 전에 `recordings/` 디렉터리를 따로 복사해 둔다.
- 화면이 계속 바뀌는 최악의 경우 30분에 약 200MB라, 5 GB에는 화면 약 12.7시간 분량만 남는다. 화면의 실제 보존 기간은 14일보다 짧을 수 있다(그 뒤로는 동작 기록만 남는다).
- 레티나 화면(배율 2)에서의 캡처 시간, 그림 크기, 디스크 사용량은 재지 않았다(배율 1 화면에서만 쟀다). 배율은 녹화기가 탭에 붙을 때 한 번 읽으므로, 배율이 다른 화면으로 창을 옮기면 다음에 다시 붙을 때까지 옛 배율로 찍는다.
- 다른 Space, 화면 잠금, 디스플레이 절전 중에 화면이 찍히는지는 재지 않았다(수동 확인 P3, P4). 찍히지 않은 구간은 재생 화면에 "화면 없음"으로 보인다.
- "직전" 화면은 명령 시작 때의 화면보다 최대 약 0.5초 늦은 그림일 수 있다. 끈 도메인에서 정지한 페이지로 나온 뒤에는 화면이 바뀔 때까지 "직전" 화면이 없다.
- 직후 화면을 찍는 데 오래 걸려 제한(500ms)에 닿은 탭은 30초 동안(또는 그 탭의 화면이 바뀔 때까지) 직후 화면을 찍지 않는다.
- 동작 기록의 `frameBefore`, `frameAfter`가 가리키는 파일은 없을 수 있다(디스크 쓰기 실패, 녹화 하나의 한도, 세션 끝의 쓰기 제한, 보존 정리). 재생 화면은 "화면 없음"으로 보인다.
- 끈 도메인과 상관없는 탐색에서, 새 주소의 첫 그림 전에 받은 한두 장은 이전 페이지의 그림인데 `index.jsonl`에는 새 주소로 적힐 수 있다.
- 재생 화면에서 직후 화면이 따로 없는 동작(사람 개입, 거부된 명령, 다른 탭)의 "직후"는 다음 동작 시각(마지막이면 녹화 끝)의 그 탭 화면이다.
- 재생 링크(순정 모드만. 포크에는 재생 서버가 없다)는 루프백에 열리므로 30분 동안 링크를 아는 같은 머신의 다른 프로세스도 그 녹화를 볼 수 있다.

### Pegboard 화면 (3-3)

- 같은 사용자의 프로세스는 코어 API 소켓의 `recording.open`으로 사람 창에 이 화면을 열 수 있다(읽을 수는 없다: 화면의 데이터는 파이프로만 온다). 다른 경로(`../`, 주소, 쿼리)는 거부한다.
- 확장 프로그램이 이 페이지를 열거나(`tabs.create`·`update`, `windows.create`) 찍는 것(`captureVisibleTab`)은 막았고, 스크립트와 디버거는 업스트림이 원래 막는다. 사람이 이 페이지에서 연 DevTools와 DevTools 확장 패널은 막지 않는다(사람의 도구다).
- 바꾸는 동작의 "사람의 클릭"은 브라우저가 판정한다(사용자 활성화를 소비). 데몬은 그 판정을 다시 하지 않는다. 탭이 앞으로 나오거나 창이 활성화되거나 화면이 뜬 뒤 1초 동안은 누른 것이 무시되고("화면이 막 바뀌었습니다"), 확인 카드의 단추는 카드가 같은 자리에 1초 머문 뒤에 켜진다. 녹화 삭제는 두 번 누른다.
- 이 탭이 캡처되거나 공유되는 동안(탭 캡처, 이 탭을 고른 화면 공유)은 내용 대신 "화면 공유 중"만 보인다. 화면 전체나 창을 공유할 때는 알아채지 못하고 그대로 보인다.
- 방문한 페이지의 복사는 보이는 주소 그대로일 때만 된다(보이지 않는 글자가 든 주소, 잘린 주소는 복사 단추가 꺼진다).
- 녹화 설정을 화면에서 저장하는 순간과 사람이 `config.toml`을 손으로 고치는 순간이 몇 밀리초 안으로 겹치면 손으로 고친 것이 덮어써질 수 있다(저장 직전에 판을 다시 보지만 이름 바꾸기와의 사이는 막지 못한다). 기본 정책과 다른 표는 화면에서 고치지 않는다.
- 지난 결정은 최근 200개까지 보인다. 녹화 중인 녹화는 화면이 보이는 동안 2초마다 다시 읽는다.
- 사이드 패널은 없다(3-3의 선택 작업, 하지 않음).

## 시험

```bash
cargo test --workspace                                               # 브라우저 없이 도는 시험
cargo test -p pegboard-cli --test e2e_isolation -- --ignored --test-threads=1       # 격리 시험 묶음 (CLI)
cargo test -p pegboard-cli --test e2e_mcp_isolation -- --ignored --test-threads=1   # 격리 시험 묶음 (MCP)
cargo test --workspace -- --ignored --test-threads=1                 # 실제 브라우저를 띄우는 전체 시험 (몇 분, 창이 뜬다)
cargo test -p pegboard-core --test e2e_clipboard -- --ignored --test-threads=1  # 클립보드 시험
cargo test -p pegboard-cli --test e2e_recording -- --ignored --test-threads=1 --skip diag_   # 녹화 시험 (2b)
cargo test -p pegboard-core --test e2e_replay -- --ignored --test-threads=1     # 재생 화면 시험 (2b, 3-3)
PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<Pegboard.app> cargo test -p pegboard-core --test e2e_webui -- --ignored --test-threads=1   # chrome://pegboard (3-3, 포크만)
cargo test -p pegboard-cli --release --test e2e_recording recording_overhead_meets_the_targets -- --ignored --nocapture   # 녹화가 명령에 더하는 시간 (배포용 빌드)
PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<Pegboard.app> PEGBOARD_TEST_APP=<Pegboard.app> \
  cargo test --workspace -- --ignored --test-threads=1 --skip diag_    # 같은 시험을 포크 구성으로 (데몬이 포크를 파이프로 띄운다)
```

포크 구성(`PEGBOARD_TEST_BROWSER=fork:<앱>`)에서는 데몬이 포크를 `--remote-debugging-pipe --pegboard-no-daemon --use-mock-keychain`으로 띄우고 브리지는 `Pegboard` 도메인 판을 쓴다. 포크에서만 도는 시험이 있다: `e2e_domain`(도메인, 확인 창의 도메인 검사, 에이전트 창 표시와 숨기기), `e2e_branding`(제품 이름, 로그인·비밀번호 기본값), `e2e_confirm`의 확인 창 시험(순정에서는 API 구독자가 답하는 시험만 돌고, 답할 곳이 없어야 하는 시험은 순정 전용이다), `e2e_bootstrap`(앱이 데몬을 띄우고 다시 띄우고 끈다. `package-dev.sh`로 만든 앱을 `PEGBOARD_TEST_APP`에 준다), `e2e_browser`의 `hosted_start_closes_leftover_agent_tabs`. 순정 구성에서는 건너뛴다. 3a 때 알려진 실패 둘(`e2e_isolation::unattributed_download_is_deleted`, `e2e_policy::second_session_cannot_widen_a_pinned_profile`, 둘 다 `pegboard-cli`)은 3b 끝의 순정 구성 전체 실행(2026-11-25)에서 통과했다. 전체 실행 뒤에는 시험이 남긴 agent-browser 데몬이 남을 수 있다(`pkill -f vendor/agent-browser/agent-browser`).

클립보드 시험과 MCP 격리 시험 묶음의 `mcp_agent_cannot_write_the_clipboard`는 시스템 클립보드를 저장하고 표식을 넣었다가 되돌린다(비어 있었으면 다시 비운다). 텍스트가 아닌 내용(그림, 서식 있는 글)이 있으면 돌지 않는다. 돌리기 전에 `printf x | pbcopy`처럼 클립보드를 일반 텍스트로 바꿔 둔다.

녹화 시험의 `diag_bridge_worker_stop_and_wake`는 측정용 진단이다(약 15분, 판정하지 않는다). 위처럼 `--skip diag_`로 뺀다(전체 시험 `cargo test --workspace -- --ignored`에도 들어 있으니 거기에도 `--skip diag_`를 붙인다). `recording_overhead_meets_the_targets`는 디버그 빌드로도 돌지만 기준(중앙값 60ms)은 배포용 빌드에 대한 것이다.

격리 시험 묶음의 `agent_actions_do_not_change_the_humans_active_tab`은 시험용 브라우저 창이 완전히 가려지거나, 최소화되거나, 다른 Space에 있거나, 화면이 잠긴 상태면 "cannot determine"으로 실패한다(활성 탭을 `visibilityState`로 판정하기 때문이다). 시험 중에는 그 창을 가리지 않는다. `mcp_agent_cannot_reach_pegboards_own_ports_or_the_private_network`는 기본 경로의 네트워크 인터페이스에 사설(RFC 1918) IPv4 주소가 있어야 돈다.

실제 브라우저를 띄우는 시험은 `#[ignore]`가 붙어 있고, 임시 `PEGBOARD_HOME`에서 돌며 끝나면 브라우저를 정리한다. 격리 시험 묶음 둘은 에이전트가 할 수 있는 일을 시도한다. CLI 묶음(`crates/pegboard-cli/tests/e2e_isolation.rs`)은 세션 핸들 하나로 agent-browser 명령만 쓰는 에이전트가 사람 프로필, 다른 세션, 세션 밖의 브라우저, 토큰에 닿지 못함을 확인한다(CLI 전체를 가진 에이전트는 사람의 권한이라 정책을 넓히는 시도는 다루지 않는다). MCP 묶음(`e2e_mcp_isolation.rs`)은 MCP 도구만으로 같은 것에 더해 더 넓은 정책과 세션 밖에 남는 탭에 닿지 못함을 확인한다. 시험마다 새 브라우저를 띄우며, 이후 모든 단계에서 유지한다. 손으로 하는 확인은 [docs/phase1-manual-checks.md](docs/phase1-manual-checks.md), [docs/phase2a-manual-checks.md](docs/phase2a-manual-checks.md), [docs/phase2b-manual-checks.md](docs/phase2b-manual-checks.md).

시험용 환경 변수는 모두 `PEGBOARD_TEST_HOOKS`를 함께 줄 때만 읽는다(실제 사용에서는 주지 않는다): `PEGBOARD_TEST_HOST_RULES`, `PEGBOARD_TEST_BROWSER_HOST_RULES`, `PEGBOARD_TEST_IP_SPACE_OVERRIDES`, `PEGBOARD_TEST_LAUNCH_LOG`, `PEGBOARD_TEST_IDLE_SECS`, `PEGBOARD_TEST_DOWNLOAD_LIMITS`, `PEGBOARD_TEST_NO_CLIPBOARD_SHIELD`, 그리고 2b의 `PEGBOARD_TEST_CAPTURE_DELAY_MS`(직후 캡처를 늦춘다), `PEGBOARD_TEST_EVENT_DELAY_MS`(녹화기가 주 프레임 탐색 이벤트를 늦게 처리한다), `PEGBOARD_TEST_PRUNE_SECS`(정리 주기), `PEGBOARD_TEST_REPLAY_TTL_SECS`(재생 링크의 수명), `PEGBOARD_TEST_OPEN_LOG`(CLI가 `recording open`에서 `open`을 부르지 않고 링크를 그 파일에 적는다). `PEGBOARD_TEST_HOOKS`는 데몬의 시험용 메서드와 진단 기록(daemon.log)도 켠다. 2b의 시험용 메서드는 모두 세션 토큰이 필요하다: `test.recordTarget`(탭이 녹화되는지), `test.setScreen`(세션의 화면 기록을 끄고 켠다), `test.dropRecorder`(녹화기 연결을 끊어 둔다), `test.detachBridge`(브리지가 워커에서 떨어진다). 3a의 `test.linkStats`(데몬의 한 브라우저 연결 위에 열린 가상 연결 수)도 세션 토큰이 필요하다. 3b: `PEGBOARD_TEST_CONFIRM_TIMEOUT_MS`(확인 대기를 줄이기만 한다. 데몬에는 자동으로 답하는 훅이 없다), `PEGBOARD_TEST_BROWSER_NO_HOOKS`(시험 데몬이 띄우는 포크의 환경에서 `PEGBOARD_TEST_HOOKS`를 뺀다). 포크 브라우저 자신의 시험 훅은 브라우저 환경에 `PEGBOARD_TEST_HOOKS`가 있고 빌드가 GN 인자 `pegboard_test_hooks`를 켰을 때만 읽는다: `PEGBOARD_TEST_DIALOG_LOG`(확인 창과 알림이 보인 글, 키 창, 누름을 한 줄씩), `PEGBOARD_TEST_DIALOG_ANSWER`(`<세션 이름>=<답>` 쉼표 목록, `*`는 나머지. 답 `approve`, `deny`, `allowForSession`, `none`, 알림의 `restart`, `close`), `PEGBOARD_TEST_DIALOG_ANSWER_AFTER_MS`(기본 1,700), `PEGBOARD_TEST_DIALOG_INPUT_AT_MS`(잠금 중 클릭). `PEGBOARD_TEST_MCP_SLOW_CREATE`는 디버그 빌드의 MCP 서버에만 있다.

## 라이선스

이 저장소의 코드는 MIT([LICENSE](LICENSE)). 동봉하는 agent-browser는 Apache-2.0이다([THIRD_PARTY.md](THIRD_PARTY.md)).
