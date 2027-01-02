# Getting started

Install Pegboard and run a first agent session from the terminal. This page is for people using Pegboard for the first time.

## Requirements

- macOS 13 or later on Apple silicon (arm64). Other systems are not supported.

## 1. Install the app

1. Download `Pegboard-<version>.dmg` from the [latest release](../../../../../releases/latest).
2. Open the DMG and drag **Pegboard** to **Applications**. Then eject the DMG.
3. Open **Pegboard** from the Applications folder and confirm that you want to open a downloaded app.

> [!WARNING]
> Do not run Pegboard from inside the DMG. macOS then runs it from a temporary path, and updates do not work.

The browser opens. It also starts the Pegboard daemon, the background process that runs agent sessions.

## 2. Put the CLI on your PATH

The CLI is inside the app. Link it, so that it always matches the installed app:

```bash
mkdir -p ~/.local/bin
ln -s /Applications/Pegboard.app/Contents/Helpers/pegboard ~/.local/bin/pegboard
```

If `~/.local/bin` is not on your `PATH`, add it in your shell's settings. Then check that the CLI reaches the daemon:

```bash
pegboard browser status
```

The output has this form:

```text
running pid <pid> chrome <Chromium version> sessions 0
daemon <version>
```

## 3. Create a session

```bash
pegboard session create --name "Research" --url https://example.com
```

The command prints a session handle, `s_` and eight characters, a dot and a token. An agent window opens with a new tab group.

The handle is the key to the session. Put it in an environment variable, because other processes can see command line arguments:

```bash
export PEGBOARD_SESSION='<session-handle>'
```

## 4. Drive the page

```bash
pegboard snapshot -i
pegboard get title
```

`snapshot -i` lists the interactive elements of the page with references such as `@e1`. Use a reference to act on the element:

```bash
pegboard click @e1
```

## 5. Close the session and look back

```bash
pegboard session close "$PEGBOARD_SESSION"
pegboard recording list
```

Closing a session closes its tabs, deletes its files and finishes its recording. The first column of the list is the recording ID. Open the recording with it:

```bash
pegboard recording open <recording-id>
```

## The Pegboard browser

Pegboard is a Chromium browser, and you can use it for your own browsing.

- Agents work in windows titled "Pegboard 에이전트" with a dark amber theme. Your own windows and profiles stay separate.
- Google sign-in, saved passwords, automatic sign-in and passkey storage are off by default. You can turn them on in Settings.
- Menus and dialogs are in Korean for now.

## Update

The app checks for updates when it starts and once a day. It downloads an update in the background and installs it when you quit.

To update at once, choose **Pegboard → 업데이트 확인…** (Check for updates).

Choose a channel in **Pegboard → 업데이트 채널** (Update channel):

- **정식** (stable) is the default.
- **시험** (canary) also gets test builds, which come first.

Up to `156.0.8078.159-pb.8`, the menu calls them **안정** and **카나리**.

If you switch from canary to stable, the app keeps its current version until a higher stable version appears.

## Uninstall

1. Quit Pegboard.
2. Delete `/Applications/Pegboard.app` and the link `~/.local/bin/pegboard`.
3. Delete `~/Library/Application Support/Pegboard` and `~/Library/Application Support/Pegboard Agent`.
4. Delete the item `Pegboard Safe Storage` in Keychain Access.

> [!WARNING]
> Step 3 deletes your bookmarks, logins and recordings. Copy what you want to keep first.

Next: [Connect an MCP client](how-to/connect-an-mcp-client.md)
