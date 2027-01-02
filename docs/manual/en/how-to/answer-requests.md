# Answer an agent's requests

Decide whether an agent may upload a file or write cookies and storage. This page is for the person at the browser.

By default Pegboard asks you before each `upload` and `state` command. The agent waits. If you do not answer within 60 seconds, the request is denied.

## In the dialog

A dialog opens above the session's agent window.

1. Check the session ID and profile in the first line. The agent chooses the session's name, so do not rely on the name.
2. Read what it asks for. An upload shows the page, the full path of each file and its size.
3. Choose an answer:
   - **허용** (Allow) runs this command.
   - **거부** (Deny) refuses it. Esc or closing the dialog does the same.
   - **이 세션에서 계속 허용** (Allow for this session) stops asking for this class in this session. For uploads it appears only when the session has `--upload-dir`.

The buttons work one second after the dialog opens, so that a stray click does not approve anything. The dialog does not take the keyboard focus.

> [!WARNING]
> If you allow an upload, the agent and the page can both read the contents of the file.

## In the Pegboard page

`chrome://pegboard` shows waiting requests too, with **거부** before **허용**. Answer in either place. The other one closes. **요청** (Requests) also lists past requests.

From canary `156.0.8078.159-pb.9`:

- **에이전트 창 보기** (Show agent window) on a request brings the agent's window forward. It does not answer. When you come back, the answer buttons wait one second again.
- While you look at another view, the top of the page shows how many requests wait and how long the first of them still has. Choose it to go to that request.
- **녹화 보기** (Show recording) next to a past request opens the recording at that command.

## What the agent sees

A refused command fails with `policy_denied` and a reason:

| Reason | Meaning |
| --- | --- |
| `denied` | You refused |
| `timed_out` | No answer within 60 seconds |
| `no_responder` | Nothing could show the request |
| `cancelled` | The session closed or the daemon stopped |
| `stale` | You allowed it, but the tab had moved to another site |
| `unknown_origin` | Pegboard could not tell which site the command was for |

An agent cannot answer its own request with an MCP tool. There is no CLI command for it either.

To stop the questions, set a policy when you create the session. See [Limit what a session can do](limit-a-session.md).

Next: [Review recordings](review-recordings.md)
