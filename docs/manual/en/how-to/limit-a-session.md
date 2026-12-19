# Limit what a session can do

Set a policy when you create a session. This page is for people who decide what an agent may reach.

A policy is fixed when the session is created. The options are the same for `pegboard session create` and `pegboard mcp`.

## Allow only some sites

```bash
pegboard session create --name "Docs" --allow-domain docs.example.com,example.org
```

The session can open these domains and their subdomains, and nothing else. Without the option, any public site is open.

- Private network addresses are closed. `--allow-private-network` opens them.
- `localhost` is open. `--no-localhost` closes it. With `--allow-domain`, add `localhost` to the list to keep it open.

## Block kinds of commands

```bash
pegboard session create --name "Read only" --deny eval,download,upload,state
```

| Class | Default | Examples |
| --- | --- | --- |
| `navigate`, `click`, `fill`, `snapshot`, `scroll`, `wait`, `read`, `get`, `interact` | Allowed | `open`, `click`, `fill`, `snapshot`, `tab` |
| `eval` | Allowed | `eval`, `wait --fn` |
| `download` | Allowed, into the session's own folder | A download the page starts |
| `upload` | Asks you | `upload <selector> <file>` |
| `state` | Asks you | `cookies set`, `storage local set` |
| `clipboard` | Denied | Copy, cut and paste in the page |

> [!WARNING]
> A session that may run `eval` can also write cookies and storage or navigate with a script. If you deny `state` or `navigate`, deny `eval` too.

## Skip the question

`--allow` runs a class without asking you:

```bash
pegboard session create --name "Upload reports" --allow upload --upload-dir ~/Reports
```

- `--allow upload` needs `--upload-dir`. The agent can only name files directly inside that folder.
- `--allow state` writes cookies and storage without asking.
- `--allow clipboard` opens the system clipboard.

## Sessions in the same profile

Address rules and the clipboard rule apply to a whole profile. While a session is open, another session in the same profile must use the same rules. Otherwise it fails with `profile_policy_conflict`. Use [another profile](separate-logins.md) for different rules.

## Idle sessions

A session closes one hour after its last command. `--no-expire` keeps it open.

## Rules for every session on this Mac

From canary `156.0.8078.157-pb.5`, the `[policy]` table in `config.toml` sets rules no session can exceed. See [Configuration](../configuration.md#policy).

Next: [Answer an agent's requests](answer-requests.md)
