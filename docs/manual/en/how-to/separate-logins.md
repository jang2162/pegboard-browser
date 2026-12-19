# Separate logins with profiles

Keep the accounts of one agent away from another. This page is for people who run agents with different logins.

Sessions in the same agent profile share cookies and storage. Sessions in different profiles do not. Your own profile is never shared with agents.

## Create a profile and sign in

```bash
pegboard profile create work
pegboard profile open work
```

`open` shows a window of the profile, where you can sign in yourself.

> [!WARNING]
> Pictures of a session's tabs are recorded. Sign in with `pegboard profile open`, not in a running session's tab.

An agent that uses the MCP server can choose any existing agent profile by name. Treat an account you sign in to there as one that agents can use.

## Use the profile

```bash
pegboard session create --name "Work" --profile work
```

Without `--profile`, a session uses the profile `default`.

## List and delete

```bash
pegboard profile list
pegboard profile delete work
```

A profile with an open session cannot be deleted.

Next: [Control a browser on another Mac](control-another-mac.md)
