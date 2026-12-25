# Troubleshooting

Find the symptom, its cause and what to do. This page is for anyone for whom something does not work.

## Installation and updates

### The app never updates

**Cause:** The app runs from inside the DMG, so macOS keeps it in a temporary path.

**Solution:** Quit it, drag **Pegboard** to **Applications** and open it from there.

### No page loads after the first start

**Cause:** macOS is asking for access to `Pegboard Safe Storage` in the Keychain, and every request waits for the answer. This happens when another build of Pegboard created the item.

**Solution:** Enter your login password in the Keychain dialog and choose **항상 허용** (Always Allow).

## Sessions

### `no session: pass --session or set PEGBOARD_SESSION`

**Cause:** A browser command has no session.

**Solution:** Set `PEGBOARD_SESSION` to the handle that `pegboard session create` printed.

### A command ends with exit code 3

**Cause:** Pegboard is not running.

**Solution:** Open the app, or run `pegboard browser start`. Create a new session, because sessions do not survive a restart.

### `session_not_found`

**Cause:** The handle is wrong, or the session closed. A session closes after one idle hour.

**Solution:** Create a new session. Add `--no-expire` if it must wait longer.

### `policy_denied`

**Cause:** The session's policy refused the command, or nobody allowed the request. The message names the class and the option.

**Solution:** Create a session with the policy you want. A policy cannot change later. See [Limit what a session can do](how-to/limit-a-session.md).

### `profile_policy_conflict`

**Cause:** An open session in the same profile has other address or clipboard rules.

**Solution:** Close that session, or use [another profile](how-to/separate-logins.md).

### `tab_gone`

**Cause:** The session has no tab left.

**Solution:** Open one with `pegboard open <url>` or `pegboard tab new <url>`.

### A site loads, but its live updates do not

**Cause:** Pegboard blocks unencrypted `ws:` connections to other sites.

**Solution:** Use a site that offers `wss:`. Sessions with `--allow-private-network` may open `ws:` connections.

## MCP

### The client cannot start the server

**Cause:** The client does not read your shell's `PATH`.

**Solution:** Use `/Applications/Pegboard.app/Contents/Helpers/pegboard` as `command`.

### Every tool returns `not_running`

**Cause:** Someone stopped the browser. The server does not start it again.

**Solution:** Open Pegboard and restart the MCP server in your client.

### The client gives up while a request waits

**Cause:** The client's tool timeout is shorter than the 60 seconds you have to answer.

**Solution:** Raise the client's timeout, or set a policy that does not ask.

## Recordings

### The replay shows no picture

**Cause:** The site is in `screen_off_domains`, the recording reached its size limit, or old pictures were deleted.

**Solution:** The replay names the reason. Change the limits in [Configuration](configuration.md#recording).

## Remote control

### The relay is offline

**Cause:** The other Mac sleeps, or its relay is not running.

**Solution:** Wake it and run `pegboard relay status` there. `pegboard relay install` starts the relay at login.

### `relay_version`

**Cause:** The two Macs run versions that cannot talk to each other.

**Solution:** Update Pegboard on both.

## The daemon

### "Pegboard 에이전트 데몬이 종료되었습니다" appears

**Cause:** The daemon stopped several times within a minute, so the browser no longer restarts it.

**Solution:** Choose **다시 시작** (Restart). If it happens again, read `~/Library/Application Support/Pegboard Agent/daemon.log` and open an issue. Remove private addresses from what you post.

## What Pegboard does not protect against

- An agent with a shell can run the `pegboard` CLI with your rights.
- Pictures in a recording are not masked.
- The address rules decide by host name. A site that changes its DNS answer can reach a private address for a request.
- Any program you run on this Mac can talk to the daemon.

Back to [Getting started](getting-started.md)
