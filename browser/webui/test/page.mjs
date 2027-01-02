// Opens the page with changed answers and reads what it asked. CSP and Trusted Types refusals
// and page errors are collected: a test that ends with one fails.
import {test as base, expect} from '@playwright/test';

export const test = base.extend({
  mode: async ({}, use, info) => use(info.project.metadata.mode),
  problems: [
    async ({page}, use) => {
      const seen = [];
      page.on('pageerror', (e) => seen.push(`error: ${e.message}`));
      page.on('console', (m) => {
        // (Chromium's own directives, which the other engines do not know.)
        if (m.type() === 'error' && !/^Unrecognized Content-Security-Policy directive/.test(m.text())) seen.push(`console: ${m.text()}`);
      });
      await page.addInitScript(() => {
        window.__violations = [];
        document.addEventListener('securitypolicyviolation', (e) =>
          window.__violations.push(`${e.violatedDirective} ${e.blockedURI} ${e.sample}`),
        );
      });
      await use(seen);
      expect(seen).toEqual([]);
      expect(await page.evaluate(() => window.__violations ?? [])).toEqual([]);
    },
    {auto: true},
  ],
});
export {expect};

/** `setup(world, fx)` runs in the page before its first request (daemon.js). */
export async function open(page, path, setup) {
  if (setup) await page.addInitScript(`window.__setup = ${setup}`);
  // (Not "load": the live screen's next image is always on its way.)
  await page.goto(path, {waitUntil: 'commit'});
  await page.waitForFunction(() => document.body.dataset.ready === 'true');
}

export const asked = (page, method) =>
  page.evaluate((m) => window.__world.asked.filter((a) => a.method === m).map((a) => a.params), method);

/** What waits now, told as the daemon tells it. */
export async function pending(page, setup) {
  await page.evaluate(`(${setup})(window.__world, window.__world.fx)`);
  const before = (await asked(page, 'overview')).length;
  await page.evaluate(() => window.__world.fire('pegboard-changed', ['confirmations']));
  await expect.poll(async () => (await asked(page, 'overview')).length).toBeGreaterThan(before);
}

/** What the menu's link to the requests is called with `n` waiting: a badge tells it beside the
 * views, the older page and a narrow window have it in the words. */
export const requestsLink = (page, mode, n) =>
  page.getByRole('navigation', {name: 'Pegboard'}).getByRole('link', {
    name: !n ? '요청' : mode === 'on' ? `요청 ${n}개 대기 중` : `요청 (${n})`,
    exact: true,
  });

export const card = (page, id) => page.locator(`[data-confirm="${id}"]`);
/** Closes the session of `part` with the mouse: two presses, a second apart, where React draws it. */
export async function closes(part, mode) {
  await part.getByRole('button', {name: '세션 닫기', exact: true}).click();
  if (mode === 'on') await part.getByRole('button', {name: '한 번 더 눌러 닫기', exact: true}).click();
}

export const answer = (card, name) => card.getByRole('button', {name, exact: true});
export const ready = (part) => expect(part).toHaveAttribute('data-ready', 'true');

/** The pointer pressed and released at the middle of `target` as it is now, with no waiting for
 * it to be still or enabled (Playwright's click would wait). */
export async function clickNow(page, target) {
  const b = await target.boundingBox();
  await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2);
}
