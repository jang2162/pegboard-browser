// Built by browser/webui/build.mjs from browser/webui/src. Do not edit.
// src/pilot.tsx
import { Card as Card8, EmptyState as EmptyState4 } from "./ui_vendor.js";
import { flushSync } from "./ui_vendor.js";
import { createRoot } from "./ui_vendor.js";

// src/confirms.tsx
import { Button as Button2, Card, CardBody, DescriptionItem, DescriptionList, Heading, Text } from "./ui_vendor.js";
import { useEffect, useState as useState2 } from "./ui_vendor.js";

// src/steady.tsx
import { Button } from "./ui_vendor.js";
import { createContext, useContext, useLayoutEffect, useRef, useState } from "./ui_vendor.js";
import { jsx } from "./ui_vendor.js";
var SETTLE_MS = 1e3;
var TICK_MS = 100;
var cornersOf = (part2) => [part2, ...part2.querySelectorAll("[data-steady-slot]")].map((e) => e.getBoundingClientRect()).map((r) => `${Math.round(r.left + scrollX)},${Math.round(r.top + scrollY)}`).join("|");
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
function lock(e) {
  e.since = performance.now();
  e.readyAt = Infinity;
  e.show(false);
}
function lockPart(part2) {
  const e = entries.get(part2);
  if (e) lock(e);
}
var sentAway = false;
function sendsAway() {
  sentAway = true;
}
window.addEventListener("focus", () => {
  if (!sentAway) return;
  sentAway = false;
  for (const e of entries.values()) lock(e);
});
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
  return /* @__PURE__ */ jsx2(Text, { color: "muted", className: "left", children: left === null ? "" : left > 0 ? ` · ${left}초 남음` : " · 시간 초과" });
}
async function showSession(kit, id) {
  try {
    const { shown } = await kit.send("showSession", id) || {};
    if (shown) sendsAway();
    kit.say(shown ? "" : "에이전트 창을 찾지 못했습니다");
  } catch (e) {
    kit.say(kit.errorText(e), true);
  }
}
function ConfirmCard({ kit, id, c }) {
  const { plain, nameText: nameText2 } = kit;
  const { ref, ready, steady } = useSteady(kit);
  const remote = c.remote && typeof c.remote === "object" ? c.remote : null;
  const answer = (a) => () => {
    kit.request(remote ? "remote.confirm.respond" : "confirmations.respond", {
      confirmId: c.confirmId,
      answer: a
    }).then(() => kit.say(a === "deny" ? "거부했습니다" : "허용했습니다")).catch((e) => kit.say(kit.errorText(e), true)).finally(() => kit.leavePart(ref.current));
  };
  return /* @__PURE__ */ jsx2(
    "article",
    {
      ref,
      className: "confirm",
      "data-confirm": String(c.confirmId),
      "data-key": id,
      "data-remote": remote ? String(remote.relay) : void 0,
      "data-ready": ready ? "true" : "false",
      "aria-label": (remote ? `원격 ${nameText2(remote.relayName, 61)} (${plain(remote.relay, 18)})의 ` : "") + `대기 중인 요청, 세션 ${plain(c.sessionId, 64)}`,
      children: /* @__PURE__ */ jsx2(Card, { children: /* @__PURE__ */ jsx2(CardBody, { children: /* @__PURE__ */ jsxs("div", { className: "confirm-body", children: [
        /* @__PURE__ */ jsxs("div", { className: "confirm-who", children: [
          remote && /* @__PURE__ */ jsxs(Text, { as: "p", color: "primary", weight: "bold", className: "remote-head", children: [
            `원격: ${nameText2(remote.relayName, 61)} `,
            /* @__PURE__ */ jsx2("span", { className: "relay-id", children: `(${plain(remote.relay, 18)})` })
          ] }),
          /* @__PURE__ */ jsxs(Heading, { level: 3, size: "title", className: "card-head", children: [
            "세션 ",
            /* @__PURE__ */ jsx2("span", { className: "id", children: plain(c.sessionId, 64) }),
            /* @__PURE__ */ jsx2("span", { className: "meta", children: ` · 프로필 ${plain(c.profile, 60)}` }),
            /* @__PURE__ */ jsx2(TimeLeft, { kit, expiresAt: c.expiresAt })
          ] }),
          /* @__PURE__ */ jsx2(Text, { as: "p", color: "muted", className: "name", children: `에이전트가 붙인 이름: «${nameText2(c.sessionName)}»` }),
          /* @__PURE__ */ jsx2(Text, { as: "p", weight: "semibold", className: "sentence", children: kit.confirmSentence(c) })
        ] }),
        /* @__PURE__ */ jsx2(DescriptionList, { size: "sm", className: "confirm-what", children: (c.details || []).map((d, i) => /* @__PURE__ */ jsx2(DescriptionItem, { term: /* @__PURE__ */ jsx2("span", { className: "pilot-term", children: plain(d.label, 40) }), children: /* @__PURE__ */ jsx2("span", { className: "pilot-value", children: kit.detailText(d) }) }, i)) }),
        /* @__PURE__ */ jsx2(SteadyPart, { value: steady, children: /* @__PURE__ */ jsxs("div", { className: "pilot-actions", children: [
          /* @__PURE__ */ jsx2(SteadyButton, { answer: "deny", onPress: answer("deny"), children: "거부" }),
          /* @__PURE__ */ jsx2(SteadyButton, { answer: "approve", onPress: answer("approve"), children: "허용" }),
          c.offerAllowForSession && /* @__PURE__ */ jsx2(SteadyButton, { answer: "allowForSession", onPress: answer("allowForSession"), children: "이 세션에서 계속 허용" }),
          c.inWindow && /* @__PURE__ */ jsx2("span", { className: "confirm-look", children: /* @__PURE__ */ jsx2(Button2, { color: "neutral", buttonStyle: "plain", onClick: () => void showSession(kit, String(c.sessionId)), children: "에이전트 창 보기" }) })
        ] }) })
      ] }) }) })
    }
  );
}
function Confirms({ kit, list }) {
  return list.map(([key, c]) => /* @__PURE__ */ jsx2(ConfirmCard, { id: key, kit, c }, key));
}

// src/devices.tsx
import {
  Alert as Alert4,
  Badge as Badge2,
  Button as Button5,
  Card as Card5,
  CardBody as CardBody4,
  EmptyState as EmptyState2,
  Field as Field3,
  List as List2,
  ListItem as ListItem2,
  NativeSelect as NativeSelect2,
  StatusDot,
  Text as Text5,
  TextInput as TextInput2
} from "./ui_vendor.js";
import { useContext as useContext2, useEffect as useEffect5, useLayoutEffect as useLayoutEffect3, useRef as useRef4, useState as useState7 } from "./ui_vendor.js";

// src/ago.tsx
import { RelativeTime } from "./ui_vendor.js";
import { jsx as jsx3 } from "./ui_vendor.js";
function Ago({ kit, ts }) {
  const isTime = typeof ts === "string" && !Number.isNaN(Date.parse(ts));
  return isTime ? /* @__PURE__ */ jsx3(RelativeTime, { value: ts, className: "ago" }) : /* @__PURE__ */ jsx3("span", { children: kit.nameText(ts, 40) });
}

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

// src/connect.tsx
import { Alert, Button as Button3, Card as Card2, CardBody as CardBody2, Field, Text as Text2, TextInput } from "./ui_vendor.js";
import { Fragment, useEffect as useEffect2, useState as useState3 } from "./ui_vendor.js";

// src/hosts.ts
var isIPv4 = (s) => /^(?:(?:0|[1-9]\d?|1\d\d|2[0-4]\d|25[0-5])(?:\.(?!$)|$)){4}$/.test(s);
function isIPv6(s) {
  const halves = s.split("::");
  if (halves.length > 2) return false;
  let groups = 0;
  for (const [i, half] of halves.entries()) {
    if (!half && halves.length === 2) continue;
    const parts2 = half.split(":");
    for (const [j, p] of parts2.entries()) {
      const isLast = i === halves.length - 1 && j === parts2.length - 1;
      if (/^[0-9a-f]{1,4}$/i.test(p)) groups++;
      else if (isLast && isIPv4(p)) groups += 2;
      else return false;
    }
  }
  return halves.length === 2 ? groups <= 7 : groups === 8;
}
var isAddress = (s) => isIPv4(s) || isIPv6(s);
function isHost(s) {
  if (isAddress(s)) return true;
  const labels = s.split(".");
  const last = labels.at(-1);
  return s.length <= 253 && !/^[0-9]*$/.test(last) && !/^0x/i.test(last) && labels.every((l) => l.length <= 63 && /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/i.test(l));
}
function hostIn(text) {
  const bare = text.replace(/^(?:\*\.)+/, "");
  let host;
  try {
    host = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(bare) ? bare : `http://${bare}`).hostname;
  } catch {
    return null;
  }
  host = host.replace(/^\[|\]$|\.$/g, "");
  const isSame = bare.toLowerCase().includes(host) || /[^\0-\x7f]/.test(bare);
  return isHost(host) && isSame ? host : null;
}

// src/connect.tsx
import { jsx as jsx4, jsxs as jsxs2 } from "./ui_vendor.js";
var INSTALLED = "/Applications/Pegboard.app/Contents/Helpers/pegboard";
var MOST_BYTES = 4096;
var TYPING_MS = 700;
var WHOLE_TLD = (name) => `‘${name}’: 이 이름으로 끝나는 모든 사이트를 열 수 있습니다.`;
function read(kit, text, required) {
  const typed = text.split(/[\s,]+/).filter(Boolean);
  if (!typed.length) return { domains: [], error: text.trim() || required ? "도메인을 입력하세요." : void 0 };
  const bad = typed.find((t) => !isHost(t));
  if (bad !== void 0) {
    const meant = hostIn(bad);
    if (!meant) return { domains: [], error: `사용할 수 없는 도메인입니다: ‘${kit.plain(bad, 60)}’` };
    if (bad.includes("*")) return { domains: [], error: `와일드카드는 사용할 수 없습니다. 하위 도메인은 이미 포함됩니다. 다음과 같이 입력하세요: ${meant}` };
    if (/[^\0-\x7f]/.test(bad)) return { domains: [], error: `영문이 아닌 도메인은 변환한 이름으로 입력하세요: ${meant}` };
    return { domains: [], error: `주소와 포트 없이 도메인만 입력하세요: ${meant}` };
  }
  const domains = [...new Set(typed.map((t) => t.toLowerCase()))];
  const wide = domains.find((d) => !d.includes(".") && d !== "localhost" && !isAddress(d));
  return { domains, note: wide && WHOLE_TLD(wide) };
}
function Connect({ kit, info }) {
  const [text, setText] = useState3("");
  const [settled, setSettled] = useState3(true);
  const [copied, setCopied] = useState3(false);
  useEffect2(() => {
    if (settled) return;
    const t = setTimeout(() => setSettled(true), TYPING_MS);
    return () => clearTimeout(t);
  }, [settled, text]);
  const required = info?.requireAllowDomain === true;
  const command = typeof info?.command === "string" && kit.plain(info.command, 2e3) === info.command ? info.command : null;
  const { domains, error: wrong, note } = read(kit, text, required);
  const args = ["mcp", ...domains.length ? ["--allow-domain", domains.join(",")] : []];
  const json = JSON.stringify({ mcpServers: { pegboard: { command: command ?? INSTALLED, args } } });
  const error = wrong ?? (new TextEncoder().encode(json).length > MOST_BYTES ? "도메인이 너무 많아 복사할 수 없습니다." : void 0);
  const shows = !!error && !!text && settled;
  const [valid, setValid] = useState3(error ? null : json);
  if (!error && valid !== json) setValid(json);
  const shown = error && settled ? null : valid;
  const empties = required ? "이 기기의 정책에 따라 하나 이상 입력해야 합니다." : !info ? "비우면 이 기기의 정책이 차단하지 않는 모든 공개 사이트와 localhost를 열 수 있습니다." : `비우면 모든 공개 사이트${info.forceNoLocalhost === true ? "를" : "와 localhost를"} 열 수 있습니다.`;
  const copy = () => kit.send("copy", json).then(() => setCopied(true)).catch((e) => kit.say(`복사하지 못했습니다. ${kit.errorText(e)}`, true));
  return /* @__PURE__ */ jsx4(Card2, { className: "pilot-connect", children: /* @__PURE__ */ jsxs2(CardBody2, { className: "pilot-fields", children: [
    /* @__PURE__ */ jsx4(Text2, { as: "p", children: "아래 설정을 에이전트 프로그램의 MCP 설정에 추가하고, 그 프로그램을 다시 시작하세요." }),
    info?.moveFirst === true && /* @__PURE__ */ jsx4(Alert, { color: "warn", children: "Pegboard가 아직 응용 프로그램 폴더에 없습니다. 폴더로 옮긴 뒤 다시 여세요. 아래 설정에는 옮긴 뒤의 위치가 있습니다." }),
    /* @__PURE__ */ jsx4(
      Field,
      {
        label: required ? "열 수 있는 도메인" : "열 수 있는 도메인 (선택)",
        description: `하위 도메인도 포함합니다. ${empties}`,
        isInvalid: shows,
        errorMessage: shows ? error : void 0,
        children: /* @__PURE__ */ jsx4(
          TextInput,
          {
            value: text,
            placeholder: "example.com, docs.example.com",
            autoComplete: "off",
            spellCheck: false,
            onBlur: () => setSettled(true),
            onChange: (e) => {
              setText(e.target.value);
              setSettled(false);
              setCopied(false);
            }
          }
        )
      }
    ),
    note && settled && /* @__PURE__ */ jsx4(Text2, { as: "p", color: "warn", children: note }),
    !shown ? /* @__PURE__ */ jsx4(Text2, { as: "p", color: "muted", className: "pilot-code", children: "도메인을 올바르게 입력하면 설정이 표시됩니다." }) : /* @__PURE__ */ jsx4("code", { className: "pilot-code", "aria-label": "MCP 설정", children: shown.split(/(?<=[,/:])/).map((x, i) => /* @__PURE__ */ jsxs2(Fragment, { children: [
      x,
      /* @__PURE__ */ jsx4("wbr", {})
    ] }, i)) }),
    !command && info?.moveFirst !== true && /* @__PURE__ */ jsx4(Text2, { as: "p", color: "muted", children: "Pegboard가 응용 프로그램 폴더에 없으면 command의 경로를 수정하세요." }),
    /* @__PURE__ */ jsxs2("div", { className: "pilot-actions", children: [
      /* @__PURE__ */ jsx4(Button3, { color: "primary", disabled: !!error, onClick: () => void copy(), children: copied ? "복사됨" : "설정 복사" }),
      /* @__PURE__ */ jsx4("span", { className: "pilot-said", "aria-live": "polite", children: copied ? "설정을 복사했습니다" : "" })
    ] })
  ] }) });
}

// src/days.tsx
import { Badge, Card as Card3, Heading as Heading2, List, ListItem, Text as Text3 } from "./ui_vendor.js";
import { useEffect as useEffect3, useState as useState4 } from "./ui_vendor.js";
import { jsx as jsx5, jsxs as jsxs3 } from "./ui_vendor.js";
var LOOK_MS = 15e3;
var WEEK = "일월화수목금토";
var UNKNOWN = "시작 시각 알 수 없음";
var dayOf = (d, days = 0) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + days).getTime();
var two = (n) => String(n).padStart(2, "0");
function dayWord(day, now) {
  if (Number.isNaN(day)) return UNKNOWN;
  if (day === dayOf(now)) return "오늘";
  if (day === dayOf(now, -1)) return "어제";
  const d = new Date(day);
  const year = d.getFullYear() === now.getFullYear() ? "" : `${d.getFullYear()}년 `;
  return `${year}${d.getMonth() + 1}월 ${d.getDate()}일 ${WEEK[d.getDay()]}요일`;
}
function dayAndZone() {
  const now = /* @__PURE__ */ new Date();
  return `${dayOf(now)} ${now.getTimezoneOffset()}`;
}
function useToday() {
  const [, setDay] = useState4(dayAndZone);
  useEffect3(() => {
    const look = () => setDay(dayAndZone());
    const t = setInterval(look, LOOK_MS);
    document.addEventListener("visibilitychange", look);
    return () => {
      clearInterval(t);
      document.removeEventListener("visibilitychange", look);
    };
  }, []);
  return /* @__PURE__ */ new Date();
}
function byDay(list) {
  const days = /* @__PURE__ */ new Map();
  for (const r of list) {
    const day = dayOf(new Date(r.startedAt));
    const of = days.get(day);
    if (of) of.push(r);
    else days.set(day, [r]);
  }
  return [...days].sort(([a], [b]) => Number.isNaN(a) ? 1 : Number.isNaN(b) ? -1 : b - a);
}
var count = (n) => typeof n === "number" && n > 0 ? Math.trunc(n) : 0;
function lasted(r) {
  const minutes = Math.round((Date.parse(r.endedAt || "") - Date.parse(r.startedAt)) / 6e4);
  if (!(minutes > 0)) return "";
  const hours = Math.floor(minutes / 60);
  return [hours && `${hours}시간`, minutes % 60 && `${minutes % 60}분`].filter(Boolean).join(" ");
}
function Line({ kit, r, browser }) {
  const id = String(r.recordingId);
  const began = new Date(r.startedAt);
  const facts = [
    lasted(r),
    !!count(r.commands) && `명령 ${count(r.commands)}`,
    r.screen !== "recorded" && kit.word(kit.SCREEN_WORD, r.screen, 20),
    kit.bytes(r.totalBytes)
  ];
  return /* @__PURE__ */ jsx5(
    ListItem,
    {
      "data-recording": id,
      "data-browser": browser,
      onClick: () => {
        if (kit.RECORDING_ID.test(id)) kit.go("recordings", id, browser);
      },
      title: /* @__PURE__ */ jsxs3("span", { className: "pilot-rec", children: [
        /* @__PURE__ */ jsx5("span", { className: "time", children: Number.isNaN(began.getTime()) ? kit.plain(r.startedAt, 40) : `${two(began.getHours())}:${two(began.getMinutes())}` }),
        /* @__PURE__ */ jsx5("span", { className: "id", children: kit.plain(r.sessionId, 64) }),
        /* @__PURE__ */ jsx5(Text3, { color: "muted", children: facts.filter(Boolean).join(" · ") })
      ] }),
      action: /* @__PURE__ */ jsxs3("span", { className: "pilot-badges", children: [
        !!count(r.failed) && /* @__PURE__ */ jsx5(Badge, { color: "danger", children: `실패 ${count(r.failed)}` }),
        !!count(r.denied) && /* @__PURE__ */ jsx5(Badge, { color: "warn", children: `거부 ${count(r.denied)}` }),
        !!count(r.human) && /* @__PURE__ */ jsx5(Badge, { children: `사람 개입 ${count(r.human)}` }),
        r.running && /* @__PURE__ */ jsx5(Badge, { color: "info", children: "진행 중" }),
        r.keep && /* @__PURE__ */ jsx5(Badge, { color: "primary", children: "보관" })
      ] }),
      children: /* @__PURE__ */ jsx5("span", { className: "pilot-line name", children: `에이전트가 붙인 이름: «${kit.nameText(r.sessionName, 40)}»` })
    }
  );
}
function Days({ kit, list, browser }) {
  const now = useToday();
  return byDay(list).map(([day, of]) => {
    const word = dayWord(day, now);
    return /* @__PURE__ */ jsxs3("section", { className: "pilot-day", children: [
      /* @__PURE__ */ jsx5(Heading2, { level: 3, size: "title", children: word }),
      /* @__PURE__ */ jsx5(Card3, { children: /* @__PURE__ */ jsx5(List, { divider: true, wrap: true, size: "sm", "aria-label": word, className: "recordings", children: keyed(of, (r) => r.recordingId).map(([key, r]) => /* @__PURE__ */ jsx5(Line, { kit, r, browser }, key)) }) })
    ] }, String(day));
  });
}

// src/lists.tsx
import { Fragment as Fragment2, jsx as jsx6, jsxs as jsxs4 } from "./ui_vendor.js";
function keyed(list, id) {
  const seen = /* @__PURE__ */ new Map();
  return list.map((item) => {
    const k = String(id(item));
    const n = seen.get(k) || 0;
    seen.set(k, n + 1);
    return [n ? `${k} ${n}` : k, item];
  });
}
function ViewTitle({ children }) {
  return /* @__PURE__ */ jsx6(Heading3, { level: 2, size: "sm", className: "pilot-title", children });
}
function Back({ to, onClick }) {
  return /* @__PURE__ */ jsxs4(Button4, { color: "neutral", onClick, children: [
    /* @__PURE__ */ jsx6(SystemIcon, { name: "chevronLeft" }),
    to
  ] });
}
function Loading() {
  return /* @__PURE__ */ jsxs4("div", { className: "pilot-loading", children: [
    /* @__PURE__ */ jsx6(Spinner, { size: "sm" }),
    /* @__PURE__ */ jsx6(Text4, { color: "muted", children: "불러오는 중…" })
  ] });
}
function Failed({ text, again }) {
  return /* @__PURE__ */ jsx6(
    Alert2,
    {
      color: "danger",
      className: "error",
      action: again && /* @__PURE__ */ jsx6(Button4, { size: "sm", color: "neutral", onClick: again, children: "다시 시도" }),
      children: text
    }
  );
}
function lastOf(s) {
  const last = s.last;
  if (!last || typeof last !== "object" || typeof last.command !== "string") return null;
  const text = (x) => typeof x === "string" && x ? x : void 0;
  return { command: last.command, url: text(last.url), ts: text(last.ts) };
}
var marked = (kit, text, max) => kit.plain(text, max).replace(/[«»]/g, (c) => `\\u{${c.codePointAt(0).toString(16)}}`);
function Doing({ kit, last }) {
  const command = marked(kit, last.command, 210);
  const url = last.url && kit.plain(last.url, 310);
  return /* @__PURE__ */ jsxs4(Text4, { as: "p", className: "doing", children: [
    /* @__PURE__ */ jsxs4("span", { className: "doing-what", title: command, children: [
      /* @__PURE__ */ jsx6("span", { className: "doing-mark", children: "명령: «" }),
      /* @__PURE__ */ jsx6("span", { className: "said", children: command }),
      /* @__PURE__ */ jsx6("span", { className: "doing-mark", children: "»" })
    ] }),
    url && /* @__PURE__ */ jsxs4("span", { className: "doing-page", title: url, children: [
      /* @__PURE__ */ jsx6("span", { className: "doing-dot", children: " · " }),
      /* @__PURE__ */ jsx6("span", { className: "doing-mark", children: "페이지: " }),
      /* @__PURE__ */ jsx6("span", { className: "said", children: url })
    ] })
  ] });
}
function useTwice(kit, part2, ready) {
  const [armed, setArmed] = useState5(null);
  const where = useRef2("");
  useLayoutEffect2(() => {
    if (!armed) return;
    where.current = cornersOf(part2.current);
    const t = setInterval(() => {
      const now = part2.current ? cornersOf(part2.current) : "";
      if (now !== where.current || !now.startsWith(armed.card) || performance.now() - armed.at >= kit.ARMED_MS) setArmed(null);
    }, 100);
    return () => clearInterval(t);
  }, [armed, kit, part2]);
  const focused = !!armed?.focused;
  useEffect4(() => {
    if (!focused || !ready || document.activeElement !== document.body) return;
    part2.current?.querySelector('[data-armed="true"]')?.focus({ preventScroll: true });
  }, [focused, ready, part2]);
  return {
    armed: !!armed,
    /** Whether this press is the second. */
    takes() {
      const now = cornersOf(part2.current);
      if (armed && now === where.current) {
        if (performance.now() - armed.at < SETTLE_MS) return false;
        setArmed(null);
        return true;
      }
      setArmed({ at: performance.now(), card: now.split("|")[0], focused: part2.current.contains(document.activeElement) });
      lockPart(part2.current);
      return false;
    }
  };
}
function SessionCard({
  kit,
  s,
  where,
  label,
  relay,
  close,
  children
}) {
  const { ref, ready, steady } = useSteady(kit);
  const { armed, takes } = useTwice(kit, ref, ready);
  const actions = useRef2(null);
  const [held, setHeld] = useState5(null);
  const press = () => {
    const a = actions.current;
    const what = a.previousElementSibling;
    setHeld(a.offsetLeft > what.offsetLeft ? a.offsetTop - what.offsetTop : null);
    return takes();
  };
  const last = lastOf(s);
  return /* @__PURE__ */ jsx6(
    "article",
    {
      ref,
      className: "session",
      "data-session": kit.plain(s.id, 64),
      "data-remote": relay,
      "data-ready": ready ? "true" : "false",
      "aria-label": label,
      children: /* @__PURE__ */ jsx6(Card4, { children: /* @__PURE__ */ jsx6(CardBody3, { children: /* @__PURE__ */ jsxs4("div", { className: "session-body", children: [
        /* @__PURE__ */ jsxs4("div", { className: "session-what", children: [
          /* @__PURE__ */ jsxs4(Heading3, { level: 3, size: "title", className: "card-head", children: [
            /* @__PURE__ */ jsx6("span", { className: "id", children: kit.plain(s.id, 64) }),
            /* @__PURE__ */ jsxs4("span", { className: "meta", children: [
              ` · ${where} · 탭 ${Array.isArray(s.targets) ? s.targets.length : 0} · 마지막 명령 `,
              /* @__PURE__ */ jsx6(Ago, { kit, ts: last?.ts ?? s.lastActivityAt })
            ] })
          ] }),
          /* @__PURE__ */ jsx6(Text4, { as: "p", color: "muted", className: "name", children: `에이전트가 붙인 이름: «${kit.nameText(s.name)}»` }),
          last && /* @__PURE__ */ jsx6(Doing, { kit, last }),
          /* @__PURE__ */ jsx6(Text4, { as: "p", className: "policy", children: kit.policyLine(s) })
        ] }),
        /* @__PURE__ */ jsx6(SteadyPart, { value: steady, children: /* @__PURE__ */ jsxs4(
          "div",
          {
            ref: actions,
            className: "pilot-actions",
            style: armed && held !== null ? { alignSelf: "start", marginTop: `${held}px` } : void 0,
            children: [
              children,
              close && /* @__PURE__ */ jsx6(
                SteadyButton,
                {
                  danger: true,
                  armed,
                  onPress: () => press() && void close().finally(() => kit.leavePart(ref.current)),
                  children: armed ? "한 번 더 눌러 닫기" : "세션 닫기"
                }
              )
            ]
          }
        ) }),
        armed && /* @__PURE__ */ jsx6(Text4, { as: "p", color: "danger", weight: "semibold", className: "warn", children: "이 세션의 탭을 모두 닫고, 받은 파일이 있으면 삭제합니다. 되돌릴 수 없습니다. 녹화는 남습니다." })
      ] }) }) })
    }
  );
}
function Sessions({ kit, sessions, first, connect }) {
  if (first && !sessions.length) {
    return /* @__PURE__ */ jsxs4(Fragment2, { children: [
      /* @__PURE__ */ jsx6(ViewTitle, { children: "에이전트를 연결하세요" }),
      /* @__PURE__ */ jsx6(Connect, { kit, info: connect }),
      /* @__PURE__ */ jsx6(Text4, { as: "p", color: "muted", children: "에이전트가 세션을 만들면 이 화면에 표시됩니다." })
    ] });
  }
  return /* @__PURE__ */ jsxs4(Fragment2, { children: [
    /* @__PURE__ */ jsx6(ViewTitle, { children: sessions.length ? `열린 세션 ${sessions.length}` : "열린 세션" }),
    !sessions.length && /* @__PURE__ */ jsx6(Card4, { children: /* @__PURE__ */ jsx6(
      EmptyState,
      {
        size: "sm",
        title: "열린 세션이 없습니다",
        action: /* @__PURE__ */ jsx6(Button4, { color: "neutral", size: "sm", onClick: kit.goToConnect, children: "에이전트 연결 방법" }),
        children: "에이전트가 세션을 만들면 표시됩니다."
      }
    ) }),
    keyed(sessions, (s) => s.id).map(([key, s]) => /* @__PURE__ */ jsxs4(
      SessionCard,
      {
        kit,
        s,
        where: kit.plain(s.profile, 40),
        label: `세션 ${s.id}, 에이전트가 붙인 이름 ${kit.nameText(s.name)}`,
        close: () => kit.request("sessions.close", { sessionId: s.id }).then(() => kit.say("")).catch((e) => kit.say(kit.errorText(e), true)),
        children: [
          /* @__PURE__ */ jsx6(Button4, { color: "neutral", onClick: () => void showSession(kit, String(s.id)), children: "에이전트 창 보기" }),
          /* @__PURE__ */ jsx6(Button4, { color: "neutral", onClick: () => kit.go("recordings", s.recordingId, void 0, void 0, "end"), children: "녹화 보기" })
        ]
      },
      key
    ))
  ] });
}
function RemoteSession({ kit, b, s, here }) {
  const relay = String(b.browser);
  const levels = b.levels || [];
  const recording = String(s.recordingId || "");
  return /* @__PURE__ */ jsxs4(
    SessionCard,
    {
      kit,
      s,
      relay,
      where: `원격 ${kit.plain(b.name, 61)} · 프로필 ${kit.plain(s.profile, 60)}`,
      label: `원격 ${kit.plain(b.name, 61)}의 세션 ${kit.plain(s.id, 64)}, 에이전트가 붙인 이름 ${kit.nameText(s.name)}`,
      children: [
        kit.RECORDING_ID.test(recording) && levels.includes("recording.read") && /* @__PURE__ */ jsx6(Button4, { color: "neutral", onClick: () => kit.go("recordings", recording, relay), children: "녹화 보기" }),
        !here && kit.SESSION_ID.test(String(s.id)) && /* @__PURE__ */ jsx6(Button4, { color: "neutral", onClick: () => kit.go("remote", null, relay, String(s.id)), children: levels.includes("screen.view") ? "화면 보기" : "상세 보기" })
      ]
    }
  );
}
function RemoteGroups({ kit, groups, error }) {
  if (error) {
    return /* @__PURE__ */ jsx6(Alert2, { color: "danger", className: "error", children: error });
  }
  return keyed(groups, (g) => g.b.browser).map(([key, { b, got }]) => /* @__PURE__ */ jsxs4("section", { className: "remote-group", "data-remote": String(b.browser), children: [
    /* @__PURE__ */ jsx6(ViewTitle, { children: `원격 · ${kit.plain(b.name, 61)}${got.sessions?.length ? ` ${got.sessions.length}` : ""}` }),
    /* @__PURE__ */ jsx6(Text4, { as: "p", color: "muted", children: kit.presenceLine(b) }),
    got.error ? /* @__PURE__ */ jsx6(Alert2, { color: "danger", className: "error", children: `불러오지 못했습니다. ${kit.errorWithMessage(got.error)}` }) : keyed(got.sessions, (s) => s.id).map(([key2, s]) => /* @__PURE__ */ jsx6(RemoteSession, { kit, b, s }, key2)),
    got.sessions && !got.sessions.length && /* @__PURE__ */ jsx6(Text4, { as: "p", color: "muted", children: "이 기기에서 연 원격 세션이 없습니다" })
  ] }, key));
}
var momentOf = (d) => Number.isInteger(d.seq) && d.seq > 0 ? d.seq : void 0;
function History({ kit, decisions, error }) {
  return /* @__PURE__ */ jsxs4(Fragment2, { children: [
    /* @__PURE__ */ jsx6(ViewTitle, { children: "지난 요청" }),
    error ? /* @__PURE__ */ jsx6(Failed, { text: error, again: () => void kit.again() }) : !decisions ? /* @__PURE__ */ jsx6(Loading, {}) : !decisions.length ? /* @__PURE__ */ jsx6(Card4, { className: "history", children: /* @__PURE__ */ jsx6(EmptyState, { size: "sm", title: "지난 요청이 없습니다" }) }) : /* @__PURE__ */ jsxs4(Table, { "aria-label": "지난 요청", narrow: "stack", className: "history", children: [
      /* @__PURE__ */ jsxs4(TableHeader, { children: [
        /* @__PURE__ */ jsx6(Column, { isRowHeader: true, children: "시간" }),
        /* @__PURE__ */ jsx6(Column, { children: "세션" }),
        /* @__PURE__ */ jsx6(Column, { children: "명령" }),
        /* @__PURE__ */ jsx6(Column, { children: "결과" }),
        /* @__PURE__ */ jsx6(Column, { children: "답한 곳" }),
        /* @__PURE__ */ jsx6(Column, { children: "녹화" })
      ] }),
      /* @__PURE__ */ jsx6(TableBody, { children: decisions.map((d, i) => /* @__PURE__ */ jsxs4(Row, { id: i, children: [
        /* @__PURE__ */ jsx6(Cell, { nowrap: true, children: /* @__PURE__ */ jsx6(Ago, { kit, ts: d.ts }) }),
        /* @__PURE__ */ jsx6(Cell, { children: `${kit.plain(d.sessionId, 64)} «${kit.nameText(d.sessionName, 30)}»` }),
        /* @__PURE__ */ jsx6(Cell, { children: kit.plain(d.command, 30) }),
        /* @__PURE__ */ jsx6(Cell, { children: kit.word(kit.OUTCOME_WORD, d.outcome, 30) }),
        /* @__PURE__ */ jsx6(Cell, { children: d.by ? kit.word(kit.BY_WORD, d.by, 20) : "-" }),
        /* @__PURE__ */ jsx6(Cell, { label: "", children: /* @__PURE__ */ jsx6(
          Button4,
          {
            size: "sm",
            color: "neutral",
            onClick: () => kit.go("recordings", d.recordingId, void 0, void 0, momentOf(d)),
            children: "녹화 보기"
          }
        ) })
      ] }, i)) })
    ] })
  ] });
}
var FILTERS = [
  ["all", "전체"],
  ["failed", "실패"],
  ["kept", "보관"]
];
function Recordings({
  kit,
  data,
  pick
}) {
  const { browsers, recordings, error } = data;
  const [picked, setPicked] = useState5({ of: data });
  const next = picked.of === data ? picked : {};
  const reading = !!(next.browser || next.filter);
  const browser = next.browser ?? data.browser;
  const filter = next.filter ?? data.filter;
  const choose = (change) => {
    setPicked({ ...next, of: data, ...change });
    pick(change);
  };
  const [text, setText] = useState5(data.text);
  const field = useRef2(null);
  const search = (t) => {
    setText(t);
    pick({ text: t });
  };
  const q = text.trim().toLowerCase();
  const shown = recordings.filter(
    (r) => !q || `${r.sessionName} ${r.sessionId} ${r.recordingId}`.toLowerCase().includes(q)
  );
  const where = browser === "local" ? "" : ` · ${browsers.find(([b]) => b === browser)?.[1]}에 저장됨`;
  return /* @__PURE__ */ jsxs4(Fragment2, { children: [
    /* @__PURE__ */ jsx6(ViewTitle, { children: "녹화" }),
    /* @__PURE__ */ jsxs4("div", { className: "pilot-tools", children: [
      browsers.length > 1 && /* @__PURE__ */ jsx6(Field2, { label: "브라우저", children: /* @__PURE__ */ jsx6(NativeSelect, { "data-at-once": "true", value: browser, onChange: (e) => choose({ browser: e.target.value }), children: browsers.map(([b, name]) => /* @__PURE__ */ jsx6("option", { value: b, children: name }, b)) }) }),
      /* @__PURE__ */ jsx6(SegmentedControl, { "aria-label": "필터", value: filter, onChange: (f) => choose({ filter: String(f) }), children: FILTERS.map(([f, w]) => /* @__PURE__ */ jsx6(Segment, { value: f, children: w }, f)) }),
      /* @__PURE__ */ jsx6(
        SearchInput,
        {
          ref: field,
          className: "pilot-search",
          "aria-label": "세션 이름 또는 ID 검색",
          placeholder: "세션 이름 또는 ID 검색",
          defaultValue: data.text,
          onInput: (e) => search(e.currentTarget.value),
          onClear: () => {
            field.current.value = "";
            search("");
          }
        }
      )
    ] }),
    reading ? /* @__PURE__ */ jsx6(Loading, {}) : error ? /* @__PURE__ */ jsx6(Failed, { text: error, again: () => void kit.again() }) : shown.length ? /* @__PURE__ */ jsx6(Days, { kit, list: shown, browser }) : /* @__PURE__ */ jsx6(Card4, { children: q && data.total ? /* @__PURE__ */ jsx6("div", { className: "pilot-block", children: /* @__PURE__ */ jsx6(Loading, {}) }) : /* @__PURE__ */ jsx6(EmptyState, { size: "sm", title: "녹화가 없습니다", children: q || filter !== "all" ? "검색어나 필터를 변경하세요." : void 0 }) }),
    !reading && !error && !q && data.total && /* @__PURE__ */ jsxs4("div", { className: "pilot-loading", children: [
      /* @__PURE__ */ jsx6(Button4, { color: "neutral", loading: !!next.more, onClick: () => choose({ more: true }), children: "더 보기" }),
      /* @__PURE__ */ jsx6(Text4, { color: "muted", children: `전체 ${data.total}개 중 ${recordings.length}개` })
    ] }),
    !reading && !error && /* @__PURE__ */ jsx6(Text4, { as: "p", color: "muted", children: `저장 공간 ${kit.bytes(data.totalBytes)}${data.keptBytes ? ` (보관 ${kit.bytes(data.keptBytes)})` : ""}${where}` })
  ] });
}

// src/part.tsx
import { Alert as Alert3, Heading as Heading4 } from "./ui_vendor.js";
import { createContext as createContext2, useRef as useRef3, useState as useState6 } from "./ui_vendor.js";
import { Fragment as Fragment3, jsx as jsx7, jsxs as jsxs5 } from "./ui_vendor.js";
var SavingContext = createContext2({ current: false });
var EditedContext = createContext2({ current: false });
var ChangedContext = createContext2(() => {
});
function Part({
  read: read2,
  nth,
  children,
  wrap = (x) => x
}) {
  const edited = useRef3(false);
  const saving = useRef3(false);
  const text = JSON.stringify(read2);
  const [shown, setShown] = useState6({ nth, text, key: 0, lost: false });
  if (shown.nth !== nth) {
    const stays = (edited.current || saving.current) && shown.text === text;
    const lost = edited.current && !stays;
    if (!stays) edited.current = saving.current = false;
    setShown({ nth, text, key: stays ? shown.key : shown.key + 1, lost });
  }
  return /* @__PURE__ */ jsxs5(Fragment3, { children: [
    shown.lost && wrap(
      /* @__PURE__ */ jsx7(Alert3, { color: "warn", live: "polite", children: "다른 곳에서 변경해 새 값을 표시합니다. 수정하던 내용은 저장하지 않았습니다." })
    ),
    /* @__PURE__ */ jsx7(EditedContext, { value: edited, children: /* @__PURE__ */ jsx7(SavingContext, { value: saving, children }) }, shown.key)
  ] });
}
function Title({ level, children }) {
  return /* @__PURE__ */ jsx7(Heading4, { level, size: level === 2 ? "sm" : "title", children });
}

// src/devices.tsx
import { Fragment as Fragment4, jsx as jsx8, jsxs as jsxs6 } from "./ui_vendor.js";
var inList = (line) => /* @__PURE__ */ jsx8(ListItem2, { title: line });
function useRow(kit, data, editing) {
  const { ref, ready, steady } = useSteady(kit);
  const edited = useContext2(EditedContext);
  const made = useRef4(false);
  useLayoutEffect3(() => {
    const holds = editing && !made.current;
    edited.current = holds;
    const set = ref.current.dataset;
    Object.assign(set, data, { ready: String(ready) });
    if (holds) set.dirty = "true";
    else delete set.dirty;
  });
  return {
    steady,
    rootRef: ref,
    touch: () => {
      made.current = false;
    },
    done: () => {
      made.current = true;
      edited.current = false;
      delete ref.current?.dataset.dirty;
      void kit.render();
    }
  };
}
function MemberRow({ kit, m, account }) {
  const { plain } = kit;
  const [naming, setNaming] = useState7(false);
  const [armed, setArmed] = useState7(false);
  const armedAt = useRef4(0);
  const field = useRef4(null);
  const { steady, rootRef, done, touch } = useRow(kit, { member: plain(m.id, 18) }, naming);
  useEffect5(() => {
    if (!armed) return;
    const t = setTimeout(() => setArmed(false), kit.ARMED_MS);
    return () => clearTimeout(t);
  }, [armed, kit]);
  const named = useRef4(false);
  useEffect5(() => {
    if (naming) field.current?.focus();
    else if (named.current) {
      rootRef.current.tabIndex = -1;
      rootRef.current.focus();
    }
    named.current = naming;
  }, [naming, rootRef]);
  const me = m.id === account.me;
  const by = account.members.find((x) => x.id === m.addedBy);
  const added = m.addedBy ? `${by ? plain(by.name, 64) : plain(m.addedBy, 18)}` : "";
  const kind = m.kind === "relay" ? "릴레이" : m.kind === "device" ? "기기" : plain(m.kind, 10);
  const mayChange = m.alive && account.manages.length > 0 && kit.MEMBER_ID.test(String(m.id));
  const shown = String(m.name ?? "");
  const asLogged = !shown.includes("\\") && !shown.endsWith("…") && plain(shown, 64) === shown;
  const rename = () => {
    const name = field.current.value.trim();
    if (!name || [...name].length > 64) {
      kit.say("이름을 1~64자로 입력하세요", true);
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
  return /* @__PURE__ */ jsx8(SteadyPart, { value: steady, children: /* @__PURE__ */ jsxs6(
    ListItem2,
    {
      rootRef,
      title: /* @__PURE__ */ jsxs6("span", { className: "pilot-held", children: [
        /* @__PURE__ */ jsx8("span", { className: "name", children: plain(m.name, 64) + (me ? " (이 기기)" : "") }),
        !m.alive && /* @__PURE__ */ jsx8(Badge2, { color: "danger", children: "폐기됨" })
      ] }),
      action: mayChange && !naming ? /* @__PURE__ */ jsxs6(Fragment4, { children: [
        /* @__PURE__ */ jsx8(SteadyButton, { size: "sm", change: "rename-open", onPress: () => setNaming(true), children: "이름 바꾸기" }),
        !me && /* @__PURE__ */ jsx8(SteadyButton, { size: "sm", danger: true, change: "remove", armed, onPress: remove, children: armed ? "한 번 더 눌러 폐기" : "폐기" })
      ] }) : void 0,
      footer: naming ? /* @__PURE__ */ jsxs6("div", { className: "pilot-row-actions", children: [
        /* @__PURE__ */ jsx8(Field3, { label: `${plain(m.name, 64)}의 새 이름`, children: /* @__PURE__ */ jsx8(
          TextInput2,
          {
            ref: field,
            onChange: touch,
            maxLength: 64,
            defaultValue: asLogged ? shown : "",
            placeholder: asLogged ? void 0 : `새 이름 (현재: ${plain(shown, 64)})`
          }
        ) }),
        /* @__PURE__ */ jsx8(SteadyButton, { primary: true, change: "rename", onPress: rename, children: "이름 저장" }),
        /* @__PURE__ */ jsx8(Button5, { color: "neutral", onClick: () => setNaming(false), children: "취소" })
      ] }) : armed ? /* @__PURE__ */ jsx8(Text5, { as: "p", color: "danger", weight: "semibold", className: "warn", children: `폐기하면 ${plain(m.name, 64)} ${kind}가 계정에서 제거되고 계정 키가 교체됩니다. 되돌릴 수 없습니다. 다시 사용하려면 새로 짝짓기하세요.` }) : void 0,
      children: [
        `${kind} · `,
        /* @__PURE__ */ jsx8("span", { className: "id", children: plain(m.id, 18) }),
        ` · ${added ? `추가한 기기: ${added}` : "계정을 만든 기기"} · ${plain(m.os, 20)}`,
        account.relays.some((r) => r.id === m.id) && /* @__PURE__ */ jsx8(RelayState, { kit, presence: account.presence, id: m.id })
      ]
    }
  ) });
}
function RelayState({ kit, presence, id }) {
  const p = Array.isArray(presence) ? presence.find((x) => x.relay === id) : null;
  return /* @__PURE__ */ jsx8("span", { className: "pilot-line pilot-state", children: p ? /* @__PURE__ */ jsxs6(Fragment4, { children: [
    "서버가 알려 준 상태: ",
    /* @__PURE__ */ jsx8(StatusDot, { color: p.online === true ? "success" : void 0, children: p.online === true ? "연결됨" : "연결 끊김" }),
    ` · 버전 ${kit.nameText(p.version, 40)}`,
    p.lastSeen && /* @__PURE__ */ jsxs6(Fragment4, { children: [
      " · 마지막 연결 ",
      /* @__PURE__ */ jsx8(Ago, { kit, ts: p.lastSeen })
    ] })
  ] }) : p === void 0 ? "연결 상태 정보 없음" : "연결 상태를 불러오지 못했습니다" });
}
function GrantRow({ kit, relay, device, held, account }) {
  const { plain, LEVEL_WORD } = kit;
  const manages = account.manages.includes(relay.id);
  const mine = device.id === account.me;
  const missing = manages ? kit.GIVABLE.filter((l) => !held.includes(l)) : [];
  const [picked, setPicked] = useState7(null);
  const select = useRef4(null);
  const { steady, rootRef, done, touch } = useRow(kit, { relay: relay.id, device: device.id }, picked !== null);
  const danger = kit.LEVEL_DANGER[picked ?? missing[0] ?? ""];
  const params = (level) => ({ relay: relay.id, device: device.id, levels: [level] });
  const wordOf = (l) => kit.word(LEVEL_WORD, l, 30);
  return /* @__PURE__ */ jsx8(SteadyPart, { value: steady, children: /* @__PURE__ */ jsx8(
    ListItem2,
    {
      rootRef,
      title: plain(device.name, 64) + (mine ? " (이 기기)" : ""),
      footer: /* @__PURE__ */ jsxs6("div", { className: "pilot-stack", children: [
        /* @__PURE__ */ jsxs6("div", { className: "pilot-row-actions held", children: [
          held.map((l) => /* @__PURE__ */ jsxs6("span", { className: "pilot-held", "data-level": l, children: [
            /* @__PURE__ */ jsx8(Badge2, { children: wordOf(l) }),
            (manages || mine) && /* @__PURE__ */ jsx8(
              SteadyButton,
              {
                size: "sm",
                danger: true,
                change: "ungrant",
                label: `${plain(device.name, 64)}의 ${plain(relay.name, 64)} ${wordOf(l)} 권한 제거`,
                onPress: () => kit.change("account.ungrant", params(l), done),
                children: "제거"
              }
            )
          ] }, l)),
          !held.length && /* @__PURE__ */ jsx8(Text5, { color: "muted", children: "권한 없음" })
        ] }),
        missing.length > 0 && /* @__PURE__ */ jsxs6(Fragment4, { children: [
          /* @__PURE__ */ jsxs6("div", { className: "pilot-row-actions", children: [
            /* @__PURE__ */ jsx8(
              NativeSelect2,
              {
                ref: select,
                "aria-label": `${plain(device.name, 64)}에 추가할 ${plain(relay.name, 64)} 권한`,
                onChange: (e) => {
                  touch();
                  setPicked(e.target.value);
                },
                children: missing.map((l) => /* @__PURE__ */ jsx8("option", { value: l, children: wordOf(l) }, l))
              }
            ),
            /* @__PURE__ */ jsx8(
              SteadyButton,
              {
                danger: !!danger,
                change: "grant",
                onPress: () => kit.change("account.grant", params(select.current.value), done),
                children: "권한 추가"
              }
            )
          ] }),
          /* @__PURE__ */ jsx8(Text5, { as: "p", color: "danger", weight: "semibold", className: "warn", hidden: !danger, children: danger || "" })
        ] })
      ] })
    }
  ) });
}
function Audit({ kit, relay }) {
  const [lines, setLines] = useState7(null);
  const show = () => {
    kit.request("account.audit", { browser: relay.id, limit: 100 }).then((r) => {
      const events = r?.events;
      setLines((Array.isArray(events) ? events : []).map(kit.auditLine));
    }).catch((e) => kit.say(`감사 기록을 불러오지 못했습니다. ${kit.errorWithMessage(e)}`, true));
  };
  return /* @__PURE__ */ jsxs6("div", { className: "audit pilot-stack", "data-relay": relay.id, children: [
    /* @__PURE__ */ jsxs6("div", { className: "pilot-row-actions", children: [
      /* @__PURE__ */ jsx8(Button5, { color: "neutral", "data-audit": relay.id, onClick: show, title: kit.plain(relay.name, 64), children: /* @__PURE__ */ jsx8("span", { className: "pilot-cut", children: `감사 기록 보기: ${kit.plain(relay.name, 64)}` }) }),
      /* @__PURE__ */ jsx8(Text5, { color: "muted", className: "id pilot-beside", children: kit.plain(relay.id, 18) })
    ] }),
    lines && !lines.length && /* @__PURE__ */ jsx8(Text5, { color: "muted", children: "감사 기록이 없습니다" }),
    !!lines?.length && /* @__PURE__ */ jsx8(Card5, { children: /* @__PURE__ */ jsx8(CardBody4, { children: /* @__PURE__ */ jsx8("ol", { className: "audit-lines pilot-mono", children: lines.map((line, i) => /* @__PURE__ */ jsx8("li", { children: /* @__PURE__ */ jsx8(Text5, { children: line }) }, i)) }) }) })
  ] });
}
function Devices({ kit, account, nth }) {
  if (!account) {
    return /* @__PURE__ */ jsxs6(Fragment4, { children: [
      /* @__PURE__ */ jsx8(ViewTitle, { children: "기기" }),
      /* @__PURE__ */ jsx8(Card5, { children: /* @__PURE__ */ jsx8(EmptyState2, { title: "이 기기는 Pegboard 계정에 연결되어 있지 않습니다", children: "터미널에서 pegboard login을 실행한 뒤 Pegboard를 다시 시작하세요." }) })
    ] });
  }
  const { me, manages, members, relays, devices } = account;
  const audits = relays.filter((r) => manages.includes(r.id));
  return /* @__PURE__ */ jsxs6("div", { className: "pilot-settings", children: [
    /* @__PURE__ */ jsxs6("section", { className: "pilot-part", children: [
      /* @__PURE__ */ jsx8(ViewTitle, { children: "기기" }),
      /* @__PURE__ */ jsx8(Card5, { children: /* @__PURE__ */ jsx8(List2, { divider: true, wrap: true, className: "members", "aria-label": "기기와 릴레이", children: keyed(members, (m) => m.id).map(([key, m]) => /* @__PURE__ */ jsx8(Part, { read: [m, me, manages], nth, wrap: inList, children: /* @__PURE__ */ jsx8(MemberRow, { kit, m, account }) }, key)) }) }),
      /* @__PURE__ */ jsx8(Text5, { as: "p", color: "muted", children: "새 기기를 추가하려면 그 기기에서 pegboard login을 실행하고, 나온 코드를 이 기기의 터미널에서 pegboard approve <코드>로 승인하세요." })
    ] }),
    /* @__PURE__ */ jsxs6("section", { className: "pilot-part", children: [
      /* @__PURE__ */ jsx8(Title, { level: 3, children: "권한" }),
      !manages.length && /* @__PURE__ */ jsx8(Alert4, { color: "info", children: "권한을 변경하려면 릴레이의 관리(manage) 권한이 필요합니다." }),
      keyed(relays, (r) => r.id).map(([key, r]) => /* @__PURE__ */ jsxs6("div", { className: "pilot-stack", children: [
        /* @__PURE__ */ jsx8(Text5, { as: "p", weight: "semibold", children: `릴레이 ${kit.plain(r.name, 64)}` }),
        /* @__PURE__ */ jsx8(Card5, { children: /* @__PURE__ */ jsx8(List2, { divider: true, wrap: true, "aria-label": `릴레이 ${kit.plain(r.name, 64)}의 권한`, children: keyed(devices, (d) => d.id).map(([dkey, d]) => {
          const g = account.grants.find((x) => x.relay === r.id && x.device === d.id);
          const held = Array.isArray(g?.levels) ? g.levels.map(String) : [];
          return /* @__PURE__ */ jsx8(Part, { read: [held, r.name, d.name, me, manages], nth, wrap: inList, children: /* @__PURE__ */ jsx8(GrantRow, { kit, relay: r, device: d, held, account }) }, dkey);
        }) }) })
      ] }, key))
    ] }),
    audits.length > 0 && /* @__PURE__ */ jsxs6("section", { className: "pilot-part", children: [
      /* @__PURE__ */ jsx8(Title, { level: 3, children: "릴레이 감사 기록" }),
      audits.map((r) => /* @__PURE__ */ jsx8(Audit, { kit, relay: r }, r.id))
    ] })
  ] });
}

// src/recording.tsx
import { Badge as Badge3, Button as Button6, Card as Card6, ConfirmDialog, EmptyState as EmptyState3, Heading as Heading6, List as List4, ListItem as ListItem4, Text as Text7, ToggleButton as ToggleButton2 } from "./ui_vendor.js";
import { useEffect as useEffect7, useRef as useRef6, useState as useState9 } from "./ui_vendor.js";

// src/replay.tsx
import { Accordion, AccordionItem, Heading as Heading5, List as List3, ListItem as ListItem3, SystemIcon as SystemIcon2, Text as Text6, ToggleButton } from "./ui_vendor.js";
import { memo, useCallback, useEffect as useEffect6, useImperativeHandle, useLayoutEffect as useLayoutEffect4, useMemo, useRef as useRef5, useState as useState8 } from "./ui_vendor.js";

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
import { Fragment as Fragment5, jsx as jsx9, jsxs as jsxs7 } from "./ui_vendor.js";
var NO_SCREEN = {
  pruned: "화면 삭제됨",
  capped: "화면 기록 중지(용량 한도)",
  off: "화면 기록 꺼짐",
  missing: "화면 없음"
};
var SIGN = {
  failed: /* @__PURE__ */ jsx9(SystemIcon2, { name: "close" }),
  // (Not in @develma/ui: lucide's "ban" and "user-round".)
  denied: /* @__PURE__ */ jsxs7("svg", { viewBox: "0 0 24 24", "aria-hidden": "true", children: [
    /* @__PURE__ */ jsx9("circle", { cx: "12", cy: "12", r: "10" }),
    /* @__PURE__ */ jsx9("path", { d: "M4.9 4.9l14.2 14.2" })
  ] }),
  human: /* @__PURE__ */ jsxs7("svg", { viewBox: "0 0 24 24", "aria-hidden": "true", children: [
    /* @__PURE__ */ jsx9("circle", { cx: "12", cy: "8", r: "5" }),
    /* @__PURE__ */ jsx9("path", { d: "M20 21a8 8 0 0 0-16 0" })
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
    const count2 = (kind) => listOf(model.incidents).filter((i) => i.kind === kind).length;
    const parts2 = [
      `${clock(m.startedAt)}–${m.endedAt ? clock(m.endedAt) : "진행 중"}`,
      `명령 ${listOf(model.actions).filter((a) => a.kind !== "human").length}`
    ];
    for (const [word, kind] of [["실패", "failed"], ["거부", "denied"], ["사람 개입", "human"]]) {
      if (count2(kind)) parts2.push(`${word} ${count2(kind)}`);
    }
    if (m.screen === "pruned" || m.screen === "capped") parts2.push(NO_SCREEN[m.screen]);
    if (m.screen === "none") parts2.push("화면 기록 없음");
    parts2.push(m.recordingId || "");
    summary = parts2.join(" · ");
  }
  return /* @__PURE__ */ jsxs7("div", { className: "pilot-stack", children: [
    /* @__PURE__ */ jsx9(Heading5, { level: 1, size: "sm", className: "pilot-title", children: !model ? "녹화" : when ? /* @__PURE__ */ jsxs7(Fragment5, { children: [
      /* @__PURE__ */ jsx9("span", { className: "id", children: nameText(m.sessionId) }),
      ` · ${when(m.startedAt)}`
    ] }) : `세션 ‘${nameText(m.sessionName || m.sessionId)}’` }),
    model && when && /* @__PURE__ */ jsx9(Text6, { as: "p", color: "muted", className: "replay-name", children: `에이전트가 붙인 이름: «${nameText(m.sessionName)}»` }),
    summary && /* @__PURE__ */ jsx9(Text6, { as: "p", id: "summary", color: "muted", children: summary })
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
  at: at2,
  actions,
  kinds,
  current,
  onClick
}) {
  const titles = at2.indexes.map((i) => markTitle(actions[i], kinds[i]));
  const seqs = at2.indexes.map((i) => String(actions[i].seq));
  return /* @__PURE__ */ jsx9(
    "button",
    {
      type: "button",
      className: `mark ${at2.kind}`,
      "data-kind": at2.more ? void 0 : at2.kind,
      "data-seq": at2.more ? void 0 : seqs[0],
      "data-seqs": at2.more ? seqs.join(" ") : void 0,
      title: titles.join("\n"),
      "aria-label": at2.more ? `+${titles.length} 동작: ${titles.join(", ")}` : titles[0],
      "aria-current": current ? "true" : "false",
      style: { left: `${at2.left}%`, top: `${-9 + at2.row * ROW_HEIGHT}px` },
      onClick: () => onClick(at2),
      children: at2.more ? `+${at2.indexes.length}` : SIGN[at2.kind]
    }
  );
});
function Timeline({ model, actions, kinds, index, onMark }) {
  const line = useRef5(null);
  const [width, setWidth] = useState8(800);
  const [open, setOpen] = useState8(null);
  useLayoutEffect4(() => {
    const measure2 = () => setWidth(line.current.clientWidth || 800);
    measure2();
    const seen = new ResizeObserver(measure2);
    seen.observe(line.current);
    return () => seen.disconnect();
  }, []);
  const { marks, rows } = useMemo(() => marksOf(positions(model, actions), kinds, width), [model, actions, kinds, width]);
  const latest = useRef5(onMark);
  useLayoutEffect4(() => {
    latest.current = onMark;
  });
  const click = useCallback((at2) => {
    if (at2.more) setOpen(at2.indexes[0]);
    else latest.current(at2.indexes[0]);
  }, []);
  const listed = open !== null && marks.find((m) => m.more && m.indexes.includes(open))?.indexes || [];
  return /* @__PURE__ */ jsxs7(Fragment5, { children: [
    /* @__PURE__ */ jsx9("div", { id: "timeline", ref: line, role: "group", "aria-label": "타임라인", style: { height: `${34 + (rows - 1) * ROW_HEIGHT}px` }, children: marks.map((at2, n) => /* @__PURE__ */ jsx9(Mark, { at: at2, actions, kinds, current: at2.indexes.includes(index), onClick: click }, n)) }),
    /* @__PURE__ */ jsx9("div", { id: "mark-list", hidden: !listed.length, children: /* @__PURE__ */ jsx9(List3, { "aria-label": "겹친 동작", size: "sm", wrap: true, children: listed.map((i) => /* @__PURE__ */ jsx9(
      ListItem3,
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
  const row = useRef5(null);
  useLayoutEffect4(() => {
    const pane = row.current.closest("#list-pane");
    if (!current || !pane) return;
    const [r, p] = [row.current, pane].map((e) => e.getBoundingClientRect());
    if (r.top < p.top) pane.scrollTop += r.top - p.top;
    else if (r.bottom > p.bottom) pane.scrollTop += r.top < p.bottom + r.height ? r.bottom - p.bottom : r.top - p.top - p.height / 3;
  }, [current]);
  return /* @__PURE__ */ jsx9(
    ListItem3,
    {
      rootRef: row,
      "data-seq": String(a.seq),
      "data-kind": kind,
      "data-screen": off ? "off" : void 0,
      isCurrent: current ? "true" : void 0,
      onClick: () => onSelect(i),
      icon: /* @__PURE__ */ jsx9("span", { className: "sign", "data-kind": kind, children: SIGN[kind] }),
      title: /* @__PURE__ */ jsxs7(Fragment5, { children: [
        /* @__PURE__ */ jsx9("span", { className: "time", children: clock(a.ts) }),
        " ",
        /* @__PURE__ */ jsxs7("span", { className: "what", children: [
          describe(a),
          off && /* @__PURE__ */ jsxs7(Fragment5, { children: [
            " ",
            /* @__PURE__ */ jsx9("span", { className: "off-sign", title: NO_SCREEN.off, role: "img", "aria-label": NO_SCREEN.off, children: /* @__PURE__ */ jsx9(SystemIcon2, { name: "eyeOff" }) })
          ] })
        ] })
      ] }),
      children: (a.error || a.url) && /* @__PURE__ */ jsxs7(Fragment5, { children: [
        a.error && /* @__PURE__ */ jsx9("span", { className: "detail", children: a.error }),
        a.url && /* @__PURE__ */ jsx9("span", { className: "detail", children: a.url })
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
  const [at2, setAt] = useState8(start);
  const [had, setHad] = useState8({ length: actions.length, follow });
  const [gone, setGone] = useState8(null);
  if (had.length !== actions.length || had.follow !== follow) {
    setHad({ length: actions.length, follow });
    if (!had.length && actions.length) setAt(start());
    else if (follow) {
      setAt({ ...at2, mark: null, index: Math.max(0, actions.length - 1) });
      setGone(null);
    }
  }
  const change = (to) => {
    setGone(null);
    if (to.index !== void 0 && to.index !== at2.index) onPick?.();
    setAt({ ...at2, mark: null, ...to });
  };
  const select = (i, side = "before", mark = null) => {
    if (i >= 0 && i < actions.length) change({ index: i, side, tab: null, mark });
  };
  const clickMark = (i) => select(i, at2.mark === i && at2.side === "before" && at2.tab === null ? "after" : "before", i);
  const now = useRef5({ at: at2, select });
  useLayoutEffect4(() => {
    now.current = { at: at2, select };
  });
  const choose = useCallback((i) => now.current.select(i), []);
  useEffect6(() => {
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
  const action = actions[at2.index];
  const view = views[at2.index];
  const target = at2.tab ?? (action?.targetId && view?.tabs?.[action.targetId] ? action.targetId : tabs[0]) ?? null;
  const shownTab = target ? view?.tabs?.[target] : void 0;
  const screen = action && (at2.side === "after" && shownTab?.after || shownTab?.before) || { kind: "missing" };
  const frame = screen.kind === "frame" && FRAME_NAME.test(screen.name || "") && gone !== screen.name ? screen.name : null;
  const reason = Object.hasOwn(NO_SCREEN, screen.kind) ? screen.kind : "missing";
  const info = [];
  if (action) {
    info.push(at2.side === "before" ? "동작 전" : "동작 후", describe(action));
    if (screen.late) info.push(`동작 후 화면 없음 · ${clock(screen.ts)}의 화면`);
    else if (screen.ts) info.push(clock(screen.ts));
    if (screen.url) info.push(screen.url);
  }
  const labels = new Map(listOf(model.tabInfo).map((t) => [t.targetId, t.label]));
  const tabName = (t) => {
    const tv = view?.tabs?.[t];
    const url = tv && (at2.side === "after" && tv.afterUrl || tv.url);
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
  useLayoutEffect4(() => {
    const d = root.dataset;
    if (action) Object.assign(d, { seq: String(action.seq), side: at2.side, tab: target || "" });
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
  return /* @__PURE__ */ jsx9("div", { className: "replay-view", children: /* @__PURE__ */ jsxs7("div", { id: "main", children: [
    /* @__PURE__ */ jsxs7("section", { id: "stage", "aria-label": "화면", children: [
      /* @__PURE__ */ jsxs7("div", { id: "screen", children: [
        /* @__PURE__ */ jsx9(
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
        /* @__PURE__ */ jsx9("p", { id: "no-frame", hidden: !!frame, "data-reason": frame ? void 0 : reason, children: frame ? "" : NO_SCREEN[reason] })
      ] }),
      /* @__PURE__ */ jsx9(Text6, { as: "p", id: "frame-info", color: "muted", "data-late": screen.late ? "true" : "false", children: info.join(" · ") }),
      /* @__PURE__ */ jsxs7("div", { id: "controls", children: [
        /* @__PURE__ */ jsx9("div", { id: "tabs", role: "group", "aria-label": "탭", children: tabs.map((t, n) => {
          const name = tabName(t);
          return /* @__PURE__ */ jsx9("span", { "data-target": t, title: name.title, children: /* @__PURE__ */ jsx9(
            ToggleButton,
            {
              size: "sm",
              isSelected: t === target,
              onChange: () => change({ tab: action?.targetId === t ? null : t }),
              children: /* @__PURE__ */ jsx9("span", { className: "pilot-tab", children: `${n + 1}: ${name.text}` })
            }
          ) }, t);
        }) }),
        /* @__PURE__ */ jsxs7("div", { id: "sides", role: "group", "aria-label": "동작 전후", children: [
          /* @__PURE__ */ jsx9("span", { id: "before", children: /* @__PURE__ */ jsx9(ToggleButton, { size: "sm", isSelected: at2.side === "before", onChange: () => change({ side: "before" }), children: "동작 전" }) }),
          /* @__PURE__ */ jsx9("span", { id: "after", children: /* @__PURE__ */ jsx9(ToggleButton, { size: "sm", isSelected: at2.side === "after", onChange: () => change({ side: "after" }), children: "동작 후" }) })
        ] })
      ] }),
      /* @__PURE__ */ jsx9(Timeline, { model, actions, kinds, index: action ? at2.index : -1, onMark: clickMark }),
      /* @__PURE__ */ jsx9("div", { hidden: !lines.length, children: /* @__PURE__ */ jsx9(Accordion, { children: /* @__PURE__ */ jsx9(AccordionItem, { title: "이 동작 전후의 네트워크와 콘솔", headingLevel: 2, children: /* @__PURE__ */ jsx9("ol", { id: "extra-lines", children: lines.map(([kind, text], i) => /* @__PURE__ */ jsx9("li", { "data-kind": kind, children: text }, i)) }) }) }) }),
      /* @__PURE__ */ jsx9("p", { id: "replay-live", className: "pilot-said", "aria-live": "polite", children: info.join(", ") })
    ] }),
    /* @__PURE__ */ jsxs7("aside", { id: "list-pane", "aria-label": "동작 목록", children: [
      /* @__PURE__ */ jsx9(Heading5, { level: 2, size: "title", children: "동작 목록" }),
      /* @__PURE__ */ jsx9(List3, { className: "actions-list", size: "sm", wrap: true, emptyState: "동작이 없습니다", children: actions.length ? actions.map((a, i) => {
        const tv = a.targetId ? views[i]?.tabs?.[a.targetId] : void 0;
        const off = tv?.before?.kind === "off" && (tv.after || tv.before).kind === "off";
        return /* @__PURE__ */ jsx9(Step, { a, i, kind: kinds[i], off, current: i === at2.index, onSelect: choose }, i);
      }) : null })
    ] })
  ] }) });
}

// src/recording.tsx
import { Fragment as Fragment6, jsx as jsx10, jsxs as jsxs8 } from "./ui_vendor.js";
var BY = { command: "명령", human: "사람 개입", other: "기타" };
function Visits({ kit, model, near }) {
  const label = new Map((model.tabInfo || []).map((t) => [t.targetId, t.label]));
  return /* @__PURE__ */ jsxs8("section", { className: "visits pilot-stack", children: [
    /* @__PURE__ */ jsx10(Heading6, { level: 2, size: "title", children: "방문한 페이지" }),
    /* @__PURE__ */ jsx10(Card6, { children: /* @__PURE__ */ jsx10(List4, { divider: true, wrap: true, emptyState: /* @__PURE__ */ jsx10(EmptyState3, { size: "sm", title: "방문한 페이지가 없습니다" }), children: model.visits?.length ? model.visits.map((v, i) => {
      const shown = kit.plain(v.url, 2e3);
      const same = shown === String(v.url);
      return /* @__PURE__ */ jsx10(
        ListItem4,
        {
          className: "visit",
          "data-by": String(v.by),
          title: /* @__PURE__ */ jsx10("span", { className: "url", children: shown }),
          onClick: () => near(v.ts),
          action: /* @__PURE__ */ jsx10(
            "span",
            {
              className: "copy",
              title: same ? void 0 : "보이지 않는 문자가 있거나 너무 길어 복사할 수 없습니다",
              children: /* @__PURE__ */ jsx10(
                Button6,
                {
                  size: "sm",
                  color: "neutral",
                  disabled: !same,
                  onClick: () => kit.send("copy", String(v.url)).then(() => kit.say("주소를 복사했습니다")).catch((e) => kit.say(kit.errorText(e), true)),
                  children: "복사"
                }
              )
            }
          ),
          children: `${kit.clock(v.ts)} · ${kit.plain(label.get(v.targetId) || "탭", 60)} · ${kit.word(BY, v.by, 20)}`
        },
        i
      );
    }) : null }) })
  ] });
}
function Changes({ kit, id, model, running }) {
  const [kept2, setKept] = useState9(null);
  const [asking, setAsking] = useState9(false);
  const keep = kept2?.of === model && kept2 ? kept2.keep : !!model?.manifest?.keep;
  return /* @__PURE__ */ jsxs8(Fragment6, { children: [
    /* @__PURE__ */ jsx10(
      Button6,
      {
        id: "keep",
        color: "neutral",
        "data-keep": keep ? "true" : "false",
        onClick: () => kit.request("recordings.keep", { recordingId: id, keep: !keep }).then(() => setKept({ of: model, keep: !keep })).catch((e) => kit.say(kit.errorText(e), true)),
        children: keep ? "보관 해제" : "보관"
      }
    ),
    /* @__PURE__ */ jsx10("span", { className: "pilot-slot", title: running ? "진행 중인 녹화는 삭제할 수 없습니다" : void 0, children: /* @__PURE__ */ jsx10(Button6, { id: "delete", color: "danger", disabled: running, onClick: () => setAsking(true), children: "삭제" }) }),
    /* @__PURE__ */ jsx10(
      ConfirmDialog,
      {
        isOpen: asking,
        onOpenChange: setAsking,
        tone: "danger",
        title: "녹화를 삭제할까요?",
        description: "화면과 동작 기록이 모두 삭제되며 되돌릴 수 없습니다.",
        confirmLabel: "삭제",
        errorMessage: (e) => `삭제하지 못했습니다. ${kit.errorText(e)}`,
        onConfirm: () => kit.request("recordings.delete", { recordingId: id }).then(() => kit.go("recordings"))
      }
    )
  ] });
}
function Recording({ kit, id, browser, at: at2 }) {
  const local = browser === "local";
  const [model, setModel] = useState9(null);
  const [error, setError] = useState9(null);
  const [root, setRoot] = useState9(null);
  const view = useRef6(null);
  useEffect7(() => {
    let alive = true;
    let shape = "";
    const read2 = async () => {
      const m = await (local ? kit.request("recordings.get", { recordingId: id }) : kit.request("remote.recordings.get", { browser, recordingId: id }));
      const now = `${m.actions?.length || 0}/${m.manifest?.endedAt || ""}`;
      if (!alive || now === shape) return;
      shape = now;
      setModel(m);
    };
    read2().catch((e) => {
      if (!alive) return;
      setError(e);
      kit.retryLater(e);
    });
    const timer2 = setInterval(() => {
      if (document.visibilityState === "visible" && shape.endsWith("/") && shape) read2().catch(() => {
      });
    }, 2e3);
    return () => {
      alive = false;
      clearInterval(timer2);
    };
  }, [kit, id, browser, local]);
  const running = !!model && !model.manifest?.endedAt;
  const [follow, setFollow] = useState9(at2 === "end");
  return /* @__PURE__ */ jsxs8(Fragment6, { children: [
    /* @__PURE__ */ jsxs8("div", { className: "pilot-actions detail-head", children: [
      /* @__PURE__ */ jsx10(Back, { to: "녹화", onClick: () => kit.go("recordings") }),
      local ? /* @__PURE__ */ jsx10(Changes, { kit, id, model, running }) : /* @__PURE__ */ jsx10(Text7, { color: "muted", className: "pilot-beside", children: `원격 녹화 (${kit.plain(browser, 18)}) · 이 기기에는 저장하지 않습니다` }),
      running && /* @__PURE__ */ jsx10(Badge3, { color: "info", className: "pilot-beside", children: "진행 중" }),
      running && /* @__PURE__ */ jsx10(ToggleButton2, { size: "sm", className: "pilot-beside", isSelected: follow, onChange: setFollow, children: "마지막 동작 따라가기" })
    ] }),
    /* @__PURE__ */ jsx10(ReplayHead, { model, when: kit.clock }),
    !model && !error && /* @__PURE__ */ jsx10(Loading, {}),
    !!error && /* @__PURE__ */ jsx10(Failed, { text: `녹화를 열지 못했습니다. ${kit.errorText(error)}`, again: () => void kit.again() }),
    /* @__PURE__ */ jsx10("div", { className: "replay-root", ref: setRoot, "data-running": model ? String(running) : void 0, children: model && root && /* @__PURE__ */ jsx10(
      ReplayView,
      {
        ref: view,
        root,
        model,
        at: at2,
        follow: running && follow,
        onPick: () => setFollow(false),
        frameUrl: (name) => `/frame/${local ? "" : `${browser}/`}${id}/${name}`
      }
    ) }),
    model && /* @__PURE__ */ jsx10(Visits, { kit, model, near: (ts) => view.current?.selectNear(ts) })
  ] });
}

// src/remote.tsx
import { Alert as Alert5, Button as Button7, Text as Text8 } from "./ui_vendor.js";
import { Fragment as Fragment7, jsx as jsx11, jsxs as jsxs9 } from "./ui_vendor.js";
function RemoteHead({ kit, shown }) {
  const { b, sessionId } = shown;
  return /* @__PURE__ */ jsxs9(Fragment7, { children: [
    /* @__PURE__ */ jsx11("div", { children: /* @__PURE__ */ jsx11(Back, { to: "세션", onClick: () => kit.go("now") }) }),
    /* @__PURE__ */ jsx11(ViewTitle, { children: b ? `원격 · ${kit.plain(b.name, 61)} · ${kit.plain(sessionId, 64)}` : "원격" }),
    b && !shown.error && /* @__PURE__ */ jsx11(Text8, { as: "p", color: "muted", children: kit.presenceLine(b) })
  ] });
}
function RemoteRest({ kit, shown }) {
  const { b, session, error } = shown;
  if (!b) return /* @__PURE__ */ jsx11(Alert5, { color: "info", children: "이 계정에 없는 릴레이입니다" });
  if (error) {
    return /* @__PURE__ */ jsx11(
      Alert5,
      {
        color: "danger",
        className: "error",
        action: /* @__PURE__ */ jsx11(Button7, { size: "sm", color: "neutral", onClick: () => void kit.again(), children: "다시 시도" }),
        children: `불러오지 못했습니다. ${kit.errorWithMessage(error)}`
      }
    );
  }
  if (!session) return /* @__PURE__ */ jsx11(Alert5, { color: "info", children: "이미 종료된 세션입니다" });
  return /* @__PURE__ */ jsx11(RemoteSession, { kit, b, s: session, here: true });
}

// src/settings.tsx
import {
  Alert as Alert6,
  Button as Button8,
  Card as Card7,
  CardBody as CardBody5,
  Checkbox,
  CheckboxGroup,
  DescriptionItem as DescriptionItem2,
  DescriptionList as DescriptionList2,
  Field as Field4,
  List as List5,
  ListItem as ListItem5,
  SettingsGroup,
  SettingsRow,
  StatusDot as StatusDot2,
  Tab,
  TabList,
  TabPanel,
  Tabs,
  Text as Text9,
  TextInput as TextInput3
} from "./ui_vendor.js";
import { useCallback as useCallback2, useContext as useContext3, useEffect as useEffect8, useRef as useRef7, useState as useState10 } from "./ui_vendor.js";
import { Fragment as Fragment8, jsx as jsx12, jsxs as jsxs10 } from "./ui_vendor.js";
function useDirty(part2) {
  const edited = useContext3(EditedContext);
  const waits = useContext3(SavingContext);
  const mounted = useRef7(true);
  useEffect8(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const [dirty, setDirty] = useState10(false);
  const tell = useContext3(ChangedContext);
  useEffect8(() => {
    tell(part2, dirty);
    return () => tell(part2, false);
  }, [tell, part2, dirty]);
  const [saving, setSaving] = useState10(false);
  const [sent, setSent] = useState10(false);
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
    setSaving: (on) => {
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
    marks: { "data-part": part2, "data-saving": sent ? "true" : void 0, "data-dirty": dirty ? "true" : void 0, inert: saving, onInput: touch, onChange: touch }
  };
}
function NumberRow({
  label,
  description,
  value,
  step,
  ref
}) {
  return /* @__PURE__ */ jsx12(SettingsRow, { label, description, children: /* @__PURE__ */ jsx12(TextInput3, { type: "number", step, defaultValue: value ?? "", ref }) });
}
function Checks({
  of,
  label,
  all,
  words,
  value,
  onChange
}) {
  return /* @__PURE__ */ jsx12(
    Field4,
    {
      label: /* @__PURE__ */ jsxs10(Fragment8, { children: [
        of && /* @__PURE__ */ jsx12("span", { className: "pilot-said", children: `${of}: ` }),
        label
      ] }),
      children: /* @__PURE__ */ jsx12(
        CheckboxGroup,
        {
          orientation: "horizontal",
          value,
          onChange: (v) => onChange(all.filter((x) => v.includes(x))),
          children: all.map((name) => /* @__PURE__ */ jsx12(Checkbox, { value: name, children: words[name] || name }, name))
        }
      )
    }
  );
}
function Domains({
  kit,
  label,
  add,
  domains,
  onChange
}) {
  const field = useRef7(null);
  const put = () => {
    const d = field.current.value.trim().toLowerCase();
    if (d && !domains.includes(d)) onChange([...domains, d]);
    field.current.value = "";
  };
  return /* @__PURE__ */ jsxs10(SettingsGroup, { title: /* @__PURE__ */ jsx12(Title, { level: 3, children: "화면을 기록하지 않는 도메인" }), children: [
    domains.length > 0 && /* @__PURE__ */ jsx12(List5, { divider: true, wrap: true, children: domains.map((d, i) => /* @__PURE__ */ jsx12(
      ListItem5,
      {
        title: kit.plain(d, 253),
        action: /* @__PURE__ */ jsx12(
          Button8,
          {
            size: "sm",
            color: "neutral",
            "aria-label": `${kit.plain(d, 253)} 제거`,
            onClick: () => {
              onChange(domains.filter((_, j) => j !== i));
              field.current.focus();
            },
            children: "제거"
          }
        )
      },
      `${i} ${d}`
    )) }),
    /* @__PURE__ */ jsxs10("div", { className: "pilot-add", children: [
      /* @__PURE__ */ jsx12(TextInput3, { ref: field, placeholder: "bank.example", "aria-label": label }),
      /* @__PURE__ */ jsx12(Button8, { color: "neutral", onClick: put, children: add })
    ] })
  ] });
}
var own = (list, all) => all.filter((x) => (list || []).includes(x));
var both = (set, touch) => (v) => {
  set(v);
  touch();
};
function usePolicy(kit, p, of, touch) {
  const [deny, setDeny] = useState10(() => own(p.deny, kit.ALL_CLASSES));
  const [never, setNever] = useState10(() => own(p.neverSkipConfirm, kit.CONFIRM_CLASSES));
  const [flags, setFlags] = useState10(() => kit.POLICY_FLAGS.map(([k]) => k).filter((k) => p[k]));
  return {
    fields: /* @__PURE__ */ jsxs10(Fragment8, { children: [
      /* @__PURE__ */ jsx12(
        Checks,
        {
          of,
          label: "항상 거부할 명령",
          all: kit.ALL_CLASSES,
          words: kit.CLASS_WORD,
          value: deny,
          onChange: both(setDeny, touch)
        }
      ),
      /* @__PURE__ */ jsx12(
        Checks,
        {
          of,
          label: "--allow를 지정해도 물어볼 명령",
          all: kit.CONFIRM_CLASSES,
          words: kit.CLASS_WORD,
          value: never,
          onChange: both(setNever, touch)
        }
      ),
      /* @__PURE__ */ jsx12(
        Checks,
        {
          of,
          label: "모든 세션에 적용할 제한",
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
  const { marks, touch, settle, setSaving, answered } = useDirty("device");
  const [domains, setDomains] = useState10(() => [...rec.screenOffDomains || []]);
  const days = useRef7(null);
  const total = useRef7(null);
  const each = useRef7(null);
  const save = () => {
    const sent = kit.settingsVersion("device");
    setSaving(true);
    kit.request("settings.set", {
      recording: {
        maxAgeDays: Number(days.current.value),
        maxTotalGb: Number(total.current.value),
        maxPerRecordingGb: Number(each.current.value),
        screenOffDomains: domains
      },
      expectedVersion: sent
    }).then((r) => {
      if (answered()) kit.savedFile("device", sent, r);
      settle();
      kit.say("저장했습니다");
      void kit.settingsAgain().then(() => setSaving(false));
    }).catch((e) => {
      setSaving(false);
      if (e && e.code === "conflict") {
        settle();
        kit.say("저장하지 못했습니다. 다른 곳에서 설정을 변경했습니다. 새 값을 확인하고 다시 저장하세요.", true);
        void kit.settingsAgain();
      } else {
        kit.say(
          `저장하지 못했습니다. ${kit.errorText(e)}${e && e.message ? ` ${kit.plain(e.message, 200)}` : ""}`,
          true
        );
      }
    });
  };
  return /* @__PURE__ */ jsxs10("div", { className: "pilot-part", ...marks, children: [
    /* @__PURE__ */ jsxs10(SettingsGroup, { title: /* @__PURE__ */ jsx12(Title, { level: 3, children: "녹화" }), children: [
      /* @__PURE__ */ jsx12(NumberRow, { label: "보존 기간(일)", value: rec.maxAgeDays, step: "1", ref: days }),
      /* @__PURE__ */ jsx12(NumberRow, { label: "전체 용량 한도(GB)", value: rec.maxTotalGb, step: "0.1", ref: total }),
      /* @__PURE__ */ jsx12(NumberRow, { label: "녹화당 용량 한도(GB)", value: rec.maxPerRecordingGb, step: "0.1", ref: each })
    ] }),
    /* @__PURE__ */ jsx12(
      Domains,
      {
        kit,
        label: "추가할 도메인",
        add: "추가",
        domains,
        onChange: both(setDomains, touch)
      }
    ),
    /* @__PURE__ */ jsx12(Text9, { as: "p", color: "muted", children: "도메인을 추가하거나 보존 기간, 전체 용량 한도를 줄이면 바로 적용됩니다. 도메인을 제거하면 탭이 다음 페이지로 이동할 때부터, 녹화당 용량 한도는 다음 녹화부터 적용됩니다." }),
    s.fileMatches === false && /* @__PURE__ */ jsx12(Alert6, { color: "warn", children: "config.toml의 값이 현재 적용된 값과 다릅니다. 저장하면 아래 값이 적용됩니다." }),
    /* @__PURE__ */ jsx12("div", { className: "pilot-actions", children: /* @__PURE__ */ jsx12(Button8, { id: "save", onClick: save, children: "녹화 설정 저장" }) })
  ] });
}
function LocalPolicy({ kit, lp }) {
  const p = lp.policy;
  const { ref, ready, steady } = useSteady(kit);
  const { marks, touch, settle, setSaving, answered } = useDirty("local");
  const policy = usePolicy(kit, p, void 0, touch);
  const [extras, setExtras] = useState10(() => own(p.forbidRecordExtras, kit.EXTRAS));
  const save = () => {
    const sent = kit.settingsVersion("local");
    setSaving(true);
    kit.request("policy.local.set", {
      policy: { ...policy.value(), forbidRecordExtras: extras },
      expectedVersion: sent
    }).then((r) => {
      if (answered()) kit.savedFile("local", sent, r);
      settle();
      kit.say("저장했습니다");
      void kit.settingsAgain().then(() => setSaving(false));
    }).catch((e) => {
      setSaving(false);
      if (e && e.code === "conflict") settle();
      kit.saveError(e, "정책을");
    });
  };
  return /* @__PURE__ */ jsxs10("section", { ref, className: "local-policy pilot-part", "data-ready": ready ? "true" : "false", ...marks, children: [
    /* @__PURE__ */ jsx12(Title, { level: 3, children: "이 기기의 정책" }),
    /* @__PURE__ */ jsx12(Card7, { children: /* @__PURE__ */ jsxs10(CardBody5, { className: "pilot-fields", children: [
      policy.fields,
      /* @__PURE__ */ jsx12(
        Checks,
        {
          label: "녹화에서 제외할 항목",
          all: kit.EXTRAS,
          words: kit.EXTRA_WORD,
          value: extras,
          onChange: both(setExtras, touch)
        }
      )
    ] }) }),
    /* @__PURE__ */ jsx12(Text9, { as: "p", color: "muted", children: "제한을 강화하면 열린 세션에 바로 적용되고, 완화하면 열린 세션이 모두 닫힌 뒤 적용됩니다." }),
    /* @__PURE__ */ jsx12(SteadyPart, { value: steady, children: /* @__PURE__ */ jsx12("div", { className: "pilot-actions", children: /* @__PURE__ */ jsx12(SteadyButton, { id: "save-local-policy", primary: true, onPress: save, children: "정책 저장" }) }) })
  ] });
}
function DeviceInfo({ kit, data: { s, o } }) {
  const st = o.storage || {};
  const status = s.status || {};
  return /* @__PURE__ */ jsxs10(Fragment8, { children: [
    /* @__PURE__ */ jsxs10("section", { className: "pilot-part", id: "connect", children: [
      /* @__PURE__ */ jsx12(Title, { level: 3, children: "에이전트 연결" }),
      /* @__PURE__ */ jsx12(Connect, { kit, info: o.connect })
    ] }),
    /* @__PURE__ */ jsxs10("section", { className: "policy pilot-part", children: [
      /* @__PURE__ */ jsx12(Title, { level: 3, children: "기본 정책" }),
      /* @__PURE__ */ jsx12(DescriptionList2, { size: "sm", children: [...new Set(Object.values(s.classDefaults || {}))].map((v) => /* @__PURE__ */ jsx12(DescriptionItem2, { term: kit.word(kit.VERDICT_WORD, v, 20), children: Object.entries(s.classDefaults || {}).filter(([, x]) => x === v).map(([c]) => kit.classWord(c)).join(", ") }, v)) }),
      /* @__PURE__ */ jsx12(Text9, { as: "p", color: "muted", children: "세션마다 다르게 하려면 세션을 만들 때 CLI나 MCP 옵션으로 정하세요." })
    ] }),
    /* @__PURE__ */ jsxs10("section", { className: "about pilot-part", children: [
      /* @__PURE__ */ jsx12(Title, { level: 3, children: "정보" }),
      /* @__PURE__ */ jsxs10(DescriptionList2, { size: "sm", children: [
        /* @__PURE__ */ jsx12(DescriptionItem2, { term: "저장 공간", children: `${kit.bytes(st.totalBytes)} / 한도 ${kit.plain(s.recording?.maxTotalGb ?? "-", 12)} GB · 보관 ${kit.bytes(st.keptBytes)}` }),
        /* @__PURE__ */ jsx12(DescriptionItem2, { term: "바로 정리", children: "터미널에서 pegboard recording prune을 실행하세요." }),
        /* @__PURE__ */ jsx12(DescriptionItem2, { term: "버전", children: `${kit.plain(status.version || "-", 40)} · 브라우저 ${kit.plain(status.chromeVersion || "-", 60)}` }),
        /* @__PURE__ */ jsx12(DescriptionItem2, { term: "업데이트 채널", children: "메뉴 막대의 Pegboard › 업데이트 채널에서 변경하세요." })
      ] })
    ] })
  ] });
}
var SYNC_ABOUT = "계정의 모든 기기와 릴레이에 적용됩니다. 각 기기에서 정한 제한은 풀리지 않습니다. 저장하면 Pegboard 확인 창이 열립니다.";
function SyncForm({ kit, remote, got }) {
  const current = got.settings || {};
  const version = got.version ?? null;
  const rec = current.recording || {};
  const browsers = remote.browsers || [];
  const [ids] = useState10(
    () => [.../* @__PURE__ */ new Set([...browsers.map((b) => String(b.browser)), ...Object.keys(current.relays || {})])].filter(
      (id) => kit.RELAY_ID.test(id)
    )
  );
  const nameOf = (id) => {
    const b = browsers.find((x) => String(x.browser) === id);
    return b ? kit.plain(b.name, 61) : id;
  };
  const { ref, ready, steady } = useSteady(kit);
  const { marks, touch, settle, setSaving, answered } = useDirty("all");
  const policy = usePolicy(kit, current.policy || {}, "모든 기기", touch);
  const days = useRef7(null);
  const [domains, setDomains] = useState10(() => [...rec.screenOffDomains || []]);
  const [extras, setExtras] = useState10(() => own(rec.forbidRecordExtras, kit.EXTRAS));
  const [relays, setRelays] = useState10(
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
    setSaving(true);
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
      basedOn: kit.settingsVersion("all")
    }).then((r) => {
      if (answered()) kit.savedAll(r);
      settle();
      kit.say("저장했습니다");
      void kit.settingsAgain().then(() => setSaving(false));
    }).catch((e) => {
      setSaving(false);
      if (e && e.code === "conflict") settle();
      kit.saveError(e, "모든 기기 설정을", true);
    });
  };
  return /* @__PURE__ */ jsxs10(
    "section",
    {
      ref,
      className: "sync pilot-part",
      "data-scope": "all",
      "data-ready": ready ? "true" : "false",
      ...marks,
      children: [
        /* @__PURE__ */ jsx12(Text9, { as: "p", color: "muted", children: `${SYNC_ABOUT} ${version === null ? "저장된 설정이 없습니다." : `현재 버전 ${version}`}` }),
        got.behind && /* @__PURE__ */ jsx12(Alert6, { color: "danger", children: `이 기기에서 새 설정(버전 ${kit.plain(got.behind.version, 20)})을 받지 못했습니다. ${kit.clock(got.behind.since)}부터 이전 설정을 사용하고 있습니다.` }),
        /* @__PURE__ */ jsx12(Title, { level: 3, children: "정책" }),
        /* @__PURE__ */ jsx12(Card7, { children: /* @__PURE__ */ jsx12(CardBody5, { className: "pilot-fields", children: policy.fields }) }),
        /* @__PURE__ */ jsxs10(SettingsGroup, { title: /* @__PURE__ */ jsx12(Title, { level: 3, children: "녹화" }), children: [
          /* @__PURE__ */ jsx12(NumberRow, { label: "보존 기간(일)", description: "비우면 제한 없음", value: rec.maxAgeDays, step: "1", ref: days }),
          /* @__PURE__ */ jsx12("div", { className: "pilot-block", children: /* @__PURE__ */ jsx12(
            Checks,
            {
              of: "모든 기기",
              label: "녹화에서 제외할 항목",
              all: kit.EXTRAS,
              words: kit.EXTRA_WORD,
              value: extras,
              onChange: both(setExtras, touch)
            }
          ) })
        ] }),
        /* @__PURE__ */ jsx12(
          Domains,
          {
            kit,
            label: "모든 기기: 추가할 도메인",
            add: "도메인 추가",
            domains,
            onChange: both(setDomains, touch)
          }
        ),
        ids.map((id) => /* @__PURE__ */ jsxs10(SettingsGroup, { "data-relay": id, title: /* @__PURE__ */ jsx12(Title, { level: 3, children: `릴레이 ${nameOf(id)}` }), children: [
          /* @__PURE__ */ jsx12(SettingsRow, { label: "pegboard 프로필", description: "쉼표로 구분합니다. 비우면 제한하지 않습니다.", children: /* @__PURE__ */ jsx12(TextInput3, { value: relays[id].profiles, onChange: (e) => put(id, { profiles: e.target.value }) }) }),
          /* @__PURE__ */ jsx12(SettingsRow, { label: "최대 세션 수", description: "비우면 제한 없음", children: /* @__PURE__ */ jsx12(
            TextInput3,
            {
              type: "number",
              step: "1",
              value: relays[id].max,
              onChange: (e) => put(id, { max: e.target.value })
            }
          ) }),
          /* @__PURE__ */ jsx12("div", { className: "pilot-block", children: /* @__PURE__ */ jsx12(
            Checks,
            {
              of: nameOf(id),
              label: "거부할 명령",
              all: kit.ALL_CLASSES,
              words: kit.CLASS_WORD,
              value: relays[id].deny,
              onChange: both((deny) => put(id, { deny }), touch)
            }
          ) })
        ] }, id)),
        /* @__PURE__ */ jsx12(SteadyPart, { value: steady, children: /* @__PURE__ */ jsx12("div", { className: "pilot-actions", children: /* @__PURE__ */ jsx12(SteadyButton, { id: "save-sync", primary: true, onPress: save, children: "모든 기기에 저장" }) }) })
      ]
    }
  );
}
function Unread({ kit, children, again }) {
  const place2 = useRef7(null);
  const [reading, setReading] = useState10(false);
  const read2 = () => {
    setReading(true);
    again(() => !!place2.current).catch((e) => kit.say(kit.errorWithMessage(e), true)).finally(() => setReading(false));
  };
  return /* @__PURE__ */ jsx12(
    Alert6,
    {
      ref: place2,
      color: "danger",
      action: /* @__PURE__ */ jsx12(Button8, { size: "sm", color: "neutral", loading: reading, onClick: read2, children: "다시 시도" }),
      children
    }
  );
}
function useLatest(read2) {
  const [own2, setOwn] = useState10(null);
  return [own2 && own2.read === read2 ? own2.value : read2, (value) => setOwn({ read: read2, value })];
}
function SyncSection({ kit, remote, sync }) {
  const [now, setNow] = useLatest(sync);
  if (!now) return null;
  if ("got" in now) return /* @__PURE__ */ jsx12(SyncForm, { kit, remote, got: now.got });
  return /* @__PURE__ */ jsxs10("section", { className: "sync pilot-part", "data-scope": "all", children: [
    /* @__PURE__ */ jsx12(Text9, { as: "p", color: "muted", children: SYNC_ABOUT }),
    /* @__PURE__ */ jsx12(
      Unread,
      {
        kit,
        again: async (still) => {
          const read2 = { got: await kit.request("settings.sync.get") };
          if (!still()) return;
          kit.settingsPart("all", read2);
          setNow(read2);
        },
        children: `모든 기기 설정을 불러오지 못했습니다. ${kit.errorWithMessage(now.error)}`
      }
    )
  ] });
}
function LocalPolicySection({ kit, lp }) {
  const [now, setNow] = useLatest(lp);
  if (now?.policy) return /* @__PURE__ */ jsx12(LocalPolicy, { kit, lp: now });
  return /* @__PURE__ */ jsxs10("section", { className: "local-policy pilot-part", children: [
    /* @__PURE__ */ jsx12(Title, { level: 3, children: "이 기기의 정책" }),
    /* @__PURE__ */ jsx12(
      Unread,
      {
        kit,
        again: async (still) => {
          const read2 = await kit.request("policy.local.get");
          if (!still()) return;
          kit.settingsPart("local", read2);
          setNow(read2);
        },
        children: "이 기기의 정책을 불러오지 못했습니다"
      }
    )
  ] });
}
function Settings({ kit, data, nth }) {
  const { s, lp, sync, remote, shown } = data;
  const [scope, setScope] = useState10("device");
  const [changed, setChanged] = useState10({});
  const tell = useCallback2((part2, is) => setChanged((c) => !!c[part2] === is ? c : { ...c, [part2]: is }), []);
  const dot = (is) => is && /* @__PURE__ */ jsx12("span", { className: "pilot-dot", children: /* @__PURE__ */ jsx12(StatusDot2, { color: "primary", "aria-label": "저장하지 않은 변경 사항" }) });
  const device = /* @__PURE__ */ jsxs10("div", { className: "pilot-settings", children: [
    /* @__PURE__ */ jsxs10("section", { className: "settings pilot-part", "data-scope": "device", children: [
      /* @__PURE__ */ jsx12(Part, { read: shown.device, nth, children: /* @__PURE__ */ jsx12(DeviceRecording, { kit, s }) }),
      /* @__PURE__ */ jsx12(Part, { read: shown.local, nth, children: /* @__PURE__ */ jsx12(LocalPolicySection, { kit, lp }) })
    ] }),
    /* @__PURE__ */ jsx12(DeviceInfo, { kit, data })
  ] });
  return /* @__PURE__ */ jsx12(ChangedContext, { value: tell, children: /* @__PURE__ */ jsxs10("div", { className: "pilot-stack", children: [
    /* @__PURE__ */ jsx12(ViewTitle, { children: "설정" }),
    sync ? (
      // Both are kept: what is being edited in the one not shown stays.
      /* @__PURE__ */ jsxs10(Tabs, { selectedKey: scope, onSelectionChange: (k) => setScope(String(k)), children: [
        /* @__PURE__ */ jsxs10(TabList, { "aria-label": "적용할 범위", className: "pilot-tabs", children: [
          /* @__PURE__ */ jsxs10(Tab, { id: "device", children: [
            "이 기기",
            dot(changed.device || changed.local)
          ] }),
          /* @__PURE__ */ jsxs10(Tab, { id: "all", children: [
            "모든 기기",
            dot(changed.all)
          ] })
        ] }),
        /* @__PURE__ */ jsx12(TabPanel, { id: "device", shouldForceMount: true, className: "pilot-panel", children: device }),
        /* @__PURE__ */ jsx12(TabPanel, { id: "all", shouldForceMount: true, className: "pilot-panel", children: /* @__PURE__ */ jsx12("div", { className: "pilot-settings", children: /* @__PURE__ */ jsx12(Part, { read: shown.all, nth, children: /* @__PURE__ */ jsx12(SyncSection, { kit, remote, sync }) }) }) })
      ] })
    ) : device
  ] }) });
}

// src/shell.tsx
import { AppHeader, Alert as Alert7, Badge as Badge4, Banner, Button as Button9, ConfirmDialog as ConfirmDialog2, NavBar, NavBarItem, Sidebar, SidebarItem, SidebarNav, UIProvider } from "./ui_vendor.js";
import { useEffect as useEffect9, useLayoutEffect as useLayoutEffect5, useState as useState11, useSyncExternalStore } from "./ui_vendor.js";
import { createPortal } from "./ui_vendor.js";
import { Fragment as Fragment9, jsx as jsx13, jsxs as jsxs11 } from "./ui_vendor.js";
var at = (id) => document.getElementById(id);
var narrow = matchMedia("(max-width: 800px)");
var onNarrow = (f) => {
  narrow.addEventListener("change", f);
  return () => narrow.removeEventListener("change", f);
};
function WaitingSaid({ waiting: waiting2 }) {
  const [said, setSaid] = useState11({ waiting: 0, text: "" });
  if (said.waiting !== waiting2) {
    setSaid({ waiting: waiting2, text: waiting2 > said.waiting ? `새 요청이 있습니다. 대기 중인 요청 ${waiting2}` : "" });
  }
  return /* @__PURE__ */ jsx13("div", { id: "waiting-said", "aria-live": "polite", className: "pilot-said", children: said.text });
}
var secondsTo = (at2) => Math.max(0, Math.round((at2 - Date.now()) / 1e3));
function Waits({ s, goToRequest }) {
  return /* @__PURE__ */ jsx13(Button9, { size: "sm", color: "primary", onClick: () => s.soonest && goToRequest(s.soonest.key), children: /* @__PURE__ */ jsx13(WaitingLeft, { s, word: "요청" }) });
}
function WaitingLeft({ s, word }) {
  const at2 = s.soonest?.at ?? NaN;
  const [, tick] = useState11(0);
  useEffect9(() => {
    const t = setInterval(() => tick((n) => n + 1), 250);
    return () => clearInterval(t);
  }, []);
  const left = secondsTo(at2);
  return `${word} ${s.waiting}${Number.isNaN(at2) ? "" : left ? ` · ${left}초 남음` : " · 시간 초과"}`;
}
function Shell({ s, go, goToRequest, answerLeaving }) {
  const isNarrow = useSyncExternalStore(onNarrow, () => narrow.matches);
  const href = (view) => `/${view === "now" ? "" : view}`;
  const waiting2 = s.captured || s.connected === false ? 0 : s.waiting;
  useLayoutEffect5(() => {
    document.title = waiting2 ? `(${waiting2}) Pegboard` : "Pegboard";
  }, [waiting2]);
  const navigate = (path) => {
    const v = s.views.find(([view]) => href(view) === path);
    if (v) go(v[0]);
  };
  return /* @__PURE__ */ jsxs11(UIProvider, { navigate, toastRegion: false, children: [
    /* @__PURE__ */ jsx13(
      AppHeader,
      {
        brand: "Pegboard",
        className: "pilot-head",
        end: waiting2 > 0 && !["now", "confirmations"].includes(s.view) && /* @__PURE__ */ jsx13(Waits, { s, goToRequest }),
        children: isNarrow && /* @__PURE__ */ jsx13(NavBar, { "aria-label": "Pegboard", children: s.views.map(([view, w]) => /* @__PURE__ */ jsx13(NavBarItem, { href: href(view), "data-view": view, isCurrent: view === s.view, children: view === "confirmations" && waiting2 ? `${w} (${waiting2})` : w }, view)) })
      }
    ),
    /* @__PURE__ */ jsx13(
      ConfirmDialog2,
      {
        isOpen: s.leaving,
        onOpenChange: (isOpen) => !isOpen && answerLeaving(false),
        tone: "danger",
        title: "저장하지 않고 나갈까요?",
        description: /* @__PURE__ */ jsxs11(Fragment9, { children: [
          "수정한 설정이 저장되지 않았습니다. 나가면 사라집니다.",
          waiting2 > 0 && /* @__PURE__ */ jsx13("span", { className: "pilot-line", children: /* @__PURE__ */ jsx13(WaitingLeft, { s, word: "대기 중인 요청" }) })
        ] }),
        confirmLabel: "나가기",
        cancelLabel: "계속 수정",
        onConfirm: () => answerLeaving(true)
      }
    ),
    /* @__PURE__ */ jsx13(WaitingSaid, { waiting: waiting2 }),
    s.connected === false && /* @__PURE__ */ jsx13(Banner, { id: "banner", color: "warn", live: "assertive", children: "데몬이 꺼져 있습니다. 잠시 후에도 연결되지 않으면 Pegboard를 종료했다가 다시 여세요." }),
    s.captured && /* @__PURE__ */ jsx13(Banner, { id: "captured", color: "warn", live: "assertive", children: "화면 공유 중입니다. 이 탭을 공유하거나 캡처하는 동안에는 내용을 표시하지 않습니다." }),
    !isNarrow && createPortal(
      /* @__PURE__ */ jsx13(Sidebar, { className: "pilot-side", children: /* @__PURE__ */ jsx13(SidebarNav, { "aria-label": "Pegboard", children: s.views.map(([view, w]) => /* @__PURE__ */ jsx13(
        SidebarItem,
        {
          href: href(view),
          "data-view": view,
          isActive: view === s.view,
          end: view === "confirmations" && waiting2 > 0 && /* @__PURE__ */ jsx13(Badge4, { count: waiting2, color: "danger", variant: "solid", label: `${waiting2}개 대기 중` }),
          children: w
        },
        view
      )) }) }),
      at("side")
    ),
    createPortal(
      // It takes its place above the view (never over it), so what it moves locks again.
      /* @__PURE__ */ jsx13("div", { role: "status", className: "pilot-notice", children: s.notice && !s.captured && /* @__PURE__ */ jsx13(Alert7, { id: "notice", color: s.notice.isError ? "danger" : "info", "data-error": s.notice.isError ? "true" : "false", children: s.notice.text }) }),
      at("said")
    )
  ] });
}

// src/pilot.tsx
import { Fragment as Fragment10, jsx as jsx14, jsxs as jsxs12 } from "./ui_vendor.js";
var Mount = class {
  // `broke`: what it draws by itself later (what it read itself came) failed.
  constructor(node, broke) {
    this.node = node;
    this.broke = broke;
  }
  node;
  broke;
  #root = null;
  #error;
  #showing = false;
  show(content) {
    this.#root ??= createRoot(this.node, {
      onUncaughtError: (e) => {
        this.#error = e ?? new Error("the view could not be drawn");
        console.error(e);
        if (!this.#showing) queueMicrotask(() => this.broke?.());
      }
    });
    this.#error = void 0;
    this.#showing = true;
    flushSync(() => this.#root.render(content));
    this.#showing = false;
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
  if (!m) {
    const made = new Mount(node, () => made.show(/* @__PURE__ */ jsx14(Failed, { text: "이 부분을 표시하지 못했습니다" })));
    kept.set(node, m = made);
  }
  return m;
}
var parts = /* @__PURE__ */ new Map();
function part(main, name, content) {
  let m = parts.get(name);
  if (!m || m.node.parentNode !== main) {
    m?.close();
    m = new Mount(document.createElement("div"), () => {
      leave();
      place(main, part(main, "failed", /* @__PURE__ */ jsx14(Failed, { text: "화면을 표시하지 못했습니다" })));
    });
    m.node.className = "pilot-view";
    parts.set(name, m);
  }
  m.show(content);
  return m.node;
}
function place(main, ...nodes) {
  if (blank) {
    leave();
    return;
  }
  for (const c of [...main.childNodes]) if (!nodes.includes(c)) c.remove();
  nodes.forEach((n, i) => {
    if (main.childNodes[i] !== n) main.insertBefore(n, main.childNodes[i] ?? null);
  });
}
var blank = false;
function leave() {
  for (const m of parts.values()) m.close();
  parts.clear();
  history = {};
}
var waiting = /* @__PURE__ */ new Map();
var settingsShown = 0;
var devicesShown = 0;
var recordingsShown = 0;
var history = {};
var Waiting = ({ n }) => /* @__PURE__ */ jsxs12(Fragment10, { children: [
  /* @__PURE__ */ jsx14(ViewTitle, { children: n ? `대기 중인 요청 ${n}` : "대기 중인 요청" }),
  !n && /* @__PURE__ */ jsx14(Card8, { children: /* @__PURE__ */ jsx14(EmptyState4, { size: "sm", title: "대기 중인 요청이 없습니다" }) })
] });
var pilot = {
  /** Nothing of the view stays: another one comes, or none may be shown. */
  leave,
  /** Draws what is around the views, in #shell and the places of index.html. */
  shell(s, go, goToRequest, answerLeaving) {
    blank = s.captured || s.connected === false;
    inside(document.getElementById("shell")).show(/* @__PURE__ */ jsx14(Shell, { s, go, goToRequest, answerLeaving }));
  },
  /** Another view is being read. */
  loading(main) {
    leave();
    place(main, part(main, "loading", /* @__PURE__ */ jsx14(Loading, {})));
  },
  /** The view could not be read. */
  failed(kit, main, text) {
    leave();
    place(main, part(main, "failed", /* @__PURE__ */ jsx14(Failed, { text, again: () => void kit.again() })));
  },
  /** Draws the waiting confirmations in `box`, which app.js keeps. */
  confirms(kit, box, all) {
    const now = new Set(all.map(([key]) => key));
    for (const key of waiting.keys()) if (!now.has(key)) waiting.delete(key);
    for (const [key, c] of all) if (!waiting.has(key)) waiting.set(key, c);
    inside(box).show(/* @__PURE__ */ jsx14(Confirms, { kit, list: [...waiting] }));
  },
  /** "지금": the cards of `box` first, so that a session that comes or goes does not move them. */
  now(kit, main, box, remote, d) {
    place(
      main,
      part(main, "waiting", d.waiting ? /* @__PURE__ */ jsx14(Waiting, { n: d.waiting }) : null),
      box,
      part(main, "sessions", /* @__PURE__ */ jsx14(Sessions, { kit, sessions: d.sessions, first: d.first, connect: d.connect })),
      remote
    );
  },
  /** Fills `slot`, the remote part of "지금", which app.js keeps. */
  remoteGroups(kit, slot, groups, error) {
    inside(slot).show(/* @__PURE__ */ jsx14(RemoteGroups, { kit, groups, error }));
  },
  /** "확인": the cards, then what was decided (being read when there is no `history`). */
  confirmations(kit, main, box, d) {
    history = d.history || history;
    place(
      main,
      part(main, "waiting", /* @__PURE__ */ jsx14(Waiting, { n: d.waiting })),
      box,
      part(main, "history", /* @__PURE__ */ jsx14(History, { kit, ...history }))
    );
  },
  recordings(kit, main, data, pick) {
    place(main, part(main, "recordings", /* @__PURE__ */ jsx14(Recordings, { kit, data, pick })));
  },
  /** One recording: it reads itself, anew each time it is drawn. */
  recording(kit, main, id, browser, at2) {
    place(main, part(main, "recording", /* @__PURE__ */ jsx14(Recording, { kit, id, browser, at: at2 }, ++recordingsShown)));
  },
  /** One remote session. `live` is the screen of remote_screen.js: its elements, its input and
   * its focus are its own, and it is never moved while it is the same session's. */
  remote(kit, main, live, shown) {
    place(
      main,
      part(main, "head", /* @__PURE__ */ jsx14(RemoteHead, { kit, shown })),
      ...live ? [live] : [],
      part(main, "rest", /* @__PURE__ */ jsx14(RemoteRest, { kit, shown }))
    );
  },
  /** "기기"; `account` is null when this machine is in none. */
  devices(kit, main, account) {
    place(main, part(main, "devices", /* @__PURE__ */ jsx14(Devices, { kit, account, nth: ++devicesShown })));
  },
  /** Draws the settings view in `main` from what was just read: every field starts from it. */
  settings(kit, main, data) {
    place(main, part(main, "settings", /* @__PURE__ */ jsx14(Settings, { kit, data, nth: ++settingsShown })));
  }
};
export {
  pilot
};
