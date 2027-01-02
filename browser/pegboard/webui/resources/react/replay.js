// Built by browser/webui/build.mjs from browser/webui/src. Do not edit.
// src/replay_page.tsx
import { Alert as Alert3 } from "./ui_vendor.js";
import { useEffect as useEffect6, useState as useState7 } from "./ui_vendor.js";
import { createRoot } from "./ui_vendor.js";

// src/lists.tsx
import {
  Alert as Alert2,
  Button as Button4,
  Card as Card4,
  CardBody as CardBody3,
  Cell,
  Column,
  EmptyState,
  Field as Field2,
  Heading as Heading3,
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
  Text as Text4
} from "./ui_vendor.js";
import { useEffect as useEffect4, useLayoutEffect as useLayoutEffect2, useRef as useRef2, useState as useState5 } from "./ui_vendor.js";

// src/ago.tsx
import { RelativeTime } from "./ui_vendor.js";
import { jsx } from "./ui_vendor.js";

// src/confirms.tsx
import { Button as Button2, Card, CardBody, DescriptionItem, DescriptionList, Heading, Text } from "./ui_vendor.js";
import { useEffect, useState as useState2 } from "./ui_vendor.js";

// src/steady.tsx
import { Button } from "./ui_vendor.js";
import { createContext, useContext, useLayoutEffect, useRef, useState } from "./ui_vendor.js";
import { jsx as jsx2 } from "./ui_vendor.js";
var entries = /* @__PURE__ */ new Map();
function lock(e) {
  e.since = performance.now();
  e.readyAt = Infinity;
  e.show(false);
}
var sentAway = false;
window.addEventListener("focus", () => {
  if (!sentAway) return;
  sentAway = false;
  for (const e of entries.values()) lock(e);
});
var SteadyContext = createContext({ ready: false, takes: () => false });
var SteadyPart = SteadyContext.Provider;

// src/confirms.tsx
import { jsx as jsx3, jsxs } from "./ui_vendor.js";

// src/connect.tsx
import { Alert, Button as Button3, Card as Card2, CardBody as CardBody2, Field, Text as Text2, TextInput } from "./ui_vendor.js";
import { Fragment, useEffect as useEffect2, useState as useState3 } from "./ui_vendor.js";
import { jsx as jsx4, jsxs as jsxs2 } from "./ui_vendor.js";

// src/days.tsx
import { Badge, Card as Card3, Heading as Heading2, List, ListItem, Text as Text3 } from "./ui_vendor.js";
import { useEffect as useEffect3, useState as useState4 } from "./ui_vendor.js";
import { jsx as jsx5, jsxs as jsxs3 } from "./ui_vendor.js";

// src/lists.tsx
import { Fragment as Fragment2, jsx as jsx6, jsxs as jsxs4 } from "./ui_vendor.js";
function Loading() {
  return /* @__PURE__ */ jsxs4("div", { className: "pilot-loading", children: [
    /* @__PURE__ */ jsx6(Spinner, { size: "sm" }),
    /* @__PURE__ */ jsx6(Text4, { color: "muted", children: "불러오는 중…" })
  ] });
}

// src/replay.tsx
import { Accordion, AccordionItem, Heading as Heading4, List as List2, ListItem as ListItem2, SystemIcon as SystemIcon2, Text as Text5, ToggleButton } from "./ui_vendor.js";
import { memo, useCallback, useEffect as useEffect5, useImperativeHandle, useLayoutEffect as useLayoutEffect3, useMemo, useRef as useRef3, useState as useState6 } from "./ui_vendor.js";

// src/text.ts
var CONTROL = /[\u0000-\u001f\u007f-\u009f]/g;
var HIDDEN = new RegExp(
  "[\\u00ad\\u0600-\\u0605\\u061c\\u06dd\\u070f\\u0890\\u0891\\u08e2\\u180e\\u200b-\\u200f\\u2028-\\u202e\\u2060-\\u2064\\u2066-\\u206f\\ufeff\\ufff9-\\ufffb\\u{110bd}\\u{110cd}\\u{13430}-\\u{1343f}\\u{1bca0}-\\u{1bca3}\\u{1d173}-\\u{1d17a}\\u{e0001}\\u{e0020}-\\u{e007f}\\u034f\\u115f\\u1160\\u3164\\uffa0\\ufe00-\\ufe0f\\u{e0100}-\\u{e01ef}]",
  "gu"
);
function nameText(text, max = 80) {
  const s = String(text ?? "").replace(CONTROL, "·").replace(HIDDEN, "�");
  const cut = s.length > max ? `${s.slice(0, max)}…` : s;
  return cut.replace(/[«»()·]/g, (c) => `\\u{${c.codePointAt(0).toString(16)}}`);
}

// src/replay.tsx
import { Fragment as Fragment3, jsx as jsx7, jsxs as jsxs5 } from "./ui_vendor.js";
var NO_SCREEN = {
  pruned: "화면 삭제됨",
  capped: "화면 기록 중지(용량 한도)",
  off: "화면 기록 꺼짐",
  missing: "화면 없음"
};
var SIGN = {
  failed: /* @__PURE__ */ jsx7(SystemIcon2, { name: "close" }),
  // (Not in @develma/ui: lucide's "ban" and "user-round".)
  denied: /* @__PURE__ */ jsxs5("svg", { viewBox: "0 0 24 24", "aria-hidden": "true", children: [
    /* @__PURE__ */ jsx7("circle", { cx: "12", cy: "12", r: "10" }),
    /* @__PURE__ */ jsx7("path", { d: "M4.9 4.9l14.2 14.2" })
  ] }),
  human: /* @__PURE__ */ jsxs5("svg", { viewBox: "0 0 24 24", "aria-hidden": "true", children: [
    /* @__PURE__ */ jsx7("circle", { cx: "12", cy: "8", r: "5" }),
    /* @__PURE__ */ jsx7("path", { d: "M20 21a8 8 0 0 0-16 0" })
  ] })
};
var KIND_WORD = { failed: "실패", denied: "거부" };
var FRAME_NAME = /^[0-9A-F]{32}\/[0-9]{6,10}\.jpg$/;
var MARK_WIDTH = 16;
var MORE_WIDTH = 26;
var ROWS = 3;
var ROW_HEIGHT = 18;
function clock(ts) {
  const t = Date.parse(ts || "");
  if (Number.isNaN(t)) return String(ts || "");
  const d = new Date(t);
  return [d.getHours(), d.getMinutes(), d.getSeconds()].map((n) => String(n).padStart(2, "0")).join(":");
}
function hostOf(url) {
  try {
    return new URL(url).host || "";
  } catch {
    return "";
  }
}
function commandLine(a) {
  const args = Array.isArray(a.args) ? a.args : [];
  return (args.length > 0 && args[0] === a.command ? args : [a.command, ...args]).join(" ");
}
function describe(a) {
  if (a.kind === "human") return `사람 개입: ${a.what || ""}${a.certain === false ? " (가능성)" : ""}`;
  return commandLine(a);
}
var listOf = (x) => Array.isArray(x) ? x : [];
function ReplayHead({ model, when }) {
  const m = model?.manifest || {};
  let summary = "";
  if (model) {
    const count = (kind) => listOf(model.incidents).filter((i) => i.kind === kind).length;
    const parts = [
      `${clock(m.startedAt)}–${m.endedAt ? clock(m.endedAt) : "진행 중"}`,
      `명령 ${listOf(model.actions).filter((a) => a.kind !== "human").length}`
    ];
    for (const [word, kind] of [["실패", "failed"], ["거부", "denied"], ["사람 개입", "human"]]) {
      if (count(kind)) parts.push(`${word} ${count(kind)}`);
    }
    if (m.screen === "pruned" || m.screen === "capped") parts.push(NO_SCREEN[m.screen]);
    if (m.screen === "none") parts.push("화면 기록 없음");
    parts.push(m.recordingId || "");
    summary = parts.join(" · ");
  }
  return /* @__PURE__ */ jsxs5("div", { className: "pilot-stack", children: [
    /* @__PURE__ */ jsx7(Heading4, { level: 1, size: "sm", className: "pilot-title", children: !model ? "녹화" : when ? /* @__PURE__ */ jsxs5(Fragment3, { children: [
      /* @__PURE__ */ jsx7("span", { className: "id", children: nameText(m.sessionId) }),
      ` · ${when(m.startedAt)}`
    ] }) : `세션 ‘${nameText(m.sessionName || m.sessionId)}’` }),
    model && when && /* @__PURE__ */ jsx7(Text5, { as: "p", color: "muted", className: "replay-name", children: `에이전트가 붙인 이름: «${nameText(m.sessionName)}»` }),
    summary && /* @__PURE__ */ jsx7(Text5, { as: "p", id: "summary", color: "muted", children: summary })
  ] });
}
var markTitle = (a, kind) => (
  // A person's step already says so (describe: "사람 개입: …"); the others get their word.
  `${clock(a.ts)} ${KIND_WORD[kind] ? `${KIND_WORD[kind]}: ` : ""}${describe(a)}`
);
function positions(model, actions) {
  const m = model.manifest || {};
  const times = actions.map((a) => Date.parse(a.ts));
  const known = times.filter((t) => !Number.isNaN(t));
  const least = known.reduce((a, b) => Math.min(a, b), Infinity);
  const most = known.reduce((a, b) => Math.max(a, b), -Infinity);
  let start = Date.parse(m.startedAt || "");
  let end = Date.parse(m.endedAt || "");
  if (Number.isNaN(start)) start = known.length ? least : 0;
  if (Number.isNaN(end)) end = known.length ? Math.max(most, start) : start;
  const span = Math.max(end - start, 1);
  return times.map(
    (t, i) => Number.isNaN(t) ? 100 * (i + 0.5) / actions.length : Math.min(100, Math.max(0, 100 * (t - start) / span))
  );
}
function marksOf(where, kinds, width) {
  const marks = [];
  const incidents = [];
  kinds.forEach((kind, i) => {
    if (kind === "ok") marks.push({ indexes: [i], more: false, kind, left: where[i], row: 0 });
    else incidents.push(i);
  });
  incidents.sort((x, y) => where[x] - where[y] || x - y);
  const last = new Array(ROWS).fill(-Infinity);
  let group = null;
  let rows = 1;
  for (const i of incidents) {
    const x = where[i] / 100 * width;
    const row = last.findIndex((p) => x - p >= MARK_WIDTH);
    if (row >= 0) {
      last[row] = x;
      rows = Math.max(rows, row + 1);
      marks.push({ indexes: [i], more: false, kind: kinds[i], left: where[i], row });
      continue;
    }
    if (!group || x - group.x >= MORE_WIDTH) {
      group = { x, mark: { indexes: [], more: true, kind: "more", left: where[i], row: ROWS } };
      marks.push(group.mark);
      rows = ROWS + 1;
    }
    group.mark.indexes.push(i);
  }
  return { marks, rows };
}
var Mark = memo(function Mark2({
  at,
  actions,
  kinds,
  current,
  onClick
}) {
  const titles = at.indexes.map((i) => markTitle(actions[i], kinds[i]));
  const seqs = at.indexes.map((i) => String(actions[i].seq));
  return /* @__PURE__ */ jsx7(
    "button",
    {
      type: "button",
      className: `mark ${at.kind}`,
      "data-kind": at.more ? void 0 : at.kind,
      "data-seq": at.more ? void 0 : seqs[0],
      "data-seqs": at.more ? seqs.join(" ") : void 0,
      title: titles.join("\n"),
      "aria-label": at.more ? `+${titles.length} 동작: ${titles.join(", ")}` : titles[0],
      "aria-current": current ? "true" : "false",
      style: { left: `${at.left}%`, top: `${-9 + at.row * ROW_HEIGHT}px` },
      onClick: () => onClick(at),
      children: at.more ? `+${at.indexes.length}` : SIGN[at.kind]
    }
  );
});
function Timeline({ model, actions, kinds, index, onMark }) {
  const line = useRef3(null);
  const [width, setWidth] = useState6(800);
  const [open, setOpen] = useState6(null);
  useLayoutEffect3(() => {
    const measure = () => setWidth(line.current.clientWidth || 800);
    measure();
    const seen = new ResizeObserver(measure);
    seen.observe(line.current);
    return () => seen.disconnect();
  }, []);
  const { marks, rows } = useMemo(() => marksOf(positions(model, actions), kinds, width), [model, actions, kinds, width]);
  const latest = useRef3(onMark);
  useLayoutEffect3(() => {
    latest.current = onMark;
  });
  const click = useCallback((at) => {
    if (at.more) setOpen(at.indexes[0]);
    else latest.current(at.indexes[0]);
  }, []);
  const listed = open !== null && marks.find((m) => m.more && m.indexes.includes(open))?.indexes || [];
  return /* @__PURE__ */ jsxs5(Fragment3, { children: [
    /* @__PURE__ */ jsx7("div", { id: "timeline", ref: line, role: "group", "aria-label": "타임라인", style: { height: `${34 + (rows - 1) * ROW_HEIGHT}px` }, children: marks.map((at, n) => /* @__PURE__ */ jsx7(Mark, { at, actions, kinds, current: at.indexes.includes(index), onClick: click }, n)) }),
    /* @__PURE__ */ jsx7("div", { id: "mark-list", hidden: !listed.length, children: /* @__PURE__ */ jsx7(List2, { "aria-label": "겹친 동작", size: "sm", wrap: true, children: listed.map((i) => /* @__PURE__ */ jsx7(
      ListItem2,
      {
        "data-seq": String(actions[i].seq),
        title: markTitle(actions[i], kinds[i]),
        onClick: () => {
          setOpen(null);
          onMark(i);
        }
      },
      i
    )) }) })
  ] });
}
var Step = memo(function Step2({ a, i, kind, off, current, onSelect }) {
  const row = useRef3(null);
  useLayoutEffect3(() => {
    const pane = row.current.closest("#list-pane");
    if (!current || !pane) return;
    const [r, p] = [row.current, pane].map((e) => e.getBoundingClientRect());
    if (r.top < p.top) pane.scrollTop += r.top - p.top;
    else if (r.bottom > p.bottom) pane.scrollTop += r.top < p.bottom + r.height ? r.bottom - p.bottom : r.top - p.top - p.height / 3;
  }, [current]);
  return /* @__PURE__ */ jsx7(
    ListItem2,
    {
      rootRef: row,
      "data-seq": String(a.seq),
      "data-kind": kind,
      "data-screen": off ? "off" : void 0,
      isCurrent: current ? "true" : void 0,
      onClick: () => onSelect(i),
      icon: /* @__PURE__ */ jsx7("span", { className: "sign", "data-kind": kind, children: SIGN[kind] }),
      title: /* @__PURE__ */ jsxs5(Fragment3, { children: [
        /* @__PURE__ */ jsx7("span", { className: "time", children: clock(a.ts) }),
        " ",
        /* @__PURE__ */ jsxs5("span", { className: "what", children: [
          describe(a),
          off && /* @__PURE__ */ jsxs5(Fragment3, { children: [
            " ",
            /* @__PURE__ */ jsx7("span", { className: "off-sign", title: NO_SCREEN.off, role: "img", "aria-label": NO_SCREEN.off, children: /* @__PURE__ */ jsx7(SystemIcon2, { name: "eyeOff" }) })
          ] })
        ] })
      ] }),
      children: (a.error || a.url) && /* @__PURE__ */ jsxs5(Fragment3, { children: [
        a.error && /* @__PURE__ */ jsx7("span", { className: "detail", children: a.error }),
        a.url && /* @__PURE__ */ jsx7("span", { className: "detail", children: a.url })
      ] })
    }
  );
});
function ReplayView({ model, at: opensAt, follow = false, onPick, frameUrl, checkAlive, onGone, root, ref }) {
  const actions = useMemo(() => listOf(model.actions), [model]);
  const views = listOf(model.views);
  const tabs = listOf(model.tabs);
  const kinds = useMemo(() => {
    const of = new Map(listOf(model.incidents).map((i) => [i.seq, i.kind]));
    return actions.map((a) => of.get(a.seq) || "ok");
  }, [model, actions]);
  const indexOf = (seq) => actions.findIndex((a) => a.seq === seq);
  const start = () => ({
    index: opensAt === "end" ? Math.max(0, actions.length - 1) : Math.max(0, [opensAt, model.startSeq].map(indexOf).find((i) => i >= 0) ?? 0),
    side: "before",
    // The tab shown; null: the selected action's.
    tab: null,
    // The timeline mark clicked last, while nothing else was chosen since.
    mark: null
  });
  const [at, setAt] = useState6(start);
  const [had, setHad] = useState6({ length: actions.length, follow });
  const [gone, setGone] = useState6(null);
  if (had.length !== actions.length || had.follow !== follow) {
    setHad({ length: actions.length, follow });
    if (!had.length && actions.length) setAt(start());
    else if (follow) {
      setAt({ ...at, mark: null, index: Math.max(0, actions.length - 1) });
      setGone(null);
    }
  }
  const change = (to) => {
    setGone(null);
    if (to.index !== void 0 && to.index !== at.index) onPick?.();
    setAt({ ...at, mark: null, ...to });
  };
  const select = (i, side = "before", mark = null) => {
    if (i >= 0 && i < actions.length) change({ index: i, side, tab: null, mark });
  };
  const clickMark = (i) => select(i, at.mark === i && at.side === "before" && at.tab === null ? "after" : "before", i);
  const now = useRef3({ at, select });
  useLayoutEffect3(() => {
    now.current = { at, select };
  });
  const choose = useCallback((i) => now.current.select(i), []);
  useEffect5(() => {
    const onKey = (e) => {
      if (e.altKey || e.ctrlKey || e.metaKey || e.defaultPrevented) return;
      const step = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
      if (!step) return;
      now.current.select(now.current.at.index + step);
      e.preventDefault();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);
  useImperativeHandle(
    ref,
    () => ({
      selectNear(ts) {
        const t = Date.parse(ts);
        if (Number.isNaN(t)) return;
        let best = 0;
        let bestGap = Infinity;
        actions.forEach((a, i) => {
          const gap = Math.abs(Date.parse(a.ts) - t);
          if (gap < bestGap) {
            best = i;
            bestGap = gap;
          }
        });
        now.current.select(best);
      }
    }),
    [actions]
  );
  const action = actions[at.index];
  const view = views[at.index];
  const target = at.tab ?? (action?.targetId && view?.tabs?.[action.targetId] ? action.targetId : tabs[0]) ?? null;
  const shownTab = target ? view?.tabs?.[target] : void 0;
  const screen = action && (at.side === "after" && shownTab?.after || shownTab?.before) || { kind: "missing" };
  const frame = screen.kind === "frame" && FRAME_NAME.test(screen.name || "") && gone !== screen.name ? screen.name : null;
  const reason = Object.hasOwn(NO_SCREEN, screen.kind) ? screen.kind : "missing";
  const info = [];
  if (action) {
    info.push(at.side === "before" ? "동작 전" : "동작 후", describe(action));
    if (screen.late) info.push(`동작 후 화면 없음 · ${clock(screen.ts)}의 화면`);
    else if (screen.ts) info.push(clock(screen.ts));
    if (screen.url) info.push(screen.url);
  }
  const labels = new Map(listOf(model.tabInfo).map((t) => [t.targetId, t.label]));
  const tabName = (t) => {
    const tv = view?.tabs?.[t];
    const url = tv && (at.side === "after" && tv.afterUrl || tv.url);
    const label = labels.get(t) || "탭";
    return { text: url && hostOf(url) || label, title: url || label };
  };
  const slice = (all, range) => Array.isArray(range) ? listOf(all).slice(range[0], range[1]) : [];
  const lines = [
    ...slice(model.network, view?.network).map((n) => [
      "network",
      `${clock(n.ts)} ${n.method} ${n.url} ${n.error || (n.status ?? "-")}`
    ]),
    ...slice(model.console, view?.console).map((c) => ["console", `${clock(c.ts)} console.${c.level}: ${c.text}`])
  ];
  useLayoutEffect3(() => {
    const d = root.dataset;
    if (action) Object.assign(d, { seq: String(action.seq), side: at.side, tab: target || "" });
    d.ready = "true";
  });
  const lost = (name) => {
    if (!checkAlive) {
      setGone(name);
      return;
    }
    const shown = now.current.at;
    const still = () => now.current.at === shown;
    checkAlive().then(
      (alive) => {
        if (!still()) return;
        if (alive) setGone(name);
        else onGone?.();
      },
      () => still() && onGone?.()
    );
  };
  return /* @__PURE__ */ jsx7("div", { className: "replay-view", children: /* @__PURE__ */ jsxs5("div", { id: "main", children: [
    /* @__PURE__ */ jsxs5("section", { id: "stage", "aria-label": "화면", children: [
      /* @__PURE__ */ jsxs5("div", { id: "screen", children: [
        /* @__PURE__ */ jsx7(
          "img",
          {
            id: "frame",
            alt: "이 시점의 화면",
            hidden: !frame,
            src: frame ? frameUrl(frame) : void 0,
            "data-name": frame ?? void 0,
            onError: () => frame && lost(frame)
          }
        ),
        /* @__PURE__ */ jsx7("p", { id: "no-frame", hidden: !!frame, "data-reason": frame ? void 0 : reason, children: frame ? "" : NO_SCREEN[reason] })
      ] }),
      /* @__PURE__ */ jsx7(Text5, { as: "p", id: "frame-info", color: "muted", "data-late": screen.late ? "true" : "false", children: info.join(" · ") }),
      /* @__PURE__ */ jsxs5("div", { id: "controls", children: [
        /* @__PURE__ */ jsx7("div", { id: "tabs", role: "group", "aria-label": "탭", children: tabs.map((t, n) => {
          const name = tabName(t);
          return /* @__PURE__ */ jsx7("span", { "data-target": t, title: name.title, children: /* @__PURE__ */ jsx7(
            ToggleButton,
            {
              size: "sm",
              isSelected: t === target,
              onChange: () => change({ tab: action?.targetId === t ? null : t }),
              children: /* @__PURE__ */ jsx7("span", { className: "pilot-tab", children: `${n + 1}: ${name.text}` })
            }
          ) }, t);
        }) }),
        /* @__PURE__ */ jsxs5("div", { id: "sides", role: "group", "aria-label": "동작 전후", children: [
          /* @__PURE__ */ jsx7("span", { id: "before", children: /* @__PURE__ */ jsx7(ToggleButton, { size: "sm", isSelected: at.side === "before", onChange: () => change({ side: "before" }), children: "동작 전" }) }),
          /* @__PURE__ */ jsx7("span", { id: "after", children: /* @__PURE__ */ jsx7(ToggleButton, { size: "sm", isSelected: at.side === "after", onChange: () => change({ side: "after" }), children: "동작 후" }) })
        ] })
      ] }),
      /* @__PURE__ */ jsx7(Timeline, { model, actions, kinds, index: action ? at.index : -1, onMark: clickMark }),
      /* @__PURE__ */ jsx7("div", { hidden: !lines.length, children: /* @__PURE__ */ jsx7(Accordion, { children: /* @__PURE__ */ jsx7(AccordionItem, { title: "이 동작 전후의 네트워크와 콘솔", headingLevel: 2, children: /* @__PURE__ */ jsx7("ol", { id: "extra-lines", children: lines.map(([kind, text], i) => /* @__PURE__ */ jsx7("li", { "data-kind": kind, children: text }, i)) }) }) }) }),
      /* @__PURE__ */ jsx7("p", { id: "replay-live", className: "pilot-said", "aria-live": "polite", children: info.join(", ") })
    ] }),
    /* @__PURE__ */ jsxs5("aside", { id: "list-pane", "aria-label": "동작 목록", children: [
      /* @__PURE__ */ jsx7(Heading4, { level: 2, size: "title", children: "동작 목록" }),
      /* @__PURE__ */ jsx7(List2, { className: "actions-list", size: "sm", wrap: true, emptyState: "동작이 없습니다", children: actions.length ? actions.map((a, i) => {
        const tv = a.targetId ? views[i]?.tabs?.[a.targetId] : void 0;
        const off = tv?.before?.kind === "off" && (tv.after || tv.before).kind === "off";
        return /* @__PURE__ */ jsx7(Step, { a, i, kind: kinds[i], off, current: i === at.index, onSelect: choose }, i);
      }) : null })
    ] })
  ] }) });
}

// src/replay_page.tsx
import { jsx as jsx8, jsxs as jsxs6 } from "./ui_vendor.js";
var ask = (method) => fetch("data", { method, cache: "no-store", credentials: "omit" });
function Page() {
  const [model, setModel] = useState7(null);
  const [failed, setFailed] = useState7(false);
  const fail = () => {
    document.body.dataset.ready = "error";
    setFailed(true);
  };
  useEffect6(() => {
    ask("GET").then((r) => r.ok ? r.json() : Promise.reject(new Error(String(r.status)))).then((m) => {
      document.title = `pegboard 재생 · ${m.manifest?.sessionName || m.manifest?.recordingId || ""}`;
      setModel(m);
    }).catch(fail);
  }, []);
  return /* @__PURE__ */ jsxs6("main", { className: "pilot-content pilot-view", children: [
    failed && /* @__PURE__ */ jsx8(Alert3, { id: "error", color: "danger", live: "assertive", children: "녹화를 열지 못했습니다. 링크가 만료되었거나(30분) 녹화가 삭제되었습니다. 터미널에서 pegboard recording open을 실행해 다시 여세요." }),
    /* @__PURE__ */ jsx8(ReplayHead, { model }),
    !model && !failed && /* @__PURE__ */ jsx8(Loading, {}),
    model && !failed && /* @__PURE__ */ jsx8(
      ReplayView,
      {
        model,
        root: document.body,
        frameUrl: (name) => `frames/${name}`,
        checkAlive: () => ask("HEAD").then((r) => r.ok),
        onGone: fail
      }
    )
  ] });
}
var place = document.getElementById("replay");
createRoot(place, {
  onUncaughtError: (e) => {
    console.error(e);
    document.body.dataset.ready = "error";
    queueMicrotask(() => place.textContent = "녹화를 표시하지 못했습니다.");
  }
}).render(/* @__PURE__ */ jsx8(Page, {}));
