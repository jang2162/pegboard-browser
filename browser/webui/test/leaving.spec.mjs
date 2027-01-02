// Settings that were changed and not saved: they are marked, and no way out of the view drops them
// without a word. (React only.)
import {asked, card, expect, open, test} from './page.mjs';

test.beforeEach(({mode}) => test.skip(mode === 'off', 'the older page drops them'));

const quiet = '(w, fx) => { w.answers.overview = () => fx.overview([]) }';
const nav = (page) => page.getByRole('navigation', {name: 'Pegboard'});
const days = (page) => page.getByRole('tabpanel', {name: /^이 기기/}).getByLabel('보존 기간(일)');
const dialog = (page) => page.getByRole('alertdialog', {name: '저장하지 않고 나갈까요?'});
const stay = (page) => dialog(page).getByRole('button', {name: '계속 수정'});
const leave = (page) => dialog(page).getByRole('button', {name: '나가기'});
const mark = (page, tab) => page.getByRole('tab', {name: tab}).getByText('저장하지 않은 변경 사항').or(page.getByRole('tab', {name: tab}).getByLabel('저장하지 않은 변경 사항'));
const comes = (page, setup) =>
  page.evaluate(`(${setup})(window.__world, window.__world.fx); window.__world.fire('pegboard-changed', ['confirmations'])`);

// To the settings from the recordings, and a change there.
async function edit(page, setup = quiet) {
  await open(page, '/recordings', setup);
  await nav(page).getByRole('link', {name: '설정'}).click();
  await days(page).fill('30');
}

const WAYS = {
  'a link of the menu': [(page) => nav(page).getByRole('link', {name: '기기'}).click(), /\/devices$/],
  'back': [(page) => page.goBack(), /\/recordings$/],
};
for (const [name, [go, to]] of Object.entries(WAYS)) {
  test(`${name} asks first, and staying keeps the change`, async ({page}) => {
    await edit(page);
    await go(page);
    await expect(dialog(page)).toContainText('수정한 설정이 저장되지 않았습니다. 나가면 사라집니다.');
    await expect(stay(page)).toBeFocused();
    await expect(page).toHaveURL(/\/settings$/);
    await page.keyboard.press('Escape');
    await expect(dialog(page)).toHaveCount(0);
    await expect(page).toHaveURL(/\/settings$/);
    await expect(days(page)).toHaveValue('30');
    // Asked again, and answered otherwise.
    await go(page);
    await leave(page).click();
    await expect(page).toHaveURL(to);
    await expect(page.getByRole('heading', {name: to.source.includes('devices') ? '기기' : '녹화', exact: true})).toBeFocused();
    await expect(dialog(page)).toHaveCount(0);
  });
}

test('back after staying goes where it would have gone, and forward is still there', async ({page}) => {
  await edit(page);
  await page.goBack();
  await stay(page).click();
  await page.getByRole('button', {name: '녹화 설정 저장'}).click();
  await expect(page.locator('[data-dirty="true"]')).toHaveCount(0);
  await page.goBack();
  await expect(page).toHaveURL(/\/recordings$/);
  await page.goForward();
  await expect(page).toHaveURL(/\/settings$/);
  await expect(days(page)).toBeVisible();
});

test('forward asks too', async ({page}) => {
  await open(page, '/settings', quiet);
  await nav(page).getByRole('link', {name: '녹화'}).click();
  await page.goBack();
  await days(page).fill('30');
  await page.goForward();
  await expect(dialog(page)).toBeVisible();
  await expect(page).toHaveURL(/\/settings$/);
  await leave(page).click();
  await expect(page).toHaveURL(/\/recordings$/);
});

test('the view’s own link asks nothing: the change stays', async ({page}) => {
  await edit(page);
  const before = (await asked(page, 'settings.get')).length;
  await nav(page).getByRole('link', {name: '설정'}).click();
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBeGreaterThan(before);
  await page.waitForTimeout(200);
  await expect(dialog(page)).toHaveCount(0);
  await expect(days(page)).toHaveValue('30');
});

test('a request’s way asks, and its time is seen meanwhile', async ({page}) => {
  await edit(page);
  await comes(page, `(w, fx) => { w.answers.overview = () => fx.overview([fx.upload('c1', 'x', {expiresAt: fx.in_(44)})]) }`);
  await page.getByRole('banner').getByRole('button', {name: /^요청 1/}).click();
  const left = dialog(page).getByText(/대기 중인 요청 1 · \d+초 남음/);
  await expect(left).toBeVisible();
  const was = await left.textContent();
  await expect(left).not.toHaveText(was);
  await stay(page).click();
  await expect(days(page)).toHaveValue('30');
  await page.getByRole('banner').getByRole('button', {name: /^요청 1/}).click();
  await leave(page).click();
  await expect(card(page, 'c1')).toBeFocused();
});

test('a request that comes while it is asked is told there', async ({page}) => {
  await edit(page);
  await nav(page).getByRole('link', {name: '기기'}).click();
  await expect(dialog(page)).not.toContainText('요청');
  await comes(page, `(w, fx) => { w.answers.overview = () => fx.overview([fx.upload('c1', 'x', {expiresAt: fx.in_(44)})]) }`);
  await expect(dialog(page)).toContainText(/대기 중인 요청 1 · \d+초 남음/);
});

test('the window asks when it is closed or read again, only while something is not saved', async ({page}) => {
  await open(page, '/settings', quiet);
  const asks = () => page.evaluate(() => { const e = new Event('beforeunload', {cancelable: true}); window.dispatchEvent(e); return e.defaultPrevented; });
  await expect(days(page)).toHaveValue('14');
  expect(await asks()).toBe(false);
  await days(page).fill('30');
  expect(await asks()).toBe(true);
  await page.getByRole('button', {name: '녹화 설정 저장'}).click();
  await expect(page.locator('[data-dirty="true"]')).toHaveCount(0);
  await expect.poll(asks).toBe(false);
});

test('the scope that has a change is marked; going to the other drops nothing and asks nothing', async ({page}) => {
  await open(page, '/settings', quiet);
  const [device, all] = [/^이 기기/, /^모든 기기/];
  await expect(mark(page, device)).toHaveCount(0);
  await page.getByText('localhost 차단').first().click();
  await expect(mark(page, device)).toHaveCount(1);
  await expect(mark(page, all)).toHaveCount(0);
  await page.getByRole('tab', {name: all}).click();
  await expect(dialog(page)).toHaveCount(0);
  const allDays = page.getByRole('tabpanel', {name: all}).getByLabel('보존 기간(일)');
  await allDays.fill('7');
  await expect(mark(page, all)).toHaveCount(1);
  await page.getByRole('tab', {name: device}).click();
  await page.getByRole('button', {name: '정책 저장'}).click();
  await expect(mark(page, device)).toHaveCount(0);
  await expect(mark(page, all)).toHaveCount(1);
  await page.getByRole('tab', {name: all}).click();
  await expect(allDays).toHaveValue('7');
});

test('nothing changed, nothing asked', async ({page}) => {
  await open(page, '/settings', quiet);
  await page.getByLabel(/^열 수 있는 도메인/).fill('shop.example');
  await nav(page).getByRole('link', {name: '기기'}).click();
  await expect(page).toHaveURL(/\/devices$/);
  await expect(dialog(page)).toHaveCount(0);
});

test('the question goes when the view does', async ({page}) => {
  for (const [event, on, off] of [['pegboard-capture', true, false], ['pegboard-connection', false, true]]) {
    await edit(page);
    await nav(page).getByRole('link', {name: '기기'}).click();
    await expect(dialog(page)).toBeVisible();
    await page.evaluate(([e, v]) => window.__world.fire(e, v), [event, on]);
    await expect(dialog(page)).toHaveCount(0);
    await page.evaluate(([e, v]) => window.__world.fire(e, v), [event, off]);
    await expect(page).toHaveURL(/\/settings$/);
    await expect(days(page)).toHaveValue('14');
  }
});

test('back through views without a change asks nothing', async ({page}) => {
  await open(page, '/', quiet);
  for (const name of ['녹화', '설정', '기기']) await nav(page).getByRole('link', {name}).click();
  await expect(page).toHaveURL(/\/devices$/);
  await page.goBack();
  await expect(page).toHaveURL(/\/settings$/);
  await expect(days(page)).toBeVisible();
  await page.goBack();
  await expect(page).toHaveURL(/\/recordings$/);
  await page.reload();
  await page.goBack();
  await expect(page.getByRole('heading', {name: /열린 세션/})).toBeVisible();
  expect(await asked(page, 'settings.set')).toEqual([]);
});
