// The settings view: this machine's config.toml ("이 기기"), and the account's synced settings
// ("모든 기기"). The daemon checks every value again; the synced ones are signed only after the
// browser's own dialog.
import {
  Alert,
  Button,
  Card,
  CardBody,
  Checkbox,
  CheckboxGroup,
  DescriptionItem,
  DescriptionList,
  Field,
  List,
  ListItem,
  SettingsGroup,
  SettingsRow,
  StatusDot,
  Tab,
  TabList,
  TabPanel,
  Tabs,
  Text,
  TextInput,
} from '@develma/ui';
import {type ReactNode, type Ref, useCallback, useContext, useEffect, useRef, useState} from 'react';
import type {Kit, Policy, SettingsData, SyncSettings} from './kit.ts';
import {Connect} from './connect.tsx';
import {ViewTitle} from './lists.tsx';
import {ChangedContext, EditedContext, Part, SavingContext, Title} from './part.tsx';
import {SteadyButton, SteadyPart, useSteady} from './steady.tsx';

// An edit not saved yet: app.js does not read the view again over a part with data-dirty. The
// fields say so themselves; a checkbox pressed with the mouse sends no event of its own up here,
// so what holds its value calls `touch`.
function useDirty(part: 'device' | 'local' | 'all') {
  const edited = useContext(EditedContext);
  const waits = useContext(SavingContext);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const [dirty, setDirty] = useState(false);
  const tell = useContext(ChangedContext);
  useEffect(() => {
    tell(part, dirty);
    return () => tell(part, false);
  }, [tell, part, dirty]);
  // Shut from its save until it is drawn again; the save itself is on its way until it is answered.
  const [saving, setSaving] = useState(false);
  const [sent, setSent] = useState(false);
  const touch = () => {
    setDirty(true);
    edited.current = true;
  };
  return {
    touch,
    // What was here is saved, or no longer what the daemon has: the next read replaces it.
    settle: () => {
      edited.current = false;
      setDirty(false);
    },
    // While its save is on its way and until it is drawn again, the part cannot be changed: what
    // was typed meanwhile would be neither sent nor shown.
    setSaving: (on: boolean) => {
      waits.current = on;
      setSaving(on);
      setSent(on);
    },
    // The save was answered. Whether this is still the part shown: one drawn since (the person left
    // and came back) was read without this save, and must not get its version.
    answered: () => {
      waits.current = false;
      setSent(false);
      return mounted.current;
    },
    marks: {'data-part': part, 'data-saving': sent ? 'true' : undefined, 'data-dirty': dirty ? 'true' : undefined, inert: saving, onInput: touch, onChange: touch},
  };
}

// A native number field: what is typed is what is sent (@develma/ui's NumberInput rounds to
// the step when it loses the focus), and an empty one means "none".
function NumberRow({
  label,
  description,
  value,
  step,
  ref,
}: {
  label: string;
  description?: string;
  value: number | null | undefined;
  step: string;
  ref: Ref<HTMLInputElement>;
}) {
  return (
    <SettingsRow label={label} description={description}>
      <TextInput type="number" step={step} defaultValue={value ?? ''} ref={ref} />
    </SettingsRow>
  );
}

// Checkboxes for `all`; the value keeps the order of `all`. `of`: whose they are, for a screen
// reader (the title above says it to the eye).
function Checks({
  of,
  label,
  all,
  words,
  value,
  onChange,
}: {
  of?: string;
  label: string;
  all: string[];
  words: Record<string, string>;
  value: string[];
  onChange: (value: string[]) => void;
}) {
  return (
    <Field
      label={
        <>
          {of && <span className="pilot-said">{`${of}: `}</span>}
          {label}
        </>
      }
    >
      <CheckboxGroup
        orientation="horizontal"
        value={value}
        onChange={(v) => onChange(all.filter((x) => v.includes(x)))}
      >
        {all.map((name) => (
          <Checkbox key={name} value={name}>
            {words[name] || name}
          </Checkbox>
        ))}
      </CheckboxGroup>
    </Field>
  );
}

function Domains({
  kit,
  label,
  add,
  domains,
  onChange,
}: {
  kit: Kit;
  label: string;
  add: string;
  domains: string[];
  onChange: (domains: string[]) => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  const put = () => {
    const d = field.current!.value.trim().toLowerCase();
    if (d && !domains.includes(d)) onChange([...domains, d]);
    field.current!.value = '';
  };
  return (
    <SettingsGroup title={<Title level={3}>화면을 기록하지 않는 도메인</Title>}>
      {domains.length > 0 && (
        <List divider wrap>
          {domains.map((d, i) => (
            <ListItem
              key={`${i} ${d}`}
              title={kit.plain(d, 253)}
              action={
                <Button
                  size="sm"
                  color="neutral"
                  aria-label={`${kit.plain(d, 253)} 제거`}
                  onClick={() => {
                    onChange(domains.filter((_, j) => j !== i));
                    // The button goes with its line: the focus stays in the group.
                    field.current!.focus();
                  }}
                >
                  제거
                </Button>
              }
            />
          ))}
        </List>
      )}
      <div className="pilot-add">
        <TextInput ref={field} placeholder="bank.example" aria-label={label} />
        <Button color="neutral" onClick={put}>
          {add}
        </Button>
      </div>
    </SettingsGroup>
  );
}

// The names of `all` that are in `list`.
const own = (list: string[] | undefined, all: string[]) => all.filter((x) => (list || []).includes(x));

const both =
  <T,>(set: (v: T) => void, touch: () => void) =>
  (v: T) => {
    set(v);
    touch();
  };

// The policy both scopes share: deny, neverSkipConfirm and the four switches.
function usePolicy(kit: Kit, p: Policy, of: string | undefined, touch: () => void) {
  const [deny, setDeny] = useState(() => own(p.deny, kit.ALL_CLASSES));
  const [never, setNever] = useState(() => own(p.neverSkipConfirm, kit.CONFIRM_CLASSES));
  const [flags, setFlags] = useState(() => kit.POLICY_FLAGS.map(([k]) => k).filter((k) => p[k]));
  return {
    fields: (
      <>
        <Checks
          of={of}
          label="항상 거부할 명령"
          all={kit.ALL_CLASSES}
          words={kit.CLASS_WORD}
          value={deny}
          onChange={both(setDeny, touch)}
        />
        <Checks
          of={of}
          label="--allow를 지정해도 물어볼 명령"
          all={kit.CONFIRM_CLASSES}
          words={kit.CLASS_WORD}
          value={never}
          onChange={both(setNever, touch)}
        />
        <Checks
          of={of}
          label="모든 세션에 적용할 제한"
          all={kit.POLICY_FLAGS.map(([k]) => k)}
          words={Object.fromEntries(kit.POLICY_FLAGS)}
          value={flags}
          onChange={both(setFlags, touch)}
        />
      </>
    ),
    value: () => ({
      deny,
      neverSkipConfirm: never,
      ...Object.fromEntries(kit.POLICY_FLAGS.map(([k]) => [k, flags.includes(k)])),
    }),
  };
}

function DeviceRecording({kit, s}: {kit: Kit; s: SettingsData['s']}) {
  const rec = s.recording || {};
  const {marks, touch, settle, setSaving, answered} = useDirty('device');
  const [domains, setDomains] = useState(() => [...(rec.screenOffDomains || [])]);
  const days = useRef<HTMLInputElement>(null);
  const total = useRef<HTMLInputElement>(null);
  const each = useRef<HTMLInputElement>(null);
  const save = () => {
    const sent = kit.settingsVersion('device');
    setSaving(true);
    kit
      .request('settings.set', {
        recording: {
          maxAgeDays: Number(days.current!.value),
          maxTotalGb: Number(total.current!.value),
          maxPerRecordingGb: Number(each.current!.value),
          screenOffDomains: domains,
        },
        expectedVersion: sent,
      })
      .then((r) => {
        if (answered()) kit.savedFile('device', sent, r);
        settle();
        kit.say('저장했습니다');
        void kit.settingsAgain().then(() => setSaving(false));
      })
      .catch((e) => {
        setSaving(false);
        if (e && e.code === 'conflict') {
          settle();
          kit.say('저장하지 못했습니다. 다른 곳에서 설정을 변경했습니다. 새 값을 확인하고 다시 저장하세요.', true);
          void kit.settingsAgain();
        } else {
          kit.say(
            `저장하지 못했습니다. ${kit.errorText(e)}${e && e.message ? ` ${kit.plain(e.message, 200)}` : ''}`,
            true,
          );
        }
      });
  };
  return (
    <div className="pilot-part" {...marks}>
      <SettingsGroup title={<Title level={3}>녹화</Title>}>
        <NumberRow label="보존 기간(일)" value={rec.maxAgeDays} step="1" ref={days} />
        <NumberRow label="전체 용량 한도(GB)" value={rec.maxTotalGb} step="0.1" ref={total} />
        <NumberRow label="녹화당 용량 한도(GB)" value={rec.maxPerRecordingGb} step="0.1" ref={each} />
      </SettingsGroup>
      <Domains
        kit={kit}
        label="추가할 도메인"
        add="추가"
        domains={domains}
        onChange={both(setDomains, touch)}
      />
      <Text as="p" color="muted">
        도메인을 추가하거나 보존 기간, 전체 용량 한도를 줄이면 바로 적용됩니다. 도메인을 제거하면 탭이 다음 페이지로
        이동할 때부터, 녹화당 용량 한도는 다음 녹화부터 적용됩니다.
      </Text>
      {s.fileMatches === false && (
        <Alert color="warn">
          config.toml의 값이 현재 적용된 값과 다릅니다. 저장하면 아래 값이 적용됩니다.
        </Alert>
      )}
      <div className="pilot-actions">
        <Button id="save" onClick={save}>
          녹화 설정 저장
        </Button>
      </div>
    </div>
  );
}

function LocalPolicy({kit, lp}: {kit: Kit; lp: NonNullable<SettingsData['lp']>}) {
  const p = lp.policy!;
  const {ref, ready, steady} = useSteady(kit);
  const {marks, touch, settle, setSaving, answered} = useDirty('local');
  const policy = usePolicy(kit, p, undefined, touch);
  const [extras, setExtras] = useState(() => own(p.forbidRecordExtras, kit.EXTRAS));
  const save = () => {
    const sent = kit.settingsVersion('local');
    setSaving(true);
    kit
      .request('policy.local.set', {
        policy: {...policy.value(), forbidRecordExtras: extras},
        expectedVersion: sent,
      })
      .then((r) => {
        if (answered()) kit.savedFile('local', sent, r);
        settle();
        kit.say('저장했습니다');
        void kit.settingsAgain().then(() => setSaving(false));
      })
      .catch((e) => {
        setSaving(false);
        if (e && e.code === 'conflict') settle();
        kit.saveError(e, '정책을');
      });
  };
  return (
    <section ref={ref} className="local-policy pilot-part" data-ready={ready ? 'true' : 'false'} {...marks}>
      <Title level={3}>이 기기의 정책</Title>
      <Card>
        <CardBody className="pilot-fields">
          {policy.fields}
          <Checks
            label="녹화에서 제외할 항목"
            all={kit.EXTRAS}
            words={kit.EXTRA_WORD}
            value={extras}
            onChange={both(setExtras, touch)}
          />
        </CardBody>
      </Card>
      <Text as="p" color="muted">
        제한을 강화하면 열린 세션에 바로 적용되고, 완화하면 열린 세션이 모두 닫힌 뒤 적용됩니다.
      </Text>
      <SteadyPart value={steady}>
        <div className="pilot-actions">
          <SteadyButton id="save-local-policy" primary onPress={save}>
            정책 저장
          </SteadyButton>
        </div>
      </SteadyPart>
    </section>
  );
}

function DeviceInfo({kit, data: {s, o}}: {kit: Kit; data: SettingsData}) {
  const st = o.storage || {};
  const status = s.status || {};
  return (
    <>
      <section className="pilot-part" id="connect">
        <Title level={3}>에이전트 연결</Title>
        <Connect kit={kit} info={o.connect} />
      </section>
      <section className="policy pilot-part">
        <Title level={3}>기본 정책</Title>
        <DescriptionList size="sm">
          {[...new Set(Object.values(s.classDefaults || {}))].map((v) => (
            <DescriptionItem key={v} term={kit.word(kit.VERDICT_WORD, v, 20)}>
              {Object.entries(s.classDefaults || {})
                .filter(([, x]) => x === v)
                .map(([c]) => kit.classWord(c))
                .join(', ')}
            </DescriptionItem>
          ))}
        </DescriptionList>
        <Text as="p" color="muted">
          세션마다 다르게 하려면 세션을 만들 때 CLI나 MCP 옵션으로 정하세요.
        </Text>
      </section>
      <section className="about pilot-part">
        <Title level={3}>정보</Title>
        <DescriptionList size="sm">
          <DescriptionItem term="저장 공간">
            {`${kit.bytes(st.totalBytes)} / 한도 ${kit.plain(s.recording?.maxTotalGb ?? '-', 12)} GB · 보관 ${kit.bytes(st.keptBytes)}`}
          </DescriptionItem>
          <DescriptionItem term="바로 정리">터미널에서 pegboard recording prune을 실행하세요.</DescriptionItem>
          <DescriptionItem term="버전">
            {`${kit.plain(status.version || '-', 40)} · 브라우저 ${kit.plain(status.chromeVersion || '-', 60)}`}
          </DescriptionItem>
          <DescriptionItem term="업데이트 채널">메뉴 막대의 Pegboard › 업데이트 채널에서 변경하세요.</DescriptionItem>
        </DescriptionList>
      </section>
    </>
  );
}

const SYNC_ABOUT =
  '계정의 모든 기기와 릴레이에 적용됩니다. 각 기기에서 정한 제한은 풀리지 않습니다. ' +
  '저장하면 Pegboard 확인 창이 열립니다.';

type RelayFields = {profiles: string; max: string; deny: string[]};

function SyncForm({kit, remote, got}: {kit: Kit; remote: SettingsData['remote']; got: SyncSettings}) {
  const current = got.settings || {};
  const version = got.version ?? null;
  const rec = current.recording || {};
  const browsers = remote.browsers || [];
  // The relays of the account and any the settings name, as they were when the part was drawn.
  const [ids] = useState(() =>
    [...new Set([...browsers.map((b) => String(b.browser)), ...Object.keys(current.relays || {})])].filter((id) =>
      kit.RELAY_ID.test(id),
    ),
  );
  const nameOf = (id: string) => {
    const b = browsers.find((x) => String(x.browser) === id);
    return b ? kit.plain(b.name, 61) : id;
  };

  const {ref, ready, steady} = useSteady(kit);
  const {marks, touch, settle, setSaving, answered} = useDirty('all');
  const policy = usePolicy(kit, current.policy || {}, '모든 기기', touch);
  const days = useRef<HTMLInputElement>(null);
  const [domains, setDomains] = useState(() => [...(rec.screenOffDomains || [])]);
  const [extras, setExtras] = useState(() => own(rec.forbidRecordExtras, kit.EXTRAS));
  const [relays, setRelays] = useState(() =>
    Object.fromEntries(
      ids.map((id): [string, RelayFields] => {
        const r = current.relays?.[id] || {};
        return [
          id,
          {
            profiles: Array.isArray(r.profiles) ? r.profiles.join(', ') : '',
            max: r.maxSessions == null ? '' : String(r.maxSessions),
            deny: own(r.deny, kit.ALL_CLASSES),
          },
        ];
      }),
    ),
  );
  const put = (id: string, change: Partial<RelayFields>) =>
    setRelays((all) => ({...all, [id]: {...all[id]!, ...change}}));

  const save = () => {
    kit.say('Pegboard 확인 창에서 승인하세요');
    setSaving(true);
    const list = (text: string) => text.split(',').map((x) => x.trim()).filter(Boolean);
    kit
      .request('settings.sync.set', {
        settings: {
          policy: policy.value(),
          recording: {
            maxAgeDays: days.current!.value === '' ? null : Number(days.current!.value),
            screenOffDomains: domains,
            forbidRecordExtras: extras,
          },
          relays: Object.fromEntries(
            ids.map((id) => {
              const r = relays[id]!;
              const profiles = list(r.profiles);
              return [
                id,
                {
                  profiles: profiles.length ? profiles : null,
                  deny: r.deny,
                  maxSessions: r.max === '' ? null : Number(r.max),
                },
              ];
            }),
          ),
        },
        basedOn: kit.settingsVersion('all'),
      })
      .then((r) => {
        if (answered()) kit.savedAll(r);
        settle();
        kit.say('저장했습니다');
        void kit.settingsAgain().then(() => setSaving(false));
      })
      .catch((e) => {
        setSaving(false);
        if (e && e.code === 'conflict') settle();
        kit.saveError(e, '모든 기기 설정을', true);
      });
  };

  return (
    <section
      ref={ref}
      className="sync pilot-part"
      data-scope="all"
      data-ready={ready ? 'true' : 'false'}
      {...marks}
    >
      <Text as="p" color="muted">
        {`${SYNC_ABOUT} ${version === null ? '저장된 설정이 없습니다.' : `현재 버전 ${version}`}`}
      </Text>
      {got.behind && (
        <Alert color="danger">
          {`이 기기에서 새 설정(버전 ${kit.plain(got.behind.version, 20)})을 받지 못했습니다. ` +
            `${kit.clock(got.behind.since)}부터 이전 설정을 사용하고 있습니다.`}
        </Alert>
      )}
      <Title level={3}>정책</Title>
      <Card>
        <CardBody className="pilot-fields">{policy.fields}</CardBody>
      </Card>
      <SettingsGroup title={<Title level={3}>녹화</Title>}>
        <NumberRow label="보존 기간(일)" description="비우면 제한 없음" value={rec.maxAgeDays} step="1" ref={days} />
        <div className="pilot-block">
          <Checks
            of="모든 기기"
            label="녹화에서 제외할 항목"
            all={kit.EXTRAS}
            words={kit.EXTRA_WORD}
            value={extras}
            onChange={both(setExtras, touch)}
          />
        </div>
      </SettingsGroup>
      <Domains
        kit={kit}
        label="모든 기기: 추가할 도메인"
        add="도메인 추가"
        domains={domains}
        onChange={both(setDomains, touch)}
      />
      {ids.map((id) => (
        <SettingsGroup key={id} data-relay={id} title={<Title level={3}>{`릴레이 ${nameOf(id)}`}</Title>}>
          <SettingsRow label="pegboard 프로필" description="쉼표로 구분합니다. 비우면 제한하지 않습니다.">
            <TextInput value={relays[id]!.profiles} onChange={(e) => put(id, {profiles: e.target.value})} />
          </SettingsRow>
          <SettingsRow label="최대 세션 수" description="비우면 제한 없음">
            <TextInput
              type="number"
              step="1"
              value={relays[id]!.max}
              onChange={(e) => put(id, {max: e.target.value})}
            />
          </SettingsRow>
          <div className="pilot-block">
            <Checks
              of={nameOf(id)}
              label="거부할 명령"
              all={kit.ALL_CLASSES}
              words={kit.CLASS_WORD}
              value={relays[id]!.deny}
              onChange={both((deny: string[]) => put(id, {deny}), touch)}
            />
          </div>
        </SettingsGroup>
      ))}
      <SteadyPart value={steady}>
        <div className="pilot-actions">
          <SteadyButton id="save-sync" primary onPress={save}>
            모든 기기에 저장
          </SteadyButton>
        </div>
      </SteadyPart>
    </section>
  );
}

// A part that could not be read, and reads itself again alone: the other parts keep their edits.
// `again` is given whether the part is still unread: the view may have been read again meanwhile.
function Unread({kit, children, again}: {
  kit: Kit;
  children: ReactNode;
  again: (still: () => boolean) => Promise<void>;
}) {
  const place = useRef<HTMLDivElement>(null);
  const [reading, setReading] = useState(false);
  const read = () => {
    setReading(true);
    again(() => !!place.current)
      .catch((e) => kit.say(kit.errorWithMessage(e), true))
      .finally(() => setReading(false));
  };
  return (
    <Alert
      ref={place}
      color="danger"
      action={
        <Button size="sm" color="neutral" loading={reading} onClick={read}>
          다시 시도
        </Button>
      }
    >
      {children}
    </Alert>
  );
}

// `read`, or what the part read again itself since.
function useLatest<T>(read: T): [T, (own: T) => void] {
  const [own, setOwn] = useState<{read: T; value: T} | null>(null);
  return [own && own.read === read ? own.value : read, (value) => setOwn({read, value})];
}

function SyncSection({kit, remote, sync}: {kit: Kit; remote: SettingsData['remote']; sync: SettingsData['sync']}) {
  const [now, setNow] = useLatest(sync);
  if (!now) return null;
  if ('got' in now) return <SyncForm kit={kit} remote={remote} got={now.got} />;
  return (
    <section className="sync pilot-part" data-scope="all">
      <Text as="p" color="muted">
        {SYNC_ABOUT}
      </Text>
      <Unread
        kit={kit}
        again={async (still) => {
          const read = {got: (await kit.request('settings.sync.get')) as SyncSettings};
          if (!still()) return;
          kit.settingsPart('all', read);
          setNow(read);
        }}
      >
        {`모든 기기 설정을 불러오지 못했습니다. ${kit.errorWithMessage(now.error)}`}
      </Unread>
    </section>
  );
}

function LocalPolicySection({kit, lp}: {kit: Kit; lp: SettingsData['lp']}) {
  const [now, setNow] = useLatest(lp);
  if (now?.policy) return <LocalPolicy kit={kit} lp={now} />;
  return (
    <section className="local-policy pilot-part">
      <Title level={3}>이 기기의 정책</Title>
      <Unread
        kit={kit}
        again={async (still) => {
          const read = (await kit.request('policy.local.get')) as SettingsData['lp'];
          if (!still()) return;
          kit.settingsPart('local', read);
          setNow(read);
        }}
      >
        이 기기의 정책을 불러오지 못했습니다
      </Unread>
    </section>
  );
}

export function Settings({kit, data, nth}: {kit: Kit; data: SettingsData; nth: number}) {
  const {s, lp, sync, remote, shown} = data;
  const [scope, setScope] = useState('device');
  const [changed, setChanged] = useState<Record<string, boolean>>({});
  const tell = useCallback((part: string, is: boolean) => setChanged((c) => (!!c[part] === is ? c : {...c, [part]: is})), []);
  const dot = (is: boolean | undefined) =>
    is && (
      <span className="pilot-dot">
        <StatusDot color="primary" aria-label="저장하지 않은 변경 사항" />
      </span>
    );
  const device = (
    <div className="pilot-settings">
      <section className="settings pilot-part" data-scope="device">
        <Part read={shown.device} nth={nth}>
          <DeviceRecording kit={kit} s={s} />
        </Part>
        <Part read={shown.local} nth={nth}>
          <LocalPolicySection kit={kit} lp={lp} />
        </Part>
      </section>
      <DeviceInfo kit={kit} data={data} />
    </div>
  );
  return (
    <ChangedContext value={tell}>
      <div className="pilot-stack">
        <ViewTitle>설정</ViewTitle>
        {sync ? (
          // Both are kept: what is being edited in the one not shown stays.
          <Tabs selectedKey={scope} onSelectionChange={(k) => setScope(String(k))}>
            <TabList aria-label="적용할 범위" className="pilot-tabs">
              <Tab id="device">이 기기{dot(changed.device || changed.local)}</Tab>
              <Tab id="all">모든 기기{dot(changed.all)}</Tab>
            </TabList>
            <TabPanel id="device" shouldForceMount className="pilot-panel">
              {device}
            </TabPanel>
            <TabPanel id="all" shouldForceMount className="pilot-panel">
              <div className="pilot-settings">
                <Part read={shown.all} nth={nth}>
                  <SyncSection kit={kit} remote={remote} sync={sync} />
                </Part>
              </div>
            </TabPanel>
          </Tabs>
        ) : (
          device
        )}
      </div>
    </ChangedContext>
  );
}
