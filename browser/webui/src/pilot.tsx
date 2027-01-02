// The pilot's entry: what app.js calls when the build has pegboard_react_ui (react_ui.gni).
// app.js keeps the routes, the requests and the views that did not move yet.
import {Card, EmptyState} from '@develma/ui';
import type {ReactNode} from 'react';
import {flushSync} from 'react-dom';
import {type Root, createRoot} from 'react-dom/client';
import {Confirms} from './confirms.tsx';
import type {ConnectInfo} from './connect.tsx';
import {Devices} from './devices.tsx';
import type {Account, Confirmation, History as HistoryData, Kit, RemoteGroup, RemoteShown, Session, SettingsData} from './kit.ts';
import {Failed, History, Loading, Recordings, type RecordingsData, RemoteGroups, Sessions, ViewTitle} from './lists.tsx';
import {Recording} from './recording.tsx';
import type {Moment} from './replay.tsx';
import {RemoteHead, RemoteRest} from './remote.tsx';
import {Settings} from './settings.tsx';
import {Shell, type ShellState} from './shell.tsx';

// A React root whose content is on the page when `show` returns, as the views app.js draws. A
// render that fails throws to app.js, which says so (failed), and the next one starts anew.
class Mount {
  #root: Root | null = null;
  #error: unknown;
  #showing = false;

  // `broke`: what it draws by itself later (what it read itself came) failed.
  constructor(
    readonly node: HTMLElement,
    readonly broke?: () => void,
  ) {}

  show(content: ReactNode) {
    this.#root ??= createRoot(this.node, {
      onUncaughtError: (e) => {
        this.#error = e ?? new Error('the view could not be drawn');
        console.error(e);
        if (!this.#showing) queueMicrotask(() => this.broke?.());
      },
    });
    this.#error = undefined;
    this.#showing = true;
    flushSync(() => this.#root!.render(content));
    this.#showing = false;
    if (this.#error) {
      this.close();
      throw this.#error;
    }
  }

  close() {
    this.#root?.unmount();
    this.#root = null;
  }
}

// Nodes app.js keeps and places itself: one root each, for as long as the page lives.
const kept = new WeakMap<HTMLElement, Mount>();

function inside(node: HTMLElement): Mount {
  let m = kept.get(node);
  if (!m) {
    const made = new Mount(node, () => made.show(<Failed text="이 부분을 표시하지 못했습니다" />));
    kept.set(node, (m = made));
  }
  return m;
}

// The parts of the view shown now, by name. A part whose node was taken out of the page (app.js
// empties the view while the daemon is away or the tab is captured) starts anew.
const parts = new Map<string, Mount>();

function part(main: HTMLElement, name: string, content: ReactNode): HTMLElement {
  let m = parts.get(name);
  if (!m || m.node.parentNode !== main) {
    m?.close();
    m = new Mount(document.createElement('div'), () => {
      leave();
      place(main, part(main, 'failed', <Failed text="화면을 표시하지 못했습니다" />));
    });
    m.node.className = 'pilot-view';
    parts.set(name, m);
  }
  m.show(content);
  return m.node;
}

// `nodes`, in this order, are all of `main`. One already there is not moved: it would lose the
// focus in it.
function place(main: HTMLElement, ...nodes: HTMLElement[]) {
  // An answer that was on its way when the daemon went or the tab began to be captured.
  if (blank) {
    leave();
    return;
  }
  for (const c of [...main.childNodes]) if (!nodes.includes(c as HTMLElement)) c.remove();
  nodes.forEach((n, i) => {
    if (main.childNodes[i] !== n) main.insertBefore(n, main.childNodes[i] ?? null);
  });
}

// Nothing of a view may be shown now.
let blank = false;

function leave() {
  for (const m of parts.values()) m.close();
  parts.clear();
  history = {};
}

// The confirmations that wait, in the order they came: the first that came stays first, and a
// card shows what it came with (the same ID with other words does not change it under a click).
const waiting = new Map<string, Confirmation>();

// How often each view was drawn (part.tsx).
let settingsShown = 0;
let devicesShown = 0;
let recordingsShown = 0;
// The history last read, shown while it is read again.
let history: HistoryData = {};

const Waiting = ({n}: {n: number}) => (
  <>
    <ViewTitle>{n ? `대기 중인 요청 ${n}` : '대기 중인 요청'}</ViewTitle>
    {!n && (
      <Card>
        <EmptyState size="sm" title="대기 중인 요청이 없습니다" />
      </Card>
    )}
  </>
);

export const pilot = {
  /** Nothing of the view stays: another one comes, or none may be shown. */
  leave,

  /** Draws what is around the views, in #shell and the places of index.html. */
  shell(s: ShellState, go: (view: string) => void, goToRequest: (key: string) => void, answerLeaving: (leaves: boolean) => void) {
    blank = s.captured || s.connected === false;
    inside(document.getElementById('shell')!).show(<Shell s={s} go={go} goToRequest={goToRequest} answerLeaving={answerLeaving} />);
  },

  /** Another view is being read. */
  loading(main: HTMLElement) {
    leave();
    place(main, part(main, 'loading', <Loading />));
  },

  /** The view could not be read. */
  failed(kit: Kit, main: HTMLElement, text: string) {
    leave();
    place(main, part(main, 'failed', <Failed text={text} again={() => void kit.again()} />));
  },

  /** Draws the waiting confirmations in `box`, which app.js keeps. */
  confirms(kit: Kit, box: HTMLElement, all: [string, Confirmation][]) {
    const now = new Set(all.map(([key]) => key));
    for (const key of waiting.keys()) if (!now.has(key)) waiting.delete(key);
    for (const [key, c] of all) if (!waiting.has(key)) waiting.set(key, c);
    inside(box).show(<Confirms kit={kit} list={[...waiting]} />);
  },

  /** "지금": the cards of `box` first, so that a session that comes or goes does not move them. */
  now(kit: Kit, main: HTMLElement, box: HTMLElement, remote: HTMLElement, d: {waiting: number; sessions: Session[]; first: boolean; connect?: ConnectInfo}) {
    place(
      main,
      part(main, 'waiting', d.waiting ? <Waiting n={d.waiting} /> : null),
      box,
      part(main, 'sessions', <Sessions kit={kit} sessions={d.sessions} first={d.first} connect={d.connect} />),
      remote,
    );
  },

  /** Fills `slot`, the remote part of "지금", which app.js keeps. */
  remoteGroups(kit: Kit, slot: HTMLElement, groups: RemoteGroup[], error: string) {
    inside(slot).show(<RemoteGroups kit={kit} groups={groups} error={error} />);
  },

  /** "확인": the cards, then what was decided (being read when there is no `history`). */
  confirmations(kit: Kit, main: HTMLElement, box: HTMLElement, d: {waiting: number; history?: HistoryData}) {
    history = d.history || history;
    place(
      main,
      part(main, 'waiting', <Waiting n={d.waiting} />),
      box,
      part(main, 'history', <History kit={kit} {...history} />),
    );
  },

  recordings(kit: Kit, main: HTMLElement, data: RecordingsData, pick: Parameters<typeof Recordings>[0]['pick']) {
    place(main, part(main, 'recordings', <Recordings kit={kit} data={data} pick={pick} />));
  },

  /** One recording: it reads itself, anew each time it is drawn. */
  recording(kit: Kit, main: HTMLElement, id: string, browser: string, at: Moment) {
    place(main, part(main, 'recording', <Recording key={++recordingsShown} kit={kit} id={id} browser={browser} at={at} />));
  },

  /** One remote session. `live` is the screen of remote_screen.js: its elements, its input and
   * its focus are its own, and it is never moved while it is the same session's. */
  remote(kit: Kit, main: HTMLElement, live: HTMLElement | null, shown: RemoteShown) {
    place(
      main,
      part(main, 'head', <RemoteHead kit={kit} shown={shown} />),
      ...(live ? [live] : []),
      part(main, 'rest', <RemoteRest kit={kit} shown={shown} />),
    );
  },

  /** "기기"; `account` is null when this machine is in none. */
  devices(kit: Kit, main: HTMLElement, account: Account | null) {
    place(main, part(main, 'devices', <Devices kit={kit} account={account} nth={++devicesShown} />));
  },

  /** Draws the settings view in `main` from what was just read: every field starts from it. */
  settings(kit: Kit, main: HTMLElement, data: SettingsData) {
    place(main, part(main, 'settings', <Settings kit={kit} data={data} nth={++settingsShown} />));
  },
};
