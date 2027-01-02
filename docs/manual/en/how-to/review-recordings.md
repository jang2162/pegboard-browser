# Review recordings

Find out what an agent did in a session. This page is for anyone who uses agent sessions.

Pegboard records every session. You do not have to turn it on. Recordings stay on this Mac.

## What a recording keeps

| Part | Default | Contents |
| --- | --- | --- |
| Action log | On | Each command, its masked arguments, result, time and page address |
| Screen | On | Pictures of the session's tabs, at most two a second, and one after each command |
| Pages visited | On | Tabs opened and closed, and address changes |
| Network | Off | Method, address, status, size and time of requests. Never headers or bodies |
| Console | Off | Console messages and page errors |

Turn on the last two for a session with `--record network,console`.

> [!WARNING]
> Pictures are not masked. Card numbers, one-time codes and passwords shown as plain text appear as they were on the screen. Console messages can contain secrets too.

Add sites you never want pictured to [`screen_off_domains`](../configuration.md#recording).

## Find and open a recording

```bash
pegboard recording list
pegboard recording list --failed
pegboard recording show <recording-id>
pegboard recording open <recording-id>
```

`show` prints the action log. `open` shows the replay in `chrome://pegboard`.

The replay starts just before the first failure, refusal or possible action by a person. Use the marks on the timeline or the left and right arrow keys to move between actions.

From canary `156.0.8078.159-pb.9`, **녹화 보기** (Show recording) on an open session in `chrome://pegboard` opens its recording at the last action. New actions are shown as they come, until you choose another action or turn off **마지막 동작 따라가기** (Follow the last action).

## Keep, delete and clean up

Pegboard deletes a recording 14 days after it ends. When all recordings exceed 5 GB, it deletes the oldest pictures first. Change the limits in [Configuration](../configuration.md#recording).

```bash
pegboard recording keep <recording-id>
pegboard recording unkeep <recording-id>
pegboard recording delete <recording-id>
pegboard recording prune --dry-run
```

A kept recording is never deleted by these rules, and its size does not count. In `chrome://pegboard`, **보관** and **보관 해제** on a recording are `keep` and `unkeep`.

## Save files a session made

Downloads, screenshots and PDFs belong to the session, not to the recording. Closing the session deletes them. List them first and copy what you need:

```bash
pegboard files list
```

They are in `~/Library/Application Support/Pegboard Agent/sessions/<session-id>/files`.

From canary `156.0.8078.159-pb.9`, **세션 닫기** (Close session) in `chrome://pegboard` says that files are deleted, and closes the session when you press it again.

Next: [Separate logins with profiles](separate-logins.md)
