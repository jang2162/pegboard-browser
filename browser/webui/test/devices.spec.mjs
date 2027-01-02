// The devices view: the same rules whichever of devices.js and the pilot draws it.
import {asked, clickNow, expect, open, ready, test} from './page.mjs';

const ME = 'd_' + 'a'.repeat(16);
const LAPTOP = 'd_' + 'b'.repeat(16);
const OFFICE = 'r_' + 'c'.repeat(16);

const member = (page, id) => page.locator(`[data-member="${id}"]`);
const grant = (page, device) => page.locator(`[data-relay="${OFFICE}"][data-device="${device}"]`);
const change = (row, what) => row.locator(`button[data-change="${what}"]`);
const again = (page) => page.evaluate(() => window.__world.fire('pegboard-changed', ['devices']));
const reads = async (page) => (await asked(page, 'account.members')).length;

test('the members and their levels, and buttons only where this machine may ask', async ({page, mode}) => {
  await open(page, '/devices');
  await expect(member(page, ME).locator('.name')).toHaveText('this-mac (이 기기)');
  await expect(page.locator('[data-member] .name')).toHaveCount(3);
  await expect(change(member(page, ME), 'remove')).toHaveCount(0);
  await expect(change(member(page, LAPTOP), 'remove')).toHaveCount(1);
  await expect(change(grant(page, ME), 'ungrant')).toHaveCount(2);
  await expect(mode === 'on' ? member(page, OFFICE) : page.locator('section.presence')).toContainText('서버가 알려 준 상태');
  await expect(page.locator('#app')).toContainText('pegboard approve <코드>');
});

test('without manage nothing but its own levels can be given up', async ({page}) => {
  await open(page, '/devices', `(w, fx) => { const a = fx.fixtures()['account.members']; a.manages = []; w.answers['account.members'] = a }`);
  await expect(page.getByText('관리(manage) 권한이 필요합니다')).toBeVisible();
  for (const what of ['rename-open', 'remove', 'grant']) await expect(change(page, what)).toHaveCount(0);
  await expect(change(page, 'ungrant')).toHaveCount(2);
  await expect(page.locator('button[data-audit]')).toHaveCount(0);
});

test('without an account it says how to come in', async ({page}) => {
  await open(page, '/devices', `(w) => { w.answers['account.members'] = {__error: {code: 'no_account'}} }`);
  await expect(page.locator('#app')).toContainText('이 기기는 Pegboard 계정에 연결되어 있지 않습니다');
  await expect(page.locator('#app')).toContainText('pegboard login');
});

for (const [what, row, method, params] of [
  ['ungrant', (p) => grant(p, ME), 'account.ungrant', {relay: OFFICE, device: ME, levels: ['use']}],
  ['grant', (p) => grant(p, LAPTOP), 'account.grant', {relay: OFFICE, device: LAPTOP, levels: ['use']}],
]) {
  test(`${what}: dim for a second after each read, then one press asks once`, async ({page}) => {
    await open(page, '/devices');
    const b = change(row(page), what).first();
    await clickNow(page, b);
    await ready(row(page));
    // Read again: the second starts anew.
    await again(page);
    await expect(row(page)).toHaveAttribute('data-ready', 'false');
    await clickNow(page, b);
    expect(await asked(page, method)).toEqual([]);
    await ready(row(page));
    await b.click();
    expect(await asked(page, method)).toEqual([params]);
    await expect(page.getByRole('status')).toHaveText('변경했습니다');
  });
}

test('a level that nothing uses is not given, and one held already can be taken', async ({page}) => {
  await open(page, '/devices', `(w, fx) => {
    const a = fx.fixtures()['account.members'];
    a.grants.push({relay: fx.OFFICE, device: a.members[1].id, levels: ['use', 'credential.provide']});
    w.answers['account.members'] = a;
  }`);
  const given = page.locator('[data-device] option');
  await expect(given.filter({hasText: '화면 조작'}).first()).toBeAttached();
  await expect(given.filter({hasText: '로그인 정보'})).toHaveCount(0);
  const row = grant(page, LAPTOP);
  const held = row.locator('[data-level="credential.provide"]');
  await expect(held).toContainText('로그인 정보 제공');
  await ready(row);
  await held.getByRole('button').click();
  expect(await asked(page, 'account.ungrant')).toEqual([
    {relay: OFFICE, device: LAPTOP, levels: ['credential.provide']},
  ]);
});

test('a level that acts as a person says so, and is what is given', async ({page}) => {
  await open(page, '/devices');
  const row = grant(page, LAPTOP);
  const give = change(row, 'grant');
  await expect(row.locator('p.warn')).toBeHidden();
  await row.locator('select').selectOption('screen.input');
  await expect(row.locator('p.warn')).toContainText('릴레이의 브라우저');
  await expect(give).toHaveAttribute('data-danger', 'true');
  // The view is not read again over the level that was picked.
  const before = await reads(page);
  await again(page);
  await page.waitForTimeout(400);
  expect(await reads(page)).toBe(before);
  await expect(row.locator('select')).toHaveValue('screen.input');
  await ready(row);
  await give.click();
  expect(await asked(page, 'account.grant')).toEqual([{relay: OFFICE, device: LAPTOP, levels: ['screen.input']}]);
});

test('removing takes two presses, and the row holds still between them', async ({page}) => {
  await open(page, '/devices');
  const row = member(page, LAPTOP);
  const remove = change(row, 'remove');
  await ready(row);
  await remove.click();
  await expect(remove).toHaveAttribute('data-armed', 'true');
  await expect(row).toContainText('되돌릴 수 없습니다');
  await clickNow(page, remove);
  await clickNow(page, remove);
  expect(await asked(page, 'account.remove')).toEqual([]);
  await expect(row).toHaveAttribute('data-ready', 'false');
  await ready(row);
  await remove.click();
  expect(await asked(page, 'account.remove')).toEqual([{member: LAPTOP}]);
});

test('an armed removal goes back after 5 s', async ({page}) => {
  await open(page, '/devices');
  const remove = change(member(page, LAPTOP), 'remove');
  await ready(member(page, LAPTOP));
  await remove.click();
  await expect(remove).toHaveAttribute('data-armed', 'true');
  await expect(remove).toHaveAttribute('data-armed', 'false', {timeout: 7000});
  await expect(remove).toHaveText('폐기');
  expect(await asked(page, 'account.remove')).toEqual([]);
});

test('a name is changed, and what is typed is not read over', async ({page}) => {
  await open(page, '/devices');
  const row = member(page, LAPTOP);
  await ready(row);
  await change(row, 'rename-open').click();
  const field = row.getByRole('textbox', {name: 'laptop의 새 이름'});
  await expect(field).toHaveValue('laptop');
  await field.fill('  ');
  const before = await reads(page);
  await again(page);
  await page.waitForTimeout(400);
  expect(await reads(page)).toBe(before);
  await ready(row);
  await change(row, 'rename').click();
  await expect(page.getByRole('status')).toHaveText('이름을 1~64자로 입력하세요');
  await field.fill('laptop-2');
  // (The notice moved the row, which is seen within 100 ms.)
  await page.waitForTimeout(250);
  await ready(row);
  await change(row, 'rename').click();
  expect(await asked(page, 'account.rename')).toEqual([{member: LAPTOP, name: 'laptop-2'}]);
  await expect(field).toHaveCount(0);
});

test('a save that takes the place of the button that opened it is not pressed with it', async ({page}) => {
  await open(page, '/devices');
  const row = member(page, LAPTOP);
  await ready(row);
  await change(row, 'rename-open').click();
  await row.locator('input').fill('other');
  await clickNow(page, change(row, 'rename'));
  await page.waitForTimeout(200);
  expect(await asked(page, 'account.rename')).toEqual([]);
});

test('a name the daemon escaped does not start in the field', async ({page}) => {
  await open(page, '/devices', `(w, fx) => { const a = fx.fixtures()['account.members']; a.members[1].name = 'n\\\\u{202e}'; w.answers['account.members'] = a }`);
  const row = member(page, LAPTOP);
  await ready(row);
  await change(row, 'rename-open').click();
  await expect(row.locator('input')).toHaveValue('');
  await expect(row.locator('input')).toHaveAttribute('placeholder', /n\\u\{202e\}/);
});

test('the dialog’s no is said as no', async ({page}) => {
  await open(page, '/devices', `(w) => { w.answers['account.ungrant'] = {__error: {code: 'denied'}} }`);
  await ready(grant(page, ME));
  await change(grant(page, ME), 'ungrant').first().click();
  await expect(page.getByRole('status')).toHaveText('확인 창에서 취소해 변경하지 않았습니다');
});

test('names, the server’s words and the audit stay text', async ({page}) => {
  await open(page, '/devices', `(w, fx) => {
    const evil = '<img src=x onerror=alert(1)><b id=pwn>\\u202e';
    const a = fx.fixtures()['account.members'];
    for (const m of a.members) { m.name = evil; m.os = evil; }
    a.members[1].kind = evil;
    a.grants[0].levels.push(evil);
    a.presence[0].version = evil;
    w.answers['account.members'] = a;
    w.answers['account.audit'] = {events: [{event: evil, deviceName: evil}, evil]};
  }`);
  await page.locator('button[data-audit]').click();
  await expect(page.locator('.audit li')).toHaveCount(2);
  await expect(page.locator('.audit li').first()).toContainText('<img src=x');
  await expect(page.locator('#app img, #pwn')).toHaveCount(0);
  await expect(page.locator('body')).not.toContainText('\u202e');
});

test('a change that ends after the person left does not draw another view again', async ({page, mode}) => {
  await open(page, '/devices', `(w) => { w.answers['account.ungrant'] = () => new Promise((ok) => (w.release = () => ok({}))) }`);
  await ready(grant(page, ME));
  await change(grant(page, ME), 'ungrant').first().click();
  await page.getByRole('link', {name: '녹화'}).click();
  await page.locator('[data-recording]').click();
  await expect(page.locator('.replay-root')).toHaveAttribute('data-ready', 'true');
  await page.locator('#delete').click();
  await page.evaluate(() => window.__world.release());
  await page.waitForTimeout(300);
  if (mode === 'on') await expect(page.getByRole('alertdialog')).toBeVisible();
  else await expect(page.locator('#delete')).toHaveAttribute('data-armed', 'true');
  expect(await asked(page, 'recordings.get')).toHaveLength(1);
});

test('a name that is not changed after all: the focus stays at the row', async ({page, mode}) => {
  test.skip(mode === 'off', 'only the React page has 취소');
  await open(page, '/devices');
  const row = member(page, LAPTOP);
  await ready(row);
  await change(row, 'rename-open').click();
  await expect(row.locator('input')).toBeFocused();
  await row.getByRole('button', {name: '취소'}).click();
  await expect(row).toBeFocused();
  await expect(row).not.toHaveAttribute('data-dirty', 'true');
  await ready(row);
  await page.keyboard.press('Tab');
  await expect(change(row, 'rename-open')).toBeFocused();
});

test('a name that was changed slowly is not said to be lost', async ({page}) => {
  await open(page, '/devices', `(w, fx) => {
    const a = fx.fixtures()['account.members'];
    w.answers['account.members'] = () => a;
    w.answers['account.rename'] = ({name}) => new Promise((ok) => setTimeout(() => { a.members[1].name = name; ok({}); }, 1300));
  }`);
  const row = member(page, LAPTOP);
  await ready(row);
  await change(row, 'rename-open').click();
  await row.locator('input').fill('slow');
  await page.waitForTimeout(250);
  await ready(row);
  await change(row, 'rename').click();
  await expect(row.locator('.name')).toHaveText('slow');
  await expect(row.locator('input')).toHaveCount(0);
  await expect(page.locator('body')).not.toContainText('저장하지 않았습니다');
});
