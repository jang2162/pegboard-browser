// 사람 확인 항목 12의 탐침. 결과는 글로만 보이고(chrome.storage.local에도 남아 팝업을 다시
// 열면 마지막 결과가 보인다), 찍은 그림이 있으면 아래에 작게 보인다.
const PAGE = 'chrome://pegboard/';
const out = document.getElementById('out');
const shot = document.getElementById('shot');

function show(text) {
  out.textContent = text;
  chrome.storage.local.set({ last: text });
}

chrome.storage.local.get('last').then((v) => {
  if (v.last) out.textContent = '(마지막 결과) ' + v.last;
});

async function front() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  return tab;
}

async function attempt(name, f) {
  const tab = await front();
  const where = tab ? (tab.url || tab.pendingUrl || '(주소 모름)') : '(앞 탭 없음)';
  try {
    const r = await f(tab);
    show(name + ': 됨\n앞 탭: ' + where + (r ? '\n' + r : ''));
  } catch (e) {
    show(name + ': 안 됨 — ' + String((e && e.message) || e) + '\n앞 탭: ' + where);
  }
}

const actions = {
  capture: () => attempt('찍기', async (tab) => {
    const url = await chrome.tabs.captureVisibleTab(tab.windowId, { format: 'png' });
    shot.src = url;
    shot.hidden = false;
    return '그림 ' + url.length + '자 (아래)';
  }),
  create: () => attempt('새 탭으로 열기', async () => {
    const t = await chrome.tabs.create({ url: PAGE, active: false });
    return '탭 ' + t.id;
  }),
  update: () => attempt('앞 탭을 바꾸기', async (tab) => {
    await chrome.tabs.update(tab.id, { url: PAGE });
  }),
  window: () => attempt('새 창으로 열기', async () => {
    await chrome.windows.create({ url: PAGE, focused: false });
  }),
  script: () => attempt('스크립트', async (tab) => {
    const [r] = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: () => document.body.innerText.slice(0, 200),
    });
    return '읽은 글: ' + JSON.stringify(r && r.result);
  }),
  debug: () => attempt('디버거', async (tab) => {
    await chrome.debugger.attach({ tabId: tab.id }, '1.3');
    await chrome.debugger.detach({ tabId: tab.id });
  }),
  reload: () => attempt('다시 불러오기', async (tab) => {
    await chrome.tabs.reload(tab.id);
  }),
  duplicate: () => attempt('복제', async (tab) => {
    const t = await chrome.tabs.duplicate(tab.id);
    return '새 탭 ' + (t && t.id);
  }),
};

for (const [id, f] of Object.entries(actions)) {
  document.getElementById(id).addEventListener('click', f);
}
