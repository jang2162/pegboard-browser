// What the page tells a person who looks elsewhere in it, and what it leaves alone while the
// agents go on: the waiting requests on every view, the focus, a running recording.
import {answer, asked, card, clickNow, closes, expect, open, pending, ready, requestsLink, test} from './page.mjs';

const none = '(w, fx) => { w.answers.overview = () => fx.overview([]) }';
const comes = (page, setup) =>
  page.evaluate(`(${setup})(window.__world, window.__world.fx); window.__world.fire('pegboard-changed', ['confirmations'])`);
const OFFICE = 'r_' + 'c'.repeat(16);

for (const path of ['/recordings', '/recordings/r_aaaaaaaa', '/settings', '/devices', `/remote/${OFFICE}/s_rmt2abcd`]) {
  test(`a request that comes while ${path} is shown is counted in the menu`, async ({page, mode}) => {
    await open(page, path, none);
    await expect(page.getByRole('heading').first()).toBeVisible();
    await expect(requestsLink(page, mode, 0)).toBeVisible();
    await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload()]) }');
    await expect(requestsLink(page, mode, 1)).toBeVisible();
    await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([]) }');
    await expect(requestsLink(page, mode, 0)).toBeVisible();
  });
}

test('a request that waited before the page was opened is counted on every view', async ({page, mode}) => {
  await open(page, '/recordings');
  await expect(requestsLink(page, mode, 2)).toBeVisible();
});

test('the count changes under an edit of the settings and takes nothing of it', async ({page, mode}) => {
  await open(page, '/settings', none);
  const days = page.getByLabel('보존 기간(일)').first();
  await days.fill('30');
  await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload()]) }');
  await expect(requestsLink(page, mode, 1)).toBeVisible();
  await expect(days).toHaveValue('30');
  await expect(days).toBeFocused();
});

test('a request that comes is said to a screen reader, and one that goes is not', async ({page, mode}) => {
  test.skip(mode === 'off', 'only the React shell says it');
  await open(page, '/recordings', none);
  const said = page.locator('#waiting-said');
  await expect(said).toHaveAttribute('aria-live', 'polite');
  await expect(said).toHaveText('');
  await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c1")]) }');
  await expect(said).toHaveText('새 요청이 있습니다. 대기 중인 요청 1');
  await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c1"), fx.cookies("c2")]) }');
  await expect(said).toHaveText('새 요청이 있습니다. 대기 중인 요청 2');
  await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c1")]) }');
  await expect(said).toHaveText('');
  // Nothing of the page is said where a capture hears it.
  await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c1"), fx.cookies("c2")]) }');
  await expect(said).toHaveText('새 요청이 있습니다. 대기 중인 요청 2');
  await page.evaluate(() => window.__world.fire('pegboard-capture', true));
  await expect(said).toHaveText('');
});

const focused = (page) => page.evaluate(() => document.activeElement.tagName);
const answered = `(w, fx) => {
  w.list = [fx.upload('c1'), fx.cookies('c2')];
  w.answers.overview = () => fx.overview(w.list);
  w.answers['confirmations.respond'] = ({confirmId}) => {
    w.list = w.list.filter((c) => c.confirmId !== confirmId);
    setTimeout(() => w.fire('pegboard-changed', ['confirmations']), 50);
  };
}`;

for (const path of ['/', '/confirmations']) {
  test(`after an answer from the keyboard on ${path} the focus is at the view's title, not lost`, async ({page, mode}) => {
    test.skip(mode === 'off', 'known of the page as it is');
    await open(page, path, answered);
    for (const id of ['c1', 'c2']) {
      await ready(card(page, id));
      await answer(card(page, id), '거부').focus();
      await page.keyboard.press('Enter');
      await expect(card(page, id)).toHaveCount(0);
      // (Longer than the page takes to notice that the cards moved.)
      await page.waitForTimeout(400);
      expect(await focused(page)).toBe('H2');
    }
    expect((await asked(page, 'confirmations.respond')).map((a) => a.confirmId)).toEqual(['c1', 'c2']);
  });
}

test('an answer that failed leaves the focus in the view', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await open(page, '/', `(w, fx) => { w.answers.overview = () => fx.overview([fx.upload('c1')]); w.answers['confirmations.respond'] = {__error: {code: 'timeout'}} }`);
  await ready(card(page, 'c1'));
  await answer(card(page, 'c1'), '거부').focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('#notice')).toBeVisible();
  await page.waitForTimeout(400);
  expect(await focused(page)).toBe('H2');
});

test('an answer from the mouse low on the page does not scroll it away', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await page.setViewportSize({width: 1100, height: 500});
  await open(page, '/', `(w, fx) => { w.answers.overview = () => fx.overview([1, 2, 3, 4].map((n) => fx.upload('c' + n))) }`);
  const c = card(page, 'c4');
  await c.scrollIntoViewIfNeeded();
  await ready(c);
  const before = await page.evaluate(() => scrollY);
  expect(before).toBeGreaterThan(200);
  await answer(c, '거부').click();
  await page.waitForTimeout(300);
  expect(Math.abs((await page.evaluate(() => scrollY)) - before)).toBeLessThan(80);
});

test('closing a session from the keyboard does not lose the focus', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await open(page, '/', `(w, fx) => {
    w.gone = 0;
    w.answers.overview = () => { const o = fx.overview([]); return {...o, sessions: o.sessions.slice(w.gone)}; };
    w.answers['sessions.close'] = () => { w.gone++; setTimeout(() => w.fire('pegboard-changed', ['sessions']), 50); };
  }`);
  for (const left of [1, 0]) {
    const first = page.locator('[data-session]:not([data-remote])').first();
    const close = first.getByRole('button', {name: '세션 닫기'});
    await expect(close).toBeEnabled();
    await close.focus();
    await page.keyboard.press('Enter');
    // The same button asks for the second press, and has the focus for it once it takes one.
    await expect(first.getByRole('button', {name: '한 번 더 눌러 닫기'})).toBeFocused();
    await expect(first.getByRole('button', {name: '한 번 더 눌러 닫기'})).toBeEnabled();
    await page.keyboard.press('Enter');
    await expect(page.locator('[data-session]:not([data-remote])')).toHaveCount(left);
    await page.waitForTimeout(400);
    expect(await focused(page)).toBe('H2');
  }
});

test('a session’s close button that a request moved takes no press for a second', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await open(page, '/', none);
  const close = page.locator('[data-session="s_8fk2abcd"]').getByRole('button', {name: '세션 닫기'});
  await expect(close).toBeEnabled();
  const before = await close.boundingBox();
  await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.cookies("c2")]) }');
  await expect(card(page, 'c2')).toBeVisible();
  expect((await close.boundingBox()).y).toBeGreaterThan(before.y + 100);
  await clickNow(page, close);
  expect(await asked(page, 'sessions.close')).toEqual([]);
  await expect(close).toBeEnabled();
  await closes(page.locator('[data-session="s_8fk2abcd"]'), mode);
  expect(await asked(page, 'sessions.close')).toEqual([{sessionId: 's_8fk2abcd'}]);
});
