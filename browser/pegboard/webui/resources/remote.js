// chrome://pegboard's remote browsers (phase 5a, docs/plans/phase5-notes/ui-protocol-5a.md):
// the "원격" groups of the now view (the sessions this machine made on each relay where it
// holds `use`) and the view of one remote session (/remote/<relay>/<session>; not a left link,
// "지금" stays the current one).
//
// Everything here comes from remote machines, the server or the account's log, escaped by the
// daemon (display_text), and goes in with textContent only: never a link, never HTML. The
// profile shown is the remote machine's browser profile directory (3a-8).

import {liveScreen} from '/remote_screen.js';

// A relay's member id: "r_" and 16 of [a-z2-7]; a session's id: "s_" and 8.
export const RELAY_ID = /^r_[a-z2-7]{16}$/;
export const SESSION_ID = /^s_[a-z2-7]{8}$/;

// What the server said of a relay, said as its word (S18: "서버가 본 상태").
export function presenceLine(page, b) {
  const online = b.online === true ? '연결됨' : b.online === false ? '연결 끊김' : '알 수 없음';
  const version = b.version == null ? '' : ' · 버전 ' + page.plain(b.version, 40);
  return '서버가 알려 준 상태: ' + online + version;
}

function remoteSessionCard(page, b, s) {
  const {el, button, plain, nameText, clock} = page;
  const relay = String(b.browser);
  const card = el('article', 'card session remote');
  card.dataset.session = plain(s.id, 64);
  card.dataset.remote = relay;
  card.setAttribute('aria-label', '원격 ' + plain(b.name, 61) + '의 세션 ' + plain(s.id, 64) +
                                      ', 에이전트가 붙인 이름 ' + nameText(s.name));
  // The session's ID first, then which machine and profile directory; the name an agent
  // chose on a dim line of its own (as the local cards).
  const head = el('h3', 'card-head');
  head.append(el('span', 'id', plain(s.id, 64)),
              el('span', 'meta', ' · 원격 ' + plain(b.name, 61) + ' · 프로필 ' + plain(s.profile, 60) +
                                     ' · 탭 ' + (Array.isArray(s.targets) ? s.targets.length : 0) +
                                     ' · 마지막 명령 ' + clock(s.lastActivityAt)));
  card.append(head);
  card.append(el('p', 'name', '에이전트가 붙인 이름: «' + nameText(s.name) + '»'));
  card.append(el('p', 'policy', page.sessionPolicyLine(s)));
  const actions = el('div', 'actions');
  const levels = b.levels || [];
  const recording = String(s.recordingId || '');
  if (/^r_[a-z2-7]{8}$/.test(recording) &&
      levels.includes('recording.read')) {
    actions.append(button('녹화 보기', () => page.go('recordings', recording, relay)));
  }
  if (SESSION_ID.test(String(s.id))) {
    // With screen.view the session's view shows its live screen (task 10b).
    const word = levels.includes('screen.view') ? '화면 보기' : '상세 보기';
    actions.append(button(word, () => page.go('remote', null, relay, String(s.id))));
  }
  card.append(actions);
  return card;
}

// The relay's sessions this machine made, or why they could not be read.
async function sessionsOf(page, b) {
  try {
    const r = await page.request('remote.sessions', {browser: String(b.browser)});
    return {sessions: Array.isArray(r.sessions) ? r.sessions : []};
  } catch (e) {
    if (e && e.code === 'being_captured') throw e;
    return {error: e};
  }
}

/**
 * What the now view's "원격" groups show: one per relay where this machine holds `use`, each
 * with the sessions this machine made there (or the error). None without an account.
 */
export async function readRemoteGroups(page, remote) {
  if (!remote || remote.noAccount) return [];
  const usable = (remote.browsers || []).filter(
      (b) => RELAY_ID.test(String(b.browser)) && (b.levels || []).includes('use'));
  const read = await Promise.all(usable.map((b) => sessionsOf(page, b)));
  return usable.map((b, i) => ({b, got: read[i]}));
}

/** The groups of readRemoteGroups as elements. */
export function remoteGroups(page, groups) {
  const {el, plain} = page;
  const out = [];
  groups.forEach(({b, got}) => {
    const group = el('section', 'remote-group');
    group.dataset.remote = String(b.browser);
    const count = got.sessions ? ' ' + got.sessions.length : '';
    group.append(el('h2', null, '원격 · ' + plain(b.name, 61) + count),
                 el('p', 'muted', presenceLine(page, b)));
    if (got.error) {
      group.append(el('p', 'error', '불러오지 못했습니다. ' + page.errorWithMessage(got.error)));
    } else if (!got.sessions.length) {
      group.append(el('p', 'muted', '이 기기에서 연 원격 세션이 없습니다'));
    } else {
      for (const s of got.sessions) group.append(remoteSessionCard(page, b, s));
    }
    out.push(group);
  });
  return out;
}

// The session's live screen (remote_screen.js) when this machine holds screen.view there: the
// one shown already when it is the same session (it keeps its stream, control and focus
// across the view's renders), else a new one. None otherwise (also when screen.view went
// while it showed). A screen that could not open for want of a level has the view drawn
// again, so that the session's card and the screen follow the levels read anew.
function liveOf(page, b, s) {
  const key = String(b.browser) + '/' + String(s.id);
  const current = page.state.live;
  const views = (b.levels || []).includes('screen.view');
  if (current && current.key === key && views) return current.root;
  if (current) current.destroy();
  page.state.live = null;
  if (!views) return null;
  page.state.live = liveScreen(page, b, s, () => page.renderUnlessEditing());
  return page.state.live.root;
}

function dropLive(page) {
  if (page.state.live) page.state.live.destroy();
  page.state.live = null;
}

// Puts `before`, the live screen and `after` in `main`; a live screen already there stays
// where it is (moving it would take its focus, and with it the control).
function place(main, before, live, after) {
  if (live && live.parentNode === main) {
    for (const c of [...main.children]) {
      if (c !== live) c.remove();
    }
    live.before(...before);
    live.after(...after);
  } else {
    main.replaceChildren(...before, ...(live ? [live] : []), ...after);
  }
}

/** The view of one remote session (/remote/<relay>/<session>). */
export async function renderRemoteSession(page, main, relay, sessionId) {
  const {el, button, plain} = page;
  const seq = page.routeSeq;
  try {
    const remote = await page.loadRemote();
    if (page.routeSeq !== seq) return;
    const back = button('← 세션', () => page.go('now'));
    const b = (remote.browsers || []).find((x) => String(x.browser) === relay);
    if (remote.noAccount || !b) {
      dropLive(page);
      if (page.showRemote) {
        page.showRemote(main, null, {sessionId});
        return;
      }
      main.replaceChildren(back, el('p', 'muted', '이 계정에 없는 릴레이입니다'));
      return;
    }
    const got = await sessionsOf(page, b);
    if (page.routeSeq !== seq) return;
    const head = el('h2', null, '원격 · ' + plain(b.name, 61) + ' · ' + sessionId);
    if (got.error) {
      dropLive(page);
      if (page.showRemote) {
        page.showRemote(main, null, {b, sessionId, error: got.error});
        return;
      }
      main.replaceChildren(back, head, el('p', 'error', '불러오지 못했습니다. ' + page.errorWithMessage(got.error)));
      return;
    }
    const s = got.sessions.find((x) => String(x.id) === sessionId);
    if (!s) dropLive(page);
    const live = s ? liveOf(page, b, s) : null;
    if (page.showRemote) {
      page.showRemote(main, live, {b, sessionId, session: s});
      return;
    }
    place(main, [back, head, el('p', 'muted', presenceLine(page, b))], live,
          [s ? remoteSessionCard(page, b, s) : el('p', 'muted', '이미 종료된 세션입니다')]);
  } catch (e) {
    page.failed(main, e, seq);
  }
}
