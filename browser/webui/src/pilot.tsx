// The pilot's entry: what app.js calls when the build has pegboard_react_ui (react_ui.gni).
// app.js keeps the shell, the routes, the requests and the other views.
import type {ReactNode} from 'react';
import {flushSync} from 'react-dom';
import {type Root, createRoot} from 'react-dom/client';
import {Confirms} from './confirms.tsx';
import type {Confirmation, Kit, SettingsData} from './kit.ts';
import {Settings} from './settings.tsx';

// A React root whose content is on the page when `show` returns, as the views app.js draws. A
// render that fails throws to app.js, which says so (failed), and the next one starts anew.
class Mount {
  #root: Root | null = null;
  #error: unknown;

  constructor(readonly node: HTMLElement) {}

  show(content: ReactNode) {
    this.#root ??= createRoot(this.node, {
      onUncaughtError: (e) => {
        this.#error = e ?? new Error('the view could not be drawn');
        console.error(e);
      },
    });
    this.#error = undefined;
    flushSync(() => this.#root!.render(content));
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

let confirms: Mount | null = null;
// The confirmations that wait, in the order they came: the first that came stays first, and a
// card shows what it came with (the same ID with other words does not change it under a click).
const waiting = new Map<string, Confirmation>();

let settings: Mount | null = null;
let settingsShown = 0;

export const pilot = {
  /** Draws the waiting confirmations in `box`, which app.js places and keeps. */
  confirms(kit: Kit, box: HTMLElement, all: [string, Confirmation][]) {
    const now = new Set(all.map(([key]) => key));
    for (const key of waiting.keys()) if (!now.has(key)) waiting.delete(key);
    for (const [key, c] of all) if (!waiting.has(key)) waiting.set(key, c);
    confirms ??= new Mount(box);
    confirms.show(<Confirms kit={kit} list={[...waiting]} />);
  },

  /** Draws the settings view in `main` from what was just read: every field starts from it. */
  settings(kit: Kit, main: HTMLElement, data: SettingsData) {
    if (settings?.node.parentNode !== main) {
      pilot.leave();
      settings = new Mount(document.createElement('div'));
    }
    settings!.show(<Settings kit={kit} data={data} nth={++settingsShown} />);
    if (settings!.node.parentNode !== main) main.replaceChildren(settings!.node);
  },

  /** The view changes. */
  leave() {
    settings?.close();
    settings = null;
  },
};
