// The replay view of one recording: the screen, the action list and the timeline. Shared by
// the built-in Pegboard page (chrome://pegboard, Chromium build) and the loopback replay page
// of the plain-Chrome mode (served by the daemon, crates/pegboard-core/src/recording/replay).
// Only how the data and the frames are reached differs: the host page passes `loadModel` and
// `frameUrl`.
//
// It draws what the model says (the daemon judges which screen goes with which action and
// tab: model.rs `views`) and makes no judgment of its own. Everything shown comes from the
// recording's own files (page addresses, error texts, what a person did) and is put in as
// text only (`textContent`); nothing is ever parsed as HTML.

// ---- words ----

const NO_SCREEN = {
  pruned: '화면 지워짐',
  capped: '화면 기록 멈춤(녹화 하나 1GB)',
  off: '화면 기록 꺼짐',
  missing: '화면 없음',
};

const SIGN = { failed: '✗', denied: '⛔', human: '👤', ok: '✓' };
const KIND_WORD = { failed: '실패', denied: '거부', human: '사람 개입' };

// Only names the frame routes take are ever asked for.
const FRAME_NAME = /^[0-9A-F]{32}\/[0-9]{6,10}\.jpg$/;

// A timeline mark's width in px (app.css `.mark`); incident marks closer than this go on
// another row, at most `ROWS`; more become one "+n" mark on a row of their own.
const MARK_WIDTH = 16;
const ROWS = 3;
const ROW_HEIGHT = 18;

// ---- helpers ----

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

function button(className, text) {
  const b = el('button', className, text);
  b.type = 'button';
  return b;
}

// The local time of day of `ts`, `HH:MM:SS`.
function clock(ts) {
  const t = Date.parse(ts);
  if (Number.isNaN(t)) return String(ts || '');
  const d = new Date(t);
  const two = (n) => String(n).padStart(2, '0');
  return two(d.getHours()) + ':' + two(d.getMinutes()) + ':' + two(d.getSeconds());
}

// The host (with its port) of `url`; '' for an address without one (about:blank).
function hostOf(url) {
  try {
    return new URL(url).host || '';
  } catch (_) {
    return '';
  }
}

// The command line as logged. A log entry's `args` is the whole command line (its first
// word the command); older recordings (format 1) and planted test data have the arguments
// only.
function commandLine(action) {
  const args = Array.isArray(action.args) ? action.args : [];
  const words = args.length > 0 && args[0] === action.command ? args : [action.command].concat(args);
  return words.join(' ');
}

function describe(action) {
  if (action.kind === 'human') {
    return '사람 개입: ' + (action.what || '') + (action.certain === false ? ' (가능성)' : '');
  }
  // A typed value the log did not keep is shown as it was logged, with a lock.
  return commandLine(action) + (action.redacted ? ' 🔒' : '');
}

// Builds the view's elements (the ids are what the tests and the host pages look for).
function build() {
  const wrap = el('div', 'replay-view');
  const head = el('header');
  head.id = 'head';
  const title = el('h1', null, '녹화');
  title.id = 'title';
  const summary = el('p');
  summary.id = 'summary';
  head.append(title, summary);

  const main = el('main');
  main.id = 'main';
  const stage = el('section');
  stage.id = 'stage';
  stage.setAttribute('aria-label', '화면');
  const screen = el('div');
  screen.id = 'screen';
  const img = el('img');
  img.id = 'frame';
  img.alt = '그 시점의 화면';
  img.hidden = true;
  const noFrame = el('p');
  noFrame.id = 'no-frame';
  noFrame.hidden = true;
  screen.append(img, noFrame);
  const info = el('p');
  info.id = 'frame-info';
  const controls = el('div');
  controls.id = 'controls';
  const tabs = el('div');
  tabs.id = 'tabs';
  tabs.setAttribute('role', 'group');
  tabs.setAttribute('aria-label', '탭');
  const sides = el('div');
  sides.id = 'sides';
  const before = button(null, '◀ 직전');
  before.id = 'before';
  const after = button(null, '직후 ▶');
  after.id = 'after';
  sides.append(before, after);
  controls.append(tabs, sides);
  const timeline = el('div');
  timeline.id = 'timeline';
  timeline.setAttribute('role', 'group');
  timeline.setAttribute('aria-label', '시간축');
  const markList = el('ol');
  markList.id = 'mark-list';
  markList.hidden = true;
  markList.setAttribute('aria-label', '묶인 동작');
  const extras = el('details');
  extras.id = 'extras';
  const extrasSummary = el('summary', null, '네트워크 · 콘솔 (이 동작 전후)');
  const extraLines = el('ol');
  extraLines.id = 'extra-lines';
  extras.append(extrasSummary, extraLines);
  stage.append(screen, info, controls, timeline, markList, extras);

  // What is shown now, said to a screen reader when ← → or a click changes it.
  const live = el('p');
  live.id = 'replay-live';
  live.setAttribute('aria-live', 'polite');
  for (const [k, v] of Object.entries({
    position: 'absolute', width: '1px', height: '1px', overflow: 'hidden',
    clip: 'rect(0 0 0 0)', whiteSpace: 'nowrap',
  })) {
    live.style[k] = v;
  }
  stage.append(live);

  const listPane = el('aside');
  listPane.id = 'list-pane';
  listPane.setAttribute('aria-label', '동작 목록');
  const actions = el('ol');
  actions.id = 'actions';
  listPane.append(el('h2', null, '동작 목록'), actions);
  main.append(stage, listPane);
  wrap.append(head, main);
  return {
    wrap, title, summary, main, img, noFrame, info, tabs, before, after, timeline, markList,
    extras, extraLines, actions, live,
  };
}

/**
 * Shows one recording in `root`.
 *
 * - `loadModel()`: a promise of the replay model (model.rs `ReplayModel`).
 * - `frameUrl(name)`: the address of frame `<targetId>/<file>` (a well-formed name).
 * - `checkAlive()` (optional): when a frame does not load, a promise of whether the
 *   recording can still be read (false: `onError`; true: "화면 없음").
 * - `onModel(model)` (optional): the model, once drawn (the host's title, buttons).
 * - `onError(error)`: the recording could not be read.
 *
 * `root.dataset` tells the state: `ready` (`true` or `error`), `seq`, `side`, `tab`.
 */
export default function ReplayView({ root, loadModel, frameUrl, checkAlive, onModel, onError }) {
  const ui = build();
  root.append(ui.wrap);

  const state = {
    model: null,
    actions: [],
    views: [],
    tabInfo: new Map(), // target -> TabInfo
    incidentKind: new Map(), // seq -> failed | denied | human
    index: 0, // the selected action
    side: 'before',
    tab: null, // the tab shown; null: the selected action's
    lastMark: null, // the timeline mark clicked last, while nothing else was chosen since
  };

  const kindOf = (action) => state.incidentKind.get(action.seq) || 'ok';

  function fail(error) {
    root.dataset.ready = 'error';
    ui.main.hidden = true;
    if (onError) onError(error);
  }

  // ---- rendering ----

  function renderHead() {
    const m = state.model.manifest || {};
    ui.title.textContent = '세션 "' + (m.sessionName || m.sessionId || '') + '"';
    const commands = state.actions.filter((a) => a.kind !== 'human').length;
    const count = (k) => (state.model.incidents || []).filter((i) => i.kind === k).length;
    const parts = [
      clock(m.startedAt) + '–' + (m.endedAt ? clock(m.endedAt) : '진행 중'),
      '명령 ' + commands,
      '실패 ' + count('failed'),
      '거부 ' + count('denied'),
      '사람 개입 ' + count('human'),
    ];
    if (m.screen === 'pruned') parts.push(NO_SCREEN.pruned);
    if (m.screen === 'capped') parts.push(NO_SCREEN.capped);
    if (m.screen === 'none') parts.push('화면 기록 없음');
    parts.push(m.recordingId || '');
    ui.summary.textContent = parts.join(' · ');
  }

  // Whether the action's own tab was on a screen-off page on both sides of it (the model
  // says so; nothing of such a page is recorded, which is not a failure).
  function offBothSides(i) {
    const a = state.actions[i];
    const view = state.views[i];
    const tv = view && view.tabs && a && a.targetId ? view.tabs[a.targetId] : null;
    if (!tv || !tv.before) return false;
    return tv.before.kind === 'off' && (tv.after || tv.before).kind === 'off';
  }

  function renderList() {
    const list = ui.actions;
    list.replaceChildren();
    state.actions.forEach((a, i) => {
      const kind = kindOf(a);
      const li = el('li', kind);
      li.dataset.seq = String(a.seq);
      const what = el('span', 'what', describe(a));
      if (offBothSides(i)) {
        const off = el('span', 'off-sign', '📷');
        off.title = NO_SCREEN.off;
        off.setAttribute('aria-label', NO_SCREEN.off);
        what.append(' ', off);
        li.dataset.screen = 'off';
      }
      li.append(el('span', 'time', clock(a.ts)), el('span', 'sign', SIGN[kind]), what);
      if (a.error) li.append(el('span', 'detail', a.error));
      if (a.url) li.append(el('span', 'detail', a.url));
      // In the Tab order: Enter (or Space) chooses it, as a click does.
      li.tabIndex = 0;
      li.addEventListener('click', () => select(i, 'before'));
      li.addEventListener('keydown', (e) => {
        if ((e.key === 'Enter' || e.key === ' ') && e.target === li) {
          e.preventDefault();
          select(i, 'before');
        }
      });
      list.append(li);
    });
    if (state.actions.length === 0) list.append(el('li', null, '동작 없음'));
  }

  function markTitle(a) {
    const kind = kindOf(a);
    return clock(a.ts) + ' ' + (KIND_WORD[kind] ? KIND_WORD[kind] + ': ' : '') + describe(a);
  }

  // Where each action sits on the timeline, in % of its width.
  function positions() {
    const m = state.model.manifest || {};
    const times = state.actions.map((a) => Date.parse(a.ts));
    const known = times.filter((t) => !Number.isNaN(t));
    const least = known.reduce((a, b) => Math.min(a, b), Infinity);
    const most = known.reduce((a, b) => Math.max(a, b), -Infinity);
    let start = Date.parse(m.startedAt);
    let end = Date.parse(m.endedAt);
    if (Number.isNaN(start)) start = known.length ? least : 0;
    if (Number.isNaN(end)) end = known.length ? Math.max(most, start) : start;
    const span = Math.max(end - start, 1);
    return times.map((t, i) =>
      Number.isNaN(t)
        ? (100 * (i + 0.5)) / state.actions.length
        : Math.min(100, Math.max(0, (100 * (t - start)) / span)),
    );
  }

  function clickMark(i) {
    // First the screen before; once more, the screen after.
    const again = state.lastMark === i && state.side === 'before' && state.tab === null;
    select(i, again ? 'after' : 'before');
    state.lastMark = i;
  }

  function showMarkList(indexes) {
    const list = ui.markList;
    list.replaceChildren();
    for (const i of indexes) {
      const a = state.actions[i];
      const li = el('li');
      const b = button('mark-item ' + kindOf(a), SIGN[kindOf(a)] + ' ' + markTitle(a));
      b.dataset.seq = String(a.seq);
      b.addEventListener('click', () => {
        list.hidden = true;
        clickMark(i);
      });
      li.append(b);
      list.append(li);
    }
    list.hidden = false;
  }

  function renderTimeline() {
    const line = ui.timeline;
    line.replaceChildren();
    ui.markList.hidden = true;
    const where = positions();
    const width = line.clientWidth || 800;
    const place = (mark, pct, row) => {
      mark.style.left = pct + '%';
      mark.style.top = -9 + row * ROW_HEIGHT + 'px';
    };
    // Plain actions first (their dots may overlap), incidents above them.
    const incidents = [];
    state.actions.forEach((a, i) => {
      const kind = kindOf(a);
      if (kind !== 'ok') {
        incidents.push(i);
        return;
      }
      const mark = button('mark ok', '');
      mark.dataset.seq = String(a.seq);
      mark.dataset.kind = kind;
      mark.title = markTitle(a);
      mark.setAttribute('aria-label', markTitle(a));
      place(mark, where[i], 0);
      mark.addEventListener('click', () => clickMark(i));
      line.append(mark);
    });
    // Incidents in time order: each on the first row where it clears the one before it.
    incidents.sort((x, y) => where[x] - where[y] || x - y);
    const last = new Array(ROWS).fill(-Infinity); // px of the last mark per row
    let group = null; // the open "+n" mark: { x, indexes, mark }
    let rows = 1;
    for (const i of incidents) {
      const a = state.actions[i];
      const kind = kindOf(a);
      const x = (where[i] / 100) * width;
      const row = last.findIndex((p) => x - p >= MARK_WIDTH);
      if (row >= 0) {
        last[row] = x;
        rows = Math.max(rows, row + 1);
        const mark = button('mark ' + kind, SIGN[kind]);
        mark.dataset.seq = String(a.seq);
        mark.dataset.kind = kind;
        mark.title = markTitle(a);
        mark.setAttribute('aria-label', markTitle(a));
        place(mark, where[i], row);
        mark.addEventListener('click', () => clickMark(i));
        line.append(mark);
        continue;
      }
      // No row has room: into the "+n" mark at this place, on the row below the others.
      if (!group || x - group.x >= MARK_WIDTH) {
        const mark = button('mark more', '');
        group = { x, indexes: [], mark };
        const g = group;
        place(mark, where[i], ROWS);
        mark.addEventListener('click', () => showMarkList(g.indexes));
        line.append(mark);
        rows = ROWS + 1;
      }
      group.indexes.push(i);
      group.mark.textContent = '+' + group.indexes.length;
      group.mark.dataset.seqs = group.indexes.map((n) => state.actions[n].seq).join(' ');
      group.mark.title = group.indexes.map((n) => markTitle(state.actions[n])).join('\n');
      group.mark.setAttribute('aria-label', '동작 ' + group.indexes.length + '개 묶음: ' +
                                                group.indexes.map((n) => markTitle(state.actions[n])).join(', '));
    }
    line.style.height = 34 + (rows - 1) * ROW_HEIGHT + 'px';
    markCurrent();
  }

  // How a tab is named: the host of what it shows (the frame of the side shown, so the
  // screen after it went to another page is named by that page), else its address at that
  // moment, else the model's label (never its id).
  function tabName(target, view) {
    const tv = view && view.tabs ? view.tabs[target] : null;
    const screen = tv && (state.side === 'after' ? tv.after || tv.before : tv.before);
    const url = (screen && screen.url) || (tv && state.side === 'after' && tv.afterUrl) || (tv && tv.url);
    const host = url ? hostOf(url) : '';
    const info = state.tabInfo.get(target);
    const label = (info && info.label) || '탭';
    return { text: host || label, title: url || label };
  }

  function renderTabs(view, shown) {
    const box = ui.tabs;
    box.replaceChildren();
    (state.model.tabs || []).forEach((target, n) => {
      const name = tabName(target, view);
      const b = button('tab', n + 1 + ': ' + name.text);
      b.dataset.target = target;
      b.title = name.title;
      b.setAttribute('aria-pressed', target === shown ? 'true' : 'false');
      b.addEventListener('click', () => {
        const a = state.actions[state.index];
        state.tab = a && a.targetId === target ? null : target;
        state.lastMark = null;
        show();
      });
      box.append(b);
    });
  }

  function renderExtras(view) {
    const box = ui.extraLines;
    box.replaceChildren();
    const lines = [];
    const slice = (all, range) => (Array.isArray(range) ? (all || []).slice(range[0], range[1]) : []);
    for (const n of slice(state.model.network, view && view.network)) {
      const status = n.error ? n.error : n.status === null || n.status === undefined ? '-' : String(n.status);
      lines.push(['network', clock(n.ts) + ' ' + n.method + ' ' + n.url + ' ' + status]);
    }
    for (const c of slice(state.model.console, view && view.console)) {
      lines.push(['console', clock(c.ts) + ' console.' + c.level + ': ' + c.text]);
    }
    for (const [kind, text] of lines) {
      const li = el('li', kind, text);
      li.dataset.kind = kind;
      box.append(li);
    }
    ui.extras.hidden = lines.length === 0;
  }

  function showNoFrame(reason) {
    const img = ui.img;
    img.hidden = true;
    img.removeAttribute('src');
    delete img.dataset.name;
    const p = ui.noFrame;
    p.textContent = NO_SCREEN[reason] || NO_SCREEN.missing;
    p.dataset.reason = NO_SCREEN[reason] ? reason : 'missing';
    p.hidden = false;
  }

  // The tab shown for action `i`: the one chosen, else the action's own, else the first.
  function shownTab(i) {
    const a = state.actions[i];
    const view = state.views[i];
    const tabs = state.model.tabs || [];
    if (state.tab) return state.tab;
    if (a && a.targetId && view && view.tabs && view.tabs[a.targetId]) return a.targetId;
    return tabs[0] || null;
  }

  function markCurrent() {
    const a = state.actions[state.index];
    const seq = a ? String(a.seq) : null;
    for (const node of ui.wrap.querySelectorAll('#actions li, #timeline .mark')) {
      const current = seq !== null && (node.dataset.seq === seq || (node.dataset.seqs || '').split(' ').includes(seq));
      node.setAttribute('aria-current', current ? 'true' : 'false');
      if (current && node.tagName === 'LI') node.scrollIntoView({ block: 'nearest' });
    }
  }

  function show() {
    const a = state.actions[state.index];
    if (!a) {
      showNoFrame('missing');
      return;
    }
    const view = state.views[state.index];
    const target = shownTab(state.index);
    const tv = view && view.tabs && target ? view.tabs[target] : null;
    // `after` is sent only when it differs from `before`.
    const screen = (tv && (state.side === 'after' ? tv.after || tv.before : tv.before)) || { kind: 'missing' };
    const img = ui.img;
    if (screen.kind === 'frame' && FRAME_NAME.test(screen.name)) {
      ui.noFrame.hidden = true;
      img.dataset.name = screen.name;
      img.hidden = false;
      img.src = frameUrl(screen.name);
    } else {
      showNoFrame(screen.kind);
    }
    const info = [state.side === 'before' ? '직전' : '직후', describe(a)];
    if (screen.late) info.push('직후 캡처 없음 · ' + clock(screen.ts) + '의 화면');
    else if (screen.ts) info.push(clock(screen.ts));
    if (screen.url) info.push(screen.url);
    ui.info.textContent = info.join(' · ');
    ui.live.textContent = info.join(', ');
    ui.info.dataset.late = screen.late ? 'true' : 'false';
    ui.before.setAttribute('aria-pressed', state.side === 'before' ? 'true' : 'false');
    ui.after.setAttribute('aria-pressed', state.side === 'after' ? 'true' : 'false');
    markCurrent();
    renderTabs(view, target);
    renderExtras(view);
    root.dataset.seq = String(a.seq);
    root.dataset.side = state.side;
    root.dataset.tab = target || '';
  }

  function select(i, side) {
    if (i < 0 || i >= state.actions.length) return;
    state.index = i;
    state.side = side;
    state.tab = null;
    state.lastMark = null;
    show();
  }

  function onKey(e) {
    if (e.altKey || e.ctrlKey || e.metaKey || ui.main.hidden) return;
    if (e.key === 'ArrowLeft') {
      select(state.index - 1, 'before');
      e.preventDefault();
    } else if (e.key === 'ArrowRight') {
      select(state.index + 1, 'before');
      e.preventDefault();
    }
  }

  function start(model) {
    state.model = model;
    state.actions = Array.isArray(model.actions) ? model.actions : [];
    state.views = Array.isArray(model.views) ? model.views : [];
    for (const info of Array.isArray(model.tabInfo) ? model.tabInfo : []) state.tabInfo.set(info.targetId, info);
    for (const inc of model.incidents || []) state.incidentKind.set(inc.seq, inc.kind);
    renderHead();
    renderList();
    renderTimeline();
    const first = state.actions.findIndex((a) => a.seq === model.startSeq);
    ui.img.addEventListener('error', () => {
      const img = ui.img;
      if (img.hidden) return;
      const asked = img.dataset.name;
      // A frame that will not come: gone, or the whole recording (deleted, link ended)? The
      // answer counts only while that frame is still the one shown.
      const still = () => !img.hidden && img.dataset.name === asked;
      if (!checkAlive) {
        showNoFrame('missing');
        return;
      }
      Promise.resolve()
        .then(checkAlive)
        .then((alive) => {
          if (!still()) return;
          if (alive) showNoFrame('missing');
          else fail(new Error('the recording can no longer be read'));
        })
        .catch((e) => {
          if (still()) fail(e);
        });
    });
    ui.before.addEventListener('click', () => {
      state.lastMark = null;
      state.side = 'before';
      show();
    });
    ui.after.addEventListener('click', () => {
      state.lastMark = null;
      state.side = 'after';
      show();
    });
    document.addEventListener('keydown', onKey);
    if (typeof ResizeObserver === 'function') {
      let width = ui.timeline.clientWidth;
      new ResizeObserver(() => {
        if (ui.timeline.clientWidth === width) return;
        width = ui.timeline.clientWidth;
        renderTimeline();
      }).observe(ui.timeline);
    }
    select(first >= 0 ? first : 0, 'before');
    if (state.actions.length === 0) show();
    if (onModel) onModel(model);
    root.dataset.ready = 'true';
  }

  Promise.resolve()
    .then(loadModel)
    .then(start)
    .catch(fail);

  return {
    element: ui.wrap,
    // Selects the action nearest in time to `ts` (a visited page's time).
    selectNear(ts) {
      const t = Date.parse(ts);
      if (Number.isNaN(t) || state.actions.length === 0) return;
      let best = 0;
      let bestGap = Infinity;
      state.actions.forEach((a, i) => {
        const gap = Math.abs(Date.parse(a.ts) - t);
        if (gap < bestGap) {
          best = i;
          bestGap = gap;
        }
      });
      select(best, 'before');
    },
    destroy() {
      document.removeEventListener('keydown', onKey);
      ui.wrap.remove();
    },
  };
}
