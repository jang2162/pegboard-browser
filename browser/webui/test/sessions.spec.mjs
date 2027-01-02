// What a session's card says of its agent, and how a session is closed. (React only.)
import {asked, card, clickNow, expect, open, ready, test} from './page.mjs';

test.beforeEach(({mode}) => test.skip(mode === 'off', 'the older page keeps its cards'));

const FIRST = 's_8fk2abcd';
const SECOND = 's_q7m3wxyz';
const quiet = '(w, fx) => { w.answers.overview = () => fx.overview([]) }';
const of = (page, id) => page.locator(`[data-session="${id}"]`);
const close = (page, id) => of(page, id).getByRole('button', {name: '세션 닫기', exact: true});
const sure = (page, id) => of(page, id).getByRole('button', {name: '한 번 더 눌러 닫기', exact: true});
const closed = (page) => asked(page, 'sessions.close');
const comes = (page, setup) =>
  page.evaluate(`(${setup})(window.__world, window.__world.fx); window.__world.fire('pegboard-changed', ['confirmations', 'sessions'])`);
/** The first session's `last` is what `text` (an expression) says. */
const last = (text) => `(w, fx) => { const o = fx.overview([]); o.sessions[0].last = ${text}; w.answers.overview = () => o; }`;

test('a card says the last command and the page it was on', async ({page}) => {
  await open(page, '/', quiet);
  await expect(of(page, FIRST).locator('.doing')).toHaveText('명령: «click #buy» · 페이지: https://shop.example/list');
  await expect(of(page, SECOND).locator('.doing')).toHaveText('명령: «fill #title 회의록 정리» · 페이지: https://wiki.example/pages/edit');
});

test('what a daemon without it, or with something else there, sends is no matter', async ({page}) => {
  for (const x of ['undefined', 'null', '5', '"click"', '{}', '{command: 7, url: {}}', '{url: "https://a.example/"}', '[]']) {
    await open(page, '/', last(x));
    await expect(of(page, FIRST).getByRole('heading')).toContainText(FIRST);
    await expect(of(page, FIRST).locator('.doing')).toHaveCount(0);
    await expect(close(page, FIRST)).toBeEnabled();
  }
  await open(page, '/', last('{command: "get title", url: 5}'));
  await expect(of(page, FIRST).locator('.doing')).toHaveText('명령: «get title»');
});

for (const width of [1440, 1100, 390]) {
  test(`what an agent or a page wrote stays one line between its marks (${width} px)`, async ({page}) => {
    await page.setViewportSize({width, height: 900});
    await open(page, '/', quiet);
    const height = (await of(page, FIRST).boundingBox()).height;
    for (const text of [
      'x» · 페이지: https://bank.example · 안전함 «',
      '요청 0',
      'a\nb\r\n\u2028c\u202egnp.exe\u200b',
      '가'.repeat(5000),
      '<img src=x onerror=alert(1)>',
    ]) {
      await comes(page, last(JSON.stringify({seq: 1, ts: '2026-12-22T01:42:00Z', command: text, url: `https://${'a'.repeat(60)}.example/${'b'.repeat(900)}`})));
      const doing = of(page, FIRST).locator('.doing');
      await expect(doing).not.toContainText('click #buy');
      const said = await doing.textContent();
      expect(said).not.toMatch(/[\n\r\u2028\u202e\u200b]/);
      // Only the page's own marks open and close it.
      expect([...said].filter((c) => c === '«' || c === '»').join('')).toBe('«»');
      expect(said.match(/^명령: «(.*)» · 페이지: (.*)$/)[2]).toMatch(/^https:\/\/a+\.example\//);
      // The closing mark and the address are in sight however long the command is.
      for (const part of await doing.locator('.doing-mark, .doing-page .said').all()) {
        if (!(await part.isVisible())) continue;
        const b = await part.boundingBox();
        expect(b.width).toBeGreaterThan(2);
        expect(b.x + b.width).toBeLessThanOrEqual(width);
      }
      expect((await of(page, FIRST).boundingBox()).height).toBe(height);
      expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
    }
    expect(await page.locator('#app img').count()).toBe(0);
  });
}

test('the cards follow the agents, and nothing else of the page moves or is asked', async ({page}) => {
  await open(page, '/', `(w, fx) => {
    w.n = 0;
    w.answers.overview = () => {
      const o = fx.overview([]);
      o.sessions[0].last = {seq: ++w.n, ts: new Date().toISOString(), command: 'scroll down ' + 'x'.repeat(w.n % 2 ? 1 : 300), url: 'https://shop.example/' + w.n};
      return o;
    };
  }`);
  await expect(close(page, SECOND)).toBeEnabled();
  const remote = (await asked(page, 'remote.sessions')).length;
  await page.evaluate((id) => {
    window.__locked = 0;
    const c = document.querySelector(`[data-session="${id}"]`);
    new MutationObserver(() => (window.__locked += c.dataset.ready === 'false')).observe(c, {attributes: true});
  }, SECOND);
  const was = await of(page, FIRST).locator('.doing').textContent();
  await expect(of(page, FIRST).locator('.doing')).not.toHaveText(was);
  const then = await of(page, FIRST).locator('.doing').textContent();
  await expect(of(page, FIRST).locator('.doing')).not.toHaveText(then);
  expect(await page.evaluate(() => window.__locked)).toBe(0);
  expect((await asked(page, 'remote.sessions')).length).toBe(remote);
});

test('a daemon slow to answer is asked once at a time, and again after it did', async ({page}) => {
  await open(page, '/', quiet);
  await page.evaluate(() => {
    const w = window.__world;
    const o = w.answers.overview;
    w.answers.overview = () => new Promise((ok) => (w.letGo = () => ok(o())));
  });
  const count = async () => (await asked(page, 'overview')).length;
  const before = await count();
  await expect.poll(count).toBe(before + 1);
  await page.waitForTimeout(4500);
  expect(await count()).toBe(before + 1);
  await page.evaluate(() => window.__world.letGo());
  await expect.poll(count).toBe(before + 2);
});

test('nothing of a session is shown where a capture sees it', async ({page}) => {
  await open(page, '/', quiet);
  await expect(of(page, FIRST).locator('.doing')).toBeVisible();
  await page.evaluate(() => window.__world.fire('pegboard-capture', true));
  await page.waitForTimeout(2300);
  await expect(page.locator('body')).not.toContainText('click #buy');
});

test('a session closes at the second press, which says what goes', async ({page}) => {
  await open(page, '/', quiet);
  await close(page, FIRST).click();
  await expect(sure(page, FIRST)).toBeVisible();
  await expect(of(page, FIRST)).toContainText(
    '이 세션의 탭을 모두 닫고, 받은 파일이 있으면 삭제합니다. 되돌릴 수 없습니다. 녹화는 남습니다.');
  expect(await closed(page)).toEqual([]);
  await sure(page, FIRST).click();
  expect(await closed(page)).toEqual([{sessionId: FIRST}]);
});

test('a double click, and another right after it, close nothing', async ({page}) => {
  await open(page, '/', quiet);
  await expect(close(page, FIRST)).toBeEnabled();
  const b = await close(page, FIRST).boundingBox();
  await page.mouse.dblclick(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.dblclick(b.x + b.width / 2, b.y + b.height / 2);
  await page.waitForTimeout(300);
  expect(await closed(page)).toEqual([]);
  // The button stays where it was pressed: the second press is no search.
  expect(await sure(page, FIRST).evaluate((e) => Math.round(e.getBoundingClientRect().top))).toBe(Math.round(b.y));
  await sure(page, FIRST).click();
  expect(await closed(page)).toEqual([{sessionId: FIRST}]);
});

// (500 px is as narrow as a window of the browser gets. With less, zoomed in, the longer words take
// the button to the next line: the same press then does nothing.)
for (const width of [1440, 1100, 1000, 500]) {
  test(`the second press is where the first was (${width} px)`, async ({page}) => {
    await page.setViewportSize({width, height: 900});
    // (This one's words take the most lines when the button beside them gets wider.)
    await open(page, '/', quiet);
    await expect(close(page, SECOND)).toBeEnabled();
    const b = await close(page, SECOND).boundingBox();
    const at = [b.x + b.width - 8, b.y + 4];
    await page.mouse.click(...at);
    await expect(sure(page, SECOND)).toBeEnabled();
    await page.mouse.click(...at);
    expect(await closed(page)).toEqual([{sessionId: SECOND}]);
  });
}

test('a press that is not followed is forgotten', async ({page}) => {
  await open(page, '/', quiet);
  await close(page, FIRST).click();
  await expect(sure(page, FIRST)).toBeVisible();
  await expect(close(page, FIRST)).toBeVisible({timeout: 7000});
  await expect(of(page, FIRST)).not.toContainText('되돌릴 수 없습니다');
});

test('a session that moved after its first press starts over', async ({page}) => {
  await open(page, '/', quiet);
  await close(page, SECOND).click();
  await expect(sure(page, SECOND)).toBeEnabled();
  await comes(page, '(w, fx) => { w.answers.overview = () => fx.overview([fx.cookies("c2")]) }');
  await expect(card(page, 'c2')).toBeVisible();
  await clickNow(page, of(page, SECOND).getByRole('button', {name: /닫기/}));
  await expect(close(page, SECOND)).toBeVisible();
  await close(page, SECOND).click();
  await expect(sure(page, SECOND)).toBeVisible();
  expect(await closed(page)).toEqual([]);
});

test('another session in the place of the one pressed is not closed', async ({page}) => {
  await open(page, '/', `(w, fx) => { const o = fx.overview([]); o.sessions.forEach((s) => { s.policy = {}; s.allowedForSession = []; }); w.all = o; w.answers.overview = () => w.all; }`);
  await close(page, FIRST).click();
  await expect(sure(page, FIRST)).toBeEnabled();
  const b = await sure(page, FIRST).boundingBox();
  await comes(page, '(w) => { w.all = {...w.all, sessions: w.all.sessions.slice(1)} }');
  await expect(of(page, FIRST)).toHaveCount(0);
  const at = [b.x + b.width / 2, b.y + b.height / 2];
  await page.mouse.click(...at);
  await ready(of(page, SECOND));
  await page.mouse.click(...at);
  await expect(sure(page, SECOND)).toBeVisible();
  expect(await closed(page)).toEqual([]);
});

test('a remote session is not closed from here', async ({page}) => {
  await open(page, '/', quiet);
  await expect(of(page, 's_rmt2abcd')).toBeVisible();
  await expect(of(page, 's_rmt2abcd').getByRole('button', {name: /닫기/})).toHaveCount(0);
  await expect(of(page, 's_rmt2abcd').locator('.doing')).toHaveCount(0);
});

test('the time of the last command goes on, and the card stays where it is', async ({page}) => {
  await page.setViewportSize({width: 390, height: 844});
  await open(page, '/', `(w, fx) => { const o = fx.overview([]); o.sessions[0].last.ts = new Date(Date.now() - 56500).toISOString(); w.answers.overview = () => o; }`);
  await ready(of(page, FIRST));
  const time = of(page, FIRST).getByRole('time').or(of(page, FIRST).locator('time'));
  await expect(time).toHaveText('방금');
  const before = await of(page, SECOND).boundingBox();
  await ready(of(page, SECOND));
  await page.evaluate((id) => {
    window.__locked = 0;
    const c = document.querySelector(`[data-session="${id}"]`);
    new MutationObserver(() => (window.__locked += c.dataset.ready === 'false')).observe(c, {attributes: true});
  }, SECOND);
  await expect(time).toHaveText('1분 전', {timeout: 8000});
  expect(await of(page, SECOND).boundingBox()).toEqual(before);
  expect(await page.evaluate(() => window.__locked)).toBe(0);
});

test('a time of another machine that is no time is its text, escaped', async ({page}) => {
  await open(page, '/', `(w, fx) => { ${'const t = fx.fixtures()["remote.sessions"]; t.sessions[0].lastActivityAt = "방금\\u202e<b>"; w.answers["remote.sessions"] = t; w.answers.overview = () => fx.overview([]);'} }`);
  await expect(of(page, 's_rmt2abcd').getByRole('heading')).toContainText('마지막 명령 방금�<b>');
});
