#!/usr/bin/env python3
"""Tests appcast.py. Usage: python3 browser/scripts/test_appcast.py"""

import base64
import difflib
import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET

sys.dont_write_bytecode = True

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "appcast.py")
# Loading the module would write a __pycache__ beside it (with this machine's paths in it).
sys.dont_write_bytecode = True
_spec = importlib.util.spec_from_file_location("appcast", SCRIPT)
appcast = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(appcast)


def sparkle_compare(a, b):
    """Sparkle's default version comparison (SUStandardVersionComparator): the strings split
    into runs of digits, of other characters and of periods; runs compare in order, numbers
    as numbers. When one runs out, a following number makes the longer one newer and a
    following letter run makes it older (1.0 > 1.0b1 is the usual case). Returns -1, 0, 1."""

    def kind(c):
        if c.isdigit():
            return 0
        if c == ".":
            return 2
        return 1

    def parts(s):
        out = []
        for c in s:
            if out and kind(c) == kind(out[-1][0]) and kind(c) != 2:
                out[-1] += c
            else:
                out.append(c)
        return out

    pa, pb = parts(a), parts(b)
    for x, y in zip(pa, pb):
        kx, ky = kind(x[0]), kind(y[0])
        if kx == ky:
            if kx == 0:
                if int(x) != int(y):
                    return -1 if int(x) < int(y) else 1
            elif x != y:
                return -1 if x < y else 1
        else:
            # A number is newer than a letter run; a period is newer than a letter run.
            if kx != 1 and ky == 1:
                return 1
            if kx == 1 and ky != 1:
                return -1
            return 1 if kx == 0 else -1
    if len(pa) == len(pb):
        return 0
    longer, sign = (pa, 1) if len(pa) > len(pb) else (pb, -1)
    nxt = longer[min(len(pa), len(pb))]
    # "1.0" vs "1.0.1": the longer one is newer unless what follows is a letter run (1.0b).
    return sign if kind(nxt[0]) != 1 else -sign


class VersionTest(unittest.TestCase):
    def test_version_scheme(self):
        self.assertEqual(
            appcast.versions("156.0.8078.109", 3),
            {
                "display": "156.0.8078.109-pb.3",
                "bundle_version": "8078.109.3",
                "tag": "v156.0.8078.109-pb.3",
            },
        )
        self.assertEqual(appcast.versions("156.0.8078.109", "12")["bundle_version"], "8078.109.12")
        for bad_n in (0, "0", "3a", "-1", "03", "", " 3", "3.0"):
            with self.assertRaises(appcast.VersionError, msg=repr(bad_n)):
                appcast.versions("156.0.8078.109", bad_n)
        for bad in ("156.0.8078", "156.0.8078.109.1", "v156.0.8078.109", "156.0.8078.x",
                    "156.0.08078.109", "", "156.0.8078.109 "):
            with self.assertRaises(appcast.VersionError, msg=repr(bad)):
                appcast.versions(bad, 3)

    def test_bundle_version_grows_with_n_and_chromium(self):
        builds = [("156.0.8078.109", 3), ("156.0.8078.109", 4), ("156.0.8078.120", 5),
                  ("157.0.8150.20", 6), ("157.0.8150.20", 10)]
        vs = [appcast.versions(c, n)["bundle_version"] for c, n in builds]
        self.assertEqual(vs[:4], ["8078.109.3", "8078.109.4", "8078.120.5", "8150.20.6"])
        for older, newer in zip(vs, vs[1:]):
            self.assertEqual(sparkle_compare(older, newer), -1, (older, newer))
            self.assertEqual(sparkle_compare(newer, older), 1, (newer, older))
        self.assertEqual(sparkle_compare("8078.109.3", "8078.109.3"), 0)
        # The comparison itself: numbers by value, not by text.
        self.assertEqual(sparkle_compare("8078.109.9", "8078.109.10"), -1)

    def test_cli_prints_one_json_line(self):
        out = subprocess.run(
            [sys.executable, "-I", SCRIPT, "version", "--chromium", "156.0.8078.109", "--n", "3"],
            check=True, capture_output=True, text=True).stdout
        self.assertEqual(out.count("\n"), 1)
        self.assertEqual(json.loads(out)["tag"], "v156.0.8078.109-pb.3")
        bad = subprocess.run(
            [sys.executable, "-I", SCRIPT, "version", "--chromium", "156.0.8078.109", "--n", "0"],
            capture_output=True, text=True)
        self.assertNotEqual(bad.returncode, 0)
        self.assertEqual(bad.stdout, "")


SLUG = "Some-Owner/pegboard-browser"
FEED = "https://some-owner.github.io/pegboard-browser/appcast.xml"
REHEARSAL_FEED = "https://some-owner.github.io/pegboard-browser/rehearsal/appcast.xml"
SIG = base64.b64encode(bytes(range(64))).decode()
DATE = "Tue, 01 Dec 2026 00:00:00 +0000"


def add_args(path, n, chromium="156.0.8078.109", channel="canary", feed=FEED, app_feed=None,
             url=None, length="1234", sig=SIG, slug=SLUG, tag_prefix="v"):
    v = appcast.versions(chromium, n)
    if url is None:
        url = (f"https://github.com/{slug}/releases/download/{tag_prefix}{v['display']}/"
               f"Pegboard-{v['display']}.dmg")
    return ["add", "--appcast", path, "--n", str(n), "--chromium", chromium,
            "--bundle-version", v["bundle_version"], "--display", v["display"], "--url", url,
            "--length", str(length), "--ed-signature", sig, "--min-system", "13.0",
            "--channel", channel, "--app-feed-url", app_feed or feed, "--feed-url", feed,
            "--slug", slug, "--date", DATE]


def run_cli(*argv):
    """Runs appcast.py as a program: (exit code, stdout, stderr)."""
    p = subprocess.run([sys.executable, "-I", SCRIPT, *argv], capture_output=True, text=True)
    return p.returncode, p.stdout, p.stderr


def read(path, mode="rb"):
    with open(path, mode) as f:
        return f.read()


def fake_sign(path, warning=False):
    """What sign_update --disable-signing-warning does to a feed (Sparkle 2.10.1, measured): the
    file's bytes unchanged, then the signature block, whose length is those bytes'. With
    warning (no --disable-signing-warning) it writes the XML again first, as the real tool does:
    a standalone declaration, a warning comment, no line feeds between the parts."""
    data = read(path)
    if warning:
        decl, rest = data.split(b"?>", 1)
        data = (decl + b' standalone="yes"?><!-- sparkle-sign-warning:\nIMPORTANT: signed.\n-->' +
                rest.strip(b"\n"))
    block = b"<!-- sparkle-signatures:\nedSignature: " + SIG.encode() + b"\nlength: " + \
        str(len(data)).encode() + b"\n-->\n"
    with open(path, "wb") as f:
        f.write(data + block)


def status(signed_at, *upstream):
    """A status in its canonical text (as upstream.py status writes it)."""
    ups = list(upstream) or [["156.0.8078.129", "2026-12-01T19:43:48Z"],
                             ["156.0.8078.114", "2026-11-23T20:46:40Z"]]
    return json.dumps({"signedAt": signed_at, "upstream": ups}, separators=(",", ":"))


S1 = status("2026-12-02T03:00:00Z")
S2 = status("2026-12-03T03:00:00Z")


class AppcastTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.path = os.path.join(self.dir.name, "appcast.xml")

    def tearDown(self):
        self.dir.cleanup()

    def add(self, n, **kw):
        rc, out, err = run_cli(*add_args(self.path, n, **kw))
        self.assertEqual(rc, 0, err)
        return out

    def refused(self, argv, why):
        before = read(self.path) if os.path.exists(self.path) else None
        rc, out, err = run_cli(*argv)
        self.assertNotEqual(rc, 0, f"passed: {argv}")
        self.assertIn(why, err)
        after = read(self.path) if os.path.exists(self.path) else None
        self.assertEqual(before, after, "a refused add changed the file")

    def items(self):
        return {i["n"]: i for i in appcast.load(self.path)["items"]}

    def check(self, feed=FEED, *extra):
        return run_cli("check", "--appcast", self.path, "--feed-url", feed, "--slug", SLUG, *extra)

    def test_add_writes_a_canary_item(self):
        self.add(3)
        data = read(self.path)
        self.assertTrue(data.startswith(b'<?xml version="1.0" encoding="utf-8"?>\n'))
        self.assertTrue(data.endswith(b"</rss>\n") and not data.endswith(b"\n\n"))
        data.decode("utf-8")
        root = ET.parse(self.path).getroot()
        self.assertEqual(root.tag, "rss")
        channel = root.find("channel")
        self.assertEqual(channel.findtext("link"), FEED)
        (item,) = channel.findall("item")
        s = "{%s}" % appcast.SPARKLE_NS
        self.assertEqual(item.findtext("title"), "Pegboard 156.0.8078.109-pb.3")
        self.assertEqual(item.findtext("pubDate"), DATE)
        self.assertEqual(item.findtext("{%s}n" % appcast.PEGBOARD_NS), "3")
        self.assertEqual(item.findtext(s + "version"), "8078.109.3")
        self.assertEqual(item.findtext(s + "shortVersionString"), "156.0.8078.109-pb.3")
        self.assertEqual(item.findtext(s + "minimumSystemVersion"), "13.0")
        self.assertEqual(item.findtext(s + "channel"), "canary")
        desc = item.findtext("description")
        self.assertIn(f"https://github.com/{SLUG}/releases/tag/v156.0.8078.109-pb.3", desc)
        self.assertIn("Chromium 156.0.8078.109", desc)
        enc = item.find("enclosure")
        self.assertEqual(enc.attrib, {
            "url": f"https://github.com/{SLUG}/releases/download/v156.0.8078.109-pb.3/Pegboard-156.0.8078.109-pb.3.dmg",
            "length": "1234", "type": "application/octet-stream", s + "edSignature": SIG})
        rc, _, err = self.check()
        self.assertEqual(rc, 0, err)

    def test_add_writes_a_stable_item_without_channel(self):
        self.add(3, channel="stable")
        item = ET.parse(self.path).getroot().find("channel/item")
        self.assertIsNone(item.find("{%s}channel" % appcast.SPARKLE_NS))
        self.assertEqual(self.check()[0], 0)

    def test_add_refuses_a_lower_or_equal_version(self):
        self.add(3)
        # A later N with a lower Chromium is a lower version: refused, whatever the channel.
        for channel in ("canary", "stable"):
            self.refused(add_args(self.path, 4, chromium="156.0.8078.100", channel=channel),
                         "not above")
            self.refused(add_args(self.path, 4, chromium="155.0.8000.200", channel=channel),
                         "not above")
        # A stable item does not go below a canary one either (canary 3, then stable 2).
        self.refused(add_args(self.path, 2, channel="stable"), "not above")
        # A version that does not belong to N (CFBundleVersion of build 2 for N=4).
        argv = add_args(self.path, 4)
        argv[argv.index("--bundle-version") + 1] = "8078.109.2"
        self.refused(argv, "--bundle-version")
        self.add(4, chromium="156.0.8078.120", channel="stable")
        self.assertEqual(sorted(self.items()), [3, 4])

    def test_add_refuses_a_repeated_n(self):
        self.add(3)
        self.refused(add_args(self.path, 3), "N=3")
        self.refused(add_args(self.path, 3, chromium="157.0.8150.20"), "N=3")
        # N only grows: a lower N with a newer Chromium is refused too.
        self.refused(add_args(self.path, 2, chromium="157.0.8150.20"), "N=2")
        # Removing an item does not free its N or its version.
        self.add(4)
        rc, _, err = run_cli("remove", "--appcast", self.path, "--n", "4")
        self.assertEqual(rc, 0, err)
        self.refused(add_args(self.path, 4), "N=4")
        self.add(5)

    def test_add_refuses_non_https_or_foreign_urls(self):
        v = appcast.versions("156.0.8078.109", 3)
        good = f"https://github.com/{SLUG}/releases/download/{v['tag']}/Pegboard-{v['display']}.dmg"
        for url in (good.replace("https://", "http://"),
                    good.replace("https://github.com/", "https://example.com/"),
                    good.replace("Some-Owner", "Other-Owner"),
                    good.replace("pegboard-browser", "other-repo"),
                    good.replace("https://github.com/", "https://github.com.example.com/"),
                    good.replace("https://github.com/", "https://user@github.com/"),
                    good.replace("https://github.com/", "https://github.com:8443/"),
                    good.replace("/releases/download/", "/raw/main/"),
                    good.replace(v["tag"], "v156.0.8078.109-pb.2"),
                    good.replace(".dmg", ".zip"),
                    good + "?x=1", good + "#x", good.replace("Pegboard-", "../Pegboard-"),
                    "file:///tmp/Pegboard.dmg", ""):
            self.refused(add_args(self.path, 3, url=url), "--url")
        # The feed is HTTPS on the repository's Pages, and the slug a GitHub name.
        self.refused(add_args(self.path, 3, feed=FEED.replace("https", "http")), "--feed-url")
        self.refused(add_args(self.path, 3, feed="https://example.com/appcast.xml"), "--feed-url")
        self.refused(add_args(self.path, 3, slug="a/b/c"), "--slug")
        self.add(3)

    def test_add_refuses_a_rehearsal_build(self):
        # An app built for the rehearsal feed never goes into the real appcast...
        self.refused(add_args(self.path, 3, app_feed=REHEARSAL_FEED), "rehearsal")
        self.refused(add_args(self.path, 3, app_feed="https://example.com/appcast.xml"), "--app-feed-url")
        # ...and the rehearsal feed takes only rehearsal builds, from rehearsal- releases.
        self.refused(add_args(self.path, 3, feed=REHEARSAL_FEED, app_feed=FEED), "--app-feed-url")
        self.refused(add_args(self.path, 3, feed=REHEARSAL_FEED), "--url")
        self.add(3, feed=REHEARSAL_FEED, tag_prefix="rehearsal-v")
        self.assertEqual(self.check(REHEARSAL_FEED)[0], 0)
        # A rehearsal appcast is not the real one.
        self.assertNotEqual(self.check(FEED)[0], 0)

    def test_add_refuses_missing_signature_or_length(self):
        for length in ("", "0", "-1", "12a", "1.5"):
            self.refused(add_args(self.path, 3, length=length), "--length")
        for sig in ("", "abc", base64.b64encode(bytes(63)).decode(), SIG + "x", SIG[:-2] + "!="):
            self.refused(add_args(self.path, 3, sig=sig), "--ed-signature")
        argv = add_args(self.path, 3)
        argv[argv.index("--min-system") + 1] = "13"
        self.refused(argv, "--min-system")
        argv = add_args(self.path, 3, channel="beta")
        rc, _, _ = run_cli(*argv)
        self.assertNotEqual(rc, 0)
        self.assertFalse(os.path.exists(self.path))

    def test_add_to_a_signed_feed_drops_the_old_signature(self):
        self.add(3)
        fake_sign(self.path)
        self.assertEqual(self.check(FEED, "--signed")[0], 0)
        self.add(4)
        data = read(self.path)
        self.assertNotIn(b"sparkle-signatures", data)
        self.assertNotIn(b"sparkle-sign-warning", data)
        self.assertEqual(sorted(self.items()), [3, 4])
        # Unsigned now: a check that wants a signed feed fails until it is signed again.
        rc, _, err = self.check(FEED, "--signed")
        self.assertNotEqual(rc, 0)
        self.assertIn("not signed", err)
        fake_sign(self.path)
        self.assertEqual(self.check(FEED, "--signed")[0], 0)

    def test_promote_only_drops_the_channel(self):
        self.add(3)
        self.add(4)
        before = read(self.path)
        fake_sign(self.path)
        rc, _, err = run_cli("promote", "--appcast", self.path, "--n", "3")
        self.assertEqual(rc, 0, err)
        after = read(self.path)
        diff = [l for l in difflib.ndiff(before.decode().splitlines(), after.decode().splitlines())
                if l[:1] in "+-"]
        self.assertEqual(diff, ["-       <sparkle:channel>canary</sparkle:channel>"])
        self.assertEqual(self.items()[3]["channel"], None)
        self.assertEqual(self.items()[4]["channel"], "canary")

    def set_status(self, text):
        return run_cli("status", "--appcast", self.path, "--status", text)

    def test_status_is_written_into_every_item(self):
        self.add(3, channel="stable")
        self.add(4)
        rc, _, err = self.set_status(S1)
        self.assertEqual(rc, 0, err)
        self.assertEqual({n: i["status"] for n, i in self.items().items()}, {3: S1, 4: S1})
        root = ET.parse(self.path).getroot()
        texts = [i.findtext("{%s}status" % appcast.PEGBOARD_NS) for i in root.iter("item")]
        self.assertEqual(texts, [S1, S1])
        self.assertEqual(self.check()[0], 0)
        # Not in an empty feed.
        os.remove(self.path)
        self.add(3)
        os.remove(self.path)
        self.refused(["status", "--appcast", self.path, "--status", S1], "no items")

    def test_status_refuses_an_older_or_equal_signed_at(self):
        self.add(3)
        self.assertEqual(self.set_status(S2)[0], 0)
        for older in (S2, S1, status("2026-12-03T02:59:59Z")):
            self.refused(["status", "--appcast", self.path, "--status", older], "not later")
        self.refused(["status", "--appcast", self.path, "--status", status("2099-01-01T00:00:00Z")],
                     "future")
        for bad, why in ((S2.replace(":", ": ", 1), "canonical"),
                         ('{"signedAt":"2026-12-04T00:00:00Z"}', "keys"),
                         (status("2026-12-04T00:00:00+09:00"), "UTC"),
                         (status("2026-12-04T00:00:00Z", ["156.0.8078.129;x", "2026-12-01T19:43:48Z"]),
                          "upstream release"),
                         (status("2026-12-04T00:00:00Z", ["156.0.8078.129"]), "upstream release"),
                         ("[" * 100000, "JSON"),
                         ("<b>", "JSON")):
            self.refused(["status", "--appcast", self.path, "--status", bad], why)

    def test_status_shape_is_strict(self):
        self.add(3)
        for bad, why in (
                (status("2026-12-04T00:00:00Z", ["156.0.8078.114", "2026-11-23T20:46:40Z"],
                        ["156.0.8078.129", "2026-12-01T19:43:48Z"]), "newest first"),
                (status("2026-12-04T00:00:00Z", ["156.0.8078.129", "2026-12-01T19:43:48Z"],
                        ["156.0.8078.129", "2026-12-01T19:43:48Z"]), "newest first"),
                (status("2026-12-04T00:00:00Z", ["156.0.8078.129", "2026-12-05T00:00:00Z"]),
                 "later than signedAt"),
                (status("2026-12-04T00:00:00Z", ["156.0.8078.0129", "2026-12-01T19:43:48Z"]),
                 "upstream release")):
            self.refused(["status", "--appcast", self.path, "--status", bad], why)

    def test_status_refuses_a_lower_newest_upstream_release(self):
        self.add(3)
        self.assertEqual(self.set_status(S1)[0], 0)
        lower = status("2026-12-02T12:00:00Z", ["156.0.8078.114", "2026-11-23T20:46:40Z"])
        self.refused(["status", "--appcast", self.path, "--status", lower], "below the feed's")

    def test_only_status_differs(self):
        self.add(3)
        self.add(4)
        before = os.path.join(self.dir.name, "before.xml")
        with open(before, "wb") as f:
            f.write(read(self.path))
        self.assertEqual(self.set_status(S1)[0], 0)
        rc, _, err = run_cli("only-status-differs", "--before", before, "--after", self.path)
        self.assertEqual(rc, 0, err)
        self.assertEqual(run_cli("promote", "--appcast", self.path, "--n", "3")[0], 0)
        rc, _, err = run_cli("only-status-differs", "--before", before, "--after", self.path)
        self.assertEqual(rc, 1, err)

    def test_check_requires_the_same_valid_status_everywhere(self):
        self.add(3)
        self.add(4)
        self.assertEqual(self.set_status(S1)[0], 0)
        good = read(self.path).decode()
        cases = [good.replace(f"      <pegboard:status>{S1}</pegboard:status>\n", "", 1),
                 good.replace("2026-12-02T03:00:00Z", "2026-12-02T03:00:01Z", 1),
                 good.replace("156.0.8078.129", "156.0.8078.129x", 1),
                 good.replace('"signedAt"', '"signedat"', 1)]
        for bad in cases:
            self.assertNotEqual(bad, good)
            with open(self.path, "w") as f:
                f.write(bad)
            self.assertEqual(self.check()[0], 1, bad)
        # A feed from before 3d (no status anywhere) still checks.
        os.remove(self.path)
        self.add(3)
        self.assertEqual(self.check()[0], 0)

    def test_add_copies_the_status(self):
        self.add(3)
        self.assertEqual(self.set_status(S1)[0], 0)
        self.add(4)
        self.assertEqual(self.items()[4]["status"], S1)
        self.assertEqual(self.check()[0], 0)

    def test_promote_changes_only_the_channel_and_the_status(self):
        self.add(3)
        self.add(4)
        self.assertEqual(self.set_status(S1)[0], 0)
        before = read(self.path)
        self.assertEqual(run_cli("promote", "--appcast", self.path, "--n", "3")[0], 0)
        self.assertEqual(self.set_status(S2)[0], 0)
        after = read(self.path)
        diff = [l for l in difflib.ndiff(before.decode().splitlines(), after.decode().splitlines())
                if l[:1] in "+-"]
        q1, q2 = S1, S2
        self.assertEqual(sorted(diff), sorted(
            ["-       <sparkle:channel>canary</sparkle:channel>"]
            + [f"-       <pegboard:status>{q1}</pegboard:status>"] * 2
            + [f"+       <pegboard:status>{q2}</pegboard:status>"] * 2))

    def test_status_survives_signing_byte_for_byte(self):
        self.add(3)
        self.assertEqual(self.set_status(S1)[0], 0)
        written = read(self.path)
        fake_sign(self.path)
        rc, _, err = self.check(FEED, "--signed")
        self.assertEqual(rc, 0, err)
        self.assertTrue(read(self.path).startswith(written))
        # The status as Sparkle reads it: the element's text.
        root = ET.fromstring(written)
        self.assertEqual(json.loads(next(root.iter("{%s}status" % appcast.PEGBOARD_NS)).text)["signedAt"],
                         "2026-12-02T03:00:00Z")

    def test_promote_needs_a_canary_item(self):
        self.add(3, channel="stable")
        self.add(4)
        for n, why in (("3", "not a canary"), ("5", "no item")):
            rc, _, err = run_cli("promote", "--appcast", self.path, "--n", n)
            self.assertNotEqual(rc, 0)
            self.assertIn(why, err)
        # An older canary does not become stable under a newer stable item.
        os.remove(self.path)
        self.add(3)
        self.add(4, channel="stable")
        rc, _, err = run_cli("promote", "--appcast", self.path, "--n", "3")
        self.assertNotEqual(rc, 0)
        self.assertIn("newer stable", err)

    def test_remove_drops_the_item(self):
        self.add(3)
        self.add(4)
        rc, _, err = run_cli("remove", "--appcast", self.path, "--n", "4")
        self.assertEqual(rc, 0, err)
        self.assertEqual(sorted(self.items()), [3])
        self.assertEqual(self.check()[0], 0)
        rc, _, err = run_cli("remove", "--appcast", self.path, "--n", "4")
        self.assertNotEqual(rc, 0)
        # max-n still says 4: the next build is 5.
        self.assertEqual(run_cli("max-n", "--appcast", self.path)[1], "4\n")

    def test_keeps_the_newest_twenty(self):
        self.add(1, channel="stable")
        for n in range(2, 26):
            self.add(n)
        items = self.items()
        # The 20 newest, and the newest stable item even when it is older than those.
        self.assertEqual(sorted(items), [1] + list(range(6, 26)))
        self.assertEqual(self.check()[0], 0)
        rc, _, err = run_cli(*add_args(self.path, 26), "--keep", "3")
        self.assertEqual(rc, 0, err)
        self.assertEqual(sorted(self.items()), [1, 24, 25, 26])
        self.add(27, channel="stable")
        rc, _, err = run_cli(*add_args(self.path, 28), "--keep", "2")
        self.assertEqual(sorted(self.items()), [27, 28])

    def test_check_finds_a_hand_edited_bad_item(self):
        self.add(3)
        self.add(4)
        good = read(self.path, "r")
        bad_edits = [
            ("https://github.com/Some-Owner/pegboard-browser/releases/download/v156.0.8078.109-pb.4",
             "http://github.com/Some-Owner/pegboard-browser/releases/download/v156.0.8078.109-pb.4"),
            ('url="https://github.com/Some-Owner/', 'url="https://github.com/Other-Owner/'),
            ("releases/tag/v156.0.8078.109-pb.4", "releases/tag/v156.0.8078.109-pb.3"),
            ("Release notes", "<script>x</script>Release notes"),
            ("<sparkle:version>8078.109.4<", "<sparkle:version>8078.109.2<"),
            ("<sparkle:version>8078.109.4<", "<sparkle:version>8078.109.3<"),
            ("<pegboard:n>4<", "<pegboard:n>3<"),
            (f'sparkle:edSignature="{SIG}"', 'sparkle:edSignature=""'),
            ('length="1234"', 'length="0"'),
            ("<sparkle:channel>canary<", "<sparkle:channel>beta<"),
            ("<sparkle:channel>canary</sparkle:channel>",
             "<sparkle:channel>canary</sparkle:channel><sparkle:criticalUpdate/>"),
            ("<sparkle:channel>canary</sparkle:channel>",
             "<sparkle:channel>canary</sparkle:channel><sparkle:releaseNotesLink>http://example.com/</sparkle:releaseNotesLink>"),
            ('type="application/octet-stream"', 'type="application/octet-stream" sparkle:installationType="package"'),
            ("<link>" + FEED, "<link>" + REHEARSAL_FEED),
            ('<pegboard:highest n="4"', '<pegboard:highest n="3"'),
            ("<?xml version=\"1.0\" encoding=\"utf-8\"?>",
             "<?xml version=\"1.0\" encoding=\"utf-8\"?><!DOCTYPE rss [<!ENTITY x \"y\">]>"),
        ]
        for old, new in bad_edits:
            self.assertIn(old, good, old)
            with open(self.path, "w") as f:
                f.write(good.replace(old, new, 1))
            rc, _, err = self.check()
            self.assertEqual(rc, 1, f"{new!r} passed the check")
            self.assertTrue(err.strip(), new)
        with open(self.path, "w") as f:
            f.write(good)
        self.assertEqual(self.check()[0], 0)
        # --expect: the same items as another file.
        other = os.path.join(self.dir.name, "other.xml")
        with open(other, "w") as f:
            f.write(good)
        fake_sign(self.path)
        self.assertEqual(self.check(FEED, "--signed", "--expect", other)[0], 0)
        with open(other, "w") as f:
            f.write(good.replace('length="1234"', 'length="1235"', 1))
        self.assertEqual(self.check(FEED, "--signed", "--expect", other)[0], 1)
        # A signature block that is not at the end, or does not cover the file up to it.
        data = read(self.path)
        with open(self.path, "wb") as f:
            f.write(data.replace(b"length: ", b"length: 1"))
        rc, _, err = self.check(FEED, "--signed")
        self.assertEqual(rc, 1)

    def test_check_wants_exactly_the_written_bytes(self):
        self.add(3)
        good = read(self.path)
        # Signed as sign_update does with --disable-signing-warning: passes, also --expect.
        expect = os.path.join(self.dir.name, "expect.xml")
        with open(expect, "wb") as f:
            f.write(good)
        fake_sign(self.path)
        self.assertEqual(self.check(FEED, "--signed", "--expect", expect)[0], 0)
        # Signed without the flag: the XML written again, so not the bytes appcast.py wrote.
        with open(self.path, "wb") as f:
            f.write(good)
        fake_sign(self.path, warning=True)
        rc, _, err = self.check(FEED, "--signed")
        self.assertEqual(rc, 1)
        self.assertIn("not exactly", err)
        # The same model in other bytes (a comment, other whitespace), signed or not.
        for old, new in ((b"  <channel>", b"  <!-- x --><channel>"),
                         (b"    <item>", b"\t<item>"),
                         (b"</rss>\n", b"</rss>\n\n")):
            self.assertIn(old, good)
            other = good.replace(old, new, 1)
            with open(self.path, "wb") as f:
                f.write(other)
            self.assertEqual(self.check()[0], 1, new)
            fake_sign(self.path)
            self.assertEqual(self.check(FEED, "--signed")[0], 1, new)
            # --expect compares bytes: a file of the same model in other bytes is not it.
            with open(self.path, "wb") as f:
                f.write(good)
            fake_sign(self.path)
            with open(expect, "wb") as f:
                f.write(other)
            self.assertEqual(self.check(FEED, "--signed", "--expect", expect)[0], 1, new)

    def test_check_looks_at_a_signature_block_without_signed(self):
        self.add(3)
        fake_sign(self.path)
        self.assertEqual(self.check()[0], 0)
        data = read(self.path)
        bad = [data.replace(b"length: ", b"length: 1"),        # does not cover the file
               data + data[data.index(b"<!-- sparkle-signatures"):],   # two blocks
               data.replace(b"-->\n", b"--> x\n")]          # not a block at the end
        for b in bad:
            with open(self.path, "wb") as f:
                f.write(b)
            rc, _, err = self.check()
            self.assertEqual(rc, 1, b[-200:])

    def test_max_n(self):
        self.assertEqual(run_cli("max-n", "--appcast", self.path)[1], "0\n")
        self.add(3)
        self.add(7)
        self.assertEqual(run_cli("max-n", "--appcast", self.path)[1], "7\n")
        with open(self.path, "w") as f:
            f.write("not xml")
        rc, out, _ = run_cli("max-n", "--appcast", self.path)
        self.assertNotEqual(rc, 0)
        self.assertEqual(out, "")

    def test_item_prints_one_item(self):
        self.add(3)
        rc, out, err = run_cli("item", "--appcast", self.path, "--n", "3")
        self.assertEqual(rc, 0, err)
        item = json.loads(out)
        self.assertEqual((item["n"], item["display"], item["channel"], item["length"]),
                         (3, "156.0.8078.109-pb.3", "canary", 1234))
        self.assertEqual(item["signature"], SIG)
        rc, out, _ = run_cli("item", "--appcast", self.path, "--n", "4")
        self.assertEqual((rc, out), (3, ""))


if __name__ == "__main__":
    unittest.main()
