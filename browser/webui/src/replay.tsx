// One recording, shown: the screen, the actions and the timeline. Shared by the recording view
// of chrome://pegboard (recording.tsx) and the loopback replay page (replay_page.tsx); it takes
// the place of resources/replay_view.js in both.
//
// It draws what the model says (the daemon judges which screen goes with which action and tab:
// model.rs `views`) and makes no judgment of its own. Everything comes from the recording's own
// files (addresses, error texts, what a person did) and goes in as text.
import {Accordion, AccordionItem, Heading, List, ListItem, SystemIcon, Text, ToggleButton} from '@develma/ui';
import {type ReactNode, type Ref, memo, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState} from 'react';
import {nameText} from './text.ts';

export type Action = {
  seq: number;
  ts: string;
  kind?: string;
  command?: string;
  args?: unknown;
  redacted?: boolean;
  what?: string;
  certain?: boolean;
  error?: string | null;
  url?: string | null;
  targetId?: string | null;
};
type ScreenOf = {kind: string; name?: string; ts?: string; late?: boolean; url?: string};
type TabView = {url?: string | null; afterUrl?: string | null; before?: ScreenOf; after?: ScreenOf | null};
type ActionView = {
  tabs?: Record<string, TabView>;
  network?: [number, number];
  console?: [number, number];
};
export type Model = {
  manifest?: {
    recordingId?: string;
    sessionId?: string;
    sessionName?: string;
    startedAt?: string;
    endedAt?: string | null;
    screen?: string;
    keep?: boolean;
  };
  actions?: Action[];
  views?: ActionView[];
  incidents?: {seq: number; kind: string}[];
  tabs?: string[];
  tabInfo?: {targetId: string; label?: string}[];
  network?: {ts: string; method: string; url: string; status?: number | null; error?: string | null}[];
  console?: {ts: string; level: string; text: string}[];
  startSeq?: number | null;
  visits?: {ts: string; targetId: string; url: string; by: string}[];
};
type Side = 'before' | 'after';
/** Where a recording opens: at its last action, at the one of this number, or (null, or when it has
 * no such action) where the daemon says: its first incident. */
export type Moment = 'end' | number | null | undefined;

// ---- words ----

const NO_SCREEN: Record<string, string> = {
  pruned: '화면 삭제됨',
  capped: '화면 기록 중지(용량 한도)',
  off: '화면 기록 꺼짐',
  missing: '화면 없음',
};
// An action that went as it should has no sign.
const SIGN: Record<string, ReactNode> = {
  failed: <SystemIcon name="close" />,
  // (Not in @develma/ui: lucide's "ban" and "user-round".)
  denied: (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="12" cy="12" r="10" />
      <path d="M4.9 4.9l14.2 14.2" />
    </svg>
  ),
  human: (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="12" cy="8" r="5" />
      <path d="M20 21a8 8 0 0 0-16 0" />
    </svg>
  ),
};
const KIND_WORD: Record<string, string> = {failed: '실패', denied: '거부'};

// Only names the frame routes take are ever asked for.
const FRAME_NAME = /^[0-9A-F]{32}\/[0-9]{6,10}\.jpg$/;

// A timeline mark's width in px (app.css `.mark`); incident marks closer than this go on
// another row, at most `ROWS`; more become one "+n" mark on a row of their own.
const MARK_WIDTH = 16;
// A "+n" mark's (pilot.css `.mark.more`): wider, for its number to be read.
const MORE_WIDTH = 26;
const ROWS = 3;
const ROW_HEIGHT = 18;

// The local time of day of `ts`, `HH:MM:SS`.
function clock(ts: string | null | undefined): string {
  const t = Date.parse(ts || '');
  if (Number.isNaN(t)) return String(ts || '');
  const d = new Date(t);
  return [d.getHours(), d.getMinutes(), d.getSeconds()].map((n) => String(n).padStart(2, '0')).join(':');
}

// The host (with its port) of `url`; '' for an address without one (about:blank).
function hostOf(url: string): string {
  try {
    return new URL(url).host || '';
  } catch {
    return '';
  }
}

// The command line as logged. A log entry's `args` is the whole command line (its first word
// the command); older recordings (format 1) and planted test data have the arguments only.
function commandLine(a: Action): string {
  const args = Array.isArray(a.args) ? a.args : [];
  return (args.length > 0 && args[0] === a.command ? args : [a.command, ...args]).join(' ');
}

function describe(a: Action): string {
  if (a.kind === 'human') return `사람 개입: ${a.what || ''}${a.certain === false ? ' (가능성)' : ''}`;
  // A typed value the log did not keep is shown as it was logged ([redacted]).
  return commandLine(a);
}

const listOf = <T,>(x: T[] | null | undefined): T[] => (Array.isArray(x) ? x : []);

// ---- the title ----

/** The recording's title and what is in it; before it is read (`model` null), a title only. With
 * `when` it is the session's ID and that time of its start, and the name an agent gave is under it;
 * the page that the CLI opens has the name alone. */
export function ReplayHead({model, when}: {model: Model | null; when?: (ts: unknown) => string}) {
  const m = model?.manifest || {};
  let summary = '';
  if (model) {
    const count = (kind: string) => listOf(model.incidents).filter((i) => i.kind === kind).length;
    const parts = [
      `${clock(m.startedAt)}–${m.endedAt ? clock(m.endedAt) : '진행 중'}`,
      `명령 ${listOf(model.actions).filter((a) => a.kind !== 'human').length}`,
    ];
    for (const [word, kind] of [['실패', 'failed'], ['거부', 'denied'], ['사람 개입', 'human']] as const) {
      if (count(kind)) parts.push(`${word} ${count(kind)}`);
    }
    if (m.screen === 'pruned' || m.screen === 'capped') parts.push(NO_SCREEN[m.screen]!);
    if (m.screen === 'none') parts.push('화면 기록 없음');
    parts.push(m.recordingId || '');
    summary = parts.join(' · ');
  }
  return (
    <div className="pilot-stack">
      <Heading level={1} size="sm" className="pilot-title">
        {!model ? (
          '녹화'
        ) : when ? (
          <>
            <span className="id">{nameText(m.sessionId)}</span>
            {` · ${when(m.startedAt)}`}
          </>
        ) : (
          `세션 ‘${nameText(m.sessionName || m.sessionId)}’`
        )}
      </Heading>
      {model && when && (
        <Text as="p" color="muted" className="replay-name">
          {`에이전트가 붙인 이름: «${nameText(m.sessionName)}»`}
        </Text>
      )}
      {summary && (
        <Text as="p" id="summary" color="muted">
          {summary}
        </Text>
      )}
    </div>
  );
}

// ---- the timeline ----

const markTitle = (a: Action, kind: string) =>
  // A person's step already says so (describe: "사람 개입: …"); the others get their word.
  `${clock(a.ts)} ${KIND_WORD[kind] ? `${KIND_WORD[kind]}: ` : ''}${describe(a)}`;

// Where each action sits on the timeline, in % of its width.
function positions(model: Model, actions: Action[]): number[] {
  const m = model.manifest || {};
  const times = actions.map((a) => Date.parse(a.ts));
  const known = times.filter((t) => !Number.isNaN(t));
  const least = known.reduce((a, b) => Math.min(a, b), Infinity);
  const most = known.reduce((a, b) => Math.max(a, b), -Infinity);
  let start = Date.parse(m.startedAt || '');
  let end = Date.parse(m.endedAt || '');
  if (Number.isNaN(start)) start = known.length ? least : 0;
  if (Number.isNaN(end)) end = known.length ? Math.max(most, start) : start;
  const span = Math.max(end - start, 1);
  return times.map((t, i) =>
    Number.isNaN(t) ? (100 * (i + 0.5)) / actions.length : Math.min(100, Math.max(0, (100 * (t - start)) / span)),
  );
}

type MarkAt = {indexes: number[]; more: boolean; kind: string; left: number; row: number};

// The marks in the order they are put on the line, and how many rows they take.
function marksOf(where: number[], kinds: string[], width: number): {marks: MarkAt[]; rows: number} {
  const marks: MarkAt[] = [];
  const incidents: number[] = [];
  // Plain actions first (their dots may overlap), incidents above them.
  kinds.forEach((kind, i) => {
    if (kind === 'ok') marks.push({indexes: [i], more: false, kind, left: where[i]!, row: 0});
    else incidents.push(i);
  });
  // Incidents in time order: each on the first row where it clears the one before it.
  incidents.sort((x, y) => where[x]! - where[y]! || x - y);
  const last = new Array<number>(ROWS).fill(-Infinity); // px of the last mark per row
  let group: {x: number; mark: MarkAt} | null = null; // the open "+n" mark
  let rows = 1;
  for (const i of incidents) {
    const x = (where[i]! / 100) * width;
    const row = last.findIndex((p) => x - p >= MARK_WIDTH);
    if (row >= 0) {
      last[row] = x;
      rows = Math.max(rows, row + 1);
      marks.push({indexes: [i], more: false, kind: kinds[i]!, left: where[i]!, row});
      continue;
    }
    // No row has room: into the "+n" mark at this place, on the row below the others.
    if (!group || x - group.x >= MORE_WIDTH) {
      group = {x, mark: {indexes: [], more: true, kind: 'more', left: where[i]!, row: ROWS}};
      marks.push(group.mark);
      rows = ROWS + 1;
    }
    group.mark.indexes.push(i);
  }
  return {marks, rows};
}

const Mark = memo(function Mark({
  at,
  actions,
  kinds,
  current,
  onClick,
}: {
  at: MarkAt;
  actions: Action[];
  kinds: string[];
  current: boolean;
  onClick: (at: MarkAt) => void;
}) {
  const titles = at.indexes.map((i) => markTitle(actions[i]!, kinds[i]!));
  const seqs = at.indexes.map((i) => String(actions[i]!.seq));
  return (
    <button
      type="button"
      className={`mark ${at.kind}`}
      data-kind={at.more ? undefined : at.kind}
      data-seq={at.more ? undefined : seqs[0]}
      data-seqs={at.more ? seqs.join(' ') : undefined}
      title={titles.join('\n')}
      aria-label={at.more ? `+${titles.length} 동작: ${titles.join(', ')}` : titles[0]}
      aria-current={current ? 'true' : 'false'}
      style={{left: `${at.left}%`, top: `${-9 + at.row * ROW_HEIGHT}px`}}
      onClick={() => onClick(at)}
    >
      {at.more ? `+${at.indexes.length}` : SIGN[at.kind]}
    </button>
  );
});

function Timeline({model, actions, kinds, index, onMark}: {
  model: Model;
  actions: Action[];
  kinds: string[];
  index: number;
  onMark: (i: number) => void;
}) {
  const line = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(800);
  // The first action of the "+n" mark whose actions are listed: another width makes other marks.
  const [open, setOpen] = useState<number | null>(null);
  useLayoutEffect(() => {
    const measure = () => setWidth(line.current!.clientWidth || 800);
    measure();
    const seen = new ResizeObserver(measure);
    seen.observe(line.current!);
    return () => seen.disconnect();
  }, []);
  const {marks, rows} = useMemo(() => marksOf(positions(model, actions), kinds, width), [model, actions, kinds, width]);
  const latest = useRef(onMark);
  useLayoutEffect(() => {
    latest.current = onMark;
  });
  const click = useCallback((at: MarkAt) => {
    if (at.more) setOpen(at.indexes[0]!);
    else latest.current(at.indexes[0]!);
  }, []);
  const listed = (open !== null && marks.find((m) => m.more && m.indexes.includes(open))?.indexes) || [];
  return (
    <>
      <div id="timeline" ref={line} role="group" aria-label="타임라인" style={{height: `${34 + (rows - 1) * ROW_HEIGHT}px`}}>
        {marks.map((at, n) => (
          <Mark key={n} at={at} actions={actions} kinds={kinds} current={at.indexes.includes(index)} onClick={click} />
        ))}
      </div>
      <div id="mark-list" hidden={!listed.length}>
        <List aria-label="겹친 동작" size="sm" wrap>
          {listed.map((i) => (
            <ListItem
              key={i}
              data-seq={String(actions[i]!.seq)}
              title={markTitle(actions[i]!, kinds[i]!)}
              onClick={() => {
                setOpen(null);
                onMark(i);
              }}
            />
          ))}
        </List>
      </div>
    </>
  );
}

// ---- the actions ----

const Step = memo(function Step({a, i, kind, off, current, onSelect}: {
  a: Action;
  i: number;
  kind: string;
  /** Its tab was on a page whose screen is not recorded, on both sides of it. */
  off: boolean;
  current: boolean;
  onSelect: (i: number) => void;
}) {
  const row = useRef<HTMLLIElement>(null);
  useLayoutEffect(() => {
    // Within the list only: the page stays where the picture is.
    const pane = row.current!.closest('#list-pane');
    if (!current || !pane) return;
    const [r, p] = [row.current!, pane].map((e) => e.getBoundingClientRect()) as [DOMRect, DOMRect];
    if (r.top < p.top) pane.scrollTop += r.top - p.top;
    // The next one: as little as shows it. One further down: with what came before and after it.
    else if (r.bottom > p.bottom) pane.scrollTop += r.top < p.bottom + r.height ? r.bottom - p.bottom : r.top - p.top - p.height / 3;
  }, [current]);
  return (
    <ListItem
      rootRef={row}
      data-seq={String(a.seq)}
      data-kind={kind}
      data-screen={off ? 'off' : undefined}
      // An action, not a page.
      isCurrent={current ? 'true' : undefined}
      onClick={() => onSelect(i)}
      icon={
        <span className="sign" data-kind={kind}>
          {SIGN[kind]}
        </span>
      }
      title={
        <>
          <span className="time">{clock(a.ts)}</span>{' '}
          <span className="what">
            {describe(a)}
            {off && (
              <>
                {' '}
                <span className="off-sign" title={NO_SCREEN.off} role="img" aria-label={NO_SCREEN.off}>
                  <SystemIcon name="eyeOff" />
                </span>
              </>
            )}
          </span>
        </>
      }
    >
      {(a.error || a.url) && (
        <>
          {a.error && <span className="detail">{a.error}</span>}
          {a.url && <span className="detail">{a.url}</span>}
        </>
      )}
    </ListItem>
  );
});

// ---- the view ----

export type ReplayHandle = {
  /** Selects the action nearest in time to `ts` (a visited page's time). */
  selectNear(ts: string): void;
};

/**
 * - `frameUrl(name)`: the address of frame `<targetId>/<file>` (a well-formed name).
 * - `checkAlive()`: when a frame does not load, whether the recording can still be read
 *   (false or an error: `onGone`; true, or no `checkAlive`: "화면 없음").
 * - `root`'s dataset tells the state: `ready`, `seq`, `side`, `tab`.
 * - `at`: where it opens. `follow`: an action that comes is shown; `onPick`: the person chose
 *   another action than the one shown.
 */
export function ReplayView({model, at: opensAt, follow = false, onPick, frameUrl, checkAlive, onGone, root, ref}: {
  model: Model;
  at?: Moment;
  follow?: boolean;
  onPick?: () => void;
  frameUrl: (name: string) => string;
  checkAlive?: () => Promise<boolean>;
  onGone?: () => void;
  root: HTMLElement;
  ref?: Ref<ReplayHandle>;
}) {
  const actions = useMemo(() => listOf(model.actions), [model]);
  const views = listOf(model.views);
  const tabs = listOf(model.tabs);
  const kinds = useMemo(() => {
    const of = new Map(listOf(model.incidents).map((i) => [i.seq, i.kind]));
    return actions.map((a) => of.get(a.seq) || 'ok');
  }, [model, actions]);
  const indexOf = (seq: unknown) => actions.findIndex((a) => a.seq === seq);
  const start = () => ({
    index: opensAt === 'end' ? Math.max(0, actions.length - 1) : Math.max(0, [opensAt, model.startSeq].map(indexOf).find((i) => i >= 0) ?? 0),
    side: 'before' as Side,
    // The tab shown; null: the selected action's.
    tab: null as string | null,
    // The timeline mark clicked last, while nothing else was chosen since.
    mark: null as number | null,
  });
  const [at, setAt] = useState(start);
  // A running recording grows: what was chosen stays. One that had nothing starts with its first.
  const [had, setHad] = useState({length: actions.length, follow});
  // A frame that did not come (until something else is chosen).
  const [gone, setGone] = useState<string | null>(null);
  if (had.length !== actions.length || had.follow !== follow) {
    setHad({length: actions.length, follow});
    if (!had.length && actions.length) setAt(start());
    else if (follow) {
      // (The side and the tab looked at stay.)
      setAt({...at, mark: null, index: Math.max(0, actions.length - 1)});
      setGone(null);
    }
  }

  const change = (to: Partial<typeof at>) => {
    setGone(null);
    if (to.index !== undefined && to.index !== at.index) onPick?.();
    setAt({...at, mark: null, ...to});
  };
  const select = (i: number, side: Side = 'before', mark: number | null = null) => {
    if (i >= 0 && i < actions.length) change({index: i, side, tab: null, mark});
  };
  // First the screen before; once more, the screen after.
  const clickMark = (i: number) =>
    select(i, at.mark === i && at.side === 'before' && at.tab === null ? 'after' : 'before', i);
  const now = useRef({at, select});
  useLayoutEffect(() => {
    now.current = {at, select};
  });
  const choose = useCallback((i: number) => now.current.select(i), []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.altKey || e.ctrlKey || e.metaKey || e.defaultPrevented) return;
      const step = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
      if (!step) return;
      now.current.select(now.current.at.index + step);
      e.preventDefault();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, []);

  useImperativeHandle(
    ref,
    () => ({
      selectNear(ts) {
        const t = Date.parse(ts);
        if (Number.isNaN(t)) return;
        let best = 0;
        let bestGap = Infinity;
        actions.forEach((a, i) => {
          const gap = Math.abs(Date.parse(a.ts) - t);
          if (gap < bestGap) {
            best = i;
            bestGap = gap;
          }
        });
        now.current.select(best);
      },
    }),
    [actions],
  );

  const action = actions[at.index];
  const view = views[at.index];
  const target =
    at.tab ?? (action?.targetId && view?.tabs?.[action.targetId] ? action.targetId : tabs[0]) ?? null;
  const shownTab = target ? view?.tabs?.[target] : undefined;
  // `after` is sent only when it differs from `before`.
  const screen: ScreenOf = (action && ((at.side === 'after' && shownTab?.after) || shownTab?.before)) || {kind: 'missing'};
  const frame = screen.kind === 'frame' && FRAME_NAME.test(screen.name || '') && gone !== screen.name ? screen.name! : null;
  const reason = Object.hasOwn(NO_SCREEN, screen.kind) ? screen.kind : 'missing';

  const info: string[] = [];
  if (action) {
    info.push(at.side === 'before' ? '동작 전' : '동작 후', describe(action));
    if (screen.late) info.push(`동작 후 화면 없음 · ${clock(screen.ts)}의 화면`);
    else if (screen.ts) info.push(clock(screen.ts));
    if (screen.url) info.push(screen.url);
  }

  // A tab by the host of its address at the moment shown (after it went to another page, that
  // page), else by the model's label; never by its id.
  const labels = new Map(listOf(model.tabInfo).map((t) => [t.targetId, t.label]));
  const tabName = (t: string) => {
    const tv = view?.tabs?.[t];
    const url = tv && ((at.side === 'after' && tv.afterUrl) || tv.url);
    const label = labels.get(t) || '탭';
    return {text: (url && hostOf(url)) || label, title: url || label};
  };

  const slice = <T,>(all: T[] | undefined, range: [number, number] | undefined) =>
    Array.isArray(range) ? listOf(all).slice(range[0], range[1]) : [];
  const lines = [
    ...slice(model.network, view?.network).map((n) => [
      'network',
      `${clock(n.ts)} ${n.method} ${n.url} ${n.error || (n.status ?? '-')}`,
    ]),
    ...slice(model.console, view?.console).map((c) => ['console', `${clock(c.ts)} console.${c.level}: ${c.text}`]),
  ];

  useLayoutEffect(() => {
    const d = root.dataset;
    if (action) Object.assign(d, {seq: String(action.seq), side: at.side, tab: target || ''});
    d.ready = 'true';
  });

  // The frame did not come: it is gone, or the whole recording is (deleted, the link ended)?
  // The answer counts only while that frame is still the one shown.
  const lost = (name: string) => {
    if (!checkAlive) {
      setGone(name);
      return;
    }
    const shown = now.current.at;
    const still = () => now.current.at === shown;
    checkAlive().then(
      (alive) => {
        if (!still()) return;
        if (alive) setGone(name);
        else onGone?.();
      },
      () => still() && onGone?.(),
    );
  };

  return (
    <div className="replay-view">
      <div id="main">
        <section id="stage" aria-label="화면">
          <div id="screen">
            <img
              id="frame"
              alt="이 시점의 화면"
              hidden={!frame}
              src={frame ? frameUrl(frame) : undefined}
              data-name={frame ?? undefined}
              onError={() => frame && lost(frame)}
            />
            <p id="no-frame" hidden={!!frame} data-reason={frame ? undefined : reason}>
              {frame ? '' : NO_SCREEN[reason]}
            </p>
          </div>
          <Text as="p" id="frame-info" color="muted" data-late={screen.late ? 'true' : 'false'}>
            {info.join(' · ')}
          </Text>
          <div id="controls">
            <div id="tabs" role="group" aria-label="탭">
              {tabs.map((t, n) => {
                const name = tabName(t);
                return (
                  <span key={t} data-target={t} title={name.title}>
                    <ToggleButton
                      size="sm"
                      isSelected={t === target}
                      onChange={() => change({tab: action?.targetId === t ? null : t})}
                    >
                      <span className="pilot-tab">{`${n + 1}: ${name.text}`}</span>
                    </ToggleButton>
                  </span>
                );
              })}
            </div>
            <div id="sides" role="group" aria-label="동작 전후">
              <span id="before">
                <ToggleButton size="sm" isSelected={at.side === 'before'} onChange={() => change({side: 'before'})}>
                  동작 전
                </ToggleButton>
              </span>
              <span id="after">
                <ToggleButton size="sm" isSelected={at.side === 'after'} onChange={() => change({side: 'after'})}>
                  동작 후
                </ToggleButton>
              </span>
            </div>
          </div>
          <Timeline model={model} actions={actions} kinds={kinds} index={action ? at.index : -1} onMark={clickMark} />
          {/* It stays open from one action to the next. */}
          <div hidden={!lines.length}>
            <Accordion>
              <AccordionItem title="이 동작 전후의 네트워크와 콘솔" headingLevel={2}>
                <ol id="extra-lines">
                  {lines.map(([kind, text], i) => (
                    <li key={i} data-kind={kind}>
                      {text}
                    </li>
                  ))}
                </ol>
              </AccordionItem>
            </Accordion>
          </div>
          {/* What is shown now, said to a screen reader when ← → or a click changes it. */}
          <p id="replay-live" className="pilot-said" aria-live="polite">
            {info.join(', ')}
          </p>
        </section>
        <aside id="list-pane" aria-label="동작 목록">
          <Heading level={2} size="title">
            동작 목록
          </Heading>
          <List className="actions-list" size="sm" wrap emptyState="동작이 없습니다">
            {actions.length
              ? actions.map((a, i) => {
                  const tv = a.targetId ? views[i]?.tabs?.[a.targetId] : undefined;
                  const off = tv?.before?.kind === 'off' && (tv.after || tv.before).kind === 'off';
                  return (
                    <Step key={i} a={a} i={i} kind={kinds[i]!} off={off} current={i === at.index} onSelect={choose} />
                  );
                })
              : null}
          </List>
        </aside>
      </div>
    </div>
  );
}
