// chrome://pegboard, the built-in Pegboard page (3-3 design 5.6): now (open sessions and
// waiting confirmations), recordings (list, replay, visited pages), confirmations (waiting
// and past decisions) and settings.
//
// Everything shown comes from the daemon and goes in with textContent; nothing is parsed as
// HTML (the page's Trusted Types allow no policy). A visited address is text with a copy
// button, never a link. A change (an answer, close, keep, delete, settings) is sent from a
// click only; the browser checks that a person's input came with it.
import {addWebUiListener, sendWithPromise} from 'chrome://resources/js/cr.js';
import ReplayView from '/replay_view.js';

// ---- words ----

const VIEWS = [
  ['now', '지금'],
  ['recordings', '기록'],
  ['confirmations', '확인'],
  ['settings', '설정'],
];

const CLASS_WORD = {
  navigate: '이동', click: '클릭', fill: '입력', snapshot: '스냅샷', scroll: '스크롤',
  wait: '기다리기', read: '읽기', get: '가져오기', interact: '조작', eval: '스크립트 실행',
  download: '다운로드', upload: '업로드', state: '쿠키·저장소', clipboard: '클립보드',
};
const VERDICT_WORD = {allow: '허용', ask: '묻기', deny: '거부'};
const OUTCOME_WORD = {
  approved: '허용', approvedForSession: '세션 동안 허용', denied: '거부', timedOut: '시간 초과',
  noResponder: '답할 사람 없음', cancelled: '취소', stale: '페이지 바뀜',
};
const BY_WORD = {
  browser: '브라우저 창', ui: 'Pegboard 화면', api: 'API', session: '세션 동안 허용',
};
const ERROR_WORD = {
  daemon_unavailable: '데몬이 연결되어 있지 않습니다',
  timeout: '데몬이 제때 답하지 않았습니다',
  needs_click: '버튼을 눌러서만 할 수 있습니다',
  not_found: '찾을 수 없습니다(이미 끝났거나 지워졌습니다)',
  recording_running: '진행 중인 녹화는 지울 수 없습니다',
  conflict: '다른 곳에서 바뀌었습니다',
  too_large: '너무 큽니다',
  busy: '요청이 너무 많습니다',
  bad_params: '잘못된 요청입니다',
  internal: '데몬 오류',
};
const SCREEN_WORD = {
  none: '화면 기록 없음', recorded: '화면 있음', capped: '화면 멈춤(용량)', pruned: '화면 지워짐',
};

// ---- helpers ----

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

function button(text, onClick, className) {
  const b = el('button', className || null, text);
  b.type = 'button';
  b.addEventListener('click', onClick);
  return b;
}

// Text an agent chose (a session name), safe to show on one line: control and direction
// characters become visible marks, and it is cut to `max` characters.
function plain(text, max) {
  const s = String(text == null ? '' : text)
      .replace(/[\u0000-\u001f\u007f-\u009f]/g, '·')
      .replace(/[‎‏‪-‮⁦-⁩]/g, '�');
  const m = max || 80;
  return s.length > m ? s.slice(0, m) + '…' : s;
}

function clock(ts) {
  const t = Date.parse(ts);
  if (Number.isNaN(t)) return String(ts || '');
  const d = new Date(t);
  const two = (n) => String(n).padStart(2, '0');
  return d.getFullYear() + '-' + two(d.getMonth() + 1) + '-' + two(d.getDate()) + ' ' +
      two(d.getHours()) + ':' + two(d.getMinutes());
}

function bytes(n) {
  const v = Number(n) || 0;
  if (v >= 1e9) return (v / 1e9).toFixed(2) + ' GB';
  if (v >= 1e6) return (v / 1e6).toFixed(1) + ' MB';
  if (v >= 1e3) return Math.round(v / 1e3) + ' KB';
  return v + ' B';
}

function errorText(e) {
  const code = e && e.code;
  return (ERROR_WORD[code] || '오류') + (code ? ' (' + code + ')' : '');
}

function request(method, params) {
  return sendWithPromise('request', method, JSON.stringify(params || {}));
}

// ---- state ----

const state = {
  connected: false,
  view: 'now',
  recordingId: null,
  overview: null,
  classDefaults: {},
  replay: null,
  refresh: null,
};

const $ = (id) => document.getElementById(id);

function say(text, isError) {
  const p = $('notice');
  p.textContent = text || '';
  p.dataset.error = isError ? 'true' : 'false';
  p.hidden = !text;
}

// ---- routing ----

function parsePath(pathname) {
  const parts = pathname.split('/').filter(Boolean);
  if (parts[0] === 'recordings' && parts.length === 2 && /^r_[a-z2-7]{8}$/.test(parts[1])) {
    return {view: 'recordings', recordingId: parts[1]};
  }
  if (parts.length === 1 && ['recordings', 'confirmations', 'settings'].includes(parts[0])) {
    return {view: parts[0], recordingId: null};
  }
  return {view: 'now', recordingId: null};
}

function go(view, recordingId) {
  const path = '/' + (view === 'now' ? '' : view) + (recordingId ? '/' + recordingId : '');
  if (location.pathname !== path) history.pushState({}, '', path);
  route();
}

function route() {
  const r = parsePath(location.pathname);
  state.view = r.view;
  state.recordingId = r.recordingId;
  if (state.replay) {
    state.replay.destroy();
    state.replay = null;
  }
  if (state.refresh) {
    clearInterval(state.refresh);
    state.refresh = null;
  }
  for (const b of document.querySelectorAll('#nav button')) {
    b.setAttribute('aria-current', b.dataset.view === state.view ? 'page' : 'false');
  }
  say('');
  render();
}

// ---- views ----

function render() {
  if (!state.connected) {
    $('app').replaceChildren();
    return Promise.resolve();
  }
  const main = $('app');
  main.dataset.view = state.view;
  if (state.view === 'now') return renderNow(main);
  if (state.view === 'recordings') {
    return state.recordingId ? renderRecording(main, state.recordingId) : renderRecordings(main);
  }
  if (state.view === 'confirmations') return renderConfirmations(main);
  return renderSettings(main);
}

// The policy that differs from the defaults, in words.
function policyLine(s) {
  const p = s.policy || {};
  const parts = [];
  for (const c of p.allow || []) parts.push((CLASS_WORD[c] || c) + ' 허용');
  for (const c of p.deny || []) parts.push((CLASS_WORD[c] || c) + ' 거부');
  for (const c of s.allowedForSession || []) parts.push((CLASS_WORD[c] || c) + ' 세션 동안 허용');
  parts.push((p.allowDomains || []).length ? '도메인 ' + p.allowDomains.join(', ') + '만' :
                                             '도메인 제한 없음');
  if (p.uploadDir) parts.push('업로드 폴더 있음');
  if (p.noExpire) parts.push('만료 없음');
  return '정책: ' + parts.join(' · ');
}

function sessionCard(s) {
  const card = el('article', 'card session');
  card.dataset.session = String(s.id);
  // The daemon's ID first; the name an agent gave is a dim second line (it may pose as a
  // header otherwise).
  const head = el('h3', 'card-head');
  head.append(el('span', 'id', String(s.id)),
              el('span', 'meta', ' · ' + plain(s.profile, 40) + ' · 탭 ' + (s.targets || []).length +
                                     ' · 마지막 명령 ' + clock(s.lastActivityAt)));
  card.append(head);
  card.append(el('p', 'name', '에이전트가 붙인 이름: «' + plain(s.name) + '»'));
  card.append(el('p', 'policy', policyLine(s)));
  const actions = el('div', 'actions');
  actions.append(
      button('에이전트 창 보기', () => {
        sendWithPromise('showSession', String(s.id))
            .then((r) => say(r && r.shown ? '' : '에이전트 창을 찾지 못했습니다'))
            .catch((e) => say(errorText(e), true));
      }),
      button('녹화 보기', () => go('recordings', s.recordingId)),
      button('세션 닫기', () => {
        request('sessions.close', {sessionId: s.id})
            .then(() => say('세션을 닫았습니다'))
            .catch((e) => say(errorText(e), true));
      }, 'danger'));
  card.append(actions);
  return card;
}

function secondsLeft(expiresAt) {
  const t = Date.parse(expiresAt);
  return Number.isNaN(t) ? null : Math.max(0, Math.round((t - Date.now()) / 1000));
}

function confirmCard(c) {
  const card = el('article', 'card confirm');
  card.dataset.confirm = String(c.confirmId);
  const left = secondsLeft(c.expiresAt);
  const head = el('h3', 'card-head');
  head.append(el('span', 'id', '세션 ' + String(c.sessionId)),
              el('span', 'meta', ' · ' + (CLASS_WORD[c.class] || plain(c.class)) +
                                     (left === null ? '' : ' · ' + left + '초 남음')));
  card.append(head);
  card.append(el('p', 'name', '에이전트가 붙인 이름: «' + plain(c.sessionName) + '»'));
  const lines = el('dl', 'details');
  for (const d of c.details || []) {
    lines.append(el('dt', null, plain(d.label, 40)), el('dd', null, plain(d.value, 1000)));
  }
  card.append(lines);
  const answer = (a) => () => {
    request('confirmations.respond', {confirmId: c.confirmId, answer: a})
        .then(() => say('답했습니다'))
        .catch((e) => say(errorText(e), true));
  };
  const actions = el('div', 'actions');
  actions.append(button('허용', answer('approve')), button('거부', answer('deny'), 'danger'));
  if (c.offerAllowForSession) actions.append(button('이 세션에서 계속 허용', answer('allowForSession')));
  card.append(actions);
  return card;
}

async function loadOverview() {
  const o = await request('overview');
  state.overview = o;
  state.classDefaults = o.classDefaults || {};
  const status = o.status || {};
  $('status').textContent = '데몬 연결됨' + (status.version ? ' · ' + plain(status.version, 40) : '');
  const pending = (o.pending || []).length;
  const tab = document.querySelector('#nav button[data-view="confirmations"]');
  if (tab) tab.textContent = '확인' + (pending ? ' (' + pending + ')' : '');
  return o;
}

async function renderNow(main) {
  try {
    const o = await loadOverview();
    if (state.view !== 'now') return;
    const sessions = o.sessions || [];
    const pending = o.pending || [];
    const parts = [el('h2', null, '열린 세션 ' + sessions.length)];
    for (const s of sessions) parts.push(sessionCard(s));
    parts.push(el('h2', null, '기다리는 확인 ' + pending.length));
    for (const c of pending) parts.push(confirmCard(c));
    main.replaceChildren(...parts);
  } catch (e) {
    main.replaceChildren(el('p', 'error', '읽지 못했습니다: ' + errorText(e)));
  }
}

let recordingFilter = 'all';
let recordingText = '';

async function renderRecordings(main) {
  try {
    const r = await request('recordings.list', {filter: recordingFilter, limit: 100});
    if (state.view !== 'recordings' || state.recordingId) return;
    const filters = el('div', 'filters');
    for (const [f, word] of [['all', '전체'], ['failed', '실패만'], ['kept', 'keep만']]) {
      const b = button(word, () => {
        recordingFilter = f;
        render();
      });
      b.dataset.filter = f;
      b.setAttribute('aria-pressed', f === recordingFilter ? 'true' : 'false');
      filters.append(b);
    }
    const search = el('input');
    search.type = 'search';
    search.placeholder = '세션 이름·ID로 거르기';
    search.value = recordingText;
    search.setAttribute('aria-label', '세션 이름·ID로 거르기');
    const list = el('ul', 'recordings');
    const fill = () => {
      const q = recordingText.trim().toLowerCase();
      list.replaceChildren();
      for (const rec of r.recordings || []) {
        const hay = (String(rec.sessionName) + ' ' + rec.sessionId + ' ' + rec.recordingId).toLowerCase();
        if (q && !hay.includes(q)) continue;
        const li = el('li', 'recording');
        li.dataset.recording = String(rec.recordingId);
        li.tabIndex = 0;
        const open = () => go('recordings', rec.recordingId);
        li.addEventListener('click', open);
        li.addEventListener('keydown', (e) => {
          if (e.key === 'Enter') open();
        });
        li.append(
            el('span', 'when', clock(rec.startedAt)),
            el('span', 'id', String(rec.sessionId)),
            el('span', 'name', '«' + plain(rec.sessionName, 40) + '»'),
            el('span', 'counts',
               '명령 ' + rec.commands + ' · 실패 ' + rec.failed + ' · 거부 ' + rec.denied +
                   ' · 사람 개입 ' + rec.human),
            el('span', 'screen', (rec.running ? '진행 중 · ' : '') + (SCREEN_WORD[rec.screen] || rec.screen)),
            el('span', 'size', bytes(rec.totalBytes)),
            el('span', 'keep', rec.keep ? '★' : ''));
        list.append(li);
      }
      if (!list.firstChild) list.append(el('li', 'empty', '녹화 없음'));
    };
    search.addEventListener('input', () => {
      recordingText = search.value;
      fill();
    });
    fill();
    main.replaceChildren(el('h2', null, '기록'), filters, search, list,
                         el('p', 'muted', '저장 공간 ' + bytes(r.totalBytes) + ' (keep ' + bytes(r.keptBytes) + ')'));
  } catch (e) {
    main.replaceChildren(el('p', 'error', '읽지 못했습니다: ' + errorText(e)));
  }
}

function visitsList(model, view) {
  const box = el('section', 'visits');
  box.append(el('h3', null, '방문한 페이지'));
  const label = new Map((model.tabInfo || []).map((t) => [t.targetId, t.label]));
  const by = {command: '명령', human: '사람 개입', other: '그 밖'};
  const list = el('ol');
  for (const v of model.visits || []) {
    const li = el('li', 'visit');
    li.dataset.by = String(v.by);
    // The address is text: never a link (it would open with the person's cookies).
    const url = el('span', 'url', plain(v.url, 2000));
    li.append(el('span', 'when', clock(v.ts)), el('span', 'tab', plain(label.get(v.targetId) || '탭', 60)),
              el('span', 'by', by[v.by] || v.by), url);
    li.append(button('복사', (e) => {
      e.stopPropagation();
      sendWithPromise('copy', String(v.url))
          .then(() => say('주소를 복사했습니다'))
          .catch((err) => say(errorText(err), true));
    }, 'copy'));
    li.addEventListener('click', () => view && view.selectNear(v.ts));
    list.append(li);
  }
  if (!list.firstChild) list.append(el('li', 'empty', '없음'));
  box.append(list);
  return box;
}

async function renderRecording(main, id) {
  const head = el('div', 'detail-head');
  const back = button('← 기록', () => go('recordings'));
  const keep = button('keep', () => {
    const on = keep.dataset.keep !== 'true';
    request('recordings.keep', {recordingId: id, keep: on})
        .then(() => {
          keep.dataset.keep = on ? 'true' : 'false';
          keep.textContent = on ? '★ keep 풀기' : '☆ keep';
        })
        .catch((e) => say(errorText(e), true));
  });
  keep.id = 'keep';
  const del = button('삭제', () => {
    request('recordings.delete', {recordingId: id})
        .then(() => go('recordings'))
        .catch((e) => say(errorText(e), true));
  }, 'danger');
  del.id = 'delete';
  head.append(back, keep, del);
  const root = el('div', 'replay-root');
  main.replaceChildren(head, root);
  let lastShape = '';
  const start = () => {
    let model = null;
    const view = ReplayView({
      root,
      loadModel: () => request('recordings.get', {recordingId: id}).then((m) => (model = m)),
      frameUrl: (name) => '/frame/' + id + '/' + name,
      onModel: (m) => {
        const manifest = m.manifest || {};
        keep.dataset.keep = manifest.keep ? 'true' : 'false';
        keep.textContent = manifest.keep ? '★ keep 풀기' : '☆ keep';
        lastShape = (m.actions || []).length + '/' + (manifest.endedAt || '');
        root.dataset.running = manifest.endedAt ? 'false' : 'true';
        const old = main.querySelector('section.visits');
        if (old) old.remove();
        main.append(visitsList(model || m, view));
      },
      onError: (e) => say('녹화를 열 수 없습니다: ' + errorText(e), true),
    });
    return view;
  };
  state.replay = start();
  // A running recording is read again every 2 s while the page is shown.
  state.refresh = setInterval(() => {
    if (document.visibilityState !== 'visible' || root.dataset.running !== 'true') return;
    request('recordings.get', {recordingId: id}).then((m) => {
      const shape = (m.actions || []).length + '/' + ((m.manifest || {}).endedAt || '');
      if (shape === lastShape || state.recordingId !== id) return;
      if (state.replay) state.replay.destroy();
      state.replay = start();
    }).catch(() => {});
  }, 2000);
}

async function renderConfirmations(main) {
  try {
    const [o, h] = await Promise.all([loadOverview(), request('confirmations.history')]);
    if (state.view !== 'confirmations') return;
    const parts = [el('h2', null, '기다리는 확인 ' + (o.pending || []).length)];
    for (const c of o.pending || []) parts.push(confirmCard(c));
    parts.push(el('h2', null, '지난 결정'));
    const table = el('table', 'history');
    const head = el('tr');
    for (const t of ['시각', '세션', '명령', '결과', '누가', '']) head.append(el('th', null, t));
    table.append(head);
    for (const d of h.decisions || []) {
      const row = el('tr');
      row.dataset.recording = String(d.recordingId);
      row.append(el('td', null, clock(d.ts)),
                 el('td', null, String(d.sessionId) + ' «' + plain(d.sessionName, 30) + '»'),
                 el('td', null, plain(d.command, 30)),
                 el('td', null, OUTCOME_WORD[d.outcome] || plain(d.outcome, 30)),
                 el('td', null, d.by ? BY_WORD[d.by] || plain(d.by, 20) : '-'));
      const cell = el('td');
      cell.append(button('녹화로', () => go('recordings', d.recordingId)));
      row.append(cell);
      table.append(row);
    }
    parts.push(table);
    main.replaceChildren(...parts);
  } catch (e) {
    main.replaceChildren(el('p', 'error', '읽지 못했습니다: ' + errorText(e)));
  }
}

function numberField(label, value, step) {
  const wrap = el('label', 'field');
  const input = el('input');
  input.type = 'number';
  input.step = step;
  input.value = String(value);
  wrap.append(el('span', null, label), input);
  return [wrap, input];
}

async function renderSettings(main) {
  try {
    const [s, o] = await Promise.all([request('settings.get'), loadOverview()]);
    if (state.view !== 'settings') return;
    const rec = s.recording || {};
    const form = el('section', 'settings');
    form.append(el('h2', null, '녹화'));
    const [daysField, days] = numberField('보존 일수', rec.maxAgeDays, '1');
    const [totalField, total] = numberField('전체 GB', rec.maxTotalGb, '0.1');
    const [eachField, each] = numberField('녹화 하나 GB', rec.maxPerRecordingGb, '0.1');
    form.append(daysField, totalField, eachField);
    form.append(el('h3', null, '화면을 기록하지 않는 도메인'));
    const domains = [...(rec.screenOffDomains || [])];
    const list = el('ul', 'domains');
    const fill = () => {
      list.replaceChildren();
      domains.forEach((d, i) => {
        const li = el('li');
        li.dataset.domain = d;
        li.append(el('span', null, plain(d, 253)), button('빼기', () => {
          domains.splice(i, 1);
          fill();
        }));
        list.append(li);
      });
    };
    fill();
    const add = el('input');
    add.type = 'text';
    add.placeholder = 'bank.example';
    add.setAttribute('aria-label', '더할 도메인');
    const addButton = button('더하기', () => {
      const d = add.value.trim().toLowerCase();
      if (d && !domains.includes(d)) domains.push(d);
      add.value = '';
      fill();
    });
    form.append(list, add, addButton);
    form.append(el('p', 'muted', '조이는 바뀜(도메인 더하기, 보존 줄이기)은 곧바로, 푸는 바뀜은 다음 탐색·다음 녹화부터 적용됩니다.'));
    if (s.fileMatches === false) {
      form.append(el('p', 'muted', 'config.toml이 손으로 고쳐져 지금 적용된 값과 다릅니다. 저장하면 이 값이 적용됩니다.'));
    }
    const save = button('저장', () => {
      request('settings.set', {
        recording: {
          maxAgeDays: Number(days.value),
          maxTotalGb: Number(total.value),
          maxPerRecordingGb: Number(each.value),
          screenOffDomains: domains,
        },
        expectedVersion: s.version,
      }).then(() => {
        say('저장했습니다');
        render();
      }).catch((e) => {
        if (e && e.code === 'conflict') {
          say('다른 곳에서 설정이 바뀌었습니다. 다시 읽었으니 확인하고 다시 저장하세요.', true);
          render();
        } else {
          say('저장하지 못했습니다: ' + errorText(e) + (e && e.message ? ' — ' + plain(e.message, 200) : ''), true);
        }
      });
    });
    save.id = 'save';
    form.append(save);

    const storage = el('section', 'storage');
    const st = o.storage || {};
    storage.append(el('h2', null, '저장 공간'),
                   el('p', null, '전체 ' + bytes(st.totalBytes) + ' · keep ' + bytes(st.keptBytes)),
                   el('p', 'muted', '지금 정리하려면 터미널에서 pegboard recording prune'));

    const policy = el('section', 'policy');
    policy.append(el('h2', null, '기본 정책 (읽기 전용)'));
    const table = el('table');
    for (const [c, v] of Object.entries(s.classDefaults || {})) {
      const row = el('tr');
      row.append(el('td', null, CLASS_WORD[c] || c), el('td', null, VERDICT_WORD[v] || v));
      table.append(row);
    }
    policy.append(table, el('p', 'muted', '정책은 세션을 만들 때(CLI, MCP 옵션) 정해집니다.'));

    const daemon = el('section', 'daemon');
    const status = s.status || {};
    daemon.append(el('h2', null, '데몬'),
                  el('p', null, '판 ' + plain(status.version || '-', 40) + ' · 브라우저 ' +
                                    plain(status.chromeVersion || '-', 60) + ' · 세션 ' + (status.sessions || 0)));
    main.replaceChildren(form, storage, policy, daemon);
  } catch (e) {
    main.replaceChildren(el('p', 'error', '읽지 못했습니다: ' + errorText(e)));
  }
}

// ---- start ----

function setConnected(connected) {
  state.connected = connected;
  document.body.dataset.connected = connected ? 'true' : 'false';
  const banner = $('banner');
  banner.textContent = connected ? '' :
      '데몬이 꺼져 있습니다. 브라우저가 다시 띄우는 중이거나 멈췄습니다.';
  banner.hidden = connected;
  if (!connected) $('status').textContent = '데몬 연결 없음';
}

function build() {
  const nav = $('nav');
  for (const [view, word] of VIEWS) {
    const b = button(word, () => go(view));
    b.dataset.view = view;
    nav.append(b);
  }
}

// What a change notice makes the current view read again.
const TOPICS_OF = {
  now: ['sessions', 'confirmations'],
  recordings: ['recordings'],
  confirmations: ['confirmations', 'recordings'],
  settings: ['settings'],
};

build();
window.addEventListener('popstate', route);
addWebUiListener('pegboard-connection', (connected) => {
  setConnected(connected);
  render();
});
addWebUiListener('pegboard-changed', (topics) => {
  document.body.dataset.changed = (topics || []).join(' ');
  // A recording's detail reads itself (2 s while it runs); the others read again.
  if (state.view === 'recordings' && state.recordingId) return;
  if ((topics || []).some((t) => (TOPICS_OF[state.view] || []).includes(t))) render();
});
sendWithPromise('ready').then((s) => {
  setConnected(!!s.connected);
  document.body.dataset.ready = 'true';
  route();
});
