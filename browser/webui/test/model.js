// A made-up replay model (crates/pegboard-core/src/recording/replay/model.rs ReplayModel).
export const T1 = '1'.repeat(32);
export const T2 = '2'.repeat(32);

const at = (s) => new Date(Date.UTC(2026, 11, 22, 1, 12, s)).toISOString();
const frame = (tab, n, s) => ({kind: 'frame', name: `${tab}/${String(n).padStart(6, '0')}.jpg`, ts: at(s)});
const act = (seq, s, command, args, extra = {}) => ({
  seq, ts: at(s), kind: 'command', command, args: [command, ...args], targetId: T1, ...extra,
});

export function model(extra = {}) {
  const actions = [
    act(1, 1, 'open', ['https://shop.example/']),
    act(2, 10, 'click', ['#buy'], {error: 'timeout: nothing at #buy', url: 'https://shop.example/list'}),
    act(3, 20, 'fill', ['#pw', '[redacted]'], {redacted: true, targetId: T2}),
    {seq: 4, ts: at(30), kind: 'human', what: 'click', certain: false, targetId: T1},
    act(5, 32, 'upload', ['/tmp/a.pdf']),
    // Close together: more than the timeline has rows for.
    ...[6, 7, 8, 9, 10].map((seq) => act(seq, 50, 'click', [`#b${seq}`], {error: 'denied'})),
    act(11, 60, 'wait', []),
  ];
  const kinds = {2: 'failed', 4: 'human', 5: 'denied', 6: 'failed', 7: 'failed', 8: 'failed', 9: 'failed', 10: 'failed'};
  const views = actions.map((a, i) => ({
    seq: a.seq,
    tabs: {
      [T1]: {
        url: 'https://shop.example/', afterUrl: a.seq === 2 ? 'https://pay.example/' : null,
        before: a.seq === 11 ? {kind: 'off'} : a.seq === 9 ? frame(T1, 9, 9) : frame(T1, i + 1, i),
        after: a.seq === 2 ? {...frame(T1, 20, 12), url: 'https://pay.example/'}
          : a.seq === 5 ? {...frame(T1, 21, 45), late: true} : null,
      },
      [T2]: {url: 'https://bank.example/', before: a.seq === 3 ? {kind: 'pruned'} : {kind: 'missing'}},
    },
    network: a.seq === 2 ? [0, 2] : [0, 0],
    console: a.seq === 2 ? [0, 1] : [0, 0],
  }));
  return {
    manifest: {
      recordingId: 'r_aaaaaaaa', sessionId: 's_8fk2abcd', sessionName: '가격 조사', startedAt: at(0), endedAt: at(60),
      screen: 'recorded', keep: false,
    },
    actions, views,
    incidents: Object.entries(kinds).map(([seq, kind]) => ({seq: Number(seq), kind})),
    startSeq: 2,
    tabs: [T1, T2],
    tabInfo: [{targetId: T1, label: '탭 1'}, {targetId: T2, label: '탭 2'}],
    network: [
      {ts: at(10), method: 'GET', url: 'https://shop.example/api', status: 200},
      {ts: at(11), method: 'POST', url: 'https://shop.example/buy', status: null, error: 'net::ERR_FAILED'},
    ],
    console: [{ts: at(11), level: 'error', text: 'boom'}],
    visits: [
      {ts: at(1), targetId: T1, url: 'https://shop.example/', by: 'command'},
      {ts: at(31), targetId: T1, url: 'https://pay.example/', by: 'human'},
    ],
    ...extra,
  };
}

/** Every text of a recording as a page could have chosen it. */
export function evilModel() {
  const evil = '<img src=x onerror=alert(1)><b id=pwn>';
  const m = model();
  m.manifest.sessionName = evil;
  for (const a of m.actions) Object.assign(a, {args: [evil], what: evil, error: evil, url: evil});
  for (const v of m.views) {
    v.tabs[T1].url = evil;
    v.tabs[T1].before = {kind: evil, url: evil, ts: evil};
  }
  m.tabInfo[0].label = evil;
  m.network[0].url = evil;
  m.console[0].text = evil;
  m.visits[0].url = `${evil}\u202e`;
  return m;
}
