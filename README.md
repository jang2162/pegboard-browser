<p align="center"><b>English</b> | <a href="README.ko.md">한국어</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/manual/images/logo-dark.svg">
    <img src="docs/manual/images/logo-light.svg" height="48" alt="Pegboard logo">
  </picture>
</p>

<h1 align="center">pegboard-browser</h1>

<p align="center">Chromium-based browser for AI agents: built-in agent-browser, CLI and MCP, recorded sessions in tab groups, and remote control via relay.</p>

<p align="center">
  <img src="docs/manual/images/pegboard-page.png" width="800" alt="The Pegboard page: an agent asks to upload a file, with Allow and Deny buttons, above the list of two open agent sessions">
</p>

## Overview

An AI agent that drives your everyday browser can reach every account you are signed in to.
Pegboard gives each agent its own session: one tab group in a separate profile, and nothing outside it.
You keep using the same browser in your own profile, and you can read back what the agent did.

Pegboard is for people on a Mac who let coding agents or other AI tools use the web.
Browser automation tools usually attach to a whole browser. Pegboard puts a filtering proxy between the agent and the browser instead.

## Features

- **Keep agents out of your data.** A session sees only its own tabs. Your profile's tabs, cookies and settings stay out of reach.
- **Connect any MCP client.** `pegboard mcp` offers page actions as tools. The same actions work from the `pegboard` CLI.
- **Decide what runs.** Uploads and cookie or storage writes ask you first. You can limit a session to the domains you list.
- **See what happened.** Every session records its actions and its screen, with typed passwords masked in the action log.
- **Review in the browser.** `chrome://pegboard` shows sessions, requests and recordings in one page (canary).
- **Use the browser of another Mac.** Remote control runs over a server you host, encrypted end to end (canary).

Features marked "canary" are in `156.0.8078.157-pb.5` and later canary builds, not yet in the stable release.

## Installation

Requirements: macOS 13 or later on Apple silicon (arm64).

1. Download `Pegboard-<version>.dmg` from the [latest release](../../releases/latest).
2. Open the DMG and drag **Pegboard** to **Applications**. Then eject the DMG.
3. Open **Pegboard** from the Applications folder.

> [!WARNING]
> Do not run Pegboard from inside the DMG. macOS then runs it from a temporary path, and updates do not work.

The CLI is inside the app. Link it into a directory on your `PATH`:

```bash
mkdir -p ~/.local/bin
ln -s /Applications/Pegboard.app/Contents/Helpers/pegboard ~/.local/bin/pegboard
```

Verify the installation:

```bash
pegboard --version
```

```text
pegboard <version>
```

## Quick Start

1. Open Pegboard, then add this server to your MCP client's settings:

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

2. Ask your agent: "Open https://example.com with Pegboard and tell me the page title."
   A window titled "Pegboard 에이전트" opens with the agent's tab group.

3. List the recording of the session, and open it with the ID in the first column:

   ```bash
   pegboard recording list
   pegboard recording open <recording-id>
   ```

The app's own menus and dialogs are in Korean for now. The CLI and the MCP tools are in English.

## Documentation

- [Getting started](docs/manual/en/getting-started.md): install, open a first session, update and uninstall.
- [Connect an MCP client](docs/manual/en/how-to/connect-an-mcp-client.md)
- [Limit what a session can do](docs/manual/en/how-to/limit-a-session.md)
- [Answer an agent's requests](docs/manual/en/how-to/answer-requests.md)
- [Review recordings](docs/manual/en/how-to/review-recordings.md)
- [Separate logins with profiles](docs/manual/en/how-to/separate-logins.md)
- [Control a browser on another Mac](docs/manual/en/how-to/control-another-mac.md)
- [Configuration](docs/manual/en/configuration.md), [Reference](docs/manual/en/reference.md) and [Troubleshooting](docs/manual/en/troubleshooting.md)

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for how to build and test.

## License

MIT License. See [LICENSE](LICENSE) for details.

The app also ships agent-browser (Apache-2.0), Sparkle and Chromium. Their notices are in `Pegboard.app/Contents/Resources/Notices` and at `chrome://credits`. [THIRD_PARTY.md](THIRD_PARTY.md) lists them.
