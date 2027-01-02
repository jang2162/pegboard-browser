# Changelog

Versions are `<Chromium version>-pb.<build>`. A canary build reaches the stable channel only when it is promoted.

## 156.0.8078.159-pb.9 (canary) - 2027-01-02

- Chromium 156.0.8078.159, as in pb.8.
- `chrome://pegboard`: how an agent is connected is on the first page and in the settings. The MCP setting is copied with the domains its sessions may open.
- `chrome://pegboard`: a request's facts stand beside the question in a wide window, so more requests are in sight at once. 에이전트 창 보기 on a request brings the agent's window forward.
- `chrome://pegboard`: on other views, the top of the page and the tab's title say how many requests wait. The top also says how long the first of them still has, and goes to it.
- `chrome://pegboard`: a session's card says its agent's last command and page, as the recording keeps them.
- `chrome://pegboard`: 세션 닫기 takes two presses and says what is deleted.
- `chrome://pegboard`: the recording of an open session opens at its last action and follows new ones.
- `chrome://pegboard`: recordings are listed by day. A past request opens its recording at that command.
- `chrome://pegboard`: settings that are not saved have a dot on their tab, and leaving them asks first.
- `chrome://pegboard`: times say how long ago they were. A relay's state is in its own row.
- `chrome://pegboard`: names given by agents have their « » ( ) and · escaped, as in the confirmation window.
- The update channels are called 정식 (stable) and 시험 (canary) in the menu. They were 안정 and 카나리.
- `chrome://pegboard`: the menu counts the waiting requests on every view, and a screen reader is told when one comes.
- `chrome://pegboard`: 세션 닫기 takes a press only once it has stood still for a second, like the answers to a request.
- `chrome://pegboard`: recordings older than the newest 100 can be reached with 더 보기, and a search finds them too.
- `chrome://pegboard`: while a recording runs, the action you chose stays chosen, and 삭제 is off.
- `chrome://pegboard`: after an answer from the keyboard, the focus stays in the view.
- The replay: the number on actions that overlap can be read, and a long command does not push the timeline down.

## 156.0.8078.159-pb.8 (stable) - 2026-12-26

- Chromium 156.0.8078.159, as in pb.7.
- `chrome://pegboard` and the replay page are drawn with new components. The views and what you can do in them are the same.
- A request's 거부 button now comes before 허용.
- Settings for this Mac and for all devices are two tabs.
- Deleting a recording asks in a dialog.

## 156.0.8078.159-pb.7 (stable) - 2026-12-26

- Chromium 156.0.8078.159, with [its security fixes](https://chromereleases.googleblog.com/2026/12/extended-stable-update-for-desktop_01884818848.html). Everything else is as in pb.6.

## 156.0.8078.157-pb.6 (canary) - 2026-12-26

- Chromium 156.0.8078.157, as in pb.5.
- `chrome://pegboard`: watch the screen of a remote session live, and take over its mouse and keyboard. A device needs the levels `screen-view` and `screen-input`. The agent's commands are refused while a person is in control.
- New Pegboard logo in the app icons and web pages. `chrome://pegboard` takes its colours from the logo.
- `chrome://pegboard`: a request's buttons, and the other buttons that are locked for a second, take only a press that began after they were unlocked.
- Clearer Korean wording in `chrome://pegboard`, the replay page, Pegboard's own windows and menus. The views are now called 세션, 녹화 and 요청, and a kept recording is 보관.
- `chrome://pegboard`: the devices view no longer offers the `credential.provide` level, which nothing uses yet. A level already given still shows and can be removed.
- `chrome://pegboard`: the tab icon is the Pegboard mark, not a plain square.
- Pegboard's confirmation window: 허용 and 거부 look alike, and a mouse press counts by when it began too.
- Bookmark sets: the button that deletes the bookmarks, and an error, are red.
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
