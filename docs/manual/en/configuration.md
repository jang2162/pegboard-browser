# Configuration

Look up the settings files and environment variables. This page is for people who change Pegboard's defaults.

Both files are in the Pegboard home, `~/Library/Application Support/Pegboard Agent`. They do not exist until you create them, and the defaults below apply. Unknown keys are errors.

## config.toml

The daemon reads this file when it starts. Canary `156.0.8078.157-pb.5` and later also pick up changes to `[recording]` and `[policy]` while running. In the stable release, restart the browser after you edit the file:

```bash
pegboard browser stop
pegboard browser start
```

> [!NOTE]
> `pegboard browser stop` closes every Pegboard window, yours too. It asks before it does.

In those canary versions, you can also change both tables in the settings view of `chrome://pegboard`.

### recording

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `max_age_days` | Integer, 1 to 3650 | `14` | Delete a recording this many days after it ends |
| `max_total_gb` | Number, at least 0.001 | `5` | Above this total, delete the oldest pictures first |
| `max_per_recording_gb` | Number, at least 0.001 | `1` | Above this size, a recording stops keeping pictures |
| `screen_off_domains` | List of host names or IP addresses | `[]` | Keep no pictures of these sites and their subdomains |

One GB is 10^9 bytes. Write a non-ASCII domain in its `xn--` form.

```toml
[recording]
max_age_days = 30
screen_off_domains = ["bank.example", "mail.example"]
```

`screen_off_domains` stops pictures only. The action log and the list of visited pages continue.

### policy

Canary `156.0.8078.157-pb.5` and later. Older versions refuse to start with this table. These rules apply to every session on this Mac, whatever its own policy says.

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `deny` | List of classes | `[]` | Deny these classes in every session |
| `never_skip_confirm` | List of `upload`, `state` | `[]` | Always ask, even with `--allow` |
| `force_no_localhost` | Boolean | `false` | Close `localhost` in every session |
| `forbid_private_network` | Boolean | `false` | Refuse `--allow-private-network` |
| `forbid_clipboard` | Boolean | `false` | Refuse `--allow clipboard` |
| `require_allow_domain` | Boolean | `false` | Refuse a session without `--allow-domain` |
| `forbid_record_extras` | List of `network`, `console` | `[]` | Refuse these values of `--record` |

The classes are listed in [Limit what a session can do](how-to/limit-a-session.md#block-kinds-of-commands).

### browser

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `kind` | `"fork"` or `"stock"` | `"fork"` when `Pegboard.app` is installed | The browser `pegboard browser start` runs. `"stock"` is for development only |

## relay.toml

Limits for remote sessions on a Mac that is a relay. The relay reads the file when it starts. Put the keys in a `[remote]` table.

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `profiles` | List of names | `["default"]` | Agent profiles a remote session may use |
| `deny` | List of classes | `["upload"]` | Classes always denied |
| `allow_skip_confirm` | List of `upload`, `state` | `[]` | Classes `--allow` may run without asking |
| `allow_clipboard` | Boolean | `false` | Allow clipboard sessions |
| `allow_private_network` | Boolean | `false` | Allow private network addresses |
| `allow_localhost` | Boolean | `false` | Allow `localhost` |
| `upload_dirs` | List of absolute paths | `[]` | Folders `--upload-dir` may name |
| `max_sessions` | Integer | `8` | Remote sessions open at once |
| `require_allow_domain` | Boolean | `false` | Refuse a session without `--allow-domain` |
| `allow_quit` | Boolean | `true` | Let a device quit this browser |
| `allow_no_expire` | Boolean | `false` | Allow `--no-expire` |
| `allow_login_help` | Boolean | `true` | Reserved for login help, which no release offers yet |
| `confirm_on_relay_screen` | Boolean | `true` | Show requests on this Mac too. `false` is not supported yet |

```toml
[remote]
profiles = ["default", "work"]
max_sessions = 4
require_allow_domain = true
```

To apply a change, run `pegboard relay uninstall` and then `pegboard relay install`.

## Environment variables

| Variable | Description |
| --- | --- |
| `PEGBOARD_SESSION` | The session handle for browser commands, or the session to hand to `pegboard mcp` |
| `PEGBOARD_BROWSER` | The default for `--browser` |
| `PEGBOARD_HOME` | Another Pegboard home. Keep the path short, because it holds a Unix socket |
| `PEGBOARD_SSH_REMOTE_BIN` | The path of `pegboard` on the other Mac for `ssh://`, when it is not in `/Applications` |

Next: [Reference](reference.md)
