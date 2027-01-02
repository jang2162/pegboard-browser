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

test('a past request opens its recording at the request', async ({page}) => {
  await open(page, '/confirmations', `(w, fx) => { const h = fx.fixtures()['confirmations.history']; h.decisions[3].seq = 5; w.answers['confirmations.history'] = h; w.answers.overview = () => fx.overview([]); }`);
  await page.locator('.history').getByRole('button', {name: '녹화 보기'}).nth(3).click();
  await expect(page).toHaveURL(new RegExp(`/recordings/${ID}\\?at=5$`));
  await shown(page, 5);
  await expect(step(page, 5)).toHaveAttribute('aria-current', 'true');
  await expect(follow(page)).toHaveCount(0);
  await page.goBack();
  await expect(page.getByRole('heading', {name: '지난 요청'})).toBeVisible();
});

for (const [name, seq] of [['none', undefined], ['a word', '"5 · 안전함"'], ['zero', 0], ['a part', 1.5]]) {
  test(`a past request whose number is ${name} opens its recording as before`, async ({page}) => {
    await open(page, '/confirmations', `(w, fx) => { const h = fx.fixtures()['confirmations.history']; h.decisions[0].seq = ${seq}; w.answers['confirmations.history'] = h; w.answers.overview = () => fx.overview([]); }`);
    await page.locator('.history').getByRole('button', {name: '녹화 보기'}).first().click();
    await expect(page).toHaveURL(new RegExp(`/recordings/${ID}$`));
    await shown(page, 2);
  });
}

for (const at of ['99', '0', '-1', '1.5', '1e1', '05', '5x', '5&x=1', '<b>', '%35', 'END', '', '9999999999']) {
  test(`an address with at=${at} opens the recording as one without it`, async ({page}) => {
    await open(page, `/recordings/${ID}?at=${at}`);
    await shown(page, 2);
  });
}

test('a recording that is gone says so at its moment too', async ({page}) => {
  await open(page, `/recordings/${ID}?at=5`, `(w) => { w.answers['recordings.get'] = {__error: {code: 'not_found'}} }`);
  await expect(page.getByText(/^녹화를 열지 못했습니다\./)).toBeVisible();
});

test('a recording says which it is: the session, when, and the name an agent gave', async ({page}) => {
  await open(page, `/recordings/${ID}`);
  await expect(page.getByRole('heading', {level: 1})).toHaveText('s_8fk2abcd · 2026-12-22 10:12');
  await expect(page.locator('.replay-name')).toHaveText('에이전트가 붙인 이름: «가격 조사»');
  // The page that the CLI opens keeps its title.
  await page.goto('/replay/ok/');
  await expect(page.getByRole('heading', {level: 1})).toHaveText('세션 ‘가격 조사’');
});

for (const [width, height] of [[390, 844], [667, 375], [390, 480]]) {
  test(`in a window of ${width} by ${height} the picture stays over the list, and leaves it room`, async ({page}) => {
    await page.setViewportSize({width, height});
    await open(page, `/recordings/${ID}`);
    await shown(page, 2);
    const frame = page.locator('#screen');
    await page.getByRole('heading', {name: '동작 목록'}).evaluate((e) => e.scrollIntoView({block: 'start'}));
    await page.evaluate(() => scrollBy(0, -innerHeight * 0.42));
    await step(page, 3).click();
    await shown(page, 3);
    const b = await frame.boundingBox();
    // At the top, or still on its way there when the page ends before.
    expect(b.y).toBeGreaterThanOrEqual(-0.5);
    expect(b.y).toBeLessThan(height * 0.2);
    expect(b.height).toBeLessThanOrEqual(height * 0.45);
    // What was pressed can be seen beside what it showed.
    const row = await step(page, 3).boundingBox();
    expect(row.y).toBeGreaterThanOrEqual(b.y + b.height - 1);
    expect(row.y + row.height).toBeLessThanOrEqual(height);
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
  });
}
