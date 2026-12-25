// Answers that come once the tab is being captured, or once the daemon went: nothing of them is
// shown.
import {expect, open, test} from './page.mjs';

// `method` answers `value` only when window.__world.let[method]() is called.
const later = (method, value) => `
  w.let = w.let || {};
  w.answers['${method}'] = () => new Promise((ok) => (w.let['${method}'] = () => ok(${value})));`;
const waits = (page, method) => expect.poll(() => page.evaluate((m) => typeof window.__world.let[m], method)).toBe('function');
// The event, then at once the answer.
const thenLet = async (page, [event, value], method) => {
  await page.evaluate(([e, v, m]) => {
    window.__world.fire(e, v);
    window.__world.let[m]();
  }, [event, value, method]);
  await page.waitForTimeout(300);
};
const CAPTURED = ['pegboard-capture', true];
const CUT = ['pegboard-connection', false];

test('a late error says nothing while the tab is captured, nor after', async ({page}) => {
  await open(page, '/devices', `(w, fx) => {${later('account.audit', "{__error: {code: 'remote_failed', message: 'SECRET of a remote'}}")}}`);
  await page.locator('button[data-audit]').click();
  await waits(page, 'account.audit');
  await thenLet(page, CAPTURED, 'account.audit');
  await expect(page.locator('#captured')).toBeVisible();
  await expect(page.locator('body')).not.toContainText('SECRET');
  await page.evaluate(() => window.__world.fire('pegboard-capture', false));
  await expect(page.locator('button[data-audit]')).toBeVisible();
  await expect(page.locator('body')).not.toContainText('SECRET');
});

for (const [view, path, method, value, words] of [
  ['the open sessions', '/', 'overview', 'fx.overview()', 'shop.example'],
  ['the settings', '/settings', 'settings.sync.get', "{__error: {code: 'timeout', message: ''}}", 'bank.example'],
  ['the recordings', '/recordings', 'recordings.list', "fx.fixtures()['recordings.list']", '가격 조사'],
  ['the past decisions', '/confirmations', 'overview', 'fx.overview()', 'shop.example'],
  ['the devices', '/devices', 'account.members', "fx.fixtures()['account.members']", 'this-mac'],
  ['a remote session', `/remote/r_${'c'.repeat(16)}/s_rmt2abcd`, 'remote.sessions', "fx.fixtures()['remote.sessions']", '재고 확인'],
]) {
  test(`${view}, answered once the daemon went, are not drawn`, async ({page, mode}) => {
    await open(page, path, `(w, fx) => {${later(method, value)}}`);
    await waits(page, method);
    await thenLet(page, CUT, method);
    await expect(page.locator('#banner')).toBeVisible();
    await expect(page.locator('#app')).toHaveText('');
    if (mode === 'off') await expect(page.locator('#status')).toHaveText('데몬 연결 없음');
    else await expect(page.locator('body')).toHaveAttribute('data-connected', 'false');
    // It comes back: the view reads again and shows.
    await page.evaluate((m) => {
      delete window.__world.answers[m];
      window.__world.fire('pegboard-connection', true);
    }, method);
    await expect(page.locator('#app')).toContainText(words);
  });
}

test('a change of the account answered once the daemon went draws nothing', async ({page}) => {
  await open(page, '/devices', `(w, fx) => {${later('account.ungrant', '{}')}}`);
  await expect(page.locator('button[data-change="ungrant"]').first()).toBeEnabled();
  await page.locator('button[data-change="ungrant"]').first().click();
  await waits(page, 'account.ungrant');
  await thenLet(page, CUT, 'account.ungrant');
  await expect(page.locator('#app')).toHaveText('');
});

test('a running recording is shown again when the daemon comes back in the middle of a read', async ({page}) => {
  await open(page, '/recordings/r_aaaaaaaa', `(w) => {
    w.n = 0;
    const model = (n) => ({
      manifest: {recordingId: 'r_aaaaaaaa', sessionName: 'n', startedAt: '2026-12-22T01:12:00Z', endedAt: null},
      actions: Array.from({length: n}, (_, i) => ({seq: i + 1, ts: '2026-12-22T01:12:0' + i + 'Z', command: 'open', args: ['open', 'p' + i]})),
      views: [], incidents: [], tabs: [], tabInfo: [], visits: [], startSeq: 1,
    });
    w.answers['recordings.get'] = () => ++w.n === 2 ? new Promise((ok) => (w.old = () => ok(model(5)))) : model(2);
  }`);
  await expect(page.locator('#app')).toContainText('open p1');
  await expect.poll(() => page.evaluate(() => typeof window.__world.old), {timeout: 6000}).toBe('function');
  await page.evaluate(() => {
    window.__world.fire('pegboard-connection', false);
    window.__world.fire('pegboard-connection', true);
  });
  await expect(page.locator('#app')).toContainText('open p1');
  await page.evaluate(() => window.__world.old());
  await page.waitForTimeout(300);
  await expect(page.locator('#app')).toContainText('open p1');
});

test('a running recording whose read failed once is not emptied by the reads from before', async ({page}) => {
  test.setTimeout(40000);
  await open(page, '/recordings/r_aaaaaaaa', `(w) => {
    w.size = 2;
    const model = (n) => ({
      manifest: {recordingId: 'r_aaaaaaaa', sessionName: 'n', startedAt: '2026-12-22T01:12:00Z', endedAt: null},
      actions: Array.from({length: n}, (_, i) => ({seq: i + 1, ts: '2026-12-22T01:12:0' + i + 'Z', command: 'open', args: ['open', 'p' + i]})),
      views: [], incidents: [], tabs: [], tabInfo: [], visits: [], startSeq: 1,
    });
    w.n = 0;
    // The third read is the one that draws what the second saw: it fails.
    w.answers['recordings.get'] = () => ++w.n === 3 ? {__error: {code: 'timeout', message: ''}} : model(w.size);
  }`);
  await expect(page.locator('#app')).toContainText('open p1');
  for (const size of [3, 4, 5]) {
    await page.evaluate((n) => (window.__world.size = n), size);
    await page.waitForTimeout(4600);
  }
  await expect(page.locator('#app')).toContainText('open p4');
});
