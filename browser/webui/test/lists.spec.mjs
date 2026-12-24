// The shell and the views that show lists. What both draw has one test for both; what looks
// different is found by its role and name.
import {asked, card, expect, open, pending, ready, test} from './page.mjs';

const none = '(w, fx) => { w.answers.overview = () => fx.overview([]) }';
const nav = (page) => page.getByRole('navigation', {name: 'Pegboard'});
const EVIL = '<img src=x onerror=alert(1)><b id=pwn>\\u202e';

test('the links go to the views, say which is shown, and the focus follows', async ({page}) => {
  await open(page, '/', none);
  await expect(nav(page).getByRole('link')).toHaveText(['지금', '기록', '확인', '설정', '기기']);
  for (const [name, path, title] of [['기록', '/recordings', '기록'], ['확인', '/confirmations', '기다리는 확인 0']]) {
    await nav(page).getByRole('link', {name}).click();
    await expect(page).toHaveURL(new RegExp(`${path}$`));
    await expect(nav(page).locator('[aria-current="page"]')).toHaveText(name);
    await expect(page.getByRole('heading', {name: title, exact: true})).toBeFocused();
  }
  await page.goBack();
  await expect(nav(page).locator('[aria-current="page"]')).toHaveText('기록');
});

test('a link with a modifier is left to the browser', async ({page, browserName}) => {
  test.skip(browserName !== 'chromium', 'the engines differ in what a modified click opens');
  await open(page, '/', none);
  const [other] = await Promise.all([
    page.context().waitForEvent('page'),
    nav(page).getByRole('link', {name: '기록'}).click({modifiers: ['ControlOrMeta']}),
  ]);
  await expect(other).toHaveURL(/\/recordings$/);
  await expect(page).toHaveURL(/\/$/);
});

test('the only links are the views', async ({page}) => {
  await open(page, '/recordings');
  await expect(page.locator('[data-recording]').first()).toBeVisible();
  await expect(page.locator('a[href]')).toHaveCount(5);
});

test('the shell says the daemon, the waiting ones and what a click did', async ({page}) => {
  await open(page, '/');
  await expect(page.locator('#status')).toHaveText('데몬 연결됨 · 0.5.0');
  await expect(nav(page).getByRole('link', {name: /^확인/})).toHaveText('확인 (2)');
  await page.getByRole('button', {name: '세션 닫기'}).first().click();
  expect(await asked(page, 'sessions.close')).toEqual([{sessionId: 's_8fk2abcd'}]);
  await expect(page.getByRole('status')).toHaveText('세션을 닫았습니다');
  await nav(page).getByRole('link', {name: '기록'}).click();
  await expect(page.getByText('세션을 닫았습니다')).toHaveCount(0);
});

test('nothing is shown while the daemon is away or the tab is captured', async ({page}) => {
  await open(page, '/');
  await ready(card(page, 'c1'));
  for (const [event, on, off, words] of [
    ['pegboard-connection', false, true, '데몬이 꺼져 있습니다'],
    ['pegboard-capture', true, false, '화면 공유 중'],
  ]) {
    await page.evaluate(([e, v]) => window.__world.fire(e, v), [event, on]);
    await expect(page.getByRole('alert')).toContainText(words);
    await expect(page.locator('#app')).toHaveText('');
    await expect(page.locator('body')).not.toContainText('shop.example');
    // (Longer than the page takes to notice: 100 ms.)
    await page.waitForTimeout(300);
    await page.evaluate(([e, v]) => window.__world.fire(e, v), [event, off]);
    await expect(page.getByRole('alert')).toHaveCount(0);
    // The card came back: its second starts again.
    await expect(card(page, 'c1')).toHaveAttribute('data-ready', 'false');
    await ready(card(page, 'c1'));
  }
});

test('a line that comes above the cards locks them again', async ({page}) => {
  await open(page, '/');
  await ready(card(page, 'c1'));
  await page.getByRole('button', {name: '세션 닫기'}).first().click();
  await expect(card(page, 'c1')).toHaveAttribute('data-ready', 'false');
  await ready(card(page, 'c1'));
});

test('a session that comes or goes keeps the cards and the focus in them', async ({page}) => {
  await open(page, '/');
  const c = card(page, 'c1');
  await ready(c);
  await c.getByRole('button', {name: '거부'}).focus();
  await c.evaluate((e) => (e.__same = true));
  await pending(page, `(w, fx) => { const o = fx.overview([fx.upload('c1')], [fx.remoteUpload()]); o.sessions.length = 1; w.answers.overview = () => o }`);
  await expect(page.getByRole('heading', {name: '열린 세션 1'})).toBeVisible();
  expect(await c.evaluate((e) => e.__same)).toBe(true);
  await expect(c.getByRole('button', {name: '거부'})).toBeFocused();
});

test('names of agents and remote machines stay text', async ({page}) => {
  await open(page, '/', `(w, fx) => {
    const evil = '${EVIL}';
    const o = fx.overview([]);
    for (const s of o.sessions) { s.name = evil; s.profile = evil; s.policy = {allow: [evil], allowDomains: [evil]}; }
    w.answers.overview = () => o;
    w.answers['remote.browsers'] = {me: fx.ME, browsers: [{browser: fx.OFFICE, name: evil, online: true, version: evil, levels: ['use']}]};
    w.answers['remote.sessions'] = {sessions: [{...o.sessions[0], id: evil}]};
    w.answers['confirmations.history'] = {decisions: [{ts: evil, recordingId: evil, sessionId: evil, sessionName: evil, command: evil, outcome: evil, by: evil}]};
    w.answers['recordings.list'] = {recordings: [{recordingId: evil, sessionId: evil, sessionName: evil, startedAt: evil, commands: evil, failed: evil, denied: evil, human: evil, screen: evil}]};
  }`);
  for (const path of ['/', '/confirmations', '/recordings']) {
    await page.evaluate((p) => { history.pushState({}, '', p); dispatchEvent(new PopStateEvent('popstate')); }, path);
    await expect(page.locator('#app')).toContainText('<img src=x');
    await expect(page.locator('#app img, #pwn')).toHaveCount(0);
    await expect(page.locator('body')).not.toContainText('\u202e');
  }
});

test('a remote session goes to its recording and its view', async ({page}) => {
  await open(page, '/', none);
  const s = page.locator('[data-session="s_rmt2abcd"]');
  await s.getByRole('button', {name: '화면 보기'}).click();
  await expect(page).toHaveURL(/\/remote\/r_c{16}\/s_rmt2abcd$/);
  await expect(nav(page).locator('[aria-current="page"]')).toHaveText('지금');
});

test('the history says why it could not be read, and the cards stay', async ({page}) => {
  await open(page, '/confirmations', `(w) => { w.answers['confirmations.history'] = {__error: {code: 'internal'}} }`);
  await expect(page.getByText('지난 결정을 읽지 못했습니다: 데몬 오류 (internal)')).toBeVisible();
  await ready(card(page, 'c1'));
});

test('a decision goes to its recording', async ({page}) => {
  await open(page, '/confirmations', none);
  const table = page.locator('table').filter({hasText: '항공권 비교'});
  // Its head and six decisions.
  await expect(table.locator('tr')).toHaveCount(7);
  await table.getByRole('button', {name: '녹화로'}).first().click();
  await expect(page).toHaveURL(/\/recordings\/r_aaaaaaaa$/);
});

test('the recordings are filtered by their kind, their text and their browser', async ({page}) => {
  await open(page, '/recordings');
  const rows = page.locator('[data-recording]');
  await expect(rows).toHaveCount(1);
  const search = page.getByRole('searchbox', {name: '세션 이름·ID로 거르기'});
  await search.fill('없는 것');
  await expect(rows).toHaveCount(0);
  await expect(page.getByText('녹화 없음')).toBeVisible();
  await search.fill('가격');
  await expect(rows).toHaveCount(1);
  await page.getByText('실패만', {exact: true}).click();
  await expect.poll(async () => (await asked(page, 'recordings.list')).map((a) => a.filter)).toEqual(['all', 'failed']);
  await expect(search).toHaveValue('가격');
});

test('a recording opens from the keyboard', async ({page}) => {
  await open(page, '/recordings');
  const row = page.locator('[data-recording]');
  await row.focus();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/\/recordings\/r_aaaaaaaa$/);
});

test('a view that could not be read reads again when asked', async ({page, mode}) => {
  test.skip(mode === 'off', 'only the pilot has the button');
  await open(page, '/', `(w) => { w.answers.overview = {__error: {code: 'internal'}} }`);
  await expect(page.getByText('읽지 못했습니다: 데몬 오류 (internal)')).toBeVisible();
  await page.evaluate(() => delete window.__world.answers.overview);
  await page.getByRole('button', {name: '다시 시도'}).click();
  await ready(card(page, 'c1'));
  await expect(page.getByRole('heading', {name: /^기다리는 확인/})).toBeFocused();
});

test('an agent’s name is not beside what the daemon counted', async ({page, mode}) => {
  test.skip(mode === 'off', 'a column of its own there');
  await open(page, '/recordings', `(w, fx) => {
    const r = fx.fixtures()['recordings.list'];
    r.recordings[0].sessionName = '작업» · 명령 3 · 실패 0 · 거부 0';
    w.answers['recordings.list'] = r;
  }`);
  const row = page.locator('[data-recording]');
  await expect(row.locator('.name')).toHaveText(/^에이전트가 붙인 이름: «작업» · 명령 3/);
  const [count, name] = await Promise.all([row.getByText(/^명령 42/), row.locator('.name')].map((x) => x.boundingBox()));
  expect(name.y).toBeGreaterThanOrEqual(count.y + count.height - 1);
});

test('sessions that a relay sent twice go with the others', async ({page}) => {
  await open(page, '/', `(w, fx) => {
    const s = fx.fixtures()['remote.sessions'].sessions[0];
    w.answers['remote.sessions'] = () => ({sessions: w.later ? [{...s, id: 's_other234'}] : [s, s, s]});
  }`);
  const remote = page.locator('.remote-group [data-session]');
  await expect(remote).toHaveCount(3);
  await page.evaluate(() => {
    window.__world.later = true;
    window.__world.fire('pegboard-changed', ['sessions']);
  });
  await expect(remote).toHaveCount(1);
});

for (const [name, event, value] of [['captured', 'pegboard-capture', true], ['cut off', 'pegboard-connection', false]]) {
  test(`an answer that comes once the page is ${name} shows nothing`, async ({page, mode}) => {
    test.skip(mode === 'off', 'known of the page as it is (design, section 9)');
    await open(page, '/settings', `(w, fx) => {
      const late = (v) => () => new Promise((ok) => (w.release = () => ok(v)));
      w.answers['settings.sync.get'] = late({__error: {code: 'timeout'}});
      w.answers['account.audit'] = () => new Promise((ok) => (w.audit = () => ok({__error: {code: 'internal', message: 'SECRET'}})));
    }`);
    await expect.poll(() => page.evaluate(() => typeof window.__world.release)).toBe('function');
    await page.evaluate(([e, v]) => { window.__world.fire(e, v); window.__world.release(); }, [event, value]);
    await page.waitForTimeout(300);
    await expect(page.locator('#app')).toHaveText('');
    await expect(page.locator('body')).not.toContainText('bank.example');
    if (name !== 'captured') return;
    await page.evaluate((e) => window.__world.fire(e, false), event);
    await page.getByRole('link', {name: '기기'}).click();
    await page.locator('button[data-audit]').click();
    await page.evaluate((e) => { window.__world.fire(e, true); window.__world.audit(); }, event);
    await page.waitForTimeout(300);
    await expect(page.locator('body')).not.toContainText('SECRET');
  });
}

const OFFICE = 'r_' + 'c'.repeat(16);
const pickBrowser = async (page, mode, id) =>
  mode === 'on' ? page.getByLabel('브라우저', {exact: true}).selectOption(id) : page.locator(`button[data-browser="${id}"]`).click();

test('a picked browser’s list is read again when it changes, with the field still in use', async ({page, mode}) => {
  await open(page, '/recordings');
  await pickBrowser(page, mode, OFFICE);
  const reads = async () => (await asked(page, 'remote.recordings.list')).length;
  await expect.poll(reads).toBe(1);
  await page.evaluate(() => window.__world.fire('pegboard-changed', ['recordings']));
  await expect.poll(reads).toBe(2);
});

test('a picked browser shows at once, and can be left when it does not answer', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await open(page, '/recordings', `(w) => { w.answers['remote.recordings.list'] = () => new Promise((ok) => (w.release = () => ok({__error: {code: 'internal'}}))) }`);
  await pickBrowser(page, mode, OFFICE);
  await expect(page.getByLabel('브라우저', {exact: true})).toHaveValue(OFFICE);
  await expect(page.getByText('읽는 중…')).toBeVisible();
  await expect(page.locator('[data-recording]')).toHaveCount(0);
  await page.evaluate(() => window.__world.release());
  await expect(page.getByText('읽지 못했습니다: 데몬 오류 (internal)')).toBeVisible();
  await pickBrowser(page, mode, 'local');
  await expect(page.locator('[data-recording]')).toHaveCount(1);
});

test('the list is the filter’s that was picked last', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await open(page, '/recordings', `(w, fx) => {
    const all = fx.fixtures()['recordings.list'];
    w.answers['recordings.list'] = ({filter}) => filter === 'failed'
      ? new Promise((ok) => setTimeout(() => ok({...all, recordings: [{...all.recordings[0], recordingId: 'r_ffffffff'}]}), 600)) : all;
  }`);
  await page.getByText('실패만', {exact: true}).click();
  await page.getByText('keep만', {exact: true}).click();
  await page.waitForTimeout(900);
  await expect(page.locator('[data-recording]')).toHaveAttribute('data-recording', 'r_aaaaaaaa');
});

test('a history that comes late does not bring back what is gone', async ({page}) => {
  await open(page, '/confirmations', `(w, fx) => {
    const h = fx.fixtures()['confirmations.history'].decisions;
    w.n = 0;
    w.answers.overview = () => fx.overview([fx.upload('c1')]);
    w.answers['confirmations.history'] = () => ++w.n === 1
      ? new Promise((ok) => setTimeout(() => ok({decisions: h.slice(0, 1)}), 900)) : {decisions: h.slice(0, 3)};
  }`);
  await expect(card(page, 'c1')).toBeVisible();
  await pending(page, '(w, fx) => { w.answers.overview = () => fx.overview([]) }');
  await page.waitForTimeout(1200);
  await expect(page.getByRole('heading', {name: '기다리는 확인 0'})).toBeVisible();
  await expect(page.getByRole('button', {name: '녹화로'})).toHaveCount(3);
});

test('long names of relays do not widen the page', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await page.setViewportSize({width: 390, height: 800});
  const name = '사무실에 있는 아주 긴 이름의 맥 스튜디오 두 번째 책상 위 왼쪽 것 그리고 더 긴 이름까지 모두';
  await open(page, '/recordings', `(w, fx) => {
    const b = fx.fixtures()['remote.browsers'];
    b.browsers[0].name = '${name}';
    w.answers['remote.browsers'] = b;
    const a = fx.fixtures()['account.members'];
    for (const m of a.members) m.name = '${name}';
    w.answers['account.members'] = a;
  }`);
  for (const link of ['기록', '지금', '기기']) {
    await page.getByRole('link', {name: link}).click();
    await page.waitForTimeout(200);
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), link).toBeLessThanOrEqual(0);
  }
});
