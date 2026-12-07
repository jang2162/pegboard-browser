// The loopback replay page of one recording (plain-Chrome mode): the shared replay view
// (replay_view.js, the same one the built-in Pegboard page uses) with this server's data and
// frames. Nothing here is parsed as HTML.
import ReplayView from './replay_view.js';

function fail() {
  const p = document.getElementById('error');
  p.textContent = '녹화를 열 수 없습니다. 링크가 끝났거나(30분) 녹화가 지워졌을 수 있습니다. pegboard recording open으로 다시 여세요.';
  p.hidden = false;
  document.body.dataset.ready = 'error';
}

ReplayView({
  root: document.body,
  loadModel: () =>
    fetch('data', { cache: 'no-store', credentials: 'omit' }).then((r) =>
      r.ok ? r.json() : Promise.reject(new Error(String(r.status))),
    ),
  frameUrl: (name) => 'frames/' + name,
  // Whether the link still works (a frame that does not load: gone, or the whole link?).
  checkAlive: () =>
    fetch('data', { method: 'HEAD', cache: 'no-store', credentials: 'omit' }).then((r) => r.ok),
  onModel: (model) => {
    const m = model.manifest || {};
    document.title = 'pegboard 재생 · ' + (m.sessionName || m.recordingId || '');
  },
  onError: fail,
});
