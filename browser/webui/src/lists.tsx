// The views that show lists: the open sessions of "지금", what was decided before, and the
// recordings. Each text of an agent or a remote machine goes through the page's own escaping.
import {
  Alert,
  Badge,
  Button,
  Card,
  CardBody,
  Cell,
  Column,
  EmptyState,
  Field,
  Heading,
  List,
  ListItem,
  NativeSelect,
  Row,
  SearchInput,
  Segment,
  SegmentedControl,
  Spinner,
  SystemIcon,
  Table,
  TableBody,
  TableHeader,
  Text,
} from '@develma/ui';
import {type ReactNode, useEffect, useLayoutEffect, useRef, useState} from 'react';
import {Ago} from './ago.tsx';
import type {Decision, Kit, RecordingLine, RemoteGroup, Session} from './kit.ts';
import {showSession} from './confirms.tsx';
import {Connect, type ConnectInfo} from './connect.tsx';
import {SETTLE_MS, SteadyButton, SteadyPart, cornersOf, lockPart, useSteady} from './steady.tsx';

/** A key for each of `list`: its ID, told apart when a remote machine sent one twice. */
export function keyed<T>(list: T[], id: (item: T) => unknown): [key: string, item: T][] {
  const seen = new Map<string, number>();
  return list.map((item) => {
    const k = String(id(item));
    const n = seen.get(k) || 0;
    seen.set(k, n + 1);
    return [n ? `${k} ${n}` : k, item];
  });
}

/** A view's title. The focus goes to the first one after a link (app.js focusView). */
export function ViewTitle({children}: {children: ReactNode}) {
  return (
    <Heading level={2} size="sm" className="pilot-title">
      {children}
    </Heading>
  );
}

/** What goes back to the view above. */
export function Back({to, onClick}: {to: string; onClick: () => void}) {
  return (
    <Button color="neutral" onClick={onClick}>
      <SystemIcon name="chevronLeft" />
      {to}
    </Button>
  );
}

export function Loading() {
  return (
    <div className="pilot-loading">
      <Spinner size="sm" />
      <Text color="muted">불러오는 중…</Text>
    </div>
  );
}

/** A view that could not be read. */
export function Failed({text, again}: {text: string; again?: () => void}) {
  return (
    <Alert
      color="danger"
      className="error"
      action={
        again && (
          <Button size="sm" color="neutral" onClick={again}>
            다시 시도
          </Button>
        )
      }
    >
      {text}
    </Alert>
  );
}

/** What the daemon says of a session's last command, when it says it (kit.ts `last`). */
function lastOf(s: Session): {command: string; url?: string; ts?: string} | null {
  const last = s.last as {command?: unknown; url?: unknown; ts?: unknown} | null | undefined;
  if (!last || typeof last !== 'object' || typeof last.command !== 'string') return null;
  const text = (x: unknown) => (typeof x === 'string' && x ? x : undefined);
  return {command: last.command, url: text(last.url), ts: text(last.ts)};
}

// Words of an agent between « »: the marks are the page's own, so that nothing in the words can
// close them and go on as the page.
const marked = (kit: Kit, text: string, max: number) => kit.plain(text, max).replace(/[«»]/g, (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`);

// What the agent does now. As many lines whatever it is (pilot.css cuts them; the whole is the
// tooltip): an agent at work would otherwise move the cards below, and lock their buttons, every
// second. The address is the browser's own writing (no spaces, no other script), so it ends the line.
function Doing({kit, last}: {kit: Kit; last: NonNullable<ReturnType<typeof lastOf>>}) {
  const command = marked(kit, last.command, 210);
  const url = last.url && kit.plain(last.url, 310);
  return (
    <Text as="p" className="doing">
      <span className="doing-what" title={command}>
        <span className="doing-mark">명령: «</span>
        <span className="said">{command}</span>
        <span className="doing-mark">»</span>
      </span>
      {url && (
        <span className="doing-page" title={url}>
          <span className="doing-dot"> · </span>
          <span className="doing-mark">페이지: </span>
          <span className="said">{url}</span>
        </span>
      )}
    </Text>
  );
}

// The first of two presses, until the second one: forgotten after a while, and as soon as the card
// or a button of it is somewhere else (what comes under the pointer then is not what was pressed).
function useTwice(kit: Kit, part: React.RefObject<HTMLElement | null>, ready: boolean) {
  const [armed, setArmed] = useState<{at: number; card: string; focused: boolean} | null>(null);
  // Where everything is once the press has changed the button's words.
  const where = useRef('');
  useLayoutEffect(() => {
    if (!armed) return;
    where.current = cornersOf(part.current!);
    const t = setInterval(() => {
      const now = part.current ? cornersOf(part.current) : '';
      if (now !== where.current || !now.startsWith(armed.card) || performance.now() - armed.at >= kit.ARMED_MS) setArmed(null);
    }, 100);
    return () => clearInterval(t);
  }, [armed, kit, part]);
  // A button that is locked loses the focus: it has it again for the second press.
  const focused = !!armed?.focused;
  useEffect(() => {
    if (!focused || !ready || document.activeElement !== document.body) return;
    part.current?.querySelector<HTMLElement>('[data-armed="true"]')?.focus({preventScroll: true});
  }, [focused, ready, part]);
  return {
    armed: !!armed,
    /** Whether this press is the second. */
    takes(): boolean {
      const now = cornersOf(part.current!);
      if (armed && now === where.current) {
        if (performance.now() - armed.at < SETTLE_MS) return false;
        setArmed(null);
        return true;
      }
      setArmed({at: performance.now(), card: now.split('|')[0]!, focused: part.current!.contains(document.activeElement)});
      // (Its buttons move with the new words, but that is noticed a little later.)
      lockPart(part.current!);
      return false;
    },
  };
}

// A session: the daemon's ID first, the name an agent gave on a dim line of its own (it may pose
// as a header otherwise). Its closing holds still as an answer does and takes two presses: a request
// that comes moves the cards down, and what a session had received is gone with it. (No dialog: one
// would stand over a request that waits.)
function SessionCard({
  kit,
  s,
  where,
  label,
  relay,
  close,
  children,
}: {
  kit: Kit;
  s: Session;
  where: string;
  label: string;
  relay?: string;
  close?: () => Promise<void>;
  children: ReactNode;
}) {
  const {ref, ready, steady} = useSteady(kit);
  const {armed, takes} = useTwice(kit, ref, ready);
  // Beside the words, which get another line as the button gets wider: it stays as high as it was
  // pressed.
  const actions = useRef<HTMLDivElement>(null);
  const [held, setHeld] = useState<number | null>(null);
  const press = () => {
    const a = actions.current!;
    const what = a.previousElementSibling as HTMLElement;
    setHeld(a.offsetLeft > what.offsetLeft ? a.offsetTop - what.offsetTop : null);
    return takes();
  };
  const last = lastOf(s);
  return (
    <article
      ref={ref}
      className="session"
      data-session={kit.plain(s.id, 64)}
      data-remote={relay}
      data-ready={ready ? 'true' : 'false'}
      aria-label={label}
    >
      <Card>
        <CardBody>
          <div className="session-body">
            <div className="session-what">
              <Heading level={3} size="title" className="card-head">
                <span className="id">{kit.plain(s.id, 64)}</span>
                <span className="meta">
                  {` · ${where} · 탭 ${Array.isArray(s.targets) ? s.targets.length : 0} · 마지막 명령 `}
                  <Ago kit={kit} ts={last?.ts ?? s.lastActivityAt} />
                </span>
              </Heading>
              <Text as="p" color="muted" className="name">
                {`에이전트가 붙인 이름: «${kit.nameText(s.name)}»`}
              </Text>
              {last && <Doing kit={kit} last={last} />}
              <Text as="p" className="policy">
                {kit.policyLine(s)}
              </Text>
            </div>
            <SteadyPart value={steady}>
              <div
                ref={actions}
                className="pilot-actions"
                style={armed && held !== null ? {alignSelf: 'start', marginTop: `${held}px`} : undefined}
              >
                {children}
                {close && (
                  <SteadyButton
                    danger
                    armed={armed}
                    onPress={() => press() && void close().finally(() => kit.leavePart(ref.current))}
                  >
                    {armed ? '한 번 더 눌러 닫기' : '세션 닫기'}
                  </SteadyButton>
                )}
              </div>
            </SteadyPart>
            {/* Below the buttons: the one to press again stays under the pointer. */}
            {armed && (
              <Text as="p" color="danger" weight="semibold" className="warn">
                이 세션의 탭을 모두 닫고, 받은 파일이 있으면 삭제합니다. 되돌릴 수 없습니다. 녹화는 남습니다.
              </Text>
            )}
          </div>
        </CardBody>
      </Card>
    </article>
  );
}

/** `first`: nothing was ever recorded here, so no agent is connected yet; `connect`: how one is. */
export function Sessions({kit, sessions, first, connect}: {kit: Kit; sessions: Session[]; first: boolean; connect?: ConnectInfo}) {
  if (first && !sessions.length) {
    return (
      <>
        <ViewTitle>에이전트를 연결하세요</ViewTitle>
        <Connect kit={kit} info={connect} />
        <Text as="p" color="muted">
          에이전트가 세션을 만들면 이 화면에 표시됩니다.
        </Text>
      </>
    );
  }
  return (
    <>
      <ViewTitle>{sessions.length ? `열린 세션 ${sessions.length}` : '열린 세션'}</ViewTitle>
      {!sessions.length && (
        <Card>
          <EmptyState
            size="sm"
            title="열린 세션이 없습니다"
            action={
              <Button color="neutral" size="sm" onClick={kit.goToConnect}>
                에이전트 연결 방법
              </Button>
            }
          >
            에이전트가 세션을 만들면 표시됩니다.
          </EmptyState>
        </Card>
      )}
      {keyed(sessions, (s) => s.id).map(([key, s]) => (
        <SessionCard
          key={key}
          kit={kit}
          s={s}
          where={kit.plain(s.profile, 40)}
          label={`세션 ${s.id}, 에이전트가 붙인 이름 ${kit.nameText(s.name)}`}
          close={() =>
            kit
              .request('sessions.close', {sessionId: s.id})
              .then(() => kit.say(''))
              .catch((e) => kit.say(kit.errorText(e), true))
          }
        >
          <Button color="neutral" onClick={() => void showSession(kit, String(s.id))}>
            에이전트 창 보기
          </Button>
          <Button color="neutral" onClick={() => kit.go('recordings', s.recordingId, undefined, undefined, 'end')}>
            녹화 보기
          </Button>
        </SessionCard>
      ))}
    </>
  );
}

/** One remote session's card (also in its own view). */
export function RemoteSession({kit, b, s, here}: {kit: Kit; b: RemoteGroup['b']; s: Session; here?: boolean}) {
  const relay = String(b.browser);
  const levels = b.levels || [];
  const recording = String(s.recordingId || '');
  return (
    <SessionCard
      kit={kit}
      s={s}
      relay={relay}
      where={`원격 ${kit.plain(b.name, 61)} · 프로필 ${kit.plain(s.profile, 60)}`}
      label={`원격 ${kit.plain(b.name, 61)}의 세션 ${kit.plain(s.id, 64)}, 에이전트가 붙인 이름 ${kit.nameText(s.name)}`}
    >
      {kit.RECORDING_ID.test(recording) && levels.includes('recording.read') && (
        <Button color="neutral" onClick={() => kit.go('recordings', recording, relay)}>
          녹화 보기
        </Button>
      )}
      {!here && kit.SESSION_ID.test(String(s.id)) && (
        <Button color="neutral" onClick={() => kit.go('remote', null, relay, String(s.id))}>
          {levels.includes('screen.view') ? '화면 보기' : '상세 보기'}
        </Button>
      )}
    </SessionCard>
  );
}

/** "원격": one group for each relay whose sessions this machine may see. */
export function RemoteGroups({kit, groups, error}: {kit: Kit; groups: RemoteGroup[]; error?: string}) {
  if (error) {
    return (
      <Alert color="danger" className="error">
        {error}
      </Alert>
    );
  }
  return keyed(groups, (g) => g.b.browser).map(([key, {b, got}]) => (
    <section key={key} className="remote-group" data-remote={String(b.browser)}>
      <ViewTitle>{`원격 · ${kit.plain(b.name, 61)}${got.sessions?.length ? ` ${got.sessions.length}` : ''}`}</ViewTitle>
      <Text as="p" color="muted">
        {kit.presenceLine(b)}
      </Text>
      {got.error ? (
        <Alert color="danger" className="error">
          {`불러오지 못했습니다. ${kit.errorWithMessage(got.error)}`}
        </Alert>
      ) : (
        keyed(got.sessions!, (s) => s.id).map(([key, s]) => <RemoteSession key={key} kit={kit} b={b} s={s} />)
      )}
      {got.sessions && !got.sessions.length && (
        <Text as="p" color="muted">
          이 기기에서 연 원격 세션이 없습니다
        </Text>
      )}
    </section>
  ));
}

/** What was decided before: `error` when it could not be read; neither while it is read. */
export function History({kit, decisions, error}: {kit: Kit; decisions?: Decision[]; error?: string}) {
  return (
    <>
      <ViewTitle>지난 요청</ViewTitle>
      {error ? (
        <Failed text={error} again={() => void kit.again()} />
      ) : !decisions ? (
        <Loading />
      ) : !decisions.length ? (
        <Card className="history">
          <EmptyState size="sm" title="지난 요청이 없습니다" />
        </Card>
      ) : (
        <Table aria-label="지난 요청" narrow="stack" className="history">
          <TableHeader>
            <Column isRowHeader>시간</Column>
            <Column>세션</Column>
            <Column>명령</Column>
            <Column>결과</Column>
            <Column>답한 곳</Column>
            <Column>녹화</Column>
          </TableHeader>
          <TableBody>
            {decisions.map((d, i) => (
              <Row key={i} id={i}>
                <Cell nowrap>{kit.clock(d.ts)}</Cell>
                <Cell>{`${kit.plain(d.sessionId, 64)} «${kit.nameText(d.sessionName, 30)}»`}</Cell>
                <Cell>{kit.plain(d.command, 30)}</Cell>
                <Cell>{kit.word(kit.OUTCOME_WORD, d.outcome, 30)}</Cell>
                <Cell>{d.by ? kit.word(kit.BY_WORD, d.by, 20) : '-'}</Cell>
                <Cell label="">
                  <Button size="sm" color="neutral" onClick={() => kit.go('recordings', d.recordingId)}>
                    녹화 보기
                  </Button>
                </Cell>
              </Row>
            ))}
          </TableBody>
        </Table>
      )}
    </>
  );
}

const FILTERS = [
  ['all', '전체'],
  ['failed', '실패'],
  ['kept', '보관'],
];

export type RecordingsData = {
  browsers: [id: string, name: string][];
  browser: string;
  filter: string;
  text: string;
  recordings: RecordingLine[];
  /** How many there are, when not all of them are here; more come with `pick({more: true})`. */
  total?: number;
  totalBytes?: number;
  keptBytes?: number;
  /** Why the list could not be read. */
  error?: string;
};

export function Recordings({
  kit,
  data,
  pick,
}: {
  kit: Kit;
  data: RecordingsData;
  pick: (change: {browser?: string; filter?: string; text?: string; more?: boolean}) => void;
}) {
  const {browsers, recordings, error} = data;
  // What was picked shows at once; its list comes with the next `data`.
  const [picked, setPicked] = useState<{of: RecordingsData; browser?: string; filter?: string; more?: boolean}>({of: data});
  const next: {browser?: string; filter?: string; more?: boolean} = picked.of === data ? picked : {};
  const reading = !!(next.browser || next.filter);
  const browser = next.browser ?? data.browser;
  const filter = next.filter ?? data.filter;
  const choose = (change: {browser?: string; filter?: string; more?: boolean}) => {
    setPicked({...next, of: data, ...change});
    pick(change);
  };
  const [text, setText] = useState(data.text);
  const field = useRef<HTMLInputElement>(null);
  const search = (t: string) => {
    setText(t);
    pick({text: t});
  };
  const q = text.trim().toLowerCase();
  const shown = recordings.filter(
    (r) => !q || `${r.sessionName} ${r.sessionId} ${r.recordingId}`.toLowerCase().includes(q),
  );
  const where = browser === 'local' ? '' : ` · ${browsers.find(([b]) => b === browser)?.[1]}에 저장됨`;
  return (
    <>
      <ViewTitle>녹화</ViewTitle>
      <div className="pilot-tools">
        {browsers.length > 1 && (
          <Field label="브라우저">
            <NativeSelect data-at-once="true" value={browser} onChange={(e) => choose({browser: e.target.value})}>
              {browsers.map(([b, name]) => (
                <option key={b} value={b}>
                  {name}
                </option>
              ))}
            </NativeSelect>
          </Field>
        )}
        <SegmentedControl aria-label="필터" value={filter} onChange={(f) => choose({filter: String(f)})}>
          {FILTERS.map(([f, w]) => (
            <Segment key={f} value={f!}>
              {w}
            </Segment>
          ))}
        </SegmentedControl>
        <SearchInput
          ref={field}
          className="pilot-search"
          aria-label="세션 이름 또는 ID 검색"
          placeholder="세션 이름 또는 ID 검색"
          defaultValue={data.text}
          onInput={(e) => search(e.currentTarget.value)}
          onClear={() => {
            field.current!.value = '';
            search('');
          }}
        />
      </div>
      {reading ? (
        <Loading />
      ) : error ? (
        <Failed text={error} again={() => void kit.again()} />
      ) : (
        <Card>
          <List
            divider
            wrap
            className="recordings"
            emptyState={
              // A search reads the rest of the list (app.js): it is not over while some is missing.
              q && data.total ? (
                <div className="pilot-block">
                  <Loading />
                </div>
              ) : (
                <EmptyState size="sm" title="녹화가 없습니다">
                  {q || filter !== 'all' ? '검색어나 필터를 변경하세요.' : undefined}
                </EmptyState>
              )
            }
          >
            {shown.length
              ? keyed(shown, (r) => r.recordingId).map(([key, r]) => {
                  const id = String(r.recordingId);
                  return (
                    <ListItem
                      key={key}
                      data-recording={id}
                      data-browser={browser}
                      title={
                        <>
                          <span className="id">{kit.plain(r.sessionId, 64)}</span>
                          {` · ${kit.clock(r.startedAt)}`}
                        </>
                      }
                      onClick={() => {
                        if (kit.RECORDING_ID.test(id)) kit.go('recordings', id, browser);
                      }}
                      action={
                        <span className="pilot-badges">
                          {r.running && <Badge color="info">진행 중</Badge>}
                          {r.keep && <Badge color="primary">보관</Badge>}
                        </span>
                      }
                    >
                      {/* What the daemon counted, then the name an agent gave, on a line of its own: it
                          may pose as the counts otherwise. */}
                      <span className="pilot-line">
                        {[
                          `명령 ${kit.plain(r.commands, 12)}`,
                          !!r.failed && `실패 ${kit.plain(r.failed, 12)}`,
                          !!r.denied && `거부 ${kit.plain(r.denied, 12)}`,
                          !!r.human && `사람 개입 ${kit.plain(r.human, 12)}`,
                          r.screen !== 'recorded' && kit.word(kit.SCREEN_WORD, r.screen, 20),
                          kit.bytes(r.totalBytes),
                        ]
                          .filter(Boolean)
                          .join(' · ')}
                      </span>
                      <span className="pilot-line name">{`에이전트가 붙인 이름: «${kit.nameText(r.sessionName, 40)}»`}</span>
                    </ListItem>
                  );
                })
              : null}
          </List>
        </Card>
      )}
      {!reading && !error && !q && data.total && (
        <div className="pilot-loading">
          <Button color="neutral" loading={!!next.more} onClick={() => choose({more: true})}>
            더 보기
          </Button>
          <Text color="muted">{`전체 ${data.total}개 중 ${recordings.length}개`}</Text>
        </div>
      )}
      {!reading && !error && (
        <Text as="p" color="muted">
          {`저장 공간 ${kit.bytes(data.totalBytes)}${data.keptBytes ? ` (보관 ${kit.bytes(data.keptBytes)})` : ''}${where}`}
        </Text>
      )}
    </>
  );
}
