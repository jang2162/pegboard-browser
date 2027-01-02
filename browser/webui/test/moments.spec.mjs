// A recording opened at a moment of it: the last action of one that runs, or the action a past
// request was about. (React only.)
import {expect, open, test} from './page.mjs';

test.beforeEach(({mode}) => test.skip(mode === 'off', 'the older page opens a recording at its first incident'));

const ID = 'r_aaaaaaaa';
// A recording that runs; `grows()` adds an action to it.
const RUNS = `(w, fx) => {
  w.rec = fx.model(); w.rec.manifest.endedAt = null;
  w.answers.overview = () => fx.overview([]);
  w.answers['recordings.get'] = () => w.rec;
}`;
const grows = (page) =>
  page.evaluate(() => {
    const m = window.__world.rec;
    const seq = m.actions.length + 1;
    const ts = new Date(Date.parse(m.actions.at(-1).ts) + 5000).toISOString();
    m.actions.push({seq, ts, kind: 'command', command: 'click', args: ['click', `#n${seq}`], targetId: '1'.repeat(32)});
    m.views.push({...m.views[0], seq});
    return seq;
  });
const shown = (page, seq) => expect(page.locator('.replay-root')).toHaveAttribute('data-seq', String(seq), {timeout: 6000});
const follow = (page) => page.getByRole('button', {name: '마지막 동작 따라가기'});
const step = (page, seq) => page.locator(`[aria-label="동작 목록"] [data-seq="${seq}"]`);

test('the recording of an open session opens at its last action and follows', async ({page}) => {
  await open(page, '/', RUNS);
  await page.locator('[data-session="s_8fk2abcd"]').getByRole('button', {name: '녹화 보기'}).click();
  await expect(page).toHaveURL(new RegExp(`/recordings/${ID}\\?at=end$`));
  await shown(page, 11);
  await expect(follow(page)).toHaveAttribute('aria-pressed', 'true');
  await shown(page, await grows(page));
  await shown(page, await grows(page));
  // The one shown is in sight in the list, without the page being scrolled.
  await expect(step(page, 13)).toBeInViewport({ratio: 1});
  expect(await page.evaluate(() => scrollY)).toBe(0);
});

test('another action chosen ends the following, the same one or its other side does not', async ({page}) => {
  await open(page, `/recordings/${ID}?at=end`, RUNS);
  await shown(page, 11);
  await step(page, 11).click();
  await page.keyboard.press('ArrowRight');
  await page.getByRole('button', {name: '동작 후'}).click();
  await expect(follow(page)).toHaveAttribute('aria-pressed', 'true');
  await shown(page, await grows(page));
  await expect(page.getByRole('button', {name: '동작 후'})).toHaveAttribute('aria-pressed', 'true');

  await page.keyboard.press('ArrowLeft');
  await expect(follow(page)).toHaveAttribute('aria-pressed', 'false');
  await shown(page, 11);
  await grows(page);
  await expect(step(page, 13)).toBeVisible({timeout: 6000});
  await shown(page, 11);

  // Turned on again, it goes to the last.
  await follow(page).click();
  await shown(page, 13);
  for (const choose of [
    () => step(page, 2).click(),
    () => page.locator('#timeline [data-seq="4"]').click(),
    () => page.locator('.visit').first().click(),
  ]) {
    await choose();
    await expect(follow(page)).toHaveAttribute('aria-pressed', 'false');
    await follow(page).click();
    await shown(page, 13);
  }
});

test('the button goes when the recording ends, and what is shown stays', async ({page}) => {
  await open(page, `/recordings/${ID}?at=end`, RUNS);
  await shown(page, 11);
  await page.evaluate(() => (window.__world.rec.manifest.endedAt = new Date().toISOString()));
  await expect(follow(page)).toHaveCount(0, {timeout: 6000});
  await shown(page, 11);
  await page.keyboard.press('ArrowLeft');
  await shown(page, 10);
});

test('opened otherwise, a running recording is at its first incident and does not follow', async ({page}) => {
  await open(page, `/recordings/${ID}`, RUNS);
  await shown(page, 2);
  await expect(follow(page)).toHaveAttribute('aria-pressed', 'false');
  await grows(page);
  await expect(step(page, 12)).toBeVisible({timeout: 6000});
  await shown(page, 2);
});

test('one that ended before it was opened shows its last action', async ({page}) => {
  await open(page, `/recordings/${ID}?at=end`);
  await shown(page, 11);
  await expect(follow(page)).toHaveCount(0);
});

test('one without an action yet follows from its first', async ({page}) => {
  await open(page, `/recordings/${ID}?at=end`, `(w, fx) => { const m = fx.model(); w.rec = {...m, actions: [], views: [], incidents: [], startSeq: null, manifest: {...m.manifest, endedAt: null}}; w.first = m.actions[0]; w.view = m.views[0]; w.answers['recordings.get'] = () => w.rec; }`);
  await expect(page.getByText('동작이 없습니다')).toBeVisible();
  await page.evaluate(() => { const w = window.__world; w.rec.actions.push(w.first); w.rec.views.push(w.view); });
  await shown(page, 1);
});

for (const height of [760, 430]) {
  test(`the list of actions ends where a window ${height} px high does`, async ({page}) => {
    await page.setViewportSize({width: 1100, height});
    await open(page, `/recordings/${ID}?at=end`, RUNS);
    await shown(page, 11);
    const pane = await page.getByRole('complementary', {name: '동작 목록'}).boundingBox();
    expect(pane.height).toBeGreaterThan(200);
    if (height > 500) expect(pane.y + pane.height).toBeLessThanOrEqual(height);
  });
}
