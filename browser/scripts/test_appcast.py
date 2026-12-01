#!/usr/bin/env python3
"""Tests appcast.py. Usage: python3 browser/scripts/test_appcast.py"""

import importlib.util
import json
import os
import subprocess
import sys
import unittest

sys.dont_write_bytecode = True

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "appcast.py")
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


if __name__ == "__main__":
    unittest.main()
