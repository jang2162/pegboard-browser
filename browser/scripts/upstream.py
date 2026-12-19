#!/usr/bin/env python3
"""upstream.py: Chromium Extended Stable releases from two public sources (phase 3d design, "업스트림 판 조회").

    upstream.py releases --channel extended --platform mac [--fixtures DIR]
        {"releases": [{"version", "milestone", "released", "commit"}, ...newest first],
         "pending": [V, ...]}
    upstream.py newer    --than V [--fixtures DIR]
        {"releases": [...the releases above V, oldest first], "pending": [...]}
    upstream.py status   --signed-at ISO [--keep 10] [--fixtures DIR]
        {"signedAt": ISO, "upstream": [[V, released], ...newest first]}   (the feed status)
    upstream.py advisory --version V [--fixtures DIR]
        {"url": U, "cves": {"Critical": n, ...}} or {} when no post names V (information only)
    upstream.py compare  A B
        -1, 0 or 1
    upstream.py feed     --url U [--fixtures DIR]
        {"maxN": n, "signedAt": ISO or null}   (our appcast: its pegboard:highest and the
        latest pegboard:status signedAt; for reports only: the feed's EdDSA signature is NOT
        verified here, so nothing is decided from it)

Sources (HTTPS only, 20 s, at most 4 MB; the blog 8 MB; redirects only to the same host):
- VersionHistory (versionhistory.googleapis.com/v1/chrome/platforms/<p>/channels/<c>/versions,
  newest 20): which versions the channel has.
- chromiumdash (chromiumdash.appspot.com/fetch_releases, newest 20): when each came out and its
  chromium/src commit.
- the Chrome Releases blog's Atom feed (advisory only; never used to decide anything).

Every value is checked before use: versions ^\\d{1,4}(\\.\\d{1,6}){3}$, commits ^[0-9a-f]{40}$,
times a plausible UTC instant. One bad value fails the whole source. The two sources are
merged on the versions both list; the newest version of either one that the other lacks is
left out and named in "pending" (a rollout that one source has not caught up with yet).

Output is one JSON line on stdout. Failure is exit code 2 with one line on stderr: the reason
the releases could not be checked. --fixtures DIR reads versionhistory.json, chromiumdash.json
blog.xml and appcast.xml from DIR instead of the network (tests).
"""

import argparse
import datetime
import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET

sys.dont_write_bytecode = True

VERSION_RE = re.compile(r"^\d{1,4}(\.\d{1,6}){3}$")
COMMIT_RE = re.compile(r"^[0-9a-f]{40}$")
PLATFORM_RE = re.compile(r"^[a-z]{1,16}$")
TIMEOUT = 20
# The longest one answer may take to arrive, however slowly it trickles in.
DEADLINE = 60
LIMIT = 4 * 1024 * 1024
BLOG_LIMIT = 8 * 1024 * 1024
NEWEST = 20
VERSIONHISTORY = ("https://versionhistory.googleapis.com/v1/chrome/platforms/{platform}"
                  "/channels/{channel}/versions?order_by=version%20desc&page_size={n}")
CHROMIUMDASH = ("https://chromiumdash.appspot.com/fetch_releases"
                "?channel={channel}&platform={platform}&num={n}")
# ?redirect=false: without it the blog sends readers to its feed elsewhere over plain HTTP.
BLOG = "https://chromereleases.googleblog.com/feeds/posts/default?redirect=false"
BLOG_HOST = "chromereleases.googleblog.com"
ATOM = "{http://www.w3.org/2005/Atom}"
SEVERITIES = ("Critical", "High", "Medium", "Low")
PEGBOARD_NS = "{https://pegboard.invalid/appcast}"
# Our appcast on GitHub Pages: https://<owner>.github.io/<repo>/appcast.xml (or rehearsal/).
FEED_RE = re.compile(r"^https://[a-z0-9-]{1,39}\.github\.io/[A-Za-z0-9._-]{1,100}"
                     r"(/rehearsal)?/appcast\.xml$")
# chromiumdash times before this are not Extended Stable releases of a tracked milestone.
EARLIEST = datetime.datetime(2020, 1, 1, tzinfo=datetime.timezone.utc)


class Unchecked(Exception):
    """The releases cannot be checked (a source is down or sent something unexpected)."""


def version_key(v):
    if not isinstance(v, str) or not VERSION_RE.match(v):
        raise Unchecked("a value is not a version")
    return tuple(int(p) for p in v.split("."))


def compare(a, b):
    ka, kb = version_key(a), version_key(b)
    return (ka > kb) - (ka < kb)


def iso(t):
    """A UTC instant as 2026-12-01T19:43:48Z."""
    return t.astimezone(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def parse_iso(s):
    """An ISO 8601 time with a zone (Z or +hh:mm), as an aware datetime."""
    if not isinstance(s, str) or len(s) > 40 or not re.match(
            r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{1,9})?(Z|[+-]\d{2}:\d{2})$", s):
        raise Unchecked("a value is not an ISO time")
    s = re.sub(r"\.(\d{1,6})\d*", r".\1", s).replace("Z", "+00:00")
    try:
        return datetime.datetime.fromisoformat(s)
    except ValueError as e:
        raise Unchecked("a value is not an ISO time") from None


def now():
    return datetime.datetime.now(datetime.timezone.utc)


def check_redirect(old_url, new_url):
    """Raises unless new_url is HTTPS on old_url's host."""
    old, new = urllib.parse.urlsplit(old_url), urllib.parse.urlsplit(new_url)
    if new.scheme != "https" or new.hostname != old.hostname:
        raise Unchecked("a redirect left HTTPS or the host")


class SameHostRedirects(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        check_redirect(req.full_url, newurl)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def fetch(url, limit=LIMIT, urlopen=None):
    """The body of an HTTPS GET of url, at most limit bytes."""
    if urllib.parse.urlsplit(url).scheme != "https":
        raise Unchecked("not an HTTPS address")
    if urlopen is None:
        urlopen = urllib.request.build_opener(SameHostRedirects).open
    source = urllib.parse.urlsplit(url).hostname
    req = urllib.request.Request(url, headers={"User-Agent": "pegboard-upstream/1"})
    deadline = time.monotonic() + DEADLINE
    try:
        with urlopen(req, timeout=TIMEOUT) as r:
            chunks, size = [], 0
            while size <= limit:
                if time.monotonic() > deadline:
                    raise Unchecked(f"{source}: the answer took too long")
                chunk = r.read(min(65536, limit + 1 - size))
                if not chunk:
                    break
                chunks.append(chunk)
                size += len(chunk)
            body = b"".join(chunks)
    except Unchecked:
        raise
    except (urllib.error.URLError, OSError, ValueError):
        raise Unchecked(f"{source}: the request failed") from None
    if len(body) > limit:
        raise Unchecked(f"{source}: the answer is too large")
    return body


class Sources:
    """The three responses, from the network or from a fixtures directory."""

    def __init__(self, fixtures=None):
        self.fixtures = fixtures

    def _get(self, name, url, limit):
        if self.fixtures is None:
            return fetch(url, limit)
        try:
            with open(os.path.join(self.fixtures, name), "rb") as f:
                return f.read(limit + 1)
        except OSError as e:
            raise Unchecked(f"{name}: cannot read the fixture") from None

    def versionhistory(self, platform, channel):
        return self._get("versionhistory.json",
                         VERSIONHISTORY.format(platform=platform, channel=channel, n=NEWEST),
                         LIMIT)

    def chromiumdash(self, platform, channel):
        return self._get("chromiumdash.json",
                         CHROMIUMDASH.format(platform=platform.capitalize(),
                                             channel=channel.capitalize(), n=NEWEST),
                         LIMIT)

    def blog(self):
        return self._get("blog.xml", BLOG, BLOG_LIMIT)

    def feed(self, url):
        return self._get("appcast.xml", url, LIMIT)


def xml_root(body, what):
    """The parsed XML of body; no DOCTYPE or ENTITY declarations (no entity expansion)."""
    if b"<!DOCTYPE" in body or b"<!ENTITY" in body:
        raise Unchecked(f"{what}: declarations are not accepted")
    try:
        return ET.fromstring(body)
    except ET.ParseError:
        raise Unchecked(f"{what}: not XML") from None


def json_body(body, what):
    try:
        return json.loads(body)
    except (ValueError, UnicodeDecodeError):
        raise Unchecked(f"{what}: not JSON") from None


def versionhistory_versions(body):
    """The versions VersionHistory lists, newest first (at most NEWEST)."""
    data = json_body(body, "versionhistory")
    items = data.get("versions") if isinstance(data, dict) else None
    if not isinstance(items, list) or not items:
        raise Unchecked("versionhistory: no versions")
    versions = []
    for item in items:
        v = item.get("version") if isinstance(item, dict) else None
        version_key(v)
        versions.append(v)
    return sorted(set(versions), key=version_key, reverse=True)[:NEWEST]


def chromiumdash_releases(body, channel, platform):
    """{version: (released datetime, commit)} from chromiumdash (at most NEWEST)."""
    data = json_body(body, "chromiumdash")
    if not isinstance(data, list) or not data:
        raise Unchecked("chromiumdash: no releases")
    latest = now() + datetime.timedelta(days=1)
    out = {}
    for item in data:
        if not isinstance(item, dict):
            raise Unchecked("chromiumdash: not a release")
        v = item.get("version")
        version_key(v)
        if str(item.get("channel", "")).lower() != channel or \
                str(item.get("platform", "")).lower() != platform:
            raise Unchecked("chromiumdash: a release of another channel or platform")
        if item.get("milestone") != version_key(v)[0]:
            raise Unchecked("chromiumdash: a milestone does not match its version")
        commit = (item.get("hashes") or {}).get("chromium") \
            if isinstance(item.get("hashes"), dict) else None
        if not isinstance(commit, str) or not COMMIT_RE.match(commit):
            raise Unchecked("chromiumdash: a commit is not 40 hex digits")
        ms = item.get("time")
        if not isinstance(ms, int) or isinstance(ms, bool):
            raise Unchecked("chromiumdash: a time is not a number")
        try:
            released = datetime.datetime.fromtimestamp(ms / 1000, datetime.timezone.utc)
        except (OverflowError, OSError, ValueError):
            raise Unchecked("chromiumdash: a time is out of range") from None
        if not EARLIEST <= released <= latest:
            raise Unchecked("chromiumdash: a time is out of range")
        if v in out and out[v][1] != commit:
            raise Unchecked("chromiumdash: a version is listed with two commits")
        out.setdefault(v, (released, commit))
    newest = sorted(out, key=version_key, reverse=True)[:NEWEST]
    return {v: out[v] for v in newest}


def releases(sources, channel="extended", platform="mac"):
    """(releases newest first, pending versions) from both sources."""
    if not PLATFORM_RE.match(channel) or not PLATFORM_RE.match(platform):
        raise Unchecked("bad channel or platform")
    listed = versionhistory_versions(sources.versionhistory(platform, channel))
    dash = chromiumdash_releases(sources.chromiumdash(platform, channel), channel, platform)
    both = [v for v in listed if v in dash]
    if not both:
        raise Unchecked("the two sources share no version")
    pending = []
    for newest, other in ((listed[0], dash), (max(dash, key=version_key), set(listed))):
        if newest not in other and compare(newest, both[0]) > 0 and newest not in pending:
            pending.append(newest)
    out = [{"version": v, "milestone": version_key(v)[0], "released": iso(dash[v][0]),
            "commit": dash[v][1]} for v in both]
    return out, sorted(pending, key=version_key)


def status(sources, signed_at, keep=10):
    """The feed status: when the feed was signed and the newest upstream releases."""
    signed = iso(parse_iso(signed_at))
    rel, _ = releases(sources)
    return {"signedAt": signed, "upstream": [[r["version"], r["released"]] for r in rel[:keep]]}


def advisory(sources, version):
    """The blog post of an Extended Stable release: its address and CVE counts, or {}."""
    version_key(version)
    root = xml_root(sources.blog(), "blog")
    exact = re.compile(r"(?<![\d.])" + re.escape(version) + r"(?![\d.]*\d)")
    for entry in root.iter(ATOM + "entry"):
        title = entry.findtext(ATOM + "title") or ""
        if "Extended Stable" not in title:
            continue
        html = entry.findtext(ATOM + "content") or ""
        text = re.sub(r"\s+", " ", re.sub(r"<[^>]*>", " ", html))
        if not exact.search(text):
            continue
        url = ""
        for link in entry.findall(ATOM + "link"):
            if link.get("rel") == "alternate":
                parts = urllib.parse.urlsplit(link.get("href") or "")
                if parts.hostname == BLOG_HOST and \
                        re.match(r"^/[\w/.-]{1,200}$", parts.path, re.ASCII):
                    url = f"https://{BLOG_HOST}{parts.path}"
        cves = {}
        for s in SEVERITIES:
            n = len(re.findall(r"\b" + s + r"\s+CVE-\d{4}-\d{1,8}\b", text))
            if n:
                cves[s] = n
        return {"url": url, "cves": cves}
    return {}


def feed(sources, url):
    """Our appcast's highest N and the latest signedAt of its items' pegboard:status."""
    if not FEED_RE.match(url):
        raise Unchecked("not our feed's address")
    root = xml_root(sources.feed(url), "feed")
    max_n = 0
    for highest in root.iter(PEGBOARD_NS + "highest"):
        n = highest.get("n", "")
        if not re.match(r"^\d{1,9}$", n):
            raise Unchecked("feed: pegboard:highest is not a number")
        max_n = max(max_n, int(n))
    signed = None
    for st in root.iter(PEGBOARD_NS + "status"):
        try:
            value = json.loads(st.text or "")
        except ValueError:
            raise Unchecked("feed: pegboard:status is not JSON") from None
        t = parse_iso(value.get("signedAt") if isinstance(value, dict) else None)
        if t > now() + datetime.timedelta(days=1):
            raise Unchecked("feed: a status is signed in the future")
        if signed is None or t > signed:
            signed = t
    return {"maxN": max_n, "signedAt": iso(signed) if signed else None}


def main(argv):
    parser = argparse.ArgumentParser(prog="upstream.py")
    sub = parser.add_subparsers(dest="command", required=True)
    c = sub.add_parser("releases")
    c.add_argument("--channel", default="extended")
    c.add_argument("--platform", default="mac")
    c.add_argument("--fixtures")
    c = sub.add_parser("newer")
    c.add_argument("--than", required=True)
    c.add_argument("--fixtures")
    c = sub.add_parser("status")
    c.add_argument("--signed-at", required=True)
    c.add_argument("--keep", type=int, default=10)
    c.add_argument("--fixtures")
    c = sub.add_parser("advisory")
    c.add_argument("--version", required=True)
    c.add_argument("--fixtures")
    c = sub.add_parser("compare")
    c.add_argument("a")
    c.add_argument("b")
    c = sub.add_parser("feed")
    c.add_argument("--url", required=True)
    c.add_argument("--fixtures")
    a = parser.parse_args(argv)
    try:
        if a.command == "compare":
            out = compare(a.a, a.b)
        else:
            sources = Sources(a.fixtures)
            if a.command == "releases":
                rel, pending = releases(sources, a.channel, a.platform)
                out = {"releases": rel, "pending": pending}
            elif a.command == "newer":
                version_key(a.than)
                rel, pending = releases(sources)
                newer = [r for r in rel if compare(r["version"], a.than) > 0]
                out = {"releases": newer[::-1], "pending": pending}
            elif a.command == "status":
                if not 1 <= a.keep <= NEWEST:
                    raise Unchecked(f"--keep must be 1 to {NEWEST}")
                out = status(sources, a.signed_at, a.keep)
            elif a.command == "feed":
                out = feed(sources, a.url)
            else:
                out = advisory(sources, a.version)
    except Unchecked as e:
        print(f"upstream: {e}", file=sys.stderr)
        return 2
    except RecursionError:
        print("upstream: an answer is nested too deeply", file=sys.stderr)
        return 2
    print(json.dumps(out, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
