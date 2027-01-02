// The browser's side of chrome://pegboard for the tests: this module is served in place of
// chrome://resources/js/cr.js. It answers with made-up data, keeps what the page asked, and
// refuses a change without a person's input as webui/ui_handler.cc does (ConsumeActivation).
const listeners = new Map();
const world = (window.__world = {
  asked: [],
  // Tests change the answers: method -> function(params) or value.
  answers: {},
  hold: new Set(),
  fire: (event, ...args) => (listeners.get(event) || []).forEach((f) => f(...args)),
  connected: true,
  captured: false,
});

export function addWebUiListener(event, f) {
  if (!listeners.has(event)) listeners.set(event, []);
  listeners.get(event).push(f);
  return {event, f};
}

export function removeWebUiListener({event, f}) {
  listeners.set(event, listeners.get(event).filter((x) => x !== f));
  return true;
}

const fx = await import('/fixtures.js');
const {CHANGES} = fx;
const base = fx.fixtures();
world.fx = fx;
// What the test wants different from the start (open() in page.mjs).
await window.__setup?.(world, fx);

export async function sendWithPromise(message, ...args) {
  if (message === 'ready') return {connected: world.connected, captured: world.captured};
  if (message !== 'request') {
    world.asked.push({method: message, params: args});
    if (message === 'copy' && world.copyError) throw world.copyError;
    return {shown: world.shown !== false};
  }
  const [method, json] = args;
  const params = JSON.parse(json);
  if (CHANGES.has(method) && world.needsClick !== false && !navigator.userActivation?.isActive) {
    world.refused = (world.refused || 0) + 1;
    throw {code: 'needs_click', message: 'this needs a click on a settled page'};
  }
  world.asked.push({method, params});
  if (world.hold.has(method)) return new Promise(() => {});
  const answer = method in world.answers ? world.answers[method] : base[method];
  const v = typeof answer === 'function' ? await answer(params) : answer;
  if (v && v.__error) throw v.__error;
  return structuredClone(v === undefined ? {} : v);
}
