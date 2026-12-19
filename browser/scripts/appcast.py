#!/usr/bin/env python3
"""appcast.py: version numbers and the appcast (update feed) of a Pegboard release (phase 3c).

    appcast.py version --chromium 156.0.8078.109 --n 3
        {"display": "156.0.8078.109-pb.3", "bundle_version": "8078.109.3",
         "tag": "v156.0.8078.109-pb.3"}
    appcast.py add     --appcast F --n N --chromium V --bundle-version B --display D --url U
                       --length L --ed-signature S --min-system M --channel {stable,canary}
                       --app-feed-url A --feed-url P --slug O/R [--date RFC2822] [--keep K]
    appcast.py promote --appcast F --n N        # canary item N becomes stable (channel dropped)
    appcast.py remove  --appcast F --n N        # a bad canary spreads no further
    appcast.py check   --appcast F --feed-url P --slug O/R [--signed] [--expect F2]   # 0 or 1
                       (the bytes before the signature block, or the whole unsigned file, must
                       be exactly what this tool writes; --expect: and exactly F2's bytes)
    appcast.py max-n   --appcast F              # the largest N ever added; 0 with no file
    appcast.py item    --appcast F --n N        # item N as JSON; exit 3 when there is none
    appcast.py status  --appcast F --status S   # every item's pegboard:status becomes S
    appcast.py only-status-differs --before F --after G   # 0 when G is F with other statuses
                       (S: {"signedAt": ISO, "upstream": [[V, ISO], ...]}, upstream.py status;
                       its signedAt must be later than the feed's)

N is the build number (1, 2, ...; every channel shares it and it only grows). The display
version is <Chromium>-pb.<N>, the tag v<display>, and CFBundleVersion (what Sparkle compares)
<BUILD>.<PATCH>.<N> of the Chromium version.

The appcast is written from a parsed model by one renderer, so a file this tool wrote changes
only where the model changed (promote drops one line). Every write leaves the file unsigned:
Sparkle's sign_update --disable-signing-warning signs it afterwards (it only appends a
sparkle-signatures comment; without the flag it writes the XML again), and a
signed file must not be changed again without signing it again. The rules (phase 3c design, "appcast와 게시"):
- N and sparkle:version only grow, across channels, and removing an item does not lower them
  (the channel's pegboard:highest keeps the largest N and version ever added): no downgrade
  item, no reused N.
- Enclosures are exactly https://github.com/<O>/<R>/releases/download/<tag>/Pegboard-<D>.dmg,
  tag v<D> (rehearsal-v<D> on the rehearsal feed); nothing but HTTPS on github.com.
- The feed is https://<o>.github.io/<R>/appcast.xml (or .../rehearsal/appcast.xml), the app's
  SUFeedURL must be that same feed: a rehearsal build never enters the real appcast.
- Items have exactly the elements and attributes below: nothing that changes how Sparkle
  installs (criticalUpdate, installationType, releaseNotesLink, deltas, ...).
- pegboard:status (phase 3d design, "구버전 경고"), the upstream releases when the feed was signed, for the
  app's outdated-version notice: inside the signed feed, the same in every item (or in none: a
  feed from before 3d), in one canonical JSON form, and its signedAt only moves forward.
"""

import argparse
import base64
import binascii
import datetime
import email.utils
import json
import os
import re
import sys
import tempfile
import xml.etree.ElementTree as ET
from xml.sax.saxutils import escape, quoteattr

CHROMIUM_RE = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
N_RE = re.compile(r"[1-9][0-9]*")


SPARKLE_NS = "http://www.andymatuschak.org/xml-namespaces/sparkle"
PEGBOARD_NS = "https://pegboard.invalid/appcast"
CANARY = "canary"
KEEP = 20
SLUG_RE = re.compile(r"[A-Za-z0-9-]+/[A-Za-z0-9._-]+")
BUNDLE_VERSION_RE = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.([1-9][0-9]*)")
MIN_SYSTEM_RE = re.compile(r"[1-9][0-9]*\.[0-9]+(\.[0-9]+)?")
LENGTH_RE = re.compile(r"[1-9][0-9]*")
SIG_RE = re.compile(r"[A-Za-z0-9+/]{86}==")
SIGNATURE_BLOCK_RE = re.compile(
    rb"<!-- sparkle-signatures:\nedSignature: ([A-Za-z0-9+/]{86}==)\nlength: ([0-9]+)\n-->\n?\Z")
ENCLOSURE_TYPE = "application/octet-stream"
UPSTREAM_VERSION_RE = re.compile(r"(0|[1-9][0-9]{0,3})(\.(0|[1-9][0-9]{0,5})){3}")
ISO_Z_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z")
STATUS_MAX_UPSTREAM = 20


class VersionError(ValueError):
    pass


class AppcastError(ValueError):
    pass


def versions(chromium, n):
    """The display version, CFBundleVersion and tag of build n of a Chromium version."""
    m = CHROMIUM_RE.fullmatch(chromium or "")
    if not m:
        raise VersionError(f"not a Chromium version (MAJOR.MINOR.BUILD.PATCH): {chromium!r}")
    n = str(n)
    if not N_RE.fullmatch(n):
        raise VersionError(f"N must be a whole number from 1, without leading zeros: {n!r}")
    display = f"{chromium}-pb.{n}"
    return {
        "display": display,
        "bundle_version": f"{m.group(3)}.{m.group(4)}.{n}",
        "tag": f"v{display}",
    }


def version_key(v):
    """A sparkle:version as numbers: Sparkle's default comparison for these (all-digit,
    three-part) versions."""
    m = BUNDLE_VERSION_RE.fullmatch(v or "")
    if not m:
        raise AppcastError(f"not a CFBundleVersion <BUILD>.<PATCH>.<N>: {v!r}")
    return tuple(int(x) for x in m.groups())


def expected_feeds(slug):
    """(production feed, rehearsal feed) of a repository's GitHub Pages."""
    if not SLUG_RE.fullmatch(slug or ""):
        raise AppcastError(f"--slug is not a GitHub owner/repository: {slug!r}")
    owner, repo = slug.split("/")
    base = f"https://{owner.lower()}.github.io/{repo}/"
    return base + "appcast.xml", base + "rehearsal/appcast.xml"


def feed_kind(feed, slug):
    """'production' or 'rehearsal' for one of the repository's feeds; anything else fails."""
    production, rehearsal = expected_feeds(slug)
    if feed == production:
        return "production"
    if feed == rehearsal:
        return "rehearsal"
    raise AppcastError(f"--feed-url is not {production} or {rehearsal}: {feed!r}")


def tag_of(display, kind):
    return ("rehearsal-v" if kind == "rehearsal" else "v") + display


def expected_url(slug, display, kind):
    return (f"https://github.com/{slug}/releases/download/{tag_of(display, kind)}/"
            f"Pegboard-{display}.dmg")


def release_page(slug, display, kind):
    return f"https://github.com/{slug}/releases/tag/{tag_of(display, kind)}"


def check_item(item, slug, kind):
    """Raises AppcastError unless the item follows every rule of a feed of this kind."""
    n = item["n"]
    where = f"item N={n}"
    display = item["display"]
    m = re.fullmatch(r"(.+)-pb\.([1-9][0-9]*)", display or "")
    if not m or m.group(2) != str(n):
        raise AppcastError(f"{where}: shortVersionString {display!r} is not <Chromium>-pb.{n}")
    try:
        v = versions(m.group(1), n)
    except VersionError as e:
        raise AppcastError(f"{where}: {e}")
    if item["version"] != v["bundle_version"]:
        raise AppcastError(f"{where}: sparkle:version {item['version']!r} is not "
                           f"{v['bundle_version']} (the CFBundleVersion of {display})")
    if item["title"] != f"Pegboard {display}":
        raise AppcastError(f"{where}: title {item['title']!r}")
    if not MIN_SYSTEM_RE.fullmatch(item["min_system"] or ""):
        raise AppcastError(f"{where}: minimumSystemVersion {item['min_system']!r}")
    if item["channel"] not in (None, CANARY):
        raise AppcastError(f"{where}: channel {item['channel']!r} (only {CANARY} or none)")
    url = expected_url(slug, display, kind)
    if item["url"] != url:
        raise AppcastError(f"{where}: enclosure url {item['url']!r} is not {url}")
    if not isinstance(item["length"], int) or item["length"] <= 0:
        raise AppcastError(f"{where}: enclosure length {item['length']!r}")
    check_signature(item["signature"], where)
    if item["description"] != description(slug, display, kind):
        raise AppcastError(f"{where}: the description is not the one add writes")
    if email.utils.parsedate_tz(item["date"] or "") is None:
        raise AppcastError(f"{where}: pubDate {item['date']!r}")
    if item.get("status") is not None:
        check_status(item["status"], f"{where}: pegboard:status")


def parse_iso_z(t, where):
    if not isinstance(t, str) or not ISO_Z_RE.fullmatch(t):
        raise AppcastError(f"{where}: not a UTC time YYYY-MM-DDTHH:MM:SSZ")
    try:
        return datetime.datetime.strptime(t, "%Y-%m-%dT%H:%M:%SZ").replace(
            tzinfo=datetime.timezone.utc)
    except ValueError:
        raise AppcastError(f"{where}: not a UTC time") from None


def upstream_key(v):
    return tuple(int(p) for p in v.split("."))


def status_text(value):
    """The one canonical text of a status: signedAt, then upstream, no spaces."""
    return json.dumps({"signedAt": value["signedAt"], "upstream": value["upstream"]},
                      separators=(",", ":"), ensure_ascii=True)


def check_status(text, where="pegboard:status"):
    """The status's value when text is a status in its canonical form; else AppcastError."""
    try:
        value = json.loads(text)
    except (ValueError, RecursionError):
        raise AppcastError(f"{where} is not JSON") from None
    if not isinstance(value, dict) or set(value) != {"signedAt", "upstream"}:
        raise AppcastError(f"{where} has keys other than signedAt and upstream")
    parse_iso_z(value["signedAt"], f"{where} signedAt")
    signed = parse_iso_z(value["signedAt"], f"{where} signedAt")
    up = value["upstream"]
    if not isinstance(up, list) or not 1 <= len(up) <= STATUS_MAX_UPSTREAM:
        raise AppcastError(f"{where}: upstream is not a list of 1 to {STATUS_MAX_UPSTREAM} releases")
    previous = None
    for r in up:
        if (not isinstance(r, list) or len(r) != 2 or not isinstance(r[0], str)
                or not UPSTREAM_VERSION_RE.fullmatch(r[0])):
            raise AppcastError(f"{where}: an upstream release is not [version, time]")
        if parse_iso_z(r[1], f"{where} upstream time") > signed:
            raise AppcastError(f"{where}: an upstream release is later than signedAt")
        key = upstream_key(r[0])
        if previous is not None and key >= previous:
            raise AppcastError(f"{where}: upstream is not newest first without repeats")
        previous = key
    if status_text(value) != text:
        raise AppcastError(f"{where} is not in its canonical form")
    return value


def feed_status(feed):
    """The feed's status text (every item has the same one) or None (no item has one)."""
    texts = {i.get("status") for i in feed["items"]}
    if not texts:
        return None
    if len(texts) != 1:
        raise AppcastError("the items' pegboard:status differ (or some have none)")
    return texts.pop()


def check_signature(sig, where):
    if not SIG_RE.fullmatch(sig or ""):
        raise AppcastError(f"{where}: --ed-signature is not an EdDSA signature (base64, 64 bytes)")
    try:
        if len(base64.b64decode(sig, validate=True)) != 64:
            raise AppcastError(f"{where}: --ed-signature is not 64 bytes")
    except binascii.Error:
        raise AppcastError(f"{where}: --ed-signature is not base64")


def check_feed(feed, slug, kind):
    """Every rule over the whole feed (items, order, the high-water mark)."""
    if feed["link"] != (expected_feeds(slug)[0 if kind == "production" else 1]):
        raise AppcastError(f"the channel's link {feed['link']!r} is not this feed")
    seen_n, seen_v = set(), set()
    for item in feed["items"]:
        check_item(item, slug, kind)
        if item["n"] in seen_n:
            raise AppcastError(f"two items with N={item['n']}")
        if item["version"] in seen_v:
            raise AppcastError(f"two items with sparkle:version {item['version']}")
        seen_n.add(item["n"])
        seen_v.add(item["version"])
    by_n = sorted(feed["items"], key=lambda i: i["n"])
    for older, newer in zip(by_n, by_n[1:]):
        if version_key(newer["version"]) <= version_key(older["version"]):
            raise AppcastError(f"item N={newer['n']} ({newer['version']}) is not above "
                               f"N={older['n']} ({older['version']}): a downgrade")
    feed_status(feed)
    hn, hv = feed["highest_n"], feed["highest_version"]
    if by_n:
        if hn < by_n[-1]["n"] or version_key(hv) < version_key(by_n[-1]["version"]):
            raise AppcastError("pegboard:highest is below an item")
    elif hn != 0 and hv is not None:
        version_key(hv)


def parse(data):
    """The appcast's model from its bytes. Anything not of the form render() writes fails."""
    if b"<!DOCTYPE" in data or b"<!ENTITY" in data:
        raise AppcastError("the appcast has a DOCTYPE or ENTITY declaration")
    try:
        root = ET.fromstring(data)
    except ET.ParseError as e:
        raise AppcastError(f"the appcast is not XML: {e}")
    s, p = "{%s}" % SPARKLE_NS, "{%s}" % PEGBOARD_NS
    if root.tag != "rss" or root.attrib != {"version": "2.0"}:
        raise AppcastError("the root is not <rss version=\"2.0\">")
    channels = list(root)
    if len(channels) != 1 or channels[0].tag != "channel" or channels[0].attrib:
        raise AppcastError("the appcast does not have exactly one <channel>")
    feed = {"link": None, "highest_n": 0, "highest_version": None, "items": []}
    header = {"title": None, "link": None, "description": None, "language": None}
    highest_seen = False
    for el in channels[0]:
        if el.tag in header:
            if header[el.tag] is not None or len(el) or el.attrib:
                raise AppcastError(f"the channel's <{el.tag}> is repeated or not plain text")
            header[el.tag] = el.text or ""
        elif el.tag == p + "highest":
            if highest_seen or len(el) or (el.text or "").strip() or set(el.attrib) != {"n", "version"}:
                raise AppcastError("pegboard:highest is not one <pegboard:highest n= version=/>")
            highest_seen = True
            if not LENGTH_RE.fullmatch(el.attrib["n"]):
                raise AppcastError(f"pegboard:highest n={el.attrib['n']!r}")
            feed["highest_n"] = int(el.attrib["n"])
            feed["highest_version"] = el.attrib["version"]
            version_key(el.attrib["version"])
        elif el.tag == "item":
            feed["items"].append(parse_item(el, s, p))
        else:
            raise AppcastError(f"the channel has an unknown element <{el.tag}>")
    if None in header.values() or not highest_seen:
        raise AppcastError("the channel lacks title, link, description, language or pegboard:highest")
    feed["link"] = header["link"]
    return feed


def parse_item(el, s, p):
    names = {"title": "title", "pubDate": "date", p + "n": "n", p + "status": "status",
             s + "version": "version",
             s + "shortVersionString": "display", s + "minimumSystemVersion": "min_system",
             s + "channel": "channel", "description": "description"}
    item = {v: None for v in names.values()}
    item.update(url=None, length=None, signature=None)
    enclosure = False
    if el.attrib:
        raise AppcastError("an <item> has attributes")
    for child in el:
        if child.tag in names:
            key = names[child.tag]
            if item[key] is not None or len(child) or child.attrib:
                raise AppcastError(f"an item's <{child.tag}> is repeated or not plain text")
            item[key] = child.text or ""
        elif child.tag == "enclosure":
            if enclosure or len(child) or (child.text or "").strip():
                raise AppcastError("an item has more than one or a strange <enclosure>")
            enclosure = True
            want = {"url", "length", "type", s + "edSignature"}
            if set(child.attrib) != want:
                raise AppcastError(f"an enclosure's attributes are {sorted(child.attrib)}, not {sorted(want)}")
            if child.attrib["type"] != ENCLOSURE_TYPE:
                raise AppcastError(f"an enclosure's type is {child.attrib['type']!r}")
            item["url"] = child.attrib["url"]
            length = child.attrib["length"]
            item["length"] = int(length) if LENGTH_RE.fullmatch(length) else length
            item["signature"] = child.attrib[s + "edSignature"]
        else:
            raise AppcastError(f"an item has an unknown element <{child.tag}>")
    for key in ("title", "date", "n", "version", "display", "min_system", "description"):
        if item[key] is None:
            raise AppcastError(f"an item has no {key}")
    if not enclosure:
        raise AppcastError("an item has no enclosure")
    if not LENGTH_RE.fullmatch(item["n"]):
        raise AppcastError(f"an item's pegboard:n is not a build number: {item['n']!r}")
    item["n"] = int(item["n"])
    return item


def load(path):
    """The model of the appcast at path, or of an empty feed when there is no file."""
    if not os.path.exists(path):
        return {"link": None, "highest_n": 0, "highest_version": None, "items": []}
    with open(path, "rb") as f:
        return parse(f.read())


def description(slug, display, kind):
    chromium = display.rsplit("-pb.", 1)[0]
    page = release_page(slug, display, kind)
    return (f"<p>Pegboard {escape(display)} (Chromium {escape(chromium)}).</p>"
            f"<p><a href={quoteattr(page)}>Release notes and the SHA-256 of the download</a></p>")


def render(feed):
    """The appcast's bytes: UTF-8, newest item first, one line feed at the end."""
    t = escape
    out = ['<?xml version="1.0" encoding="utf-8"?>',
           f'<rss version="2.0" xmlns:sparkle="{SPARKLE_NS}" xmlns:pegboard="{PEGBOARD_NS}">',
           "  <channel>",
           "    <title>Pegboard</title>",
           f"    <link>{t(feed['link'])}</link>",
           "    <description>Pegboard updates</description>",
           "    <language>en</language>",
           f"    <pegboard:highest n=\"{feed['highest_n']}\" version={quoteattr(feed['highest_version'])}/>"]
    for i in sorted(feed["items"], key=lambda i: -i["n"]):
        out += ["    <item>",
                f"      <title>{t(i['title'])}</title>",
                f"      <pubDate>{t(i['date'])}</pubDate>",
                f"      <pegboard:n>{i['n']}</pegboard:n>"]
        if i.get("status") is not None:
            out.append(f"      <pegboard:status>{t(i['status'])}</pegboard:status>")
        out += [
                f"      <sparkle:version>{t(i['version'])}</sparkle:version>",
                f"      <sparkle:shortVersionString>{t(i['display'])}</sparkle:shortVersionString>",
                f"      <sparkle:minimumSystemVersion>{t(i['min_system'])}</sparkle:minimumSystemVersion>"]
        if i["channel"] is not None:
            out.append(f"      <sparkle:channel>{t(i['channel'])}</sparkle:channel>")
        out += [f"      <description>{t(i['description'])}</description>",
                f"      <enclosure url={quoteattr(i['url'])} length=\"{i['length']}\""
                f" type=\"{ENCLOSURE_TYPE}\" sparkle:edSignature={quoteattr(i['signature'])}/>",
                "    </item>"]
    out += ["  </channel>", "</rss>"]
    return ("\n".join(out) + "\n").encode("utf-8")


def write(path, feed):
    """Writes the feed atomically (a refused change leaves the old file as it was)."""
    data = render(feed)
    if parse(data) != feed:
        raise AppcastError("internal: the rendered appcast does not read back the same")
    d = os.path.dirname(os.path.abspath(path))
    fd, tmp = tempfile.mkstemp(dir=d, prefix=".appcast-")
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data)
        os.replace(tmp, path)
    except BaseException:
        os.unlink(tmp)
        raise


def trim(items, keep):
    """The newest `keep` items, and the newest stable item even when it is older."""
    by_n = sorted(items, key=lambda i: -i["n"])
    kept = by_n[:keep]
    stable = [i for i in by_n if i["channel"] is None]
    if stable and stable[0] not in kept:
        kept.append(stable[0])
    return kept


def cmd_add(a):
    kind = feed_kind(a.feed_url, a.slug)
    if a.app_feed_url != a.feed_url:
        production, rehearsal = expected_feeds(a.slug)
        if a.app_feed_url == rehearsal:
            raise AppcastError("--app-feed-url: the app is a rehearsal build (its SUFeedURL is the "
                               "rehearsal feed); it never goes into the real appcast")
        raise AppcastError(f"--app-feed-url: the app's SUFeedURL {a.app_feed_url!r} is not this "
                           f"feed {a.feed_url}")
    if a.channel not in ("stable", CANARY):
        raise AppcastError(f"--channel is stable or {CANARY}")
    try:
        v = versions(a.chromium, a.n)
    except VersionError as e:
        raise AppcastError(str(e))
    n = int(a.n)
    if a.bundle_version != v["bundle_version"]:
        raise AppcastError(f"--bundle-version {a.bundle_version!r} is not {v['bundle_version']}")
    if a.display != v["display"]:
        raise AppcastError(f"--display {a.display!r} is not {v['display']}")
    if a.url != expected_url(a.slug, a.display, kind):
        raise AppcastError(f"--url must be {expected_url(a.slug, a.display, kind)}: {a.url!r}")
    if not LENGTH_RE.fullmatch(a.length or ""):
        raise AppcastError(f"--length is not a positive whole number: {a.length!r}")
    check_signature(a.ed_signature, "--ed-signature")
    if not MIN_SYSTEM_RE.fullmatch(a.min_system or ""):
        raise AppcastError(f"--min-system is not a macOS version: {a.min_system!r}")
    if a.keep < 1:
        raise AppcastError("--keep is at least 1")
    feed = load(a.appcast)
    if feed["link"] is None:
        feed["link"] = a.feed_url
    elif feed["link"] != a.feed_url:
        raise AppcastError(f"the appcast is the feed {feed['link']}, not {a.feed_url}")
    check_feed(feed, a.slug, kind)
    if n <= feed["highest_n"] or any(i["n"] >= n for i in feed["items"]):
        raise AppcastError(f"N={n} is not above the largest N added so far ({feed['highest_n']})")
    newest = [feed["highest_version"]] if feed["highest_version"] else []
    newest += [i["version"] for i in feed["items"]]
    for old in newest:
        if version_key(v["bundle_version"]) <= version_key(old):
            raise AppcastError(f"sparkle:version {v['bundle_version']} is not above {old} "
                               "(no downgrade, whatever the channel)")
    item = {"title": f"Pegboard {a.display}",
            "date": a.date or email.utils.formatdate(usegmt=True),
            "n": n, "version": v["bundle_version"], "display": a.display,
            "min_system": a.min_system, "channel": CANARY if a.channel == CANARY else None,
            "description": description(a.slug, a.display, kind),
            "url": a.url, "length": int(a.length), "signature": a.ed_signature,
            "status": feed_status(feed)}
    check_item(item, a.slug, kind)
    feed["items"] = trim(feed["items"] + [item], a.keep)
    feed["highest_n"] = n
    feed["highest_version"] = v["bundle_version"]
    check_feed(feed, a.slug, kind)
    write(a.appcast, feed)


def find_item(feed, n):
    for i in feed["items"]:
        if i["n"] == n:
            return i
    return None


def cmd_promote(a):
    feed = load(a.appcast)
    item = find_item(feed, int(a.n))
    if item is None:
        raise AppcastError(f"no item N={a.n} in {a.appcast}")
    if item["channel"] != CANARY:
        raise AppcastError(f"item N={a.n} is not a canary item (already stable?)")
    for other in feed["items"]:
        if other["channel"] is None and version_key(other["version"]) > version_key(item["version"]):
            raise AppcastError(f"a newer stable item (N={other['n']}) is already out")
    item["channel"] = None
    write(a.appcast, feed)


def cmd_status(a):
    value = check_status(a.status, "--status")
    signed = parse_iso_z(value["signedAt"], "--status signedAt")
    if signed > datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(days=1):
        raise AppcastError("--status is signed more than a day in the future")
    feed = load(a.appcast)
    if not feed["items"]:
        raise AppcastError(f"{a.appcast} has no items to carry the status")
    old = feed_status(feed)
    if old is not None:
        old_value = check_status(old)
        if signed <= parse_iso_z(old_value["signedAt"], "the feed's"):
            raise AppcastError(f"--status signedAt {value['signedAt']} is not later than the feed's "
                               f"{old_value['signedAt']}")
        if upstream_key(value["upstream"][0][0]) < upstream_key(old_value["upstream"][0][0]):
            raise AppcastError(f"--status's newest upstream release {value['upstream'][0][0]} is "
                               f"below the feed's {old_value['upstream'][0][0]}")
    for item in feed["items"]:
        item["status"] = a.status
    write(a.appcast, feed)


def cmd_only_status_differs(a):
    before, after = load(a.before), load(a.after)
    for feed in (before, after):
        for item in feed["items"]:
            item["status"] = None
    if before != after:
        raise AppcastError("the appcasts differ in more than their status")


def cmd_remove(a):
    feed = load(a.appcast)
    item = find_item(feed, int(a.n))
    if item is None:
        raise AppcastError(f"no item N={a.n} in {a.appcast}")
    feed["items"].remove(item)
    write(a.appcast, feed)


def cmd_check(a):
    with open(a.appcast, "rb") as f:
        data = f.read()
    m = SIGNATURE_BLOCK_RE.search(data)
    if a.signed and not m:
        raise AppcastError("the appcast is not signed (no sparkle-signatures block at its end)")
    if m or b"sparkle-signatures" in data:
        # Whenever there is a signature (also without --signed), it covers exactly the file up
        # to it, and there is one.
        if not m:
            raise AppcastError("a sparkle-signatures block that is not one well-formed block at the end")
        if int(m.group(2)) != m.start():
            raise AppcastError("the signature block does not cover the file up to it")
        if data.count(b"sparkle-signatures") != 1:
            raise AppcastError("more than one signature block")
    # The bytes the signature covers (all of an unsigned file) are exactly what this tool
    # writes for their model: nothing Sparkle reads can hide outside the model (comments,
    # whitespace, another serialization), and sign_update changed nothing but appended.
    body = data[:m.start()] if m else data
    feed = parse(body)
    if render(feed) != body:
        raise AppcastError("the appcast is not exactly as appcast.py writes it (before its signature)")
    kind = feed_kind(a.feed_url, a.slug)
    check_feed(feed, a.slug, kind)
    if a.expect is not None:
        with open(a.expect, "rb") as f:
            if f.read() != body:
                raise AppcastError(f"the appcast before its signature is not the bytes of {a.expect}")


def cmd_max_n(a):
    """The largest N of the items and of pegboard:highest. Reads only those (an appcast of an
    older form still answers), but an item without exactly one build number fails: an
    unreadable appcast is not an empty one."""
    if not os.path.exists(a.appcast):
        print(0)
        return
    with open(a.appcast, "rb") as f:
        data = f.read()
    if b"<!DOCTYPE" in data or b"<!ENTITY" in data:
        raise AppcastError("the appcast has a DOCTYPE or ENTITY declaration")
    try:
        root = ET.fromstring(data)
    except ET.ParseError as e:
        raise AppcastError(f"the appcast is not XML: {e}")
    ns = [0]
    for item in root.iter("item"):
        found = item.findall("{%s}n" % PEGBOARD_NS)
        if len(found) != 1 or not LENGTH_RE.fullmatch((found[0].text or "").strip()):
            raise AppcastError("an appcast item does not have exactly one build number (pegboard:n)")
        ns.append(int(found[0].text.strip()))
    for highest in root.iter("{%s}highest" % PEGBOARD_NS):
        if not LENGTH_RE.fullmatch(highest.get("n") or ""):
            raise AppcastError("pegboard:highest has no build number")
        ns.append(int(highest.get("n")))
    print(max(ns))


def cmd_item(a):
    item = find_item(load(a.appcast), int(a.n))
    if item is None:
        return 3
    print(json.dumps(item, sort_keys=True))
    return 0


def main(argv):
    parser = argparse.ArgumentParser(prog="appcast.py")
    sub = parser.add_subparsers(dest="command", required=True)
    v = sub.add_parser("version", help="the version numbers of build N")
    v.add_argument("--chromium", required=True)
    v.add_argument("--n", required=True)
    add = sub.add_parser("add", help="adds build N")
    for name in ("appcast", "n", "chromium", "bundle-version", "display", "url", "length",
                 "ed-signature", "min-system", "channel", "app-feed-url", "feed-url", "slug"):
        add.add_argument("--" + name, required=True)
    add.add_argument("--date")
    add.add_argument("--keep", type=int, default=KEEP)
    for name in ("promote", "remove", "item"):
        c = sub.add_parser(name)
        c.add_argument("--appcast", required=True)
        c.add_argument("--n", required=True, type=int)
    c = sub.add_parser("check")
    c.add_argument("--appcast", required=True)
    c.add_argument("--feed-url", required=True)
    c.add_argument("--slug", required=True)
    c.add_argument("--signed", action="store_true")
    c.add_argument("--expect")
    c = sub.add_parser("max-n")
    c.add_argument("--appcast", required=True)
    c = sub.add_parser("status")
    c.add_argument("--appcast", required=True)
    c.add_argument("--status", required=True)
    c = sub.add_parser("only-status-differs")
    c.add_argument("--before", required=True)
    c.add_argument("--after", required=True)
    args = parser.parse_args(argv)
    try:
        if args.command == "version":
            print(json.dumps(versions(args.chromium, args.n)))
        elif args.command == "add":
            cmd_add(args)
        elif args.command == "promote":
            cmd_promote(args)
        elif args.command == "remove":
            cmd_remove(args)
        elif args.command == "check":
            cmd_check(args)
        elif args.command == "max-n":
            cmd_max_n(args)
        elif args.command == "status":
            cmd_status(args)
        elif args.command == "only-status-differs":
            cmd_only_status_differs(args)
        elif args.command == "item":
            return cmd_item(args)
    except (VersionError, AppcastError, OSError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
