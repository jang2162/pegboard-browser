<!-- source: docs/manual/en/how-to/connect-an-mcp-client.md @ v156.0.8078.159-pb.9 -->
# MCP 클라이언트 연결하기

Model Context Protocol(MCP)로 에이전트에게 브라우저 도구를 줍니다. 코딩 에이전트 같은 MCP 클라이언트를 쓰는 사람을 위한 문서입니다.

> [!IMPORTANT]
> 에이전트에게는 CLI가 아니라 MCP 서버를 주세요. 셸에서 `pegboard`를 실행할 수 있는 에이전트는 사람과 같은 권한을 가집니다. 더 넓은 정책의 세션을 만들 수 있습니다.

## 서버 넣기

클라이언트의 MCP 설정에 아래를 넣으세요. 셸의 `PATH`를 읽지 않는 클라이언트가 많으므로 전체 경로를 쓰세요.

```json
{
  "mcpServers": {
    "pegboard": {
      "command": "/Applications/Pegboard.app/Contents/Helpers/pegboard",
      "args": ["mcp", "--allow-domain", "example.com"]
    }
  }
}
```

`mcp` 뒤의 옵션은 이 서버가 만드는 모든 세션의 정책입니다. 에이전트는 바꿀 수 없습니다. [세션이 할 수 있는 일 제한하기](limit-a-session.md)를 보세요.

브라우저가 떠 있지 않으면 `pegboard mcp`가 띄웁니다.

시험 채널의 `156.0.8078.159-pb.9`부터는 Pegboard가 이 설정을 만들어 줍니다. `chrome://pegboard`를 열고, 에이전트가 열 수 있는 도메인을 입력하고, **설정 복사**를 누르세요. 아직 아무것도 녹화하지 않았으면 첫 화면에 있고, **설정**의 「에이전트 연결」에는 늘 있습니다. 도메인을 잘못 적으면 복사되지 않습니다.

## 도구 고르기

`--tools`로 에이전트가 받을 브라우저 동작을 고릅니다. 기본은 `core,tabs`입니다.

| 묶음 | 도구 |
| --- | --- |
| `core` | 페이지 동작: 열기, 스냅숏, 클릭, 입력, 읽기 등 |
| `tabs` | 세션의 탭을 열고, 보고, 고르고, 닫기 |
| `state` | 쿠키와 웹 저장소 |
| `network` | 네트워크 요청, 콘솔 메시지, 페이지 오류, 웹 바이탈, 접근성 검사 |
| `all` | 위 전부 |

세션, 녹화, 파일 도구는 늘 켜져 있습니다.

## 세션이 시작되고 끝나는 과정

1. 에이전트가 `pegboard_session_create`를 부르고 세션 ID를 받습니다.
2. 그 ID를 다른 도구의 `sessionId`에 넣습니다. 토큰은 서버 프로세스 안에만 있습니다.
3. 클라이언트가 서버를 끝내면 서버가 자기가 만든 세션을 닫습니다.

서버 하나가 세션 16개까지 동시에 열 수 있습니다. 서버는 자기 세션만 봅니다.

## 내가 만든 세션 넘기기

클라이언트 설정의 `env`에서 `PEGBOARD_SESSION`을 그 세션의 핸들로 정하세요. 세션은 자기 정책을 그대로 쓰고, 서버는 그 세션을 닫지 않습니다.

## 클라이언트 없이 서버 확인하기

아래 명령은 세션을 하나 만들고, 결과를 출력하고, 세션을 다시 닫습니다.

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"pegboard_session_create","arguments":{"url":"https://example.com"}}}' | pegboard mcp --allow-domain example.com
```

## 운영자 모드

`pegboard mcp --operator`는 모든 세션을 보고 닫고, 모든 녹화를 읽고, 프로필을 관리하고, 브라우저를 끌 수 있습니다. 내가 쓰는 도구를 위한 모드입니다. 에이전트에게 주지 마세요.

다음: [세션이 할 수 있는 일 제한하기](limit-a-session.md)
