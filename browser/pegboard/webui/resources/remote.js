// chrome://pegboard's remote browsers (phase 5a, docs/plans/phase5-notes/ui-protocol-5a.md):
// the "원격" groups of the now view (the sessions this machine made on each relay where it
// holds `use`) and the view of one remote session (/remote/<relay>/<session>; not a left link,
// "지금" stays the current one).
//
// Everything here comes from remote machines, the server or the account's log, escaped by the
// daemon (display_text), and goes in with textContent only: never a link, never HTML. The
// profile shown is the remote machine's browser profile directory (3a-8).

// A relay's member id: "r_" and 16 of [a-z2-7]; a session's id: "s_" and 8.
export const RELAY_ID = /^r_[a-z2-7]{16}$/;
export const SESSION_ID = /^s_[a-z2-7]{8}$/;

// What the server said of a relay, said as its word (S18: "서버가 본 상태").
function presenceLine(page, b) {
  const online = b.online === true ? '접속' : b.online === false ? '끊김' : '알 수 없음';
  const version = b.version == null ? '' : ' · 판 ' + page.plain(b.version, 40);
  return '서버가 본 상태: ' + online + version;
}

function remoteSessionCard(page, b, s) {
  const {el, button, plain, clock} = page;
  const relay = String(b.browser);
  const card = el('article', 'card session remote');
  card.dataset.session = plain(s.id, 64);
  card.dataset.remote = relay;
  card.setAttribute('aria-label', '원격 ' + plain(b.name, 61) + '의 세션 ' + plain(s.id, 64) +
                                      ', 에이전트가 붙인 이름 ' + plain(s.name));
  // The session's ID first, then which machine and profile directory; the name an agent
  // chose on a dim line of its own (as the local cards).
  const head = el('h3', 'card-head');
  head.append(el('span', 'id', plain(s.id, 64)),
              el('span', 'meta', ' · 원격 ' + plain(b.name, 61) + ' · 프로필 ' + plain(s.profile, 60) +
                                     ' · 탭 ' + (Array.isArray(s.targets) ? s.targets.length : 0) +
                                     ' · 마지막 명령 ' + clock(s.lastActivityAt)));
  card.append(head);
  card.append(el('p', 'name', '에이전트가 붙인 이름: «' + plain(s.name) + '»'));
  card.append(el('p', 'policy', page.sessionPolicyLine(s)));
  const actions = el('div', 'actions');
  const levels = b.levels || [];
  const recording = String(s.recordingId || '');
  if (/^r_[a-z2-7]{8}$/.test(recording) &&
      levels.includes('recording.read')) {
    actions.append(button('녹화 보기', () => page.go('recordings', recording, relay)));
  }
  if (SESSION_ID.test(String(s.id))) {
    actions.append(button('자세히', () => page.go('remote', null, relay, String(s.id))));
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
 * The now view's "원격" groups: one per relay where this machine holds `use`, each with the
 * sessions this machine made there. None without an account.
 */
export async function remoteGroups(page, remote) {
  const {el, plain} = page;
  if (!remote || remote.noAccount) return [];
  const usable = (remote.browsers || []).filter(
      (b) => RELAY_ID.test(String(b.browser)) && (b.levels || []).includes('use'));
  const read = await Promise.all(usable.map((b) => sessionsOf(page, b)));
  const out = [];
  usable.forEach((b, i) => {
    const group = el('section', 'remote-group');
    group.dataset.remote = String(b.browser);
    const got = read[i];
    const count = got.sessions ? ' ' + got.sessions.length : '';
    group.append(el('h2', null, '원격 · ' + plain(b.name, 61) + count),
                 el('p', 'muted', presenceLine(page, b)));
    if (got.error) {
      group.append(el('p', 'error', '읽지 못했습니다: ' + page.errorWithMessage(got.error)));
    } else if (!got.sessions.length) {
      group.append(el('p', 'muted', '이 기기가 연 원격 세션이 없습니다'));
    } else {
      for (const s of got.sessions) group.append(remoteSessionCard(page, b, s));
    }
    out.push(group);
  });
  return out;
}

/** The view of one remote session (/remote/<relay>/<session>). */
export async function renderRemoteSession(page, main, relay, sessionId) {
  const {el, button, plain} = page;
  const seq = page.routeSeq;
  try {
    const remote = await page.loadRemote();
    if (page.state.view !== 'remote') return;
    const back = button('← 지금', () => page.go('now'));
    const b = (remote.browsers || []).find((x) => String(x.browser) === relay);
    if (remote.noAccount || !b) {
      main.replaceChildren(back, el('p', 'muted', '이 릴레이는 계정에 없습니다'));
      return;
    }
    const got = await sessionsOf(page, b);
    if (page.state.view !== 'remote' || page.state.sessionId !== sessionId) return;
    const head = el('h2', null, '원격 · ' + plain(b.name, 61) + ' · ' + sessionId);
    if (got.error) {
      main.replaceChildren(back, head, el('p', 'error', '읽지 못했습니다: ' + page.errorWithMessage(got.error)));
      return;
    }
    const s = got.sessions.find((x) => String(x.id) === sessionId);
    main.replaceChildren(back, head, el('p', 'muted', presenceLine(page, b)),
                         s ? remoteSessionCard(page, b, s) : el('p', 'muted', '이 세션은 끝났거나 없습니다'));
  } catch (e) {
    page.failed(main, e, seq);
  }
}
