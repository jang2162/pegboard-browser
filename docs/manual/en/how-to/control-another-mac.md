# Control a browser on another Mac

Use the Pegboard browser of one Mac (the relay) from another (your device). This page is for people who own both Macs.

Remote control needs canary `156.0.8078.157-pb.5` or later on both Macs.

There are two ways:

- **Through a server you host.** The relay opens no port. You run one small server that both Macs can reach.
- **Over SSH.** No server, but your device must reach the other Mac with `ssh`.

Commands and results are encrypted end to end between the two Macs. The server sees who connects and when, but not the contents.

## Through a server

1. Run the server on a Linux machine. Follow the [self-hosting guide](../../../self-hosting.md) (in Korean). It ends with a bootstrap code.

2. On your device, create the account with the code:

   ```bash
   pegboard login --server https://pegboard.example.invalid --bootstrap <code>
   ```

3. On the other Mac, enroll it as a relay. It prints a pairing code:

   ```bash
   pegboard relay enroll --server https://pegboard.example.invalid
   ```

4. On your device, approve that code in a terminal. Check that the name, OS and fingerprint match the other Mac's screen:

   ```bash
   pegboard approve <pairing-code>
   ```

5. On the other Mac, open Pegboard once and answer its Keychain question. Then run the relay at login:

   ```bash
   pegboard relay install
   ```

6. On your device, check the connection:

   ```bash
   pegboard browser list
   ```

Keep the other Mac awake while it serves.

## Over SSH

Set up key-based `ssh` to the other Mac first, because Pegboard cannot answer a password prompt. Then use an address instead of a relay name:

```bash
pegboard session create --browser ssh://<user>@<host>
```

## Create a remote session

```bash
export PEGBOARD_SESSION=$(pegboard session create --browser <relay-name>)
pegboard snapshot -i
pegboard session close "$PEGBOARD_SESSION"
```

The session handle names its browser, so later commands need no `--browser`.

For an MCP client, you choose the browsers the agent may use. The first one is the default:

```json
"args": ["mcp", "--browser", "local,<relay-name>"]
```

## What a remote session may do

The other Mac sets the limits in its `relay.toml`. By default, a remote session uses only the profile `default`, and cannot upload, use the clipboard, or reach `localhost` and private networks. See [Configuration](../configuration.md#relaytoml).

Recordings stay on the other Mac. If your device may read them, `chrome://pegboard` shows them in **녹화** (Recordings). It also shows requests from remote sessions, so you can answer them on your device.

## Watch a remote session and take control

From canary `156.0.8078.157-pb.6` on both Macs, `chrome://pegboard` shows the screen of a remote session live. Give your device the levels first, on a device that manages the relay:

```bash
pegboard relay grant <relay> <device> --level screen-view
pegboard relay grant <relay> <device> --level screen-input
```

Open **세션** (Sessions), then **화면 보기** (View screen) on the session. Press **조작** (Control) to use your mouse and keyboard there. The agent's commands are refused until you press **조작 종료** (End control) or leave the page.

> [!WARNING]
> The remote page and the agent can see what you type. Do not type passwords.

## Manage devices and relays

```bash
pegboard device list
pegboard device remove <device>
pegboard relay grant <relay> <device> --level recording-read
pegboard relay ungrant <relay> <device> --level recording-read
pegboard relay remove <relay>
```

Removing a device or relay closes its connections at once. You can do the same in `chrome://pegboard` under **기기** (Devices).

Next: [Configuration](../configuration.md)
