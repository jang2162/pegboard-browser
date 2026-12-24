// Built by browser/webui/build.mjs from browser/webui/src. Do not edit.
// src/pilot.tsx
import { flushSync } from "./ui_vendor.js";
import { createRoot } from "./ui_vendor.js";

// src/confirms.tsx
import { Card, CardBody, DescriptionItem, DescriptionList, Heading, Text } from "./ui_vendor.js";
import { useEffect, useState as useState2 } from "./ui_vendor.js";

// src/steady.tsx
import { Button } from "./ui_vendor.js";
import { createContext, useContext, useLayoutEffect, useRef, useState } from "./ui_vendor.js";
import { jsx } from "./ui_vendor.js";
var SETTLE_MS = 1e3;
var TICK_MS = 100;
var entries = /* @__PURE__ */ new Map();
var timer;
function placeOf(part2) {
  const r = part2.getBoundingClientRect();
  if (!part2.isConnected || document.visibilityState !== "visible" || r.width <= 0) return "";
  const at2 = (q) => [q.left + scrollX, q.top + scrollY, q.width, q.height].map(Math.round).join(",");
  return [part2, ...part2.querySelectorAll("[data-steady-slot]")].map((e) => at2(e.getBoundingClientRect())).join("|");
}
function measure(part2, e) {
  const now = performance.now();
  const where = placeOf(part2);
  const tall = document.documentElement.scrollHeight;
  const size = `${innerWidth} ${innerHeight}`;
  if (where !== e.where || size !== e.size || scrollY !== e.scrolled && tall !== e.tall) {
    e.where = where;
    e.since = now;
  }
  e.scrolled = scrollY;
  e.tall = tall;
  e.size = size;
  const ready = where !== "" && now - e.since >= SETTLE_MS;
  if (ready !== e.readyAt < Infinity) {
    e.readyAt = ready ? now : Infinity;
    e.show(ready);
  }
}
function watch(part2, show) {
  entries.set(part2, { where: "", scrolled: 0, tall: 0, size: "", since: 0, readyAt: Infinity, show });
  timer ??= setInterval(() => {
    for (const [p, e] of entries) measure(p, e);
  }, TICK_MS);
  return () => {
    entries.delete(part2);
    if (!entries.size) {
      clearInterval(timer);
      timer = void 0;
    }
  };
}
var SteadyContext = createContext({ ready: false, takes: () => false });
function useSteady(kit) {
  const ref = useRef(null);
  const [ready, setReady] = useState(false);
  useLayoutEffect(() => watch(ref.current, setReady), []);
  const takes = (click) => {
    const e = ref.current && entries.get(ref.current);
    if (!e) return false;
    measure(ref.current, e);
    return kit.takesPress(click, e.readyAt);
  };
  return { ref, ready, steady: { ready, takes } };
}
var SteadyPart = SteadyContext.Provider;
var PRESS = ["pointerdown", "mousedown", "touchstart", "keydown", "keyup", "click"];
function SteadyButton({
  id,
  primary,
  danger,
  answer,
  change,
  armed,
  label,
  size,
  onPress,
  children
}) {
  const { ready, takes } = useContext(SteadyContext);
  const slot = useRef(null);
  const now = useRef({ takes, onPress });
  useLayoutEffect(() => {
    now.current = { takes, onPress };
  });
  useLayoutEffect(() => {
    const s = slot.current;
    const hear = (e) => {
      e.stopPropagation();
      if (e.type === "click" && now.current.takes(e)) now.current.onPress();
    };
    for (const type of PRESS) s.addEventListener(type, hear, true);
    return () => {
      for (const type of PRESS) s.removeEventListener(type, hear, true);
    };
  }, []);
  return /* @__PURE__ */ jsx("span", { "data-steady-slot": "", className: "pilot-slot", ref: slot, children: /* @__PURE__ */ jsx(
    Button,
    {
      id,
      color: primary ? "primary" : danger ? "danger" : "neutral",
      size,
      "data-answer": answer,
      "data-change": change,
      "data-armed": armed === void 0 ? void 0 : String(armed),
      "data-danger": danger === void 0 ? void 0 : String(danger),
      "aria-label": label,
      disabled: !ready,
      children
    }
  ) });
}

// src/confirms.tsx
import { jsx as jsx2, jsxs } from "./ui_vendor.js";
function TimeLeft({ kit, expiresAt }) {
  const [left, setLeft] = useState2(() => kit.secondsLeft(expiresAt));
  useEffect(() => {
    const t = setInterval(() => setLeft(kit.secondsLeft(expiresAt)), 100);
    return () => clearInterval(t);
  }, [kit, expiresAt]);
  return /* @__PURE__ */ jsx2(Text, { color: "muted", className: "left", children: left === null ? "" : left > 0 ? ` · ${left}초 남음` : " · 시간 끝" });
}
function ConfirmCard({ kit, c }) {
  const { plain, nameText } = kit;
  const { ref, ready, steady } = useSteady(kit);
  const remote = c.remote && typeof c.remote === "object" ? c.remote : null;
  const answer = (a) => () => {
    kit.request(remote ? "remote.confirm.respond" : "confirmations.respond", {
      confirmId: c.confirmId,
      answer: a
    }).then(() => kit.say("답했습니다")).catch((e) => kit.say(kit.errorText(e), true));
  };
  return /* @__PURE__ */ jsx2(
    "article",
    {
      ref,
      className: "confirm",
      "data-confirm": String(c.confirmId),
      "data-remote": remote ? String(remote.relay) : void 0,
      "data-ready": ready ? "true" : "false",
      "aria-label": (remote ? `원격 ${nameText(remote.relayName, 61)} (${plain(remote.relay, 18)})의 ` : "") + `기다리는 확인, 세션 ${plain(c.sessionId, 64)}`,
      children: /* @__PURE__ */ jsx2(Card, { children: /* @__PURE__ */ jsxs(CardBody, { children: [
        remote && /* @__PURE__ */ jsxs(Text, { as: "p", color: "primary", weight: "bold", className: "remote-head", children: [
          `원격: ${nameText(remote.relayName, 61)} `,
          /* @__PURE__ */ jsx2("span", { className: "relay-id", children: `(${plain(remote.relay, 18)})` })
        ] }),
        /* @__PURE__ */ jsxs(Heading, { level: 3, size: "title", className: "card-head", children: [
          "세션 ",
          /* @__PURE__ */ jsx2("span", { className: "id", children: plain(c.sessionId, 64) }),
          /* @__PURE__ */ jsx2("span", { className: "meta", children: ` · 프로필 ${plain(c.profile, 60)}` }),
          /* @__PURE__ */ jsx2(TimeLeft, { kit, expiresAt: c.expiresAt })
        ] }),
        /* @__PURE__ */ jsx2(Text, { as: "p", color: "muted", className: "name", children: `에이전트가 붙인 이름: «${plain(c.sessionName)}»` }),
        /* @__PURE__ */ jsx2(Text, { as: "p", weight: "semibold", className: "sentence", children: kit.confirmSentence(c) }),
        /* @__PURE__ */ jsx2(DescriptionList, { children: (c.details || []).map((d, i) => /* @__PURE__ */ jsx2(DescriptionItem, { term: /* @__PURE__ */ jsx2("span", { className: "pilot-term", children: plain(d.label, 40) }), children: /* @__PURE__ */ jsx2("span", { className: "pilot-value", children: kit.detailText(d) }) }, i)) }),
        /* @__PURE__ */ jsx2(SteadyPart, { value: steady, children: /* @__PURE__ */ jsxs("div", { className: "pilot-actions", children: [
          /* @__PURE__ */ jsx2(SteadyButton, { answer: "deny", onPress: answer("deny"), children: "거부" }),
          /* @__PURE__ */ jsx2(SteadyButton, { answer: "approve", onPress: answer("approve"), children: "허용" }),
          c.offerAllowForSession && /* @__PURE__ */ jsx2(SteadyButton, { answer: "allowForSession", onPress: answer("allowForSession"), children: "이 세션에서 계속 허용" })
        ] }) })
      ] }) })
    }
  );
}
function Confirms({ kit, list }) {
  return list.map(([key, c]) => /* @__PURE__ */ jsx2(ConfirmCard, { kit, c }, key));
}

// src/devices.tsx
import {
  Alert as Alert3,
  Badge as Badge2,
  Button as Button3,
  Card as Card3,
  CardBody as CardBody3,
  DescriptionItem as DescriptionItem2,
  DescriptionList as DescriptionList2,
  EmptyState as EmptyState2,
  Field as Field2,
  List as List2,
  ListItem as ListItem2,
  NativeSelect as NativeSelect2,
  Text as Text3,
  TextInput
} from "./ui_vendor.js";
import { useContext as useContext2, useEffect as useEffect2, useLayoutEffect as useLayoutEffect2, useRef as useRef4, useState as useState5 } from "./ui_vendor.js";

// src/lists.tsx
import {
  Alert,
  Badge,
  Button as Button2,
  Card as Card2,
  CardBody as CardBody2,
  Cell,
  Column,
  EmptyState,
  Field,
  Heading as Heading2,
  List,
  ListItem,
  NativeSelect,
  Row,
  SearchInput,
  Segment,
  SegmentedControl,
  Spinner,
  Table,
  TableBody,
  TableHeader,
  Text as Text2
} from "./ui_vendor.js";
import { useRef as useRef2, useState as useState3 } from "./ui_vendor.js";
import { Fragment, jsx as jsx3, jsxs as jsxs2 } from "./ui_vendor.js";
function ViewTitle({ children }) {
  return /* @__PURE__ */ jsx3(Heading2, { level: 2, size: "sm", className: "pilot-title", children });
}
function Loading() {
  return /* @__PURE__ */ jsxs2("div", { className: "pilot-loading", children: [
    /* @__PURE__ */ jsx3(Spinner, { size: "sm" }),
    /* @__PURE__ */ jsx3(Text2, { color: "muted", children: "읽는 중…" })
  ] });
}
function Failed({ text, again }) {
  return /* @__PURE__ */ jsx3(
    Alert,
    {
      color: "danger",
      className: "error",
      action: /* @__PURE__ */ jsx3(Button2, { size: "sm", color: "neutral", onClick: again, children: "다시 시도" }),
      children: text
    }
  );
}
function SessionCard({
  kit,
  s,
  where,
  label,
  relay,
  children
}) {
  return /* @__PURE__ */ jsx3("article", { className: "session", "data-session": kit.plain(s.id, 64), "data-remote": relay, "aria-label": label, children: /* @__PURE__ */ jsx3(Card2, { children: /* @__PURE__ */ jsxs2(CardBody2, { children: [
    /* @__PURE__ */ jsxs2(Heading2, { level: 3, size: "title", className: "card-head", children: [
      /* @__PURE__ */ jsx3("span", { className: "id", children: kit.plain(s.id, 64) }),
      /* @__PURE__ */ jsx3("span", { className: "meta", children: ` · ${where} · 탭 ${Array.isArray(s.targets) ? s.targets.length : 0} · 마지막 명령 ${kit.clock(s.lastActivityAt)}` })
    ] }),
    /* @__PURE__ */ jsx3(Text2, { as: "p", color: "muted", className: "name", children: `에이전트가 붙인 이름: «${kit.plain(s.name)}»` }),
    /* @__PURE__ */ jsx3(Text2, { as: "p", className: "policy", children: kit.policyLine(s) }),
    /* @__PURE__ */ jsx3("div", { className: "pilot-actions", children })
  ] }) }) });
}
function Sessions({ kit, sessions }) {
  return /* @__PURE__ */ jsxs2(Fragment, { children: [
    /* @__PURE__ */ jsx3(ViewTitle, { children: `열린 세션 ${sessions.length}` }),
    !sessions.length && /* @__PURE__ */ jsx3(Card2, { children: /* @__PURE__ */ jsx3(EmptyState, { size: "sm", title: "열린 세션이 없습니다", children: "에이전트가 세션을 만들면 여기에 보입니다." }) }),
    sessions.map((s) => /* @__PURE__ */ jsxs2(
      SessionCard,
      {
        kit,
        s,
        where: kit.plain(s.profile, 40),
        label: `세션 ${s.id}, 에이전트가 붙인 이름 ${kit.plain(s.name)}`,
        children: [
          /* @__PURE__ */ jsx3(
            Button2,
            {
              color: "neutral",
              onClick: () => kit.send("showSession", String(s.id)).then((r) => kit.say(r?.shown ? "" : "에이전트 창을 찾지 못했습니다")).catch((e) => kit.say(kit.errorText(e), true)),
              children: "에이전트 창 보기"
            }
          ),
          /* @__PURE__ */ jsx3(Button2, { color: "neutral", onClick: () => kit.go("recordings", s.recordingId), children: "녹화 보기" }),
          /* @__PURE__ */ jsx3(
            Button2,
            {
              color: "danger",
              onClick: () => kit.request("sessions.close", { sessionId: s.id }).then(() => kit.say("세션을 닫았습니다")).catch((e) => kit.say(kit.errorText(e), true)),
              children: "세션 닫기"
            }
          )
        ]
      },
      s.id
    ))
  ] });
}
function RemoteSession({ kit, b, s }) {
  const relay = String(b.browser);
  const levels = b.levels || [];
  const recording = String(s.recordingId || "");
  return /* @__PURE__ */ jsxs2(
    SessionCard,
    {
      kit,
      s,
      relay,
      where: `원격 ${kit.plain(b.name, 61)} · 프로필 ${kit.plain(s.profile, 60)}`,
      label: `원격 ${kit.plain(b.name, 61)}의 세션 ${kit.plain(s.id, 64)}, 에이전트가 붙인 이름 ${kit.plain(s.name)}`,
      children: [
        kit.RECORDING_ID.test(recording) && levels.includes("recording.read") && /* @__PURE__ */ jsx3(Button2, { color: "neutral", onClick: () => kit.go("recordings", recording, relay), children: "녹화 보기" }),
        kit.SESSION_ID.test(String(s.id)) && /* @__PURE__ */ jsx3(Button2, { color: "neutral", onClick: () => kit.go("remote", null, relay, String(s.id)), children: levels.includes("screen.view") ? "화면 보기" : "자세히" })
      ]
    }
  );
}
function RemoteGroups({ kit, groups, error }) {
  if (error) {
    return /* @__PURE__ */ jsx3(Alert, { color: "danger", className: "error", children: error });
  }
  return groups.map(({ b, got }) => /* @__PURE__ */ jsxs2("section", { className: "remote-group", "data-remote": String(b.browser), children: [
    /* @__PURE__ */ jsx3(ViewTitle, { children: `원격 · ${kit.plain(b.name, 61)}${got.sessions ? ` ${got.sessions.length}` : ""}` }),
    /* @__PURE__ */ jsx3(Text2, { as: "p", color: "muted", children: kit.presenceLine(b) }),
    got.error ? /* @__PURE__ */ jsx3(Alert, { color: "danger", className: "error", children: `읽지 못했습니다: ${kit.errorWithMessage(got.error)}` }) : got.sessions.map((s) => /* @__PURE__ */ jsx3(RemoteSession, { kit, b, s }, s.id)),
    got.sessions && !got.sessions.length && /* @__PURE__ */ jsx3(Text2, { as: "p", color: "muted", children: "이 기기가 연 원격 세션이 없습니다" })
  ] }, String(b.browser)));
}
function History({ kit, decisions, error }) {
  return /* @__PURE__ */ jsxs2(Fragment, { children: [
    /* @__PURE__ */ jsx3(ViewTitle, { children: "지난 결정" }),
    error ? /* @__PURE__ */ jsx3(Failed, { text: error, again: () => kit.render() }) : !decisions ? /* @__PURE__ */ jsx3(Loading, {}) : !decisions.length ? /* @__PURE__ */ jsx3(Card2, { children: /* @__PURE__ */ jsx3(EmptyState, { size: "sm", title: "아직 지난 결정이 없습니다" }) }) : /* @__PURE__ */ jsxs2(Table, { "aria-label": "지난 결정", narrow: "stack", className: "history", children: [
      /* @__PURE__ */ jsxs2(TableHeader, { children: [
        /* @__PURE__ */ jsx3(Column, { isRowHeader: true, children: "시각" }),
        /* @__PURE__ */ jsx3(Column, { children: "세션" }),
        /* @__PURE__ */ jsx3(Column, { children: "명령" }),
        /* @__PURE__ */ jsx3(Column, { children: "결과" }),
        /* @__PURE__ */ jsx3(Column, { children: "누가" }),
        /* @__PURE__ */ jsx3(Column, { children: "녹화" })
      ] }),
      /* @__PURE__ */ jsx3(TableBody, { children: decisions.map((d, i) => /* @__PURE__ */ jsxs2(Row, { id: i, children: [
        /* @__PURE__ */ jsx3(Cell, { nowrap: true, children: kit.clock(d.ts) }),
        /* @__PURE__ */ jsx3(Cell, { children: `${kit.plain(d.sessionId, 64)} «${kit.plain(d.sessionName, 30)}»` }),
        /* @__PURE__ */ jsx3(Cell, { children: kit.plain(d.command, 30) }),
        /* @__PURE__ */ jsx3(Cell, { children: kit.word(kit.OUTCOME_WORD, d.outcome, 30) }),
        /* @__PURE__ */ jsx3(Cell, { children: d.by ? kit.word(kit.BY_WORD, d.by, 20) : "-" }),
        /* @__PURE__ */ jsx3(Cell, { label: "", children: /* @__PURE__ */ jsx3(Button2, { size: "sm", color: "neutral", onClick: () => kit.go("recordings", d.recordingId), children: "녹화로" }) })
      ] }, i)) })
    ] })
  ] });
}
var FILTERS = [
  ["all", "전체"],
  ["failed", "실패만"],
  ["kept", "keep만"]
];
function Recordings({
  kit,
  data,
  pick
}) {
  const { browsers, browser, recordings } = data;
  const [text, setText] = useState3(data.text);
  const field = useRef2(null);
  const search = (t) => {
    setText(t);
    pick({ text: t });
  };
  const q = text.trim().toLowerCase();
  const shown = recordings.filter(
    (r) => !q || `${r.sessionName} ${r.sessionId} ${r.recordingId}`.toLowerCase().includes(q)
  );
  const where = browser === "local" ? "" : ` (원격 ${browsers.find(([b]) => b === browser)?.[1]}, 원격에 남음)`;
  return /* @__PURE__ */ jsxs2(Fragment, { children: [
    /* @__PURE__ */ jsx3(ViewTitle, { children: "기록" }),
    /* @__PURE__ */ jsxs2("div", { className: "pilot-tools", children: [
      browsers.length > 1 && /* @__PURE__ */ jsx3(Field, { label: "브라우저", children: /* @__PURE__ */ jsx3(NativeSelect, { value: browser, onChange: (e) => pick({ browser: e.target.value }), children: browsers.map(([b, name]) => /* @__PURE__ */ jsx3("option", { value: b, children: name }, b)) }) }),
      /* @__PURE__ */ jsx3(SegmentedControl, { "aria-label": "거르기", value: data.filter, onChange: (f) => pick({ filter: String(f) }), children: FILTERS.map(([f, w]) => /* @__PURE__ */ jsx3(Segment, { value: f, children: w }, f)) }),
      /* @__PURE__ */ jsx3(
        SearchInput,
        {
          ref: field,
          className: "pilot-search",
          "aria-label": "세션 이름·ID로 거르기",
          placeholder: "세션 이름·ID로 거르기",
          defaultValue: data.text,
          onInput: (e) => search(e.currentTarget.value),
          onClear: () => {
            field.current.value = "";
            search("");
          }
        }
      )
    ] }),
    /* @__PURE__ */ jsx3(Card2, { children: /* @__PURE__ */ jsx3(
      List,
      {
        divider: true,
        wrap: true,
        className: "recordings",
        emptyState: /* @__PURE__ */ jsx3(EmptyState, { size: "sm", title: "녹화 없음", children: q || data.filter !== "all" ? "거르기를 바꾸면 더 보일 수 있습니다." : void 0 }),
        children: shown.length ? shown.map((r) => {
          const id = String(r.recordingId);
          return /* @__PURE__ */ jsx3(
            ListItem,
            {
              "data-recording": id,
              "data-browser": browser,
              title: /* @__PURE__ */ jsxs2(Fragment, { children: [
                /* @__PURE__ */ jsx3("span", { className: "id", children: kit.plain(r.sessionId, 64) }),
                ` · ${kit.clock(r.startedAt)}`
              ] }),
              onClick: () => {
                if (kit.RECORDING_ID.test(id)) kit.go("recordings", id, browser);
              },
              action: /* @__PURE__ */ jsxs2("span", { className: "pilot-badges", children: [
                r.running && /* @__PURE__ */ jsx3(Badge, { color: "info", children: "진행 중" }),
                r.keep && /* @__PURE__ */ jsx3(Badge, { color: "primary", children: "keep" })
              ] }),
              children: `«${kit.plain(r.sessionName, 40)}» · 명령 ${kit.plain(r.commands, 12)} · 실패 ${kit.plain(r.failed, 12)} · 거부 ${kit.plain(r.denied, 12)} · 사람 개입 ${kit.plain(r.human, 12)} · ${kit.word(kit.SCREEN_WORD, r.screen, 20)} · ${kit.bytes(r.totalBytes)}`
            },
            id
          );
        }) : null
      }
    ) }),
    /* @__PURE__ */ jsx3(Text2, { as: "p", color: "muted", children: `저장 공간 ${kit.bytes(data.totalBytes)} (keep ${kit.bytes(data.keptBytes)})${where}` })
  ] });
}

// src/part.tsx
import { Alert as Alert2, Heading as Heading3 } from "./ui_vendor.js";
import { createContext as createContext2, useRef as useRef3, useState as useState4 } from "./ui_vendor.js";
import { Fragment as Fragment2, jsx as jsx4, jsxs as jsxs3 } from "./ui_vendor.js";
var EditedContext = createContext2({ current: false });
function Part({
  read,
  nth,
  children,
  wrap = (x) => x
}) {
  const edited = useRef3(false);
  const text = JSON.stringify(read);
  const [shown, setShown] = useState4({ nth, text, key: 0, lost: false });
  if (shown.nth !== nth) {
    const stays = edited.current && shown.text === text;
    const lost = edited.current && !stays;
    if (!stays) edited.current = false;
    setShown({ nth, text, key: stays ? shown.key : shown.key + 1, lost });
  }
  return /* @__PURE__ */ jsxs3(Fragment2, { children: [
    shown.lost && wrap(
      /* @__PURE__ */ jsx4(Alert2, { color: "warn", live: "polite", children: "이 부분은 다른 곳에서 바뀌어 새 값으로 다시 보입니다. 고치던 것은 저장되지 않았습니다." })
    ),
    /* @__PURE__ */ jsx4(EditedContext, { value: edited, children }, shown.key)
  ] });
}
function Title({ level, children }) {
  return /* @__PURE__ */ jsx4(Heading3, { level, size: level === 2 ? "sm" : "title", children });
}

// src/devices.tsx
import { Fragment as Fragment3, jsx as jsx5, jsxs as jsxs4 } from "./ui_vendor.js";
var inList = (line) => /* @__PURE__ */ jsx5(ListItem2, { title: line });
function useRow(kit, data, editing) {
  const { ref, ready, steady } = useSteady(kit);
  const edited = useContext2(EditedContext);
  useLayoutEffect2(() => {
    edited.current = editing;
    const set = ref.current.dataset;
    Object.assign(set, data, { ready: String(ready) });
    if (editing) set.dirty = "true";
    else delete set.dirty;
  });
  return {
    steady,
    rootRef: ref,
    // The change was made: what is read next replaces the row.
    done: () => {
      edited.current = false;
      void kit.render();
    }
  };
}
function MemberRow({ kit, m, account }) {
  const { plain } = kit;
  const [naming, setNaming] = useState5(false);
  const [armed, setArmed] = useState5(false);
  const armedAt = useRef4(0);
  const field = useRef4(null);
  const { steady, rootRef, done } = useRow(kit, { member: plain(m.id, 18) }, naming);
  useEffect2(() => {
    if (!armed) return;
    const t = setTimeout(() => setArmed(false), kit.ARMED_MS);
    return () => clearTimeout(t);
  }, [armed, kit]);
  useEffect2(() => {
    if (naming) field.current?.focus();
  }, [naming]);
  const me = m.id === account.me;
  const by = account.members.find((x) => x.id === m.addedBy);
  const added = m.addedBy ? `${by ? plain(by.name, 64) : plain(m.addedBy, 18)} (${(m.addedSeq || 0) | 0}번 항목)` : "처음 기기";
  const kind = m.kind === "relay" ? "릴레이" : m.kind === "device" ? "기기" : plain(m.kind, 10);
  const mayChange = m.alive && account.manages.length > 0 && kit.MEMBER_ID.test(String(m.id));
  const shown = String(m.name ?? "");
  const asLogged = !shown.includes("\\") && !shown.endsWith("…") && plain(shown, 64) === shown;
  const rename = () => {
    const name = field.current.value.trim();
    if (!name || [...name].length > 64) {
      kit.say("이름은 1~64자입니다", true);
      return;
    }
    kit.change("account.rename", { member: m.id, name }, done);
  };
  const remove = () => {
    const now = performance.now();
    if (!armed) {
      armedAt.current = now;
      setArmed(true);
    } else if (now - armedAt.current >= 600) {
      setArmed(false);
      kit.change("account.remove", { member: m.id }, done);
    }
  };
  return /* @__PURE__ */ jsx5(SteadyPart, { value: steady, children: /* @__PURE__ */ jsxs4(
    ListItem2,
    {
      rootRef,
      title: /* @__PURE__ */ jsxs4("span", { className: "pilot-held", children: [
        /* @__PURE__ */ jsx5("span", { className: "name", children: plain(m.name, 64) + (me ? " (이 기기)" : "") }),
        /* @__PURE__ */ jsx5(Badge2, { children: kind }),
        !m.alive && /* @__PURE__ */ jsx5(Badge2, { color: "danger", children: "폐기됨" })
      ] }),
      action: mayChange && !naming ? /* @__PURE__ */ jsxs4(Fragment3, { children: [
        /* @__PURE__ */ jsx5(SteadyButton, { size: "sm", change: "rename-open", onPress: () => setNaming(true), children: "이름 바꾸기" }),
        !me && /* @__PURE__ */ jsx5(SteadyButton, { size: "sm", danger: true, change: "remove", armed, onPress: remove, children: armed ? "정말 폐기 (한 번 더 누르기)" : "폐기" })
      ] }) : void 0,
      footer: naming ? /* @__PURE__ */ jsxs4("div", { className: "pilot-row-actions", children: [
        /* @__PURE__ */ jsx5(Field2, { label: `${plain(m.name, 64)}의 새 이름`, children: /* @__PURE__ */ jsx5(
          TextInput,
          {
            ref: field,
            maxLength: 64,
            defaultValue: asLogged ? shown : "",
            placeholder: asLogged ? void 0 : `새 이름 (지금: ${plain(shown, 64)})`
          }
        ) }),
        /* @__PURE__ */ jsx5(SteadyButton, { primary: true, change: "rename", onPress: rename, children: "이름 저장" }),
        /* @__PURE__ */ jsx5(Button3, { color: "neutral", onClick: () => setNaming(false), children: "취소" })
      ] }) : armed ? /* @__PURE__ */ jsx5(Text3, { as: "p", color: "danger", weight: "semibold", className: "warn", children: `폐기하면 ${plain(m.name, 64)}은(는) 계정에서 빠지고 계정 키의 세대가 바뀝니다. 되돌릴 수 없습니다(다시 넣으려면 새로 짝짓기).` }) : void 0,
      children: [
        /* @__PURE__ */ jsx5("span", { className: "id", children: plain(m.id, 18) }),
        ` · ${plain(m.os, 20)} · 더한 기기: ${added}`
      ]
    }
  ) });
}
function GrantRow({ kit, relay, device, held, account }) {
  const { plain, LEVEL_WORD } = kit;
  const manages = account.manages.includes(relay.id);
  const mine = device.id === account.me;
  const missing = manages ? kit.LEVELS.filter((l) => !held.includes(l)) : [];
  const [picked, setPicked] = useState5(null);
  const select = useRef4(null);
  const { steady, rootRef, done } = useRow(kit, { relay: relay.id, device: device.id }, picked !== null);
  const danger = kit.LEVEL_DANGER[picked ?? missing[0] ?? ""];
  const params = (level) => ({ relay: relay.id, device: device.id, levels: [level] });
  const wordOf = (l) => kit.word(LEVEL_WORD, l, 30);
  return /* @__PURE__ */ jsx5(SteadyPart, { value: steady, children: /* @__PURE__ */ jsx5(
    ListItem2,
    {
      rootRef,
      title: plain(device.name, 64) + (mine ? " (이 기기)" : ""),
      footer: /* @__PURE__ */ jsxs4("div", { className: "pilot-stack", children: [
        /* @__PURE__ */ jsxs4("div", { className: "pilot-row-actions held", children: [
          held.map((l) => /* @__PURE__ */ jsxs4("span", { className: "pilot-held", "data-level": l, children: [
            /* @__PURE__ */ jsx5(Badge2, { children: wordOf(l) }),
            (manages || mine) && /* @__PURE__ */ jsx5(
              SteadyButton,
              {
                size: "sm",
                danger: true,
                change: "ungrant",
                label: `${plain(device.name, 64)}의 ${plain(relay.name, 64)} ${wordOf(l)} 권한 빼기`,
                onPress: () => kit.change("account.ungrant", params(l), done),
                children: "빼기"
              }
            )
          ] }, l)),
          !held.length && /* @__PURE__ */ jsx5(Text3, { color: "muted", children: "권한 없음" })
        ] }),
        missing.length > 0 && /* @__PURE__ */ jsxs4(Fragment3, { children: [
          /* @__PURE__ */ jsxs4("div", { className: "pilot-row-actions", children: [
            /* @__PURE__ */ jsx5(
              NativeSelect2,
              {
                ref: select,
                "aria-label": `${plain(device.name, 64)}에게 줄 ${plain(relay.name, 64)} 권한`,
                onChange: (e) => setPicked(e.target.value),
                children: missing.map((l) => /* @__PURE__ */ jsx5("option", { value: l, children: wordOf(l) }, l))
              }
            ),
            /* @__PURE__ */ jsx5(
              SteadyButton,
              {
                danger: !!danger,
                change: "grant",
                onPress: () => kit.change("account.grant", params(select.current.value), done),
                children: "권한 주기"
              }
            )
          ] }),
          /* @__PURE__ */ jsx5(Text3, { as: "p", color: "danger", weight: "semibold", className: "warn", hidden: !danger, children: danger || "" })
        ] })
      ] })
    }
  ) });
}
function Presence({ kit, account }) {
  const { presence } = account;
  return /* @__PURE__ */ jsxs4("section", { className: "presence pilot-stack", children: [
    /* @__PURE__ */ jsx5(Title, { level: 3, children: "릴레이 접속 (서버가 본 것)" }),
    Array.isArray(presence) ? /* @__PURE__ */ jsxs4(Fragment3, { children: [
      /* @__PURE__ */ jsx5(DescriptionList2, { children: account.relays.map((r) => {
        const p = presence.find((x) => x.relay === r.id);
        return /* @__PURE__ */ jsx5(DescriptionItem2, { term: /* @__PURE__ */ jsx5("span", { className: "pilot-term", children: kit.plain(r.name, 64) }), children: p ? `${p.online ? "접속" : "끊김"} · 마지막 ${kit.clock(p.lastSeen)} · 판 ${kit.plain(p.version, 40)}` : "서버가 말하지 않음" }, r.id);
      }) }),
      /* @__PURE__ */ jsx5(Text3, { as: "p", color: "muted", children: "접속 상태와 판은 서버의 말입니다. 구성원과 권한은 이 기기가 검증한 기록입니다." })
    ] }) : /* @__PURE__ */ jsx5(Text3, { as: "p", color: "muted", children: "서버에 물을 수 없었습니다" })
  ] });
}
function Audit({ kit, relay }) {
  const [lines, setLines] = useState5(null);
  const show = () => {
    kit.request("account.audit", { browser: relay.id, limit: 100 }).then((r) => {
      const events = r?.events;
      setLines((Array.isArray(events) ? events : []).map(kit.auditLine));
    }).catch((e) => kit.say(`감사를 읽지 못했습니다: ${kit.errorWithMessage(e)}`, true));
  };
  return /* @__PURE__ */ jsxs4("div", { className: "audit pilot-stack", "data-relay": relay.id, children: [
    /* @__PURE__ */ jsx5("div", { children: /* @__PURE__ */ jsx5(Button3, { color: "neutral", "data-audit": relay.id, onClick: show, children: `감사 보기: ${kit.plain(relay.name, 64)}` }) }),
    lines && !lines.length && /* @__PURE__ */ jsx5(Text3, { color: "muted", children: "없음" }),
    !!lines?.length && /* @__PURE__ */ jsx5(Card3, { children: /* @__PURE__ */ jsx5(CardBody3, { children: /* @__PURE__ */ jsx5("ol", { className: "audit-lines pilot-mono", children: lines.map((line, i) => /* @__PURE__ */ jsx5("li", { children: /* @__PURE__ */ jsx5(Text3, { children: line }) }, i)) }) }) })
  ] });
}
function Devices({ kit, account, nth }) {
  if (!account) {
    return /* @__PURE__ */ jsxs4(Fragment3, { children: [
      /* @__PURE__ */ jsx5(ViewTitle, { children: "기기" }),
      /* @__PURE__ */ jsx5(Card3, { children: /* @__PURE__ */ jsx5(EmptyState2, { title: "이 기기는 Pegboard 계정에 없습니다", children: "터미널에서 pegboard login 뒤 Pegboard를 다시 띄우면 보입니다." }) })
    ] });
  }
  const { me, manages, members, relays, devices } = account;
  const audits = relays.filter((r) => manages.includes(r.id));
  return /* @__PURE__ */ jsxs4("div", { className: "pilot-settings", children: [
    /* @__PURE__ */ jsxs4("section", { className: "pilot-part", children: [
      /* @__PURE__ */ jsx5(ViewTitle, { children: "기기" }),
      /* @__PURE__ */ jsx5(Text3, { as: "p", color: "muted", children: "구성원과 권한은 이 기기가 검증한 계정 기록에서 읽었습니다." }),
      /* @__PURE__ */ jsx5(Card3, { children: /* @__PURE__ */ jsx5(List2, { divider: true, wrap: true, className: "members", "aria-label": "구성원", children: members.map((m) => /* @__PURE__ */ jsx5(Part, { read: [m, me, manages], nth, wrap: inList, children: /* @__PURE__ */ jsx5(MemberRow, { kit, m, account }) }, m.id)) }) })
    ] }),
    /* @__PURE__ */ jsxs4("section", { className: "pilot-part", children: [
      /* @__PURE__ */ jsx5(Title, { level: 3, children: "권한" }),
      !manages.length && /* @__PURE__ */ jsx5(Alert3, { color: "info", children: "권한을 주거나 빼려면 그 릴레이의 관리(manage) 권한이 있어야 합니다." }),
      relays.map((r) => /* @__PURE__ */ jsxs4("div", { className: "pilot-stack", children: [
        /* @__PURE__ */ jsx5(Text3, { as: "p", weight: "semibold", children: `릴레이 ${kit.plain(r.name, 64)}` }),
        /* @__PURE__ */ jsx5(Card3, { children: /* @__PURE__ */ jsx5(List2, { divider: true, wrap: true, "aria-label": `릴레이 ${kit.plain(r.name, 64)}의 권한`, children: devices.map((d) => {
          const g = account.grants.find((x) => x.relay === r.id && x.device === d.id);
          const held = Array.isArray(g?.levels) ? g.levels.map(String) : [];
          return /* @__PURE__ */ jsx5(Part, { read: [held, r.name, d.name, me, manages], nth, wrap: inList, children: /* @__PURE__ */ jsx5(GrantRow, { kit, relay: r, device: d, held, account }) }, d.id);
        }) }) })
      ] }, r.id))
    ] }),
    /* @__PURE__ */ jsx5(Presence, { kit, account }),
    audits.length > 0 && /* @__PURE__ */ jsxs4("section", { className: "pilot-part", children: [
      /* @__PURE__ */ jsx5(Title, { level: 3, children: "릴레이 감사" }),
      audits.map((r) => /* @__PURE__ */ jsx5(Audit, { kit, relay: r }, r.id))
    ] }),
    /* @__PURE__ */ jsxs4("section", { className: "pilot-part", children: [
      /* @__PURE__ */ jsx5(Title, { level: 3, children: "새 기기" }),
      /* @__PURE__ */ jsx5(Text3, { as: "p", children: "새 기기에서 pegboard login 을 하면 짝짓기 코드가 나옵니다. 이 기기의 터미널에서 pegboard approve <코드> 로 승인하세요. 이 화면에서는 승인하지 않습니다." })
    ] })
  ] });
}

// src/remote.tsx
import { Alert as Alert4, Button as Button4, Text as Text4 } from "./ui_vendor.js";
import { Fragment as Fragment4, jsx as jsx6, jsxs as jsxs5 } from "./ui_vendor.js";
function RemoteHead({ kit, shown }) {
  const { b, sessionId } = shown;
  return /* @__PURE__ */ jsxs5(Fragment4, { children: [
    /* @__PURE__ */ jsx6("div", { children: /* @__PURE__ */ jsx6(Button4, { color: "neutral", onClick: () => kit.go("now"), children: "← 지금" }) }),
    /* @__PURE__ */ jsx6(ViewTitle, { children: b ? `원격 · ${kit.plain(b.name, 61)} · ${kit.plain(sessionId, 64)}` : "원격" }),
    b && !shown.error && /* @__PURE__ */ jsx6(Text4, { as: "p", color: "muted", children: kit.presenceLine(b) })
  ] });
}
function RemoteRest({ kit, shown }) {
  const { b, session, error } = shown;
  if (!b) return /* @__PURE__ */ jsx6(Alert4, { color: "info", children: "이 릴레이는 계정에 없습니다" });
  if (error) {
    return /* @__PURE__ */ jsx6(
      Alert4,
      {
        color: "danger",
        className: "error",
        action: /* @__PURE__ */ jsx6(Button4, { size: "sm", color: "neutral", onClick: () => void kit.render(), children: "다시 시도" }),
        children: `읽지 못했습니다: ${kit.errorWithMessage(error)}`
      }
    );
  }
  if (!session) return /* @__PURE__ */ jsx6(Alert4, { color: "info", children: "이 세션은 끝났거나 없습니다" });
  return /* @__PURE__ */ jsx6(RemoteSession, { kit, b, s: session });
}

// src/settings.tsx
import {
  Alert as Alert5,
  Button as Button5,
  Card as Card4,
  CardBody as CardBody4,
  Checkbox,
  CheckboxGroup,
  DescriptionItem as DescriptionItem3,
  DescriptionList as DescriptionList3,
  Field as Field3,
  List as List3,
  ListItem as ListItem3,
  SettingsGroup,
  SettingsRow,
  Text as Text5,
  TextInput as TextInput2
} from "./ui_vendor.js";
import { useContext as useContext3, useRef as useRef5, useState as useState6 } from "./ui_vendor.js";
import { Fragment as Fragment5, jsx as jsx7, jsxs as jsxs6 } from "./ui_vendor.js";
function useDirty() {
  const edited = useContext3(EditedContext);
  const [dirty, setDirty] = useState6(false);
  const touch = () => {
    setDirty(true);
    edited.current = true;
  };
  return {
    touch,
    // What was here is saved, or no longer what the daemon has: the next read replaces it.
    settle: () => {
      edited.current = false;
    },
    marks: { "data-dirty": dirty ? "true" : void 0, onInput: touch, onChange: touch }
  };
}
function NumberRow({
  label,
  description,
  value,
  step,
  ref
}) {
  return /* @__PURE__ */ jsx7(SettingsRow, { label, description, children: /* @__PURE__ */ jsx7(TextInput2, { type: "number", step, defaultValue: value ?? "", ref }) });
}
function Checks({
  label,
  all,
  words,
  value,
  onChange
}) {
  return /* @__PURE__ */ jsx7(Field3, { label, children: /* @__PURE__ */ jsx7(
    CheckboxGroup,
    {
      orientation: "horizontal",
      value,
      onChange: (v) => onChange(all.filter((x) => v.includes(x))),
      children: all.map((name) => /* @__PURE__ */ jsx7(Checkbox, { value: name, children: words[name] || name }, name))
    }
  ) });
}
function Domains({
  kit,
  label,
  add,
  domains,
  onChange
}) {
  const field = useRef5(null);
  const put = () => {
    const d = field.current.value.trim().toLowerCase();
    if (d && !domains.includes(d)) onChange([...domains, d]);
    field.current.value = "";
  };
  return /* @__PURE__ */ jsxs6(SettingsGroup, { title: /* @__PURE__ */ jsx7(Title, { level: 3, children: "화면을 기록하지 않는 도메인" }), children: [
    domains.length > 0 && /* @__PURE__ */ jsx7(List3, { divider: true, wrap: true, children: domains.map((d, i) => /* @__PURE__ */ jsx7(
      ListItem3,
      {
        title: kit.plain(d, 253),
        action: /* @__PURE__ */ jsx7(
          Button5,
          {
            size: "sm",
            color: "neutral",
            "aria-label": `${kit.plain(d, 253)} 빼기`,
            onClick: () => {
              onChange(domains.filter((_, j) => j !== i));
              field.current.focus();
            },
            children: "빼기"
          }
        )
      },
      `${i} ${d}`
    )) }),
    /* @__PURE__ */ jsxs6("div", { className: "pilot-add", children: [
      /* @__PURE__ */ jsx7(TextInput2, { ref: field, placeholder: "bank.example", "aria-label": label }),
      /* @__PURE__ */ jsx7(Button5, { color: "neutral", onClick: put, children: add })
    ] })
  ] });
}
var own = (list, all) => all.filter((x) => (list || []).includes(x));
var both = (set, touch) => (v) => {
  set(v);
  touch();
};
function usePolicy(kit, p, prefix, touch) {
  const [deny, setDeny] = useState6(() => own(p.deny, kit.ALL_CLASSES));
  const [never, setNever] = useState6(() => own(p.neverSkipConfirm, kit.CONFIRM_CLASSES));
  const [flags, setFlags] = useState6(() => kit.POLICY_FLAGS.map(([k]) => k).filter((k) => p[k]));
  return {
    fields: /* @__PURE__ */ jsxs6(Fragment5, { children: [
      /* @__PURE__ */ jsx7(
        Checks,
        {
          label: `${prefix}언제나 거부할 명령`,
          all: kit.ALL_CLASSES,
          words: kit.CLASS_WORD,
          value: deny,
          onChange: both(setDeny, touch)
        }
      ),
      /* @__PURE__ */ jsx7(
        Checks,
        {
          label: `${prefix}--allow로도 묻기를 건너뛰지 않을 명령`,
          all: kit.CONFIRM_CLASSES,
          words: kit.CLASS_WORD,
          value: never,
          onChange: both(setNever, touch)
        }
      ),
      /* @__PURE__ */ jsx7(
        Checks,
        {
          label: `${prefix}모든 세션에 거는 제한`,
          all: kit.POLICY_FLAGS.map(([k]) => k),
          words: Object.fromEntries(kit.POLICY_FLAGS),
          value: flags,
          onChange: both(setFlags, touch)
        }
      )
    ] }),
    value: () => ({
      deny,
      neverSkipConfirm: never,
      ...Object.fromEntries(kit.POLICY_FLAGS.map(([k]) => [k, flags.includes(k)]))
    })
  };
}
function DeviceRecording({ kit, s }) {
  const rec = s.recording || {};
  const { marks, touch, settle } = useDirty();
  const [domains, setDomains] = useState6(() => [...rec.screenOffDomains || []]);
  const days = useRef5(null);
  const total = useRef5(null);
  const each = useRef5(null);
  const save = () => {
    kit.request("settings.set", {
      recording: {
        maxAgeDays: Number(days.current.value),
        maxTotalGb: Number(total.current.value),
        maxPerRecordingGb: Number(each.current.value),
        screenOffDomains: domains
      },
      expectedVersion: s.version
    }).then(() => {
      settle();
      kit.say("저장했습니다");
      kit.render();
    }).catch((e) => {
      if (e && e.code === "conflict") {
        settle();
        kit.say("다른 곳에서 설정이 바뀌었습니다. 다시 읽었으니 확인하고 다시 저장하세요.", true);
        kit.render();
      } else {
        kit.say(
          `저장하지 못했습니다: ${kit.errorText(e)}${e && e.message ? ` — ${kit.plain(e.message, 200)}` : ""}`,
          true
        );
      }
    });
  };
  return /* @__PURE__ */ jsxs6("div", { className: "pilot-part", ...marks, children: [
    /* @__PURE__ */ jsxs6(SettingsGroup, { title: /* @__PURE__ */ jsx7(Title, { level: 3, children: "녹화" }), children: [
      /* @__PURE__ */ jsx7(NumberRow, { label: "보존 일수", value: rec.maxAgeDays, step: "1", ref: days }),
      /* @__PURE__ */ jsx7(NumberRow, { label: "전체 GB", value: rec.maxTotalGb, step: "0.1", ref: total }),
      /* @__PURE__ */ jsx7(NumberRow, { label: "녹화 하나 GB", value: rec.maxPerRecordingGb, step: "0.1", ref: each })
    ] }),
    /* @__PURE__ */ jsx7(
      Domains,
      {
        kit,
        label: "더할 도메인",
        add: "더하기",
        domains,
        onChange: both(setDomains, touch)
      }
    ),
    /* @__PURE__ */ jsx7(Text5, { as: "p", color: "muted", children: "도메인을 더하거나 보존 일수·용량을 줄이면 바로 적용됩니다. 도메인을 빼면 그 탭이 다음 페이지로 갈 때부터, 녹화 하나 GB는 다음 녹화부터 적용됩니다." }),
    s.fileMatches === false && /* @__PURE__ */ jsx7(Alert5, { color: "warn", children: "config.toml이 손으로 고쳐져 지금 적용된 값과 다릅니다. 저장하면 이 값이 적용됩니다." }),
    /* @__PURE__ */ jsx7("div", { className: "pilot-actions", children: /* @__PURE__ */ jsx7(Button5, { id: "save", onClick: save, children: "저장" }) })
  ] });
}
function LocalPolicy({ kit, lp }) {
  const p = lp.policy;
  const { ref, ready, steady } = useSteady(kit);
  const { marks, touch, settle } = useDirty();
  const policy = usePolicy(kit, p, "", touch);
  const [extras, setExtras] = useState6(() => own(p.forbidRecordExtras, kit.EXTRAS));
  const save = () => {
    kit.request("policy.local.set", {
      policy: { ...policy.value(), forbidRecordExtras: extras },
      expectedVersion: lp.version
    }).then(() => {
      settle();
      kit.say("저장했습니다");
      kit.render();
    }).catch((e) => {
      if (e && e.code === "conflict") settle();
      kit.saveError(e, "정책");
    });
  };
  return /* @__PURE__ */ jsxs6("section", { ref, className: "local-policy pilot-part", "data-ready": ready ? "true" : "false", ...marks, children: [
    /* @__PURE__ */ jsx7(Title, { level: 3, children: "이 기기의 정책" }),
    /* @__PURE__ */ jsx7(Card4, { children: /* @__PURE__ */ jsxs6(CardBody4, { className: "pilot-fields", children: [
      policy.fields,
      /* @__PURE__ */ jsx7(
        Checks,
        {
          label: "녹화에 남기지 않을 것",
          all: kit.EXTRAS,
          words: kit.EXTRA_WORD,
          value: extras,
          onChange: both(setExtras, touch)
        }
      )
    ] }) }),
    /* @__PURE__ */ jsx7(Text5, { as: "p", color: "muted", children: "조이는 바뀜은 열린 세션에 바로, 푸는 바뀜은 열린 세션이 모두 닫힌 뒤 적용됩니다." }),
    /* @__PURE__ */ jsx7(SteadyPart, { value: steady, children: /* @__PURE__ */ jsx7("div", { className: "pilot-actions", children: /* @__PURE__ */ jsx7(SteadyButton, { id: "save-local-policy", primary: true, onPress: save, children: "이 기기 정책 저장" }) }) })
  ] });
}
function DeviceInfo({ kit, data: { s, o } }) {
  const st = o.storage || {};
  const status = s.status || {};
  return /* @__PURE__ */ jsxs6(Fragment5, { children: [
    /* @__PURE__ */ jsxs6("section", { className: "storage pilot-part", children: [
      /* @__PURE__ */ jsx7(Title, { level: 3, children: "저장 공간" }),
      /* @__PURE__ */ jsxs6(DescriptionList3, { children: [
        /* @__PURE__ */ jsx7(DescriptionItem3, { term: "전체", children: kit.bytes(st.totalBytes) }),
        /* @__PURE__ */ jsx7(DescriptionItem3, { term: "keep", children: kit.bytes(st.keptBytes) })
      ] }),
      /* @__PURE__ */ jsx7(Text5, { as: "p", color: "muted", children: "지금 정리하려면 터미널에서 pegboard recording prune" })
    ] }),
    /* @__PURE__ */ jsxs6("section", { className: "policy pilot-part", children: [
      /* @__PURE__ */ jsx7(Title, { level: 3, children: "기본 정책 (읽기 전용)" }),
      /* @__PURE__ */ jsx7(DescriptionList3, { children: Object.entries(s.classDefaults || {}).map(([c, v]) => /* @__PURE__ */ jsx7(DescriptionItem3, { term: kit.classWord(c), children: kit.word(kit.VERDICT_WORD, v, 20) }, c)) }),
      /* @__PURE__ */ jsx7(Text5, { as: "p", color: "muted", children: "세션마다의 정책은 세션을 만들 때(CLI, MCP 옵션) 정해집니다." })
    ] }),
    /* @__PURE__ */ jsxs6("section", { className: "daemon pilot-part", children: [
      /* @__PURE__ */ jsx7(Title, { level: 3, children: "데몬" }),
      /* @__PURE__ */ jsxs6(DescriptionList3, { children: [
        /* @__PURE__ */ jsx7(DescriptionItem3, { term: "판", children: kit.plain(status.version || "-", 40) }),
        /* @__PURE__ */ jsx7(DescriptionItem3, { term: "브라우저", children: kit.plain(status.chromeVersion || "-", 60) }),
        /* @__PURE__ */ jsx7(DescriptionItem3, { term: "세션", children: kit.plain(status.sessions || 0, 20) })
      ] })
    ] })
  ] });
}
var SYNC_ABOUT = "계정의 모든 기기와 릴레이에 적용됩니다. 각 머신의 로컬 설정보다 넓어지지 않습니다. 저장하면 Pegboard 확인 창이 뜹니다.";
function SyncForm({ kit, remote, got }) {
  const current = got.settings || {};
  const version = got.version ?? null;
  const rec = current.recording || {};
  const browsers = remote.browsers || [];
  const ids = [
    .../* @__PURE__ */ new Set([...browsers.map((b) => String(b.browser)), ...Object.keys(current.relays || {})])
  ].filter((id) => kit.RELAY_ID.test(id));
  const nameOf = (id) => {
    const b = browsers.find((x) => String(x.browser) === id);
    return b ? kit.plain(b.name, 61) : id;
  };
  const { ref, ready, steady } = useSteady(kit);
  const { marks, touch, settle } = useDirty();
  const policy = usePolicy(kit, current.policy || {}, "모든 기기: ", touch);
  const days = useRef5(null);
  const [domains, setDomains] = useState6(() => [...rec.screenOffDomains || []]);
  const [extras, setExtras] = useState6(() => own(rec.forbidRecordExtras, kit.EXTRAS));
  const [relays, setRelays] = useState6(
    () => Object.fromEntries(
      ids.map((id) => {
        const r = current.relays?.[id] || {};
        return [
          id,
          {
            profiles: Array.isArray(r.profiles) ? r.profiles.join(", ") : "",
            max: r.maxSessions == null ? "" : String(r.maxSessions),
            deny: own(r.deny, kit.ALL_CLASSES)
          }
        ];
      })
    )
  );
  const put = (id, change) => setRelays((all) => ({ ...all, [id]: { ...all[id], ...change } }));
  const save = () => {
    kit.say("Pegboard 확인 창에서 승인하세요");
    const list = (text) => text.split(",").map((x) => x.trim()).filter(Boolean);
    kit.request("settings.sync.set", {
      settings: {
        policy: policy.value(),
        recording: {
          maxAgeDays: days.current.value === "" ? null : Number(days.current.value),
          screenOffDomains: domains,
          forbidRecordExtras: extras
        },
        relays: Object.fromEntries(
          ids.map((id) => {
            const r = relays[id];
            const profiles = list(r.profiles);
            return [
              id,
              {
                profiles: profiles.length ? profiles : null,
                deny: r.deny,
                maxSessions: r.max === "" ? null : Number(r.max)
              }
            ];
          })
        )
      },
      basedOn: version
    }).then((r) => {
      const v = r?.version;
      settle();
      kit.say(`저장했습니다${v != null ? ` (${v}판)` : ""}`);
      kit.render();
    }).catch((e) => {
      if (e && e.code === "conflict") settle();
      kit.saveError(e, "모든 기기 설정", true);
    });
  };
  return /* @__PURE__ */ jsxs6(
    "section",
    {
      ref,
      className: "sync pilot-part",
      "data-scope": "all",
      "data-ready": ready ? "true" : "false",
      ...marks,
      children: [
        /* @__PURE__ */ jsx7(Title, { level: 2, children: "모든 기기" }),
        /* @__PURE__ */ jsx7(Text5, { as: "p", color: "muted", children: SYNC_ABOUT }),
        /* @__PURE__ */ jsx7(Text5, { as: "p", color: "muted", children: version === null ? "아직 동기화 설정이 없습니다" : `지금 ${version}판` }),
        got.behind && /* @__PURE__ */ jsx7(Alert5, { color: "danger", children: `이 기기가 새 판(${kit.plain(got.behind.version, 20)})을 받지 못해 ${kit.clock(got.behind.since)}부터 알던 설정을 쓰고 있습니다` }),
        /* @__PURE__ */ jsx7(Title, { level: 3, children: "정책" }),
        /* @__PURE__ */ jsx7(Card4, { children: /* @__PURE__ */ jsx7(CardBody4, { className: "pilot-fields", children: policy.fields }) }),
        /* @__PURE__ */ jsxs6(SettingsGroup, { title: /* @__PURE__ */ jsx7(Title, { level: 3, children: "녹화" }), children: [
          /* @__PURE__ */ jsx7(NumberRow, { label: "보존 일수", description: "비우면 없음", value: rec.maxAgeDays, step: "1", ref: days }),
          /* @__PURE__ */ jsx7("div", { className: "pilot-block", children: /* @__PURE__ */ jsx7(
            Checks,
            {
              label: "모든 기기: 녹화에 남기지 않을 것",
              all: kit.EXTRAS,
              words: kit.EXTRA_WORD,
              value: extras,
              onChange: both(setExtras, touch)
            }
          ) })
        ] }),
        /* @__PURE__ */ jsx7(
          Domains,
          {
            kit,
            label: "모든 기기: 더할 도메인",
            add: "도메인 더하기",
            domains,
            onChange: both(setDomains, touch)
          }
        ),
        ids.map((id) => /* @__PURE__ */ jsxs6(SettingsGroup, { "data-relay": id, title: /* @__PURE__ */ jsx7(Title, { level: 3, children: `릴레이 ${nameOf(id)}` }), children: [
          /* @__PURE__ */ jsx7(SettingsRow, { label: "pegboard 프로필", description: "쓸 수 있는 프로필(쉼표, 비우면 상한 그대로)", children: /* @__PURE__ */ jsx7(TextInput2, { value: relays[id].profiles, onChange: (e) => put(id, { profiles: e.target.value }) }) }),
          /* @__PURE__ */ jsx7(SettingsRow, { label: "세션 수 상한", description: "비우면 없음", children: /* @__PURE__ */ jsx7(
            TextInput2,
            {
              type: "number",
              step: "1",
              value: relays[id].max,
              onChange: (e) => put(id, { max: e.target.value })
            }
          ) }),
          /* @__PURE__ */ jsx7("div", { className: "pilot-block", children: /* @__PURE__ */ jsx7(
            Checks,
            {
              label: `${nameOf(id)}: 거부할 명령`,
              all: kit.ALL_CLASSES,
              words: kit.CLASS_WORD,
              value: relays[id].deny,
              onChange: both((deny) => put(id, { deny }), touch)
            }
          ) })
        ] }, id)),
        /* @__PURE__ */ jsx7(SteadyPart, { value: steady, children: /* @__PURE__ */ jsx7("div", { className: "pilot-actions", children: /* @__PURE__ */ jsx7(SteadyButton, { id: "save-sync", primary: true, onPress: save, children: "모든 기기에 저장" }) }) })
      ]
    }
  );
}
function Unread({ kit, children, again }) {
  const [reading, setReading] = useState6(false);
  const read = () => {
    setReading(true);
    again().catch((e) => kit.say(kit.errorWithMessage(e), true)).finally(() => setReading(false));
  };
  return /* @__PURE__ */ jsx7(
    Alert5,
    {
      color: "danger",
      action: /* @__PURE__ */ jsx7(Button5, { size: "sm", color: "neutral", loading: reading, onClick: read, children: "다시 시도" }),
      children
    }
  );
}
function useLatest(read) {
  const [own2, setOwn] = useState6(null);
  return [own2 && own2.read === read ? own2.value : read, (value) => setOwn({ read, value })];
}
function SyncSection({ kit, remote, sync }) {
  const [now, setNow] = useLatest(sync);
  if (!now) return null;
  if ("got" in now) return /* @__PURE__ */ jsx7(SyncForm, { kit, remote, got: now.got });
  return /* @__PURE__ */ jsxs6("section", { className: "sync pilot-part", "data-scope": "all", children: [
    /* @__PURE__ */ jsx7(Title, { level: 2, children: "모든 기기" }),
    /* @__PURE__ */ jsx7(Text5, { as: "p", color: "muted", children: SYNC_ABOUT }),
    /* @__PURE__ */ jsx7(
      Unread,
      {
        kit,
        again: async () => setNow({ got: await kit.request("settings.sync.get") }),
        children: `모든 기기 설정을 읽지 못했습니다: ${kit.errorWithMessage(now.error)}`
      }
    )
  ] });
}
function LocalPolicySection({ kit, lp }) {
  const [now, setNow] = useLatest(lp);
  if (now?.policy) return /* @__PURE__ */ jsx7(LocalPolicy, { kit, lp: now });
  return /* @__PURE__ */ jsxs6("section", { className: "local-policy pilot-part", children: [
    /* @__PURE__ */ jsx7(Title, { level: 3, children: "이 기기의 정책" }),
    /* @__PURE__ */ jsx7(
      Unread,
      {
        kit,
        again: async () => setNow(await kit.request("policy.local.get")),
        children: "이 기기의 정책을 읽지 못했습니다"
      }
    )
  ] });
}
function Settings({ kit, data, nth }) {
  const { s, lp, sync, remote } = data;
  return /* @__PURE__ */ jsxs6("div", { className: "pilot-settings", children: [
    /* @__PURE__ */ jsxs6("section", { className: "settings pilot-part", "data-scope": "device", children: [
      /* @__PURE__ */ jsx7(Title, { level: 2, children: "이 기기" }),
      /* @__PURE__ */ jsx7(Part, { read: [s.recording, s.fileMatches], nth, children: /* @__PURE__ */ jsx7(DeviceRecording, { kit, s }) }),
      /* @__PURE__ */ jsx7(Part, { read: lp && lp.policy, nth, children: /* @__PURE__ */ jsx7(LocalPolicySection, { kit, lp }) })
    ] }),
    /* @__PURE__ */ jsx7(DeviceInfo, { kit, data }),
    /* @__PURE__ */ jsx7(Part, { read: [remote, sync && "got" in sync ? { ...sync.got, version: null } : sync], nth, children: /* @__PURE__ */ jsx7(SyncSection, { kit, remote, sync }) })
  ] });
}

// src/shell.tsx
import { AppHeader, Alert as Alert6, Banner, NavBar, NavBarItem, Sidebar, SidebarItem, SidebarNav, Text as Text6, UIProvider } from "./ui_vendor.js";
import { useSyncExternalStore } from "./ui_vendor.js";
import { createPortal } from "./ui_vendor.js";
import { jsx as jsx8, jsxs as jsxs7 } from "./ui_vendor.js";
var at = (id) => document.getElementById(id);
var narrow = matchMedia("(max-width: 800px)");
var onNarrow = (f) => {
  narrow.addEventListener("change", f);
  return () => narrow.removeEventListener("change", f);
};
function Shell({ s, go }) {
  const isNarrow = useSyncExternalStore(onNarrow, () => narrow.matches);
  const href = (view) => `/${view === "now" ? "" : view}`;
  const word = (view, w) => view === "confirmations" && s.waiting ? `${w} (${s.waiting})` : w;
  const status = s.connected === null ? "" : s.connected ? `데몬 연결됨${s.version ? ` · ${s.version}` : ""}` : "데몬 연결 없음";
  const navigate = (path) => {
    const v = s.views.find(([view]) => href(view) === path);
    if (v) go(v[0]);
  };
  return /* @__PURE__ */ jsxs7(UIProvider, { navigate, toastRegion: false, children: [
    /* @__PURE__ */ jsx8(
      AppHeader,
      {
        brand: "Pegboard",
        end: /* @__PURE__ */ jsx8(Text6, { id: "status", color: "muted", "aria-live": "polite", children: status }),
        children: isNarrow && /* @__PURE__ */ jsx8(NavBar, { "aria-label": "Pegboard", children: s.views.map(([view, w]) => /* @__PURE__ */ jsx8(NavBarItem, { href: href(view), "data-view": view, isCurrent: view === s.view, children: word(view, w) }, view)) })
      }
    ),
    s.connected === false && /* @__PURE__ */ jsx8(Banner, { id: "banner", color: "warn", live: "assertive", children: "데몬이 꺼져 있습니다. 브라우저가 다시 띄우는 중이거나 멈췄습니다." }),
    s.captured && /* @__PURE__ */ jsx8(Banner, { id: "captured", color: "warn", live: "assertive", children: "화면 공유 중: 이 탭이 캡처되거나 공유되는 동안 Pegboard 화면은 내용을 보이지 않습니다." }),
    !isNarrow && createPortal(
      /* @__PURE__ */ jsx8(Sidebar, { className: "pilot-side", children: /* @__PURE__ */ jsx8(SidebarNav, { "aria-label": "Pegboard", children: s.views.map(([view, w]) => /* @__PURE__ */ jsx8(SidebarItem, { href: href(view), "data-view": view, isActive: view === s.view, children: word(view, w) }, view)) }) }),
      at("side")
    ),
    createPortal(
      // It takes its place above the view (never over it), so what it moves locks again.
      /* @__PURE__ */ jsx8("div", { role: "status", className: "pilot-notice", children: s.notice && /* @__PURE__ */ jsx8(Alert6, { id: "notice", color: s.notice.isError ? "danger" : "info", "data-error": s.notice.isError ? "true" : "false", children: s.notice.text }) }),
      at("said")
    )
  ] });
}

// src/pilot.tsx
import { jsx as jsx9 } from "./ui_vendor.js";
var Mount = class {
  constructor(node) {
    this.node = node;
  }
  node;
  #root = null;
  #error;
  show(content) {
    this.#root ??= createRoot(this.node, {
      onUncaughtError: (e) => {
        this.#error = e ?? new Error("the view could not be drawn");
        console.error(e);
      }
    });
    this.#error = void 0;
    flushSync(() => this.#root.render(content));
    if (this.#error) {
      this.close();
      throw this.#error;
    }
  }
  close() {
    this.#root?.unmount();
    this.#root = null;
  }
};
var kept = /* @__PURE__ */ new WeakMap();
function inside(node) {
  let m = kept.get(node);
  if (!m) kept.set(node, m = new Mount(node));
  return m;
}
var parts = /* @__PURE__ */ new Map();
function part(main, name, content) {
  let m = parts.get(name);
  if (!m || m.node.parentNode !== main) {
    m?.close();
    m = new Mount(document.createElement("div"));
    m.node.className = "pilot-view";
    parts.set(name, m);
  }
  m.show(content);
  return m.node;
}
function place(main, ...nodes) {
  for (const c of [...main.childNodes]) if (!nodes.includes(c)) c.remove();
  nodes.forEach((n, i) => {
    if (main.childNodes[i] !== n) main.insertBefore(n, main.childNodes[i] ?? null);
  });
}
function leave() {
  for (const m of parts.values()) m.close();
  parts.clear();
  history = {};
}
var waiting = /* @__PURE__ */ new Map();
var settingsShown = 0;
var devicesShown = 0;
var history = {};
var Waiting = ({ n }) => /* @__PURE__ */ jsx9(ViewTitle, { children: `기다리는 확인 ${n}` });
var pilot = {
  /** Draws what is around the views, in #shell and the places of index.html. */
  shell(s, go) {
    inside(document.getElementById("shell")).show(/* @__PURE__ */ jsx9(Shell, { s, go }));
  },
  /** Another view is being read. */
  loading(main) {
    leave();
    place(main, part(main, "loading", /* @__PURE__ */ jsx9(Loading, {})));
  },
  /** The view could not be read. */
  failed(kit, main, text) {
    leave();
    place(main, part(main, "failed", /* @__PURE__ */ jsx9(Failed, { text, again: () => void kit.render() })));
  },
  /** Draws the waiting confirmations in `box`, which app.js keeps. */
  confirms(kit, box, all) {
    const now = new Set(all.map(([key]) => key));
    for (const key of waiting.keys()) if (!now.has(key)) waiting.delete(key);
    for (const [key, c] of all) if (!waiting.has(key)) waiting.set(key, c);
    inside(box).show(/* @__PURE__ */ jsx9(Confirms, { kit, list: [...waiting] }));
  },
  /** "지금": the cards of `box` first, so that a session that comes or goes does not move them. */
  now(kit, main, box, remote, d) {
    place(
      main,
      part(main, "waiting", /* @__PURE__ */ jsx9(Waiting, { n: d.waiting })),
      box,
      part(main, "sessions", /* @__PURE__ */ jsx9(Sessions, { kit, sessions: d.sessions })),
      remote
    );
  },
  /** Fills `slot`, the remote part of "지금", which app.js keeps. */
  remoteGroups(kit, slot, groups, error) {
    inside(slot).show(/* @__PURE__ */ jsx9(RemoteGroups, { kit, groups, error }));
  },
  /** "확인": the cards, then what was decided (being read when there is no `history`). */
  confirmations(kit, main, box, d) {
    history = d.history || history;
    place(
      main,
      part(main, "waiting", /* @__PURE__ */ jsx9(Waiting, { n: d.waiting })),
      box,
      part(main, "history", /* @__PURE__ */ jsx9(History, { kit, ...history }))
    );
  },
  recordings(kit, main, data, pick) {
    place(main, part(main, "recordings", /* @__PURE__ */ jsx9(Recordings, { kit, data, pick })));
  },
  /** One remote session. `live` is the screen of remote_screen.js: its elements, its input and
   * its focus are its own, and it is never moved while it is the same session's. */
  remote(kit, main, live, shown) {
    place(
      main,
      part(main, "head", /* @__PURE__ */ jsx9(RemoteHead, { kit, shown })),
      ...live ? [live] : [],
      part(main, "rest", /* @__PURE__ */ jsx9(RemoteRest, { kit, shown }))
    );
  },
  /** "기기"; `account` is null when this machine is in none. */
  devices(kit, main, account) {
    place(main, part(main, "devices", /* @__PURE__ */ jsx9(Devices, { kit, account, nth: ++devicesShown })));
  },
  /** Draws the settings view in `main` from what was just read: every field starts from it. */
  settings(kit, main, data) {
    place(main, part(main, "settings", /* @__PURE__ */ jsx9(Settings, { kit, data, nth: ++settingsShown })));
  }
};
export {
  pilot
};
