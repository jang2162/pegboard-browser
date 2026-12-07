// The test (e2e_webui) calls self.probe(name) through the worker's target and
// reads what each attempt gave: 'ok', or the error's message.
const PAGE = 'chrome://pegboard/';
const message = (e) => String((e && e.message) || e);

async function attempt(f) {
  try {
    await f();
    return 'ok';
  } catch (e) {
    return message(e);
  }
}

async function pageTab() {
  const all = await chrome.tabs.query({});
  return all.find((t) => (t.url || t.pendingUrl || '').startsWith('chrome://pegboard'));
}

self.probe = async (name) => {
  if (name === 'open') {
    const out = {};
    out.create = await attempt(() => chrome.tabs.create({ url: PAGE, active: false }));
    const blank = await chrome.tabs.create({ url: 'about:blank', active: false });
    out.update = await attempt(() => chrome.tabs.update(blank.id, { url: PAGE }));
    await chrome.tabs.remove(blank.id);
    out.window = await attempt(() => chrome.windows.create({ url: PAGE, focused: false }));
    return out;
  }
  const tab = await pageTab();
  if (!tab) {
    return { error: 'no chrome://pegboard tab' };
  }
  if (name === 'capture') {
    return {
      capture: await attempt(() => chrome.tabs.captureVisibleTab(tab.windowId, { format: 'png' })),
    };
  }
  if (name === 'script') {
    return {
      script: await attempt(() =>
        chrome.scripting.executeScript({ target: { tabId: tab.id }, func: () => document.title })),
      debugger: await attempt(async () => {
        await chrome.debugger.attach({ tabId: tab.id }, '1.3');
        await chrome.debugger.detach({ tabId: tab.id });
      }),
    };
  }
  if (name === 'reopen') {
    return {
      reload: await attempt(() => chrome.tabs.reload(tab.id)),
      duplicate: await attempt(async () => {
        const d = await chrome.tabs.duplicate(tab.id);
        if (!d) throw new Error('no duplicate');
      }),
    };
  }
  return { error: 'unknown probe' };
};
