// One recording of the built-in page: its replay (replay.tsx), keep and delete, and the pages
// visited. A remote browser's is read only: it stays there.
import {Badge, Button, Card, EmptyState, Heading, List, ListItem, Text} from '@develma/ui';
import {useEffect, useRef, useState} from 'react';
import type {Kit} from './kit.ts';
import {Failed, Loading} from './lists.tsx';
import {type Model, type ReplayHandle, ReplayHead, ReplayView} from './replay.tsx';

const BY: Record<string, string> = {command: '명령', human: '사람 개입', other: '그 밖'};

// The visited pages. An address is text, never a link: it would open with the person's cookies.
function Visits({kit, model, near}: {kit: Kit; model: Model; near: (ts: string) => void}) {
  const label = new Map((model.tabInfo || []).map((t) => [t.targetId, t.label]));
  return (
    <section className="visits pilot-stack">
      <Heading level={2} size="title">
        방문한 페이지
      </Heading>
      <Card>
        <List divider wrap emptyState={<EmptyState size="sm" title="방문한 페이지가 없습니다" />}>
          {model.visits?.length
            ? model.visits.map((v, i) => {
                // Only what is shown is copied: an address with hidden characters (or cut) is not.
                const shown = kit.plain(v.url, 2000);
                const same = shown === String(v.url);
                return (
                  <ListItem
                    key={i}
                    className="visit"
                    data-by={String(v.by)}
                    title={<span className="url">{shown}</span>}
                    onClick={() => near(v.ts)}
                    action={
                      <span
                        className="copy"
                        title={same ? undefined : '보이지 않는 글자가 들어 있거나 너무 길어 복사하지 않습니다'}
                      >
                        <Button
                          size="sm"
                          color="neutral"
                          disabled={!same}
                          onClick={() =>
                            kit
                              .send('copy', String(v.url))
                              .then(() => kit.say('주소를 복사했습니다'))
                              .catch((e) => kit.say(kit.errorText(e), true))
                          }
                        >
                          복사
                        </Button>
                      </span>
                    }
                  >
                    {`${kit.clock(v.ts)} · ${kit.plain(label.get(v.targetId) || '탭', 60)} · ${kit.word(BY, v.by, 20)}`}
                  </ListItem>
                );
              })
            : null}
        </List>
      </Card>
    </section>
  );
}

function Changes({kit, id, model}: {kit: Kit; id: string; model: Model | null}) {
  // What was just asked for, until the recording is read again.
  const [kept, setKept] = useState<{of: Model | null; keep: boolean} | null>(null);
  const [armed, setArmed] = useState(false);
  const armedAt = useRef(0);
  const keep = kept?.of === model && kept ? kept.keep : !!model?.manifest?.keep;
  useEffect(() => {
    if (!armed) return;
    const t = setTimeout(() => setArmed(false), kit.ARMED_MS);
    return () => clearTimeout(t);
  }, [armed, kit]);
  // Two clicks: the first arms the button for 5 s, the second (not part of a double click) deletes.
  const remove = () => {
    const now = performance.now();
    if (!armed) {
      armedAt.current = now;
      setArmed(true);
    } else if (now - armedAt.current >= 600) {
      setArmed(false);
      kit
        .request('recordings.delete', {recordingId: id})
        .then(() => kit.go('recordings'))
        .catch((e) => kit.say(kit.errorText(e), true));
    }
  };
  return (
    <>
      <Button
        id="keep"
        color="neutral"
        data-keep={keep ? 'true' : 'false'}
        onClick={() =>
          kit
            .request('recordings.keep', {recordingId: id, keep: !keep})
            .then(() => setKept({of: model, keep: !keep}))
            .catch((e) => kit.say(kit.errorText(e), true))
        }
      >
        {keep ? '★ keep 풀기' : '☆ keep'}
      </Button>
      <Button id="delete" color="danger" data-armed={armed ? 'true' : 'false'} onClick={remove}>
        {armed ? '정말 삭제 (한 번 더 누르기)' : '삭제'}
      </Button>
    </>
  );
}

export function Recording({kit, id, browser}: {kit: Kit; id: string; browser: string}) {
  const local = browser === 'local';
  const [model, setModel] = useState<Model | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [root, setRoot] = useState<HTMLElement | null>(null);
  const view = useRef<ReplayHandle>(null);

  useEffect(() => {
    let alive = true;
    // What a running recording has so far: read every 2 s while it runs, shown anew when it grew.
    let shape = '';
    const read = async () => {
      const m = (await (local
        ? kit.request('recordings.get', {recordingId: id})
        : kit.request('remote.recordings.get', {browser, recordingId: id}))) as Model;
      const now = `${m.actions?.length || 0}/${m.manifest?.endedAt || ''}`;
      if (!alive || now === shape) return;
      shape = now;
      setModel(m);
    };
    read().catch((e) => {
      if (!alive) return;
      setError(e);
      kit.retryLater(e);
    });
    const timer = setInterval(() => {
      if (document.visibilityState === 'visible' && shape.endsWith('/') && shape) read().catch(() => {});
    }, 2000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [kit, id, browser, local]);

  const running = !!model && !model.manifest?.endedAt;
  return (
    <>
      <div className="pilot-actions detail-head">
        <Button color="neutral" onClick={() => kit.go('recordings')}>
          ← 기록
        </Button>
        {local ? (
          <Changes kit={kit} id={id} model={model} />
        ) : (
          <Text color="muted" className="pilot-beside">
            {`원격 녹화 (${kit.plain(browser, 18)}) · 원격에 남고 이 기기에 저장하지 않습니다`}
          </Text>
        )}
        {running && (
          <Badge color="info" className="pilot-beside">
            진행 중
          </Badge>
        )}
      </div>
      <ReplayHead model={model} />
      {!model && !error && <Loading />}
      {!!error && <Failed text={`녹화를 열 수 없습니다: ${kit.errorText(error)}`} again={() => void kit.again()} />}
      <div className="replay-root" ref={setRoot} data-running={model ? String(running) : undefined}>
        {model && root && (
          <ReplayView
            key={model.actions?.length}
            ref={view}
            root={root}
            model={model}
            frameUrl={(name) => `/frame/${local ? '' : `${browser}/`}${id}/${name}`}
          />
        )}
      </div>
      {model && <Visits kit={kit} model={model} near={(ts) => view.current?.selectNear(ts)} />}
    </>
  );
}
