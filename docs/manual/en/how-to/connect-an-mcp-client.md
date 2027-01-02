# Connect an MCP client

Give an agent browser tools through the Model Context Protocol (MCP). This page is for people who use an MCP client, such as a coding agent.

> [!IMPORTANT]
> Give agents the MCP server, not the CLI. An agent that can run `pegboard` in a shell has your rights: it can create sessions with a wider policy.

## Add the server

Add this to your client's MCP settings. Many clients do not read your shell's `PATH`, so use the full path:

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

The options after `mcp` are the policy of every session this server creates. The agent cannot change them. See [Limit what a session can do](limit-a-session.md).

If the browser is not running, `pegboard mcp` starts it.

From canary `156.0.8078.159-pb.9`, Pegboard writes this setting for you. Open `chrome://pegboard`, type the domains the agent may open, and choose **설정 복사** (Copy setting). The form is on the first page until something is recorded, and always in **설정** (Settings) under **에이전트 연결** (Connect an agent). It copies nothing while a domain is not valid.

## Choose the tools

`--tools` selects which browser actions the agent gets. The default is `core,tabs`.

| Bundle | Tools |
| --- | --- |
| `core` | Page actions: open, snapshot, click, fill, get and others |
| `tabs` | Open, list, select and close tabs of the session |
| `state` | Cookies and web storage |
| `network` | Network requests, console messages, page errors, web vitals and accessibility checks |
| `all` | All of the above |

The session, recording and file tools are always on.

## How a session starts and ends

1. The agent calls `pegboard_session_create` and gets a session ID.
2. It passes that ID as `sessionId` to the other tools. The token stays inside the server process.
3. When the client stops the server, the server closes the sessions it created.

One server can have 16 sessions open at once. It sees only its own sessions.

## Hand over a session you created

Set `PEGBOARD_SESSION` to the session's handle in the `env` of the client's settings. The session keeps its own policy, and the server does not close it.

## Check the server without a client

This creates one session, prints the results and closes the session again:

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"pegboard_session_create","arguments":{"url":"https://example.com"}}}' | pegboard mcp --allow-domain example.com
```

## Operator mode

`pegboard mcp --operator` can list and close every session, read every recording, manage profiles and stop the browser. It is for your own tools. Do not give it to an agent.

Next: [Limit what a session can do](limit-a-session.md)
