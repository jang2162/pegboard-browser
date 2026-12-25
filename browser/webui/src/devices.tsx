// The devices view: who is in the account as this machine's verified log says, what the server
// says of each relay, and the changes this machine may ask for (devices.js has the rules).
// A row that is not being edited starts anew each time the view is read: its buttons hold
// still for a second again.
import {
  Alert,
  Badge,
  Button,
  Card,
  CardBody,
  DescriptionItem,
  DescriptionList,
  EmptyState,
  Field,
  List,
  ListItem,
  NativeSelect,
  Text,
  TextInput,
} from '@develma/ui';
import {type ReactNode, useContext, useEffect, useLayoutEffect, useRef, useState} from 'react';
import type {Account, Kit, Member} from './kit.ts';
import {ViewTitle, keyed} from './lists.tsx';
import {EditedContext, Part, Title} from './part.tsx';
import {SteadyButton, SteadyPart, useSteady} from './steady.tsx';

const inList = (line: ReactNode) => <ListItem title={line} />;

// The row's <li>: its buttons hold still together, and an edit in it is kept (`editing`).
// ListItem gives its <li> no attributes, so they are set here.
function useRow(kit: Kit, data: Record<string, string>, editing: boolean) {
  const {ref, ready, steady} = useSteady(kit);
  const edited = useContext(EditedContext);
  // The change was made: what is read next replaces the row, whatever is drawn before.
  const made = useRef(false);
  useLayoutEffect(() => {
    const holds = editing && !made.current;
    edited.current = holds;
    const set = ref.current!.dataset;
    Object.assign(set, data, {ready: String(ready)});
    if (holds) set.dirty = 'true';
    else delete set.dirty;
  });
  return {
    steady,
    rootRef: ref as React.RefObject<HTMLLIElement | null>,
    touch: () => {
      made.current = false;
    },
    done: () => {
      made.current = true;
      edited.current = false;
      delete ref.current?.dataset.dirty;
      void kit.render();
    },
  };
}

function MemberRow({kit, m, account}: {kit: Kit; m: Member; account: Account}) {
  const {plain} = kit;
  const [naming, setNaming] = useState(false);
  const [armed, setArmed] = useState(false);
  const armedAt = useRef(0);
  const field = useRef<HTMLInputElement>(null);
  const {steady, rootRef, done, touch} = useRow(kit, {member: plain(m.id, 18)}, naming);

  // Unanswered, 폐기 goes back.
  useEffect(() => {
    if (!armed) return;
    const t = setTimeout(() => setArmed(false), kit.ARMED_MS);
    return () => clearTimeout(t);
  }, [armed, kit]);
  // The focus goes with the form, and back to the row (its buttons are locked at first).
  const named = useRef(false);
  useEffect(() => {
    if (naming) field.current?.focus();
    else if (named.current) {
      rootRef.current!.tabIndex = -1;
      rootRef.current!.focus();
    }
    named.current = naming;
  }, [naming, rootRef]);

  const me = m.id === account.me;
  const by = account.members.find((x) => x.id === m.addedBy);
  const added = m.addedBy
    ? `${by ? plain(by.name, 64) : plain(m.addedBy, 18)}`
    : '';
  const kind = m.kind === 'relay' ? '릴레이' : m.kind === 'device' ? '기기' : plain(m.kind, 10);
  const mayChange = m.alive && account.manages.length > 0 && kit.MEMBER_ID.test(String(m.id));

  // The name as the log has it. The daemon escaped what cannot be shown (\u{…}, a doubled
  // backslash) and cut a long one (…): such a name is not the log's, and saving it would rename
  // the member to its escapes; the field is then empty and shows it greyed.
  const shown = String(m.name ?? '');
  const asLogged = !shown.includes('\\') && !shown.endsWith('…') && plain(shown, 64) === shown;

  const rename = () => {
    const name = field.current!.value.trim();
    if (!name || [...name].length > 64) {
      kit.say('이름을 1~64자로 입력하세요', true);
      return;
    }
    kit.change('account.rename', {member: m.id, name}, done);
  };
  // Two presses: the first says what it does, the second (not part of a double click) removes.
  const remove = () => {
    const now = performance.now();
    if (!armed) {
      armedAt.current = now;
      setArmed(true);
    } else if (now - armedAt.current >= 600) {
      setArmed(false);
      kit.change('account.remove', {member: m.id}, done);
    }
  };

  return (
    <SteadyPart value={steady}>
      <ListItem
        rootRef={rootRef}
        title={
          <span className="pilot-held">
            <span className="name">{plain(m.name, 64) + (me ? ' (이 기기)' : '')}</span>
            {!m.alive && <Badge color="danger">폐기됨</Badge>}
          </span>
        }
        action={
          mayChange && !naming ? (
            <>
              <SteadyButton size="sm" change="rename-open" onPress={() => setNaming(true)}>
                이름 바꾸기
              </SteadyButton>
              {/* This machine leaves with `pegboard logout` in a terminal. */}
              {!me && (
                <SteadyButton size="sm" danger change="remove" armed={armed} onPress={remove}>
                  {armed ? '한 번 더 눌러 폐기' : '폐기'}
                </SteadyButton>
              )}
            </>
          ) : undefined
        }
        footer={
          naming ? (
            <div className="pilot-row-actions">
              <Field label={`${plain(m.name, 64)}의 새 이름`}>
                <TextInput
                  ref={field}
                  onChange={touch}
                  maxLength={64}
                  defaultValue={asLogged ? shown : ''}
                  placeholder={asLogged ? undefined : `새 이름 (현재: ${plain(shown, 64)})`}
                />
              </Field>
              <SteadyButton primary change="rename" onPress={rename}>
                이름 저장
              </SteadyButton>
              <Button color="neutral" onClick={() => setNaming(false)}>
                취소
              </Button>
            </div>
          ) : armed ? (
            <Text as="p" color="danger" weight="semibold" className="warn">
              {`폐기하면 ${plain(m.name, 64)} ${kind}가 계정에서 제거되고 계정 키가 교체됩니다. ` +
                '되돌릴 수 없습니다. 다시 사용하려면 새로 짝짓기하세요.'}
            </Text>
          ) : undefined
        }
      >
        {`${kind} · `}
        <span className="id">{plain(m.id, 18)}</span>
        {/* The member's own word last: it cannot pose as what the log says. */}
        {` · ${added ? `추가한 기기: ${added}` : '계정을 만든 기기'} · ${plain(m.os, 20)}`}
      </ListItem>
    </SteadyPart>
  );
}

// The levels of one device on one relay. Taking one: with manage on the relay, or one's own.
function GrantRow({kit, relay, device, held, account}: {
  kit: Kit;
  relay: Member;
  device: Member;
  held: string[];
  account: Account;
}) {
  const {plain, LEVEL_WORD} = kit;
  const manages = account.manages.includes(relay.id);
  const mine = device.id === account.me;
  const missing = manages ? kit.GIVABLE.filter((l) => !held.includes(l)) : [];
  const [picked, setPicked] = useState<string | null>(null);
  const select = useRef<HTMLSelectElement>(null);
  const {steady, rootRef, done, touch} = useRow(kit, {relay: relay.id, device: device.id}, picked !== null);
  const danger = kit.LEVEL_DANGER[picked ?? missing[0] ?? ''];
  const params = (level: string) => ({relay: relay.id, device: device.id, levels: [level]});
  const wordOf = (l: string) => kit.word(LEVEL_WORD, l, 30);
  return (
    <SteadyPart value={steady}>
      <ListItem
        rootRef={rootRef}
        title={plain(device.name, 64) + (mine ? ' (이 기기)' : '')}
        footer={
          <div className="pilot-stack">
            <div className="pilot-row-actions held">
              {held.map((l) => (
                <span key={l} className="pilot-held" data-level={l}>
                  <Badge>{wordOf(l)}</Badge>
                  {(manages || mine) && (
                    <SteadyButton
                      size="sm"
                      danger
                      change="ungrant"
                      label={`${plain(device.name, 64)}의 ${plain(relay.name, 64)} ${wordOf(l)} 권한 제거`}
                      onPress={() => kit.change('account.ungrant', params(l), done)}
                    >
                      제거
                    </SteadyButton>
                  )}
                </span>
              ))}
              {!held.length && <Text color="muted">권한 없음</Text>}
            </div>
            {missing.length > 0 && (
              <>
                <div className="pilot-row-actions">
                  <NativeSelect
                    ref={select}
                    aria-label={`${plain(device.name, 64)}에 추가할 ${plain(relay.name, 64)} 권한`}
                    onChange={(e) => {
                      touch();
                      setPicked(e.target.value);
                    }}
                  >
                    {missing.map((l) => (
                      <option key={l} value={l}>
                        {wordOf(l)}
                      </option>
                    ))}
                  </NativeSelect>
                  {/* What the field shows is what is given. */}
                  <SteadyButton
                    danger={!!danger}
                    change="grant"
                    onPress={() => kit.change('account.grant', params(select.current!.value), done)}
                  >
                    권한 추가
                  </SteadyButton>
                </div>
                <Text as="p" color="danger" weight="semibold" className="warn" hidden={!danger}>
                  {danger || ''}
                </Text>
              </>
            )}
          </div>
        }
      />
    </SteadyPart>
  );
}

function Presence({kit, account}: {kit: Kit; account: Account}) {
  const {presence} = account;
  return (
    <section className="presence pilot-stack">
      <Title level={3}>릴레이 연결 상태</Title>
      {Array.isArray(presence) ? (
        <>
          <DescriptionList>
            {account.relays.map((r) => {
              const p = presence.find((x) => x.relay === r.id);
              return (
                <DescriptionItem key={r.id} term={<span className="pilot-term">{kit.plain(r.name, 64)}</span>}>
                  {p
                    ? `${p.online ? '연결됨' : '연결 끊김'} · 마지막 ${kit.clock(p.lastSeen)} · 버전 ${kit.plain(p.version, 40)}`
                    : '정보 없음'}
                </DescriptionItem>
              );
            })}
          </DescriptionList>
          <Text as="p" color="muted">
            서버가 알려 준 상태입니다. 위의 기기와 권한은 이 기기가 검증한 값입니다.
          </Text>
        </>
      ) : (
        <Text as="p" color="muted">
          서버에서 상태를 불러오지 못했습니다.
        </Text>
      )}
    </section>
  );
}

// The relay's audit, each event as one line of text.
function Audit({kit, relay}: {kit: Kit; relay: Member}) {
  const [lines, setLines] = useState<string[] | null>(null);
  const show = () => {
    kit
      .request('account.audit', {browser: relay.id, limit: 100})
      .then((r) => {
        const events = (r as {events?: unknown[]} | null)?.events;
        setLines((Array.isArray(events) ? events : []).map(kit.auditLine));
      })
      .catch((e) => kit.say(`감사 기록을 불러오지 못했습니다. ${kit.errorWithMessage(e)}`, true));
  };
  return (
    <div className="audit pilot-stack" data-relay={relay.id}>
      <div className="pilot-row-actions">
        <Button color="neutral" data-audit={relay.id} onClick={show} title={kit.plain(relay.name, 64)}>
          <span className="pilot-cut">{`감사 기록 보기: ${kit.plain(relay.name, 64)}`}</span>
        </Button>
        <Text color="muted" className="id pilot-beside">
          {kit.plain(relay.id, 18)}
        </Text>
      </div>
      {lines && !lines.length && <Text color="muted">감사 기록이 없습니다</Text>}
      {!!lines?.length && (
        <Card>
          <CardBody>
            <ol className="audit-lines pilot-mono">
              {lines.map((line, i) => (
                <li key={i}>
                  <Text>{line}</Text>
                </li>
              ))}
            </ol>
          </CardBody>
        </Card>
      )}
    </div>
  );
}

export function Devices({kit, account, nth}: {kit: Kit; account: Account | null; nth: number}) {
  if (!account) {
    return (
      <>
        <ViewTitle>기기</ViewTitle>
        <Card>
          <EmptyState title="이 기기는 Pegboard 계정에 연결되어 있지 않습니다">
            터미널에서 pegboard login을 실행한 뒤 Pegboard를 다시 시작하세요.
          </EmptyState>
        </Card>
      </>
    );
  }
  const {me, manages, members, relays, devices} = account;
  const audits = relays.filter((r) => manages.includes(r.id));
  return (
    <div className="pilot-settings">
      <section className="pilot-part">
        <ViewTitle>기기</ViewTitle>
        <Card>
          <List divider wrap className="members" aria-label="기기와 릴레이">
            {keyed(members, (m) => m.id).map(([key, m]) => (
              <Part key={key} read={[m, me, manages]} nth={nth} wrap={inList}>
                <MemberRow kit={kit} m={m} account={account} />
              </Part>
            ))}
          </List>
        </Card>
      </section>
      <section className="pilot-part">
        <Title level={3}>권한</Title>
        {!manages.length && (
          <Alert color="info">권한을 변경하려면 릴레이의 관리(manage) 권한이 필요합니다.</Alert>
        )}
        {keyed(relays, (r) => r.id).map(([key, r]) => (
          <div key={key} className="pilot-stack">
            <Text as="p" weight="semibold">{`릴레이 ${kit.plain(r.name, 64)}`}</Text>
            <Card>
              <List divider wrap aria-label={`릴레이 ${kit.plain(r.name, 64)}의 권한`}>
                {keyed(devices, (d) => d.id).map(([dkey, d]) => {
                  const g = account.grants.find((x) => x.relay === r.id && x.device === d.id);
                  const held = Array.isArray(g?.levels) ? g.levels.map(String) : [];
                  return (
                    <Part key={dkey} read={[held, r.name, d.name, me, manages]} nth={nth} wrap={inList}>
                      <GrantRow kit={kit} relay={r} device={d} held={held} account={account} />
                    </Part>
                  );
                })}
              </List>
            </Card>
          </div>
        ))}
      </section>
      <Presence kit={kit} account={account} />
      {audits.length > 0 && (
        <section className="pilot-part">
          <Title level={3}>릴레이 감사 기록</Title>
          {audits.map((r) => (
            <Audit key={r.id} kit={kit} relay={r} />
          ))}
        </section>
      )}
      <section className="pilot-part">
        <Title level={3}>새 기기</Title>
        <Text as="p">
          {'새 기기에서 pegboard login을 실행하면 짝짓기 코드가 나옵니다. 이 기기의 터미널에서 ' +
            'pegboard approve <코드>를 실행해 승인하세요.'}
        </Text>
      </section>
    </div>
  );
}
