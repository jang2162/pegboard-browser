<!-- source: docs/manual/en/getting-started.md @ v156.0.8078.159-pb.9 -->
# 시작하기

Pegboard를 설치하고 터미널에서 첫 에이전트 세션을 실행합니다. Pegboard를 처음 쓰는 사람을 위한 문서입니다.

## 요구 사항

- macOS 13 이상, Apple 실리콘(arm64). 다른 시스템은 지원하지 않습니다.

## 1. 앱 설치하기

1. [최신 릴리스](../../../../../releases/latest)에서 `Pegboard-<version>.dmg`를 받으세요.
2. DMG를 열어 **Pegboard**를 **응용 프로그램**으로 끌어다 놓으세요. 그다음 DMG를 꺼내세요.
3. 응용 프로그램 폴더에서 **Pegboard**를 열고, 내려받은 앱을 열겠다고 확인하세요.

> [!WARNING]
> DMG 안에서 Pegboard를 실행하지 마세요. macOS가 임시 경로에서 실행해 업데이트가 되지 않습니다.

브라우저가 열립니다. 에이전트 세션을 실행하는 백그라운드 프로세스인 Pegboard 데몬도 함께 시작됩니다.

## 2. CLI를 PATH에 넣기

CLI는 앱 안에 있습니다. 링크를 걸면 설치된 앱과 늘 같은 버전입니다.

```bash
mkdir -p ~/.local/bin
ln -s /Applications/Pegboard.app/Contents/Helpers/pegboard ~/.local/bin/pegboard
```

`~/.local/bin`이 `PATH`에 없으면 셸 설정에 더하세요. 그다음 CLI가 데몬에 닿는지 확인하세요.

```bash
pegboard browser status
```

출력은 이런 꼴입니다.

```text
running pid <pid> chrome <Chromium version> sessions 0
daemon <version>
```

## 3. 세션 만들기

```bash
pegboard session create --name "Research" --url https://example.com
```

이 명령은 세션 핸들을 출력합니다. `s_`와 여덟 글자, 점, 토큰으로 된 글입니다. 새 탭그룹이 있는 에이전트 창이 열립니다.

핸들은 세션의 열쇠입니다. 명령줄 인자는 다른 프로세스가 볼 수 있으므로 환경 변수에 넣으세요.

```bash
export PEGBOARD_SESSION='<session-handle>'
```

## 4. 페이지 조작하기

```bash
pegboard snapshot -i
pegboard get title
```

`snapshot -i`는 페이지의 조작할 수 있는 요소를 `@e1` 같은 참조와 함께 보여 줍니다. 참조로 요소를 조작하세요.

```bash
pegboard click @e1
```

## 5. 세션을 닫고 되돌아보기

```bash
pegboard session close "$PEGBOARD_SESSION"
pegboard recording list
```

세션을 닫으면 탭이 닫히고, 세션의 파일이 지워지고, 녹화가 끝납니다. 목록의 첫 칸이 녹화 ID입니다. 그 ID로 녹화를 여세요.

```bash
pegboard recording open <recording-id>
```

## Pegboard 브라우저

Pegboard는 Chromium 브라우저이고, 평소 브라우저로도 쓸 수 있습니다.

- 에이전트는 제목이 「Pegboard 에이전트」이고 짙은 호박색 테마인 창에서 일합니다. 내 창과 프로필은 따로입니다.
- 구글 로그인, 비밀번호 저장, 자동 로그인, 패스키 저장은 기본으로 꺼져 있습니다. 설정에서 켤 수 있습니다.
- 메뉴와 창은 지금 한국어입니다.

## 업데이트

앱은 켤 때와 하루에 한 번 업데이트를 확인합니다. 업데이트를 뒤에서 내려받고, 앱을 끌 때 설치합니다.

바로 업데이트하려면 **Pegboard → 업데이트 확인…**을 고르세요.

채널은 **Pegboard → 업데이트 채널**에서 고릅니다.

- **정식**이 기본입니다.
- **시험**은 먼저 나오는 시험 빌드도 받습니다.

`156.0.8078.159-pb.8`까지는 메뉴의 이름이 **안정**과 **카나리**입니다.

시험에서 정식으로 바꾸면 더 높은 정식 버전이 나올 때까지 지금 버전에 머뭅니다.

## 제거

1. Pegboard를 끄세요.
2. `/Applications/Pegboard.app`과 링크 `~/.local/bin/pegboard`를 지우세요.
3. `~/Library/Application Support/Pegboard`와 `~/Library/Application Support/Pegboard Agent`를 지우세요.
4. 키체인 접근에서 `Pegboard Safe Storage` 항목을 지우세요.

> [!WARNING]
> 3단계는 북마크, 로그인, 녹화를 지웁니다. 남길 것은 먼저 복사하세요.

다음: [MCP 클라이언트 연결하기](how-to/connect-an-mcp-client.md)
