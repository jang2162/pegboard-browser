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
});
