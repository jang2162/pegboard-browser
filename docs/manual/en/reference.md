# Reference

Look up commands, MCP tools, exit codes and file locations. This page is for people who already use Pegboard.

`pegboard <command> --help` prints the options of each command group. `--json` before a command prints one line of JSON.

## Commands

### Browser

| Command | Description |
| --- | --- |
| `pegboard browser start` | Open Pegboard and wait until its daemon answers |
| `pegboard browser stop [--yes]` | Quit Pegboard with all its windows. `--yes` skips the question |
| `pegboard browser status` | Show whether it runs, its version and the number of sessions |
| `pegboard browser list [--details]` | Show this Mac's browser and the account's relays (canary) |

### Sessions and files

| Command | Description |
| --- | --- |
| `pegboard session create` | Create a session and print its handle |
| `pegboard session list` | List open sessions. Tokens are not shown |
| `pegboard session info <id>` | Show a session and its policy |
| `pegboard session close <id> [--keep-tabs]` | Close a session. `--keep-tabs` leaves its tabs open without a group |
| `pegboard files list` | List the session's downloads, screenshots and PDFs |

Options of `session create`:

| Option | Description |
| --- | --- |
| `--name <name>` | A name to recognize the session by |
| `--url <url>` | The first page |
| `--profile <name>` | The agent profile. The default is `default` |
| `--browser <browser>` | `local`, a relay, or `ssh://[user@]host[:port]` (canary) |

Policy options, for `session create` and `mcp`:

| Option | Description |
| --- | --- |
| `--allow <class,...>` | Run `upload` or `state` without asking, or open `clipboard` |
| `--deny <class,...>` | Deny classes without asking |
| `--allow-domain <domain,...>` | Open only these domains and their subdomains |
| `--allow-private-network` | Open private network addresses |
| `--no-localhost` | Close `localhost` |
| `--upload-dir <dir>` | The folder uploads come from |
| `--no-expire` | Do not close the session when it is idle |
| `--record <network,console>` | Record network requests or console messages too |

### Profiles

| Command | Description |
| --- | --- |
| `pegboard profile list` | List agent profiles |
| `pegboard profile create <name>` | Create an agent profile |
| `pegboard profile open <name>` | Open a window of the profile |
| `pegboard profile delete <name>` | Delete a profile that no session uses |

### Recordings

| Command | Description |
| --- | --- |
| `pegboard recording list` | List recordings. Filter with `--session <id>`, `--failed` or `--kept` |
| `pegboard recording show <id>` | Print the action log |
| `pegboard recording open <id>` | Open the replay |
| `pegboard recording keep <id>`, `unkeep <id>` | Protect a recording from deletion, or stop protecting it |
| `pegboard recording delete <id>` | Delete a finished recording |
| `pegboard recording prune [--dry-run]` | Apply the retention limits now |

With `--json`, `recording list` prints `recordings`, `totalBytes` and `keptBytes`. The filters change `recordings` only.

### Remote control (canary)

| Command | Description |
| --- | --- |
| `pegboard login --server <url>` | Join an account. The first device adds `--bootstrap <code>` |
| `pegboard logout`, `pegboard whoami` | Leave the account, or show it |
| `pegboard approve <code>` | Approve a new device or relay, in a terminal only |
| `pegboard device list`, `log`, `remove <device>` | Show devices, show the account log, remove a device |
| `pegboard relay enroll --server <url>` | Make this Mac a relay |
| `pegboard relay install`, `uninstall`, `run`, `status`, `forget` | Manage the relay on this Mac |
| `pegboard relay grant`, `ungrant <relay> <device> [--level <level>]` | Give or take access to a relay |
| `pegboard relay rename <relay> <name>`, `remove <relay>` | Rename or remove a relay |

Levels that do something today are `use`, `manage`, `recording-read` and `confirm`, and from canary `156.0.8078.157-pb.6` also `screen-view` and `screen-input`. `credential-provide` is reserved for a feature no release offers yet.

## Browser commands

Any other command runs in the session named by `PEGBOARD_SESSION`. Pegboard passes it to the built-in [agent-browser](https://github.com/vercel-labs/agent-browser) 0.42.0. Only these commands are allowed:

| Purpose | Commands |
| --- | --- |
| Navigate | `open`, `back`, `forward`, `reload`, `frame` |
| Read | `snapshot`, `get`, `is`, `screenshot`, `pdf`, `highlight` |
| Act | `click`, `dblclick`, `hover`, `focus`, `check`, `uncheck`, `select`, `drag`, `mouse`, `find`, `dialog` |
| Type | `fill`, `type`, `press`, `keyboard` |
| Scroll and wait | `scroll`, `scrollintoview`, `wait` |
| Tabs | `tab`, `tab list`, `tab new`, `tab close` |
| Scripts and files | `eval`, `upload` |
| State | `cookies`, `cookies get`, `cookies set`, `storage local`, `storage session` |
| Diagnose | `console`, `errors`, `network requests`, `vitals`, `a11y`, `set viewport` |

Pages can have `http:`, `https:`, `data:` and `about:blank` addresses. Others, such as `file:` and `chrome:`, are refused.

## MCP tools

| Group | Tools | Available |
| --- | --- | --- |
| Sessions | `pegboard_session_create`, `_list`, `_info`, `_close` | Always |
| Recordings | `pegboard_recording_list`, `_get` | Always |
| Files and browser | `pegboard_files_list`, `pegboard_browser_status` | Always |
| Browser actions | `pegboard_open`, `pegboard_snapshot`, `pegboard_click` and one tool for each other command | By `--tools` |
| Operator | `pegboard_profile_list`, `_create`, `_delete`, `pegboard_browser_stop`, `pegboard_recording_keep`, `_delete` | `--operator` only |

Text that comes from a page is returned between `AGENT_BROWSER_PAGE_CONTENT` markers with a random value. An agent can then tell it from Pegboard's own text.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | The command failed, or the policy refused it |
| `2` | Wrong usage, or a command Pegboard does not allow |
| `3` | Pegboard is not running |

## Limits

| What | Limit |
| --- | --- |
| Answer to a request | 60 seconds |
| Idle session | 1 hour |
| Sessions of one MCP server | 16 |
| One downloaded file | 200 MiB, and 1 GiB for a session |
| Files in one upload that asks you | 16 files, 200 MiB each |
| Screenshot returned through MCP | 5 MiB |

## Files

| Path | Contents |
| --- | --- |
| `~/Library/Application Support/Pegboard` | Browser data: your profiles and the agent profiles |
| `~/Library/Application Support/Pegboard Agent` | The Pegboard home: settings, recordings, session files, `daemon.log` |

Next: [Troubleshooting](troubleshooting.md)
