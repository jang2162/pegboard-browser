// One remote session's view and its live screen. The input is remote_screen.js's in both; what
// is tested here is that nothing around it takes its focus, its events or its place.
import {asked, expect, open, test} from './page.mjs';

const BACK = {off: '← 세션', on: '세션'};
const OFFICE = 'r_' + 'c'.repeat(16);
const PATH = `/remote/${OFFICE}/s_rmt2abcd`;
const STREAM = 'v_0123456789abcdef';
const levels = (list) => `(w, fx) => {
  const b = fx.fixtures()['remote.browsers']; b.browsers[0].levels = ${JSON.stringify(list)};
  w.answers['remote.browsers'] = b;
}`;
const FULL = levels(['use', 'screen.view', 'screen.input']);
const live = (page) => page.locator('[data-live]');
const frame = (page) => page.locator('.live-frame');
const events = async (page) => (await asked(page, 'remote.screen.input')).flatMap((a) => a.events);
const again = async (page, topic = 'sessions') => {
  const n = (await asked(page, 'remote.sessions')).length;
  await page.evaluate((t) => window.__world.fire('pegboard-changed', [t]), topic);
  await expect.poll(async () => (await asked(page, 'remote.sessions')).length).toBeGreaterThan(n);
};

async function control(page) {
  await open(page, PATH, FULL);
  await expect(page.locator('img.live')).toBeVisible();
  await page.getByRole('button', {name: '조작', exact: true}).click();
  await expect(live(page)).toHaveAttribute('data-control', 'on');
}

test('what the person does on the picture goes there only while control is on', async ({page}) => {
  await open(page, PATH, FULL);
  await expect(page.locator('img.live')).toBeVisible();
  await expect(page.locator('.live-strip')).toHaveText('[원격] office-mac · s_rmt2abcd');
  await frame(page).click();
  await page.keyboard.press('a');
  expect(await events(page)).toEqual([]);
  await page.getByRole('button', {name: '조작', exact: true}).click();
  expect(await asked(page, 'remote.screen.control')).toEqual([{stream: STREAM}]);
  await expect(frame(page)).toBeFocused();
  await frame(page).click({position: {x: 100, y: 50}});
  await page.keyboard.press('b');
  await expect.poll(async () => (await events(page)).map((e) => e.type)).toEqual(['down', 'up', 'keydown', 'keyup']);
  expect((await events(page))[2]).toMatchObject({key: 'b', text: 'b'});
});

test('a script’s events are not a person’s', async ({page}) => {
  await control(page);
  await page.evaluate(() => {
    const f = document.querySelector('.live-frame');
    const img = f.querySelector('img');
    const at = {bubbles: true, cancelable: true, clientX: 300, clientY: 300};
    for (const type of ['pointerdown', 'pointermove', 'pointerup']) img.dispatchEvent(new PointerEvent(type, at));
    img.dispatchEvent(new WheelEvent('wheel', {...at, deltaY: 50}));
    for (const type of ['keydown', 'keyup']) f.dispatchEvent(new KeyboardEvent(type, {key: 'x', code: 'KeyX', bubbles: true}));
  });
  await page.waitForTimeout(200);
  expect(await events(page)).toEqual([]);
});

test('the view is read again around the screen: it keeps its place, its focus and control', async ({page}) => {
  await control(page);
  await live(page).evaluate((e) => (e.__same = true));
  for (let i = 0; i < 3; i++) await again(page);
  expect(await live(page).evaluate((e) => e.__same)).toBe(true);
  await expect(frame(page)).toBeFocused();
  await expect(live(page)).toHaveAttribute('data-control', 'on');
  expect(await asked(page, 'remote.screen.release')).toEqual([]);
  expect(await asked(page, 'remote.screen.open')).toHaveLength(1);
});

test('the wheel over the picture goes to it and does not scroll the page', async ({page, browserName}) => {
  test.skip(browserName === 'webkit', 'headless WebKit makes no wheel over it');
  await page.setViewportSize({width: 900, height: 400});
  await control(page);
  await page.evaluate(() => scrollTo(0, 0));
  const b = await frame(page).boundingBox();
  await page.mouse.move(b.x + 60, b.y + 60);
  await page.mouse.wheel(0, 120);
  await expect.poll(async () => (await events(page)).filter((e) => e.type === 'wheel').length).toBeGreaterThan(0);
  expect(await page.evaluate(() => scrollY)).toBe(0);
});

for (const [name, leave] of [
  ['the focus leaves it', (page, mode) => page.getByRole('button', {name: BACK[mode], exact: true}).focus()],
  ['the window goes away', (page) => page.evaluate(() => window.dispatchEvent(new Event('blur')))],
  ['조작 종료 is pressed', (page) => page.getByRole('button', {name: '조작 종료'}).click()],
  ['the view closes', (page) => page.getByRole('link', {name: '녹화'}).click()],
  ['the browser lets go', (page) => page.evaluate(() => window.__world.fire('pegboard-control'))],
  ['the tab is captured', (page) => page.evaluate(() => window.__world.fire('pegboard-capture', true))],
  ['the daemon goes', (page) => page.evaluate(() => window.__world.fire('pegboard-connection', false))],
]) {
  test(`control ends when ${name}`, async ({page, mode}) => {
    await control(page);
    const root = await live(page).elementHandle();
    await leave(page, mode);
    await expect.poll(() => root.evaluate((e) => e.dataset.control)).toBe('off');
    const before = (await events(page)).length;
    await page.keyboard.press('z');
    await page.waitForTimeout(100);
    expect(await events(page)).toHaveLength(before);
  });
}

test('without screen.input it is view only; without screen.view there is none', async ({page}) => {
  await open(page, PATH, levels(['use', 'screen.view']));
  await expect(page.locator('img.live')).toBeVisible();
  await expect(live(page)).toContainText('보기 전용');
  await expect(page.getByRole('button', {name: '조작'})).toHaveCount(0);
  await page.evaluate(() => {
    const w = window.__world;
    const b = w.fx.fixtures()['remote.browsers'];
    b.browsers[0].levels = ['use'];
    w.answers['remote.browsers'] = b;
  });
  await again(page, 'devices');
  await expect(live(page)).toHaveCount(0);
  await expect(page.locator('[data-session="s_rmt2abcd"]')).toBeVisible();
});

test('a screen that breaks off says so and opens again', async ({page}) => {
  await open(page, PATH, FULL);
  await expect(page.locator('img.live')).toBeVisible();
  // (Not an image: an aborted request would be an error of the console.)
  await page.route('**/live/**', (r) => r.fulfill({contentType: 'image/svg+xml', body: 'gone'}));
  await expect(live(page)).toContainText('화면 연결이 끊겼습니다. 다시 연결하는 중…');
  await page.unroute('**/live/**');
  await expect.poll(async () => (await asked(page, 'remote.screen.open')).length).toBeGreaterThan(1);
});

test('the far side ends control', async ({page}) => {
  await control(page);
  await page.evaluate(() => {
    window.__world.answers['remote.screen.state'] = {control: false, mayInput: false};
    window.__world.fire('pegboard-changed', ['screens']);
  });
  await expect(live(page)).toHaveAttribute('data-control', 'off');
  await expect(page.getByRole('button', {name: '조작'})).toHaveCount(0);
});

for (const [name, path, setup, words] of [
  ['a session that ended', `/remote/${OFFICE}/s_gone2345`, FULL, '이미 종료된 세션입니다'],
  ['a relay of no account', `/remote/r_${'z'.repeat(16)}/s_rmt2abcd`, FULL, '이 계정에 없는 릴레이입니다'],
  ['a relay that does not answer', PATH, `(w) => { w.answers['remote.sessions'] = {__error: {code: 'offline'}} }`, '불러오지 못했습니다. 릴레이가 꺼져 있습니다.'],
]) {
  test(`${name} says so and has no screen`, async ({page, mode}) => {
    await open(page, path, setup);
    await expect(page.locator('#app')).toContainText(words);
    await expect(live(page)).toHaveCount(0);
    await page.getByRole('button', {name: BACK[mode], exact: true}).click();
    await expect(page).toHaveURL(/\/$/);
  });
}
