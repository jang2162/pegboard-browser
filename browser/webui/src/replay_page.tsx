// The loopback replay page of one recording (plain-Chrome mode; the daemon serves it,
// crates/pegboard-core/src/recording/replay): the view of replay.tsx with this server's data
// and frames.
import {Alert} from '@develma/ui';
import {useEffect, useState} from 'react';
import {createRoot} from 'react-dom/client';
import {Loading} from './lists.tsx';
import {type Model, ReplayHead, ReplayView} from './replay.tsx';

const ask = (method: string) => fetch('data', {method, cache: 'no-store', credentials: 'omit'});

function Page() {
  const [model, setModel] = useState<Model | null>(null);
  const [failed, setFailed] = useState(false);
  const fail = () => {
    document.body.dataset.ready = 'error';
    setFailed(true);
  };
  useEffect(() => {
    ask('GET')
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
      .then((m: Model) => {
        document.title = `pegboard 재생 · ${m.manifest?.sessionName || m.manifest?.recordingId || ''}`;
        setModel(m);
      })
      .catch(fail);
  }, []);
  return (
    <main className="pilot-content pilot-view">
      {failed && (
        <Alert id="error" color="danger" live="assertive">
          녹화를 열지 못했습니다. 링크가 만료되었거나(30분) 녹화가 삭제되었습니다. 터미널에서 pegboard recording open을
          실행해 다시 여세요.
        </Alert>
      )}
      <ReplayHead model={model} />
      {!model && !failed && <Loading />}
      {model && !failed && (
        <ReplayView
          model={model}
          root={document.body}
          frameUrl={(name) => `frames/${name}`}
          checkAlive={() => ask('HEAD').then((r) => r.ok)}
          onGone={fail}
        />
      )}
    </main>
  );
}

const place = document.getElementById('replay')!;
createRoot(place, {
  onUncaughtError: (e) => {
    console.error(e);
    document.body.dataset.ready = 'error';
    queueMicrotask(() => (place.textContent = '녹화를 표시하지 못했습니다.'));
  },
}).render(<Page />);
