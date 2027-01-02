// The page around the views: the name and the daemon's state, the views' links, the two banners
// and the line that says what came of a click. app.js holds what they say (kit.shell's caller).
import {AppHeader, Alert, Badge, Banner, Button, ConfirmDialog, NavBar, NavBarItem, Sidebar, SidebarItem, SidebarNav, UIProvider} from '@develma/ui';
import {useEffect, useLayoutEffect, useState, useSyncExternalStore} from 'react';
import {createPortal} from 'react-dom';

export type ShellState = {
  views: [view: string, word: string][];
  view: string;
  connected: boolean | null;
  captured: boolean;
  version: string;
  /** Confirmations that wait. */
  waiting: number;
  /** The one of them that ends first, and when (not a number: it is not known). */
  soonest: {key: string; at: number} | null;
  notice: {text: string; isError: boolean} | null;
  /** The person goes from settings that are not saved: whether they do is asked. */
  leaving: boolean;
};

const at = (id: string) => document.getElementById(id)!;

// Under this width the links stand in the header.
const narrow = matchMedia('(max-width: 800px)');
const onNarrow = (f: () => void) => {
  narrow.addEventListener('change', f);
  return () => narrow.removeEventListener('change', f);
};

// Says to a screen reader that a request came, on every view: the card does not take the focus, and
// one waits a minute at most.
function WaitingSaid({waiting}: {waiting: number}) {
  const [said, setSaid] = useState({waiting: 0, text: ''});
  if (said.waiting !== waiting) {
    setSaid({waiting, text: waiting > said.waiting ? `새 요청이 있습니다. 대기 중인 요청 ${waiting}` : ''});
  }
  return (
    <div id="waiting-said" aria-live="polite" className="pilot-said">
      {said.text}
    </div>
  );
}

const secondsTo = (at: number) => Math.max(0, Math.round((at - Date.now()) / 1000));

// The way to the requests from a view that does not show them. The header keeps its height without
// it (pilot.css), so nothing under it moves. Nothing of it is said each second: WaitingSaid tells.
function Waits({s, goToRequest}: {s: ShellState; goToRequest: (key: string) => void}) {
  return (
    <Button size="sm" color="primary" onClick={() => s.soonest && goToRequest(s.soonest.key)}>
      <WaitingLeft s={s} word="요청" />
    </Button>
  );
}

// How many wait, and how long the first of them still does.
function WaitingLeft({s, word}: {s: ShellState; word: string}) {
  const at = s.soonest?.at ?? NaN;
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((n) => n + 1), 250);
    return () => clearInterval(t);
  }, []);
  const left = secondsTo(at);
  return `${word} ${s.waiting}${Number.isNaN(at) ? '' : left ? ` · ${left}초 남음` : ' · 시간 초과'}`;
}

export function Shell({s, go, goToRequest, answerLeaving}: {
  s: ShellState;
  go: (view: string) => void;
  goToRequest: (key: string) => void;
  answerLeaving: (leaves: boolean) => void;
}) {
  const isNarrow = useSyncExternalStore(onNarrow, () => narrow.matches);
  const href = (view: string) => `/${view === 'now' ? '' : view}`;
  // Nothing is known of the requests while the daemon is away, and nothing is told where a capture
  // sees it.
  const waiting = s.captured || s.connected === false ? 0 : s.waiting;
  useLayoutEffect(() => {
    document.title = waiting ? `(${waiting}) Pegboard` : 'Pegboard';
  }, [waiting]);
  // Links, not buttons: a click with a modifier opens the view in a new tab as a link does.
  const navigate = (path: string) => {
    const v = s.views.find(([view]) => href(view) === path);
    if (v) go(v[0]);
  };
  return (
    <UIProvider navigate={navigate} toastRegion={false}>
      <AppHeader
        brand="Pegboard"
        className="pilot-head"
        end={waiting > 0 && !['now', 'confirmations'].includes(s.view) && <Waits s={s} goToRequest={goToRequest} />}
      >
        {isNarrow && (
          <NavBar aria-label="Pegboard">
            {s.views.map(([view, w]) => (
              <NavBarItem key={view} href={href(view)} data-view={view} isCurrent={view === s.view}>
                {view === 'confirmations' && waiting ? `${w} (${waiting})` : w}
              </NavBarItem>
            ))}
          </NavBar>
        )}
      </AppHeader>
      <ConfirmDialog
        isOpen={s.leaving}
        onOpenChange={(isOpen) => !isOpen && answerLeaving(false)}
        tone="danger"
        title="저장하지 않고 나갈까요?"
        description={
          <>
            수정한 설정이 저장되지 않았습니다. 나가면 사라집니다.
            {/* A request goes on waiting behind the question, a minute at most. */}
            {waiting > 0 && (
              <span className="pilot-line">
                <WaitingLeft s={s} word="대기 중인 요청" />
              </span>
            )}
          </>
        }
        confirmLabel="나가기"
        cancelLabel="계속 수정"
        onConfirm={() => answerLeaving(true)}
      />
      <WaitingSaid waiting={waiting} />
      {s.connected === false && (
        <Banner id="banner" color="warn" live="assertive">
          데몬이 꺼져 있습니다. 잠시 후에도 연결되지 않으면 Pegboard를 종료했다가 다시 여세요.
        </Banner>
      )}
      {s.captured && (
        <Banner id="captured" color="warn" live="assertive">
          화면 공유 중입니다. 이 탭을 공유하거나 캡처하는 동안에는 내용을 표시하지 않습니다.
        </Banner>
      )}
      {!isNarrow &&
        createPortal(
          <Sidebar className="pilot-side">
            <SidebarNav aria-label="Pegboard">
              {s.views.map(([view, w]) => (
                <SidebarItem
                  key={view}
                  href={href(view)}
                  data-view={view}
                  isActive={view === s.view}
                  end={
                    view === 'confirmations' &&
                    waiting > 0 && <Badge count={waiting} color="danger" variant="solid" label={`${waiting}개 대기 중`} />
                  }
                >
                  {w}
                </SidebarItem>
              ))}
            </SidebarNav>
          </Sidebar>,
          at('side'),
        )}
      {createPortal(
        // It takes its place above the view (never over it), so what it moves locks again.
        <div role="status" className="pilot-notice">
          {/* (What a late answer says may be a remote machine's text.) */}
          {s.notice && !s.captured && (
            <Alert id="notice" color={s.notice.isError ? 'danger' : 'info'} data-error={s.notice.isError ? 'true' : 'false'}>
              {s.notice.text}
            </Alert>
          )}
        </div>,
        at('said'),
      )}
    </UIProvider>
  );
}
