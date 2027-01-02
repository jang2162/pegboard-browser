// The page's pictures for Capturebound, in temp/captures/ (docs/guides/captures.md), each with its
// web capture beside it: the same screen as one HTML file without scripts. The path in
// that folder is the screen's key there. Everything in them is made up (fixtures.js) and stays so:
// a picture sent cannot be deleted.
//   node test/captures.mjs [regular expression]   only the keys that match
import {mkdirSync, writeFileSync} from 'node:fs';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {chromium} from '@playwright/test';
import {saveWebCapture} from 'capturebound/web';
import {SCENES, each, show} from './scenes.mjs';
import {serve} from './server.mjs';

const OUT = join(dirname(fileURLToPath(import.meta.url)), '../temp/captures');
// capturebound.yaml has the same sizes.
const WIDE = {profile: 'desktop-1440', width: 1440, height: 900};
const NARROW = {profile: 'narrow-390', width: 390, height: 844};
const SCALE = 2;

// Key -> scene, and whether it is taken in a narrow window and in the dark too. **A key sent once
// is not changed**: another key is another screen, and the feedback stays with the old one. The
// names shown are capturebound.yaml's.
const both = {narrow: true, dark: true};
const SHOTS = {
  sessions: ['now', both],
  'sessions@no-requests': ['now-sessions'],
  'sessions@empty': ['now-empty'],
  'sessions@connect': ['now-first', both],
  'sessions@connect-wrong': ['now-first-wrong', {shows: '[aria-invalid="true"]'}],
  'sessions@close': ['now-close-once', {narrow: true, still: true, shows: '[data-armed="true"]'}],
  'sessions@error': ['now-error'],
  'sessions@disconnected': ['banner-disconnected'],
  'sessions@captured': ['banner-captured'],
  requests: ['confirmations', both],
  'requests@four': ['confirmations-four', both],
  'requests@empty': ['confirmations-empty'],
  recordings: ['recordings', both],
  'recordings@days': ['recordings-days', both],
  'recordings@empty': ['recordings-empty'],
  'recordings@search-empty': ['recordings-search-empty'],
  recording: ['recording-detail', both],
  'recording@network': ['recording-extras'],
  'recording@overlap': ['recording-mark-list'],
  'recording@delete': ['recording-delete-armed', {narrow: true, dialog: true}],
  'recording@running': ['recording-detail-follow'],
  'recording@remote': ['recording-detail-remote'],
  settings: ['settings', both],
  'settings@leaving': ['settings-leaving', {narrow: true, dialog: true}],
  'settings@conflict': ['settings-conflict'],
  'settings/all-devices': ['settings-sync', {narrow: true}],
  'settings/all-devices@empty': ['settings-sync-empty'],
  'settings/all-devices@behind': ['settings-sync-behind'],
  devices: ['devices', both],
  'devices@audit': ['devices-audit'],
  'devices@grant': ['devices-grant-danger'],
  // (The first press is forgotten after ARMED_MS, 5 s; here it is not.)
  'devices@revoke': ['devices-remove-armed', {
    setup: 'const real = setTimeout; window.setTimeout = (f, ms, ...a) => (ms === 5000 ? 0 : real(f, ms, ...a));',
    shows: '[data-armed="true"]',
  }],
  'devices@rename': ['devices-rename'],
  'devices@no-account': ['devices-no-account'],
  'remote-session': ['remote-session', both],
  'remote-session@control': ['remote-session-control'],
  'remote-session@view-only': ['remote-session-view-only'],
  'remote-session@no-relay': ['remote-session-no-relay'],
  replay: ['replay-page', both],
  // (Its data is a 404, which the console tells.)
  'replay@expired': ['replay-page-expired', {told: 1}],
};

const list = Object.entries(SHOTS).flatMap(([key, [scene, more = {}]]) => {
  const s = {key, told: 0, ...SCENES[scene], ...more, scheme: 'light'};
  return [
    {...s, ...WIDE},
    ...(more.narrow ? [{...s, ...NARROW}] : []),
    // (One @ to a key: a state's dark one is `<state>+dark`.)
    ...(more.dark ? [{...s, ...WIDE, key: `${key}${key.includes('@') ? '+' : '@'}dark`, scheme: 'dark'}] : []),
  ];
}).filter((s) => new RegExp(process.argv[2] || '').test(s.key));

/** Whether what is open over the page can be seen: a check for "visible" takes a transparent one too. */
const seen = (page) =>
  page.evaluate(() => {
    const open = [...document.querySelectorAll('[role=dialog], [role=alertdialog]')];
    return open.length > 0 && open.every((d) =>
      d.checkVisibility({opacityProperty: true, visibilityProperty: true}) &&
      d.getAnimations({subtree: true}).length === 0);
  });

async function until(what, f) {
  for (let i = 0; i < 40; i++) {
    if (await f()) return;
    await new Promise((ok) => setTimeout(ok, 250));
  }
  throw new Error(`${what}: not within 10 s`);
}

async function take(browser, port, s) {
  const name = `${s.key}~${s.profile}`;
  const {page, errors} = await show(browser, port, s, {deviceScaleFactor: SCALE, reducedMotion: 'reduce'});
  // Off everything, so nothing is drawn as pointed at.
  await page.mouse.move(s.width - 1, s.height - 1);
  if (s.dialog) await until(`${name}: the dialog`, () => seen(page));
  // (`still`: a window that changes its size locks the buttons again.)
  else if (!s.still) {
    // The whole page, in a window as tall as it is.
    const height = await page.evaluate(() => document.documentElement.scrollHeight);
    if (height > s.height) await page.setViewportSize({width: s.width, height});
  }
  // A button that moved is locked for a second, and stands still meanwhile.
  await page.waitForTimeout(2500);
  await page.evaluate(() => document.fonts.ready);
  // Alike three times over is at rest.
  let image;
  let alike = 0;
  await until(`${name}: at rest`, async () => {
    const next = await page.screenshot({animations: 'disabled', caret: 'hide'});
    alike = image?.equals(next) ? alike + 1 : 0;
    image = next;
    return alike >= 2;
  });
  if (s.shows && !(await page.locator(s.shows).count())) throw new Error(`${name}: no ${s.shows}`);
  const past = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  if (errors.length !== s.told || past > 0) throw new Error(`${name}: ${past} px too wide, ${errors.join(' | ')}`);
  const file = join(OUT, `${name}.png`);
  mkdirSync(dirname(file), {recursive: true});
  writeFileSync(file, image);
  await saveWebCapture(page, file);
  await page.close();
}

if (!list.length) throw new Error('no key matches');
const server = await serve('on', 0);
// (Repainting only what changed leaves the edges' colours to the order things came in.)
const browser = await chromium.launch({args: ['--disable-partial-raster', '--num-raster-threads=1', '--disable-gpu']});
try {
  await each(list, 4, (s) => take(browser, server.address().port, s));
} finally {
  await browser.close();
  server.close();
}
console.log(`${list.length} pictures in ${OUT}`);
