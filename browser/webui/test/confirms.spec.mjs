// The confirmation cards: the same rules whichever of app.js and the pilot draws them.
import {answer, asked, card, clickNow, expect, open, pending, ready, test} from './page.mjs';

const RESPOND = 'confirmations.respond';
const one = '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c1")]) }';

test('a card is locked for a second, then answers once', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await expect(c).toHaveAttribute('data-ready', 'false');
  for (const name of ['허용', '거부', '이 세션에서 계속 허용']) await expect(answer(c, name)).toBeDisabled();
  await clickNow(page, answer(c, '허용'));
  expect(await asked(page, RESPOND)).toEqual([]);
  await ready(c);
  await answer(c, '허용').click();
  expect(await asked(page, RESPOND)).toEqual([{confirmId: 'c1', answer: 'approve'}]);
});

test('the lock lasts a second from when the card showed', async ({page}) => {
  await page.addInitScript(() => {
    new MutationObserver(() => {
      const c = document.querySelector('[data-confirm]');
      if (c && !window.__shown) window.__shown = performance.now();
      if (c?.dataset.ready === 'true' && !window.__ready) window.__ready = performance.now();
    }).observe(document, {subtree: true, childList: true, attributes: true});
  });
  await open(page, '/', one);
  await ready(card(page, 'c1'));
  const took = await page.evaluate(() => window.__ready - window.__shown);
  expect(took).toBeGreaterThanOrEqual(950);
  expect(took).toBeLessThan(3000);
});

for (const [name, sent] of [['거부', 'deny'], ['이 세션에서 계속 허용', 'allowForSession']]) {
  test(`${name} sends ${sent}`, async ({page}) => {
    await open(page, '/confirmations', one);
    const c = card(page, 'c1');
    await ready(c);
    await answer(c, name).click();
    expect(await asked(page, RESPOND)).toEqual([{confirmId: 'c1', answer: sent}]);
  });
}

test('a remote card answers its own method and is not offered the session', async ({page}) => {
  await open(page, '/', '(w, fx) => { w.answers.overview = () => fx.overview([], [fx.remoteUpload("c3")]) }');
  const c = card(page, 'c3');
  await ready(c);
  await expect(c.locator('.card-head .meta')).toHaveText(/^ · 프로필 PegboardAgent/);
  await expect(c.locator('.remote-head')).toHaveText('원격: office-mac (r_cccccccccccccccc)');
  await expect(c.getByRole('button')).toHaveCount(2);
  await answer(c, '허용').click();
  expect(await asked(page, 'remote.confirm.respond')).toEqual([{confirmId: 'c3', answer: 'approve'}]);
  expect(await asked(page, RESPOND)).toEqual([]);
});

test('a card that takes the place of another starts its own second', async ({page}) => {
  await open(page, '/', one);
  await ready(card(page, 'c1'));
  await pending(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c2")]) }');
  await expect(card(page, 'c1')).toHaveCount(0);
  await clickNow(page, answer(card(page, 'c2'), '허용'));
  await page.waitForTimeout(300);
  expect(await asked(page, RESPOND)).toEqual([]);
  await ready(card(page, 'c2'));
  await answer(card(page, 'c2'), '허용').click();
  expect(await asked(page, RESPOND)).toEqual([{confirmId: 'c2', answer: 'approve'}]);
});

test('the same list again keeps the card, its place and its lock', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  await answer(c, '거부').focus();
  await c.evaluate((e) => (e.mark = 1));
  await pending(page, one);
  await page.waitForTimeout(250);
  expect(await c.evaluate((e) => [e.mark, e.dataset.ready])).toEqual([1, 'true']);
  await expect(answer(c, '거부')).toBeFocused();
});

test('a new card goes last, also a local one after a remote one', async ({page}) => {
  await open(page, '/', '(w, fx) => { w.answers.overview = () => fx.overview([], [fx.remoteUpload("c3")]) }');
  await ready(card(page, 'c3'));
  await pending(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c1")], [fx.remoteUpload("c3")]) }');
  await expect(page.locator('[data-confirm]')).toHaveCount(2);
  expect(await page.locator('[data-confirm]').evaluateAll((l) => l.map((e) => e.dataset.confirm))).toEqual(['c3', 'c1']);
  await page.waitForTimeout(250);
  await expect(card(page, 'c3')).toHaveAttribute('data-ready', 'true');
  await expect(card(page, 'c1')).toHaveAttribute('data-ready', 'false');
});

test('a card never changes what it says while it waits', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  await pending(page, `(w, fx) => { w.answers.overview = () => fx.overview([{...fx.cookies("c1"), profile: "other"}]) }`);
  await page.waitForTimeout(250);
  await expect(c).toContainText('파일 2개를 https://shop.example에 업로드하려고 합니다');
  await expect(c).not.toContainText('other');
});

test('a moved card locks again for a second', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  await page.evaluate(() => {
    const line = document.createElement('div');
    line.style.height = '40px';
    document.getElementById('app').prepend(line);
  });
  await expect(c).toHaveAttribute('data-ready', 'false');
  await clickNow(page, answer(c, '허용'));
  expect(await asked(page, RESPOND)).toEqual([]);
  const at = Date.now();
  await ready(c);
  expect(Date.now() - at).toBeGreaterThan(600);
  await answer(c, '허용').click();
  expect(await asked(page, RESPOND)).toHaveLength(1);
});

test('a card moved by a transform locks again', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  await page.evaluate(() => (document.getElementById('app').style.transform = 'translateY(30px)'));
  await expect(c).toHaveAttribute('data-ready', 'false');
  await clickNow(page, answer(c, '허용'));
  expect(await asked(page, RESPOND)).toEqual([]);
});

test('a button that moves in a card that stays locks again', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await c.evaluate((e) => Object.assign(e.style, {height: '600px', display: 'block'}));
  await page.waitForTimeout(1300);
  await ready(c);
  const still = await c.evaluate((e) => {
    const before = e.getBoundingClientRect();
    e.querySelector('.sentence').style.paddingTop = '40px';
    const after = e.getBoundingClientRect();
    return before.top === after.top && before.height === after.height;
  });
  expect(still).toBe(true);
  await expect(c).toHaveAttribute('data-ready', 'false');
  await clickNow(page, answer(c, '허용'));
  expect(await asked(page, RESPOND)).toEqual([]);
});

test('a press that began while the card was locked does not answer', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  const b = await answer(c, '허용').boundingBox();
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await ready(c);
  await page.mouse.up();
  await page.waitForTimeout(200);
  expect(await asked(page, RESPOND)).toEqual([]);
});

test('a long press on a ready button answers: being pressed is not a move', async ({page}) => {
  await open(page, '/', one);
  const c = card(page, 'c1');
  await ready(c);
  const b = await answer(c, '허용').boundingBox();
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(400);
  await expect(c).toHaveAttribute('data-ready', 'true');
  await page.mouse.up();
  await expect.poll(() => asked(page, RESPOND)).toEqual([{confirmId: 'c1', answer: 'approve'}]);
});

test('the keyboard answers: Tab from the heading, Enter', async ({page, browserName}) => {
  test.skip(browserName === 'webkit', 'Safari does not Tab to buttons unless the person turns it on');
  await open(page, '/confirmations', one);
  const c = card(page, 'c1');
  await ready(c);
  await page.getByRole('link', {name: /세션/}).focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('h2:focus')).toHaveText('대기 중인 요청 1');
  await ready(c);
  await page.keyboard.press('Tab');
  await expect(c.locator('button:focus')).toHaveCount(1);
  const first = await c.locator('button:focus').innerText();
  await page.keyboard.press('Enter');
  await expect.poll(() => asked(page, RESPOND)).toHaveLength(1);
  expect((await asked(page, RESPOND))[0].answer).toBe(first === '거부' ? 'deny' : 'approve');
});

const EVIL = `<img src=x onerror="window.pwned=1"><script>window.pwned=1</script><a href="javascript:alert(1)">x</a>`;

test('text of an agent or a remote machine never becomes HTML', async ({page}) => {
  await open(
    page,
    '/confirmations',
    `(w, fx) => {
      const evil = ${JSON.stringify(EVIL)};
      const c = {...fx.upload('c1', evil), sessionId: evil, profile: evil,
        details: [{label: evil, value: evil}, {label: '대상 페이지', value: evil}, {label: '파일', value: evil}]};
      const r = {...c, confirmId: 'c3', remote: {relay: evil, relayName: evil}};
      w.answers.overview = () => fx.overview([c], [r]);
    }`,
  );
  await expect(page.locator('[data-confirm]')).toHaveCount(2);
  await page.waitForTimeout(300);
  const got = await page.locator('[data-confirm]').evaluateAll((l) => ({
    pwned: typeof window.pwned,
    bad: l.reduce((n, e) => n + e.querySelectorAll('img, script, a, iframe, object, style, [onerror]').length, 0),
    text: l.map((e) => e.textContent.split('<img src=x onerror="window.pwned=1">').length - 1),
  }));
  expect(got.pwned).toBe('undefined');
  expect(got.bad).toBe(0);
  expect(got.text[0]).toBeGreaterThanOrEqual(6);
});

test('a name cannot pose as the lines around it', async ({page}) => {
  await open(
    page,
    '/',
    `(w, fx) => { w.answers.overview = () => fx.overview(
      [fx.upload('c1', '» (s_bbbbbbbb)\\u202e\\n · 프로필 Default')],
      [fx.remoteUpload('c3', 'a«b·c\\u202ed (r_x)')]) }`,
  );
  await expect(card(page, 'c3').locator('.remote-head')).toHaveText(
    '원격: a\\u{ab}b\\u{b7}c\uFFFDd \\u{28}r_x\\u{29} (r_cccccccccccccccc)',
  );
  await expect(card(page, 'c1').locator('.name')).toHaveText(
    '에이전트가 붙인 이름: «\\u{bb} \\u{28}s_bbbbbbbb\\u{29}\uFFFD\\u{b7} \\u{b7} 프로필 Default»',
  );
  await expect(card(page, 'c1').locator('.card-head')).toHaveText(/^세션 s_8fk2abcd · 프로필 default · \d+초 남음$/);
});

test('two quick clicks on a ready button are two answers at most, never on another card', async ({page}) => {
  await open(page, '/', '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c1"), fx.cookies("c2")]) }');
  const c = card(page, 'c1');
  await ready(c);
  const b = await answer(c, '허용').boundingBox();
  // The first answer's card goes at once, and the next one comes under the pointer.
  await page.evaluate(() => {
    window.__world.answers['confirmations.respond'] = () => {
      window.__world.answers.overview = () => window.__world.fx.overview([window.__world.fx.cookies('c2')]);
      window.__world.fire('pegboard-changed', ['confirmations']);
      return {};
    };
  });
  await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2, {clickCount: 2, delay: 40});
  await page.waitForTimeout(400);
  expect((await asked(page, RESPOND)).filter((a) => a.confirmId !== 'c1')).toEqual([]);
});

test('the time left counts down and ends', async ({page}) => {
  await open(page, '/', '(w, fx) => { w.answers.overview = () => fx.overview([fx.upload("c1", "n", {expiresAt: w.at ??= fx.in_(3)})]) }');
  const left = card(page, 'c1').locator('.left');
  await expect(left).toHaveText(/[123]초 남음/);
  await expect(left).toHaveText(' · 시간 초과', {timeout: 6000});
});

test('nothing is shown while the tab is captured, and the lock starts again after', async ({page}) => {
  await open(page, '/', one);
  await ready(card(page, 'c1'));
  await page.evaluate(() => window.__world.fire('pegboard-capture', true));
  await expect(page.locator('[data-confirm]')).toHaveCount(0);
  await page.waitForTimeout(250);
  await page.evaluate(() => window.__world.fire('pegboard-capture', false));
  await expect(card(page, 'c1')).toHaveAttribute('data-ready', 'false');
  await ready(card(page, 'c1'));
});

test('an answer that comes late shows nothing while the tab is captured', async ({page}) => {
  await open(page, '/settings', `(w, fx) => {
    w.answers['settings.sync.get'] = () => new Promise((ok) => (w.late = () => ok(fx.fixtures()['settings.sync.get'])));
  }`);
  await page.waitForFunction(() => window.__world.late);
  await page.evaluate(() => window.__world.fire('pegboard-capture', true));
  await page.evaluate(() => window.__world.late());
  await page.waitForTimeout(300);
  await expect(page.locator('#save')).toBeHidden();
  await expect(page.locator('#app')).toBeHidden();
  await page.evaluate(() => window.__world.fire('pegboard-capture', false));
  await page.waitForTimeout(100);
  await page.evaluate(() => window.__world.late());
  await expect(page.locator('#save')).toBeVisible();
});

test('the directories of a path keep their order', async ({page}) => {
  await open(page, '/', `(w, fx) => { w.answers.overview = () => fx.overview([fx.upload('c1', 'n', {details: [
    {label: '파일', value: '/tmp/\u05d0\u05d1\u05d2/\u05d3\u05d4\u05d5/x.pdf'}]})]) }`);
  const [a, b] = await card(page, 'c1').locator('dd').evaluate((dd) => {
    const w = document.createTreeWalker(dd, NodeFilter.SHOW_TEXT);
    const t = w.nextNode();
    const x = (c) => {
      const r = document.createRange();
      const i = t.data.indexOf(c);
      r.setStart(t, i);
      r.setEnd(t, i + 1);
      return r.getBoundingClientRect().left;
    };
    return [x('\u05d0'), x('\u05d3')];
  });
  expect(a).toBeLessThan(b);
});

test('a remote card has its own edge', async ({page}) => {
  await open(page, '/');
  // Its border, or a strip drawn on its left side.
  const edge = (id) =>
    card(page, id).evaluate((e) => {
      const strip = getComputedStyle(e, '::before');
      return getComputedStyle(e).borderLeftWidth === '3px' || (strip.width === '3px' && strip.left === '0px');
    });
  expect(await edge('c3')).toBe(true);
  expect(await edge('c1')).toBe(false);
});
