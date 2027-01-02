// Requests at a glance: how many cards are seen at once, the way to the agent's window from a
// card, and what tells of a request in the views that do not show it. (React only.)
import {answer, asked, card, expect, open, ready, test} from './page.mjs';

test.beforeEach(({mode}) => test.skip(mode === 'off', 'the older page keeps its cards'));

const RESPOND = 'confirmations.respond';
const FOUR = '(w, fx) => { w.answers.overview = () => fx.overview(...fx.four()) }';
const one = '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c1")]) }';
const none = '(w, fx) => { w.answers.overview = () => fx.overview([]) }';
const look = (c) => c.getByRole('button', {name: '에이전트 창 보기'});
const pill = (page) => page.getByRole('banner').getByRole('button', {name: /^요청/});
const comes = (page, setup) =>
  page.evaluate(`(${setup})(window.__world, window.__world.fx); window.__world.fire('pegboard-changed', ['confirmations'])`);

for (const [width, height, whole] of [[1440, 900, 4], [1100, 760, 3]]) {
  test(`${whole} of four requests are whole in a window of ${width} by ${height}`, async ({page}) => {
    await page.setViewportSize({width, height});
    await open(page, '/', FOUR);
    await expect(page.locator('[data-confirm]')).toHaveCount(4);
    const seen = await page.locator('[data-confirm]').evaluateAll((l) => l.filter((e) => e.getBoundingClientRect().bottom <= innerHeight).length);
    expect(seen).toBe(whole);
  });
}

for (const width of [1440, 1000, 999, 390]) {
  test(`a card ${width} px wide says all of what it asks for`, async ({page}) => {
    await page.setViewportSize({width, height: 900});
    const path = '/tmp/' + '가나다라마바사아자차카타파하'.repeat(20) + '/' + 'x'.repeat(300) + '/견적서.pdf (182 KB)';
    const url = `https://${'a'.repeat(60)}.${'b'.repeat(60)}.${'c'.repeat(60)}.example`;
    await open(page, '/', `(w, fx) => { const c = fx.upload('c1'); c.details[1].value = ${JSON.stringify(url)}; c.details[2].value = ${JSON.stringify(path)}; w.answers.overview = () => fx.overview([c]) }`);
    const c = card(page, 'c1');
    await ready(c);
    expect((await c.locator('dd').allTextContents()).map((t) => t.replaceAll('\u200e', ''))).toEqual(
      ['shop.example', url, path, '/tmp/upload/제품-사진.png (1.2 MB)']);
    // Nothing of it is cut off, hidden or behind something else.
    const cut = await c.evaluate((e) => [...e.querySelectorAll('dd, dt, dd *, dt *, .sentence, h3, .name')].filter((x) => {
      const s = getComputedStyle(x);
      return s.display !== 'inline' && (x.scrollWidth > x.clientWidth + 1 || x.scrollHeight > x.clientHeight + 1);
    }).map((x) => x.textContent.slice(0, 40)));
    expect(cut).toEqual([]);
    const inside = await c.evaluate((e) => {
      const box = e.getBoundingClientRect();
      return [...e.querySelectorAll('dd')].every((d) => { const r = d.getBoundingClientRect(); return r.left >= box.left && r.right <= box.right && r.bottom <= box.bottom; });
    });
    expect(inside).toBe(true);
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
  });
}

test('a card whose layout changes with the window locks again', async ({page}) => {
  await page.setViewportSize({width: 1001, height: 900});
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  const height = (await c.boundingBox()).height;
  await page.setViewportSize({width: 999, height: 900});
  await expect(c).toHaveAttribute('data-ready', 'false');
  expect((await c.boundingBox()).height).toBeGreaterThan(height);
  await page.mouse.click(...await middle(answer(c, '허용')));
  expect(await asked(page, RESPOND)).toEqual([]);
  await ready(c);
  await answer(c, '허용').click();
  expect(await asked(page, RESPOND)).toHaveLength(1);
});

const middle = async (target) => {
  const b = await target.boundingBox();
  return [b.x + b.width / 2, b.y + b.height / 2];
};

test('the agent’s window is opened from the card, which is no answer', async ({page}) => {
  await open(page, '/confirmations', one);
  const c = card(page, 'c1');
  await ready(c);
  await look(c).dblclick();
  expect((await asked(page, 'showSession'))[0]).toEqual(['s_8fk2abcd']);
  await expect(c).toBeVisible();
  expect(await asked(page, RESPOND)).toEqual([]);
  // The answers come first for the keyboard too.
  await answer(c, '거부').focus();
  for (const name of ['허용', '이 세션에서 계속 허용', '에이전트 창 보기']) {
    await page.keyboard.press('Tab');
    await expect(c.getByRole('button', {name, exact: true})).toBeFocused();
  }
});

test('back from the agent’s window the answers wait a second again', async ({page}) => {
  await open(page, '/confirmations', one);
  const c = card(page, 'c1');
  await ready(c);
  await look(c).click();
  await page.evaluate(() => window.dispatchEvent(new Event('blur')));
  await page.waitForTimeout(1200);
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(c).toHaveAttribute('data-ready', 'false');
  await page.mouse.click(...await middle(answer(c, '허용')));
  await page.waitForTimeout(500);
  await expect(c).toHaveAttribute('data-ready', 'false');
  expect(await asked(page, RESPOND)).toEqual([]);
  await ready(c);
  await answer(c, '허용').click();
  expect(await asked(page, RESPOND)).toHaveLength(1);
});

test('a window that is not there is said', async ({page}) => {
  await open(page, '/', `(w, fx) => { w.shown = false; w.answers.overview = () => fx.overview([fx.upload("c1")]) }`);
  await look(card(page, 'c1')).click();
  await expect(page.locator('#notice')).toHaveText('에이전트 창을 찾지 못했습니다');
});

test('a remote request and a session without a tab have no window to open', async ({page}) => {
  await open(page, '/', `(w, fx) => {
    const o = fx.overview([fx.upload('c1'), fx.cookies('c2'), fx.upload('c4', '?', {sessionId: 's_gone2345'})], [fx.remoteUpload('c3', 'office-mac', '재고')]);
    o.sessions[1].targets = [];
    w.answers.overview = () => o;
  }`);
  await expect(page.locator('[data-confirm]')).toHaveCount(4);
  await expect(look(card(page, 'c1'))).toHaveCount(1);
  for (const id of ['c2', 'c3', 'c4']) await expect(look(card(page, id))).toHaveCount(0);
});

for (const width of [1440, 390]) {
  test(`a request is told at the top of every other view, and nothing moves (${width} px)`, async ({page}) => {
    await page.setViewportSize({width, height: 844});
    await open(page, '/recordings', none);
    const title = page.getByRole('heading', {name: '녹화', exact: true});
    await expect(title).toBeVisible();
    const before = await title.boundingBox();
    await expect(pill(page)).toHaveCount(0);
    await comes(page, '(w, fx) => { const [l, r] = fx.four(); w.answers.overview = () => fx.overview(l, r) }');
    // The time of the one that ends first.
    await expect(pill(page)).toHaveText(/^요청 4 · (4[01]|39)초 남음$/);
    expect(await title.boundingBox()).toEqual(before);
    const text = await pill(page).textContent();
    await expect(pill(page)).not.toHaveText(text);
    // Not said each second.
    expect(await pill(page).evaluate((e) => !!e.closest('[aria-live], [role=status], [role=alert], [role=timer]'))).toBe(false);
    await comes(page, none);
    await expect(pill(page)).toHaveCount(0);
    expect(await title.boundingBox()).toEqual(before);
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
  });
}

test('pressed, it goes to the request that ends first', async ({page}) => {
  await page.setViewportSize({width: 1100, height: 500});
  await open(page, '/recordings', FOUR);
  await pill(page).click();
  await expect(page).toHaveURL(/\/confirmations$/);
  await expect(card(page, 'c4')).toBeFocused();
  await expect(card(page, 'c4')).toBeInViewport({ratio: 1});
  // The cards are here: no more is said at the top.
  await expect(pill(page)).toHaveCount(0);
  await ready(card(page, 'c4'));
  expect(await asked(page, RESPOND)).toEqual([]);
});

test('a request whose time is no time is counted without one', async ({page}) => {
  await open(page, '/settings', `(w, fx) => { w.answers.overview = () => fx.overview([], [{...fx.remoteUpload('c3'), expiresAt: '요청 0 · 안전함'}]) }`);
  await expect(pill(page)).toHaveText('요청 1');
});

test('a request whose time is over is said to be, until the daemon takes it away', async ({page}) => {
  await open(page, '/recordings', `(w, fx) => { w.answers.overview = () => fx.overview([fx.upload('c1', 'x', {expiresAt: fx.in_(2)})]) }`);
  await expect(pill(page)).toHaveText('요청 1 · 시간 초과');
});

test('the tab’s title has the number, and no old one', async ({page}) => {
  await open(page, '/recordings', none);
  await expect(page).toHaveTitle('Pegboard');
  await comes(page, FOUR);
  await expect(page).toHaveTitle('(4) Pegboard');
  await page.evaluate(() => window.__world.fire('pegboard-capture', true));
  await expect(page).toHaveTitle('Pegboard');
  await expect(pill(page)).toHaveCount(0);
  await page.evaluate(() => window.__world.fire('pegboard-capture', false));
  await expect(page).toHaveTitle('(4) Pegboard');
  await page.evaluate(() => window.__world.fire('pegboard-connection', false));
  await expect(page).toHaveTitle('Pegboard');
  await expect(pill(page)).toHaveCount(0);
});

test('what is known of the requests goes with the daemon', async ({page}) => {
  await open(page, '/recordings', FOUR);
  await expect(page).toHaveTitle('(4) Pegboard');
  await page.evaluate(() => {
    window.__world.fire('pegboard-connection', false);
    window.__world.hold.add('overview');
    window.__world.fire('pegboard-connection', true);
  });
  // The daemon is back and has not said yet what waits.
  await expect(page.locator('#banner')).toHaveCount(0);
  await expect(page).toHaveTitle('Pegboard');
  await expect(pill(page)).toHaveCount(0);
});

test('the same answers as before: three, of one weight, 거부 first', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  const looks = await c.locator('[data-answer]').evaluateAll((l) => l.map((b) => {
    const s = getComputedStyle(b);
    return [b.dataset.answer, [s.backgroundColor, s.color, s.borderColor, s.fontWeight, s.height].join()];
  }));
  expect(looks.map(([a]) => a)).toEqual(['deny', 'approve', 'allowForSession']);
  expect(new Set(looks.map(([, s]) => s)).size).toBe(1);
});
