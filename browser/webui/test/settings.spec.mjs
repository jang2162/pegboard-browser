// The settings view: what is read is what is shown, what is shown is what is sent.
import {asked, clickNow, expect, open, ready, test} from './page.mjs';

const sent = (page, method) => expect.poll(() => asked(page, method)).toHaveLength(1);
const notice = (page) => page.locator('#notice');
const local = (page) => page.locator('section.local-policy');
const sync = (page) => page.locator('section.sync');
const group = (scope, name) => scope.getByRole('group', {name, exact: true});

test('saving untouched sends what was read', async ({page}) => {
  await open(page, '/settings');
  await ready(sync(page));
  await page.locator('#save').click();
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
  await page.locator('#save-local-policy').click();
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
  await page.locator('#save-sync').click();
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
  await expect(notice(page)).toHaveText('저장했습니다 (4판)');
});

test('edits of this machine are sent as typed', async ({page}) => {
  await open(page, '/settings');
  const device = page.locator('[data-scope="device"]');
  const numbers = device.locator('input[type="number"]');
  await numbers.nth(0).fill('7');
  await numbers.nth(1).fill('2.55');
  await numbers.nth(2).fill('0.3');
  await device.getByRole('textbox', {name: '더할 도메인'}).fill('  Shop.Example ');
  await device.getByRole('button', {name: '더하기', exact: true}).click();
  await device.getByRole('listitem').filter({hasText: 'bank.example'}).getByRole('button', {name: /빼기/}).click();
  await page.locator('#save').click();
  await sent(page, 'settings.set');
  expect((await asked(page, 'settings.set'))[0].recording).toEqual({
    maxAgeDays: 7, maxTotalGb: 2.55, maxPerRecordingGb: 0.3, screenOffDomains: ['mail.example', 'shop.example'],
  });
});

test('the policy boxes are sent in the order of the list', async ({page}) => {
  await open(page, '/settings');
  const deny = group(local(page), '언제나 거부할 명령');
  await deny.getByText('업로드', {exact: true}).click();
  await deny.getByText('이동', {exact: true}).click();
  await deny.getByText('클립보드', {exact: true}).click();
  await local(page).getByText('localhost 막기').click();
  await ready(local(page));
  await page.locator('#save-local-policy').click();
  await sent(page, 'policy.local.set');
  const {policy} = (await asked(page, 'policy.local.set'))[0];
  expect(policy.deny).toEqual(['navigate', 'upload']);
  expect(policy.forceNoLocalhost).toBe(true);
  expect(policy.forbidPrivateNetwork).toBe(true);
});

test('all devices: emptied fields are none, each relay its own', async ({page}) => {
  await open(page, '/settings');
  const numbers = sync(page).locator('input[type="number"]');
  await numbers.nth(0).fill('');
  await numbers.nth(1).fill('');
  await numbers.nth(2).fill('5');
  const home = group(sync(page), 'home-mac: 거부할 명령');
  await home.getByText('클릭', {exact: true}).click();
  await ready(sync(page));
  await page.locator('#save-sync').click();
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
    await page.evaluate(() => window.__world.fire('pegboard-changed', ['settings']));
    await expect(part).toHaveAttribute('data-ready', 'false');
    await expect(page.locator(id)).toBeDisabled();
    await page.locator(id).scrollIntoViewIfNeeded();
    await clickNow(page, page.locator(id));
    expect(await asked(page, method)).toEqual([]);
    await ready(part);
    await page.locator(id).click();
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
  await page.locator('#save').click();
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBeGreaterThan(1);
  await expect(days).toHaveValue('14');
});

test('a box changed with the mouse is an edit too, in every part', async ({page}) => {
  await open(page, '/settings');
  const boxes = [
    [local(page), '언제나 거부할 명령', '이동'],
    [local(page), '녹화에 남기지 않을 것', '콘솔'],
    [sync(page), '모든 기기: 언제나 거부할 명령', '이동'],
    [sync(page), '모든 기기: 녹화에 남기지 않을 것', '콘솔'],
    [sync(page), 'office-mac: 거부할 명령', '이동'],
  ];
  for (const [i, [scope, name, box]] of boxes.entries()) {
    if (i) await page.reload();
    const target = group(scope, name).getByRole('checkbox', {name: box, exact: true});
    await group(scope, name).getByText(box, {exact: true}).click();
    await expect(target).toBeChecked();
    await page.evaluate(() => window.__world.fire('pegboard-changed', ['devices']));
    await page.waitForTimeout(250);
    await expect(target).toBeChecked();
    expect(await asked(page, 'settings.get')).toHaveLength(1);
  }
});

test('saving one part keeps the edits of the others, and their save goes through', async ({page, mode}) => {
  test.skip(mode !== 'on', 'app.js reads the whole view again');
  await open(page, '/settings', `(w, fx) => {
    const b = fx.fixtures();
    w.v = 1;
    w.answers['settings.get'] = () => ({...b['settings.get'], version: 'v' + w.v});
    w.answers['policy.local.get'] = () => ({...b['policy.local.get'], version: 'p' + w.v});
    w.answers['settings.set'] = () => ((w.v += 1), {});
  }`);
  const deny = group(local(page), '언제나 거부할 명령');
  await deny.getByText('이동', {exact: true}).click();
  await page.locator('#save').click();
  await expect(notice(page)).toHaveText('저장했습니다');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
  await page.waitForTimeout(200);
  await expect(deny.getByRole('checkbox', {name: '이동', exact: true})).toBeChecked();
  await ready(local(page));
  await page.locator('#save-local-policy').click();
  await sent(page, 'policy.local.set');
  const [{policy, expectedVersion}] = await asked(page, 'policy.local.set');
  expect(policy.deny).toEqual(['navigate', 'clipboard']);
  expect(expectedVersion).toBe('p2');
});

test('what another place changed replaces an edit after a save elsewhere', async ({page, mode}) => {
  test.skip(mode !== 'on', 'app.js reads the whole view again');
  await open(page, '/settings');
  const deny = group(local(page), '언제나 거부할 명령');
  await deny.getByText('이동', {exact: true}).click();
  await page.evaluate(() => {
    const p = window.__world.fx.fixtures()['policy.local.get'];
    window.__world.answers['policy.local.get'] = {version: 'p9', policy: {...p.policy, deny: ['eval']}};
  });
  await page.locator('#save').click();
  await expect(deny.getByRole('checkbox', {name: '스크립트 실행', exact: true})).toBeChecked();
  await expect(deny.getByRole('checkbox', {name: '이동', exact: true})).not.toBeChecked();
  await expect(page.getByText('고치던 것은 저장되지 않았습니다')).toHaveCount(1);
});

test('an edit that began while the view was read again stays', async ({page, mode}) => {
  test.skip(mode !== 'on', 'app.js draws over it');
  await open(page, '/settings');
  await page.evaluate(() => {
    const w = window.__world;
    w.answers['settings.get'] = () => new Promise((ok) => (w.late = () => ok(w.fx.fixtures()['settings.get'])));
    w.fire('pegboard-changed', ['settings']);
  });
  const deny = group(local(page), '언제나 거부할 명령');
  await deny.getByText('이동', {exact: true}).click();
  await page.evaluate(() => window.__world.late());
  await page.waitForTimeout(300);
  await expect(deny.getByRole('checkbox', {name: '이동', exact: true})).toBeChecked();
});

test('다시 시도 reads its own part and keeps the edits of the others', async ({page, mode}) => {
  test.skip(mode !== 'on', 'app.js has no such button');
  await open(page, '/settings', refuse('settings.sync.get', {code: 'timeout', message: ''}));
  const days = page.locator('[data-scope="device"] input[type="number"]').first();
  await days.fill('77');
  await page.evaluate(() => delete window.__world.answers['settings.sync.get']);
  await page.getByRole('button', {name: '다시 시도'}).click();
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

const refuse = (method, error) => `(w) => { w.answers[${JSON.stringify(method)}] = {__error: ${JSON.stringify(error)}} }`;

test('a conflict is said and the view read again', async ({page}) => {
  await open(page, '/settings', refuse('settings.set', {code: 'conflict', message: 'changed'}));
  await page.locator('#save').click();
  await expect(notice(page)).toHaveText('다른 곳에서 설정이 바뀌었습니다. 다시 읽었으니 확인하고 다시 저장하세요.');
  await expect.poll(async () => (await asked(page, 'settings.get')).length).toBe(2);
});

test('too much at once says how to go on, and 취소 is quiet', async ({page}) => {
  await open(page, '/settings', refuse('settings.sync.set', {code: 'bad_params', message: 'too many changed lines'}));
  await ready(sync(page));
  await page.locator('#save-sync').click();
  await expect(notice(page)).toContainText('몇 칸씩 나눠 저장하세요');
  await page.evaluate(() => (window.__world.answers['settings.sync.set'] = {__error: {code: 'denied', message: ''}}));
  await page.waitForTimeout(250);
  await ready(sync(page));
  await page.locator('#save-sync').click();
  await expect(notice(page)).toHaveText('바꾸지 않았습니다(확인 창에서 취소)');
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
  await expect(page.getByText('이 기기의 정책을 읽지 못했습니다')).toBeVisible();
  await expect(sync(page)).toHaveCount(0);
  expect(await asked(page, 'settings.sync.get')).toEqual([]);
});

test('all devices could not be read, or is behind', async ({page}) => {
  await open(page, '/settings', refuse('settings.sync.get', {code: 'timeout', message: 'slow'}));
  await expect(sync(page)).toContainText('모든 기기 설정을 읽지 못했습니다: 데몬이 제때 답하지 않았습니다 (timeout) — slow');
  await expect(page.locator('#save-sync')).toHaveCount(0);
  await page.evaluate(() => {
    window.__world.answers['settings.sync.get'] = {version: 3, behind: {version: 4, since: '2026-12-22T00:00:00Z'}};
    window.__world.fire('pegboard-changed', ['settings']);
  });
  await expect(sync(page)).toContainText('이 기기가 새 판(4)을 받지 못해');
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

test('the focus goes to the heading after a link, and the view is let go after', async ({page}) => {
  await open(page, '/');
  await page.getByRole('link', {name: '설정'}).click();
  await expect(page.locator('h2:focus')).toHaveText('이 기기');
  await page.getByRole('link', {name: '지금'}).click();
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
  await tabTo(page.getByRole('textbox', {name: '더할 도메인', exact: true}));
  await page.keyboard.type('shop.example');
  await tabTo(page.getByRole('button', {name: '더하기', exact: true}));
  await page.keyboard.press('Space');
  await expect(local(page)).toHaveAttribute('data-ready', 'false');
  await tabTo(group(local(page), '언제나 거부할 명령').getByRole('checkbox').first());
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
