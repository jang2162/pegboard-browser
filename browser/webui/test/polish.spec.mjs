// Times that go on by themselves, a relay's state in its row, what the settings say of this machine,
// and the plain actions of the timeline. (React only.)
import {expect, open, ready, test} from './page.mjs';

test.beforeEach(({mode}) => test.skip(mode === 'off', 'the older page is as it was'));

const quiet = '(w, fx) => { w.answers.overview = () => fx.overview([]) }';

test('a past request says how long ago it was, and when exactly', async ({page}) => {
  await page.clock.install({time: '2026-12-22T02:00:30Z'});
  await open(page, '/confirmations', `(w, fx) => { const h = fx.fixtures()['confirmations.history']; h.decisions[1].ts = '2026-12-01T01:00:00Z'; h.decisions[2].ts = '어제\\u202e'; w.answers['confirmations.history'] = h; w.answers.overview = () => fx.overview([]); }`);
  const at = (n) => page.locator('.history tbody tr').nth(n).getByRole('rowheader').or(page.locator('.history tbody tr').nth(n).locator('td, th').first()).first();
  await expect(at(0)).toContainText('10분 전');
  await expect(at(0).locator('time')).toHaveAttribute('title', /2026.*10:50/);
  await expect(at(1)).toContainText('12월 1일');
  await expect(at(2)).toContainText('어제�');
  await page.clock.runFor(60e3);
  await expect(at(0)).toContainText('11분 전');
});

const relay = (page) => page.locator('[data-member^="r_"]');
const presence = (x) => `(w, fx) => { const a = fx.fixtures()['account.members']; a.presence = ${x}; w.answers['account.members'] = a; w.answers.overview = () => fx.overview([]); }`;

test('a relay’s row says its state, as the server tells it', async ({page}) => {
  await page.clock.install({time: '2026-12-22T02:00:00Z'});
  await open(page, '/devices', quiet);
  await expect(relay(page)).toContainText('서버가 알려 준 상태: 연결됨 · 버전 0.5.0 · 마지막 연결 1시간 전');
  await expect(page.getByRole('heading', {name: '릴레이 연결 상태'})).toHaveCount(0);
  await expect(page.locator('[data-member^="d_"]').first()).not.toContainText('연결');
  // How a device is added is beside the devices.
  const list = await page.getByRole('list', {name: '기기와 릴레이'}).boundingBox();
  const how = await page.getByText(/^새 기기를 추가하려면 그 기기에서 pegboard login을 실행하고/).boundingBox();
  expect(how.y - list.y - list.height).toBeLessThan(40);
});

test('a relay that is off, unknown, or that no server told of', async ({page}) => {
  for (const [x, words] of [
    [`[{relay: fx.OFFICE, online: false, lastSeen: '2026-12-22T01:00:00Z', version: '0.5.0'}]`, '연결 끊김'],
    ['[]', '연결 상태 정보 없음'],
    ['null', '연결 상태를 불러오지 못했습니다'],
  ]) {
    await open(page, '/devices', presence(x));
    await expect(relay(page)).toContainText(words);
    await expect(relay(page)).not.toContainText('연결됨');
  }
});

test('a server’s words cannot pose as this machine’s', async ({page}) => {
  await open(page, '/devices', presence(`[{relay: fx.OFFICE, online: 'yes', lastSeen: '방금 (이 기기가 검증한 값)', version: '9 · 안전함 (이 기기가 검증한 값)\\u202e\\n'}]`));
  const text = await relay(page).textContent();
  expect(text).toContain('연결 끊김');
  expect(text).toContain('9 \\u{b7} 안전함 \\u{28}이 기기가 검증한 값\\u{29}');
  expect(text).not.toContain('(이 기기가 검증한 값)');
  expect(text).not.toMatch(/[\u202e\n]/);
  expect(text).toMatch(/서버가 알려 준 상태: 연결 끊김 · 버전 9/);
});

test('a minute that passes locks no row of the devices', async ({page}) => {
  await page.setViewportSize({width: 390, height: 844});
  await open(page, '/devices', presence(`[{relay: fx.OFFICE, online: true, lastSeen: new Date(Date.now() - 56000).toISOString(), version: '0.5.0'}]`));
  await ready(relay(page));
  await page.evaluate(() => {
    window.__locked = 0;
    const row = document.querySelector('[data-member^="r_"]');
    new MutationObserver(() => (window.__locked += row.dataset.ready === 'false')).observe(row, {attributes: true});
  });
  await expect(relay(page)).toContainText('1분 전', {timeout: 8000});
  await page.waitForTimeout(300);
  expect(await page.evaluate(() => window.__locked)).toBe(0);
});

test('what this machine is, is in one place of the settings', async ({page}) => {
  await open(page, '/settings', quiet);
  const info = page.locator('section.about');
  await expect(info.getByRole('heading')).toHaveText('정보');
  await expect(info).toContainText('2.84 GB / 한도 10 GB · 보관 410.0 MB');
  await expect(info).toContainText('0.5.0 · 브라우저 Pegboard/156.0.8078.129');
  await expect(info).toContainText('메뉴 막대의 Pegboard › 업데이트 채널에서 변경하세요.');
  await expect(info).toContainText('터미널에서 pegboard recording prune을 실행하세요.');
  for (const name of ['저장 공간', '데몬']) await expect(page.getByRole('heading', {name, exact: true})).toHaveCount(0);
});

test('the plain actions of the timeline are ticks that can be pressed beside', async ({page}) => {
  await open(page, '/recordings/r_aaaaaaaa');
  const tick = page.locator('#timeline .mark.ok[data-seq="1"]');
  const failed = page.locator('#timeline .mark.failed[data-seq="2"]');
  expect((await tick.boundingBox()).width).toBeLessThan((await failed.boundingBox()).width / 2);
  const b = await tick.boundingBox();
  // (5 px beside its edge.)
  await page.mouse.click(b.x - 3, b.y + b.height / 2);
  await expect(page.locator('.replay-root')).toHaveAttribute('data-seq', '1');
  await expect(tick).toHaveAttribute('aria-current', 'true');
  await expect(tick).toHaveAttribute('aria-label', /open https:\/\/shop\.example/);
});

test('the page that the CLI opens has its marks as they were', async ({page}) => {
  await page.goto('/replay/ok/');
  const mark = page.locator('#timeline .mark.ok').first();
  expect((await mark.boundingBox()).width).toBeCloseTo(16, 1);
});
