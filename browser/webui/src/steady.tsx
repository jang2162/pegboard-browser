// Buttons that hold still: a part's change buttons work only once the part and each of them
// have been shown at the same place for SETTLE_MS, so that a click meant for what was there
// before is not taken (app.js has the same rule for the views it draws; the browser's own
// one-second rule, webui/ui_handler.cc, stays behind both).
import {Button} from '@develma/ui';
import {type ReactNode, createContext, useContext, useLayoutEffect, useRef, useState} from 'react';
import type {Kit} from './kit.ts';

export const SETTLE_MS = 1000;
const TICK_MS = 100;

type Entry = {
  where: string;
  scrolled: number;
  tall: number;
  size: string;
  since: number;
  // When its buttons last came to work; Infinity while they do not.
  readyAt: number;
  show: (ready: boolean) => void;
};

/** The corners of the part and of each of its buttons on the page: they stay when something is added
 * below them. */
export const cornersOf = (part: HTMLElement) =>
  [part, ...part.querySelectorAll('[data-steady-slot]')]
    .map((e) => e.getBoundingClientRect())
    .map((r) => `${Math.round(r.left + scrollX)},${Math.round(r.top + scrollY)}`)
    .join('|');

const entries = new Map<HTMLElement, Entry>();
let timer: ReturnType<typeof setInterval> | undefined;

// Where the part and the slot of each of its buttons are on the page ('' when not shown). The
// slot is measured, not the button in it: a look a button takes while it is pressed (a scale)
// must not count as a move, which would lock the button under the finger. A transform of
// anything around the slot still counts.
function placeOf(part: HTMLElement): string {
  const r = part.getBoundingClientRect();
  if (!part.isConnected || document.visibilityState !== 'visible' || r.width <= 0) return '';
  const at = (q: DOMRect) =>
    [q.left + scrollX, q.top + scrollY, q.width, q.height].map(Math.round).join(',');
  return [part, ...part.querySelectorAll('[data-steady-slot]')]
    .map((e) => at(e.getBoundingClientRect()))
    .join('|');
}

function measure(part: HTMLElement, e: Entry) {
  const now = performance.now();
  const where = placeOf(part);
  const tall = document.documentElement.scrollHeight;
  // A page that got shorter scrolls what it shows, and may bring a card under a pointer that
  // stands still: a move too; so is a window that changed its size. (A scroll of the person's own
  // is none: Tab scrolls to a button.)
  const size = `${innerWidth} ${innerHeight}`;
  if (where !== e.where || size !== e.size || (scrollY !== e.scrolled && tall !== e.tall)) {
    e.where = where;
    e.since = now;
  }
  e.scrolled = scrollY;
  e.tall = tall;
  e.size = size;
  const ready = where !== '' && now - e.since >= SETTLE_MS;
  if (ready !== e.readyAt < Infinity) {
    e.readyAt = ready ? now : Infinity;
    e.show(ready);
  }
}

function lock(e: Entry) {
  e.since = performance.now();
  e.readyAt = Infinity;
  e.show(false);
}

/** The part's buttons wait their second again, from now. */
export function lockPart(part: HTMLElement) {
  const e = entries.get(part);
  if (e) lock(e);
}

// The person was sent to another window from here: back from it, every part waits its second again.
// (The browser refuses a press then as well, but the buttons would look as if they worked. Not at
// every focus: one that comes from the address bar is the very press.)
let sentAway = false;

export function sendsAway() {
  sentAway = true;
}

window.addEventListener('focus', () => {
  if (!sentAway) return;
  sentAway = false;
  for (const e of entries.values()) lock(e);
});

function watch(part: HTMLElement, show: (ready: boolean) => void) {
  entries.set(part, {where: '', scrolled: 0, tall: 0, size: '', since: 0, readyAt: Infinity, show});
  timer ??= setInterval(() => {
    for (const [p, e] of entries) measure(p, e);
  }, TICK_MS);
  return () => {
    entries.delete(part);
    if (!entries.size) {
      clearInterval(timer);
      timer = undefined;
    }
  };
}

type Steady = {ready: boolean; takes: (click: MouseEvent) => boolean};
const SteadyContext = createContext<Steady>({ready: false, takes: () => false});

/** The part's ref, whether its buttons work now (for `data-ready`), and the context that its
 * `SteadyButton`s need. */
export function useSteady(kit: Kit) {
  const ref = useRef<HTMLElement>(null);
  const [ready, setReady] = useState(false);
  useLayoutEffect(() => watch(ref.current!, setReady), []);
  // Whether a click counts: app.js judges when its press began (kit.takesPress, one rule for
  // both). Measured now: what React has drawn may be older, and a move since the last tick counts.
  const takes = (click: MouseEvent) => {
    const e = ref.current && entries.get(ref.current);
    if (!e) return false;
    measure(ref.current!, e);
    return kit.takesPress(click, e.readyAt);
  };
  return {ref, ready, steady: {ready, takes}};
}

export const SteadyPart = SteadyContext.Provider;

// What a press is made of. react-aria makes clicks of its own out of these when the browser made
// none, after a time and without the press they came from; a button that is judged by when its
// press began takes the browser's click only, so the Button in the slot never hears of these.
const PRESS = ['pointerdown', 'mousedown', 'touchstart', 'keydown', 'keyup', 'click'];

/** A change button of a steady part. All of them look the same unless one is `primary`. */
export function SteadyButton({
  id,
  primary,
  danger,
  answer,
  change,
  armed,
  label,
  size,
  onPress,
  children,
}: {
  id?: string;
  primary?: boolean;
  danger?: boolean;
  answer?: string;
  /** What it changes, of the account (`data-change`). */
  change?: string;
  /** Whether its first press was taken, for one that takes two (`data-armed`). */
  armed?: boolean;
  /** Its name for a screen reader, when its words need the row around them. */
  label?: string;
  size?: 'sm';
  onPress: () => void;
  children: ReactNode;
}) {
  const {ready, takes} = useContext(SteadyContext);
  const slot = useRef<HTMLSpanElement>(null);
  const now = useRef({takes, onPress});
  useLayoutEffect(() => {
    now.current = {takes, onPress};
  });
  useLayoutEffect(() => {
    const s = slot.current!;
    const hear = (e: Event) => {
      e.stopPropagation();
      if (e.type === 'click' && now.current.takes(e as MouseEvent)) now.current.onPress();
    };
    for (const type of PRESS) s.addEventListener(type, hear, true);
    return () => {
      for (const type of PRESS) s.removeEventListener(type, hear, true);
    };
  }, []);
  return (
    <span data-steady-slot="" className="pilot-slot" ref={slot}>
      <Button
        id={id}
        color={primary ? 'primary' : danger ? 'danger' : 'neutral'}
        size={size}
        data-answer={answer}
        data-change={change}
        data-armed={armed === undefined ? undefined : String(armed)}
        data-danger={danger === undefined ? undefined : String(danger)}
        aria-label={label}
        disabled={!ready}
      >
        {children}
      </Button>
    </span>
  );
}
