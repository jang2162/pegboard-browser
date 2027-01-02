// A recording's replay, in the built-in page and in the loopback page the daemon serves, each as
// it is today and as React draws it.
import {asked, expect, open, test} from './page.mjs';
import {T1, T2} from './model.js';

const goTo = (page, what = 'ok') => page.goto(`/replay/${what}/`);
const hosts = {
  'the built-in page': {
    show: (page) => open(page, '/recordings/r_aaaaaaaa'),
    root: (page) => page.locator('.replay-root'),
  },
  'the loopback page': {show: (page) => goTo(page), root: (page) => page.locator('body')},
};
const list = (page) => page.getByRole('complementary', {name: '동작 목록'});
const step = (page, seq) => list(page).locator(`[data-seq="${seq}"]`);
const mark = (page, seq) => page.locator(`#timeline .mark[data-seq="${seq}"]`);
const side = (page, name) => page.getByRole('button', {name});
const frameNow = (page) => page.locator('#frame').getAttribute('data-name');
const F = (tab, n) => `${tab}/${String(n).padStart(6, '0')}.jpg`;

// (The page that the CLI opens, and the older page, have the name alone.)
const titleOf = (where, mode) => (where === 'the built-in page' && mode === 'on' ? 's_8fk2abcd · 2026-12-22 10:12' : '세션 ‘가격 조사’');

for (const [where, {show, root}] of Object.entries(hosts)) {
  test.describe(where, () => {
    test.beforeEach(async ({page}) => {
      await show(page);
      await expect(root(page)).toHaveAttribute('data-ready', 'true');
    });
    const at = async (page, seq, s, tab = T1) => {
      await expect(root(page)).toHaveAttribute('data-seq', String(seq));
      await expect(root(page)).toHaveAttribute('data-side', s);
      await expect(root(page)).toHaveAttribute('data-tab', tab);
    };

    test('it starts at the first incident and says what the recording holds', async ({page, mode}) => {
      await at(page, 2, 'before');
      await expect(page.getByRole('heading', {level: 1})).toHaveText(titleOf(where, mode));
      await expect(page.locator('#summary')).toHaveText(
        /^10:12:00–10:13:00 · 명령 10 · 실패 6 · 거부 1 · 사람 개입 1 · r_aaaaaaaa$/,
      );
      expect(await frameNow(page)).toBe(F(T1, 2));
      await expect(step(page, 3)).toHaveText(mode === 'on' ? /fill #pw \[redacted\]$/ : /fill #pw \[redacted\] 🔒$/);
      await expect(step(page, 4)).toContainText('사람 개입: click (가능성)');
      await expect(list(page).locator('[data-seq]')).toHaveCount(11);
      await expect(list(page).locator('[data-screen="off"]')).toHaveCount(1);
    });

    test('the sides, the tabs and what was beside the action', async ({page}) => {
      await side(page, '동작 후').click();
      await at(page, 2, 'after');
      expect(await frameNow(page)).toBe(F(T1, 20));
      await expect(page.locator('#frame-info')).toContainText('동작 후 · click #buy');
      const tabs = page.locator('#tabs button');
      // The tab's page after the action is another one.
      await expect(tabs).toHaveText(['1: pay.example', '2: bank.example']);
      await tabs.nth(1).click();
      await at(page, 2, 'after', T2);
      await expect(tabs.nth(1)).toHaveAttribute('aria-pressed', 'true');
      await expect(page.locator('#no-frame')).toHaveText('화면 없음');
      await tabs.nth(0).click();
      await at(page, 2, 'after');
      await page.getByText('이 동작 전후의 네트워크와 콘솔').click();
      await expect(page.locator('#extra-lines li')).toHaveText([
        '10:12:10 GET https://shop.example/api 200',
        '10:12:11 POST https://shop.example/buy net::ERR_FAILED',
        '10:12:11 console.error: boom',
      ]);
    });

    test('the screens that are not there say why, and a late one says so', async ({page}) => {
      await step(page, 3).click();
      await at(page, 3, 'before', T2);
      await expect(page.locator('#no-frame')).toHaveText('화면 삭제됨');
      await step(page, 11).click();
      await expect(page.locator('#no-frame')).toHaveText('화면 기록 꺼짐');
      await step(page, 5).click();
      await side(page, '동작 후').click();
      await expect(page.locator('#frame-info')).toContainText('동작 후 화면 없음 · 10:12:45의 화면');
      await expect(page.locator('#frame-info')).toHaveAttribute('data-late', 'true');
    });

    test('the arrows step through the actions, also after a button was pressed', async ({page}) => {
      await side(page, '동작 후').click();
      await page.keyboard.press('ArrowRight');
      await at(page, 3, 'before', T2);
      await page.keyboard.press('ArrowLeft');
      await page.keyboard.press('ArrowLeft');
      await page.keyboard.press('ArrowLeft');
      await at(page, 1, 'before');
      await page.keyboard.press('Control+ArrowRight');
      await at(page, 1, 'before');
      await step(page, 4).focus();
      await page.keyboard.press('Enter');
      await at(page, 4, 'before');
      await expect(page.locator('#replay-live')).toContainText('사람 개입');
    });

    test('a mark shows the screen before, then the one after', async ({page}) => {
      await mark(page, 5).click();
      await at(page, 5, 'before');
      await expect(mark(page, 5)).toHaveAttribute('aria-current', 'true');
      await mark(page, 5).click();
      await at(page, 5, 'after');
      await mark(page, 5).click();
      await at(page, 5, 'before');
    });

    test('marks with no room are one, which lists them', async ({page}) => {
      const more = page.locator('#timeline .mark.more');
      await expect(more).toHaveText('+2');
      await expect(page.locator('#mark-list')).toBeHidden();
      await more.click();
      const items = page.locator('#mark-list button');
      await expect(items).toHaveText([/실패: click #b9$/, /실패: click #b10$/]);
      await items.last().click();
      await at(page, 10, 'before');
      await expect(page.locator('#mark-list')).toBeHidden();
      await expect(more).toHaveAttribute('aria-current', 'true');
    });

    test('the marks find their rows again when the page changes its width', async ({page, mode}) => {
      const tops = () => page.locator('#timeline .mark').evaluateAll((m) => m.map((e) => e.style.top));
      const before = await tops();
      await page.setViewportSize({width: 390, height: 800});
      await expect.poll(tops).not.toEqual(before);
      // (Without React the built-in page's list of visited pages is wider than this.)
      const past = () => page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      if (mode === 'on') await expect.poll(past).toBeLessThanOrEqual(0);
      await page.setViewportSize({width: 1280, height: 720});
      await expect.poll(tops).toEqual(before);
    });
  });
}

test('the loopback page: a frame that is gone, and a link that ended', async ({page, problems}) => {
  await goTo(page);
  await step(page, 9).click();
  // Frame 9 answers 404, and the link still works.
  await expect(page.locator('#no-frame')).toHaveText('화면 없음');
  await expect(page.locator('#error')).toBeHidden();
  await page.route('**/data', (r) => r.fulfill({status: 404}));
  await step(page, 1).click();
  await step(page, 9).click();
  await expect(page.locator('#error')).toContainText('pegboard recording open');
  await expect(page.locator('body')).toHaveAttribute('data-ready', 'error');
  await expect(page.locator('#screen')).toBeHidden();
  problems.splice(0, problems.length, ...problems.filter((p) => !/404/.test(p)));
});

test('the loopback page of a link that ended says so', async ({page, problems}) => {
  await goTo(page, 'gone');
  await expect(page.locator('#error')).toContainText('녹화를 열지 못했습니다');
  await expect(page.locator('body')).toHaveAttribute('data-ready', 'error');
  problems.splice(0, problems.length, ...problems.filter((p) => !/404/.test(p)));
});

test('what a page chose stays text', async ({page}) => {
  await goTo(page, 'evil');
  await expect(page.locator('body')).toHaveAttribute('data-ready', 'true');
  await expect(page.getByRole('heading', {level: 1})).toContainText('<img src=x');
  await expect(page.locator('#pwn, img[src="x"]')).toHaveCount(0);
  await expect(page.locator('a[href]')).toHaveCount(0);
  await open(page, '/recordings/r_aaaaaaaa', `(w, fx) => {
    const m = fx.evilModel();
    w.answers['recordings.get'] = () => m;
  }`);
  await expect(page.locator('.visit')).toHaveCount(2);
  await expect(page.locator('#pwn, img[src="x"]')).toHaveCount(0);
  await expect(page.locator('.visits')).not.toContainText('\u202e');
  // Its address is not all shown: it is not copied.
  await expect(page.locator('.visits').getByRole('button', {name: '복사'}).first()).toBeDisabled();
});

test('a step does not scroll the page away from the picture', async ({page, mode}) => {
  test.skip(mode === 'off', 'without React it does');
  await page.setViewportSize({width: 390, height: 600});
  await open(page, '/recordings/r_aaaaaaaa');
  await expect(page.locator('.replay-root')).toHaveAttribute('data-ready', 'true');
  for (let i = 0; i < 9; i++) await page.keyboard.press('ArrowRight');
  await expect(page.locator('.replay-root')).toHaveAttribute('data-seq', '11');
  expect(await page.evaluate(() => scrollY)).toBe(0);
});

test('a visited page goes to its moment, and copies its address as text', async ({page}) => {
  await open(page, '/recordings/r_aaaaaaaa');
  const root = page.locator('.replay-root');
  await expect(root).toHaveAttribute('data-ready', 'true');
  await expect(page.locator('#app a[href]')).toHaveCount(0);
  await page.locator('.visits').getByRole('button', {name: '복사'}).last().click();
  expect(await asked(page, 'copy')).toEqual([['https://pay.example/']]);
  await expect(root).toHaveAttribute('data-seq', '2');
  await page.locator('.visit').last().click();
  await expect(root).toHaveAttribute('data-seq', '4');
});

test('keep, and delete once asked', async ({page, mode}) => {
  await open(page, '/recordings/r_aaaaaaaa');
  await expect(page.locator('.replay-root')).toHaveAttribute('data-ready', 'true');
  await page.locator('#keep').click();
  await expect(page.locator('#keep')).toHaveText('보관 해제');
  await page.locator('#keep').click();
  await expect(page.locator('#keep')).toHaveText('보관');
  expect(await asked(page, 'recordings.keep')).toEqual([true, false].map((keep) => ({recordingId: 'r_aaaaaaaa', keep})));
  await page.locator('#delete').dblclick();
  if (mode === 'on') await expect(page.getByRole('alertdialog')).toContainText('되돌릴 수 없습니다');
  else await expect(page.locator('#delete')).toHaveAttribute('data-armed', 'true');
  expect(await asked(page, 'recordings.delete')).toEqual([]);
  await page.waitForTimeout(650);
  if (mode === 'on') await page.getByRole('alertdialog').getByRole('button', {name: '삭제'}).click();
  else await page.locator('#delete').click();
  expect(await asked(page, 'recordings.delete')).toEqual([{recordingId: 'r_aaaaaaaa'}]);
  await expect(page).toHaveURL(/\/recordings$/);
});

test('deleting asks first: no is where the focus starts, and it goes back to the button', async ({page, mode, browserName}) => {
  test.skip(mode === 'off', 'app.js asks with a second press');
  await open(page, '/recordings/r_aaaaaaaa');
  await expect(page.locator('.replay-root')).toHaveAttribute('data-ready', 'true');
  const ask = page.getByRole('alertdialog', {name: '녹화를 삭제할까요?'});
  for (const no of [() => page.keyboard.press('Escape'), () => ask.getByRole('button', {name: '취소'}).click()]) {
    await page.locator('#delete').click();
    await expect(ask.getByRole('button', {name: '취소'})).toBeFocused();
    await no();
    await expect(ask).toHaveCount(0);
    // (Safari gives a clicked button no focus to go back to.)
    if (browserName !== 'webkit') await expect(page.locator('#delete')).toBeFocused();
  }
  expect(await asked(page, 'recordings.delete')).toEqual([]);
});

test('a remote recording is read only', async ({page}) => {
  const relay = 'r_' + 'c'.repeat(16);
  await open(page, `/recordings/${relay}/r_aaaaaaaa`);
  await expect(page.locator('.replay-root')).toHaveAttribute('data-ready', 'true');
  await expect(page.locator('#keep, #delete')).toHaveCount(0);
  await expect(page.locator('#frame')).toHaveAttribute('src', new RegExp(`^/frame/${relay}/r_aaaaaaaa/`));
  expect(await asked(page, 'remote.recordings.get')).toEqual([{browser: relay, recordingId: 'r_aaaaaaaa'}]);
});

test('a running recording is read again and shows what came', async ({page}) => {
  await open(page, '/recordings/r_aaaaaaaa', `(w, fx) => {
    w.answers['recordings.get'] = () => {
      const m = fx.model();
      m.manifest.endedAt = null;
      if (!w.more) m.actions.pop();
      return m;
    };
  }`);
  const steps = list(page).locator('[data-seq]');
  await expect(page.locator('.replay-root')).toHaveAttribute('data-running', 'true');
  await expect(steps).toHaveCount(10);
  await page.evaluate(() => (window.__world.more = true));
  await expect(steps).toHaveCount(11);
  // Nothing is asked once the view is left.
  await page.getByRole('link', {name: '설정'}).click();
  const n = (await asked(page, 'recordings.get')).length;
  await page.waitForTimeout(2300);
  expect(await asked(page, 'recordings.get')).toHaveLength(n);
});

test('a recording that cannot be read says why', async ({page}) => {
  await open(page, '/recordings/r_aaaaaaaa', `(w) => { w.answers['recordings.get'] = {__error: {code: 'not_found'}} }`);
  await expect(page.locator('body')).toContainText('녹화를 열지 못했습니다. 찾을 수 없습니다');
});

test('a recording that cannot be drawn says so', async ({page, mode, problems}) => {
  test.skip(mode === 'off', 'a guard of the React page');
  await open(page, '/recordings/r_aaaaaaaa', `(w, fx) => {
    const m = fx.model();
    m.actions[0].error = {not: 'a text'};
    w.answers['recordings.get'] = () => m;
  }`);
  await expect(page.locator('#app')).toContainText('화면을 표시하지 못했습니다');
  problems.length = 0;
});

test('the lines beside an action stay open from one to the next', async ({page}) => {
  await goTo(page);
  await page.getByText('이 동작 전후의 네트워크와 콘솔').click();
  await expect(page.locator('#extra-lines li').first()).toBeVisible();
  await page.keyboard.press('ArrowRight');
  await expect(page.getByText('이 동작 전후의 네트워크와 콘솔')).toBeHidden();
  await page.keyboard.press('ArrowLeft');
  await expect(page.locator('#extra-lines li').first()).toBeVisible();
});

test('the action shown is said as the one, not as a page', async ({page}) => {
  await goTo(page);
  await expect(step(page, 2)).toHaveAttribute('aria-current', 'true');
  await step(page, 3).click();
  await expect(step(page, 3)).toHaveAttribute('aria-current', 'true');
  await expect(list(page).locator('[aria-current="page"]')).toHaveCount(0);
  await expect(list(page).locator('[aria-current="true"]')).toHaveCount(1);
});

// A recording that runs: `window.__world.grow()` adds an action to it, which the page reads in 2 s.
const running = `(w, fx) => {
  const m = fx.model();
  m.manifest.endedAt = null;
  w.answers['recordings.get'] = () => m;
  w.grow = () => {
    const seq = m.actions.at(-1).seq + 1;
    m.actions.push({...m.actions.at(-1), seq, ts: '2026-12-22T01:13:' + seq + 'Z'});
    m.views.push({...m.views.at(-1), seq});
  };
}`;

test('what was chosen in a running recording stays when more comes', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await open(page, '/recordings/r_aaaaaaaa', running);
  const root = page.locator('.replay-root');
  await expect(root).toHaveAttribute('data-seq', '2');
  await page.getByText('이 동작 전후의 네트워크와 콘솔').click();
  await expect(page.locator('#extra-lines li').first()).toBeVisible();
  await side(page, '동작 후').click();
  await page.evaluate(() => window.__world.grow());
  await expect(step(page, 12)).toBeVisible();
  await expect(root).toHaveAttribute('data-seq', '2');
  await expect(root).toHaveAttribute('data-side', 'after');
  await expect(page.locator('#extra-lines li').first()).toBeVisible();
  await step(page, 4).click();
  await page.evaluate(() => window.__world.grow());
  await expect(step(page, 13)).toBeVisible();
  await expect(root).toHaveAttribute('data-seq', '4');
});

test('a recording that had no action yet shows its first ones', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await open(page, '/recordings/r_aaaaaaaa', `(w, fx) => {
    w.answers['recordings.get'] = () => {
      const m = fx.model();
      m.manifest.endedAt = null;
      if (!w.more) Object.assign(m, {actions: [], views: [], incidents: [], visits: [], startSeq: null});
      return m;
    };
  }`);
  await expect(page.getByText('동작이 없습니다')).toBeVisible();
  await page.evaluate(() => (window.__world.more = true));
  await expect(page.locator('.replay-root')).toHaveAttribute('data-seq', '2');
});

test('a running recording is not offered to be deleted, and says why', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await open(page, '/recordings/r_aaaaaaaa', `(w, fx) => {
    w.answers['recordings.get'] = () => { const m = fx.model(); if (!w.over) m.manifest.endedAt = null; return m; };
  }`);
  await expect(page.locator('.replay-root')).toHaveAttribute('data-running', 'true');
  await expect(page.locator('#delete')).toBeDisabled();
  await expect(page.getByTitle('진행 중인 녹화는 삭제할 수 없습니다')).toBeVisible();
  await page.evaluate(() => (window.__world.over = true));
  await expect(page.locator('#delete')).toBeEnabled();
  await expect(page.getByTitle('진행 중인 녹화는 삭제할 수 없습니다')).toHaveCount(0);
});

test('the list of a “+n” mark stays when the window is another width', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await page.setViewportSize({width: 1100, height: 800});
  await goTo(page);
  await page.locator('#timeline .mark.more').click();
  const listed = page.locator('#mark-list [data-seq]');
  await expect(listed).toHaveCount(2);
  // (A scroll bar that comes with the list makes the page narrower by as much.)
  await page.setViewportSize({width: 1085, height: 800});
  await page.waitForTimeout(300);
  await expect(listed).toHaveCount(2);
  await listed.last().click();
  await expect(listed).toHaveCount(0);
  await expect(page.locator('body')).toHaveAttribute('data-seq', '10');
});

test('a “+n” mark can be read, and is called what it shows', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  await goTo(page);
  const more = page.locator('#timeline .mark.more');
  await expect(more).toHaveText('+2');
  await expect(more).toHaveAccessibleName(/^\+2 /);
  const {size, box, text} = await more.evaluate((e) => {
    const r = document.createRange();
    r.selectNodeContents(e);
    return {size: parseFloat(getComputedStyle(e).fontSize), box: e.getBoundingClientRect().width, text: r.getBoundingClientRect().width};
  });
  expect(size).toBeGreaterThanOrEqual(11);
  expect(text).toBeLessThanOrEqual(box);
});

test('the replay has one main part, and its headings are in order', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  for (const where of Object.keys(hosts)) {
    await hosts[where].show(page);
    await expect(page.getByRole('heading', {level: 1})).toHaveText(titleOf(where, mode));
    await expect(page.getByRole('main')).toHaveCount(1);
    await expect(page.getByRole('main').getByRole('heading', {level: 1})).toBeVisible();
    const levels = await page.locator('h1, h2, h3, h4').evaluateAll((l) => l.filter((e) => e.checkVisibility()).map((e) => Number(e.tagName[1])));
    for (let i = 1; i < levels.length; i++) expect(levels[i] - levels[i - 1], levels.join(' ')).toBeLessThanOrEqual(1);
  }
});

test('a long command does not push the timeline away from the picture', async ({page, mode}) => {
  test.skip(mode === 'off', 'known of the page as it is');
  const script = 'document.querySelectorAll("a[href]").forEach((x) => x.click());'.repeat(12);
  await open(page, '/recordings/r_aaaaaaaa', `(w, fx) => {
    const m = fx.model();
    Object.assign(m.actions[2], {command: 'eval', args: ['eval', ${JSON.stringify(script)}]});
    w.answers['recordings.get'] = () => m;
  }`);
  await expect(page.locator('.replay-root')).toHaveAttribute('data-seq', '2');
  const top = () => page.locator('#timeline').evaluate((e) => e.getBoundingClientRect().top + scrollY);
  const before = await top();
  await page.keyboard.press('ArrowRight');
  await expect(page.locator('.replay-root')).toHaveAttribute('data-seq', '3');
  expect((await top()) - before).toBeLessThanOrEqual(30);
  // All of it is in the list, and said.
  await expect(step(page, 3)).toContainText(script);
  await expect(page.locator('#replay-live')).toContainText(script);
});
