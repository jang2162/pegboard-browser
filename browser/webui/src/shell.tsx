// The page around the views: the name and the daemon's state, the views' links, the two banners
// and the line that says what came of a click. app.js holds what they say (kit.shell's caller).
import {AppHeader, Alert, Banner, NavBar, NavBarItem, Sidebar, SidebarItem, SidebarNav, Text, UIProvider} from '@develma/ui';
import {useSyncExternalStore} from 'react';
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

export function Shell({s, go}: {s: ShellState; go: (view: string) => void}) {
  const isNarrow = useSyncExternalStore(onNarrow, () => narrow.matches);
  const href = (view: string) => `/${view === 'now' ? '' : view}`;
  const word = (view: string, w: string) => (view === 'confirmations' && s.waiting && !s.captured ? `${w} (${s.waiting})` : w);
  const status = s.connected === null ? '' : s.connected ? `데몬 연결됨${s.version ? ` · ${s.version}` : ''}` : '데몬 연결 없음';
  // Links, not buttons: a click with a modifier opens the view in a new tab as a link does.
  const navigate = (path: string) => {
    const v = s.views.find(([view]) => href(view) === path);
    if (v) go(v[0]);
  };
  return (
    <UIProvider navigate={navigate} toastRegion={false}>
      <AppHeader
        brand="Pegboard"
        end={
          <Text id="status" color="muted" aria-live="polite">
            {status}
          </Text>
        }
      >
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
      {s.connected === false && (
        <Banner id="banner" color="warn" live="assertive">
          데몬이 꺼져 있습니다. 브라우저가 다시 띄우는 중이거나 멈췄습니다.
        </Banner>
      )}
      {s.captured && (
        <Banner id="captured" color="warn" live="assertive">
          화면 공유 중: 이 탭이 캡처되거나 공유되는 동안 Pegboard 화면은 내용을 보이지 않습니다.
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
