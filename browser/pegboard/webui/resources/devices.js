// chrome://pegboard/devices, the account's members (phase 5a, design 6.8,
// docs/plans/phase5-notes/ui-protocol-5a.md account.*): who is in the account as this
// machine's verified log says, what the server says of each relay (its word only), which
// levels each device holds on each relay, and the changes this machine may ask for.
//
// A change (grant, ungrant, rename, remove) is a click on a button that has held still for a
// second (too_soon before: 3a-10); the browser checks a person's input came with it, and the
// daemon asks the person again in Pegboard's own dialog before it signs anything. The buttons
// show only where the log lets this machine ask (`manages`; ungrant also on its own row); the
// daemon and the log's verifier judge again. A new member is approved in a terminal only.
//
// Every name comes from the log or the server, escaped by the daemon, and goes in with
// textContent only.

// The levels this page gives. credential.provide is not one of them while nothing uses it; where
// a device holds it already, it shows and can be taken.
export const GIVABLE = ['use', 'manage', 'recording.read', 'screen.view', 'screen.input', 'confirm'];
export const MEMBER_ID = /^[dr]_[a-z2-7]{16}$/;
// How often the view reads the log again while it is shown (another device's change is not
// told to this page).
const REFRESH_MS = 30000;
// How long the first click on 폐기 keeps the button armed (as deleting a recording).
export const ARMED_MS = 5000;

function nameOf(page, members, id) {
  const m = members.find((x) => x.id === id);
  return m ? page.plain(m.name, 64) : page.plain(id, 18);
}

// What a change answered: quiet when the person said no in the dialog.
function changeError(page, e) {
  if (e && e.code === 'denied') {
    page.say('확인 창에서 취소해 변경하지 않았습니다');
    return;
  }
  page.say('변경하지 못했습니다. ' + page.errorWithMessage(e), true);
}

export function change(page, method, params, done) {
  page.say('Pegboard 확인 창에서 승인하세요');
  page.request(method, params)
      .then(() => {
        page.say('변경했습니다');
        if (done) done();
      })
      .catch((e) => changeError(page, e));
}

// One member's row: name, kind, id, os, who added it; rename and remove where allowed.
function memberRow(page, m, view) {
  const {el, button, plain} = page;
  const row = el('tr', m.alive ? 'member' : 'member gone');
  row.dataset.member = plain(m.id, 18);
  const me = m.id === view.me;
  const name = el('td', 'name', plain(m.name, 64) + (me ? ' (이 기기)' : ''));
  const kind = m.kind === 'relay' ? '릴레이' : m.kind === 'device' ? '기기' : plain(m.kind, 10);
  const added = m.addedBy ? nameOf(page, view.members, m.addedBy) :
                            '계정을 만든 기기';
  row.append(name, el('td', null, kind), el('td', 'id', plain(m.id, 18)), el('td', null, plain(m.os, 20)),
             el('td', null, added), el('td', null, m.alive ? '' : '폐기됨'));
  const cell = el('td', 'actions');
  const canManage = view.manages.length > 0;
  if (m.alive && canManage && MEMBER_ID.test(String(m.id))) {
    const rename = button('이름 바꾸기', () => {
      if (!page.isSteady(row)) return;
      // An edit in progress: the view is not read again over it.
      row.dataset.dirty = 'true';
      const input = el('input');
      input.type = 'text';
      input.maxLength = 64;
      // The name as the log has it. The daemon escaped what cannot be shown (\u{…}, a
      // doubled backslash) and cut a long one (…): such a name is not the log's, and saving it
      // would rename the member to its escapes; the field is then empty and shows it greyed.
      const shown = String(m.name == null ? '' : m.name);
      const asLogged = !shown.includes('\\') && !shown.endsWith('…') && plain(shown, 64) === shown;
      input.value = asLogged ? shown : '';
      if (!asLogged) input.placeholder = '새 이름 (현재: ' + plain(shown, 64) + ')';
      input.setAttribute('aria-label', plain(m.name, 64) + '의 새 이름');
      const ok = button('이름 저장', () => {
        if (!page.isSteady(row)) return;
        const name = input.value.trim();
        if (!name || [...name].length > 64) {
          page.say('이름을 1~64자로 입력하세요', true);
          return;
        }
        change(page, 'account.rename', {member: m.id, name}, () => page.state.view === 'devices' && page.render());
      });
      ok.dataset.change = 'rename';
      cell.replaceChildren(input, ok);
      page.steady(row, [ok]);
    });
    rename.dataset.change = 'rename-open';
    cell.append(rename);
    page.steady(row, [rename]);
    // Removing this machine is `pegboard logout` in a terminal. Removing takes two clicks:
    // the first arms the button for 5 s and says what removing does, the second (not part of
    // a double click) removes; unanswered, the button goes back.
    if (!me) {
      let armedAt = 0;
      const what = el('p', 'warn', '폐기하면 ' + plain(m.name, 64) + ' 기기가 계정에서 제거되고 계정 키가 교체됩니다. ' +
                                       '되돌릴 수 없습니다. 다시 사용하려면 새로 짝짓기하세요.');
      what.hidden = true;
      const disarm = () => {
        armedAt = 0;
        remove.dataset.armed = 'false';
        remove.textContent = '폐기';
        what.hidden = true;
      };
      const remove = button('폐기', () => {
        if (!page.isSteady(row)) return;
        const now = performance.now();
        if (!armedAt || now - armedAt > ARMED_MS) {
          armedAt = now;
          remove.dataset.armed = 'true';
          remove.textContent = '한 번 더 눌러 폐기';
          what.hidden = false;
          setTimeout(() => {
            if (armedAt && performance.now() - armedAt >= ARMED_MS) disarm();
          }, ARMED_MS + 50);
          return;
        }
        if (now - armedAt < 600) return;
        disarm();
        change(page, 'account.remove', {member: m.id}, () => page.state.view === 'devices' && page.render());
      }, 'danger');
      remove.dataset.change = 'remove';
      remove.dataset.armed = 'false';
      cell.append(remove, what);
      page.steady(row, [remove]);
    }
  }
  row.append(cell);
  return row;
}

// The relay × device table of levels; on a relay this machine manages, buttons to give and
// take levels (and on this machine's own column, to give its own up).
function grantsTable(page, view, relays, devices) {
  const {el, button, plain, LEVEL_WORD, LEVEL_DANGER} = page;
  const table = el('table', 'grants');
  const head = el('tr');
  head.append(el('th', null, '릴레이 \\ 기기'));
  for (const d of devices) head.append(el('th', null, plain(d.name, 64) + (d.id === view.me ? ' (이 기기)' : '')));
  table.append(head);
  for (const r of relays) {
    const row = el('tr');
    row.dataset.relay = r.id;
    row.append(el('th', null, plain(r.name, 64)));
    const manages = view.manages.includes(r.id);
    for (const d of devices) {
      const g = view.grants.find((x) => x.relay === r.id && x.device === d.id);
      const held = g && Array.isArray(g.levels) ? g.levels.map(String) : [];
      const cell = el('td', 'levels');
      cell.dataset.relay = r.id;
      cell.dataset.device = d.id;
      const list = el('ul', 'held');
      for (const l of held) {
        const li = el('li', null, LEVEL_WORD[l] || plain(l, 30));
        li.dataset.level = l;
        // Ungrant: with manage on the relay, or one's own level.
        if (manages || d.id === view.me) {
          const take = button('제거', () => {
            if (!page.isSteady(cell)) return;
            change(page, 'account.ungrant', {relay: r.id, device: d.id, levels: [l]},
                   () => page.state.view === 'devices' && page.render());
          }, 'danger');
          take.dataset.change = 'ungrant';
          take.setAttribute('aria-label', plain(d.name, 64) + '의 ' + plain(r.name, 64) + ' ' +
                                              (LEVEL_WORD[l] || l) + ' 권한 제거');
          li.append(' ', take);
          page.steady(cell, [take]);
        }
        list.append(li);
      }
      if (!held.length) list.append(el('li', 'muted', '없음'));
      cell.append(list);
      if (manages) {
        const missing = GIVABLE.filter((l) => !held.includes(l));
        if (missing.length) {
          const pick = el('select');
          pick.setAttribute('aria-label', plain(d.name, 64) + '에 추가할 ' + plain(r.name, 64) + ' 권한');
          for (const l of missing) {
            const o = el('option', null, LEVEL_WORD[l] || l);
            o.value = l;
            pick.append(o);
          }
          const give = button('권한 추가', () => {
            if (!page.isSteady(cell)) return;
            change(page, 'account.grant', {relay: r.id, device: d.id, levels: [pick.value]},
                   () => page.state.view === 'devices' && page.render());
          });
          give.dataset.change = 'grant';
          // A level that lets the device act as a person there says so, and its button is a
          // dangerous one.
          const warn = el('p', 'warn');
          const picked = () => {
            const danger = LEVEL_DANGER[pick.value];
            warn.textContent = danger || '';
            warn.hidden = !danger;
            give.className = danger ? 'danger' : '';
            give.dataset.danger = danger ? 'true' : 'false';
          };
          pick.addEventListener('change', () => {
            // A level picked and not given yet: the view is not read again over it.
            cell.dataset.dirty = 'true';
            picked();
          });
          picked();
          cell.append(pick, give, warn);
          page.steady(cell, [give]);
        }
      }
      row.append(cell);
    }
    table.append(row);
  }
  return table;
}

function presenceList(page, view, relays) {
  const {el, plain, clock} = page;
  const box = el('section', 'presence');
  box.append(el('h3', null, '릴레이 연결 상태'));
  if (!Array.isArray(view.presence)) {
    box.append(el('p', 'muted', '서버에서 상태를 불러오지 못했습니다.'));
    return box;
  }
  const list = el('ul');
  for (const r of relays) {
    const p = view.presence.find((x) => x.relay === r.id);
    const li = el('li');
    li.dataset.relay = r.id;
    li.textContent = plain(r.name, 64) + ': ' +
        (!p ? '정보 없음' :
              (p.online ? '연결됨' : '연결 끊김') + ' · 마지막 ' + clock(p.lastSeen) + ' · 버전 ' + plain(p.version, 40));
    list.append(li);
  }
  box.append(list, el('p', 'muted', '서버가 알려 준 상태입니다. 위의 기기와 권한은 이 기기가 검증한 값입니다.'));
  return box;
}

// An audit event (account.audit: the fields the relay's audit writes, each optional) as one
// line of text: when, what, who, and the rest as name=value.
const AUDIT_FIRST = ['event', 'via', 'deviceName', 'device', 'channel', 'method', 'outcome'];
const AUDIT_REST = ['sessionId', 'recordingId', 'confirmId', 'argv0', 'profile', 'why', 'reason',
                    'error', 'seq', 'theirs', 'count', 'since'];

export function auditLine(page, ev) {
  const {plain, clock} = page;
  if (!ev || typeof ev !== 'object') return plain(ev, 300);
  const parts = [ev.ts == null ? '-' : clock(ev.ts)];
  for (const k of AUDIT_FIRST) {
    if (ev[k] != null) parts.push(k === 'device' ? '(' + plain(ev[k], 18) + ')' : plain(ev[k], 300));
  }
  for (const k of AUDIT_REST) {
    if (ev[k] != null) parts.push(k + '=' + plain(ev[k], 300));
  }
  return plain(parts.join(' '), 2000);
}

// The relay's audit tail (manage only), each event as one line of text.
function auditBox(page, relay) {
  const {el, button, plain} = page;
  const box = el('div', 'audit');
  box.dataset.relay = relay.id;
  const show = button('감사 기록 보기: ' + plain(relay.name, 64), () => {
    page.request('account.audit', {browser: relay.id, limit: 100}).then((r) => {
      const list = el('ol', 'audit-lines');
      for (const ev of Array.isArray(r.events) ? r.events : []) {
        list.append(el('li', null, auditLine(page, ev)));
      }
      if (!list.firstChild) list.append(el('li', 'muted', '없음'));
      box.replaceChildren(show, list);
    }).catch((e) => page.say('감사 기록을 불러오지 못했습니다. ' + page.errorWithMessage(e), true));
  });
  show.dataset.audit = relay.id;
  box.append(show);
  return box;
}

/** The devices view. */
export async function renderDevices(page, main) {
  const {el, plain} = page;
  const seq = page.routeSeq;
  try {
    let view;
    try {
      view = await page.request('account.members');
    } catch (e) {
      if (e && e.code === 'no_account') {
        if (page.routeSeq !== seq) return;
        if (page.showDevices) {
          page.showDevices(main, null);
          return;
        }
        main.replaceChildren(el('h2', null, '기기'),
                             el('p', 'muted', '이 기기는 Pegboard 계정에 연결되어 있지 않습니다. 터미널에서 pegboard login을 실행한 뒤 ' +
                                                  'Pegboard를 다시 시작하세요.'));
        return;
      }
      throw e;
    }
    if (page.routeSeq !== seq) return;
    const members = Array.isArray(view.members) ? view.members : [];
    const v = {
      me: String(view.me || ''),
      members,
      grants: Array.isArray(view.grants) ? view.grants : [],
      presence: view.presence,
      manages: Array.isArray(view.manages) ? view.manages.map(String) : [],
    };
    const alive = members.filter((m) => m.alive);
    const relays = alive.filter((m) => m.kind === 'relay');
    const devices = alive.filter((m) => m.kind === 'device');
    // Another device's change is not told: read again while shown, not over an edit in
    // progress (a new name being typed, a level picked).
    const again = () => page.every(REFRESH_MS, () => {
      if (document.visibilityState === 'visible' && page.state.view === 'devices' &&
          !page.state.captured && page.state.connected) {
        page.renderUnlessEditing();
      }
    });
    if (page.showDevices) {
      page.showDevices(main, {...v, relays, devices});
      again();
      return;
    }
    const table = el('table', 'members');
    const head = el('tr');
    for (const t of ['이름', '종류', 'ID', 'OS', '추가한 기기', '', '']) head.append(el('th', null, t));
    table.append(head);
    for (const m of members) table.append(memberRow(page, m, v));
    const parts = [
      el('h2', null, '기기'),
      el('p', 'muted', '기기와 권한은 이 기기가 검증한 계정 기록에서 가져옵니다.'),
      table,
      el('h3', null, '권한'),
      grantsTable(page, v, relays, devices),
    ];
    if (!v.manages.length) {
      parts.push(el('p', 'muted', '권한을 변경하려면 릴레이의 관리(manage) 권한이 필요합니다.'));
    }
    parts.push(presenceList(page, v, relays));
    const audits = relays.filter((r) => v.manages.includes(r.id));
    if (audits.length) {
      parts.push(el('h3', null, '릴레이 감사 기록'), ...audits.map((r) => auditBox(page, r)));
    }
    parts.push(el('h3', null, '새 기기'),
               el('p', null, '새 기기에서 pegboard login을 실행하면 짝짓기 코드가 나옵니다. 이 기기의 터미널에서 ' +
                                 'pegboard approve <코드>를 실행해 승인하세요.'));
    main.replaceChildren(...parts);
    again();
  } catch (e) {
    page.failed(main, e, seq);
  }
}
