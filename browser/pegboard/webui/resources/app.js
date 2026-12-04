// chrome://pegboard (skeleton, 3-3 task 3): the connection state and the
// daemon's overview, as text only. Everything shown comes from the daemon and
// goes in with textContent; nothing is parsed as HTML (Trusted Types without a
// policy refuse it anyway).
import {addWebUiListener, sendWithPromise} from 'chrome://resources/js/cr.js';

const $ = (id) => document.getElementById(id);

function request(method, params) {
  return sendWithPromise('request', method, JSON.stringify(params || {}));
}

function setConnected(connected) {
  document.body.dataset.connected = connected ? 'true' : 'false';
  const banner = $('banner');
  banner.textContent = connected ? '' :
      '데몬이 꺼져 있습니다. 브라우저가 다시 띄우는 중이거나 멈췄습니다.';
  banner.hidden = connected;
}

async function load() {
  const app = $('app');
  try {
    const overview = await request('overview');
    const sessions = Array.isArray(overview.sessions) ? overview.sessions : [];
    const list = document.createElement('ul');
    for (const s of sessions) {
      const li = document.createElement('li');
      li.dataset.session = String(s.id || '');
      li.textContent = String(s.id || '') + ' · ' + String(s.name || '');
      list.append(li);
    }
    const head = document.createElement('h1');
    head.textContent = '열린 세션 ' + sessions.length;
    app.replaceChildren(head, list);
  } catch (e) {
    const p = document.createElement('p');
    p.textContent = '읽지 못했습니다: ' + String((e && e.code) || e);
    app.replaceChildren(p);
  }
}

addWebUiListener('pegboard-connection', (connected) => {
  setConnected(connected);
  if (connected) {
    load();
  }
});
addWebUiListener('pegboard-changed', (topics) => {
  document.body.dataset.changed = (topics || []).join(' ');
  load();
});

sendWithPromise('ready').then((state) => {
  setConnected(!!state.connected);
  document.body.dataset.ready = 'true';
  if (state.connected) {
    load();
  }
});
