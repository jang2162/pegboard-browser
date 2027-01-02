// One recording of the built-in page: its replay (replay.tsx), keep and delete, and the pages
// visited. A remote browser's is read only: it stays there.
import {Badge, Button, Card, ConfirmDialog, EmptyState, Heading, List, ListItem, Text, ToggleButton} from '@develma/ui';
import {useEffect, useRef, useState} from 'react';
import type {Kit} from './kit.ts';
import {Back, Failed, Loading} from './lists.tsx';
import {type Model, type Moment, type ReplayHandle, ReplayHead, ReplayView} from './replay.tsx';

const BY: Record<string, string> = {command: '명령', human: '사람 개입', other: '기타'};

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
                        title={same ? undefined : '보이지 않는 문자가 있거나 너무 길어 복사할 수 없습니다'}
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

function Changes({kit, id, model, running}: {kit: Kit; id: string; model: Model | null; running: boolean}) {
  // What was just asked for, until the recording is read again.
  const [kept, setKept] = useState<{of: Model | null; keep: boolean} | null>(null);
  const [asking, setAsking] = useState(false);
  const keep = kept?.of === model && kept ? kept.keep : !!model?.manifest?.keep;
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
        {keep ? '보관 해제' : '보관'}
      </Button>
      <span className="pilot-slot" title={running ? '진행 중인 녹화는 삭제할 수 없습니다' : undefined}>
        <Button id="delete" color="danger" disabled={running} onClick={() => setAsking(true)}>
          삭제
        </Button>
      </span>
      <ConfirmDialog
        isOpen={asking}
        onOpenChange={setAsking}
        tone="danger"
        title="녹화를 삭제할까요?"
        description="화면과 동작 기록이 모두 삭제되며 되돌릴 수 없습니다."
        confirmLabel="삭제"
        errorMessage={(e) => `삭제하지 못했습니다. ${kit.errorText(e)}`}
        onConfirm={() => kit.request('recordings.delete', {recordingId: id}).then(() => kit.go('recordings'))}
      />
    </>
  );
}

export function Recording({kit, id, browser, at}: {kit: Kit; id: string; browser: string; at: Moment}) {
  const local = browser === 'local';
  const [model, setModel] = useState<Model | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [root, setRoot] = useState<HTMLElement | null>(null);
  const view = useRef<ReplayHandle>(null);

  useEffect(() => {
    let alive = true;
    // What a running recording has so far: read every 2 s while it runs, drawn when it grew.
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
  // Whether each new action of a running one is shown as it comes, until the person picks another.
  const [follow, setFollow] = useState(at === 'end');
  return (
    <>
      <div className="pilot-actions detail-head">
        <Back to="녹화" onClick={() => kit.go('recordings')} />
        {local ? (
          <Changes kit={kit} id={id} model={model} running={running} />
        ) : (
          <Text color="muted" className="pilot-beside">
            {`원격 녹화 (${kit.plain(browser, 18)}) · 이 기기에는 저장하지 않습니다`}
          </Text>
        )}
        {running && (
          <Badge color="info" className="pilot-beside">
            진행 중
          </Badge>
        )}
        {running && (
          <ToggleButton size="sm" className="pilot-beside" isSelected={follow} onChange={setFollow}>
            마지막 동작 따라가기
          </ToggleButton>
        )}
      </div>
      <ReplayHead model={model} when={kit.clock} />
      {!model && !error && <Loading />}
      {!!error && <Failed text={`녹화를 열지 못했습니다. ${kit.errorText(error)}`} again={() => void kit.again()} />}
      <div className="replay-root" ref={setRoot} data-running={model ? String(running) : undefined}>
        {model && root && (
          <ReplayView
            ref={view}
            root={root}
            model={model}
            at={at}
            follow={running && follow}
            onPick={() => setFollow(false)}
            frameUrl={(name) => `/frame/${local ? '' : `${browser}/`}${id}/${name}`}
          />
        )}
      </div>
      {model && <Visits kit={kit} model={model} near={(ts) => view.current?.selectNear(ts)} />}
    </>
  );
}
