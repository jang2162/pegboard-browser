// chrome://pegboard's live remote screen (phase 5 design 6.6, S14-S16, S38, S39; task 10b):
// the picture of a remote session's tab in the remote session view, and a person's control
// of it.
//
// - The picture is an image and nothing else: chrome://pegboard/live/<stream>/<n>, one after
//   the other (the daemon waits up to 2 s for a new frame, else gives the last one again). No
//   text, field or element of the remote page ever becomes this page's DOM (S39).
// - "[원격] <relay name> · <session id>" stands above the picture, outside it: what the remote
//   page draws cannot imitate or cover it.
// - "조작" turns control on from a click only (the browser sends it only with a person's
//   input). While it is on, only a person's own events on the picture (pointer) or on its
//   frame while it has the focus (keys) go to the remote tab, in the picture's pixels; moves
//   only while a button is held. Each input names the image it was made on (its number):
//   the daemon checks it against that image and sends it with the tab that image showed.
//   Control ends when the frame loses the focus, the window or
//   tab goes to the background, the button is pressed again, or the view closes (the browser
//   also lets go itself when the tab leaves the front or is captured). It also ends on the
//   far side (this device lost screen.input, the remote turned it off, its lease ran out):
//   the daemon tells the page ("screens") and the page reads remote.screen.state. Once
//   control was on, the line under the picture says "조작을 종료했습니다" when it ends, also
//   after the stream opened again; without screen.input any more the view is view only.
// - The stream closes when the view closes or the tab is hidden, and opens again when it is
//   shown (2 s, then twice as long each time up to 15 s, as the page's other reads).
//
// Text comes in with textContent only. Errors are shown as fixed words for their code: no
// text a relay or a remote sent is shown here.
import {addWebUiListener, removeWebUiListener} from 'chrome://resources/js/cr.js';

const STREAM_ID = /^v_[0-9a-f]{16}$/;
const TARGET_ID = /^[0-9A-F]{32}$/;
const RETRY_FIRST = 2000;
const RETRY_MOST = 15000;
// Images in a row that did not come before the stream is opened again.
const FAILS_BEFORE_REOPEN = 2;
// Moves and wheel steps are gathered this long and go as one.
const GATHER_MS = 50;
// Events in one request (the remote daemon's limit).
const MAX_EVENTS = 60;
const MAX_DELTA = 10000;
const MAX_KEY = 32;
const BUTTONS = ['left', 'middle', 'right'];
const RETRYABLE = ['timeout', 'daemon_unavailable', 'busy', 'page_gone', 'offline'];
// What the line says once control that was on ended (whatever ended it).
const CONTROL_ENDED = '조작을 종료했습니다';
const VIEW_ONLY = '보기 전용(이 기기에 화면 조작 권한이 없습니다)';
// What a live screen's error says (by its code only).
const SCREEN_ERROR = {
  timeout: '응답이 없습니다.',
  daemon_unavailable: '데몬과 연결되어 있지 않습니다.',
  busy: '열린 원격 화면이나 요청이 너무 많습니다.',
  page_gone: '페이지가 변경되었습니다.',
  offline: '릴레이가 꺼져 있습니다.',
  not_allowed: '권한이 없습니다.',
  not_found: '찾을 수 없습니다.',
  no_account: '이 기기는 Pegboard 계정에 연결되어 있지 않습니다.',
  needs_click: '버튼을 직접 눌러야 합니다.',
  being_captured: '이 탭을 캡처하는 동안에는 사용할 수 없습니다.',
  too_soon: '화면이 방금 변경되었습니다. 잠시 후 다시 누르세요.',
  control_off: '조작이 꺼져 있습니다.',
  bad_params: '사용할 수 없는 값이 있습니다.',
  outdated: '이전 버전을 사용하는 기기나 릴레이가 있습니다.',
};

function screenError(e) {
  const code = e && e.code;
  return Object.hasOwn(SCREEN_ERROR, code) ? SCREEN_ERROR[code] : '원격 화면에서 오류가 발생했습니다.';
}

function modifiers(e) {
  return (e.altKey ? 1 : 0) | (e.ctrlKey ? 2 : 0) | (e.metaKey ? 4 : 0) | (e.shiftKey ? 8 : 0);
}

function clamp(v, lo, hi) {
  return Math.min(Math.max(v, lo), hi);
}

/**
 * The live screen of session `session` (remote.sessions' form) of the relay `browser`
 * (remote.browsers' form): {key, root, destroy()}. `lost()` is called when the screen
 * cannot be opened for want of a level (the view reads the levels again).
 */
export function liveScreen(page, browser, session, lost) {
  const {el, button, plain, nameText} = page;
  const relay = String(browser.browser);
  const sessionId = String(session.id);
  const levels = Array.isArray(browser.levels) ? browser.levels : [];
  let mayInput = levels.includes('screen.input');
  const targets = (Array.isArray(session.targets) ? session.targets : [])
                      .map(String)
                      .filter((t) => TARGET_ID.test(t));

  const root = el('section', 'live');
  root.dataset.live = 'true';
  root.dataset.control = 'off';
  root.dataset.frames = '0';
  // S39: the page's own line, above the picture and never inside it.
  const strip = el('p', 'live-strip', '[원격] ' + nameText(browser.name, 61) + ' · ' +
                                          plain(sessionId, 64));
  const bar = el('div', 'live-bar');
  const frame = el('div', 'live-frame');
  frame.tabIndex = 0;
  frame.setAttribute('role', 'img');
  frame.setAttribute('aria-label', '원격 화면: ' + nameText(browser.name, 61) + ', 세션 ' +
                                       plain(sessionId, 64));
  const said = el('p', 'live-state muted', '화면을 여는 중…');
  said.setAttribute('aria-live', 'polite');
  root.append(strip, bar, frame, said);

  let alive = true;
  let stream = null;
  let shown = null;
  // The number of the image shown (what input names).
  let shownN = 0;
  let n = 0;
  let fails = 0;
  let reopenDelay = RETRY_FIRST;
  let timer = null;
  let target = null;
  let controlling = false;
  // Grows each time control goes on: a state read from before does not end it.
  let controlEpoch = 0;
  // What the line says when the stream opens (again): control that was on ended.
  let ended = null;

  const say = (text) => {
    said.textContent = text;
  };

  // ---- the picture ----

  async function open() {
    if (!alive || stream || document.hidden) return;
    const params = {browser: relay, sessionId};
    if (target) params.targetId = target;
    try {
      const r = await page.request('remote.screen.open', params);
      const id = String(r && r.stream);
      if (!STREAM_ID.test(id)) throw {code: 'remote_failed', message: 'not a stream'};
      if (!alive || document.hidden || stream) {
        page.request('remote.screen.close', {stream: id}).catch(() => {});
        return;
      }
      stream = id;
      n = 0;
      fails = 0;
      say(ended || '원격 화면');
      ended = null;
      next();
    } catch (e) {
      if (!alive) return;
      if (e && RETRYABLE.includes(e.code)) {
        say('화면을 열지 못했습니다. ' + screenError(e) + ' 곧 다시 시도합니다.');
        later(open);
      } else if (e && e.code === 'not_found') {
        say('화면을 볼 수 없습니다. 세션이 종료되었거나 탭이 없습니다.');
      } else {
        say('화면을 열지 못했습니다. ' + screenError(e));
        // The levels changed (screen.view taken): the view draws itself again with them.
        if (e && e.code === 'not_allowed' && lost) lost();
      }
    }
  }

  function later(fn) {
    clearTimeout(timer);
    timer = setTimeout(fn, reopenDelay);
    reopenDelay = Math.min(reopenDelay * 2, RETRY_MOST);
  }

  // The next image of the stream; the picture shown is swapped for it once it loaded.
  function next() {
    if (!alive || !stream) return;
    const asked = stream;
    n += 1;
    const number = n;
    const pic = document.createElement('img');
    pic.className = 'live';
    pic.alt = '';
    pic.draggable = false;
    pic.decoding = 'async';
    pic.addEventListener('load', () => {
      if (!alive || stream !== asked) return;
      fails = 0;
      reopenDelay = RETRY_FIRST;
      if (shown) shown.replaceWith(pic);
      else frame.append(pic);
      shown = pic;
      shownN = number;
      root.dataset.frames = String(Number(root.dataset.frames) + 1);
      next();
    }, {once: true});
    pic.addEventListener('error', () => {
      if (!alive || stream !== asked) return;
      fails += 1;
      if (fails >= FAILS_BEFORE_REOPEN) {
        // The stream ended (closed, idle, the remote shows nothing): open another.
        closeStream();
        say('화면 연결이 끊겼습니다. 다시 연결하는 중…');
        later(open);
        return;
      }
      clearTimeout(timer);
      timer = setTimeout(next, 250);
    }, {once: true});
    pic.src = '/live/' + asked + '/' + number;
  }

  function closeStream() {
    if (controlling) setControl(false);
    if (stream) page.request('remote.screen.close', {stream}).catch(() => {});
    stream = null;
  }

  // ---- control ----

  let control = mayInput ? button('조작', () => toggle(), 'control') : null;
  const viewOnly = el('span', 'muted', VIEW_ONLY);
  if (control) {
    control.setAttribute('aria-pressed', 'false');
    // Pressing it does not take the focus from the picture (that would end control first,
    // and the click would turn it on again).
    control.addEventListener('mousedown', (e) => e.preventDefault());
    bar.append(control);
  } else {
    bar.append(viewOnly);
  }

  // This device may not control the screen any more: view only, for as long as it shows.
  function loseInput() {
    if (controlling) setControl(false, CONTROL_ENDED);
    mayInput = false;
    if (control) {
      control.replaceWith(viewOnly);
      control = null;
    }
  }
  if (targets.length > 1) {
    const pick = el('select', 'live-tab');
    pick.setAttribute('aria-label', '표시할 탭');
    targets.forEach((t, i) => {
      const o = el('option', null, '탭 ' + (i + 1));
      o.value = String(i);
      pick.append(o);
    });
    pick.addEventListener('change', () => {
      target = targets[Number(pick.value)] || null;
      closeStream();
      reopenDelay = RETRY_FIRST;
      open();
    });
    bar.append(pick);
  }

  function setControl(on, why) {
    const was = controlling;
    controlling = on;
    if (on) {
      controlEpoch += 1;
      ended = null;
    } else if (was) {
      ended = CONTROL_ENDED;
    }
    root.dataset.control = on ? 'on' : 'off';
    if (control) {
      control.textContent = on ? '조작 종료' : '조작';
      control.setAttribute('aria-pressed', on ? 'true' : 'false');
    }
    if (!on) {
      queue.length = 0;
      pressed = null;
      move = null;
      wheel = null;
    }
    say(on ? '조작 중입니다. 에이전트의 명령은 멈추지만 입력한 내용은 원격 페이지와 에이전트가 볼 수 있습니다. ' +
                 '비밀번호는 입력하지 마세요.' :
             (why || (was ? CONTROL_ENDED : '원격 화면')));
  }

  async function toggle() {
    if (controlling) {
      release();
      return;
    }
    if (!stream || !shown || !mayInput) return;
    try {
      // From this click only: the browser checks that a person's input came with it.
      await page.request('remote.screen.control', {stream});
      // The level went while the answer came: view only stays.
      if (!alive || !mayInput) return;
      setControl(true);
      frame.focus();
    } catch (e) {
      // No screen.input any more (here or at the relay): view only from now on.
      if (e && e.code === 'not_allowed') loseInput();
      say('조작을 시작하지 못했습니다. ' + screenError(e));
    }
  }

  // The daemon said a live screen changed: control may have ended on the far side (this
  // device lost screen.input, the remote turned it off, the lease ran out, the screen went).
  // Only ever turns control off here.
  let checking = false;
  let checkAgain = false;
  async function check() {
    if (!alive || !stream) return;
    if (checking) {
      checkAgain = true;
      return;
    }
    checking = true;
    checkAgain = false;
    const asked = stream;
    const epoch = controlEpoch;
    // What the read says of control: false (off), or null (nothing).
    let on = null;
    try {
      const r = await page.request('remote.screen.state', {stream: asked});
      if (alive && stream === asked) {
        if (r && r.mayInput === false) loseInput();
        if (r && r.control === false) on = false;
      }
    } catch (e) {
      // The stream ended: no control on it (its images fail and it opens again).
      if (alive && stream === asked && e && e.code === 'not_found') on = false;
    }
    checking = false;
    if (on === false && controlling) {
      // Read before control went on again: read once more rather than end what came after.
      if (epoch === controlEpoch) setControl(false, CONTROL_ENDED);
      else checkAgain = true;
    }
    if (checkAgain) check();
  }

  function release(why) {
    if (!controlling) return;
    setControl(false, why);
    if (stream) page.request('remote.screen.release', {stream}).catch(() => {});
  }

  // ---- a person's input on the picture ----

  const queue = [];
  let sending = false;
  let pressed = null;
  let move = null;
  let wheel = null;
  let gather = null;

  // The event's place in the picture's pixels (what the remote daemon takes).
  function point(e) {
    if (!shown || !shown.naturalWidth) return null;
    const r = shown.getBoundingClientRect();
    if (!r.width || !r.height) return null;
    return {
      x: Math.round(clamp((e.clientX - r.left) * shown.naturalWidth / r.width, 0, shown.naturalWidth)),
      y: Math.round(clamp((e.clientY - r.top) * shown.naturalHeight / r.height, 0, shown.naturalHeight)),
    };
  }

  // A person's own event (never a script's) on the picture itself.
  function onPicture(e) {
    return controlling && e.isTrusted && shown && e.target === shown;
  }

  function gathered() {
    gather = null;
    if (move) queue.push(move);
    if (wheel) queue.push(wheel);
    move = null;
    wheel = null;
    send();
  }

  function soon() {
    if (!gather) gather = setTimeout(gathered, GATHER_MS);
  }

  // One request at a time, in order (a key's down before its up); one request holds the
  // events made on one image.
  async function send() {
    if (sending || !queue.length || !controlling || !stream) return;
    const on = queue[0].n;
    let count = 1;
    while (count < queue.length && count < MAX_EVENTS && queue[count].n === on) count += 1;
    const events = queue.splice(0, count).map((q) => q.event);
    sending = true;
    try {
      await page.request('remote.screen.input', {stream, n: on, events});
    } catch (e) {
      if (e && e.code === 'control_off') {
        setControl(false, CONTROL_ENDED);
      } else if (e && e.code !== 'needs_click') {
        say('입력을 보내지 못했습니다. ' + screenError(e));
      }
    } finally {
      sending = false;
    }
    if (queue.length) send();
  }

  // `event` made on the image shown now.
  function now(event) {
    if (move) {
      queue.push(move);
      move = null;
    }
    queue.push({n: shownN, event});
    send();
  }

  frame.addEventListener('pointerdown', (e) => {
    if (!onPicture(e)) return;
    const p = point(e);
    if (!p) return;
    e.preventDefault();
    frame.focus();
    frame.setPointerCapture(e.pointerId);
    pressed = {button: BUTTONS[e.button] || 'left', clickCount: clamp(e.detail || 1, 1, 3)};
    now({type: 'down', ...p, ...pressed, modifiers: modifiers(e)});
  });
  frame.addEventListener('pointermove', (e) => {
    if (!controlling || !e.isTrusted || !pressed) return;
    const p = point(e);
    if (!p) return;
    move = {n: shownN, event: {type: 'move', ...p, modifiers: modifiers(e)}};
    soon();
  });
  const up = (e) => {
    if (!controlling || !e.isTrusted || !pressed) return;
    const p = point(e);
    const was = pressed;
    pressed = null;
    if (p) now({type: 'up', ...p, ...was, modifiers: modifiers(e)});
  };
  frame.addEventListener('pointerup', up);
  frame.addEventListener('pointercancel', up);
  frame.addEventListener('wheel', (e) => {
    if (!onPicture(e)) return;
    const p = point(e);
    if (!p) return;
    e.preventDefault();
    const scale = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 400 : 1;
    // Steps gathered on another image start again.
    const before = wheel && wheel.n === shownN ? wheel.event : null;
    if (wheel && !before) queue.push(wheel);
    const dx = (before ? before.deltaX : 0) + e.deltaX * scale;
    const dy = (before ? before.deltaY : 0) + e.deltaY * scale;
    wheel = {n: shownN, event: {type: 'wheel', ...p, deltaX: Math.round(clamp(dx, -MAX_DELTA, MAX_DELTA)),
                                deltaY: Math.round(clamp(dy, -MAX_DELTA, MAX_DELTA)),
                                modifiers: modifiers(e)}};
    soon();
  }, {passive: false});
  frame.addEventListener('contextmenu', (e) => {
    if (controlling) e.preventDefault();
  });
  const key = (type) => (e) => {
    if (!controlling || !e.isTrusted || e.target !== frame) return;
    const k = String(e.key);
    const code = String(e.code);
    if (k.length > MAX_KEY || code.length > MAX_KEY) return;
    e.preventDefault();
    const event = {type, key: k, code, modifiers: modifiers(e)};
    if (Number.isInteger(e.keyCode) && e.keyCode >= 0 && e.keyCode <= 255) {
      event.keyCode = e.keyCode;
    }
    if (type === 'keydown' && !e.ctrlKey && !e.metaKey) {
      // What the key types: one character, or Enter's return.
      if ([...k].length === 1) event.text = k;
      else if (k === 'Enter') event.text = '\r';
    }
    now(event);
  };
  frame.addEventListener('keydown', key('keydown'));
  frame.addEventListener('keyup', key('keyup'));
  // Control ends with the focus.
  frame.addEventListener('blur', () => release(CONTROL_ENDED));
  const onWindowBlur = () => release(CONTROL_ENDED);
  const onVisibility = () => {
    if (document.hidden) {
      clearTimeout(timer);
      closeStream();
      say('탭이 보이지 않아 화면을 닫았습니다');
    } else {
      reopenDelay = RETRY_FIRST;
      open();
    }
  };
  window.addEventListener('blur', onWindowBlur);
  document.addEventListener('visibilitychange', onVisibility);
  // The browser let go (the tab left the front, the window went to the background, capture).
  const letGo = addWebUiListener('pegboard-control', () => {
    if (controlling) setControl(false, CONTROL_ENDED);
  });
  const changed = addWebUiListener('pegboard-changed', (topics) => {
    if (Array.isArray(topics) && topics.includes('screens')) check();
  });

  open();

  return {
    key: relay + '/' + sessionId,
    root,
    destroy() {
      alive = false;
      clearTimeout(timer);
      clearTimeout(gather);
      closeStream();
      window.removeEventListener('blur', onWindowBlur);
      document.removeEventListener('visibilitychange', onVisibility);
      removeWebUiListener(letGo);
      removeWebUiListener(changed);
    },
  };
}
