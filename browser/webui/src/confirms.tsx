// The waiting confirmations' cards. Every text of an agent or a remote machine goes through the
// page's own escaping (kit.plain, kit.nameText) and in as a text node: the bundle has no way to
// parse HTML (build.mjs takes React's out), and the page's Trusted Types allow none.
import {Button, Card, CardBody, DescriptionItem, DescriptionList, Heading, Text} from '@develma/ui';
import {useEffect, useState} from 'react';
import type {Confirmation, Kit} from './kit.ts';
import {SteadyButton, SteadyPart, sendsAway, useSteady} from './steady.tsx';

function TimeLeft({kit, expiresAt}: {kit: Kit; expiresAt: string}) {
  const [left, setLeft] = useState(() => kit.secondsLeft(expiresAt));
  useEffect(() => {
    const t = setInterval(() => setLeft(kit.secondsLeft(expiresAt)), 100);
    return () => clearInterval(t);
  }, [kit, expiresAt]);
  return (
    <Text color="muted" className="left">
      {left === null ? '' : left > 0 ? ` · ${left}초 남음` : ' · 시간 초과'}
    </Text>
  );
}

/** Brings the session's window to the front. */
export async function showSession(kit: Kit, id: string) {
  try {
    const {shown} = ((await kit.send('showSession', id)) || {}) as {shown?: boolean};
    if (shown) sendsAway();
    kit.say(shown ? '' : '에이전트 창을 찾지 못했습니다');
  } catch (e) {
    kit.say(kit.errorText(e), true);
  }
}

function ConfirmCard({kit, id, c}: {kit: Kit; id: string; c: Confirmation}) {
  const {plain, nameText} = kit;
  const {ref, ready, steady} = useSteady(kit);
  const remote = c.remote && typeof c.remote === 'object' ? c.remote : null;
  const answer = (a: string) => () => {
    kit
      .request(remote ? 'remote.confirm.respond' : 'confirmations.respond', {
        confirmId: c.confirmId,
        answer: a,
      })
      .then(() => kit.say(a === 'deny' ? '거부했습니다' : '허용했습니다'))
      .catch((e) => kit.say(kit.errorText(e), true))
      .finally(() => kit.leavePart(ref.current));
  };
  return (
    <article
      ref={ref}
      className="confirm"
      data-confirm={String(c.confirmId)}
      data-key={id}
      data-remote={remote ? String(remote.relay) : undefined}
      data-ready={ready ? 'true' : 'false'}
      aria-label={
        (remote ? `원격 ${nameText(remote.relayName, 61)} (${plain(remote.relay, 18)})의 ` : '') +
        `대기 중인 요청, 세션 ${plain(c.sessionId, 64)}`
      }
    >
      <Card>
        <CardBody>
          <div className="confirm-body">
            <div className="confirm-who">
              {/* A remote one says first which relay asks, by its name and its member ID. */}
              {remote && (
                <Text as="p" color="primary" weight="bold" className="remote-head">
                  {`원격: ${nameText(remote.relayName, 61)} `}
                  <span className="relay-id">{`(${plain(remote.relay, 18)})`}</span>
                </Text>
              )}
              {/* What the daemon knows first; the name an agent chose after, on its own line. */}
              <Heading level={3} size="title" className="card-head">
                {'세션 '}
                <span className="id">{plain(c.sessionId, 64)}</span>
                <span className="meta">{` · 프로필 ${plain(c.profile, 60)}`}</span>
                <TimeLeft kit={kit} expiresAt={c.expiresAt} />
              </Heading>
              <Text as="p" color="muted" className="name">
                {`에이전트가 붙인 이름: «${nameText(c.sessionName)}»`}
              </Text>
              <Text as="p" weight="semibold" className="sentence">
                {kit.confirmSentence(c)}
              </Text>
            </div>
            <DescriptionList size="sm" className="confirm-what">
              {(c.details || []).map((d, i) => (
                <DescriptionItem key={i} term={<span className="pilot-term">{plain(d.label, 40)}</span>}>
                  <span className="pilot-value">{kit.detailText(d)}</span>
                </DescriptionItem>
              ))}
            </DescriptionList>
            {/* The same weight for each answer, 거부 first: it is where Tab comes first. */}
            <SteadyPart value={steady}>
              <div className="pilot-actions">
                <SteadyButton answer="deny" onPress={answer('deny')}>
                  거부
                </SteadyButton>
                <SteadyButton answer="approve" onPress={answer('approve')}>
                  허용
                </SteadyButton>
                {c.offerAllowForSession && (
                  <SteadyButton answer="allowForSession" onPress={answer('allowForSession')}>
                    이 세션에서 계속 허용
                  </SteadyButton>
                )}
                {/* No answer, at the other end and lighter: it opens where the agent is. */}
                {c.inWindow && (
                  <span className="confirm-look">
                    <Button color="neutral" buttonStyle="plain" onClick={() => void showSession(kit, String(c.sessionId))}>
                      에이전트 창 보기
                    </Button>
                  </span>
                )}
              </div>
            </SteadyPart>
          </div>
        </CardBody>
      </Card>
    </article>
  );
}

export function Confirms({kit, list}: {kit: Kit; list: [string, Confirmation][]}) {
  return list.map(([key, c]) => <ConfirmCard key={key} id={key} kit={kit} c={c} />);
}
