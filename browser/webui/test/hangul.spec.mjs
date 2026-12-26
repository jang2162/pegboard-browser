// Hangul typed with an input method: each key replaces the syllable being composed, and the
// syllable is only the field's once it is done. Chromium's DevTools gives a page what the
// input method would; the other engines have no such way in, so this is Chromium's alone.
import {asked, expect, open, test} from './page.mjs';

test.skip(({browserName}) => browserName !== 'chromium', 'only Chromium lets a test compose');

const LAPTOP = 'd_' + 'b'.repeat(16);
const row = (page) => page.locator(`[data-member="${LAPTOP}"]`);
const change = (page, what) => row(page).locator(`button[data-change="${what}"]`);
const field = (page) => row(page).locator('input');
const reads = async (page) => (await asked(page, 'account.members')).length;

// The two-set layout's steps to each syllable (한: ㅎ, 하, 한).
const STEPS = {한: ['ㅎ', '하', '한'], 글: ['ㄱ', '그', '글'], 맥: ['ㅁ', '매', '맥'], 북: ['ㅂ', '부', '북']};

const CODES = {Enter: 13, Escape: 27};

async function composer(page) {
  const cdp = await page.context().newCDPSession(page);
  const compose = (text) => cdp.send('Input.imeSetComposition', {text, selectionStart: text.length, selectionEnd: text.length});
  const key = (type, name, code) =>
    cdp.send('Input.dispatchKeyEvent', {type, key: name, code: name, windowsVirtualKeyCode: code});
  return {
    // Every step of the syllables; the last one is still being composed.
    async type(word) {
      for (const [i, syllable] of [...word].entries()) {
        for (const text of STEPS[syllable]) await compose(text);
        if (i < [...word].length - 1) await cdp.send('Input.insertText', {text: syllable});
      }
    },
    done: (text) => cdp.send('Input.insertText', {text}),
    // A key the input method takes for itself: the page sees 229.
    async taken(name) {
      await key('rawKeyDown', name, 229);
      await key('keyUp', name, CODES[name]);
    },
    // The same key with nothing being composed (isComposing false), as it comes after a syllable
    // is done, and as some input methods send it at once behind the syllable.
    async plain(name) {
      await cdp.send('Input.dispatchKeyEvent', {type: 'keyDown', key: name, code: name, windowsVirtualKeyCode: CODES[name],
        ...(name === 'Enter' ? {text: '\r'} : {})});
      await key('keyUp', name, CODES[name]);
    },
  };
}

async function naming(page) {
  await open(page, '/devices');
  await expect(row(page)).toHaveAttribute('data-ready', 'true');
  await change(page, 'rename-open').click();
  await field(page).fill('');
  await field(page).focus();
  // The row grew: its buttons are locked for a second from here (data-ready is a tick late).
  await page.waitForTimeout(1300);
  return composer(page);
}

const save = async (page, name) => {
  await expect(row(page)).toHaveAttribute('data-ready', 'true');
  await change(page, 'rename').click();
  expect(await asked(page, 'account.rename')).toEqual([{member: LAPTOP, name}]);
};

test('a new name typed in Hangul is saved whole', async ({page}) => {
  const ime = await naming(page);
  await ime.type('한글');
  await expect(field(page)).toHaveValue('한글');
  await ime.done('글');
  await ime.type('맥북');
  await ime.done('북');
  await expect(field(page)).toHaveValue('한글맥북');
  await save(page, '한글맥북');
});

test('the save button pressed on an unfinished syllable takes that syllable too, once', async ({page}) => {
  const ime = await naming(page);
  await ime.type('한글');
  await save(page, '한글');
});

for (const name of ['Enter', 'Escape']) {
  test(`${name} while composing ends the syllable and nothing else`, async ({page}) => {
    const ime = await naming(page);
    await ime.type('한글');
    await ime.taken(name);
    await ime.done('글');
    await expect(field(page)).toHaveValue('한글');
    await expect(field(page)).toBeFocused();
    expect(await asked(page, 'account.rename')).toEqual([]);
    await save(page, '한글');
  });
}

for (const name of ['Enter', 'Escape']) {
  test(`${name} right behind the last syllable, with no word of composing, does nothing either`, async ({page}) => {
    const ime = await naming(page);
    const seen = await page.evaluateHandle(() => {
      const list = [];
      document.addEventListener('keydown', (e) => list.push([e.key, e.isComposing]), true);
      return list;
    });
    await ime.type('한글');
    await ime.done('글');
    await ime.plain(name);
    expect(await seen.jsonValue()).toEqual([[name, false]]);
    await expect(field(page)).toHaveValue('한글');
    expect(await asked(page, 'account.rename')).toEqual([]);
    await save(page, '한글');
  });
}

// The picture of a remote session is no text field: nothing is composed there, each key goes as it is.
test('keys of the Korean layout go to a remote screen once each and in order', async ({page}) => {
  await open(page, `/remote/r_${'c'.repeat(16)}/s_rmt2abcd`, `(w, fx) => {
    const b = fx.fixtures()['remote.browsers']; b.browsers[0].levels = ['use', 'screen.view', 'screen.input'];
    w.answers['remote.browsers'] = b;
  }`);
  await expect(page.locator('img.live')).toBeVisible();
  await page.getByRole('button', {name: '조작', exact: true}).click();
  await expect(page.locator('[data-live]')).toHaveAttribute('data-control', 'on');
  const cdp = await page.context().newCDPSession(page);
  const keys = [['ㅎ', 'KeyG'], ['ㅏ', 'KeyK'], ['ㄴ', 'KeyS'], ['ㄱ', 'KeyR'], ['ㅡ', 'KeyM'], ['ㄹ', 'KeyF']];
  for (const [key, code] of keys) {
    const at = {key, code, windowsVirtualKeyCode: code.charCodeAt(3)};
    await cdp.send('Input.dispatchKeyEvent', {type: 'keyDown', text: key, ...at});
    await cdp.send('Input.dispatchKeyEvent', {type: 'keyUp', ...at});
  }
  const sent = async () => (await asked(page, 'remote.screen.input')).flatMap((a) => a.events);
  await expect.poll(async () => (await sent()).length).toBe(keys.length * 2);
  expect((await sent()).filter((e) => e.type === 'keydown').map((e) => e.text)).toEqual(keys.map(([key]) => key));
});

test('a press elsewhere while composing keeps what was typed', async ({page}) => {
  const ime = await naming(page);
  await ime.type('한글');
  await page.locator('h2').first().click();
  await expect(field(page)).toHaveValue('한글');
  expect(await asked(page, 'account.rename')).toEqual([]);
  await save(page, '한글');
});

test('the view read again while composing neither closes the field nor breaks the syllable', async ({page}) => {
  const ime = await naming(page);
  await ime.type('한');
  const before = await reads(page);
  await page.evaluate(() => window.__world.fire('pegboard-changed', ['devices']));
  await page.waitForTimeout(700);
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue('한');
  await ime.done('한');
  await ime.type('글');
  await ime.done('글');
  await expect(field(page)).toHaveValue('한글');
  test.info().annotations.push({type: 'reads', description: `${before} -> ${await reads(page)}`});
  await save(page, '한글');
});

test('a domain of the settings typed in Hangul stays when the tab is left and come back to', async ({page, mode}) => {
  test.skip(mode === 'off', 'the older page has no tabs');
  await open(page, '/settings');
  const area = page.getByRole('tabpanel').getByRole('textbox').first();
  await area.fill('');
  await area.focus();
  const ime = await composer(page);
  await ime.type('한글');
  await page.getByRole('tab', {name: '모든 기기'}).click();
  await page.getByRole('tab', {name: '이 기기'}).click();
  await expect(page.getByRole('tabpanel').getByRole('textbox').first()).toHaveValue('한글');
});
