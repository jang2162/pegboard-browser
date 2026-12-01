#!/usr/bin/env python3
"""appcast.py: version numbers and (later) the appcast of a Pegboard release (phase 3c).

    appcast.py version --chromium 156.0.8078.109 --n 3
        {"display": "156.0.8078.109-pb.3", "bundle_version": "8078.109.3",
         "tag": "v156.0.8078.109-pb.3"}

N is the build number (1, 2, ...; every channel shares it and it only grows). The display
version is <Chromium>-pb.<N>, the tag v<display>, and CFBundleVersion (what Sparkle compares)
<BUILD>.<PATCH>.<N> of the Chromium version.
"""

import argparse
import json
import re
import sys

CHROMIUM_RE = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
N_RE = re.compile(r"[1-9][0-9]*")


class VersionError(ValueError):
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


def main(argv):
    parser = argparse.ArgumentParser(prog="appcast.py")
    sub = parser.add_subparsers(dest="command", required=True)
    v = sub.add_parser("version", help="the version numbers of build N")
    v.add_argument("--chromium", required=True)
    v.add_argument("--n", required=True)
    args = parser.parse_args(argv)
    try:
        if args.command == "version":
            print(json.dumps(versions(args.chromium, args.n)))
    except VersionError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
