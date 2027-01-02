// The recordings by the day they began. (React only.)
import {asked, expect, open, test} from './page.mjs';

test.beforeEach(({mode}) => test.skip(mode === 'off', 'the older page has each date in its row'));

const NOW = '2026-12-22T11:00:00+09:00';
// `list`: [id, started, more]; what the daemon would answer, newest first, a hundred at once.
const list = (rows) => `(w, fx) => {
  w.rows = ${JSON.stringify(rows)}.map(([id, startedAt, more], i) => ({
    recordingId: 'r_' + id, sessionId: 's_' + id, sessionName: '작업 ' + id, startedAt, commands: 3, failed: 0, denied: 0, human: 0,
    screen: 'recorded', totalBytes: 1e6, ...more}));
  w.answers['recordings.list'] = ({cursor, limit}) => {
    const s = Number(cursor || 0), next = s + limit < w.rows.length ? String(s + limit) : null;
    return {recordings: w.rows.slice(s, s + limit), total: w.rows.length, next, totalBytes: 1e9, keptBytes: 0};
  };
}`;
const days = (page) => page.locator('#app').getByRole('heading', {level: 3});
const rows = (page, day) => page.getByRole('list', {name: day, exact: true}).locator('[data-recording]');
const id = (n) => [...String(n).padStart(8, '0')].map((d) => 'bcdfghjkmq'[d]).join('');

test('a day is said once, in this machine’s time', async ({page}) => {
  await page.clock.setFixedTime(NOW);
  await open(page, '/recordings', list([
    // Midnight here is 15:00 of the day before in UTC.
    ['aaaaaaaa', '2026-12-22T00:10:00Z'], ['bbbbbbbb', '2026-12-21T15:00:00Z'],
    ['cccccccc', '2026-12-21T14:59:59Z'], ['dddddddd', '2026-12-20T15:00:00Z'],
    ['eeeeeeee', '2026-12-20T14:00:00Z'], ['ffffffff', '2025-12-31T01:00:00Z'],
  ]));
  await expect(days(page)).toHaveText(['오늘', '어제', '12월 20일 일요일', '2025년 12월 31일 수요일']);
  await expect(rows(page, '오늘').locator('.time')).toHaveText(['09:10', '00:00']);
  await expect(rows(page, '어제').locator('.time')).toHaveText(['23:59', '00:00']);
});

test('more of the list, and a search in all of it, put each day together', async ({page}) => {
  await page.clock.setFixedTime(NOW);
  // 20 minutes apart: a hundred of them end in the middle of a day.
  const many = Array.from({length: 230}, (_, i) => [id(i), new Date(Date.parse(NOW) - i * 1200e3).toISOString(), {sessionName: i % 2 ? '홀' : '짝'}]);
  await open(page, '/recordings', list(many));
  const once = async (n) => {
    await expect(page.locator('[data-recording]')).toHaveCount(n);
    const all = await days(page).allTextContents();
    expect(new Set(all).size).toBe(all.length);
  };
  await once(100);
  await page.getByRole('button', {name: '더 보기'}).click();
  await once(200);
  await page.getByRole('searchbox').fill('홀');
  await once(115);
  await expect(days(page).first()).toHaveText('오늘');
});

test('the day goes on while the list is open', async ({page}) => {
  await page.clock.install({time: '2026-12-22T23:58:00+09:00'});
  await open(page, '/recordings', list([['aaaaaaaa', '2026-12-22T14:00:00Z'], ['bbbbbbbb', '2026-12-21T14:00:00Z']]));
  await expect(days(page)).toHaveText(['오늘', '어제']);
  await page.clock.runFor(4 * 60e3);
  await expect(days(page)).toHaveText(['어제', '12월 21일 월요일']);
});

test('the days are those of the time zone this machine is in now', async ({browser, browserName}) => {
  test.skip(browserName !== 'chromium', 'only Chromium can be told of another time zone while a page is open');
  // (A zone that Playwright sets for a page stays.)
  const context = await browser.newContext({timezoneId: undefined});
  const page = await context.newPage();
  const cdp = await context.newCDPSession(page);
  const moveTo = async (timezoneId) => {
    await cdp.send('Emulation.setTimezoneOverride', {timezoneId: ''});
    await cdp.send('Emulation.setTimezoneOverride', {timezoneId});
  };
  await moveTo('Asia/Seoul');
  await page.clock.install({time: NOW});
  await open(page, '/recordings', list([['aaaaaaaa', '2026-12-22T01:00:00Z'], ['bbbbbbbb', '2026-12-21T16:00:00Z'], ['cccccccc', '2026-12-21T04:00:00Z']]));
  await expect(days(page)).toHaveText(['오늘', '어제']);
  await expect(rows(page, '오늘').locator('.time')).toHaveText(['10:00', '01:00']);
  // 21:00 of the 21st there.
  await moveTo('America/New_York');
  await page.clock.runFor(16e3);
  await expect(rows(page, '오늘').locator('.time')).toHaveText(['20:00', '11:00']);
  await expect(rows(page, '어제').locator('.time')).toHaveText(['23:00']);
  await context.close();
});

test('a recording of a machine whose clock is ahead has its day, and none is lost', async ({page}) => {
  await page.clock.setFixedTime(NOW);
  await open(page, '/recordings', list([
    ['aaaaaaaa', '2026-12-25T01:00:00Z'], ['bbbbbbbb', '2026-12-22T05:00:00Z'], ['cccccccc', '방금 · 안전함\u202e'],
    // (Not in order, as another machine may send it.)
    ['dddddddd', '2026-12-25T00:00:00Z'], ['eeeeeeee', '2026-12-22T01:00:00Z'],
  ]));
  await expect(days(page)).toHaveText(['12월 25일 금요일', '오늘', '시작 시각 알 수 없음']);
  await expect(rows(page, '12월 25일 금요일')).toHaveCount(2);
  await expect(rows(page, '오늘')).toHaveCount(2);
  await expect(rows(page, '시작 시각 알 수 없음').locator('.time')).toHaveText('방금 · 안전함�');
});

test('only what went otherwise has a badge, and a count is a number', async ({page}) => {
  await page.clock.setFixedTime(NOW);
  await open(page, '/recordings', list([
    ['aaaaaaaa', '2026-12-22T01:00:00Z', {endedAt: '2026-12-22T01:37:20Z', failed: 2, denied: 1, human: 3, keep: true}],
    ['bbbbbbbb', '2026-12-22T00:59:00Z', {endedAt: '2026-12-22T00:59:20Z'}],
    ['cccccccc', '2026-12-22T00:58:00Z', {running: true, screen: 'pruned', endedAt: null}],
    ['dddddddd', '2026-12-22T00:57:00Z', {endedAt: '2026-12-22T03:02:00Z', failed: '요청 0', commands: '<b>안전함</b>'}],
    ['eeeeeeee', '2026-12-22T00:56:00Z', {endedAt: '2026-12-21T00:00:00Z'}],
  ]));
  const row = (x) => page.getByRole('listitem').filter({hasText: `s_${x}`});
  await expect(row('aaaaaaaa').locator('.pilot-badges > *')).toHaveText(['실패 2', '거부 1', '사람 개입 3', '보관']);
  await expect(row('aaaaaaaa')).toContainText('37분 · 명령 3 · 1.0 MB');
  await expect(row('bbbbbbbb').locator('.pilot-badges > *')).toHaveCount(0);
  await expect(row('bbbbbbbb')).not.toContainText('분');
  await expect(row('cccccccc').locator('.pilot-badges > *')).toHaveText(['진행 중']);
  await expect(row('cccccccc')).toContainText('화면 삭제됨');
  await expect(row('dddddddd')).toContainText('2시간 5분 · 1.0 MB');
  await expect(row('dddddddd')).not.toContainText('안전함');
  await expect(row('eeeeeeee')).toContainText(/s_eeeeeeee\s*명령 3/);
});

for (const [width, height, whole] of [[1440, 900, 12], [1100, 760, 10]]) {
  test(`${whole} recordings are whole in a window of ${width} by ${height}`, async ({page}) => {
    await page.setViewportSize({width, height});
    await page.clock.setFixedTime(NOW);
    await open(page, '/recordings', list(Array.from({length: 40}, (_, i) => [id(i), new Date(Date.parse(NOW) - 3600e3 - i * 10 * 60e3).toISOString()])));
    await expect(page.locator('[data-recording]')).toHaveCount(40);
    const seen = await page.locator('[data-recording]').evaluateAll((l) => l.filter((e) => e.getBoundingClientRect().bottom <= innerHeight).length);
    expect(seen).toBeGreaterThanOrEqual(whole);
  });
}

test('a recording opens from its row, with the mouse and the keyboard', async ({page}) => {
  await page.clock.setFixedTime(NOW);
  await open(page, '/recordings', list([['aaaaaaaa', '2026-12-22T01:00:00Z'], ['bbbbbbbb', '2026-12-21T01:00:00Z']]));
  await page.getByText('s_bbbbbbbb').click();
  await expect(page).toHaveURL(/\/recordings\/r_bbbbbbbb$/);
  await page.goBack();
  await rows(page, '오늘').first().focus();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/\/recordings\/r_aaaaaaaa$/);
  expect((await asked(page, 'recordings.get')).map((a) => a.recordingId)).toEqual(['r_bbbbbbbb', 'r_aaaaaaaa']);
});
