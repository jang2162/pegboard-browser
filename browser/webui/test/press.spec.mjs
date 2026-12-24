// What counts as a press on a locked card's button: every way a person can press, and what may
// happen between the press and the release.
import {answer, asked, card, expect, open, pending, ready, test} from './page.mjs';

const RESPOND = 'confirmations.respond';
const one = '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c1")]) }';
const NAMES = {허용: 'approve', 거부: 'deny', '이 세션에서 계속 허용': 'allowForSession'};
const middle = async (target) => {
  const b = await target.boundingBox();
  return [b.x + b.width / 2, b.y + b.height / 2];
};
const nothing = async (page) => {
  await page.waitForTimeout(250);
  expect(await asked(page, RESPOND)).toEqual([]);
};
// Moves the card without the mouse, so that the page locks it.
const shift = (page, px) => page.evaluate((h) => {
  const line = document.createElement('div');
  line.className = 'shift';
  line.style.height = `${h}px`;
  document.getElementById('app').prepend(line);
}, px);

for (const name of Object.keys(NAMES)) {
  test(`mouse down while locked, up after: ${name}`, async ({page}) => {
    await open(page, '/', one);
    await page.mouse.move(...(await middle(answer(card(page, 'c1'), name))));
    await page.mouse.down();
    await ready(card(page, 'c1'));
    await page.mouse.up();
    await nothing(page);
  });
}

for (const kind of ['pen', 'touch']) {
  test(`${kind} down while locked, up after`, async ({page, browserName}) => {
    test.skip(browserName !== 'chromium', 'CDP');
    const cdp = await page.context().newCDPSession(page);
    await open(page, '/', one);
    const [x, y] = await middle(answer(card(page, 'c1'), '허용'));
    const send = (type) =>
      kind === 'touch'
        ? cdp.send('Input.dispatchTouchEvent', {type, touchPoints: type === 'touchStart' ? [{x, y}] : []})
        : cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1, pointerType: 'pen'});
    // A touch held longer than a moment is a long press and no tap: it starts late in the lock.
    await page.waitForFunction(() => document.querySelector('[data-confirm]'));
    await page.waitForTimeout(kind === 'touch' ? 700 : 100);
    await expect(card(page, 'c1')).toHaveAttribute('data-ready', 'false');
    await send(kind === 'touch' ? 'touchStart' : 'mousePressed');
    await ready(card(page, 'c1'));
    await send(kind === 'touch' ? 'touchEnd' : 'mouseReleased');
    await nothing(page);
  });
}

test('mouse down on a ready button that locks and unlocks before the release', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  await page.mouse.move(...(await middle(answer(c, '허용'))));
  await page.mouse.down();
  await shift(page, 4);
  await expect(c).toHaveAttribute('data-ready', 'false');
  await ready(c);
  await page.mouse.up();
  await nothing(page);
});

const chord = async (page) => {
  await page.mouse.down({button: 'right'});
  await page.mouse.up({button: 'right'});
};

// react-aria makes a click of its own when a release brings none.
for (const [what, during] of [
  ['another mouse button', chord],
  ['the daemon going and coming back', async (page) => {
    await page.evaluate(() => window.__world.fire('pegboard-connection', false));
    await page.waitForTimeout(250);
    await page.evaluate(() => window.__world.fire('pegboard-connection', true));
  }],
  ['a capture', async (page) => {
    await page.evaluate(() => window.__world.fire('pegboard-capture', true));
    await page.waitForTimeout(250);
    await page.evaluate(() => window.__world.fire('pegboard-capture', false));
  }],
  ['another mouse button, then Space', chord, (page) => page.keyboard.down('Space')],
  ['another mouse button, then Enter', chord, (page) => page.keyboard.down('Enter')],
  ['a finger held elsewhere once ready', async () => {}, async (page) => {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x: 700, y: 15}]});
  }],
  ['a tap elsewhere and another button held over the release', async () => {}, async (page) => {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x: 700, y: 15}]});
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
    await page.mouse.down({button: 'right'});
  }],
  ['another mouse button, and a page busy after the release', chord, (page) =>
    page.evaluate(() => {
      const busy = () => {
        const t = performance.now();
        while (performance.now() - t < 1200);
      };
      addEventListener('pointerup', () => setTimeout(busy), {once: true});
    })],
  ['a touch elsewhere once ready', async () => {}, async (page) => {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x: 700, y: 15}]});
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
  }],
].map(([a, b, c]) => [a, {before: b, after: c || (async () => {})}])) {
  test(`mouse down while locked, up after, with ${what}`, async ({page, browserName}) => {
    test.skip(browserName !== 'chromium' && /touch|tap|finger/.test(what), 'CDP');
    await open(page, '/', one);
    await page.mouse.move(...(await middle(answer(card(page, 'c1'), '허용'))));
    await page.mouse.down();
    await during.before(page);
    await ready(card(page, 'c1'));
    await during.after(page);
    await page.mouse.up();
    await page.waitForTimeout(400);
    await nothing(page);
  });
}

test('a right click right after the release does not lend it its time', async ({page}) => {
  await open(page, '/', one);
  const [x, y] = await middle(answer(card(page, 'c1'), '허용'));
  await page.mouse.move(x, y);
  await page.mouse.down();
  await chord(page);
  await ready(card(page, 'c1'));
  await page.waitForTimeout(150);
  await Promise.all([page.mouse.up(), page.mouse.down({button: 'right'}), page.mouse.up({button: 'right'})]);
  await page.waitForTimeout(400);
  await nothing(page);
});

test('cards that a shorter page scrolls under a still pointer lock', async ({page}) => {
  await open(page, '/', `(w, fx) => {
    const cards = [1, 2, 3, 4].map((i) => fx.upload('c' + i));
    const s = fx.overview().sessions[0];
    w.answers.overview = () => fx.overview(cards, [], Array.from({length: w.few ? 0 : 12}, (_, i) => ({...s, id: 's_' + i})));
    w.answers['remote.browsers'] = {__error: {code: 'no_account'}};
  }`);
  await page.evaluate(() => scrollTo(0, document.body.scrollHeight));
  await ready(card(page, 'c4'));
  const before = await page.evaluate(() => scrollY);
  await pending(page, '(w) => { w.few = true; }');
  await page.waitForTimeout(250);
  expect(await page.evaluate(() => scrollY)).toBeLessThan(before);
  await expect(card(page, 'c4')).toHaveAttribute('data-ready', 'false');
  await ready(card(page, 'c4'));
});

test('cards that a taller window scrolls lock', async ({page}) => {
  await page.setViewportSize({width: 1200, height: 500});
  await open(page, '/', `(w, fx) => {
    const cards = [1, 2, 3, 4, 5, 6].map((i) => fx.upload('c' + i));
    const s = fx.overview().sessions[0];
    w.answers.overview = () => fx.overview(cards, [], Array.from({length: 12}, (_, i) => ({...s, id: 's_' + i})));
    w.answers['remote.browsers'] = {__error: {code: 'no_account'}};
  }`);
  await page.evaluate(() => scrollTo(0, document.body.scrollHeight));
  await ready(card(page, 'c6'));
  const before = await page.evaluate(() => scrollY);
  await page.setViewportSize({width: 1200, height: 620});
  await expect(card(page, 'c6')).toHaveAttribute('data-ready', 'false');
  expect(await page.evaluate(() => scrollY)).toBeLessThan(before);
  await ready(card(page, 'c6'));
});

test('mouse down on one card, up on the next one in its place', async ({page}) => {
  await open(page, '/', one);
  await ready(card(page, 'c1'));
  await page.mouse.move(...(await middle(answer(card(page, 'c1'), '허용'))));
  await page.mouse.down();
  await pending(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c2")]) }');
  await ready(card(page, 'c2'));
  await page.mouse.up();
  await nothing(page);
});

test('a click just after a move, before the page has measured it', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  // In one task: the card moves and its button is clicked where it is now.
  await answer(c, '허용').evaluate((b) => {
    document.getElementById('app').style.paddingTop = '30px';
    b.click();
  });
  await nothing(page);
});

test('Space down on a ready button that locks and unlocks before the release', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  await answer(c, '허용').focus();
  await page.keyboard.down('Space');
  await shift(page, 4);
  await expect(c).toHaveAttribute('data-ready', 'false');
  await ready(c);
  await page.keyboard.up('Space');
  await nothing(page);
});

test('Space down while locked, the button focused and Space up after', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await page.keyboard.down('Space');
  await ready(c);
  await answer(c, '허용').focus();
  await page.keyboard.up('Space');
  await nothing(page);
});

test('Enter held since before the button was ready', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await page.keyboard.down('Enter');
  await ready(c);
  await answer(c, '허용').focus();
  // Playwright sends a repeat for each further down of a held key.
  for (let i = 0; i < 3; i++) await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await nothing(page);
});

test('Enter held on a ready button answers once', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  await answer(c, '거부').focus();
  for (let i = 0; i < 4; i++) await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await page.waitForTimeout(250);
  expect(await asked(page, RESPOND)).toEqual([{confirmId: 'c1', answer: 'deny'}]);
});

// (app.js answers when the key goes down, react-aria when it comes up: once or not at all.)
test('Enter held over a lock answers at most once', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  await answer(c, '거부').focus();
  await page.keyboard.down('Enter');
  for (let i = 0; i < 3; i++) await page.keyboard.down('Enter');
  await shift(page, 4);
  await expect(c).toHaveAttribute('data-ready', 'false');
  await ready(c);
  for (let i = 0; i < 3; i++) await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await page.waitForTimeout(250);
  expect((await asked(page, RESPOND)).length).toBeLessThanOrEqual(1);
});

// Keys as the browser hands them on: `modifiers` 4 is Cmd.
const enter = (cdp, type, {repeat = false, modifiers = 0} = {}) =>
  cdp.send('Input.dispatchKeyEvent', {
    type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, autoRepeat: repeat, modifiers,
    ...(type === 'keyDown' ? {text: '\r'} : {}),
  });

for (const [what, before] of [
  ['held since before this page had the keyboard', async () => {}],
  ['held over a blur of the window', async (page, cdp) => {
    await enter(cdp, 'keyDown');
    await page.evaluate(() => window.dispatchEvent(new Event('blur')));
  }],
  ['held with Cmd', async (page, cdp) => enter(cdp, 'keyDown', {modifiers: 4})],
]) {
  test(`Enter ${what}: only its repeats come`, async ({page, browserName}) => {
    test.skip(browserName !== 'chromium', 'CDP');
    const cdp = await page.context().newCDPSession(page);
    await open(page, '/', one);
    const c = card(page, 'c1');
    await before(page, cdp);
    await ready(c);
    await answer(c, '허용').focus();
    const modifiers = what === 'held with Cmd' ? 4 : 0;
    for (let i = 0; i < 3; i++) await enter(cdp, 'keyDown', {repeat: true, modifiers});
    await enter(cdp, 'keyUp');
    await nothing(page);
    // Let go, and pressed again: it answers.
    await enter(cdp, 'keyDown');
    await enter(cdp, 'keyUp');
    await expect.poll(() => asked(page, RESPOND)).toEqual([{confirmId: 'c1', answer: 'approve'}]);
  });
}

// ---- and what must go on working ----

for (const [name, sent] of Object.entries(NAMES)) {
  for (const how of ['mouse', 'Enter', 'Space', 'click']) {
    test(`once ready, ${how} answers: ${name}`, async ({page}) => {
      await open(page, '/', one);
      const c = card(page, 'c1');
      await ready(c);
      const b = answer(c, name);
      if (how === 'mouse') await page.mouse.click(...(await middle(b)));
      // A screen reader's press: a click with no pointer and no key.
      else if (how === 'click') await b.evaluate((e) => e.click());
      else {
        await b.focus();
        await page.keyboard.press(how);
      }
      await expect.poll(() => asked(page, RESPOND)).toEqual([{confirmId: 'c1', answer: sent}]);
    });
  }
}

test('a screen reader answers after a key was left down elsewhere', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  // Enter held while the window went away.
  await page.evaluate(() => {
    window.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter'}));
    window.dispatchEvent(new Event('blur'));
  });
  await ready(c);
  await answer(c, '허용').evaluate((e) => e.click());
  await expect.poll(() => asked(page, RESPOND)).toHaveLength(1);
});

test('after Cmd+Enter, whose keyup macOS never sends, each way to press answers', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  const cmdEnter = () =>
    page.evaluate(() => window.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', metaKey: true})));
  await ready(c);
  await cmdEnter();
  await page.waitForTimeout(200);
  await answer(c, '거부').evaluate((e) => e.click());
  await expect.poll(() => asked(page, RESPOND)).toHaveLength(1);
  await page.waitForTimeout(1300);
  await ready(c);
  await cmdEnter();
  await answer(c, '거부').focus();
  await page.keyboard.press('Enter');
  await expect.poll(() => asked(page, RESPOND)).toHaveLength(2);
});

test('a touch answers once ready', async ({page, browserName}) => {
  test.skip(browserName !== 'chromium', 'CDP');
  const cdp = await page.context().newCDPSession(page);
  await open(page, '/', one);
  await ready(card(page, 'c1'));
  const [x, y] = await middle(answer(card(page, 'c1'), '허용'));
  await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x, y}]});
  await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
  await expect.poll(() => asked(page, RESPOND)).toHaveLength(1);
});
