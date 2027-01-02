// The page around the views: the name and the daemon's state, the views' links, the two banners
// and the line that says what came of a click. app.js holds what they say (kit.shell's caller).
import {AppHeader, Alert, Banner, NavBar, NavBarItem, Sidebar, SidebarItem, SidebarNav, UIProvider} from '@develma/ui';
import {useState, useSyncExternalStore} from 'react';
import {createPortal} from 'react-dom';

export type ShellState = {
  views: [view: string, word: string][];
  view: string;
  connected: boolean | null;
  captured: boolean;
  version: string;
  /** Confirmations that wait. */
  waiting: number;
  notice: {text: string; isError: boolean} | null;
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

export function Shell({s, go}: {s: ShellState; go: (view: string) => void}) {
  const isNarrow = useSyncExternalStore(onNarrow, () => narrow.matches);
  const href = (view: string) => `/${view === 'now' ? '' : view}`;
  const word = (view: string, w: string) => (view === 'confirmations' && s.waiting && !s.captured ? `${w} (${s.waiting})` : w);
  // Links, not buttons: a click with a modifier opens the view in a new tab as a link does.
  const navigate = (path: string) => {
    const v = s.views.find(([view]) => href(view) === path);
    if (v) go(v[0]);
  };
  return (
    <UIProvider navigate={navigate} toastRegion={false}>
      <AppHeader brand="Pegboard">
        {isNarrow && (
          <NavBar aria-label="Pegboard">
            {s.views.map(([view, w]) => (
              <NavBarItem key={view} href={href(view)} data-view={view} isCurrent={view === s.view}>
                {word(view, w)}
              </NavBarItem>
            ))}
          </NavBar>
        )}
      </AppHeader>
      <WaitingSaid waiting={s.captured || s.connected === false ? 0 : s.waiting} />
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
                <SidebarItem key={view} href={href(view)} data-view={view} isActive={view === s.view}>
                  {word(view, w)}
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
