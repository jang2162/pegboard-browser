// The escaping of app.js (plain, nameText) for the replay page that the daemon serves, which has no
// app.js. test/names.spec.mjs holds the two together.

// Control characters, and format and invisible ones (app.js HIDDEN).
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/g;
const HIDDEN = new RegExp(
  '[\\u00ad\\u0600-\\u0605\\u061c\\u06dd\\u070f\\u0890\\u0891\\u08e2\\u180e' +
    '\\u200b-\\u200f\\u2028-\\u202e\\u2060-\\u2064\\u2066-\\u206f\\ufeff\\ufff9-\\ufffb' +
    '\\u{110bd}\\u{110cd}\\u{13430}-\\u{1343f}\\u{1bca0}-\\u{1bca3}\\u{1d173}-\\u{1d17a}' +
    '\\u{e0001}\\u{e0020}-\\u{e007f}\\u034f\\u115f\\u1160\\u3164\\uffa0\\ufe00-\\ufe0f' +
    '\\u{e0100}-\\u{e01ef}]',
  'gu',
);

/** A name an agent gave: no character of it can look like the page's own marks around it. */
export function nameText(text: unknown, max = 80): string {
  const s = String(text ?? '').replace(CONTROL, '·').replace(HIDDEN, '�');
  const cut = s.length > max ? `${s.slice(0, max)}…` : s;
  return cut.replace(/[«»()·]/g, (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`);
}
