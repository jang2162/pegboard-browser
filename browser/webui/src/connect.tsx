// How an agent is connected: the MCP setting for its program, with what its sessions may open.
// That limit cannot be changed once a session is made, so it is set here.
import {Alert, Button, Card, CardBody, Field, Text, TextInput} from '@develma/ui';
import {Fragment, useEffect, useState} from 'react';
import {hostIn, isAddress, isHost} from './hosts.ts';
import type {Kit} from './kit.ts';

// Where the app belongs: for a daemon that does not say where it is.
const INSTALLED = '/Applications/Pegboard.app/Contents/Helpers/pegboard';
// The browser copies no more (ui_handler.cc kMaxCopyBytes).
const MOST_BYTES = 4096;
// A name that is still being typed is not refused yet.
const TYPING_MS = 700;

/** `overview`'s `connect` (crates/pegboard-core/src/ui/connect.rs). Not there from an older daemon. */
export type ConnectInfo = {
  command?: unknown;
  moveFirst?: unknown;
  requireAllowDomain?: unknown;
  forceNoLocalhost?: unknown;
};

const WHOLE_TLD = (name: string) => `‘${name}’: 이 이름으로 끝나는 모든 사이트를 열 수 있습니다.`;

/** What was typed as the daemon takes it, or why it does not. */
function read(kit: Kit, text: string, required: boolean): {domains: string[]; error?: string; note?: string} {
  const typed = text.split(/[\s,]+/).filter(Boolean);
  if (!typed.length) return {domains: [], error: text.trim() || required ? '도메인을 입력하세요.' : undefined};
  const bad = typed.find((t) => !isHost(t));
  if (bad !== undefined) {
    const meant = hostIn(bad);
    if (!meant) return {domains: [], error: `사용할 수 없는 도메인입니다: ‘${kit.plain(bad, 60)}’`};
    if (bad.includes('*')) return {domains: [], error: `와일드카드는 사용할 수 없습니다. 하위 도메인은 이미 포함됩니다. 다음과 같이 입력하세요: ${meant}`};
    if (/[^\0-\x7f]/.test(bad)) return {domains: [], error: `영문이 아닌 도메인은 변환한 이름으로 입력하세요: ${meant}`};
    return {domains: [], error: `주소와 포트 없이 도메인만 입력하세요: ${meant}`};
  }
  const domains = [...new Set(typed.map((t) => t.toLowerCase()))];
  const wide = domains.find((d) => !d.includes('.') && d !== 'localhost' && !isAddress(d));
  return {domains, note: wide && WHOLE_TLD(wide)};
}

export function Connect({kit, info}: {kit: Kit; info?: ConnectInfo}) {
  const [text, setText] = useState('');
  const [settled, setSettled] = useState(true);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (settled) return;
    const t = setTimeout(() => setSettled(true), TYPING_MS);
    return () => clearTimeout(t);
  }, [settled, text]);

  const required = info?.requireAllowDomain === true;
  const command = typeof info?.command === 'string' && kit.plain(info.command, 2000) === info.command ? info.command : null;
  const {domains, error: wrong, note} = read(kit, text, required);
  const args = ['mcp', ...(domains.length ? ['--allow-domain', domains.join(',')] : [])];
  const json = JSON.stringify({mcpServers: {pegboard: {command: command ?? INSTALLED, args}}});
  const error = wrong ?? (new TextEncoder().encode(json).length > MOST_BYTES ? '도메인이 너무 많아 복사할 수 없습니다.' : undefined);
  const shows = !!error && !!text && settled;
  // What stands there while a name is being typed: half of it is not taken, and the setting would
  // come and go.
  const [valid, setValid] = useState(error ? null : json);
  if (!error && valid !== json) setValid(json);
  const shown = error && settled ? null : valid;
  const empties = required
    ? '이 기기의 정책에 따라 하나 이상 입력해야 합니다.'
    : !info
      ? '비우면 이 기기의 정책이 차단하지 않는 모든 공개 사이트와 localhost를 열 수 있습니다.'
      : `비우면 모든 공개 사이트${info.forceNoLocalhost === true ? '를' : '와 localhost를'} 열 수 있습니다.`;
  const copy = () =>
    kit
      .send('copy', json)
      .then(() => setCopied(true))
      .catch((e) => kit.say(`복사하지 못했습니다. ${kit.errorText(e)}`, true));

  return (
    <Card className="pilot-connect">
      <CardBody className="pilot-fields">
        <Text as="p">아래 설정을 에이전트 프로그램의 MCP 설정에 추가하고, 그 프로그램을 다시 시작하세요.</Text>
        {info?.moveFirst === true && (
          <Alert color="warn">
            Pegboard가 아직 응용 프로그램 폴더에 없습니다. 폴더로 옮긴 뒤 다시 여세요. 아래 설정에는 옮긴 뒤의 위치가 있습니다.
          </Alert>
        )}
        <Field
          label={required ? '열 수 있는 도메인' : '열 수 있는 도메인 (선택)'}
          description={`하위 도메인도 포함합니다. ${empties}`}
          isInvalid={shows}
          errorMessage={shows ? error : undefined}
        >
          <TextInput
            value={text}
            placeholder="example.com, docs.example.com"
            autoComplete="off"
            spellCheck={false}
            onBlur={() => setSettled(true)}
            onChange={(e) => {
              setText(e.target.value);
              setSettled(false);
              setCopied(false);
            }}
          />
        </Field>
        {note && settled && (
          <Text as="p" color="warn">
            {note}
          </Text>
        )}
        {/* Nothing to copy by hand either while it would not say what was typed. */}
        {!shown ? (
          <Text as="p" color="muted" className="pilot-code">
            도메인을 올바르게 입력하면 설정이 표시됩니다.
          </Text>
        ) : (
          <code className="pilot-code" aria-label="MCP 설정">
            {shown.split(/(?<=[,/:])/).map((x, i) => (
              <Fragment key={i}>
                {x}
                <wbr />
              </Fragment>
            ))}
          </code>
        )}
        {!command && info?.moveFirst !== true && (
          <Text as="p" color="muted">
            Pegboard가 응용 프로그램 폴더에 없으면 command의 경로를 수정하세요.
          </Text>
        )}
        <div className="pilot-actions">
          <Button color="primary" disabled={!!error} onClick={() => void copy()}>
            {copied ? '복사됨' : '설정 복사'}
          </Button>
          <span className="pilot-said" aria-live="polite">
            {copied ? '설정을 복사했습니다' : ''}
          </span>
        </div>
      </CardBody>
    </Card>
  );
}
