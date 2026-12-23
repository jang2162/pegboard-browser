# Changelog

Versions are `<Chromium version>-pb.<build>`. A canary build reaches the stable channel only when it is promoted.

## Unreleased

- New Pegboard logo in the app icons and web pages. `chrome://pegboard` takes its colours from the logo.
- `chrome://pegboard`: a request's buttons, and the other buttons that are locked for a second, take only a press that began after they were unlocked.
- Self-hosted server: `docker compose up` always builds the image from the current checkout.

## 156.0.8078.157-pb.5 (canary) - 2026-12-17

- Chromium 156.0.8078.157.
- Added `chrome://pegboard`: open sessions, requests, recordings with replay, past decisions and settings.
- `pegboard recording open` opens `chrome://pegboard` instead of a link in the default browser.
- Added remote control: use the browser of another Mac through a server you host, or directly over SSH.
- Added remote recordings, remote requests, a devices view and settings sync that can only make rules stricter.
- Added the `[policy]` table in `config.toml` for rules that apply to every session on a Mac.
- Added bookmark sets, with a selector in the bookmark bar.
- Added a notice when the browser is behind on security updates.

## 156.0.8078.129-pb.4 (stable) - 2026-12-02

- Chromium 156.0.8078.129.
- The About page shows the Pegboard version and logo.

## 156.0.8078.109-pb.3 (stable) - 2026-12-02

- First stable release: `Pegboard.app`, signed and notarized, with automatic updates.
- Isolated agent sessions, the `pegboard` CLI, the MCP server, session policies, requests and recordings.

## 156.0.8078.109-pb.2 (canary) and 156.0.8078.109-pb.1 (canary) - 2026-12-02

- First test builds of the release and update path.
