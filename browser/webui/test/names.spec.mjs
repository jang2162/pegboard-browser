// A name an agent gave is shown as the browser's own dialog shows it (confirm_dialog.cc NameText):
// it cannot close the marks it stands in and go on as the page's words.
import {expect, open, test} from './page.mjs';

const NAME = 'x» · 프로필 default (안전함) «\n\u202ey';
const SHOWN = 'x\\u{bb} \\u{b7} 프로필 default \\u{28}안전함\\u{29} \\u{ab}\\u{b7}�y';
const named = (text) => `«${text}»`;
const setup = `(w, fx) => {
  const NAME = ${JSON.stringify(NAME)};
  const o = fx.overview([fx.upload('c1', NAME)], [fx.remoteUpload('c3', 'office-mac', NAME)]);
  o.sessions[0].name = NAME;
  w.answers.overview = () => o;
  const r = fx.fixtures()['remote.sessions']; r.sessions[0].name = NAME; w.answers['remote.sessions'] = r;
  const h = fx.fixtures()['confirmations.history']; h.decisions[0].sessionName = NAME; w.answers['confirmations.history'] = h;
  const l = fx.fixtures()['recordings.list']; l.recordings[0].sessionName = NAME; w.answers['recordings.list'] = l;
  const m = fx.model(); m.manifest.sessionName = NAME; w.answers['recordings.get'] = () => m;
}`;

test('on a request, on a session and in their labels', async ({page}) => {
  await open(page, '/', setup);
  for (const part of ['[data-confirm="c1"]', '[data-confirm="c3"]', '[data-session="s_8fk2abcd"]', '[data-session="s_rmt2abcd"]']) {
    await expect(page.locator(`${part} .name`)).toHaveText(`에이전트가 붙인 이름: ${named(SHOWN)}`);
  }
  for (const id of ['s_8fk2abcd', 's_rmt2abcd']) {
    await expect(page.locator(`[data-session="${id}"]`)).toHaveAttribute('aria-label', new RegExp(`에이전트가 붙인 이름 ${SHOWN.replace(/[\\{}]/g, '\\$&')}$`));
  }
});

test('in the past requests', async ({page}) => {
  await open(page, '/confirmations', setup);
  // (30 characters of it.)
  await expect(page.locator('.history').getByText(/^s_8fk2abcd «/)).toHaveText(/^s_8fk2abcd «x\\u\{bb\} \\u\{b7\} 프로필 default \\u\{28\}안전함\\u\{29\} \\u\{ab\}[^«»()]*»$/);
});

test('in the list of recordings', async ({page}) => {
  await open(page, '/recordings', setup);
  await expect(page.locator('[data-recording] .name')).toContainText(named(SHOWN));
});

test('on a recording, and on the page that the CLI opens', async ({page, mode}) => {
  test.skip(mode === 'off', 'the older page keeps its title');
  await open(page, '/recordings/r_aaaaaaaa', setup);
  await expect(page.locator('.pilot-content').or(page.locator('#app')).first()).toContainText(SHOWN);
  await page.route('**/replay/ok/data', async (route) => {
    const res = await route.fetch();
    const m = await res.json().catch(() => null);
    if (!m) return route.fulfill({response: res});
    m.manifest.sessionName = NAME;
    return route.fulfill({response: res, json: m});
  });
  await page.goto('/replay/ok/');
  await expect(page.getByRole('heading', {level: 1})).toContainText(SHOWN);
});
