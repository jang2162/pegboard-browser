// The recordings by the day they began, in this machine's time zone.
import {Badge, Card, Heading, List, ListItem, Text} from '@develma/ui';
import {useEffect, useState} from 'react';
import type {Kit, RecordingLine} from './kit.ts';
import {keyed} from './lists.tsx';

const LOOK_MS = 15000;
const WEEK = '일월화수목금토';
const UNKNOWN = '시작 시각 알 수 없음';

// The start of the local day of `d`, `days` later. (Not 24 hours apart: a day may have 23 or 25.)
const dayOf = (d: Date, days = 0) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + days).getTime();
const two = (n: number) => String(n).padStart(2, '0');

function dayWord(day: number, now: Date): string {
  if (Number.isNaN(day)) return UNKNOWN;
  if (day === dayOf(now)) return '오늘';
  if (day === dayOf(now, -1)) return '어제';
  const d = new Date(day);
  const year = d.getFullYear() === now.getFullYear() ? '' : `${d.getFullYear()}년 `;
  return `${year}${d.getMonth() + 1}월 ${d.getDate()}일 ${WEEK[d.getDay()]}요일`;
}

// Today and the time zone, as text: a Date made before the zone changed answers in the new one.
function dayAndZone(): string {
  const now = new Date();
  return `${dayOf(now)} ${now.getTimezoneOffset()}`;
}

// The time now, for the words above: new at midnight and in another time zone, also after the
// machine slept through it.
function useToday(): Date {
  const [, setDay] = useState(dayAndZone);
  useEffect(() => {
    const look = () => setDay(dayAndZone());
    const t = setInterval(look, LOOK_MS);
    document.addEventListener('visibilitychange', look);
    return () => {
      clearInterval(t);
      document.removeEventListener('visibilitychange', look);
    };
  }, []);
  return new Date();
}

// Each day once, the newest first, whatever order the list came in (another machine's may be any).
function byDay(list: RecordingLine[]): [day: number, of: RecordingLine[]][] {
  const days = new Map<number, RecordingLine[]>();
  for (const r of list) {
    const day = dayOf(new Date(r.startedAt));
    const of = days.get(day);
    if (of) of.push(r);
    else days.set(day, [r]);
  }
  return [...days].sort(([a], [b]) => (Number.isNaN(a) ? 1 : Number.isNaN(b) ? -1 : b - a));
}

// A count that the daemon (or another machine's) says; 0 for what is none.
const count = (n: unknown) => (typeof n === 'number' && n > 0 ? Math.trunc(n) : 0);

function lasted(r: RecordingLine): string {
  const minutes = Math.round((Date.parse(r.endedAt || '') - Date.parse(r.startedAt)) / 60000);
  if (!(minutes > 0)) return '';
  const hours = Math.floor(minutes / 60);
  return [hours && `${hours}시간`, minutes % 60 && `${minutes % 60}분`].filter(Boolean).join(' ');
}

function Line({kit, r, browser}: {kit: Kit; r: RecordingLine; browser: string}) {
  const id = String(r.recordingId);
  const began = new Date(r.startedAt);
  const facts = [
    lasted(r),
    !!count(r.commands) && `명령 ${count(r.commands)}`,
    r.screen !== 'recorded' && kit.word(kit.SCREEN_WORD, r.screen, 20),
    kit.bytes(r.totalBytes),
  ];
  return (
    <ListItem
      data-recording={id}
      data-browser={browser}
      onClick={() => {
        if (kit.RECORDING_ID.test(id)) kit.go('recordings', id, browser);
      }}
      title={
        <span className="pilot-rec">
          <span className="time">
            {Number.isNaN(began.getTime()) ? kit.plain(r.startedAt, 40) : `${two(began.getHours())}:${two(began.getMinutes())}`}
          </span>
          <span className="id">{kit.plain(r.sessionId, 64)}</span>
          <Text color="muted">{facts.filter(Boolean).join(' · ')}</Text>
        </span>
      }
      action={
        <span className="pilot-badges">
          {!!count(r.failed) && <Badge color="danger">{`실패 ${count(r.failed)}`}</Badge>}
          {!!count(r.denied) && <Badge color="warn">{`거부 ${count(r.denied)}`}</Badge>}
          {!!count(r.human) && <Badge>{`사람 개입 ${count(r.human)}`}</Badge>}
          {r.running && <Badge color="info">진행 중</Badge>}
          {r.keep && <Badge color="primary">보관</Badge>}
        </span>
      }
    >
      {/* On a line of its own: it may pose as what the daemon counted otherwise. */}
      <span className="pilot-line name">{`에이전트가 붙인 이름: «${kit.nameText(r.sessionName, 40)}»`}</span>
    </ListItem>
  );
}

export function Days({kit, list, browser}: {kit: Kit; list: RecordingLine[]; browser: string}) {
  const now = useToday();
  return byDay(list).map(([day, of]) => {
    const word = dayWord(day, now);
    return (
      <section key={String(day)} className="pilot-day">
        <Heading level={3} size="title">
          {word}
        </Heading>
        <Card>
          <List divider wrap size="sm" aria-label={word} className="recordings">
            {keyed(of, (r) => r.recordingId).map(([key, r]) => (
              <Line key={key} kit={kit} r={r} browser={browser} />
            ))}
          </List>
        </Card>
      </section>
    );
  });
}
