// What `pegboard mcp --allow-domain` takes: crates/pegboard-core/src/policy.rs is_host, the same
// rule here so that a setting copied from the page is one the daemon takes. Both are tested with
// test/hosts.json.

const isIPv4 = (s: string) => /^(?:(?:0|[1-9]\d?|1\d\d|2[0-4]\d|25[0-5])(?:\.(?!$)|$)){4}$/.test(s);

// As Rust's Ipv6Addr reads it: eight groups, or fewer around one "::"; the last two may be an IPv4
// address. No brackets, no zone.
function isIPv6(s: string): boolean {
  const halves = s.split('::');
  if (halves.length > 2) return false;
  let groups = 0;
  for (const [i, half] of halves.entries()) {
    if (!half && halves.length === 2) continue;
    const parts = half.split(':');
    for (const [j, p] of parts.entries()) {
      const isLast = i === halves.length - 1 && j === parts.length - 1;
      if (/^[0-9a-f]{1,4}$/i.test(p)) groups++;
      else if (isLast && isIPv4(p)) groups += 2;
      else return false;
    }
  }
  return halves.length === 2 ? groups <= 7 : groups === 8;
}

export const isAddress = (s: string) => isIPv4(s) || isIPv6(s);

export function isHost(s: string): boolean {
  if (isAddress(s)) return true;
  const labels = s.split('.');
  const last = labels.at(-1)!;
  return (
    s.length <= 253 &&
    !/^[0-9]*$/.test(last) &&
    !/^0x/i.test(last) &&
    labels.every((l) => l.length <= 63 && /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/i.test(l))
  );
}

/** The host that `text` was likely meant to be: that of an address pasted whole, one without its
 * wildcard, port or last dot, a name in another script as DNS has it. Null when there is none. */
export function hostIn(text: string): string | null {
  const bare = text.replace(/^(?:\*\.)+/, '');
  let host: string;
  try {
    // (A scheme without its slashes is read the same, and the bundle names no address: it asks none.)
    host = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(bare) ? bare : `http:${bare}`).hostname;
  } catch {
    return null;
  }
  host = host.replace(/^\[|\]$|\.$/g, '');
  // (A number is read as an address: 1 is 0.0.0.1.)
  const isSame = bare.toLowerCase().includes(host) || /[^\0-\x7f]/.test(bare);
  return isHost(host) && isSame ? host : null;
}
