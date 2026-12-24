// The page's views in the states worth looking at, under the names the pictures are kept by.
//   node test/scenes.mjs shoot <mode> <out> [engine] [repository root]
//   node test/scenes.mjs same <root a> <mode a> <root b> <mode b>   (DOM, requests and pixels)
import {mkdirSync} from 'node:fs';
import {join} from 'node:path';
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
const settled = 1400;

const SCENES = {
  now: {path: '/', dark: true, mobile: true},
  'now-sessions': {path: '/', setup: none},
  'now-empty': {path: '/', setup: `w.answers.overview = () => ({...fx.overview(), sessions: []}); ${noAccount}`},
  'now-loading': {path: '/', setup: `w.hold.add('overview');`},
  'now-error': {path: '/', setup: `w.answers.overview = ${err('timeout')};`},
  'now-remote-error': {path: '/', setup: `${none} w.answers['remote.sessions'] = ${err('timeout', 'relay is off')};`},
  'confirm-card-locked': {path: '/', setup: only('[fx.upload()]'), wait: 250},
  'confirm-card-upload': {path: '/', setup: only('[fx.upload()]')},
  'confirm-card-state': {path: '/', setup: only('[fx.cookies()]')},
  'confirm-card-remote': {path: '/', setup: only('[]', '[fx.remoteUpload()]')},
  'confirm-card-expired': {path: '/', setup: only(`[fx.upload('c1', '가격 조사', {expiresAt: fx.in_(-1)})]`)},
  confirmations: {path: '/confirmations', setup: only('[fx.cookies()]'), dark: true, mobile: true},
  'confirmations-empty': {path: '/confirmations', setup: `${none} w.answers['confirmations.history'] = {decisions: []};`},
  'confirmations-error': {path: '/confirmations', setup: `w.answers.overview = ${err('timeout')};`},
  'confirmations-loading': {path: '/confirmations', setup: `w.hold.add('overview');`},
  'confirmations-history-error': {path: '/confirmations', setup: `${none} w.answers['confirmations.history'] = ${err('timeout')};`},
  'confirmations-history-loading': {path: '/confirmations', setup: `${none} w.hold.add('confirmations.history');`},
  settings: {path: '/settings', setup: none, dark: true, mobile: true},
  'settings-local-policy': {path: '/settings', setup: none, act: at('section.local-policy')},
  'settings-info': {path: '/settings', setup: none, act: at('section.storage')},
  'settings-sync': {path: '/settings', setup: none, act: at('section.sync')},
  'settings-sync-relays': {path: '/settings', setup: none, act: at('[data-relay]')},
  'settings-no-account': {path: '/settings', setup: none + noAccount, act: at('section.daemon')},
  'settings-loading': {path: '/settings', setup: `${none} w.hold.add('settings.get');`},
  'settings-error': {path: '/settings', setup: `${none} w.answers['settings.get'] = ${err('timeout')};`},
  'settings-file-mismatch': {path: '/settings', setup: `${none} w.answers['settings.get'] = {...fx.fixtures()['settings.get'], fileMatches: false};`},
  'settings-local-policy-error': {path: '/settings', setup: `${none} w.answers['policy.local.get'] = ${err('timeout')};`, act: at('section.local-policy')},
  'settings-saved': {path: '/settings', setup: none, act: press('#save')},
  'settings-conflict': {path: '/settings', setup: `${none} w.answers['settings.set'] = ${err('conflict')};`, act: press('#save')},
  'settings-save-error': {path: '/settings', setup: `${none} w.answers['settings.set'] = ${err('bad_params', 'maxAgeDays must be 1 or more')};`, act: press('#save')},
  'settings-sync-empty': {path: '/settings', setup: `${none} w.answers['settings.sync.get'] = {version: null};`, act: at('section.sync')},
  'settings-sync-behind': {path: '/settings', setup: `${none} w.answers['settings.sync.get'] = {...fx.fixtures()['settings.sync.get'], behind: {version: 4, since: '2026-12-22T00:10:00Z'}};`, act: at('section.sync')},
  'settings-sync-error': {path: '/settings', setup: `${none} w.answers['settings.sync.get'] = ${err('timeout')};`, act: at('section.sync')},
  'settings-sync-waiting': {path: '/settings', setup: `${none} w.hold.add('settings.sync.set');`, act: press('#save-sync')},
  'settings-sync-too-many': {path: '/settings', setup: `${none} w.answers['settings.sync.set'] = ${err('bad_params', 'too many changed lines')};`, act: press('#save-sync')},
  'notice-success': {path: '/', setup: none, act: (p) => p.getByRole('button', {name: '세션 닫기'}).first().click()},
  'notice-error': {path: '/', setup: `${none} w.answers['sessions.close'] = ${err('timeout')};`, act: (p) => p.getByRole('button', {name: '세션 닫기'}).first().click()},
  'banner-disconnected': {path: '/', setup: 'w.connected = false;'},
  'banner-captured': {path: '/', setup: 'w.captured = true;'},
  recordings: {path: '/recordings'},
  'remote-session': {path: '/remote/r_cccccccccccccccc/s_rmt2abcd', dark: true, mobile: true, moving: true, setup: `
    const o = fx.fixtures(); o['remote.browsers'].browsers[0].levels.push('screen.input');
    w.answers['remote.browsers'] = o['remote.browsers'];
    o['remote.sessions'].sessions[0].targets = ['A'.repeat(32), 'B'.repeat(32)];
    w.answers['remote.sessions'] = o['remote.sessions'];`},
  'remote-session-gone': {path: '/remote/r_cccccccccccccccc/s_gone2345'},
  'remote-session-error': {path: '/remote/r_cccccccccccccccc/s_rmt2abcd', setup: `w.answers['remote.sessions'] = ${err('offline')};`},
  recording: {path: '/recordings/r_aaaaaaaa', dark: true, mobile: true},
  'recording-remote': {path: '/recordings/r_cccccccccccccccc/r_aaaaaaaa'},
  'recording-error': {path: '/recordings/r_aaaaaaaa', setup: `w.answers['recordings.get'] = ${err('not_found')};`},
  'recording-delete-armed': {path: '/recordings/r_aaaaaaaa', act: (p) => p.locator('#delete').click()},
  replay: {path: '/replay/ok/', dark: true, mobile: true},
  'replay-ended': {path: '/replay/gone/'},
  devices: {path: '/devices', setup: none, dark: true, mobile: true},
};

const variants = () =>
  Object.entries(SCENES).flatMap(([name, s]) => [
    {name, ...s, width: 1440, height: 900, scheme: 'light'},
    ...(s.dark ? [{name: `${name}.dark`, ...s, width: 1440, height: 900, scheme: 'dark'}] : []),
    ...(s.mobile ? [{name: `${name}.mobile`, ...s, width: 390, height: 844, scheme: 'light'}] : []),
  ]);

async function visit(browser, port, s) {
  const context = await browser.newContext({
    viewport: {width: s.width, height: s.height}, colorScheme: s.scheme, locale: 'ko-KR', timezoneId: 'Asia/Seoul',
  });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && !/^Unrecognized/.test(m.text()) && errors.push(m.text()));
  await page.clock.setFixedTime(new Date('2026-12-22T02:00:00Z'));
  await page.addInitScript(`window.__setup = (w, fx) => { ${s.setup || ''} }`);
  await page.goto(`http://127.0.0.1:${port}${s.path}`);
  await page.waitForTimeout(s.wait ?? settled);
  if (s.act) await s.act(page);
  await page.waitForTimeout(s.act ? settled : 0);
  const image = await page.screenshot({animations: 'disabled', caret: 'hide'});
  const seen = await page.evaluate(() => ({
    dom: document.documentElement.outerHTML,
    asked: JSON.stringify(window.__world?.asked),
    past: document.documentElement.scrollWidth - innerWidth,
  }));
  await context.close();
  return {image, errors, ...seen};
}

async function each(list, n, f) {
  const queue = [...list];
  await Promise.all(Array.from({length: n}, async () => {
    while (queue.length) await f(queue.shift());
  }));
}

const [what, ...args] = process.argv.slice(2);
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
