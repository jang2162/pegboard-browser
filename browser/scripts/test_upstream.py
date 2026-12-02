#!/usr/bin/env python3
"""Tests upstream.py with fixtures (trimmed real responses of 2026-12-03) and changed copies.

Usage: python3 browser/scripts/test_upstream.py
"""

import importlib.util
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "upstream.py")
FIXTURES = os.path.join(HERE, "fixtures", "upstream")

spec = importlib.util.spec_from_file_location("upstream", SCRIPT)
upstream = importlib.util.module_from_spec(spec)
spec.loader.exec_module(upstream)


def run(*args):
    r = subprocess.run([sys.executable, "-I", SCRIPT, *args], capture_output=True, text=True)
    return r.returncode, r.stdout, r.stderr


class Fixtures:
    """A copy of the fixtures to change."""

    def __init__(self):
        self.dir = tempfile.mkdtemp()
        for name in os.listdir(FIXTURES):
            shutil.copy(os.path.join(FIXTURES, name), self.dir)

    def load(self, name):
        with open(os.path.join(self.dir, name)) as f:
            return json.load(f)

    def save(self, name, data):
        with open(os.path.join(self.dir, name), "w") as f:
            json.dump(data, f)

    def close(self):
        shutil.rmtree(self.dir)


class UpstreamTest(unittest.TestCase):
    def setUp(self):
        self.fx = Fixtures()

    def tearDown(self):
        self.fx.close()

    def releases(self, *extra):
        code, out, err = run("releases", "--channel", "extended", "--platform", "mac",
                             "--fixtures", self.fx.dir, *extra)
        return code, (json.loads(out) if code == 0 else None), err

    def test_releases_merges_both_sources(self):
        code, out, err = self.releases()
        self.assertEqual(code, 0, err)
        self.assertEqual(out["pending"], [])
        rel = out["releases"]
        self.assertEqual([r["version"] for r in rel],
                         ["156.0.8078.129", "156.0.8078.114", "156.0.8078.109",
                          "156.0.8078.100", "156.0.8078.96", "156.0.8078.88"])
        self.assertEqual(rel[0], {"version": "156.0.8078.129", "milestone": 156,
                                  "released": "2026-12-01T19:43:48Z",
                                  "commit": "1a2e4e6fe632976b81792a677a258fff32de7c05"})

    def test_sources_must_agree(self):
        # A new version in VersionHistory only: left out, pending.
        vh = self.fx.load("versionhistory.json")
        vh["versions"].insert(0, {"name": "x", "version": "156.0.8078.140"})
        self.fx.save("versionhistory.json", vh)
        code, out, err = self.releases()
        self.assertEqual(code, 0, err)
        self.assertEqual(out["pending"], ["156.0.8078.140"])
        self.assertEqual(out["releases"][0]["version"], "156.0.8078.129")
        # The same in chromiumdash only.
        self.fx.close()
        self.fx = Fixtures()
        cd = self.fx.load("chromiumdash.json")
        new = dict(cd[0], version="156.0.8078.141", time=cd[0]["time"] + 1000)
        self.fx.save("chromiumdash.json", [new] + cd)
        code, out, err = self.releases()
        self.assertEqual(code, 0, err)
        self.assertEqual(out["pending"], ["156.0.8078.141"])
        self.assertEqual(out["releases"][0]["version"], "156.0.8078.129")
        # Nothing in common: unchecked.
        vh = self.fx.load("versionhistory.json")
        vh["versions"] = [{"version": "1.2.3.4"}]
        self.fx.save("versionhistory.json", vh)
        code, out, err = self.releases()
        self.assertEqual(code, 2)
        self.assertIn("share no version", err)

    def test_rejects_malformed_versions(self):
        for bad in ["156.0.8078.129;rm", "156..1", "refs/tags/x", "156.0.8078.1291234",
                    "12345.0.0.1", "156.0.8078", "156.0.8078.129 ", "../156.0.8078.129", 156]:
            for name in ("versionhistory.json", "chromiumdash.json"):
                self.fx.close()
                self.fx = Fixtures()
                data = self.fx.load(name)
                if name == "versionhistory.json":
                    data["versions"][3]["version"] = bad
                else:
                    data[3]["version"] = bad
                self.fx.save(name, data)
                code, out, err = self.releases()
                self.assertEqual(code, 2, f"{name} {bad!r}: {out}")
                self.assertTrue(err.startswith("upstream: "), err)
                self.assertEqual(err.count("\n"), 1, err)

    def test_rejects_malformed_commits_and_times(self):
        cases = [("hashes", {"chromium": "1a2e4e6f"}), ("hashes", {"chromium": "Z" * 40}),
                 ("hashes", {"chromium": "1a2e4e6fe632976b81792a677a258fff32de7c05; x"}),
                 ("hashes", None), ("time", "1796154228516"), ("time", 1.5e12),
                 ("time", 10 ** 20), ("time", 0), ("time", 4102444800000), ("time", True),
                 ("milestone", 155), ("channel", "Stable"), ("platform", "Windows")]
        for key, value in cases:
            self.fx.close()
            self.fx = Fixtures()
            cd = self.fx.load("chromiumdash.json")
            cd[1][key] = value
            self.fx.save("chromiumdash.json", cd)
            code, out, err = self.releases()
            self.assertEqual(code, 2, f"{key}={value!r}: {out}")
        # The same version with two commits.
        self.fx.close()
        self.fx = Fixtures()
        cd = self.fx.load("chromiumdash.json")
        cd.append(dict(cd[0], hashes={"chromium": "0" * 40}))
        self.fx.save("chromiumdash.json", cd)
        self.assertEqual(self.releases()[0], 2)
        # Not JSON.
        with open(os.path.join(self.fx.dir, "versionhistory.json"), "w") as f:
            f.write("<html>")
        self.assertEqual(self.releases()[0], 2)

    def test_newer_than_is_ascending(self):
        code, out, err = run("newer", "--than", "156.0.8078.109", "--fixtures", self.fx.dir)
        self.assertEqual(code, 0, err)
        self.assertEqual([r["version"] for r in json.loads(out)["releases"]],
                         ["156.0.8078.114", "156.0.8078.129"])
        code, out, err = run("newer", "--than", "156.0.8078.129", "--fixtures", self.fx.dir)
        self.assertEqual(json.loads(out)["releases"], [])
        code, out, err = run("newer", "--than", "156.0.8078.129;x", "--fixtures", self.fx.dir)
        self.assertEqual(code, 2)

    def test_status_keeps_ten_newest_and_signed_at(self):
        cd = self.fx.load("chromiumdash.json")
        vh = self.fx.load("versionhistory.json")
        for i in range(1, 10):
            v = f"156.0.8078.{129 + i}"
            cd.insert(0, dict(cd[0], version=v, time=cd[0]["time"] + i * 1000))
            vh["versions"].insert(0, {"version": v})
        self.fx.save("chromiumdash.json", cd)
        self.fx.save("versionhistory.json", vh)
        code, out, err = run("status", "--signed-at", "2026-12-02T12:00:00+09:00",
                             "--fixtures", self.fx.dir)
        self.assertEqual(code, 0, err)
        st = json.loads(out)
        self.assertEqual(st["signedAt"], "2026-12-02T03:00:00Z")
        self.assertEqual(len(st["upstream"]), 10)
        self.assertEqual(st["upstream"][0][0], "156.0.8078.138")
        self.assertEqual(st["upstream"][-1][0], "156.0.8078.129")
        for bad in ["yesterday", "2026-12-02", "2026-12-02T03:00:00", "2026-13-02T03:00:00Z"]:
            code, out, err = run("status", "--signed-at", bad, "--fixtures", self.fx.dir)
            self.assertEqual(code, 2, bad)

    def test_compare_is_numeric(self):
        self.assertEqual(run("compare", "156.0.8078.99", "156.0.8078.109")[1].strip(), "-1")
        self.assertEqual(run("compare", "156.0.8078.109", "160.0.1.0")[1].strip(), "-1")
        self.assertEqual(run("compare", "160.0.1.0", "156.0.8078.109")[1].strip(), "1")
        self.assertEqual(run("compare", "156.0.8078.109", "156.0.8078.109")[1].strip(), "0")
        self.assertEqual(run("compare", "156.0.8078.109", "x")[0], 2)

    def test_advisory_counts_severities(self):
        code, out, err = run("advisory", "--version", "156.0.8078.129", "--fixtures",
                             self.fx.dir)
        self.assertEqual(code, 0, err)
        adv = json.loads(out)
        self.assertEqual(adv["url"], "https://chromereleases.googleblog.com/2026/12/"
                                     "extended-stable-update-for-desktop.html")
        self.assertEqual(adv["cves"], {"Critical": 1, "High": 2, "Medium": 1})

    def test_advisory_missing_post_is_empty(self):
        # Not in any post; in a Stable (not Extended) post; a longer version's prefix.
        for v in ["156.0.8078.114", "158.0.8127.107", "156.0.8078.12"]:
            code, out, err = run("advisory", "--version", v, "--fixtures", self.fx.dir)
            self.assertEqual((code, json.loads(out)), (0, {}), v)
        self.assertEqual(run("advisory", "--version", "1;x", "--fixtures", self.fx.dir)[0], 2)

    def test_advisory_url_only_from_the_blog(self):
        path = os.path.join(self.fx.dir, "blog.xml")
        with open(path) as f:
            text = f.read()
        with open(path, "w") as f:
            f.write(text.replace("http://chromereleases.googleblog.com/2026/12/extended",
                                 "https://evil.example/2026/12/extended", 1))
        code, out, err = run("advisory", "--version", "156.0.8078.129", "--fixtures",
                             self.fx.dir)
        self.assertEqual(json.loads(out)["url"], "")

    def test_feed_reads_highest_and_status(self):
        url = "https://some-owner.github.io/pegboard-browser/appcast.xml"
        code, out, err = run("feed", "--url", url, "--fixtures", self.fx.dir)
        self.assertEqual((code, json.loads(out)), (0, {"maxN": 4, "signedAt": None}), err)
        path = os.path.join(self.fx.dir, "appcast.xml")
        with open(path) as f:
            text = f.read()
        status = ('<pegboard:status>{"signedAt":"%s","upstream":[]}</pegboard:status>'
                  "<pegboard:n>")
        text = text.replace("<pegboard:n>", status % "2026-12-02T03:00:00Z", 1)
        text = text.replace("<pegboard:n>3<", status % "2026-12-04T03:00:00+09:00" + "3<", 1)
        with open(path, "w") as f:
            f.write(text)
        code, out, err = run("feed", "--url", url, "--fixtures", self.fx.dir)
        self.assertEqual(json.loads(out)["signedAt"], "2026-12-03T18:00:00Z", err)
        for bad in ["http://some-owner.github.io/p/appcast.xml", "https://evil.example/appcast.xml",
                    "https://some-owner.github.io/p/appcast.xml?x", "https://a.github.io/p/x.xml"]:
            self.assertEqual(run("feed", "--url", bad, "--fixtures", self.fx.dir)[0], 2, bad)
        with open(path, "w") as f:
            f.write(text.replace('"signedAt":"2026-12-02T03:00:00Z"', '"signedAt":"soon"'))
        self.assertEqual(run("feed", "--url", url, "--fixtures", self.fx.dir)[0], 2)

    def test_errors_name_no_received_text(self):
        vh = self.fx.load("versionhistory.json")
        vh["versions"][0]["version"] = "<script>evil</script>"
        self.fx.save("versionhistory.json", vh)
        code, out, err = self.releases()
        self.assertEqual(code, 2)
        self.assertNotIn("evil", err)
        self.assertNotIn("script", err)

    def test_xml_declarations_and_deep_nesting_are_refused(self):
        path = os.path.join(self.fx.dir, "blog.xml")
        with open(path, "w") as f:
            f.write('<?xml version="1.0"?><!DOCTYPE f [<!ENTITY a "aaaa">]><feed>&a;</feed>')
        code, out, err = run("advisory", "--version", "156.0.8078.129", "--fixtures", self.fx.dir)
        self.assertEqual(code, 2)
        self.assertIn("declarations", err)
        with open(os.path.join(self.fx.dir, "versionhistory.json"), "w") as f:
            f.write("[" * 200000 + "]" * 200000)
        code, out, err = self.releases()
        self.assertEqual(code, 2, err)

    def test_feed_status_from_the_future_is_refused(self):
        url = "https://some-owner.github.io/pegboard-browser/appcast.xml"
        path = os.path.join(self.fx.dir, "appcast.xml")
        with open(path) as f:
            text = f.read()
        with open(path, "w") as f:
            f.write(text.replace("<pegboard:n>", '<pegboard:status>{"signedAt":"2099-01-01T00:00:00Z"}'
                                                  "</pegboard:status><pegboard:n>", 1))
        code, out, err = run("feed", "--url", url, "--fixtures", self.fx.dir)
        self.assertEqual(code, 2)
        self.assertIn("future", err)

    def test_a_slow_answer_is_cut_off(self):
        class Trickle(io.BytesIO):
            def __enter__(self):
                return self

            def __exit__(self, *a):
                return False

            def read(self, n=-1):
                return b"a"

        clock = [0.0]

        def monotonic():
            clock[0] += 7  # each read seems to take 7 s
            return clock[0]

        saved = upstream.time.monotonic
        upstream.time.monotonic = monotonic
        try:
            with self.assertRaises(upstream.Unchecked) as e:
                upstream.fetch("https://x.example/", limit=1000, urlopen=lambda *a, **k: Trickle())
            self.assertIn("too long", str(e.exception))
        finally:
            upstream.time.monotonic = saved

    def test_only_https_and_size_limit(self):
        with self.assertRaises(upstream.Unchecked):
            upstream.fetch("http://chromiumdash.appspot.com/fetch_releases",
                           urlopen=lambda *a, **k: self.fail("fetched"))

        class Body(io.BytesIO):
            def __enter__(self):
                return self

            def __exit__(self, *a):
                return False

        ok = upstream.fetch("https://x.example/", limit=10, urlopen=lambda *a, **k: Body(b"a" * 10))
        self.assertEqual(ok, b"a" * 10)
        with self.assertRaises(upstream.Unchecked):
            upstream.fetch("https://x.example/", limit=10,
                           urlopen=lambda *a, **k: Body(b"a" * 11))
        # Redirects: the same host over HTTPS only.
        upstream.check_redirect("https://a.example/x", "https://a.example/y")
        for to in ["http://a.example/y", "https://b.example/y", "ftp://a.example/"]:
            with self.assertRaises(upstream.Unchecked):
                upstream.check_redirect("https://a.example/x", to)
        # The blog URL itself asks not to be redirected off HTTPS.
        self.assertTrue(upstream.BLOG.startswith("https://chromereleases.googleblog.com/"))


if __name__ == "__main__":
    unittest.main()
