// How long ago something was. It goes on by itself; the exact time is its tooltip.
import {RelativeTime} from '@develma/ui';
import type {Kit} from './kit.ts';

/** `ts` may be another machine's word: what is no time is its text, escaped. It is as wide with
 * every text (pilot.css), so that a minute that passes does not move what is around it. */
export function Ago({kit, ts}: {kit: Kit; ts: unknown}) {
  const isTime = typeof ts === 'string' && !Number.isNaN(Date.parse(ts));
  return isTime ? <RelativeTime value={ts} className="ago" /> : <span>{kit.nameText(ts, 40)}</span>;
}
