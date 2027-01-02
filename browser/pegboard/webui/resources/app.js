// chrome://pegboard, the built-in Pegboard page (3-3 design 5.6): now (open sessions and
// waiting confirmations), recordings (list, replay, visited pages), confirmations (waiting
// and past decisions), settings and, phase 5a, devices (devices.js) and the remote browsers
// of the account (remote.js; docs/plans/phase5-notes/ui-protocol-5a.md).
//
// Everything shown comes from the daemon and goes in with textContent; nothing is parsed as
// HTML (the page's Trusted Types allow no policy). A visited address is text with a copy
// button, never a link. A change (an answer, close, keep, delete, settings) is sent from a
// click only; the browser checks that a person's input came with it.
import {addWebUiListener, sendWithPromise} from 'chrome://resources/js/cr.js';
import ReplayView from '/replay_view.js';
import {ARMED_MS, GIVABLE, MEMBER_ID, auditLine, change, renderDevices} from '/devices.js';
import {pilot} from '/pilot.js';
import {presenceLine, readRemoteGroups, remoteGroups, renderRemoteSession, RELAY_ID, SESSION_ID} from '/remote.js';

// ---- words ----

const VIEWS = [
  ['now', '세션'],
  ['recordings', '녹화'],
  ['confirmations', '요청'],
  ['settings', '설정'],
  ['devices', '기기'],
];

const CLASS_WORD = {
  navigate: '이동', click: '클릭', fill: '입력', snapshot: '스냅샷', scroll: '스크롤',
  wait: '대기', read: '읽기', get: '가져오기', interact: '조작', eval: '스크립트 실행',
  download: '다운로드', upload: '업로드', state: '쿠키·저장소', clipboard: '클립보드',
};
const VERDICT_WORD = {allow: '허용', ask: '묻기', deny: '거부'};
const OUTCOME_WORD = {
  approved: '허용', approvedForSession: '세션 동안 허용', denied: '거부', timedOut: '시간 초과',
  noResponder: '표시할 곳 없음', cancelled: '취소', stale: '페이지 이동함',
};
const BY_WORD = {
  browser: '브라우저 창', ui: 'Pegboard 화면', api: 'API', session: '자동 허용',
};
const ERROR_WORD = {
  daemon_unavailable: '데몬과 연결되어 있지 않습니다.',
  timeout: '데몬이 응답하지 않았습니다.',
  needs_click: '버튼을 직접 눌러야 합니다.',
  not_found: '찾을 수 없습니다. 이미 종료되었거나 삭제되었습니다.',
  recording_running: '진행 중인 녹화는 삭제할 수 없습니다.',
  conflict: '다른 곳에서 변경했습니다.',
  too_large: '크기가 너무 큽니다.',
  busy: '요청이 너무 많습니다. 잠시 후 다시 시도하세요.',
  bad_params: '사용할 수 없는 값이 있습니다.',
  internal: '데몬에서 오류가 발생했습니다.',
  too_soon: '화면이 방금 변경되었습니다. 잠시 후 다시 누르세요.',
  being_captured: '이 탭을 캡처하는 동안에는 표시하지 않습니다.',
  page_gone: '페이지가 변경되었습니다.',
  // Phase 5a (ui-protocol-5a.md section 2).
  no_account: '이 기기는 Pegboard 계정에 연결되어 있지 않습니다.',
  not_allowed: '권한이 없습니다.',
  denied: '확인 창에서 취소했습니다.',
  no_dialog: 'Pegboard 확인 창을 열지 못했습니다.',
  offline: '릴레이가 꺼져 있습니다.',
  outdated: '이전 버전을 사용하는 기기나 릴레이가 있습니다. 업데이트한 뒤 다시 시도하세요.',
  remote_failed: '원격 기기에서 오류가 발생했습니다.',
  // Task 10b: the live remote screen.
  control_off: '원격 화면 조작이 꺼져 있습니다.',
};
// A device's levels on a relay (the account's log).
const LEVEL_WORD = {
  use: '세션 사용', manage: '관리', 'recording.read': '녹화 보기', 'screen.view': '화면 보기',
  'screen.input': '화면 조작', confirm: '요청에 답하기',
  'credential.provide': '로그인 정보 제공',
};
// The levels that let a device act as a person on the relay's machine: picking one says what
// it gives, and its give button is drawn as a dangerous one.
const LEVEL_DANGER = {
  'screen.input': '이 기기에서 릴레이의 브라우저 화면을 마우스와 키보드로 직접 조작할 수 있습니다.',
  'credential.provide': '이 기기에서 릴레이의 브라우저에 비밀번호와 패스키를 보내 로그인할 수 있습니다.',
};
const SCREEN_WORD = {
  none: '화면 기록 없음', recorded: '화면 있음', capped: '화면 기록 중지(용량 한도)', pruned: '화면 삭제됨',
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

// A name an agent, a remote machine or the account's log chose, as plain() and with the characters
// the page's own lines use around names and IDs (« » ( ) ·) escaped as the dialog does
// (//pegboard/ui/confirm_dialog.cc NameText): a name cannot imitate them.
function nameText(text, max) {
  return plain(text, max).replace(/[«»()·]/g, (c) => '\\u{' + c.codePointAt(0).toString(16) + '}');
}

function clock(ts) {
  const t = Date.parse(ts);
  if (Number.isNaN(t)) return plain(ts || '', 40);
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
  return (ERROR_WORD[code] || '오류가 발생했습니다.') + (code ? ' (' + code + ')' : '');
}

// errorText and the message (a remote one comes escaped and cut by the daemon), as text.
function errorWithMessage(e) {
  return errorText(e) + (e && e.message ? ' ' + plain(e.message, 300) : '');
}

// ---- remote reads take turns ----
//
// A read that goes over a relay may take up to the browser's limit (15 s, 30 s for a model)
// when the relay is slow or does not answer. The browser takes at most 16 requests of a page
// at once (UiBroker kMaxPerPage; more are `busy`), so the remote reads wait their turn here:
// at most REMOTE_PER_RELAY a relay and REMOTE_MOST in all. The rest of the page's share stays
// for this machine's own reads (overview, the confirmations) and the frames, so a slow or
// hostile relay cannot make them busy. Answers (★) never wait here: a person's click is
// taken by the browser at once or not at all.
const REMOTE_READS = new Set([
  'remote.browsers', 'remote.sessions', 'remote.recordings.list', 'remote.recordings.get',
  'account.audit',
]);
const REMOTE_MOST = 6;
const REMOTE_PER_RELAY = 2;
// Beyond this many waiting, a remote read is busy at once (the now view asks again later).
const REMOTE_QUEUE_MOST = 48;
const remoteQueue = [];
const remoteRunning = new Map();  // relay ('' for none) -> how many
let remoteRunningAll = 0;

function remoteTurn() {
  for (let i = 0; i < remoteQueue.length && remoteRunningAll < REMOTE_MOST;) {
    const job = remoteQueue[i];
    if ((remoteRunning.get(job.relay) || 0) >= REMOTE_PER_RELAY) {
      i++;
      continue;
    }
    remoteQueue.splice(i, 1);
    remoteRunningAll++;
    remoteRunning.set(job.relay, (remoteRunning.get(job.relay) || 0) + 1);
    job.send().then(job.ok, job.fail).finally(() => {
      remoteRunningAll--;
      const n = remoteRunning.get(job.relay) - 1;
      if (n > 0) remoteRunning.set(job.relay, n);
      else remoteRunning.delete(job.relay);
      remoteTurn();
    });
  }
}

function remoteRead(relay, send) {
  if (remoteQueue.length >= REMOTE_QUEUE_MOST) {
    return Promise.reject({code: 'busy', message: 'too many remote reads waiting'});
  }
  return new Promise((ok, fail) => {
    remoteQueue.push({relay, send, ok, fail});
    remoteTurn();
  });
}

function request(method, params) {
  const json = JSON.stringify(params || {});
  const send = () => sendWithPromise('request', method, json);
  const sent = REMOTE_READS.has(method) ?
      remoteRead(String((params && params.browser) || ''), send) :
      send();
  return sent.then((v) => {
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
    if (state.connected && !state.captured) render(true);
  }, retryDelay);
  retryDelay = Math.min(retryDelay * 2, RETRY_MOST);
}

// A view that could not be read: says why, and reads again later when that may help.
// `seq` is the routeSeq its render started under: a view left since (the person went
// elsewhere) does not write its error over the one shown now (5a manual check 13).
function failed(main, e, seq) {
  if (seq !== routeSeq) return;
  const text = '불러오지 못했습니다. ' + errorText(e);
  if (pilot) pilot.failed(kit, main, text);
  else main.replaceChildren(el('p', 'error', text));
  retryLater(e);
}

// Whether the view that a render started under `seq` for is still the one to draw: not left, and
// neither captured nor cut off since (both count as a route).
function stillShown(seq) {
  return seq === routeSeq;
}

// ---- state ----

const state = {
  connected: false,
  view: 'now',
  recordingId: null,
  // The browser of the recordings view: 'local' (this machine) or a relay's member id.
  browser: 'local',
  // The remote session view's session.
  sessionId: null,
  // remote.browsers as last read: {noAccount} when this machine is in no account.
  remote: null,
  overview: null,
  classDefaults: {},
  replay: null,
  // The remote session view's live screen (remote_screen.js): {key, root, destroy}.
  live: null,
  refresh: null,
  captured: false,
  // A change notice or a view's timer came while the person was editing (editing()): the
  // view is read again once the edit is over.
  held: false,
};

const $ = (id) => document.getElementById(id);

// What the pilot's shell shows around the views; index.html has the shell itself without it.
const shell = {views: VIEWS, view: 'now', connected: null, captured: false, version: '', waiting: 0,
               soonest: null, notice: null, leaving: false};

function drawShell(change) {
  Object.assign(shell, change);
  pilot.shell({...shell}, go, goToRequest, answerLeaving);
}

function say(text, isError) {
  // The line is outside of #app, and a late error's text may be a remote machine's: nothing of it
  // is shown where a capture sees it.
  if (state.captured) text = '';
  if (pilot) {
    drawShell({notice: text ? {text: String(text), isError: !!isError} : null});
    return;
  }
  const p = $('notice');
  p.textContent = text || '';
  p.dataset.error = isError ? 'true' : 'false';
  p.hidden = !text;
}

// ---- routing ----

const RECORDING_ID = /^r_[a-z2-7]{8}$/;

// The moment of a recording that its address names, `?at=`: its last action (end) or the one of
// that number. Anything else names none.
function momentOf(search) {
  const at = /^\?at=(end|[1-9][0-9]{0,8})$/.exec(search);
  return at && (at[1] === 'end' ? 'end' : Number(at[1]));
}

function parsePath(pathname) {
  const parts = pathname.split('/').filter(Boolean);
  const none = {browser: 'local', recordingId: null, sessionId: null};
  if (parts[0] === 'recordings' && parts.length === 2 && RECORDING_ID.test(parts[1])) {
    return {...none, view: 'recordings', recordingId: parts[1]};
  }
  // A remote browser's recording: /recordings/<relay>/<recording>.
  if (parts[0] === 'recordings' && parts.length === 3 && RELAY_ID.test(parts[1]) &&
      RECORDING_ID.test(parts[2])) {
    return {...none, view: 'recordings', browser: parts[1], recordingId: parts[2]};
  }
  // A remote session (not a left link: "now" is the current one, 3a-9).
  if (parts[0] === 'remote' && parts.length === 3 && RELAY_ID.test(parts[1]) &&
      SESSION_ID.test(parts[2])) {
    return {...none, view: 'remote', browser: parts[1], sessionId: parts[2]};
  }
  if (parts.length === 1 && ['recordings', 'confirmations', 'settings', 'devices'].includes(parts[0])) {
    return {...none, view: parts[0]};
  }
  return {...none, view: 'now'};
}

// ---- leaving settings that were not saved ----
//
// Every way out of the settings (a link, the way to a request, back and forward, the window's
// closing) asks first while a part of them was changed and is not saved nor on its way. What was
// asked for waits in `leaveTo` until the person answers. (The view's own link drops nothing: a part
// that is being edited stays.)
let leaveTo = null;

const unsaved = () => !!pilot && state.view === 'settings' &&
    !!$('app').querySelector('[data-dirty="true"]:not([data-saving])');

function leaving(then) {
  if (!unsaved()) {
    then();
    return;
  }
  leaveTo = then;
  drawShell({leaving: true});
}

function answerLeaving(leaves) {
  const then = leaveTo;
  leaveTo = null;
  drawShell({leaving: false});
  if (leaves && then) then();
}

window.addEventListener('beforeunload', (e) => {
  if (unsaved()) e.preventDefault();
});

// Each entry of the tab's history has its place in it, so that one that was gone to before the
// person said so can be gone back from, without losing those after it.
let step = (history.state && history.state.step) || 0;
// The entry left by the person's answer, not to be asked about again.
let allowed = false;

function visit(path) {
  if (location.pathname + location.search === path) return;
  history.pushState({step: ++step}, '', path);
}

function wentTo(event) {
  const to = event.state && event.state.step;
  const by = typeof to === 'number' ? to - step : null;
  // Back at the view that stays.
  if (by === 0 && leaveTo) return;
  if (!allowed && unsaved()) {
    if (by) history.go(-by);
    else visit(routedPath);
    leaving(() => {
      allowed = true;
      history.go(by || -1);
    });
    return;
  }
  allowed = false;
  step = to || 0;
  route(true);
}

// Goes to `view`; a recording of `browser` (a relay's id for a remote one), at the moment `at` of
// it (momentOf); a remote session with view 'remote'.
function go(view, recordingId, browser, sessionId, at) {
  let path = '/' + (view === 'now' ? '' : view);
  if (view === 'remote') path += '/' + browser + '/' + sessionId;
  else if (recordingId) path += (browser && browser !== 'local' ? '/' + browser : '') + '/' + recordingId;
  if (at) path += '?at=' + at;
  const then = () => {
    visit(path);
    route(true);
  };
  if (view === state.view) then();
  else leaving(then);
}

// Goes to the waiting confirmation `key` (keyOf), or to where it was when it is gone by then.
function goToRequest(key) {
  leaving(() => {
    visit('/confirmations');
    route(() => {
      const card = [...confirmBox.querySelectorAll('[data-confirm]')].find((c) => c.dataset.key === key);
      if (!card) {
        focusView();
        return;
      }
      card.tabIndex = -1;
      card.focus({preventScroll: true});
      card.scrollIntoView({block: 'nearest'});
    });
  });
}

// Goes to the part of the settings that says how an agent is connected.
function goToConnect() {
  visit('/settings');
  route(() => {
    const title = document.querySelector('#connect h3');
    if (!title) {
      focusView();
      return;
    }
    title.tabIndex = -1;
    title.focus({preventScroll: true});
    title.scrollIntoView({block: 'start'});
  });
}

// After the person went somewhere (a click, Enter, back), the focus goes to the new view's
// heading: it is not lost on the body. (`still`: the page stays where it is scrolled.)
function focusView(still) {
  const main = $('app');
  const target = main.querySelector('h1, h2') || main;
  target.tabIndex = -1;
  target.focus({preventScroll: still === true});
}

// The focus that is in `part`, which goes away or is locked for what was pressed in it, goes to
// the view's heading too. One the person moved elsewhere stays there.
function leavePart(part) {
  const a = document.activeElement;
  if (!a || a === document.body || (part && part.contains(a))) focusView(true);
}

// Reads the view again for a button of it that goes away: the focus goes where a link's does.
function again() {
  return render().then(() => focusView());
}

// Counts the routes: a render that failed after the person went elsewhere does not show its
// error (failed). The path last routed: a new one does not leave the last view up while it
// is read (a slow remote read kept it for 30 s, 5a manual check 8).
let routeSeq = 0;
let routedPath = null;

// (`moveFocus`: where the focus goes once the view is drawn; true: to its heading.)
function route(moveFocus) {
  routeSeq++;
  const path = location.pathname + location.search;
  if (path !== routedPath) {
    routedPath = path;
    if (pilot) pilot.loading($('app'));
    else $('app').replaceChildren(el('p', 'muted', '불러오는 중…'));
    steadies.clear();
    settingsAsked = false;
  }
  const r = parsePath(location.pathname);
  state.view = r.view;
  state.recordingId = r.recordingId;
  state.sessionId = r.sessionId;
  if (r.recordingId || r.view === 'remote') state.browser = r.browser;
  if (state.replay) {
    state.replay.destroy();
    state.replay = null;
  }
  // A live remote screen closes with its view (and opens again when it is routed to).
  if (state.live) {
    state.live.destroy();
    state.live = null;
  }
  if (state.refresh) {
    clearInterval(state.refresh);
    state.refresh = null;
  }
  state.held = false;
  // A remote session's view belongs to "now".
  const current = state.view === 'remote' ? 'now' : state.view;
  if (pilot) drawShell({view: current});
  for (const b of document.querySelectorAll('#nav a')) {
    if (b.dataset.view === current) b.setAttribute('aria-current', 'page');
    else b.removeAttribute('aria-current');
  }
  say('');
  const shown = render();
  // (The settings read the overview for themselves.)
  if (state.view !== 'settings') countWaiting();
  if (moveFocus) shown.then(() => (moveFocus === true ? focusView() : moveFocus()));
}

// ---- views ----

// (`unasked`: a notice or a timer has the view read again, not the person.)
function render(unasked) {
  // Nothing is shown while the daemon is away or the tab is being captured.
  if (!state.connected || state.captured) {
    if (state.live) {
      state.live.destroy();
      state.live = null;
    }
    if (state.replay) {
      state.replay.destroy();
      state.replay = null;
    }
    clearInterval(state.refresh);
    state.refresh = null;
    if (pilot) pilot.leave();
    $('app').replaceChildren();
    return Promise.resolve();
  }
  const main = $('app');
  main.dataset.view = state.view;
  if (state.view === 'now') return renderNow(main);
  if (state.view === 'recordings') {
    if (pilot && state.recordingId) {
      pilot.recording(kit, main, state.recordingId, state.browser, momentOf(location.search));
      return Promise.resolve();
    }
    return state.recordingId ? renderRecording(main, state.recordingId, state.browser) :
                               renderRecordings(main);
  }
  if (state.view === 'confirmations') return pilot ? showConfirmations(main) : renderConfirmations(main);
  if (state.view === 'devices') return renderDevices(page, main);
  if (state.view === 'remote') return renderRemoteSession(page, main, state.browser, state.sessionId);
  return renderSettings(main, unasked);
}

// The account's remote browsers (remote.browsers), read again for each view that shows them.
// {noAccount: true} when this machine is in no account: the remote parts are hidden. Another
// error leaves the remote parts empty and says why in `error`.
async function loadRemote() {
  try {
    const r = await request('remote.browsers');
    state.remote = {noAccount: false, me: r.me || null, browsers: r.browsers || []};
  } catch (e) {
    if (e && e.code === 'being_captured') throw e;
    state.remote = {noAccount: !!(e && e.code === 'no_account'), browsers: [], error: e};
  }
  document.body.dataset.account = state.remote.noAccount ? 'none' : 'yes';
  return state.remote;
}

// The page's word for `key` in `words`; a key it does not know as plain text (also one such
// as "constructor" that every object has).
function word(words, key, max) {
  return typeof key === 'string' && Object.hasOwn(words, key) ? words[key] : plain(key, max);
}

// A command class in words.
function classWord(c) {
  return word(CLASS_WORD, c, 30);
}

// The policy that differs from the defaults, in words (a remote session's comes from another
// machine: every name in it is plain text).
function policyLine(s) {
  const p = s.policy || {};
  const parts = [];
  for (const c of p.allow || []) parts.push(classWord(c) + ' 허용');
  for (const c of p.deny || []) parts.push(classWord(c) + ' 거부');
  for (const c of s.allowedForSession || []) parts.push(classWord(c) + ' 세션 동안 허용');
  const domains = Array.isArray(p.allowDomains) ? p.allowDomains : [];
  parts.push(domains.length ? '도메인 ' + domains.map((d) => plain(d, 253)).join(', ') + '만' :
                              '도메인 제한 없음');
  if (p.uploadDir) parts.push('업로드 폴더 설정됨');
  if (p.noExpire) parts.push('만료 없음');
  return '정책: ' + parts.join(' · ');
}

function sessionCard(s) {
  const card = el('article', 'card session');
  card.dataset.session = String(s.id);
  card.setAttribute('aria-label', '세션 ' + String(s.id) + ', 에이전트가 붙인 이름 ' + nameText(s.name));
  // The daemon's ID first; the name an agent gave is a dim second line (it may pose as a
  // header otherwise).
  const head = el('h3', 'card-head');
  head.append(el('span', 'id', String(s.id)),
              el('span', 'meta', ' · ' + plain(s.profile, 40) + ' · 탭 ' + (s.targets || []).length +
                                     ' · 마지막 명령 ' + clock(s.lastActivityAt)));
  card.append(head);
  card.append(el('p', 'name', '에이전트가 붙인 이름: «' + nameText(s.name) + '»'));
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
// made once per confirmation and kept in place while it waits; new ones go last. Remote
// confirmations (overview.remotePending) are cards of the same box, under "원격: <relay>".
const SETTLE_MS = 1000;
// 'l:' or 'r:' and confirmId -> {card, buttons, left, expiresAt, where, since, readyAt (when its
// buttons last came to work; Infinity while they do not)}
const cards = new Map();
// Other parts whose change buttons hold still the same way (phase 5a, 3a-10: the devices
// view's buttons, the settings' saves): card -> {card, buttons, where, since, readyAt}. Emptied when
// the view changes.
const steadies = new Map();

// The buttons of `card` work once it has held still for SETTLE_MS (too_soon until then: a
// click does nothing). Their handlers check `isSteady(card)`.
function steady(card, buttons) {
  let e = steadies.get(card);
  if (!e) {
    e = {card, buttons: [], where: '', since: 0, readyAt: Infinity};
    steadies.set(card, e);
  }
  // New buttons (also in a part that held still: 이름 바꾸기 brings 이름 저장) start their
  // second now, and so do the part's others until the next tick measures them.
  card.dataset.ready = 'false';
  e.where = '';
  e.readyAt = Infinity;
  for (const b of buttons) {
    b.disabled = card.dataset.ready !== 'true';
    e.buttons.push(b);
  }
  return card;
}

function isSteady(card) {
  return card.dataset.ready === 'true';
}

// ---- edits are not wiped ----
//
// The person is editing in the view: a field of it has the focus, or a part of it was changed
// and not saved yet (data-dirty, set by the part). A change notice or a view's timer (the
// devices view's 30 s) then does not read the view again, which would put the saved values
// back over the edit; it is read once the edit is over (tickConfirms), or when the person
// saves or leaves. The now and confirmations views are never held: their cards come at once.
const FIELD_TYPES = ['text', 'number', 'search'];

function editing() {
  const main = $('app');
  const a = document.activeElement;
  if (a && a !== main && main.contains(a) &&
      ((a.tagName === 'INPUT' && FIELD_TYPES.includes(a.type)) || a.tagName === 'SELECT' ||
       a.tagName === 'TEXTAREA') &&
      // (A field that takes effect at once holds no edit.)
      a.dataset.atOnce !== 'true') {
    return true;
  }
  return !!main.querySelector('[data-dirty="true"]');
}

function holdsEdits() {
  return state.view !== 'now' && state.view !== 'confirmations' && editing();
}

// Reads the view again, unless the person is editing in it (then once the edit is over).
function renderUnlessEditing() {
  if (holdsEdits()) {
    state.held = true;
    return;
  }
  render(true);
}

// Marks `part` as changed and not saved when a field in it changes (not one of a part in it that
// is tracked itself).
const tracked = new WeakSet();

function tracksEdits(part) {
  tracked.add(part);
  const dirty = (e) => {
    let of = e.target;
    while (!tracked.has(of)) of = of.parentNode;
    if (of === part) part.dataset.dirty = 'true';
  };
  part.addEventListener('input', dirty);
  part.addEventListener('change', dirty);
  return part;
}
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
    const count = '파일 ' + files + '개를 ';
    return page ? count + page + '에 업로드하려고 합니다' : count + '업로드하려고 합니다';
  }
  const origin = value('출처');
  if (origin) return origin + '의 저장소를 변경하려고 합니다';
  const host = value('호스트');
  if (host) return host + '의 쿠키를 저장하려고 합니다';
  return '쿠키나 저장소를 변경하려고 합니다';
}

// A detail's value as shown. A mark after each '/' of a path keeps its directories in order
// also when some are in a right-to-left script (as the dialog: confirm_dialog.cc PathText).
function detailText(d) {
  const text = plain(d.value, 1000);
  return d.label === '파일' || d.label === '경로' ? text.replaceAll('/', '/\u200e') : text;
}

function confirmCard(c) {
  const remote = c.remote && typeof c.remote === 'object' ? c.remote : null;
  const card = el('article', 'card confirm');
  card.dataset.confirm = String(c.confirmId);
  if (remote) card.dataset.remote = String(remote.relay);
  card.setAttribute('aria-label', (remote ? '원격 ' + nameText(remote.relayName, 61) + ' (' +
                                                 plain(remote.relay, 18) + ')의 ' : '') +
                                      '대기 중인 요청, 세션 ' + plain(c.sessionId, 64));
  card.dataset.ready = 'false';
  // A remote one says first which relay asks, by its name and its member ID (the dialog's
  // "원격: <name> (<relay>)" line): a relay that took another's name still shows its own ID.
  if (remote) {
    const head = el('p', 'remote-head', '원격: ' + nameText(remote.relayName, 61) + ' ');
    head.append(el('span', 'relay-id', '(' + plain(remote.relay, 18) + ')'));
    card.append(head);
  }
  // First what the daemon knows (the session's ID and profile, a remote machine's profile
  // directory for a remote one), as the dialog does; the name an agent chose after, on its
  // own line.
  const head = el('h3', 'card-head');
  const left = el('span', 'left', '');
  head.append(el('span', 'id', '세션 ' + plain(c.sessionId, 64)),
              el('span', 'meta', ' · 프로필 ' + plain(c.profile, 60)), left);
  card.append(head);
  card.append(el('p', 'name', '에이전트가 붙인 이름: «' + nameText(c.sessionName) + '»'));
  // The dialog's sentence as it is (it names what is asked; no class word before it).
  card.append(el('p', 'sentence', confirmSentence(c)));
  const lines = el('dl', 'details');
  for (const d of c.details || []) {
    lines.append(el('dt', null, plain(d.label, 40)), el('dd', null, detailText(d)));
  }
  card.append(lines);
  const entry = {card, buttons: [], left, expiresAt: c.expiresAt, where: '', since: 0,
                 readyAt: Infinity};
  const answer = (a) => () => {
    if (card.dataset.ready !== 'true') return;
    request(remote ? 'remote.confirm.respond' : 'confirmations.respond',
            {confirmId: c.confirmId, answer: a})
        .then(() => say(a === 'deny' ? '거부했습니다' : '허용했습니다'))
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

const keyOf = (c) => (c.remote ? 'r:' : 'l:') + String(c.confirmId);

// Puts the waiting confirmations of the overview `o` in the box: cards that still wait stay where
// they are, gone ones go, new ones are added last. How many there are.
function fillConfirms(o) {
  const all = [...(o.pending || []),
               ...(state.remote && state.remote.noAccount ? [] : o.remotePending || [])];
  if (pilot) {
    // A session of this machine with a tab has a window to look at.
    const inWindow = new Set((o.sessions || []).filter((s) => (s.targets || []).length).map((s) => s.id));
    pilot.confirms(kit, confirmBox,
                   all.map((c) => [keyOf(c), {...c, inWindow: !c.remote && inWindow.has(c.sessionId)}]));
    return all.length;
  }
  const ids = new Set(all.map(keyOf));
  for (const [id, e] of cards) {
    if (!ids.has(id)) {
      e.card.remove();
      cards.delete(id);
    }
  }
  for (const c of all) {
    const id = keyOf(c);
    let e = cards.get(id);
    if (!e) {
      e = confirmCard(c);
      cards.set(id, e);
    }
    if (e.card.parentNode !== confirmBox) confirmBox.append(e.card);
  }
  return all.length;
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

// Where `e`'s part and each of its buttons are on the page ('' when not shown): a button that
// moved inside a part that did not (a line above it came or went) starts its second again.
function placeOf(e) {
  const r = e.card.getBoundingClientRect();
  if (!e.card.isConnected || document.visibilityState !== 'visible' || r.width <= 0) return '';
  const at = (q) => Math.round(q.left + scrollX) + ',' + Math.round(q.top + scrollY) + ',' +
      Math.round(q.width) + ',' + Math.round(q.height);
  let where = at(r);
  for (const b of e.buttons) {
    if (b.isConnected) where += '|' + at(b.getBoundingClientRect());
  }
  return where;
}

// Whether `e`, now at `where`, moved since it was measured last. A page that got shorter scrolls
// what it shows, and may bring a card under a pointer that stands still: that is a move too,
// though not on the page; so is a window that changed its size (a bar that came or went above
// the page). (A scroll of the person's own is none: Tab scrolls to a button.)
function moved(e, where) {
  return where !== e.where || innerWidth !== e.wide || innerHeight !== e.high ||
      (scrollY !== e.scrolled && document.documentElement.scrollHeight !== e.tall);
}

// Every 100 ms: a card's buttons work once it and they have been shown at the same place for
// SETTLE_MS; the time left counts down. A view held back for an edit is read once the edit
// is over.
function tickConfirms() {
  const now = performance.now();
  if (state.held && !holdsEdits()) {
    state.held = false;
    if (state.connected && !state.captured) render(true);
  }
  // A part read again replaced its old one: the old one's entry goes.
  for (const [card, e] of steadies) {
    if (card.isConnected) e.seen = true;
    else if (e.seen) steadies.delete(card);
  }
  for (const e of [...cards.values(), ...steadies.values()]) {
    const where = placeOf(e);
    if (moved(e, where)) {
      e.where = where;
      e.since = now;
    }
    e.scrolled = scrollY;
    e.tall = document.documentElement.scrollHeight;
    e.wide = innerWidth;
    e.high = innerHeight;
    const ready = where !== '' && now - e.since >= SETTLE_MS;
    if (!ready) e.readyAt = Infinity;
    else if (e.readyAt === Infinity) e.readyAt = now;
    e.card.dataset.ready = ready ? 'true' : 'false';
    for (const b of e.buttons) b.disabled = !ready || b.dataset.off === 'true';
    if (!e.left) continue;
    const left = secondsLeft(e.expiresAt);
    const text = left === null ? '' : left > 0 ? ' · ' + left + '초 남음' : ' · 시간 초과';
    if (e.left.textContent !== text) e.left.textContent = text;
  }
}
setInterval(tickConfirms, 100);

// A press counts only when it began after the buttons came to work, and they have worked since:
// a click comes with the release, so a mouse button, a finger or a key held down since before
// would answer what the person has not seen. The same for every button that holds still. A
// click that no pointer and no key made (a screen reader's) has no such beginning.
//
// When each pointer went down last, by its id: another pointer's press meanwhile says nothing of
// this one's. (An event's own time: a busy page hears of it late.)
const pointerDowns = new Map();
// The Enter or Space that is down: when it went down, and whether it has clicked already (a
// held Enter clicks again and again).
let keyDown = null;

function pressBegan(event) {
  if (event.detail > 0) return pointerDowns.get(event.pointerId) ?? -Infinity;
  if (!keyDown) return Infinity;
  return keyDown.used ? -Infinity : keyDown.at;
}

const timeOf = (event) => Math.min(event.timeStamp, performance.now());

window.addEventListener('pointerdown', (e) => {
  pointerDowns.delete(e.pointerId);
  pointerDowns.set(e.pointerId, timeOf(e));
  // (Each touch has an id of its own.)
  if (pointerDowns.size > 32) pointerDowns.delete(pointerDowns.keys().next().value);
}, true);
window.addEventListener('keydown', (e) => {
  if (e.key !== 'Enter' && e.key !== ' ') return;
  // A repeat whose beginning was not seen here (the key went down in another window) began
  // before anything this page shows.
  if (!e.repeat) keyDown = {at: timeOf(e), used: false};
  else if (!keyDown) keyDown = {at: -Infinity, used: true};
  // With Cmd held macOS does not say when the key goes up: it is forgotten soon after, not
  // before its own click.
  const down = keyDown;
  if (e.metaKey) setTimeout(() => keyDown === down && (keyDown = null), 100);
}, true);
window.addEventListener('keyup', (e) => {
  // The click of a Space comes with its keyup, after this.
  if (e.key === 'Enter' || e.key === ' ') setTimeout(() => (keyDown = null));
}, true);
window.addEventListener('blur', () => {
  keyDown = null;
});

// Whether the click `event` answers buttons that have worked since `readyAt`.
function takesPress(event, readyAt) {
  if (readyAt === Infinity || readyAt > pressBegan(event)) return false;
  if (keyDown) keyDown.used = true;
  return true;
}

window.addEventListener('click', (event) => {
  const e = [...cards.values(), ...steadies.values()].find(
      (x) => x.buttons.some((b) => b.contains(event.target)));
  if (!e) return;
  // (Where it is now: it may have moved since the last tick.)
  if (!moved(e, placeOf(e)) && takesPress(event, e.readyAt)) return;
  event.stopImmediatePropagation();
  event.preventDefault();
}, true);

// Which read of the overview the menu's count is from: an older one that comes late does not
// take its place.
let overviewReads = 0;
let overviewShown = 0;

async function loadOverview() {
  const nth = ++overviewReads;
  const o = await request('overview');
  state.overview = o;
  state.classDefaults = o.classDefaults || {};
  const status = o.status || {};
  if (!state.connected || (pilot && state.captured) || nth < overviewShown) return o;
  overviewShown = nth;
  const pending = (o.pending || []).length + (o.remotePending || []).length;
  if (pilot) {
    // The one that ends first (a remote machine may say any time, or none).
    const ends = [...(o.pending || []), ...(o.remotePending || [])]
        .map((c) => ({key: keyOf(c), at: Date.parse(c.expiresAt)}));
    const first = ends.filter((c) => !Number.isNaN(c.at)).sort((a, b) => a.at - b.at)[0];
    drawShell({version: status.version ? plain(status.version, 40) : '', waiting: pending,
               soonest: first || ends[0] || null});
    return o;
  }
  $('status').textContent = '데몬 연결됨' + (status.version ? ' · ' + plain(status.version, 40) : '');
  const tab = document.querySelector('#nav a[data-view="confirmations"]');
  if (tab) tab.textContent = '요청' + (pending ? ' (' + pending + ')' : '');
  return o;
}

// The views that read the overview only for the menu's count of the waiting confirmations: one
// waits a minute at most, whatever the person looks at meanwhile.
function countWaiting() {
  if (['now', 'confirmations'].includes(state.view) || !state.connected || state.captured) return;
  loadOverview().catch(() => {});
}

// The now view's remote part: each relay's sessions this machine made (remote.js), under
// "원격". One element kept across renders, filled after the local part is shown: the remote
// reads (one or more a relay, each up to 15 s) never hold back this machine's cards. One
// read of it at a time; a render meanwhile asks for one more after it.
const remoteSlot = el('div', 'remote-groups');
let remoteReading = false;
let remoteAgain = false;

function fillRemoteSlot() {
  if (remoteReading) {
    remoteAgain = true;
    return;
  }
  remoteReading = true;
  remoteAgain = false;
  (async () => {
    let groups = null;
    let error = '';
    try {
      groups = await readRemoteGroups(page, await loadRemote());
    } catch (e) {
      // (While captured the view shows nothing; it reads again afterwards.)
      if (!(e && e.code === 'being_captured')) {
        error = '원격 브라우저를 불러오지 못했습니다. ' + errorText(e);
        retryLater(e);
      }
    }
    if ((!groups && !error) || state.view !== 'now') return;
    if (pilot) pilot.remoteGroups(kit, remoteSlot, groups || [], error);
    else remoteSlot.replaceChildren(...(error ? [el('p', 'error', error)] : remoteGroups(page, groups)));
  })().finally(() => {
    remoteReading = false;
    if (remoteAgain && state.view === 'now' && state.connected && !state.captured) fillRemoteSlot();
  });
}

// How often the sessions are read again while an agent works and the now view is in sight: no
// notice comes for a command.
const WATCH_MS = 2000;

function showNow(main, o) {
  const had = document.activeElement;
  const inView = main.contains(had);
  const waiting = fillConfirms(o);
  const sessions = o.sessions || [];
  pilot.now(kit, main, confirmBox, remoteSlot, {
    waiting, sessions, first: !!o.storage && !o.storage.totalBytes, connect: o.connect,
  });
  // What had the focus is gone with the last card, or with its session.
  if (inView && !had.isConnected) focusView(true);
  clearInterval(state.refresh);
  state.refresh = sessions.length ? setInterval(() => watchNow(main), WATCH_MS) : null;
}

// Whether the last of these reads is still to be answered: a slow daemon is not asked again meanwhile.
let watching = false;

// Reads this machine's sessions only: the remote ones are asked of other machines.
async function watchNow(main) {
  if (watching || document.visibilityState !== 'visible') return;
  watching = true;
  const seq = routeSeq;
  const reading = loadOverview();
  const nth = overviewReads;
  try {
    const o = await reading;
    // (One asked for since tells more.)
    if (stillShown(seq) && nth === overviewReads) showNow(main, o);
  } catch {
    // The view stays as it is: the daemon's leaving is told by itself.
  } finally {
    watching = false;
  }
}

async function renderNow(main) {
  const seq = routeSeq;
  try {
    const o = await loadOverview();
    if (!stillShown(seq)) return;
    // Confirmations first: a session that comes or goes does not move them. The remote cards
    // come with the overview (the daemon keeps them), so they are here at once as well.
    if (pilot) {
      showNow(main, o);
    } else {
      const sessions = o.sessions || [];
      const waiting = fillConfirms(o);
      const after = [el('h2', null, '열린 세션 ' + sessions.length)];
      for (const s of sessions) after.push(sessionCard(s));
      after.push(remoteSlot);
      placeAroundConfirms(main, [el('h2', null, '대기 중인 요청 ' + waiting)], after);
    }
  } catch (e) {
    failed(main, e, seq);
    return;
  }
  // Then the remote part, which may be slow or fail without touching the rest.
  fillRemoteSlot();
}

let recordingFilter = 'all';
let recordingText = '';

// The browsers whose recordings this machine may read: itself, and each relay where it holds
// recording.read (manage only widens what it shows; ui-protocol-5a.md remote.browsers).
function recordingBrowsers(remote) {
  const list = [['local', '이 기기']];
  for (const b of remote.browsers || []) {
    const levels = b.levels || [];
    if (RELAY_ID.test(String(b.browser)) &&
        levels.includes('recording.read')) {
      list.push([String(b.browser), plain(b.name, 61)]);
    }
  }
  return list;
}

// How many pages of the list are read (the daemon gives 100 recordings at once), and whether the
// last one read left some: a search is done here, so it reads them all.
let recordingPages = 1;
let recordingsLeft = false;

// What the pilot's list picks: a browser, a filter, a text or more of the list.
function pickRecordings(change) {
  if ('text' in change) {
    recordingText = change.text;
    if (!recordingText.trim() || !recordingsLeft) return;
    recordingsLeft = false;
  } else if (change.more) {
    recordingPages++;
  } else {
    recordingPages = 1;
  }
  if ('browser' in change) state.browser = change.browser;
  if ('filter' in change) recordingFilter = change.filter;
  render();
}

// The list of `browser`, newest first: its first `pages`, one after the other. `total` only when
// some are left.
async function readRecordings(browser, filter, pages) {
  const found = new Map();
  let r;
  let cursor;
  do {
    const params = {filter, limit: 100, ...(cursor && {cursor})};
    r = await (browser === 'local' ? request('recordings.list', params) :
                                     request('remote.recordings.list', {browser, ...params}));
    // (The cursor is a place in the list: one that came meanwhile moves the others.)
    for (const x of r.recordings || []) if (!found.has(x.recordingId)) found.set(x.recordingId, x);
    cursor = r.next;
  } while (cursor && --pages > 0);
  return {...r, recordings: [...found.values()], total: cursor ? r.total : undefined};
}

async function renderRecordings(main) {
  const seq = routeSeq;
  const filter = recordingFilter;
  // What the pilot shows, also when the list itself could not be read.
  let shown = null;
  try {
    const remote = await loadRemote();
    const browsers = remote.noAccount ? [['local', '이 기기']] : recordingBrowsers(remote);
    if (!browsers.some(([b]) => b === state.browser)) state.browser = 'local';
    const browser = state.browser;
    const local = browser === 'local';
    shown = {browsers, browser, filter, text: recordingText, recordings: []};
    const all = !!recordingText.trim();
    const pages = recordingPages;
    const r = await readRecordings(browser, recordingFilter, !pilot ? 1 : all ? Infinity : pages);
    if (!stillShown(seq) || state.browser !== browser) return;
    if (pilot) {
      // A later pick reads its own.
      if (filter !== recordingFilter || pages !== recordingPages) return;
      // (A search began meanwhile, and some is left.)
      if (!all && recordingText.trim() && r.total) {
        render();
        return;
      }
      recordingsLeft = !!r.total;
      pilot.recordings(kit, main, {
        ...shown, text: recordingText, recordings: r.recordings, total: r.total,
        totalBytes: r.totalBytes, keptBytes: r.keptBytes,
      }, pickRecordings);
      return;
    }
    // "브라우저": this machine or a remote one (hidden without an account).
    const pick = el('div', 'filters browsers');
    pick.setAttribute('role', 'group');
    pick.setAttribute('aria-label', '브라우저');
    pick.append(el('span', 'muted', '브라우저 '));
    for (const [b, word] of browsers) {
      const x = button(word, () => {
        state.browser = b;
        render();
      });
      x.dataset.browser = b;
      x.setAttribute('aria-pressed', b === browser ? 'true' : 'false');
      pick.append(x);
    }
    pick.hidden = browsers.length < 2;
    const filters = el('div', 'filters');
    for (const [f, word] of [['all', '전체'], ['failed', '실패'], ['kept', '보관']]) {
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
    search.placeholder = '세션 이름 또는 ID 검색';
    search.value = recordingText;
    search.setAttribute('aria-label', '세션 이름 또는 ID 검색');
    const list = el('ul', 'recordings');
    const fill = () => {
      const q = recordingText.trim().toLowerCase();
      list.replaceChildren();
      for (const rec of r.recordings || []) {
        const hay = (String(rec.sessionName) + ' ' + rec.sessionId + ' ' + rec.recordingId).toLowerCase();
        if (q && !hay.includes(q)) continue;
        const li = el('li', 'recording');
        li.dataset.recording = String(rec.recordingId);
        li.dataset.browser = browser;
        li.tabIndex = 0;
        const id = String(rec.recordingId);
        const open = () => {
          if (RECORDING_ID.test(id)) go('recordings', id, browser);
        };
        li.addEventListener('click', open);
        li.addEventListener('keydown', (e) => {
          if (e.key === 'Enter') open();
        });
        li.append(
            el('span', 'when', clock(rec.startedAt)),
            el('span', 'id', plain(rec.sessionId, 64)),
            el('span', 'name', '«' + nameText(rec.sessionName, 40) + '»'),
            el('span', 'counts',
               '명령 ' + plain(rec.commands, 12) + ' · 실패 ' + plain(rec.failed, 12) + ' · 거부 ' +
                   plain(rec.denied, 12) + ' · 사람 개입 ' + plain(rec.human, 12)),
            el('span', 'screen',
               (rec.running ? '진행 중 · ' : '') + word(SCREEN_WORD, rec.screen, 20)),
            el('span', 'size', bytes(rec.totalBytes)),
            el('span', 'keep', rec.keep ? '보관' : ''));
        list.append(li);
      }
      if (!list.firstChild) list.append(el('li', 'empty', '녹화가 없습니다'));
    };
    search.addEventListener('input', () => {
      recordingText = search.value;
      fill();
    });
    fill();
    const where = local ? '' : ' (원격 ' + browsers.find(([b]) => b === browser)[1] + ', 원격에 남음)';
    main.replaceChildren(el('h2', null, '녹화'), pick, filters, search, list,
                         el('p', 'muted', '저장 공간 ' + bytes(r.totalBytes) + ' (보관 ' + bytes(r.keptBytes) + ')' + where));
  } catch (e) {
    if (pilot && shown && !(e && e.code === 'being_captured')) {
      // The other browsers can still be picked.
      if (seq !== routeSeq || shown.browser !== state.browser || filter !== recordingFilter) return;
      shown.error = '불러오지 못했습니다. ' + errorText(e);
      pilot.recordings(kit, main, shown, pickRecordings);
      retryLater(e);
      return;
    }
    failed(main, e, seq);
  }
}

function visitsList(model, view) {
  const box = el('section', 'visits');
  box.append(el('h3', null, '방문한 페이지'));
  const label = new Map((model.tabInfo || []).map((t) => [t.targetId, t.label]));
  const by = {command: '명령', human: '사람 개입', other: '기타'};
  const list = el('ol');
  for (const v of model.visits || []) {
    const li = el('li', 'visit');
    li.dataset.by = String(v.by);
    // The address is text: never a link (it would open with the person's cookies).
    const shown = plain(v.url, 2000);
    const url = el('span', 'url', shown);
    li.append(el('span', 'when', clock(v.ts)), el('span', 'tab', plain(label.get(v.targetId) || '탭', 60)),
              el('span', 'by', word(by, v.by, 20)), url);
    const copy = button('복사', (e) => {
      e.stopPropagation();
      sendWithPromise('copy', String(v.url))
          .then(() => say('주소를 복사했습니다'))
          .catch((err) => say(errorText(err), true));
    }, 'copy');
    // Only what is shown is copied: an address with hidden characters (or cut) is not.
    if (shown !== String(v.url)) {
      copy.disabled = true;
      copy.title = '보이지 않는 문자가 있거나 너무 길어 복사할 수 없습니다';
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

// One recording's replay; of a remote browser when `browser` is a relay's id (read only: no
// keep or delete, frames by frame/<relay>/<recording>/<name>, kept in the daemon's memory).
async function renderRecording(main, id, browser) {
  const seq = routeSeq;
  // Drawn again (a read that failed): what drew it before ends.
  if (state.replay) state.replay.destroy();
  state.replay = null;
  clearInterval(state.refresh);
  const local = !browser || browser === 'local';
  const head = el('div', 'detail-head');
  const back = button('← 녹화', () => go('recordings'));
  const keep = button('보관', () => {
    const on = keep.dataset.keep !== 'true';
    request('recordings.keep', {recordingId: id, keep: on})
        .then(() => {
          keep.dataset.keep = on ? 'true' : 'false';
          keep.textContent = on ? '보관 해제' : '보관';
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
      del.textContent = '한 번 더 눌러 삭제';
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
  head.append(back);
  if (local) head.append(keep, del);
  else head.append(el('span', 'muted', '원격 녹화 (' + plain(browser, 18) + ') · 이 기기에는 저장하지 않습니다'));
  const getModel = () => local ? request('recordings.get', {recordingId: id}) :
                                 request('remote.recordings.get', {browser, recordingId: id});
  const root = el('div', 'replay-root');
  main.replaceChildren(head, root);
  let lastShape = '';
  const start = () => {
    let model = null;
    const view = ReplayView({
      root,
      loadModel: () => getModel().then((m) => (model = m)),
      frameUrl: (name) => '/frame/' + (local ? '' : browser + '/') + id + '/' + name,
      onModel: (m) => {
        if (!root.isConnected) return;
        const manifest = m.manifest || {};
        keep.dataset.keep = manifest.keep ? 'true' : 'false';
        keep.textContent = manifest.keep ? '보관 해제' : '보관';
        lastShape = (m.actions || []).length + '/' + (manifest.endedAt || '');
        root.dataset.running = manifest.endedAt ? 'false' : 'true';
        const old = main.querySelector('section.visits');
        if (old) old.remove();
        main.append(visitsList(model || m, view));
      },
      onError: (e) => {
        if (!stillShown(seq) || !root.isConnected) return;
        say('녹화를 열지 못했습니다. ' + errorText(e), true);
        retryLater(e);
      },
    });
    return view;
  };
  state.replay = start();
  // A running recording is read again every 2 s while the page is shown.
  state.refresh = setInterval(() => {
    if (document.visibilityState !== 'visible' || root.dataset.running !== 'true') return;
    getModel().then((m) => {
      const shape = (m.actions || []).length + '/' + ((m.manifest || {}).endedAt || '');
      if (shape === lastShape || !stillShown(seq) || !root.isConnected) return;
      if (state.replay) state.replay.destroy();
      state.replay = start();
    }).catch(() => {});
  }, 2000);
}

// The confirmations view with the pilot: the waiting cards first, then the history. A read that
// a later one overtook draws nothing.
let confirmationsRead = 0;

async function showConfirmations(main) {
  const seq = routeSeq;
  const read = ++confirmationsRead;
  let waiting;
  try {
    const o = await loadOverview();
    if (!stillShown(seq) || read !== confirmationsRead) return;
    waiting = fillConfirms(o);
    pilot.confirmations(kit, main, confirmBox, {waiting});
  } catch (e) {
    failed(main, e, seq);
    return;
  }
  const history = {};
  try {
    history.decisions = (await request('confirmations.history')).decisions || [];
  } catch (e) {
    if (e && e.code === 'being_captured') return;
    history.error = '지난 요청을 불러오지 못했습니다. ' + errorText(e);
    retryLater(e);
  }
  if (stillShown(seq) && read === confirmationsRead) {
    pilot.confirmations(kit, main, confirmBox, {waiting, history});
  }
}

async function renderConfirmations(main) {
  const seq = routeSeq;
  let table;
  try {
    // The waiting cards first (the overview has the remote ones too), then the history: a
    // slow history does not hold the cards back.
    const o = await loadOverview();
    if (!stillShown(seq)) return;
    const waiting = fillConfirms(o);
    table = el('table', 'history');
    const head = el('tr');
    for (const t of ['시간', '세션', '명령', '결과', '답한 곳', '']) head.append(el('th', null, t));
    table.append(head);
    placeAroundConfirms(main, [el('h2', null, '대기 중인 요청 ' + waiting)],
                        [el('h2', null, '지난 요청'), table]);
  } catch (e) {
    failed(main, e, seq);
    return;
  }
  const line = (text) => {
    const row = el('tr', 'empty');
    const cell = el('td', null, text);
    cell.colSpan = 6;
    row.append(cell);
    return row;
  };
  let h;
  try {
    h = await request('confirmations.history');
  } catch (e) {
    if (table.isConnected && !(e && e.code === 'being_captured')) {
      table.append(line('지난 요청을 불러오지 못했습니다. ' + errorText(e)));
      retryLater(e);
    }
    return;
  }
  if (!table.isConnected) return;
  for (const d of h.decisions || []) {
    const row = el('tr');
    row.dataset.recording = String(d.recordingId);
    row.append(el('td', null, clock(d.ts)),
               el('td', null, plain(d.sessionId, 64) + ' «' + nameText(d.sessionName, 30) + '»'),
               el('td', null, plain(d.command, 30)),
               el('td', null, OUTCOME_WORD[d.outcome] || plain(d.outcome, 30)),
               el('td', null, d.by ? BY_WORD[d.by] || plain(d.by, 20) : '-'));
    const cell = el('td');
    cell.append(button('녹화 보기', () => go('recordings', d.recordingId)));
    row.append(cell);
    table.append(row);
  }
  if (!(h.decisions || []).length) table.append(line('지난 요청이 없습니다'));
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

// Checkboxes for the names `all` (words from `words`), `chosen` ticked; `value()` the
// ticked names in `all`'s order.
function checks(label, all, words, chosen) {
  const box = el('fieldset', 'checks');
  box.append(el('legend', null, label));
  const inputs = [];
  for (const name of all) {
    const wrap = el('label', 'check');
    const input = el('input');
    input.type = 'checkbox';
    input.checked = (chosen || []).includes(name);
    input.dataset.name = name;
    inputs.push(input);
    wrap.append(input, el('span', null, words[name] || name));
    box.append(wrap);
  }
  return {node: box, value: () => inputs.filter((i) => i.checked).map((i) => i.dataset.name)};
}

function flag(label, on) {
  const wrap = el('label', 'check');
  const input = el('input');
  input.type = 'checkbox';
  input.checked = !!on;
  wrap.append(input, el('span', null, label));
  return {node: wrap, value: () => input.checked};
}

// A list of domains with 빼기 and an add field (`what` names it for a screen reader).
function domainList(initial, what, addWord) {
  const domains = [...(initial || [])];
  const list = el('ul', 'domains');
  const fill = () => {
    list.replaceChildren();
    domains.forEach((d, i) => {
      const li = el('li');
      li.dataset.domain = d;
      li.append(el('span', null, plain(d, 253)), button('제거', () => {
        domains.splice(i, 1);
        list.dataset.dirty = 'true';
        fill();
      }));
      list.append(li);
    });
  };
  fill();
  const add = el('input');
  add.type = 'text';
  add.placeholder = 'bank.example';
  add.setAttribute('aria-label', what);
  const addButton = button(addWord, () => {
    const d = add.value.trim().toLowerCase();
    if (d && !domains.includes(d)) {
      domains.push(d);
      list.dataset.dirty = 'true';
    }
    add.value = '';
    fill();
  });
  return {nodes: [list, add, addButton], value: () => domains};
}

const ALL_CLASSES = Object.keys(CLASS_WORD);
const CONFIRM_CLASSES = ['upload', 'state'];
const EXTRAS = ['network', 'console'];
const EXTRA_WORD = {network: '네트워크', console: '콘솔'};
const POLICY_FLAGS = [
  ['forceNoLocalhost', 'localhost 차단'],
  ['forbidPrivateNetwork', '사설망 차단'],
  ['forbidClipboard', '클립보드 차단'],
  ['requireAllowDomain', '허용 도메인이 없는 세션 차단'],
];

// The policy fields both scopes share (deny, neverSkipConfirm and the four switches).
function policyFields(p, prefix) {
  const deny = checks(prefix + '항상 거부할 명령', ALL_CLASSES, CLASS_WORD, p.deny);
  const never = checks(prefix + '--allow를 지정해도 물어볼 명령', CONFIRM_CLASSES, CLASS_WORD,
                       p.neverSkipConfirm);
  const flags = POLICY_FLAGS.map(([key, word]) => [key, flag(word, p[key])]);
  return {
    nodes: [deny.node, never.node, ...flags.map(([, f]) => f.node)],
    value: () => {
      const v = {deny: deny.value(), neverSkipConfirm: never.value()};
      for (const [key, f] of flags) v[key] = f.value();
      return v;
    },
  };
}

function saveError(e, what, splits) {
  if (e && e.code === 'conflict') {
    say('저장하지 못했습니다. 다른 곳에서 ' + what + ' 변경했습니다. 새 값을 확인하고 다시 저장하세요.', true);
    settingsAgain();
  } else if (e && e.code === 'denied') {
    say('확인 창에서 취소해 변경하지 않았습니다');
  } else if (splits && e && e.code === 'bad_params') {
    // The synced settings' dialog shows every change uncut: too many lines or too long a
    // value is refused before it (ui-protocol-5a.md settings.sync.set).
    say('저장하지 못했습니다. ' + errorWithMessage(e) +
        ' 변경한 내용이 너무 많거나 깁니다. 여러 번 나눠 저장하세요.', true);
  } else {
    say('저장하지 못했습니다. ' + errorWithMessage(e), true);
  }
}

// ---- the settings view keeps what is being edited ----
//
// What each part shows, as it was read last, and the version its save names: {device, local,
// all} -> {text, version}. A part that is being edited stays when another one is saved (its
// save would send the old values otherwise, with nothing said), unless what it shows changed
// elsewhere: then it is drawn anew and says so.
let settingsRead = null;
// The same parts' elements, without the pilot.
let settingsParts = {};
// Counts the reads of the view: only the last one draws. Whether the person asked for one that
// was not drawn yet (a link, a save): the one that overtook it draws in its place.
let settingsReads = 0;
let settingsAsked = false;
// Names what a part shows: the same while nothing of it changed elsewhere.
let settingsTokens = 0;
// The parts whose save is on its way.
const saving = new Set();

function readOfSettings(s, lp, remote, sync) {
  const got = (sync && sync.got) || {};
  const read = {
    device: {text: JSON.stringify([s.recording, s.fileMatches]), version: s.version},
    local: {text: JSON.stringify(lp && lp.policy), version: lp && lp.version, lp, unread: !lp},
    all: {
      unread: !!((sync && sync.error) || (!remote.noAccount && remote.error)),
      remote,
      sync,
      text: JSON.stringify([got.settings, sync && sync.error && sync.error.code,
                            (remote.browsers || []).map((b) => [b.browser, b.name])]),
      version: got.version == null ? null : got.version,
    },
  };
  for (const [part, now] of Object.entries(read)) {
    const old = settingsRead && settingsRead[part];
    now.token = old && sameRead(old, now) ? old.token : ++settingsTokens;
  }
  return read;
}

// Whether nothing of a part changed elsewhere between two reads of it: its values are the same,
// or its version is (the last save's own, whose values were not read yet).
function sameRead(old, now) {
  return now.text === old.text || (now.version != null && now.version === old.version);
}

// The view was read again over an edit: what is shown stays. A part whose values are still the
// same takes the version that was read; one whose values are not keeps its old version, so that
// its save is a conflict, and the person is told now.
function keepEdits(read) {
  state.held = true;
  let changed = false;
  for (const [part, now] of Object.entries(read)) {
    if (now.unread) continue;
    if (now.token === settingsRead[part].token) settingsRead[part].version = now.version;
    else changed = true;
  }
  if (changed) {
    say('다른 곳에서 설정을 변경했습니다. 수정하던 내용은 그대로 있습니다. 저장하면 새 값을 불러옵니다.', true);
  }
}

// Whether `part` holds an edit of its own.
function edited(part) {
  if (!part || !part.isConnected) return false;
  const own = (e) => {
    while (!tracked.has(e)) e = e.parentNode;
    return e === part;
  };
  return part.dataset.dirty === 'true' || [...part.querySelectorAll('[data-dirty="true"]')].some(own);
}

// Whether the page has an edit of its own in the part `selector` (without the pilot or with it).
function editedIn(selector) {
  return !!$('app').querySelector(`${selector}[data-dirty="true"], ${selector} [data-dirty="true"]`);
}

// `part` cannot be changed from its save until it is drawn again, or the save failed (the synced
// settings' waits for the dialog): what was typed meanwhile would be neither sent nor shown. Not
// the parts in it.
function hold(part, on) {
  for (const e of part.children) if (!tracked.has(e)) e.inert = on;
}

// `part` is sent to be saved: it holds until `answered`.
function sending(part) {
  saving.add(part);
  hold(part, true);
}

// The save of `part` was answered. Whether it is still the one shown: a part drawn since (the
// person left and came back) was read without this save, and must not get its version.
function answered(part) {
  saving.delete(part);
  return part.isConnected;
}

// Draws the settings again after a save, unless the person went to another view.
function settingsAgain() {
  return state.view === 'settings' ? render() : Promise.resolve();
}

// A save of this machine's config.toml, which `sent` was the version of, gave it the version of
// `result`: every part that was read from the same file is at that version now. What `name`, the
// part that was saved, showed before is no value to compare with any more: another place may have
// put just that back.
function savedFile(name, sent, result) {
  settingsRead[name].text = null;
  if (!result || !result.version) return;
  for (const part of [settingsRead.device, settingsRead.local]) {
    if (part.version === sent) part.version = result.version;
  }
}

// The same for the synced settings.
function savedAll(result) {
  settingsRead.all.text = null;
  if (result && result.version != null) settingsRead.all.version = result.version;
}

// What was edited in `part` is saved, or is no longer what the daemon has.
function settle(part) {
  delete part.dataset.dirty;
  for (const e of part.querySelectorAll('ul.domains')) delete e.dataset.dirty;
}

// The part to show for `name`: the one there while its edit still stands on what was read.
function partOf(name, read, make) {
  const old = settingsParts[name];
  const same = !!settingsRead && settingsRead[name].token === read[name].token;
  // Its save is on its way: it stays as it was sent, on what it was made of.
  if (old && old.isConnected && saving.has(old)) {
    if (!same) read[name] = settingsRead[name];
    return old;
  }
  const holds = edited(old);
  if (holds && same) return old;
  const part = make();
  if (holds) {
    part.firstChild.after(el('p', 'error',
        '다른 곳에서 변경해 새 값을 표시합니다. 수정하던 내용은 저장하지 않았습니다.'));
  }
  return part;
}

// "이 기기": config.toml's [policy] (policy.local.*, S17). Saved at once, no dialog.
function localPolicySection(lp) {
  const box = el('section', 'local-policy');
  box.append(el('h3', null, '이 기기의 정책'));
  if (!lp || !lp.policy) {
    box.append(el('p', 'muted', '이 기기의 정책을 불러오지 못했습니다'));
    return box;
  }
  const p = lp.policy;
  const fields = policyFields(p, '');
  const extras = checks('녹화에서 제외할 항목', EXTRAS, EXTRA_WORD, p.forbidRecordExtras);
  const save = button('정책 저장', () => {
    if (!isSteady(box)) return;
    const sent = settingsRead.local.version;
    sending(box);
    request('policy.local.set', {
      policy: {...fields.value(), forbidRecordExtras: extras.value()},
      expectedVersion: sent,
    }).then((r) => {
      if (answered(box)) savedFile('local', sent, r);
      settle(box);
      say('저장했습니다');
      settingsAgain();
    }).catch((e) => {
      answered(box);
      hold(box, false);
      if (e && e.code === 'conflict') settle(box);
      saveError(e, '정책을');
    });
  });
  save.id = 'save-local-policy';
  box.append(...fields.nodes, extras.node, save,
             el('p', 'muted', '제한을 강화하면 열린 세션에 바로 적용되고, 완화하면 열린 세션이 모두 닫힌 뒤 적용됩니다.'));
  steady(box, [save]);
  return tracksEdits(box);
}

// "모든 기기": the account's synced settings (settings.sync.*), signed after the native
// dialog; hidden without an account.
function syncSection(remote, sync) {
  const box = el('section', 'sync');
  box.dataset.scope = 'all';
  box.append(el('h2', null, '모든 기기'),
             el('p', 'muted', '계정의 모든 기기와 릴레이에 적용됩니다. 각 기기에서 정한 제한은 풀리지 않습니다. ' +
                                   '저장하면 Pegboard 확인 창이 열립니다.'));
  if (sync.error) {
    box.append(el('p', 'error', '모든 기기 설정을 불러오지 못했습니다. ' + errorWithMessage(sync.error)));
    return tracksEdits(box);
  }
  const got = sync.got;
  const current = got.settings || {};
  const version = got.version == null ? null : got.version;
  box.append(el('p', 'muted', version == null ? '저장된 설정이 없습니다' : '현재 버전 ' + version));
  if (got.behind) {
    box.append(el('p', 'error',
                  '이 기기에서 새 설정(버전 ' + plain(got.behind.version, 20) + ')을 받지 못했습니다. ' +
                      clock(got.behind.since) + '부터 이전 설정을 사용하고 있습니다.'));
  }
  const p = current.policy || {};
  const rec = current.recording || {};
  const fields = policyFields(p, '모든 기기: ');
  const [daysField, days] = numberField('보존 기간(일, 비우면 제한 없음)', rec.maxAgeDays == null ? '' : rec.maxAgeDays, '1');
  const domains = domainList(rec.screenOffDomains, '모든 기기: 추가할 도메인', '도메인 추가');
  const extras = checks('모든 기기: 녹화에서 제외할 항목', EXTRAS, EXTRA_WORD, rec.forbidRecordExtras);
  // Each relay: the relays of the account and any the settings name.
  const relays = current.relays || {};
  const ids = [...new Set([...(remote.browsers || []).map((b) => String(b.browser)), ...Object.keys(relays)])]
                  .filter((id) => RELAY_ID.test(id));
  const nameOf = (id) => {
    const b = (remote.browsers || []).find((x) => String(x.browser) === id);
    return b ? plain(b.name, 61) : id;
  };
  const relayFields = ids.map((id) => {
    const r = relays[id] || {};
    const part = el('fieldset', 'relay');
    part.dataset.relay = id;
    part.append(el('legend', null, '릴레이 ' + nameOf(id)));
    const profiles = el('input');
    profiles.type = 'text';
    profiles.value = Array.isArray(r.profiles) ? r.profiles.join(', ') : '';
    profiles.setAttribute('aria-label', nameOf(id) + ': 사용할 수 있는 pegboard 프로필(쉼표로 구분, 비우면 제한 없음)');
    const pw = el('label', 'field');
    pw.append(el('span', null, 'pegboard 프로필'), profiles);
    const [maxField, max] = numberField('최대 세션 수(비우면 제한 없음)', r.maxSessions == null ? '' : r.maxSessions, '1');
    const deny = checks(nameOf(id) + ': 거부할 명령', ALL_CLASSES, CLASS_WORD, r.deny);
    part.append(pw, maxField, deny.node);
    return {
      id,
      node: part,
      value: () => {
        const list = profiles.value.split(',').map((x) => x.trim()).filter(Boolean);
        return {
          profiles: list.length ? list : null,
          deny: deny.value(),
          maxSessions: max.value === '' ? null : Number(max.value),
        };
      },
    };
  });
  const save = button('모든 기기에 저장', () => {
    if (!isSteady(box)) return;
    const out = {};
    for (const r of relayFields) out[r.id] = r.value();
    say('Pegboard 확인 창에서 승인하세요');
    sending(box);
    request('settings.sync.set', {
      settings: {
        policy: fields.value(),
        recording: {
          maxAgeDays: days.value === '' ? null : Number(days.value),
          screenOffDomains: domains.value(),
          forbidRecordExtras: extras.value(),
        },
        relays: out,
      },
      basedOn: settingsRead.all.version,
    }).then((r) => {
      if (answered(box)) savedAll(r);
      settle(box);
      say('저장했습니다');
      settingsAgain();
    }).catch((e) => {
      answered(box);
      hold(box, false);
      if (e && e.code === 'conflict') settle(box);
      saveError(e, '모든 기기 설정을', true);
    });
  });
  save.id = 'save-sync';
  box.append(el('h3', null, '정책'), ...fields.nodes, el('h3', null, '녹화'), daysField,
             el('h3', null, '화면을 기록하지 않는 도메인'), ...domains.nodes, extras.node);
  if (relayFields.length) box.append(el('h3', null, '릴레이'), ...relayFields.map((r) => r.node));
  box.append(save);
  // The save holds still a second after it shows (3a-10).
  steady(box, [save]);
  return tracksEdits(box);
}

// The synced settings: {got}, or {error} when they could not be read.
async function readSync() {
  try {
    return {got: await request('settings.sync.get')};
  } catch (e) {
    if (e && e.code === 'being_captured') throw e;
    return {error: e};
  }
}

// "이 기기": this machine's config.toml (3-3 recording settings; its [policy] is a part of its own
// in it).
function recordingSection(s) {
  const rec = s.recording || {};
  const form = tracksEdits(el('section', 'settings'));
  form.dataset.scope = 'device';
  form.append(el('h2', null, '이 기기'), el('h3', null, '녹화'));
  const [daysField, days] = numberField('보존 기간(일)', rec.maxAgeDays, '1');
  const [totalField, total] = numberField('전체 용량 한도(GB)', rec.maxTotalGb, '0.1');
  const [eachField, each] = numberField('녹화당 용량 한도(GB)', rec.maxPerRecordingGb, '0.1');
  form.append(daysField, totalField, eachField);
  form.append(el('h3', null, '화면을 기록하지 않는 도메인'));
  const domains = domainList(rec.screenOffDomains, '추가할 도메인', '추가');
  form.append(...domains.nodes);
  form.append(el('p', 'muted', '도메인을 추가하거나 보존 기간, 전체 용량 한도를 줄이면 바로 적용됩니다. ' +
                                 '도메인을 제거하면 탭이 다음 페이지로 이동할 때부터, 녹화당 용량 한도는 다음 녹화부터 적용됩니다.'));
  if (s.fileMatches === false) {
    form.append(el('p', 'muted', 'config.toml의 값이 현재 적용된 값과 다릅니다. 저장하면 아래 값이 적용됩니다.'));
  }
  const save = button('저장', () => {
    const sent = settingsRead.device.version;
    sending(form);
    request('settings.set', {
      recording: {
        maxAgeDays: Number(days.value),
        maxTotalGb: Number(total.value),
        maxPerRecordingGb: Number(each.value),
        screenOffDomains: domains.value(),
      },
      expectedVersion: sent,
    }).then((r) => {
      if (answered(form)) savedFile('device', sent, r);
      settle(form);
      say('저장했습니다');
      settingsAgain();
    }).catch((e) => {
      answered(form);
      hold(form, false);
      if (e && e.code === 'conflict') {
        settle(form);
        say('저장하지 못했습니다. 다른 곳에서 설정을 변경했습니다. 새 값을 확인하고 다시 저장하세요.', true);
        settingsAgain();
      } else {
        say('저장하지 못했습니다. ' + errorText(e) + (e && e.message ? ' ' + plain(e.message, 200) : ''), true);
      }
    });
  });
  save.id = 'save';
  form.append(save);
  return form;
}

async function renderSettings(main, unasked) {
  const seq = routeSeq;
  const nth = ++settingsReads;
  settingsAsked ||= !unasked;
  try {
    let [s, o, lp, remote] = await Promise.all([
      request('settings.get'), loadOverview(),
      request('policy.local.get').catch((e) => {
        if (e && e.code === 'being_captured') throw e;
        return null;
      }),
      loadRemote(),
    ]);
    if (!stillShown(seq) || nth !== settingsReads) return;
    let sync = remote.noAccount ? null : await readSync();
    if (!stillShown(seq) || nth !== settingsReads) return;
    // A part that is being edited and could not be read this time stays as it was read before,
    // and is read again.
    const unread = (sync && sync.error) || (remote.noAccount ? null : remote.error);
    if (unread && settingsRead && settingsRead.all.sync && editedIn('section.sync')) {
      ({remote, sync} = settingsRead.all);
      retryLater(unread);
    }
    if (!lp && settingsRead && settingsRead.local.lp && editedIn('section.local-policy')) {
      lp = {...settingsRead.local.lp, version: settingsRead.local.version};
      retryLater({code: 'timeout'});
    }
    const read = readOfSettings(s, lp, remote, sync);
    if (settingsRead && sync === settingsRead.all.sync) read.all.version = settingsRead.all.version;
    // An edit that began while this was read is not wiped either.
    if (!settingsAsked && settingsRead && holdsEdits()) {
      keepEdits(read);
      return;
    }
    settingsAsked = false;
    if (remote.noAccount && editedIn('section.sync')) {
      say('이 기기가 계정에서 제거되었습니다. 모든 기기 설정에서 수정하던 내용은 저장하지 않았습니다.', true);
    }
    if (pilot) {
      // (As partOf: a part whose save is on its way stays on what it was made of.)
      for (const e of main.querySelectorAll('[data-part][data-saving]')) {
        const part = e.dataset.part;
        if (settingsRead && read[part].token !== settingsRead[part].token) read[part] = settingsRead[part];
      }
      settingsRead = read;
      const shown = Object.fromEntries(Object.entries(read).map(([part, {token}]) => [part, token]));
      pilot.settings(kit, main, {s, o, lp, remote, sync, shown});
      return;
    }
    const form = partOf('device', read, () => recordingSection(s));
    const local = partOf('local', read, () => localPolicySection(lp));
    if (local.parentNode !== form) {
      const old = form.querySelector('section.local-policy');
      if (old) old.replaceWith(local);
      else form.append(local);
    }

    const storage = el('section', 'storage');
    const st = o.storage || {};
    storage.append(el('h3', null, '저장 공간'),
                   el('p', null, '전체 ' + bytes(st.totalBytes) + ' · 보관 ' + bytes(st.keptBytes)),
                   el('p', 'muted', '바로 정리하려면 터미널에서 pegboard recording prune을 실행하세요.'));

    const policy = el('section', 'policy');
    policy.append(el('h3', null, '기본 정책'));
    const table = el('table');
    for (const [c, v] of Object.entries(s.classDefaults || {})) {
      const row = el('tr');
      row.append(el('td', null, classWord(c)), el('td', null, word(VERDICT_WORD, v, 20)));
      table.append(row);
    }
    policy.append(table, el('p', 'muted', '세션마다 다르게 하려면 세션을 만들 때 CLI나 MCP 옵션으로 정하세요.'));

    const daemon = el('section', 'daemon');
    const status = s.status || {};
    daemon.append(el('h3', null, '데몬'),
                  el('p', null, '버전 ' + plain(status.version || '-', 40) + ' · 브라우저 ' +
                                    plain(status.chromeVersion || '-', 60) + ' · 세션 ' + (status.sessions || 0)));
    const parts = [form, storage, policy, daemon];
    // "모든 기기" only with an account (ui-protocol-5a.md section 2).
    const all = remote.noAccount ? null : partOf('all', read, () => syncSection(remote, sync));
    if (all) parts.push(all);
    settingsRead = read;
    settingsParts = {device: form, local, all};
    // (A part that stays is not moved: the person may be typing in it.)
    for (const c of [...main.childNodes]) if (!parts.includes(c)) c.remove();
    parts.forEach((part, i) => {
      if (main.childNodes[i] !== part) main.insertBefore(part, main.childNodes[i] || null);
    });
  } catch (e) {
    if (nth !== settingsReads) return;
    if (stillShown(seq) && settingsRead && holdsEdits()) {
      // The edits stay up, with the versions they were made on; read again later.
      state.held = true;
      for (const part of Object.values(settingsParts)) if (part && !saving.has(part)) hold(part, false);
      say('설정을 다시 불러오지 못했습니다. ' + errorText(e) + ' 수정하던 내용은 그대로 있습니다.', true);
      retryLater(e);
      return;
    }
    failed(main, e, seq);
  }
}
// ---- start ----

function setConnected(connected) {
  state.connected = connected;
  document.body.dataset.connected = connected ? 'true' : 'false';
  if (connected) retryDelay = RETRY_FIRST;
  if (pilot) {
    // (What waited before says nothing of now: the next overview does.)
    leaveTo = null;
    drawShell({connected, version: '', waiting: 0, soonest: null, leaving: false});
    return;
  }
  const banner = $('banner');
  banner.textContent = connected ? '' :
      '데몬이 꺼져 있습니다. 잠시 후에도 연결되지 않으면 Pegboard를 종료했다가 다시 여세요.';
  banner.hidden = connected;
  $('status').textContent = connected ? '데몬 연결됨' : '데몬 연결 없음';
}

// While the tab is being captured (tab capture, sharing this tab) the page shows nothing
// but why; the browser refuses its reads meanwhile.
function setCaptured(captured) {
  state.captured = captured;
  document.body.dataset.captured = captured ? 'true' : 'false';
  // An answer that was on its way draws its view when it comes: not where a capture sees it.
  $('app').hidden = captured;
  if (pilot) {
    leaveTo = null;
    drawShell({captured, waiting: 0, soonest: null, leaving: false});
    return;
  }
  const b = $('captured');
  b.textContent = captured ?
      '화면 공유 중입니다. 이 탭을 공유하거나 캡처하는 동안에는 내용을 표시하지 않습니다.' : '';
  b.hidden = !captured;
}

function build() {
  // Links, not buttons: aria-current="page" is said on a link (VoiceOver did not say it on
  // the buttons, 3-3 manual check 5). A plain click stays in this page; a click with a
  // modifier or the middle button opens the view in a new tab as a link does.
  if (pilot) {
    drawShell({});
    return;
  }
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
  now: ['sessions', 'confirmations', 'devices'],
  recordings: ['recordings', 'devices'],
  confirmations: ['confirmations', 'recordings', 'devices'],
  settings: ['settings', 'devices'],
  devices: ['devices'],
  remote: ['sessions', 'devices'],
};

// What devices.js and remote.js use of this page.
const page = {
  el, button, plain, nameText, clock, bytes, request, say, errorText, errorWithMessage, failed,
  go, render, steady, isSteady, loadRemote, sessionPolicyLine: policyLine, word, renderUnlessEditing,
  CLASS_WORD, LEVEL_WORD, LEVEL_DANGER, state,
  // The pilot's views, when the build has it.
  showDevices: pilot && ((main, account) => pilot.devices(kit, main, account)),
  showRemote: pilot && ((main, live, shown) => pilot.remote(kit, main, live, shown)),
  // A view's own timer (devices: read again every 30 s while shown); stopped on leaving.
  // The current route's number (failed takes the one a render started under).
  get routeSeq() {
    return routeSeq;
  },
  every(ms, fn) {
    if (state.refresh) clearInterval(state.refresh);
    state.refresh = setInterval(fn, ms);
  },
};

// What the React pilot (/pilot.js; null unless the build turns it on, react_ui.gni) uses of
// this page: the words, the escaping and the requests stay here, one copy for both.
const kit = {
  plain, nameText, clock, bytes, word, classWord, request, say, errorText, errorWithMessage,
  leavePart, saveError, secondsLeft, confirmSentence, detailText, takesPress, render, again, retryLater, go, goToConnect, policyLine,
  presenceLine: (b) => presenceLine(page, b),
  settingsVersion: (part) => settingsRead[part].version,
  settingsAgain, savedFile, savedAll,
  // A part that could not be read has read itself: its save names the version of that.
  settingsPart: (part, value) => {
    const got = part === 'local' ? value : value.got;
    const {remote} = settingsRead.all;
    Object.assign(settingsRead[part], readOfSettings({}, value, remote, value)[part],
                  {token: settingsRead[part].token, version: got.version == null ? null : got.version});
  },
  change: (method, params, done) => change(page, method, params, () => state.view === 'devices' && done()),
  auditLine: (event) => auditLine(page, event),
  ARMED_MS, GIVABLE, MEMBER_ID, LEVEL_WORD, LEVEL_DANGER,
  send: sendWithPromise, RELAY_ID, SESSION_ID, RECORDING_ID, CLASS_WORD, VERDICT_WORD, OUTCOME_WORD, BY_WORD,
  SCREEN_WORD, ALL_CLASSES, CONFIRM_CLASSES, EXTRAS, EXTRA_WORD, POLICY_FLAGS,
};

build();
if (!history.state || history.state.step === undefined) history.replaceState({step: 0}, '');
window.addEventListener('popstate', wentTo);
addWebUiListener('pegboard-connection', (connected) => {
  setConnected(connected);
  // What was asked before is not drawn any more.
  routeSeq++;
  render();
  countWaiting();
});
addWebUiListener('pegboard-capture', (captured) => {
  setCaptured(!!captured);
  route();
});
addWebUiListener('pegboard-changed', (topics) => {
  document.body.dataset.changed = (topics || []).join(' ');
  if ((topics || []).includes('confirmations')) countWaiting();
  // A recording's detail reads itself (2 s while it runs); the others read again.
  if (state.view === 'recordings' && state.recordingId) return;
  // Not over an edit in progress: read once it is over.
  if ((topics || []).some((t) => (TOPICS_OF[state.view] || []).includes(t))) renderUnlessEditing();
});
sendWithPromise('ready').then((s) => {
  setConnected(!!s.connected);
  setCaptured(!!s.captured);
  document.body.dataset.ready = 'true';
  route();
});
