// The settings view: what is read is what is shown, what is shown is what is sent.
import {asked, clickNow, expect, open, ready as unlocked, test} from './page.mjs';

// Shows the tab `part` is in (the React page has one for each scope).
const shown = async (part) => {
  await part.first().evaluate((e) => {
    const panel = e.closest('.pilot-panel');
    const n = [...document.querySelectorAll('.pilot-panel')].indexOf(panel);
    const tab = panel && document.querySelectorAll('[role="tab"]')[n];
    if (tab && tab.getAttribute('aria-selected') !== 'true') tab.click();
  });
  return part;
};
const ready = async (part) => unlocked(await shown(part));
const press = async (page, id) => (await shown(page.locator(id))).click();

const sent = (page, method) => expect.poll(() => asked(page, method)).toHaveLength(1);
const notice = (page) => page.locator('#notice');
const local = (page) => page.locator('section.local-policy');
const sync = (page) => page.locator('section.sync');
const refuse = (method, error) => `(w) => { w.answers[${JSON.stringify(method)}] = {__error: ${JSON.stringify(error)}} }`;
const group = (scope, name) => scope.getByRole('group', {name, exact: true});

test('saving untouched sends what was read', async ({page}) => {
  await open(page, '/settings');
  await ready(sync(page));
  await press(page, '#save');
  await sent(page, 'settings.set');
  expect(await asked(page, 'settings.set')).toEqual([
    {
      recording: {
        maxAgeDays: 14, maxTotalGb: 10, maxPerRecordingGb: 1, screenOffDomains: ['bank.example', 'mail.example'],
      },
      expectedVersion: 'v1',
    },
  ]);
  await expect(notice(page)).toHaveText('저장했습니다');

  await ready(local(page));
  await press(page, '#save-local-policy');
  await sent(page, 'policy.local.set');
  expect(await asked(page, 'policy.local.set')).toEqual([
    {
      policy: {
        deny: ['clipboard'], neverSkipConfirm: ['upload'], forceNoLocalhost: false, forbidPrivateNetwork: true,
        forbidClipboard: false, requireAllowDomain: false, forbidRecordExtras: ['network'],
      },
      expectedVersion: '142-0123456789abcdef',
    },
  ]);

  await page.waitForTimeout(300);
  await ready(sync(page));
  await press(page, '#save-sync');
  await sent(page, 'settings.sync.set');
  expect(await asked(page, 'settings.sync.set')).toEqual([
    {
      settings: {
        policy: {
          deny: ['eval'], neverSkipConfirm: [], forceNoLocalhost: false, forbidPrivateNetwork: false,
          forbidClipboard: true, requireAllowDomain: false,
        },
        recording: {maxAgeDays: 14, screenOffDomains: ['bank.example'], forbidRecordExtras: []},
        relays: {
          r_cccccccccccccccc: {profiles: ['default', 'work'], deny: ['download'], maxSessions: 2},
          r_dddddddddddddddd: {profiles: null, deny: [], maxSessions: null},
        },
      },
      basedOn: 3,
    },
  ]);
  await expect(notice(page)).toHaveText('저장했습니다');
});

test('edits of this machine are sent as typed', async ({page}) => {
  await open(page, '/settings');
  const device = page.locator('[data-scope="device"]');
  const numbers = device.locator('input[type="number"]');
  await numbers.nth(0).fill('7');
  await numbers.nth(1).fill('2.55');
  await numbers.nth(2).fill('0.3');
  await device.getByRole('textbox', {name: '추가할 도메인'}).fill('  Shop.Example ');
  await device.getByRole('button', {name: '추가', exact: true}).click();
  await device.getByRole('listitem').filter({hasText: 'bank.example'}).getByRole('button', {name: /제거/}).click();
  await press(page, '#save');
  await sent(page, 'settings.set');
  expect((await asked(page, 'settings.set'))[0].recording).toEqual({
    maxAgeDays: 7, maxTotalGb: 2.55, maxPerRecordingGb: 0.3, screenOffDomains: ['mail.example', 'shop.example'],
  });
});

test('the policy boxes are sent in the order of the list', async ({page}) => {
  await open(page, '/settings');
  const deny = group(local(page), '항상 거부할 명령');
  await deny.getByText('업로드', {exact: true}).click();
  await deny.getByText('이동', {exact: true}).click();
  await deny.getByText('클립보드', {exact: true}).click();
  await local(page).getByText('localhost 차단').click();
  await ready(local(page));
  await press(page, '#save-local-policy');
  await sent(page, 'policy.local.set');
  const {policy} = (await asked(page, 'policy.local.set'))[0];
  expect(policy.deny).toEqual(['navigate', 'upload']);
  expect(policy.forceNoLocalhost).toBe(true);
  expect(policy.forbidPrivateNetwork).toBe(true);
});

test('all devices: emptied fields are none, each relay its own', async ({page}) => {
  await open(page, '/settings');
  const numbers = (await shown(sync(page))).locator('input[type="number"]');
  await numbers.nth(0).fill('');
  await numbers.nth(1).fill('');
  await numbers.nth(2).fill('5');
  const home = group(sync(page), 'home-mac: 거부할 명령');
  await home.getByText('클릭', {exact: true}).click();
  await ready(sync(page));
  await press(page, '#save-sync');
  await sent(page, 'settings.sync.set');
  const {settings} = (await asked(page, 'settings.sync.set'))[0];
  expect(settings.recording.maxAgeDays).toBe(null);
  expect(settings.relays).toEqual({
    r_cccccccccccccccc: {profiles: ['default', 'work'], deny: ['download'], maxSessions: null},
    r_dddddddddddddddd: {profiles: null, deny: ['click'], maxSessions: 5},
  });
});

test('the policy saves are locked for a second, and again after each read', async ({page}) => {
  await open(page, '/settings');
  for (const [part, id, method] of [
    [local(page), '#save-local-policy', 'policy.local.set'],
    [sync(page), '#save-sync', 'settings.sync.set'],
  ]) {
    await shown(part);
    await page.evaluate(() => window.__world.fire('pegboard-changed', ['settings']));
    await expect(part).toHaveAttribute('data-ready', 'false');
    await expect(page.locator(id)).toBeDisabled();
    await page.locator(id).scrollIntoViewIfNeeded();
    await clickNow(page, page.locator(id));
    expect(await asked(page, method)).toEqual([]);
    await ready(part);
    await press(page, id);
    await sent(page, method);
  }
});

test('a notice does not read the view over an edit, and does after it', async ({page}) => {
  await open(page, '/settings');
  const days = page.locator('[data-scope="device"] input[type="number"]').first();
  await days.fill('9');
  await page.evaluate(() => window.__world.fire('pegboard-changed', ['settings']));
  await page.waitForTimeout(500);
  await expect(days).toHaveValue('9');
  expect(await asked(page, 'settings.get')).toHaveLength(1);
  await press(page, '#save');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBeGreaterThan(1);
  await expect(days).toHaveValue('14');
});

test('a box changed with the mouse is an edit too, in every part', async ({page}) => {
  await open(page, '/settings');
  const boxes = [
    [local(page), '항상 거부할 명령', '이동'],
    [local(page), '녹화에서 제외할 항목', '콘솔'],
    [sync(page), '모든 기기: 항상 거부할 명령', '이동'],
    [sync(page), '모든 기기: 녹화에서 제외할 항목', '콘솔'],
    [sync(page), 'office-mac: 거부할 명령', '이동'],
  ];
  for (const [i, [scope, name, box]] of boxes.entries()) {
    if (i) await page.reload();
    const target = group(scope, name).getByRole('checkbox', {name: box, exact: true});
    await group(await shown(scope), name).getByText(box, {exact: true}).click();
    await expect(target).toBeChecked();
    await page.evaluate(() => window.__world.fire('pegboard-changed', ['devices']));
    await page.waitForTimeout(250);
    await expect(target).toBeChecked();
    expect(await asked(page, 'settings.get')).toHaveLength(1);
  }
});

test('saving one part keeps the edits of the others, and their save goes through', async ({page}) => {
  await open(page, '/settings', `(w, fx) => {
    const b = fx.fixtures();
    w.v = 1;
    w.answers['settings.get'] = () => ({...b['settings.get'], version: 'v' + w.v});
    w.answers['policy.local.get'] = () => ({...b['policy.local.get'], version: 'p' + w.v});
    w.answers['settings.set'] = () => ((w.v += 1), {});
  }`);
  const deny = group(local(page), '항상 거부할 명령');
  await deny.getByText('이동', {exact: true}).click();
  await press(page, '#save');
  await expect(notice(page)).toHaveText('저장했습니다');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
  await page.waitForTimeout(200);
  await expect(deny.getByRole('checkbox', {name: '이동', exact: true})).toBeChecked();
  await ready(local(page));
  await press(page, '#save-local-policy');
  await sent(page, 'policy.local.set');
  const [{policy, expectedVersion}] = await asked(page, 'policy.local.set');
  expect(policy.deny).toEqual(['navigate', 'clipboard']);
  expect(expectedVersion).toBe('p2');
});

test('what another place changed replaces an edit after a save elsewhere', async ({page}) => {
  await open(page, '/settings');
  const deny = group(local(page), '항상 거부할 명령');
  await deny.getByText('이동', {exact: true}).click();
  await page.evaluate(() => {
    const p = window.__world.fx.fixtures()['policy.local.get'];
    window.__world.answers['policy.local.get'] = {version: 'p9', policy: {...p.policy, deny: ['eval']}};
  });
  await press(page, '#save');
  await expect(deny.getByRole('checkbox', {name: '스크립트 실행', exact: true})).toBeChecked();
  await expect(deny.getByRole('checkbox', {name: '이동', exact: true})).not.toBeChecked();
  await expect(page.getByText('수정하던 내용은 저장하지 않았습니다')).toHaveCount(1);
});

test('an edit that began while the view was read again stays', async ({page}) => {
  await open(page, '/settings');
  await page.evaluate(() => {
    const w = window.__world;
    w.answers['settings.get'] = () => new Promise((ok) => (w.late = () => ok(w.fx.fixtures()['settings.get'])));
    w.fire('pegboard-changed', ['settings']);
  });
  const deny = group(local(page), '항상 거부할 명령');
  await deny.getByText('이동', {exact: true}).click();
  await page.evaluate(() => window.__world.late());
  await page.waitForTimeout(300);
  await expect(deny.getByRole('checkbox', {name: '이동', exact: true})).toBeChecked();
});

test('an edit kept over a read that brought other values: it says so, and its save is a conflict', async ({page}) => {
  await open(page, '/settings', `(w, fx) => {
    w.answers['policy.local.set'] = ({expectedVersion}) =>
      expectedVersion === 'p9' ? {} : {__error: {code: 'conflict', message: 'changed'}};
  }`);
  await page.evaluate(() => {
    const w = window.__world;
    const p = w.fx.fixtures()['policy.local.get'];
    w.answers['policy.local.get'] = {version: 'p9', policy: {...p.policy, deny: ['eval']}};
    w.answers['settings.get'] = () => new Promise((ok) => (w.late = () => ok(w.fx.fixtures()['settings.get'])));
    w.fire('pegboard-changed', ['settings']);
  });
  const deny = group(local(page), '항상 거부할 명령');
  await deny.getByText('이동', {exact: true}).click();
  await page.evaluate(() => {
    window.__world.late();
    delete window.__world.answers['settings.get'];
  });
  await expect(notice(page)).toContainText('다른 곳에서 설정을 변경했습니다. 수정하던 내용은 그대로 있습니다');
  await expect(deny.getByRole('checkbox', {name: '이동', exact: true})).toBeChecked();
  await page.waitForTimeout(250);
  await ready(local(page));
  // What was typed over other values is not written: the daemon refuses its version.
  await press(page, '#save-local-policy');
  await expect(notice(page)).toContainText('새 값을 확인하고 다시 저장하세요');
  expect((await asked(page, 'policy.local.set'))[0].expectedVersion).not.toBe('p9');
  await expect(deny.getByRole('checkbox', {name: '스크립트 실행', exact: true})).toBeChecked();
  await expect(deny.getByRole('checkbox', {name: '이동', exact: true})).not.toBeChecked();
});

test('a read that brought nothing new over an edit is quiet', async ({page}) => {
  await open(page, '/settings');
  await page.evaluate(() => {
    const w = window.__world;
    w.answers['settings.get'] = () => new Promise((ok) => (w.late = () => ok(w.fx.fixtures()['settings.get'])));
    w.fire('pegboard-changed', ['settings']);
  });
  await page.locator('[data-scope="device"] input[type="number"]').first().fill('9');
  await page.evaluate(() => window.__world.late());
  await page.waitForTimeout(300);
  await expect(page.locator('body')).not.toContainText('다른 곳에서 설정을 변경했습니다');
});

test('saving a part keeps an edited domain and number of another', async ({page}) => {
  await open(page, '/settings');
  const days = page.locator('[data-scope="device"] input[type="number"]').first();
  await days.fill('9');
  await page.getByRole('textbox', {name: '추가할 도메인', exact: true}).fill('Mail.Test');
  await page.getByRole('button', {name: '추가', exact: true}).click();
  await ready(sync(page));
  await press(page, '#save-sync');
  await expect(notice(page)).toHaveText('저장했습니다');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
  await page.waitForTimeout(200);
  await expect(days).toHaveValue('9');
  await press(page, '#save');
  await sent(page, 'settings.set');
  expect((await asked(page, 'settings.set'))[0].recording).toMatchObject({
    maxAgeDays: 9, screenOffDomains: ['bank.example', 'mail.example', 'mail.test'],
  });
});

const daysOf = (page) => page.locator('[data-scope="device"] input[type="number"]').first();
const box = (scope, name, what) => group(scope, name).getByRole('checkbox', {name: what, exact: true});
const tick = async (scope, name, what) => group(await shown(scope), name).getByText(what, {exact: true}).click();
const DENY = '항상 거부할 명령';

test('an edited part that stays holds still as before: moved, it takes no press', async ({page}) => {
  await open(page, '/settings');
  await tick(local(page), DENY, '이동');
  await ready(local(page));
  const reads = (await asked(page, 'settings.get')).length;
  await page.getByRole('link', {name: '설정'}).click();
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBeGreaterThan(reads);
  await page.waitForTimeout(1300);
  await ready(local(page));
  await expect(box(local(page), DENY, '이동')).toBeChecked();
  // Something comes above it, and at once a press on where the button is now.
  await page.evaluate(() => {
    document.querySelector('#save-local-policy').scrollIntoView({block: 'center'});
    const line = document.createElement('div');
    line.style.height = '60px';
    document.querySelector('#app').prepend(line);
  });
  await clickNow(page, page.locator('#save-local-policy'));
  expect(await asked(page, 'policy.local.set')).toEqual([]);
  await page.waitForTimeout(200);
  await ready(local(page));
  await press(page, '#save-local-policy');
  await sent(page, 'policy.local.set');
});

test('a read that fails after a save, or under an edit, does not take the edit away', async ({page, mode}) => {
  await open(page, '/settings');
  await (await shown(daysOf(page))).fill('9');
  await ready(local(page));
  await page.evaluate(() => {
    const w = window.__world;
    w.answers['settings.get'] = () => (w.failed = (w.failed || 0) + 1, {__error: {code: 'timeout', message: ''}});
  });
  await press(page, '#save-local-policy');
  await expect.poll(() => page.evaluate(() => window.__world.failed)).toBe(1);
  await expect(notice(page)).toContainText('수정하던 내용은 그대로 있습니다');
  await expect(daysOf(page)).toHaveValue('9');
  // It reads again by itself, and the edit still stands.
  await page.evaluate(() => delete window.__world.answers['settings.get']);
  await page.waitForTimeout(2500);
  await expect(daysOf(page)).toHaveValue('9');
  await press(page, '#save');
  await sent(page, 'settings.set');
  expect((await asked(page, 'settings.set'))[0].recording.maxAgeDays).toBe(9);
});

for (const [name, method, change] of [
  ['the synced settings', 'settings.sync.get', async (page) => tick(sync(page), '모든 기기: 항상 거부할 명령', '이동')],
  ['the relays', 'remote.browsers', async (page) => tick(sync(page), '모든 기기: 항상 거부할 명령', '이동')],
  ['the policy', 'policy.local.get', async (page) => tick(local(page), DENY, '이동')],
]) {
  test(`${name} that cannot be read after another save: the edit there stays`, async ({page, mode}) => {
      await open(page, '/settings');
    await change(page);
    await page.evaluate((m) => {
      window.__world.answers[m] = {__error: {code: 'timeout', message: ''}};
    }, method);
    await press(page, '#save');
    await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
    await page.waitForTimeout(300);
    const name = method === 'policy.local.get' ? [local(page), DENY] : [sync(page), '모든 기기: 항상 거부할 명령'];
    await expect(box(await shown(name[0]), name[1], '이동')).toBeChecked();
    await expect(page.locator('body')).not.toContainText('다른 곳에서 변경해');
  });
}

test('a part being saved cannot be changed until it is answered; the others can', async ({page, mode}) => {
  await open(page, '/settings', `(w) => { w.answers['settings.set'] = () => new Promise((ok) => (w.saved = () => ok({version: 'v2'}))) }`);
  await (await shown(daysOf(page))).fill('9');
  await press(page, '#save');
  await expect.poll(() => page.evaluate(() => typeof window.__world.saved)).toBe('function');
  await (await shown(daysOf(page))).click({force: true});
  await page.keyboard.type('77');
  await expect(daysOf(page)).toHaveValue('9');
  await tick(local(page), DENY, '이동');
  await page.evaluate(() => window.__world.saved());
  await expect(notice(page)).toHaveText('저장했습니다');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
  await page.waitForTimeout(200);
  await expect(box(local(page), DENY, '이동')).toBeChecked();
  await (await shown(daysOf(page))).fill('8');
  await expect(daysOf(page)).toHaveValue('8');
});

test('a part that was saved is not changed before it is read again', async ({page, mode}) => {
  await open(page, '/settings');
  await tick(local(page), DENY, '이동');
  await (await shown(daysOf(page))).fill('9');
  await page.evaluate(() => {
    const w = window.__world;
    w.answers['settings.get'] = () => new Promise((ok) => (w.late = () => ok({...w.fx.fixtures()['settings.get'], recording: {...w.fx.fixtures()['settings.get'].recording, maxAgeDays: 9}})));
  });
  await press(page, '#save');
  await expect(notice(page)).toHaveText('저장했습니다');
  await (await shown(daysOf(page))).click({force: true});
  await page.keyboard.type('5');
  await page.evaluate(() => window.__world.late());
  await page.waitForTimeout(300);
  await expect(daysOf(page)).toHaveValue('9');
  await expect(page.locator('body')).not.toContainText('다른 곳에서 변경해');
  await expect(box(local(page), DENY, '이동')).toBeChecked();
  await (await shown(daysOf(page))).fill('7');
  await expect(daysOf(page)).toHaveValue('7');
});

test('a part that is not edited and could not be read is not said to have changed', async ({page}) => {
  await open(page, '/settings');
  await page.evaluate(() => {
    const w = window.__world;
    w.answers['settings.sync.get'] = {__error: {code: 'internal', message: ''}};
    w.answers['settings.get'] = () => new Promise((ok) => (w.late = () => ok(w.fx.fixtures()['settings.get'])));
    w.fire('pegboard-changed', ['settings']);
  });
  await tick(local(page), DENY, '이동');
  await page.evaluate(() => window.__world.late());
  await page.waitForTimeout(300);
  await expect(page.locator('body')).not.toContainText('다른 곳에서');
  await expect(box(local(page), DENY, '이동')).toBeChecked();
});

test('a save that fails gives the part back as it was typed', async ({page}) => {
  await open(page, '/settings', refuse('settings.set', {code: 'bad_params', message: 'no'}));
  await (await shown(daysOf(page))).fill('0');
  await press(page, '#save');
  await expect(notice(page)).toContainText('저장하지 못했습니다');
  await expect(daysOf(page)).toHaveValue('0');
  await (await shown(daysOf(page))).fill('5');
  await expect(daysOf(page)).toHaveValue('5');
});

// The daemon's: one version for the whole of config.toml, new with each write.
const FILE = `(w, fx) => {
  const b = fx.fixtures();
  w.file = 1;
  const v = () => 'f' + w.file;
  const save = ({expectedVersion}) => expectedVersion === v() ? (w.file++, {version: v()}) : {__error: {code: 'conflict', message: ''}};
  w.answers['settings.get'] = () => ({...b['settings.get'], version: v()});
  w.answers['policy.local.get'] = () => ({...b['policy.local.get'], version: v()});
  w.answers['settings.set'] = save;
  w.answers['policy.local.set'] = save;
}`;

test('two parts saved one after the other, before the view is read again', async ({page, mode}) => {
  await open(page, '/settings', FILE);
  await (await shown(daysOf(page))).fill('9');
  await tick(local(page), DENY, '이동');
  await ready(local(page));
  await page.evaluate(() => window.__world.hold.add('remote.browsers'));
  await press(page, '#save');
  await expect(notice(page)).toHaveText('저장했습니다');
  await page.waitForTimeout(250);
  await ready(local(page));
  await press(page, '#save-local-policy');
  await expect.poll(() => page.evaluate(() => window.__world.file)).toBe(3);
  await expect(notice(page)).toHaveText('저장했습니다');
});

test('another place wrote the file between the two: the second save is a conflict', async ({page}) => {
  await open(page, '/settings', FILE);
  await tick(local(page), DENY, '이동');
  await ready(local(page));
  await page.evaluate(() => {
    window.__world.hold.add('remote.browsers');
    window.__world.file = 7;
  });
  await press(page, '#save-local-policy');
  await expect(notice(page)).toContainText('변경했습니다');
  expect(await page.evaluate(() => window.__world.file)).toBe(7);
});

test('an old read that comes late does not show what was before the save', async ({page, mode}) => {
  await open(page, '/settings', `(w, fx) => {
    const b = fx.fixtures();
    let deny = ['clipboard'];
    w.answers['policy.local.get'] = () => ({...b['policy.local.get'], policy: {...b['policy.local.get'].policy, deny}});
    w.answers['policy.local.set'] = ({policy}) => ((deny = policy.deny), {version: 'p2'});
  }`);
  await ready(local(page));
  await page.evaluate(() => {
    const w = window.__world;
    w.answers['settings.get'] = () => new Promise((ok) => (w.old = () => ok(w.fx.fixtures()['settings.get'])));
    w.fire('pegboard-changed', ['settings']);
    delete w.answers['settings.get'];
  });
  await tick(local(page), DENY, '이동');
  await press(page, '#save-local-policy');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(3);
  await page.waitForTimeout(200);
  await page.evaluate(() => window.__world.old());
  await page.waitForTimeout(300);
  await expect(box(local(page), DENY, '이동')).toBeChecked();
});

test('typing goes on while another part is read again', async ({page}) => {
  await open(page, '/settings', `(w) => { w.answers['policy.local.set'] = () => new Promise((ok) => (w.saved = () => ok({version: 'p2'}))) }`);
  await ready(local(page));
  await press(page, '#save-local-policy');
  const add = page.getByRole('textbox', {name: '추가할 도메인', exact: true});
  await add.click();
  await page.keyboard.type('first');
  await page.evaluate(() => window.__world.saved());
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
  await page.waitForTimeout(300);
  await page.keyboard.type('.second');
  await expect(add).toHaveValue('first.second');
});

// The synced settings, each save waiting for the dialog: window.__world.approve(). A version that
// is not the last one is a conflict.
const DIALOG = `(w, fx) => {
  const b = fx.fixtures();
  let {version, settings} = b['settings.sync.get'];
  w.all = () => ({version, settings});
  w.answers['settings.sync.get'] = () => ({version, settings});
  w.answers['settings.sync.set'] = (p) => new Promise((ok) => (w.approve = () => {
    if (p.basedOn !== version) return ok({__error: {code: 'conflict', message: ''}});
    settings = p.settings;
    ok({version: ++version});
  }));
}`;
const syncDays = (page) => sync(page).locator('input[type="number"]').first();
const approve = async (page) => {
  await expect.poll(() => page.evaluate(() => typeof window.__world.approve)).toBe('function');
  await page.evaluate(() => {
    const f = window.__world.approve;
    delete window.__world.approve;
    f();
  });
};
const failing = (page) => page.evaluate(() => {
  window.__world.answers['settings.get'] = {__error: {code: 'timeout', message: ''}};
});

test('a view opened while a save waits does not undo it once it is approved', async ({page, mode}) => {
  await open(page, '/settings', DIALOG);
  await (await shown(syncDays(page))).fill('55');
  await ready(sync(page));
  await press(page, '#save-sync');
  await expect.poll(() => page.evaluate(() => typeof window.__world.approve)).toBe('function');
  await page.getByRole('link', {name: '기기'}).click();
  await page.getByRole('link', {name: '설정'}).click();
  await expect(syncDays(page)).toHaveValue('14');
  await tick(sync(page), '모든 기기: 항상 거부할 명령', '이동');
  await ready(sync(page));
  await page.evaluate(() => window.__world.hold.add('settings.get'));
  await approve(page);
  await page.waitForTimeout(400);
  await ready(sync(page));
  await press(page, '#save-sync');
  await approve(page);
  await expect(notice(page)).toContainText('변경했습니다');
  expect(await page.evaluate(() => window.__world.all().settings.recording.maxAgeDays)).toBe(55);
});

test('a part that waits for the dialog stays shut when another part cannot be read', async ({page, mode}) => {
  await open(page, '/settings', DIALOG);
  await (await shown(syncDays(page))).fill('55');
  await ready(sync(page));
  await press(page, '#save-sync');
  await (await shown(daysOf(page))).fill('9');
  await failing(page);
  await press(page, '#save');
  await expect(notice(page)).toContainText(/불러오지 못했습니다|저장했습니다/);
  await page.waitForTimeout(300);
  await (await shown(syncDays(page))).click({force: true});
  await page.keyboard.type('77');
  await expect(syncDays(page)).toHaveValue('55');
});

test('a part that waits stays when the others are drawn again, and is given back on a no', async ({page, mode}) => {
  await open(page, '/settings', `(w) => { w.answers['settings.sync.set'] = () => new Promise((ok) => (w.no = () => ok({__error: {code: 'denied', message: ''}}))) }`);
  await ready(sync(page));
  await press(page, '#save-sync');
  // Another device writes meanwhile, and another part is saved here.
  await page.evaluate(() => {
    const g = window.__world.fx.fixtures()['settings.sync.get'];
    window.__world.answers['settings.sync.get'] = {version: 9, settings: {...g.settings, recording: {...g.settings.recording, maxAgeDays: 3}}};
  });
  await press(page, '#save');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
  await page.waitForTimeout(300);
  await page.evaluate(() => window.__world.no());
  await expect(notice(page)).toHaveText('확인 창에서 취소해 변경하지 않았습니다');
  await page.waitForTimeout(1300);
  // It shows the old values still: its save must not pass for the new version.
  if ((await syncDays(page).inputValue()) === '14') {
    await press(page, '#save-sync');
    await expect.poll(async () => (await asked(page, 'settings.sync.set')).length).toBe(2);
    expect((await asked(page, 'settings.sync.set'))[1].basedOn).toBe(3);
  }
});

test('an edit made on top of one’s own save is not said to be changed elsewhere', async ({page, mode}) => {
  await open(page, '/settings', FILE.replace('const save =', "let days = 14; w.days = () => days; const save =")
    .replace("({...b['settings.get'], version: v()})", "({...b['settings.get'], recording: {...b['settings.get'].recording, maxAgeDays: days}, version: v()})")
    .replace("w.answers['settings.set'] = save;", "w.answers['settings.set'] = (p) => ((days = p.recording.maxAgeDays), save(p));"));
  await tick(local(page), DENY, '이동');
  await (await shown(daysOf(page))).fill('9');
  await page.evaluate(() => {
    window.__world.read = window.__world.answers['settings.get'];
    window.__world.answers['settings.get'] = {__error: {code: 'timeout', message: ''}};
  });
  await press(page, '#save');
  await expect(notice(page)).toContainText('수정하던 내용은 그대로 있습니다');
  await (await shown(daysOf(page))).fill('8');
  await page.evaluate(() => (window.__world.answers['settings.get'] = window.__world.read));
  await page.waitForTimeout(2600);
  await expect(daysOf(page)).toHaveValue('8');
  await expect(box(local(page), DENY, '이동')).toBeChecked();
  await expect(page.locator('body')).not.toContainText('다른 곳에서');
  await press(page, '#save');
  await expect.poll(() => page.evaluate(() => window.__world.days())).toBe(8);
  await expect(notice(page)).toHaveText('저장했습니다');
});

test('what another place put back to how it was before one’s own save is a change too', async ({page, mode}) => {
  await open(page, '/settings', `(w, fx) => {
    const b = fx.fixtures();
    let deny = ['clipboard'], n = 1;
    w.deny = () => deny;
    w.write = (d) => { deny = d; n++; };
    w.answers['policy.local.get'] = () => ({version: 'f' + n, policy: {...b['policy.local.get'].policy, deny}});
    w.answers['settings.get'] = () => ({...b['settings.get'], version: 'f' + n});
    w.answers['policy.local.set'] = (p) => p.expectedVersion === 'f' + n
      ? (w.write(p.policy.deny), {version: 'f' + n}) : {__error: {code: 'conflict', message: ''}};
  }`);
  await (await shown(daysOf(page))).fill('9');
  await tick(local(page), DENY, '클립보드');
  await ready(local(page));
  await page.evaluate(() => {
    window.__world.read = window.__world.answers['settings.get'];
    window.__world.answers['settings.get'] = {__error: {code: 'timeout', message: ''}};
  });
  await press(page, '#save-local-policy');
  await expect(notice(page)).toContainText('수정하던 내용은 그대로 있습니다');
  expect(await page.evaluate(() => window.__world.deny())).toEqual([]);
  await tick(local(page), DENY, '이동');
  await page.evaluate(() => {
    window.__world.write(['clipboard']);
    window.__world.answers['settings.get'] = window.__world.read;
  });
  await expect(page.getByText('수정하던 내용은 저장하지 않았습니다')).toHaveCount(1, {timeout: 8000});
  await expect(box(local(page), DENY, '클립보드')).toBeChecked();
  expect(await page.evaluate(() => window.__world.deny())).toEqual(['clipboard']);
});

test('a save approved after the person left does not draw the view they are in', async ({page, mode}) => {
  await open(page, '/settings', DIALOG);
  await ready(sync(page));
  await press(page, '#save-sync');
  await expect.poll(() => page.evaluate(() => typeof window.__world.approve)).toBe('function');
  await page.getByRole('link', {name: '기기'}).click();
  await expect(page.locator('[data-member]').first()).toBeVisible();
  const reads = (await asked(page, 'account.members')).length;
  await approve(page);
  await expect(notice(page)).toHaveText('저장했습니다');
  await page.waitForTimeout(200);
  expect(await asked(page, 'account.members')).toHaveLength(reads);
});

test('다시 시도 reads its own part and keeps the edits of the others', async ({page, mode}) => {
  test.skip(mode !== 'on', 'app.js has no such button');
  await open(page, '/settings', refuse('settings.sync.get', {code: 'timeout', message: ''}));
  const days = page.locator('[data-scope="device"] input[type="number"]').first();
  await days.fill('77');
  await page.evaluate(() => delete window.__world.answers['settings.sync.get']);
  await (await shown(sync(page))).getByRole('button', {name: '다시 시도'}).click();
  await expect(page.locator('#save-sync')).toBeVisible();
  await expect(days).toHaveValue('77');
});

test('the link of the view shown keeps it up while it is read again', async ({page}) => {
  await open(page, '/settings');
  await expect(page.locator('#save')).toBeVisible();
  await page.evaluate(() => window.__world.hold.add('settings.sync.get'));
  await page.getByRole('link', {name: '설정'}).click();
  await page.waitForTimeout(200);
  await expect(page.locator('#save')).toBeVisible();
});

test('a conflict is said and the view read again', async ({page}) => {
  await open(page, '/settings', refuse('settings.set', {code: 'conflict', message: 'changed'}));
  await press(page, '#save');
  await expect(notice(page)).toHaveText('저장하지 못했습니다. 다른 곳에서 설정을 변경했습니다. 새 값을 확인하고 다시 저장하세요.');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
});

test('too much at once says how to go on, and 취소 is quiet', async ({page}) => {
  await open(page, '/settings', refuse('settings.sync.set', {code: 'bad_params', message: 'too many changed lines'}));
  await ready(sync(page));
  await press(page, '#save-sync');
  await expect(notice(page)).toContainText('여러 번 나눠 저장하세요');
  await page.evaluate(() => (window.__world.answers['settings.sync.set'] = {__error: {code: 'denied', message: ''}}));
  await page.waitForTimeout(250);
  await ready(sync(page));
  await press(page, '#save-sync');
  await expect(notice(page)).toHaveText('확인 창에서 취소해 변경하지 않았습니다');
});

test('no account, no 모든 기기; a part that could not be read says so', async ({page}) => {
  await open(
    page,
    '/settings',
    `(w) => {
      w.answers['remote.browsers'] = {__error: {code: 'no_account', message: ''}};
      w.answers['policy.local.get'] = {__error: {code: 'timeout', message: ''}};
    }`,
  );
  await expect(page.locator('#save')).toBeVisible();
  await expect(page.getByText('이 기기의 정책을 불러오지 못했습니다')).toBeVisible();
  await expect(sync(page)).toHaveCount(0);
  expect(await asked(page, 'settings.sync.get')).toEqual([]);
});

test('all devices could not be read, or is behind', async ({page}) => {
  await open(page, '/settings', refuse('settings.sync.get', {code: 'timeout', message: 'slow'}));
  await expect(sync(page)).toContainText('모든 기기 설정을 불러오지 못했습니다. 데몬이 응답하지 않았습니다. (timeout) slow');
  await expect(page.locator('#save-sync')).toHaveCount(0);
  await page.evaluate(() => {
    window.__world.answers['settings.sync.get'] = {version: 3, behind: {version: 4, since: '2026-12-22T00:00:00Z'}};
    window.__world.fire('pegboard-changed', ['settings']);
  });
  await expect(sync(page)).toContainText('이 기기에서 새 설정(버전 4)을 받지 못했습니다');
});

test('text of a relay or the daemon never becomes HTML', async ({page}) => {
  const evil = '<img src=x onerror="window.pwned=1"><b>x</b>';
  await open(
    page,
    '/settings',
    `(w, fx) => {
      const evil = ${JSON.stringify(evil)};
      const b = fx.fixtures();
      w.answers['remote.browsers'] = {browsers: [{browser: fx.OFFICE, name: evil, levels: []}]};
      const s = b['settings.get'];
      w.answers['settings.get'] = {...s, recording: {...s.recording, screenOffDomains: [evil]},
        classDefaults: {[evil]: evil, constructor: 'toString'}, status: {version: evil, chromeVersion: evil}};
      w.answers['settings.sync.get'] = {version: 3, behind: {version: evil, since: evil}, settings: {
        recording: {screenOffDomains: [evil]}, relays: {[fx.OFFICE]: {profiles: [evil]}}}};
    }`,
  );
  await expect(sync(page)).toContainText('<img src=x');
  await page.waitForTimeout(300);
  expect(
    await page.evaluate(() => [typeof window.pwned, document.querySelectorAll('main img, main b, main script').length]),
  ).toEqual(['undefined', 0]);
});

test('the focus goes to the heading after a link, and the view is let go after', async ({page, mode}) => {
  await open(page, '/');
  await page.getByRole('link', {name: '설정'}).click();
  await expect(page.locator('h2:focus')).toHaveText(mode === 'on' ? '설정' : '이 기기');
  await page.getByRole('link', {name: '세션'}).click();
  await expect(page.locator('#save')).toHaveCount(0);
  await page.goBack();
  await expect(page.locator('#save')).toBeVisible();
});

test('nothing goes past the side of a narrow window', async ({page, mode}) => {
  test.skip(mode !== 'on', 'app.js: settings go 70px past at 390px');
  await page.setViewportSize({width: 390, height: 844});
  await open(page, '/settings');
  await ready(local(page));
  const right = await page.evaluate(() =>
    Math.max(...[...document.querySelectorAll('.pilot-settings *')].map((e) => e.getBoundingClientRect().right)),
  );
  expect(Math.round(right)).toBeLessThanOrEqual(390);
});

test('by keyboard alone: a number, a box, a domain and the saves', async ({page, browserName}) => {
  test.skip(browserName === 'webkit', 'Safari does not Tab to buttons unless the person turns it on');
  test.slow();
  await open(page, '/settings');
  await ready(local(page));
  const tabTo = async (target) => {
    for (let i = 0; i < 120; i++) {
      if (await target.evaluate((e) => e === document.activeElement || e.contains(document.activeElement))) return;
      await page.keyboard.press('Tab');
    }
    throw new Error('Tab does not reach it');
  };
  await tabTo(page.locator('[data-scope="device"] input[type="number"]').first());
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.type('9');
  await tabTo(page.getByRole('textbox', {name: '추가할 도메인', exact: true}));
  await page.keyboard.type('shop.example');
  await tabTo(page.getByRole('button', {name: '추가', exact: true}));
  await page.keyboard.press('Space');
  await expect(local(page)).toHaveAttribute('data-ready', 'false');
  await tabTo(group(local(page), '항상 거부할 명령').getByRole('checkbox').first());
  await page.keyboard.press('Space');
  await ready(local(page));
  await tabTo(page.locator('#save-local-policy'));
  await page.keyboard.press('Enter');
  await sent(page, 'policy.local.set');
  expect((await asked(page, 'policy.local.set'))[0].policy.deny).toEqual(['navigate', 'clipboard']);
  // The last button is below what the window shows: Tab scrolls to it, and it stays unlocked.
  await page.waitForTimeout(300);
  await ready(sync(page));
  await tabTo(page.locator('#save-sync'));
  await page.keyboard.press('Enter');
  await sent(page, 'settings.sync.set');
});

test('a relay that comes or goes does not take an edit of the synced settings', async ({page}) => {
  await open(page, '/settings');
  await tick(sync(page), '모든 기기: 항상 거부할 명령', '이동');
  await page.evaluate(() => {
    const b = window.__world.fx.fixtures()['remote.browsers'];
    b.browsers[0].online = false;
    b.browsers[0].version = '0.9.9';
    window.__world.answers['remote.browsers'] = b;
  });
  await press(page, '#save');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
  await page.waitForTimeout(300);
  await expect(box(await shown(sync(page)), '모든 기기: 항상 거부할 명령', '이동')).toBeChecked();
});

for (const [name, method, part, save] of [
  ['policy', 'policy.local.get', local, '#save-local-policy'],
  ['synced settings', 'settings.sync.get', sync, '#save-sync'],
]) {
  test(`the ${name} read by 다시 시도 is saved with the version of that read`, async ({page, mode}) => {
    test.skip(mode === 'off', 'only the React page has the button');
    await open(page, '/settings', refuse(method, {code: 'internal', message: ''}));
    await page.evaluate((m) => delete window.__world.answers[m], method);
    await (await shown(part(page))).getByRole('button', {name: '다시 시도'}).click();
    const words = method === 'policy.local.get' ? DENY : '모든 기기: 항상 거부할 명령';
    await tick(part(page), words, '이동');
    // Another part is saved between: the edit stays.
    await press(page, '#save');
    await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
    await page.waitForTimeout(300);
    await expect(box(await shown(part(page)), words, '이동')).toBeChecked();
    await ready(part(page));
    await page.locator(save).click();
    const set = method.replace(/get$/, 'set');
    await sent(page, set);
    const [params] = await asked(page, set);
    expect(params.expectedVersion ?? params.basedOn).toBe(method === 'policy.local.get' ? '142-0123456789abcdef' : 3);
  });
}

test('a relay that joins while the synced settings are edited', async ({page}) => {
  await open(page, '/settings');
  await tick(sync(page), '모든 기기: 항상 거부할 명령', '이동');
  await page.evaluate(() => {
    const b = window.__world.fx.fixtures()['remote.browsers'];
    b.browsers.push({browser: 'r_' + 'e'.repeat(16), name: 'new-mac', online: true, version: '1', levels: []});
    window.__world.answers['remote.browsers'] = b;
  });
  await press(page, '#save');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
  await page.waitForTimeout(300);
  await expect(box(await shown(sync(page)), '모든 기기: 항상 거부할 명령', '이동')).toBeChecked();
});

test('다시 시도 answered after the view was read again changes nothing', async ({page, mode}) => {
  test.skip(mode === 'off', 'only the React page has the button');
  await open(page, '/settings', refuse('policy.local.get', {code: 'internal', message: ''}));
  await page.evaluate(() => {
    const w = window.__world;
    w.policy = w.fx.fixtures()['policy.local.get'];
    w.answers['policy.local.get'] = () => new Promise((ok) => (w.late = () => ok({version: 'later', policy: {...w.policy.policy, deny: ['eval']}})));
  });
  await local(page).getByRole('button', {name: '다시 시도'}).click();
  await expect.poll(() => page.evaluate(() => typeof window.__world.late)).toBe('function');
  await page.evaluate(() => {
    const w = window.__world;
    w.answers['policy.local.get'] = w.policy;
    w.fire('pegboard-changed', ['settings']);
  });
  await expect(page.locator('#save-local-policy')).toBeVisible();
  await page.evaluate(() => window.__world.late());
  await tick(local(page), DENY, '이동');
  await page.waitForTimeout(250);
  await ready(local(page));
  await press(page, '#save-local-policy');
  await sent(page, 'policy.local.set');
  expect((await asked(page, 'policy.local.set'))[0].expectedVersion).toBe('142-0123456789abcdef');
});
