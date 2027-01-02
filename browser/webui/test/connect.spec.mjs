// Connecting an agent: the setting that is copied is one `pegboard mcp` takes, and opens what was
// typed and nothing else. (React only.) The clipboard is the test daemon's `copy`, never this
// machine's.
import {readFileSync} from 'node:fs';
import {hostIn, isHost} from '../src/hosts.ts';
import {asked, expect, open, test} from './page.mjs';

test.beforeEach(({mode}) => test.skip(mode === 'off', 'the older page does not say how'));

const json = (name) => JSON.parse(readFileSync(new URL(name, import.meta.url), 'utf8'));
const INSTALLED = '/Applications/Pegboard.app/Contents/Helpers/pegboard';
const first = (connect = `{command: '${INSTALLED}', moveFirst: false, requireAllowDomain: false, forceNoLocalhost: false}`) => `(w, fx) => {
  w.answers.overview = () => ({...fx.overview([]), sessions: [], storage: {totalBytes: 0, keptBytes: 0}, connect: ${connect}});
  w.answers['remote.browsers'] = {__error: {code: 'no_account'}};
}`;
const field = (page) => page.getByLabel(/^열 수 있는 도메인/);
const copy = (page) => page.getByRole('button', {name: /^(설정 복사|복사됨)$/});
const setting = (page) => page.getByLabel('MCP 설정');
const copied = (page) => asked(page, 'copy');

test('hosts are judged as the daemon judges them', () => {
  const {ok, bad} = json('hosts.json');
  expect(ok.filter((h) => !isHost(h))).toEqual([]);
  expect(bad.filter((h) => isHost(h))).toEqual([]);
});

test('the host someone likely meant is one the daemon takes, or none', () => {
  const {bad} = json('hosts.json');
  for (const h of bad) expect(hostIn(h) === null || isHost(hostIn(h)), h).toBe(true);
  for (const [typed, meant] of [
    ['https://shop.example/list?q=1#top', 'shop.example'], ['HTTPS://me:pw@Shop.Example:8443', 'shop.example'],
    ['*.shop.example', 'shop.example'], ['shop.example:80', 'shop.example'], ['shop.example.', 'shop.example'],
    ['shop.example/list', 'shop.example'], ['한글.한국', 'xn--bj0bj06e.xn--3e0b707e'], ['[::1]', '::1'],
    ['1', null], ['--allow-private-network', null], ['"shop.example"', null], ['*', null], ['', null], ['file:///etc/passwd', null],
  ]) expect(hostIn(typed), typed).toBe(meant);
});

for (const {typed, setting: want} of json('mcp-settings.json')) {
  test(`what is copied for ${JSON.stringify(typed)} is the setting, whole`, async ({page}) => {
    await open(page, '/', first());
    await expect(page.getByRole('heading', {name: '에이전트를 연결하세요'})).toBeVisible();
    if (typed) await field(page).fill(typed);
    await expect(setting(page)).toHaveText(want);
    await copy(page).click();
    expect(await copied(page)).toEqual([[want]]);
    await expect(copy(page)).toHaveText('복사됨');
    JSON.parse(want);
  });
}

for (const [typed, why] of [
  ['https://shop.example/list?q=1', '주소와 포트 없이 도메인만 입력하세요: shop.example'],
  ['localhost:3000', '주소와 포트 없이 도메인만 입력하세요: localhost'],
  ['*.shop.example', '와일드카드는 사용할 수 없습니다. 하위 도메인은 이미 포함됩니다. 다음과 같이 입력하세요: shop.example'],
  ['한글.한국', '영문이 아닌 도메인은 변환한 이름으로 입력하세요: xn--bj0bj06e.xn--3e0b707e'],
  ['shop.example --allow-private-network', '사용할 수 없는 도메인입니다: ‘--allow-private-network’'],
  ['--allow=eval', '사용할 수 없는 도메인입니다: ‘--allow=eval’'],
  ['"shop.example"', '사용할 수 없는 도메인입니다: ‘"shop.example"’'],
  ['shop.example","--allow-private-network', '사용할 수 없는 도메인입니다: ‘shop.example"’'],
  ['*', '사용할 수 없는 도메인입니다: ‘*’'],
  ['1', '사용할 수 없는 도메인입니다: ‘1’'],
  [' , ,', '도메인을 입력하세요.'],
  ['<b>x</b>\u202e', '사용할 수 없는 도메인입니다: ‘<b>x</b>�’'],
]) {
  test(`${JSON.stringify(typed)} is not copied, and why is said`, async ({page}) => {
    await open(page, '/', first());
    await field(page).fill(typed);
    await expect(copy(page)).toBeDisabled();
    await expect(page.getByText(why, {exact: true})).toBeVisible();
    await expect(field(page)).toHaveAttribute('aria-invalid', 'true');
    await expect(setting(page)).toHaveCount(0);
    await field(page).press('Enter');
    await copy(page).click({force: true});
    expect(await copied(page)).toEqual([]);
    // Mended, it is a setting again.
    await field(page).fill('shop.example');
    await expect(setting(page)).toContainText('"--allow-domain","shop.example"');
    await expect(copy(page)).toBeEnabled();
  });
}

test('a name of one label is taken, and how wide it is said', async ({page}) => {
  await open(page, '/', first());
  await field(page).fill('com');
  await expect(page.getByText('‘com’: 이 이름으로 끝나는 모든 사이트를 열 수 있습니다.')).toBeVisible();
  await field(page).fill('localhost, 10.0.0.1, ::1, shop.example');
  await expect(setting(page)).toContainText('localhost,10.0.0.1,::1,shop.example');
  await expect(page.getByText(/이 이름으로 끝나는/)).toHaveCount(0);
});

test('more than the browser copies is said before', async ({page}) => {
  await open(page, '/', first());
  await field(page).fill(Array.from({length: 300}, (_, i) => `site-${i}.example`).join(' '));
  await expect(page.getByText('도메인이 너무 많아 복사할 수 없습니다.')).toBeVisible();
  await expect(copy(page)).toBeDisabled();
});

test('a copy that failed is said, and the button does not say it was done', async ({page}) => {
  await open(page, '/', first());
  await page.evaluate(() => (window.__world.copyError = {code: 'too_soon'}));
  await copy(page).click();
  await expect(page.locator('#notice')).toContainText('복사하지 못했습니다.');
  await expect(copy(page)).toHaveText('설정 복사');
});

const open_ = '하위 도메인도 포함합니다. ';
for (const [name, connect, words] of [
  ['this machine closes nothing more', '{}', `${open_}비우면 모든 공개 사이트와 localhost를 열 수 있습니다.`],
  ['localhost is closed by the policy', '{forceNoLocalhost: true}', `${open_}비우면 모든 공개 사이트를 열 수 있습니다.`],
  ['an older daemon does not say the policy', 'undefined', `${open_}비우면 이 기기의 정책이 차단하지 않는 모든 공개 사이트와 localhost를 열 수 있습니다.`],
]) {
  test(`what an empty field means: ${name}`, async ({page}) => {
    await open(page, '/', first(connect));
    await expect(page.getByText(words, {exact: true})).toBeVisible();
    await expect(page.getByLabel('열 수 있는 도메인 (선택)')).toBeVisible();
    await expect(copy(page)).toBeEnabled();
  });
}

test('where every session needs a domain, an empty field is no setting', async ({page}) => {
  await open(page, '/', first('{requireAllowDomain: true}'));
  await expect(page.getByText('하위 도메인도 포함합니다. 이 기기의 정책에 따라 하나 이상 입력해야 합니다.')).toBeVisible();
  await expect(page.getByLabel('열 수 있는 도메인', {exact: true})).toBeVisible();
  await expect(copy(page)).toBeDisabled();
  await expect(setting(page)).toHaveCount(0);
  await field(page).fill('shop.example');
  await copy(page).click();
  expect(await copied(page)).toHaveLength(1);
});

test('the command is where the app is', async ({page}) => {
  const at = '/Users/me/My Apps "1"/Pegboard.app/Contents/Helpers/pegboard';
  await open(page, '/', first(JSON.stringify({command: at})));
  await copy(page).click();
  const [[text]] = await copied(page);
  expect(JSON.parse(text).mcpServers.pegboard.command).toBe(at);
  await expect(page.getByText(/command의 경로를 수정하세요/)).toHaveCount(0);
});

test('an app that is not in its place yet is told to be moved', async ({page}) => {
  await open(page, '/', first('{command: null, moveFirst: true}'));
  await expect(page.getByText(/^Pegboard가 아직 응용 프로그램 폴더에 없습니다\./)).toBeVisible();
  await expect(setting(page)).toContainText(INSTALLED);
});

for (const command of ['undefined', 'null', '7', '"/x\\u202e/pegboard"']) {
  test(`a place that is not known (${command}) is the usual one, with a word on it`, async ({page}) => {
    await open(page, '/', first(`{command: ${command}}`));
    await expect(setting(page)).toContainText(INSTALLED);
    await expect(page.getByText('Pegboard가 응용 프로그램 폴더에 없으면 command의 경로를 수정하세요.')).toBeVisible();
  });
}

test('what was typed stays when the view is read again', async ({page}) => {
  await open(page, '/', first());
  await field(page).fill('shop.example');
  const before = (await asked(page, 'overview')).length;
  await page.evaluate(() => window.__world.fire('pegboard-changed', ['sessions']));
  await expect.poll(async () => (await asked(page, 'overview')).length).toBeGreaterThan(before);
  await expect(field(page)).toHaveValue('shop.example');
  await expect(field(page)).toBeFocused();
});

test('later, a button goes to the same place in the settings', async ({page}) => {
  await page.setViewportSize({width: 1100, height: 700});
  await open(page, '/', `(w, fx) => { w.answers.overview = () => ({...fx.overview([]), sessions: []}) }`);
  await expect(page.getByText('열린 세션이 없습니다')).toBeVisible();
  await page.getByRole('button', {name: '에이전트 연결 방법'}).click();
  await expect(page).toHaveURL(/\/settings$/);
  await expect(page.getByRole('heading', {name: '에이전트 연결'})).toBeFocused();
  await expect(copy(page)).toBeInViewport({ratio: 1});
  await copy(page).click();
  expect(await copied(page)).toHaveLength(1);
});

test('a domain typed in the settings is no change of them', async ({page}) => {
  await open(page, '/settings', '(w, fx) => { w.answers.overview = () => fx.overview([]) }');
  await field(page).fill('shop.example');
  await expect(page.locator('[data-dirty="true"]')).toHaveCount(0);
  await expect(setting(page)).toContainText('shop.example');
});
