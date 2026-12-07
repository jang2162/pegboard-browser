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
  too_soon: '화면이 막 바뀌었습니다. 잠시 뒤 다시 누르세요',
  being_captured: '이 탭이 캡처되는 동안에는 보이지 않습니다',
  page_gone: '페이지가 바뀌었습니다',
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

// Format (bidi, joiners, separators) and invisible characters: the set the daemon's
// display_text escapes (crates/pegboard-core/src/confirm/details.rs is_format, is_invisible)
// and the browser refuses to copy.
const HIDDEN = new RegExp(
    '[\\u00ad\\u0600-\\u0605\\u061c\\u06dd\\u070f\\u0890\\u0891\\u08e2\\u180e' +
    '\\u200b-\\u200f\\u2028-\\u202e\\u2060-\\u2064\\u2066-\\u206f\\ufeff\\ufff9-\\ufffb' +
    '\\u{110bd}\\u{110cd}\\u{13430}-\\u{1343f}\\u{1bca0}-\\u{1bca3}\\u{1d173}-\\u{1d17a}' +
    '\\u{e0001}\\u{e0020}-\\u{e007f}\\u034f\\u115f\\u1160\\u3164\\uffa0\\ufe00-\\ufe0f' +
    '\\u{e0100}-\\u{e01ef}]', 'gu');

// Text an agent chose (a session name), safe to show on one line: control characters
// become '·', format and invisible ones '�', and it is cut to `max` characters.
function plain(text, max) {
  const s = String(text == null ? '' : text)
      .replace(/[\u0000-\u001f\u007f-\u009f]/g, '·')
      .replace(HIDDEN, '�');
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
  return sendWithPromise('request', method, JSON.stringify(params || {})).then((v) => {
    retryDelay = RETRY_FIRST;
    return v;
  }, (e) => {
    if (e && e.code === 'being_captured' && !state.captured) {
      setCaptured(true);
      route();
    }
    throw e;
  });
}

// ---- asking again ----
//
// A view that could not be read because the daemon was away, slow or busy reads itself
// again: after 2 s, then twice as long each time up to 15 s (a daemon that comes back after
// a restart may not answer the very first request).
const RETRY_FIRST = 2000;
const RETRY_MOST = 15000;
const RETRYABLE = ['timeout', 'daemon_unavailable', 'busy', 'page_gone'];
let retryDelay = RETRY_FIRST;
let retryTimer = null;

function retryLater(e) {
  if (!e || !RETRYABLE.includes(e.code) || retryTimer) return;
  retryTimer = setTimeout(() => {
    retryTimer = null;
    if (state.connected && !state.captured) render();
  }, retryDelay);
  retryDelay = Math.min(retryDelay * 2, RETRY_MOST);
}

// A view that could not be read: says why, and reads again later when that may help.
function failed(main, e) {
  main.replaceChildren(el('p', 'error', '읽지 못했습니다: ' + errorText(e)));
  retryLater(e);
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
  captured: false,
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
  route(true);
}

// After the person went somewhere (a click, Enter, back), the focus goes to the new view's
// heading: it is not lost on the body.
function focusView() {
  const main = $('app');
  const target = main.querySelector('h1, h2') || main;
  target.tabIndex = -1;
  target.focus({preventScroll: false});
}

function route(moveFocus) {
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
  for (const b of document.querySelectorAll('#nav a')) {
    if (b.dataset.view === state.view) b.setAttribute('aria-current', 'page');
    else b.removeAttribute('aria-current');
  }
  say('');
  const shown = render();
  if (moveFocus) shown.then(focusView);
}

// ---- views ----

function render() {
  // Nothing is shown while the daemon is away or the tab is being captured.
  if (!state.connected || state.captured) {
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
  card.setAttribute('aria-label', '세션 ' + String(s.id) + ', 에이전트가 붙인 이름 ' + plain(s.name));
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

// ---- waiting confirmations: cards that hold still ----
//
// A card's buttons work only once the card has stayed where it is for SETTLE_MS: a card that
// just came, or moved, under the pointer is not answered by a click meant for what was there
// (the browser also refuses a change for a second after the page came forward). A card is
// made once per confirmation and kept in place while it waits; new ones go last.
const SETTLE_MS = 1000;
// confirmId -> {card, buttons, left, expiresAt, where, since}
const cards = new Map();
// The one box the cards live in (the now and confirmations views place it).
const confirmBox = el('div', 'confirms');

// The confirmation as the browser's own dialog says it (//pegboard/ui/confirm_dialog.cc
// Sentence).
function confirmSentence(c) {
  const details = c.details || [];
  const value = (label) => {
    const d = details.find((x) => x.label === label);
    return d ? plain(d.value, 1000) : null;
  };
  if (c.class === 'upload') {
    const files = details.filter((d) => d.label === '파일').length;
    const page = value('대상 페이지');
    return '파일 ' + files + '개를 ' + (page ? page + ' 에 ' : '') + '올리려 합니다';
  }
  const origin = value('출처');
  if (origin) return origin + ' 의 저장소를 바꾸려 합니다';
  const host = value('호스트');
  if (host) return host + ' 의 쿠키를 쓰려 합니다';
  return '쿠키나 저장소를 바꾸려 합니다';
}

function confirmCard(c) {
  const card = el('article', 'card confirm');
  card.dataset.confirm = String(c.confirmId);
  card.setAttribute('aria-label', '기다리는 확인, 세션 ' + plain(c.sessionId, 64));
  card.dataset.ready = 'false';
  // First what the daemon knows (the session's ID and profile), as the dialog does; the
  // name an agent chose after, on its own line.
  const head = el('h3', 'card-head');
  const left = el('span', 'left', '');
  head.append(el('span', 'id', '세션 ' + plain(c.sessionId, 64)),
              el('span', 'meta', ' · 프로필 ' + plain(c.profile, 60)), left);
  card.append(head);
  card.append(el('p', 'name', '에이전트가 붙인 이름: «' + plain(c.sessionName) + '»'));
  // The dialog's sentence as it is (it names what is asked; no class word before it).
  card.append(el('p', 'sentence', confirmSentence(c)));
  const lines = el('dl', 'details');
  for (const d of c.details || []) {
    lines.append(el('dt', null, plain(d.label, 40)), el('dd', null, plain(d.value, 1000)));
  }
  card.append(lines);
  const entry = {card, buttons: [], left, expiresAt: c.expiresAt, where: '', since: 0};
  const answer = (a) => () => {
    if (card.dataset.ready !== 'true') return;
    request('confirmations.respond', {confirmId: c.confirmId, answer: a})
        .then(() => say('답했습니다'))
        .catch((e) => say(errorText(e), true));
  };
  const actions = el('div', 'actions');
  entry.buttons.push(button('허용', answer('approve')), button('거부', answer('deny'), 'danger'));
  if (c.offerAllowForSession) entry.buttons.push(button('이 세션에서 계속 허용', answer('allowForSession')));
  for (const b of entry.buttons) {
    b.disabled = true;
    actions.append(b);
  }
  card.append(actions);
  return entry;
}

// Puts the waiting confirmations in the box: cards that still wait stay where they are,
// gone ones go, new ones are added last.
function fillConfirms(pending) {
  const ids = new Set(pending.map((c) => String(c.confirmId)));
  for (const [id, e] of cards) {
    if (!ids.has(id)) {
      e.card.remove();
      cards.delete(id);
    }
  }
  for (const c of pending) {
    const id = String(c.confirmId);
    let e = cards.get(id);
    if (!e) {
      e = confirmCard(c);
      cards.set(id, e);
    }
    if (e.card.parentNode !== confirmBox) confirmBox.append(e.card);
  }
}

// Places `before`, the box, `after` in `main`, leaving the box (and a focused button in it)
// in the document when it is there already.
function placeAroundConfirms(main, before, after) {
  if (confirmBox.parentNode === main) {
    while (confirmBox.previousSibling) confirmBox.previousSibling.remove();
    while (confirmBox.nextSibling) confirmBox.nextSibling.remove();
    confirmBox.before(...before);
    confirmBox.after(...after);
  } else {
    main.replaceChildren(...before, confirmBox, ...after);
  }
}

// Every 100 ms: a card's buttons work once it has been shown at the same place for
// SETTLE_MS; the time left counts down.
function tickConfirms() {
  const now = performance.now();
  for (const e of cards.values()) {
    const r = e.card.getBoundingClientRect();
    const where = e.card.isConnected && document.visibilityState === 'visible' && r.width > 0 ?
        Math.round(r.left + scrollX) + ',' + Math.round(r.top + scrollY) + ',' + Math.round(r.width) :
        '';
    if (where !== e.where) {
      e.where = where;
      e.since = now;
    }
    const ready = where !== '' && now - e.since >= SETTLE_MS;
    e.card.dataset.ready = ready ? 'true' : 'false';
    for (const b of e.buttons) b.disabled = !ready;
    const left = secondsLeft(e.expiresAt);
    const text = left === null ? '' : left > 0 ? ' · ' + left + '초 남음' : ' · 시간 끝';
    if (e.left.textContent !== text) e.left.textContent = text;
  }
}
setInterval(tickConfirms, 100);

async function loadOverview() {
  const o = await request('overview');
  state.overview = o;
  state.classDefaults = o.classDefaults || {};
  const status = o.status || {};
  $('status').textContent = '데몬 연결됨' + (status.version ? ' · ' + plain(status.version, 40) : '');
  const pending = (o.pending || []).length;
  const tab = document.querySelector('#nav a[data-view="confirmations"]');
  if (tab) tab.textContent = '확인' + (pending ? ' (' + pending + ')' : '');
  return o;
}

async function renderNow(main) {
  try {
    const o = await loadOverview();
    if (state.view !== 'now') return;
    const sessions = o.sessions || [];
    const pending = o.pending || [];
    // Confirmations first: a session that comes or goes does not move them.
    fillConfirms(pending);
    const after = [el('h2', null, '열린 세션 ' + sessions.length)];
    for (const s of sessions) after.push(sessionCard(s));
    placeAroundConfirms(main, [el('h2', null, '기다리는 확인 ' + pending.length)], after);
  } catch (e) {
    failed(main, e);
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
    failed(main, e);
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
    const shown = plain(v.url, 2000);
    const url = el('span', 'url', shown);
    li.append(el('span', 'when', clock(v.ts)), el('span', 'tab', plain(label.get(v.targetId) || '탭', 60)),
              el('span', 'by', by[v.by] || v.by), url);
    const copy = button('복사', (e) => {
      e.stopPropagation();
      sendWithPromise('copy', String(v.url))
          .then(() => say('주소를 복사했습니다'))
          .catch((err) => say(errorText(err), true));
    }, 'copy');
    // Only what is shown is copied: an address with hidden characters (or cut) is not.
    if (shown !== String(v.url)) {
      copy.disabled = true;
      copy.title = '보이지 않는 글자가 들어 있거나 너무 길어 복사하지 않습니다';
    }
    li.append(copy);
    // In the Tab order: Enter (or Space) goes to that moment, as a click does.
    li.tabIndex = 0;
    li.addEventListener('click', () => view && view.selectNear(v.ts));
    li.addEventListener('keydown', (e) => {
      if ((e.key === 'Enter' || e.key === ' ') && e.target === li) {
        e.preventDefault();
        if (view) view.selectNear(v.ts);
      }
    });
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
  // Deleting takes two clicks: the first arms the button for 5 s, the second (not part of
  // a double click) deletes.
  let armedAt = 0;
  const del = button('삭제', () => {
    const now = performance.now();
    if (!armedAt || now - armedAt > 5000) {
      armedAt = now;
      del.dataset.armed = 'true';
      del.textContent = '정말 삭제 (한 번 더 누르기)';
      setTimeout(() => {
        if (performance.now() - armedAt >= 5000) {
          armedAt = 0;
          del.dataset.armed = 'false';
          del.textContent = '삭제';
        }
      }, 5000);
      return;
    }
    if (now - armedAt < 600) return;
    armedAt = 0;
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
      onError: (e) => {
        say('녹화를 열 수 없습니다: ' + errorText(e), true);
        retryLater(e);
      },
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
    fillConfirms(o.pending || []);
    const parts = [el('h2', null, '지난 결정')];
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
    if (!(h.decisions || []).length) {
      const row = el('tr', 'empty');
      const cell = el('td', null, '아직 지난 결정이 없습니다');
      cell.colSpan = 6;
      row.append(cell);
      table.append(row);
    }
    parts.push(table);
    placeAroundConfirms(main, [el('h2', null, '기다리는 확인 ' + (o.pending || []).length)], parts);
  } catch (e) {
    failed(main, e);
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
    form.append(el('p', 'muted', '도메인을 더하거나 보존 일수·용량을 줄이면 바로 적용됩니다. ' +
                                   '도메인을 빼면 그 탭이 다음 페이지로 갈 때부터, 녹화 하나 GB는 다음 녹화부터 적용됩니다.'));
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
    failed(main, e);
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
  $('status').textContent = connected ? '데몬 연결됨' : '데몬 연결 없음';
  if (connected) retryDelay = RETRY_FIRST;
}

// While the tab is being captured (tab capture, sharing this tab) the page shows nothing
// but why; the browser refuses its reads meanwhile.
function setCaptured(captured) {
  state.captured = captured;
  document.body.dataset.captured = captured ? 'true' : 'false';
  const b = $('captured');
  b.textContent = captured ?
      '화면 공유 중: 이 탭이 캡처되거나 공유되는 동안 Pegboard 화면은 내용을 보이지 않습니다.' : '';
  b.hidden = !captured;
}

function build() {
  // Links, not buttons: aria-current="page" is said on a link (VoiceOver did not say it on
  // the buttons, 3-3 manual check 5). A plain click stays in this page; a click with a
  // modifier or the middle button opens the view in a new tab as a link does.
  const nav = $('nav');
  for (const [view, word] of VIEWS) {
    const a = el('a', null, word);
    a.href = '/' + (view === 'now' ? '' : view);
    a.dataset.view = view;
    a.addEventListener('click', (e) => {
      if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      e.preventDefault();
      go(view);
    });
    nav.append(a);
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
window.addEventListener('popstate', () => route(true));
addWebUiListener('pegboard-connection', (connected) => {
  setConnected(connected);
  render();
});
addWebUiListener('pegboard-capture', (captured) => {
  setCaptured(!!captured);
  route();
});
addWebUiListener('pegboard-changed', (topics) => {
  document.body.dataset.changed = (topics || []).join(' ');
  // A recording's detail reads itself (2 s while it runs); the others read again.
  if (state.view === 'recordings' && state.recordingId) return;
  if ((topics || []).some((t) => (TOPICS_OF[state.view] || []).includes(t))) render();
});
sendWithPromise('ready').then((s) => {
  setConnected(!!s.connected);
  setCaptured(!!s.captured);
  document.body.dataset.ready = 'true';
  route();
});
