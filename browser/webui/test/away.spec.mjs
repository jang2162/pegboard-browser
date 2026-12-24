// Answers that come once the tab is being captured: nothing of them is shown.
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
