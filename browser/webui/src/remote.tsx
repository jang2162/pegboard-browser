// What stands around a remote session's live screen (remote_screen.js, which draws the screen
// itself and takes the person's input: nothing of that is React's).
import {Alert, Button, Text} from '@develma/ui';
import type {Kit, RemoteShown} from './kit.ts';
import {Back, RemoteSession, ViewTitle} from './lists.tsx';

export function RemoteHead({kit, shown}: {kit: Kit; shown: RemoteShown}) {
  const {b, sessionId} = shown;
  return (
    <>
      <div>
        <Back to="세션" onClick={() => kit.go('now')} />
      </div>
      <ViewTitle>{b ? `원격 · ${kit.plain(b.name, 61)} · ${kit.plain(sessionId, 64)}` : '원격'}</ViewTitle>
      {b && !shown.error && (
        <Text as="p" color="muted">
          {kit.presenceLine(b)}
        </Text>
      )}
    </>
  );
}

export function RemoteRest({kit, shown}: {kit: Kit; shown: RemoteShown}) {
  const {b, session, error} = shown;
  if (!b) return <Alert color="info">이 계정에 없는 릴레이입니다</Alert>;
  if (error) {
    return (
      <Alert
        color="danger"
        className="error"
        action={
          <Button size="sm" color="neutral" onClick={() => void kit.again()}>
            다시 시도
          </Button>
        }
      >
        {`불러오지 못했습니다. ${kit.errorWithMessage(error)}`}
      </Alert>
    );
  }
  if (!session) return <Alert color="info">이미 종료된 세션입니다</Alert>;
  return <RemoteSession kit={kit} b={b} s={session} here />;
}
