// Made-up answers of the daemon, by method.
import {evilModel, model} from './model.js';
export {evilModel, model};

export const OFFICE = 'r_' + 'c'.repeat(16);
export const HOME = 'r_' + 'd'.repeat(16);
export const ME = 'd_' + 'a'.repeat(16);
const LAPTOP = 'd_' + 'b'.repeat(16);

// The page's changes (pegboard_ui_methods.h): refused without a person's input.
export const CHANGES = new Set([
  'recordings.keep', 'recordings.delete', 'confirmations.respond', 'sessions.close', 'settings.set',
  'remote.confirm.respond', 'account.grant', 'account.ungrant', 'account.rename', 'account.remove',
  'settings.sync.set', 'policy.local.set', 'remote.screen.control', 'remote.screen.input',
]);

export const in_ = (s) => new Date(Date.now() + s * 1000).toISOString();

export const upload = (id = 'c1', name = '가격 조사', extra = {}) => ({
  confirmId: id, sessionId: 's_8fk2abcd', sessionName: name, profile: 'default', class: 'upload',
  details: [
    {label: '호스트', value: 'shop.example'},
    {label: '대상 페이지', value: 'https://shop.example'},
    {label: '파일', value: '/tmp/upload/견적서.pdf (182 KB)'},
    {label: '파일', value: '/tmp/upload/제품-사진.png (1.2 MB)'},
  ],
  offerAllowForSession: true, expiresAt: in_(52), ...extra,
});

export const cookies = (id = 'c2', name = '사내 위키 정리') => ({
  confirmId: id, sessionId: 's_q7m3wxyz', sessionName: name, profile: 'work', class: 'state',
  details: [
    {label: '호스트', value: 'wiki.example'},
    {label: '이름', value: 'theme'},
    {label: '경로', value: '/'},
  ],
  offerAllowForSession: false, expiresAt: in_(36),
});

export const remoteUpload = (id = 'c3', relayName = 'office-mac', name = '재고 확인') => ({
  confirmId: id, sessionId: 's_rmt2abcd', sessionName: name, profile: 'PegboardAgent', class: 'upload',
  details: [
    {label: '호스트', value: 'stock.example'},
    {label: '대상 페이지', value: 'https://stock.example'},
    {label: '파일', value: '/tmp/upload/재고.csv (12 KB)'},
  ],
  offerAllowForSession: false, expiresAt: in_(69), remote: {relay: OFFICE, relayName},
});

/** Four that came together, one of them from another machine: [this machine's, the remote ones]. */
export const four = () => [
  [
    upload('c1', '가격 조사', {expiresAt: in_(55)}),
    {...cookies('c2'), expiresAt: in_(48)},
    upload('c4', '항공권 비교', {
      sessionId: 's_h4n6pqrs', offerAllowForSession: false, expiresAt: in_(41),
      details: [
        {label: '호스트', value: 'air.example'},
        {label: '대상 페이지', value: 'https://air.example'},
        {label: '파일', value: '/tmp/upload/여권-사본.pdf (640 KB)'},
      ],
    }),
  ],
  [remoteUpload('c3')],
];

const session = (id, name, extra = {}) => ({
  id, name, profile: 'default', targets: ['a', 'b', 'c'], lastActivityAt: '2026-12-22T01:42:00Z',
  recordingId: 'r_aaaaaaaa', policy: {}, allowedForSession: [], ...extra,
});

export const overview = (pending = [], remotePending = [], sessions) => ({
  status: {running: true, version: '0.5.0', sessions: 2},
  sessions: sessions || [
    session('s_8fk2abcd', '가격 조사', {
      last: {seq: 42, ts: '2026-12-22T01:42:00Z', command: 'click #buy', url: 'https://shop.example/list'},
    }),
    session('s_q7m3wxyz', '사내 위키 정리', {
      profile: 'work', targets: ['a'], allowedForSession: ['state'],
      last: {seq: 9, ts: '2026-12-22T01:40:00Z', command: 'fill #title 회의록 정리', url: 'https://wiki.example/pages/edit'},
      policy: {
        allow: ['upload'], deny: ['eval'], allowDomains: ['wiki.example', 'docs.example'],
        uploadDir: '/x', noExpire: true,
      },
    }),
  ],
  pending, remotePending,
  storage: {totalBytes: 2.84e9, keptBytes: 410e6},
  classDefaults: {upload: 'ask', state: 'ask'},
  connect: {
    command: '/Applications/Pegboard.app/Contents/Helpers/pegboard', moveFirst: false,
    requireAllowDomain: false, forceNoLocalhost: false,
  },
});

const decision = (min, sessionId, sessionName, command, outcome, by) => ({
  ts: `2026-12-22T01:${min}:00Z`, recordingId: 'r_aaaaaaaa', sessionId, sessionName, seq: 1, command,
  outcome, by, waitMs: 1000,
});

export const fixtures = () => ({
  overview: () => overview([upload(), ], [remoteUpload()]),
  'confirmations.history': {decisions: [
    decision(50, 's_8fk2abcd', '가격 조사', 'upload', 'approved', 'ui'),
    decision(43, 's_q7m3wxyz', '사내 위키 정리', 'cookies set', 'approvedForSession', 'browser'),
    decision(36, 's_q7m3wxyz', '사내 위키 정리', 'storage local set', 'approved', 'session'),
    decision(29, 's_a2b3c4d5', '항공권 비교', 'upload', 'denied', 'browser'),
    decision(22, 's_e2f3g4h5', '이슈 분류', 'cookies clear', 'timedOut', null),
    decision(15, 's_m2n3o4p5', '로그인 시험', 'upload', 'noResponder', null),
  ]},
  'confirmations.respond': {}, 'remote.confirm.respond': {}, 'sessions.close': {},
  'remote.browsers': {me: ME, browsers: [
    {browser: OFFICE, name: 'office-mac', online: true, version: '0.5.0',
     levels: ['use', 'manage', 'recording.read', 'screen.view', 'confirm']},
    {browser: HOME, name: 'home-mac', online: false, version: '0.4.2', levels: ['recording.read']},
  ]},
  'remote.sessions': {sessions: [session('s_rmt2abcd', '재고 확인', {profile: 'PegboardAgent'})]},
  'settings.get': {
    recording: {maxAgeDays: 14, maxTotalGb: 10, maxPerRecordingGb: 1,
                screenOffDomains: ['bank.example', 'mail.example']},
    version: 'v1', fileMatches: true,
    classDefaults: {
      navigate: 'allow', click: 'allow', fill: 'allow', snapshot: 'allow', scroll: 'allow', wait: 'allow',
      read: 'allow', get: 'allow', interact: 'allow', eval: 'allow', download: 'allow', upload: 'ask',
      state: 'ask', clipboard: 'deny',
    },
    status: {version: '0.5.0', chromeVersion: 'Pegboard/156.0.8078.129', sessions: 2},
  },
  'settings.set': {version: 'v2'},
  'policy.local.get': {version: '142-0123456789abcdef', policy: {
    deny: ['clipboard'], neverSkipConfirm: ['upload'], forceNoLocalhost: false, forbidPrivateNetwork: true,
    forbidClipboard: false, requireAllowDomain: false, forbidRecordExtras: ['network'],
  }},
  'policy.local.set': {},
  'settings.sync.get': {version: 3, settings: {
    policy: {deny: ['eval'], neverSkipConfirm: [], forbidClipboard: true},
    recording: {maxAgeDays: 14, screenOffDomains: ['bank.example'], forbidRecordExtras: []},
    relays: {[OFFICE]: {profiles: ['default', 'work'], maxSessions: 2, deny: ['download']}},
  }},
  'settings.sync.set': {version: 4},
  'remote.screen.open': {stream: 'v_0123456789abcdef'}, 'remote.screen.close': {},
  'remote.screen.control': {}, 'remote.screen.release': {}, 'remote.screen.input': {},
  'remote.screen.state': {control: true, mayInput: true},
  'recordings.list': {recordings: [
    {recordingId: 'r_aaaaaaaa', sessionId: 's_8fk2abcd', sessionName: '가격 조사', startedAt: '2026-12-22T01:12:00Z', endedAt: '2026-12-22T01:49:30Z',
     commands: 42, failed: 1, denied: 0, human: 1, screen: 'recorded', totalBytes: 84e6, keep: true},
  ], totalBytes: 2.84e9, keptBytes: 410e6},
  'recordings.get': () => model(), 'remote.recordings.get': () => model(), 'recordings.keep': {}, 'recordings.delete': {},
  'remote.recordings.list': {recordings: []},
  'account.members': {
    me: ME, manages: [OFFICE],
    members: [
      {id: ME, name: 'this-mac', kind: 'device', os: 'macOS', alive: true},
      {id: LAPTOP, name: 'laptop', kind: 'device', os: 'macOS', alive: true, addedBy: ME, addedSeq: 2},
      {id: OFFICE, name: 'office-mac', kind: 'relay', os: 'macOS', alive: true, addedBy: ME, addedSeq: 3},
    ],
    grants: [{relay: OFFICE, device: ME, levels: ['use', 'manage']}],
    presence: [{relay: OFFICE, online: true, lastSeen: '2026-12-22T01:00:00Z', version: '0.5.0'}],
  },
});
