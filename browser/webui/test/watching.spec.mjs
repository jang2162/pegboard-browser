// What the page tells a person who looks elsewhere in it, and what it leaves alone while the
// agents go on: the waiting requests on every view, the focus, a running recording.
import {answer, asked, card, clickNow, expect, open, pending, ready, test} from './page.mjs';

const none = '(w, fx) => { w.answers.overview = () => fx.overview([]) }';
const nav = (page) => page.getByRole('navigation', {name: 'Pegboard'});
const comes = (page, setup) =>
  page.evaluate(`(${setup})(window.__world, window.__world.fx); window.__world.fire('pegboard-changed', ['confirmations'])`);
const OFFICE = 'r_' + 'c'.repeat(16);

for (const path of ['/recordings', '/recordings/r_aaaaaaaa', '/settings', '/devices', `/remote/${OFFICE}/s_rmt2abcd`]) {
  test(`a request that comes while ${path} is shown is counted in the menu`, async ({page}) => {
    await open(page, path, none);
    await expect(page.getByRole('heading').first()).toBeVisible();
    await expect(nav(page).getByRole('link', {name: /^요청/})).toHaveText('요청');
    await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload()]) }');
    await expect(nav(page).getByRole('link', {name: /^요청/})).toHaveText('요청 (1)');
    await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([]) }');
    await expect(nav(page).getByRole('link', {name: /^요청/})).toHaveText('요청');
  });
}

test('a request that waited before the page was opened is counted on every view', async ({page}) => {
  await open(page, '/recordings');
  await expect(nav(page).getByRole('link', {name: /^요청/})).toHaveText('요청 (2)');
});

test('the count changes under an edit of the settings and takes nothing of it', async ({page}) => {
  await open(page, '/settings', none);
  const days = page.getByLabel('보존 기간(일)').first();
  await days.fill('30');
  await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload()]) }');
  await expect(nav(page).getByRole('link', {name: /^요청/})).toHaveText('요청 (1)');
  await expect(days).toHaveValue('30');
  await expect(days).toBeFocused();
});
