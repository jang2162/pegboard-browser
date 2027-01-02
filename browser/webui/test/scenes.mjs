// The page's views in the states worth looking at, under the names the pictures are kept by.
//   node test/scenes.mjs shoot <mode> <out> [engine] [repository root]
//   node test/scenes.mjs same <root a> <mode a> <root b> <mode b>   (DOM, requests and pixels)
// SCENES=<regular expression>: only the ones whose names match.
import {mkdirSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import * as playwright from '@playwright/test';
import {serve} from './server.mjs';

const err = (code, message = '') => `{__error: {code: '${code}', message: '${message}'}}`;
const only = (list, remote = '[]') => `w.answers.overview = () => fx.overview(${list}, ${remote});`;
const none = only('[]');
const noAccount = `w.answers['remote.browsers'] = ${err('no_account')};`;
const at = (sel) => (p) => p.locator(sel).first().evaluate((e) => e.scrollIntoView({block: 'start'}));
const press = (sel) => async (p) => {
  await p.waitForTimeout(1300);
  await p.locator(sel).first().click();
  await p.waitForTimeout(300);
};
// The account's settings are a tab of their own when React draws them.
const inSync = (act) => async (p) => {
  const tab = p.getByRole('tab', {name: '모든 기기'});
  if (await tab.count()) await tab.click();
  await act(p);
};
// (The cards are unlocked about 1.3 s after the page opens.)
const settled = 2500;
const OFFICE = 'r_' + 'c'.repeat(16);
const DETAIL = '/recordings/r_aaaaaaaa';
const detail = (change) => ({path: DETAIL, setup: `const m = fx.fixtures()['recordings.get'](); ${change} w.answers['recordings.get'] = () => m;`});
// (The live screen counts its images: `moving`.)
const remote = (setup) => ({path: `/remote/${OFFICE}/s_rmt2abcd`, moving: true, setup});
const levels = `const r = fx.fixtures()['remote.browsers'], b = r.browsers; w.answers['remote.browsers'] = r;`;
const FULL = `${levels} b[0].levels.push('screen.input'); const t = fx.fixtures()['remote.sessions'];
  t.sessions[0].targets = ['A'.repeat(32), 'B'.repeat(32)]; w.answers['remote.sessions'] = t;`;
const control = (p) => p.getByRole('button', {name: '조작', exact: true}).click();
// Nothing was ever recorded: how an agent is connected.
const first = `w.answers.overview = () => ({...fx.overview(), sessions: [], storage: {totalBytes: 0, keptBytes: 0}}); ${noAccount}`;
// (Where React draws it, a session closes at a second press.)
const close = async (p) => {
  await p.getByRole('button', {name: '세션 닫기'}).first().click();
  const again = p.getByRole('button', {name: '한 번 더 눌러 닫기'});
  if (await again.count()) await again.click();
};
// After the first press, once the button works again; the page's clock stands still from there, so
// that the press is not forgotten (ARMED_MS, 5 s).
const closeOnce = async (p) => {
  await p.getByRole('button', {name: '세션 닫기'}).first().click();
  await p.waitForTimeout(1300);
  await p.evaluate(() => {
    const now = performance.now();
    performance.now = () => now;
  });
};
const days = `const r = fx.fixtures()['recordings.list'].recordings[0];
  const at = (day, time, minutes, more) => ({...r, keep: false, failed: 0, human: 0,
    startedAt: new Date(\`2026-12-\${day}T\${time}:00+09:00\`).toISOString(),
    endedAt: new Date(Date.parse(\`2026-12-\${day}T\${time}:00+09:00\`) + minutes * 60000).toISOString(), ...more});
  w.answers['recordings.list'] = {total: 230, next: 'x', totalBytes: 2.84e9, keptBytes: 410e6, recordings: [
    at(22, '10:31', 0, {recordingId: 'r_aaaaaaa2', sessionId: 's_q7m3wxyz', sessionName: '사내 위키 정리', commands: 9, totalBytes: 12e6, endedAt: null, running: true}),
    at(22, '10:12', 37, {recordingId: 'r_aaaaaaa3', keep: true, failed: 1, human: 1}),
    at(21, '17:40', 64, {recordingId: 'r_aaaaaaa4', sessionId: 's_a2b3c4d5', sessionName: '항공권 비교', commands: 118, denied: 1, totalBytes: 211e6}),
    at(21, '09:05', 3, {recordingId: 'r_aaaaaaa5', sessionId: 's_e2f3g4h5', sessionName: '이슈 분류', commands: 12, totalBytes: 9e6}),
    at(18, '14:20', 21, {recordingId: 'r_aaaaaaa6', sessionId: 's_m2n3o4p5', sessionName: '로그인 시험', commands: 31, screen: 'pruned', totalBytes: 40e3}),
  ]};`;

export const SCENES = {
  now: {path: '/', dark: true, mobile: true},
  'now-sessions': {path: '/', setup: none},
  'now-empty': {path: '/', setup: `w.answers.overview = () => ({...fx.overview(), sessions: []}); ${noAccount}`},
  'now-first': {path: '/', setup: first, dark: true, mobile: true},
  'now-first-wrong': {path: '/', setup: first, act: async (p) => {
    const field = p.getByLabel(/^열 수 있는 도메인/);
    if (await field.count()) await field.fill('https://docs.example.com/guide');
  }},
  'now-close-once': {path: '/', setup: none, act: closeOnce},
  'now-loading': {path: '/', setup: `w.hold.add('overview');`},
  'now-error': {path: '/', setup: `w.answers.overview = ${err('timeout')};`},
  'now-remote-error': {path: '/', setup: `${none} w.answers['remote.sessions'] = ${err('timeout', 'relay is off')};`},
  'confirm-card-locked': {path: '/', setup: only('[fx.upload()]'), wait: 250},
  'confirm-card-upload': {path: '/', setup: only('[fx.upload()]')},
  'confirm-card-state': {path: '/', setup: only('[fx.cookies()]')},
  'confirm-card-remote': {path: '/', setup: only('[]', '[fx.remoteUpload()]')},
  'confirm-card-expired': {path: '/', setup: only(`[fx.upload('c1', '가격 조사', {expiresAt: fx.in_(-1)})]`)},
  confirmations: {path: '/confirmations', setup: only('[fx.cookies()]'), dark: true, mobile: true},
  'confirmations-four': {path: '/confirmations', setup: 'const [here, there] = fx.four(); w.answers.overview = () => fx.overview(here, there);', dark: true, mobile: true},
  'confirmations-empty': {path: '/confirmations', setup: `${none} w.answers['confirmations.history'] = {decisions: []};`},
  'confirmations-error': {path: '/confirmations', setup: `w.answers.overview = ${err('timeout')};`},
  'confirmations-loading': {path: '/confirmations', setup: `w.hold.add('overview');`},
  'confirmations-history-error': {path: '/confirmations', setup: `${none} w.answers['confirmations.history'] = ${err('timeout')};`},
  'confirmations-history-loading': {path: '/confirmations', setup: `${none} w.hold.add('confirmations.history');`},
  settings: {path: '/settings', setup: none, dark: true, mobile: true},
  'settings-local-policy': {path: '/settings', setup: none, act: at('section.local-policy')},
  'settings-info': {path: '/settings', setup: none, act: at('section.about, section.storage')},
  'settings-sync': {path: '/settings', setup: none, act: inSync(at('section.sync'))},
  'settings-sync-relays': {path: '/settings', setup: none, act: inSync(at('[data-relay]'))},
  'settings-no-account': {path: '/settings', setup: none + noAccount, act: at('section.about, section.daemon')},
  'settings-loading': {path: '/settings', setup: `${none} w.hold.add('settings.get');`},
  'settings-error': {path: '/settings', setup: `${none} w.answers['settings.get'] = ${err('timeout')};`},
  'settings-file-mismatch': {path: '/settings', setup: `${none} w.answers['settings.get'] = {...fx.fixtures()['settings.get'], fileMatches: false};`},
  'settings-local-policy-error': {path: '/settings', setup: `${none} w.answers['policy.local.get'] = ${err('timeout')};`, act: at('section.local-policy')},
  'settings-saved': {path: '/settings', setup: none, act: press('#save')},
  'settings-conflict': {path: '/settings', setup: `${none} w.answers['settings.set'] = ${err('conflict')};`, act: press('#save')},
  'settings-save-error': {path: '/settings', setup: `${none} w.answers['settings.set'] = ${err('bad_params', 'maxAgeDays must be 1 or more')};`, act: press('#save')},
  'settings-sync-empty': {path: '/settings', setup: `${none} w.answers['settings.sync.get'] = {version: null};`, act: inSync(at('section.sync'))},
  'settings-sync-behind': {path: '/settings', setup: `${none} w.answers['settings.sync.get'] = {...fx.fixtures()['settings.sync.get'], behind: {version: 4, since: '2026-12-22T00:10:00Z'}};`, act: inSync(at('section.sync'))},
  'settings-sync-error': {path: '/settings', setup: `${none} w.answers['settings.sync.get'] = ${err('timeout')};`, act: inSync(at('section.sync'))},
  'settings-sync-waiting': {path: '/settings', setup: `${none} w.hold.add('settings.sync.set');`, act: inSync(press('#save-sync'))},
  'settings-sync-too-many': {path: '/settings', setup: `${none} w.answers['settings.sync.set'] = ${err('bad_params', 'too many changed lines')};`, act: inSync(press('#save-sync'))},
  'settings-leaving': {path: '/settings', act: async (p) => {
    await p.locator('input[type=number]').first().fill('30');
    await p.getByRole('navigation', {name: 'Pegboard'}).getByRole('link', {name: '녹화'}).click();
  }},
  'notice-success': {path: '/', setup: none, act: close},
  'notice-error': {path: '/', setup: `${none} w.answers['sessions.close'] = ${err('timeout')};`, act: close},
  'banner-disconnected': {path: '/', setup: 'w.connected = false;'},
  'banner-captured': {path: '/', setup: 'w.captured = true;'},
  recordings: {path: '/recordings', dark: true, mobile: true},
  'recordings-days': {path: '/recordings', setup: days, dark: true, mobile: true},
  'recordings-empty': {path: '/recordings', setup: `w.answers['recordings.list'] = {recordings: [], totalBytes: 0, keptBytes: 0};`},
  'recordings-error': {path: '/recordings', setup: `w.answers['recordings.list'] = ${err('timeout')};`},
  'recordings-loading': {path: '/recordings', setup: `w.hold.add('recordings.list');`},
  'recordings-filtered': {path: '/recordings', act: (p) => p.getByText('실패', {exact: true}).click()},
  'recordings-kept': {path: '/recordings', act: (p) => p.getByText('보관', {exact: true}).first().click()},
  'recordings-remote': {path: '/recordings', act: async (p) => {
    const b = p.locator(`button[data-browser="${OFFICE}"]`);
    if (await b.count()) await b.click();
    else await p.getByLabel('브라우저', {exact: true}).selectOption(OFFICE);
  }},
  'recordings-search-empty': {path: '/recordings', act: (p) => p.getByRole('searchbox').fill('없는 이름')},
  'remote-session': {...remote(FULL), dark: true, mobile: true},
  'remote-session-control': {...remote(FULL), act: control},
  'remote-session-control-error': {...remote(`${FULL} w.answers['remote.screen.control'] = ${err('timeout')};`), act: control},
  'remote-session-ended': {...remote(FULL), act: async (p) => {
    await control(p);
    await p.evaluate(() => window.__world.fire('pegboard-control'));
  }},
  'remote-session-opening': remote(`${FULL} w.hold.add('remote.screen.open');`),
  'remote-session-screen-error': remote(`${FULL} w.answers['remote.screen.open'] = ${err('busy')};`),
  'remote-session-view-only': remote(),
  'remote-session-no-screen': remote(`${levels} b[0].levels = ['use', 'recording.read'];`),
  'remote-session-loading': remote(`w.hold.add('remote.sessions');`),
  'remote-session-no-relay': {path: `/remote/r_${'z'.repeat(16)}/s_rmt2abcd`},
  'remote-session-gone': {path: `/remote/${OFFICE}/s_gone2345`},
  'remote-session-error': remote(`w.answers['remote.sessions'] = ${err('offline')};`),
  'recording-detail': {path: DETAIL, dark: true, mobile: true},
  'recording-detail-after': {path: DETAIL, act: (p) => p.getByRole('button', {name: '동작 후'}).click()},
  'recording-detail-capped': detail(`m.manifest.screen = 'capped';`),
  'recording-detail-empty': detail(`m.actions = []; m.views = []; m.incidents = []; m.visits = [];`),
  'recording-detail-error': {path: DETAIL, setup: `w.answers['recordings.get'] = ${err('not_found')};`},
  'recording-detail-kept': detail(`m.manifest.keep = true;`),
  'recording-detail-loading': {path: DETAIL, setup: `w.hold.add('recordings.get');`},
  'recording-detail-no-frame': detail(`m.views[1].tabs['1'.repeat(32)].before = {kind: 'missing'};`),
  'recording-detail-pruned': detail(`m.manifest.screen = 'pruned'; for (const v of m.views) v.tabs['1'.repeat(32)].before = {kind: 'pruned'};`),
  'recording-detail-remote': {path: `/recordings/${OFFICE}/r_aaaaaaaa`},
  'recording-detail-running': detail(`m.manifest.endedAt = null;`),
  'recording-detail-follow': {...detail(`m.manifest.endedAt = null;`), path: `${DETAIL}?at=end`},
  'recording-detail-screen-off': {path: DETAIL, act: (p) => p.locator('[aria-label="동작 목록"] [data-seq="11"]').click()},
  'recording-detail-visits': {path: DETAIL, act: at('.visits')},
  'recording-extras': {path: DETAIL, act: (p) => p.getByText('이 동작 전후의 네트워크와 콘솔').click()},
  'recording-mark-list': {path: DETAIL, act: (p) => p.locator('#timeline .mark.more').click()},
  'recording-delete-armed': {path: DETAIL, act: (p) => p.locator('#delete').click()},
  'replay-page': {path: '/replay/ok/', dark: true, mobile: true},
  'replay-page-loading': {path: '/replay/slow/'},
  'replay-page-expired': {path: '/replay/gone/'},
  devices: {path: '/devices', setup: none, dark: true, mobile: true},
  'devices-bottom': {path: '/devices', act: (p) => p.evaluate(() => scrollTo(0, document.documentElement.scrollHeight))},
  'devices-loading': {path: '/devices', setup: `w.hold.add('account.members');`},
  'devices-error': {path: '/devices', setup: `w.answers['account.members'] = ${err('timeout')};`},
  'devices-no-account': {path: '/devices', setup: `w.answers['account.members'] = ${err('no_account')};`},
  'devices-read-only': {path: '/devices', setup: `const a = fx.fixtures()['account.members']; a.manages = []; w.answers['account.members'] = a;`},
  'devices-audit': {path: '/devices', setup: `w.answers['account.audit'] = {events: [
    {ts: '2026-12-22T01:00:00Z', event: 'session.open', via: 'relay', deviceName: 'laptop', method: 'open', outcome: 'ok', sessionId: 's_rmt2abcd'},
    {ts: '2026-12-22T01:05:00Z', event: 'confirm', deviceName: 'laptop', outcome: 'approved', confirmId: 'c3'}]};`, act: press('button[data-audit]')},
  'devices-audit-empty': {path: '/devices', setup: `w.answers['account.audit'] = {events: []};`, act: press('button[data-audit]')},
  'devices-grant-danger': {path: '/devices', act: (p) => p.locator('[data-device] select').last().selectOption('screen.input')},
  'devices-remove-armed': {path: '/devices', act: press('button[data-change="remove"]')},
  'devices-rename': {path: '/devices', act: press('button[data-change="rename-open"]')},
  'devices-waiting': {path: '/devices', setup: `w.hold.add('account.ungrant');`, act: press('button[data-change="ungrant"]')},
  'devices-denied': {path: '/devices', setup: `w.answers['account.ungrant'] = ${err('denied')};`, act: press('button[data-change="ungrant"]')},
};

const variants = () =>
  Object.entries(SCENES).flatMap(([name, s]) => [
    {name, ...s, width: 1440, height: 900, scheme: 'light'},
    ...(s.dark ? [{name: `${name}.dark`, ...s, width: 1440, height: 900, scheme: 'dark'}] : []),
    ...(s.mobile ? [{name: `${name}.mobile`, ...s, width: 390, height: 844, scheme: 'light'}] : []),
  ]).filter((s) => new RegExp(process.env.SCENES || '').test(s.name));

/** Opens a scene and does what it does. `context`: more of the browser context's options. */
export async function show(browser, port, s, context = {}) {
  const page = await browser.newPage({
    viewport: {width: s.width, height: s.height}, colorScheme: s.scheme, locale: 'ko-KR', timezoneId: 'Asia/Seoul',
    ...context,
  });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && !/^Unrecognized/.test(m.text()) && errors.push(m.text()));
  // Only Date stands still. Playwright's clock takes over requestAnimationFrame too, and a dialog
  // (React Aria's modal) can stay transparent in the picture while every check passes.
  await page.addInitScript((now) => {
    globalThis.Date = class extends Date {
      constructor(...args) {
        super(...(args.length ? args : [now]));
      }
      static now = () => now;
    };
  }, Date.parse('2026-12-22T02:00:00Z'));
  await page.addInitScript(`window.__setup = (w, fx) => { ${s.setup || ''} }`);
  await page.goto(`http://127.0.0.1:${port}${s.path}`, {waitUntil: 'domcontentloaded'});
  await page.waitForTimeout(s.wait ?? settled);
  if (s.act) await s.act(page);
  await page.waitForTimeout(s.act ? settled : 0);
  return {page, errors};
}

async function visit(browser, port, s) {
  const {page, errors} = await show(browser, port, s);
  const image = await page.screenshot({animations: 'disabled', caret: 'hide'});
  const seen = await page.evaluate(() => ({
    dom: document.documentElement.outerHTML,
    asked: JSON.stringify(window.__world?.asked),
    past: document.documentElement.scrollWidth - innerWidth,
  }));
  await page.close();
  return {image, errors, ...seen};
}

export async function each(list, n, f) {
  const queue = [...list];
  await Promise.all(Array.from({length: n}, async () => {
    while (queue.length) await f(queue.shift());
  }));
}

const main = import.meta.url === pathToFileURL(process.argv[1] || '').href;
const [what, ...args] = main ? process.argv.slice(2) : [];
if (what === 'shoot') {
  const [mode, out, engine = 'chromium', root] = args;
  mkdirSync(out, {recursive: true});
  const server = await serve(mode, 0, root);
  const browser = await playwright[engine].launch();
  await each(variants(), 6, async (s) => {
    const r = await visit(browser, server.address().port, s);
    (await import('node:fs')).writeFileSync(join(out, `${s.name}.png`), r.image);
    if (r.errors.length || r.past > 0) console.log(s.name, `past ${r.past}`, r.errors.join(' | '));
  });
  await browser.close();
  server.close();
  console.log(`${variants().length} pictures`);
} else if (what === 'same') {
  const [rootA, modeA, rootB, modeB] = args;
  const a = await serve(modeA, 0, rootA);
  const b = await serve(modeB, 0, rootB);
  const browser = await playwright.chromium.launch();
  let differ = 0;
  await each(variants(), 4, async (s) => {
    const [x, y] = await Promise.all([a, b].map((v) => visit(browser, v.address().port, s)));
    if (s.moving) for (const v of [x, y]) v.dom = v.dom.replace(/data-frames="\d+"|\/live\/\w+\/\d+/g, '');
    const bad = ['dom', 'asked'].filter((k) => x[k] !== y[k]);
    if (!x.image.equals(y.image)) bad.push('pixels');
    if (bad.length) {
      differ++;
      console.log(`${s.name}: ${bad.join(', ')}`);
    }
  });
  await browser.close();
  a.close();
  b.close();
  console.log(`${variants().length} compared, ${differ} differ`);
  process.exitCode = differ ? 1 : 0;
}
