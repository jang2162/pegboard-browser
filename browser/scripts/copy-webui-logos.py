#!/usr/bin/env python3
"""Copies the web UI logos (browser/branding/webui/) over the Chromium tree's files.

Usage: copy-webui-logos.py <chromium-src-dir> [<logos-dir>]

<logos-dir> (default browser/branding/webui, made by branding/make-icons.sh) mirrors tree paths:
each file in it replaces the tree's file of the same relative path. Every file is checked before
any is copied: the tree must have that path (an upstream move is noticed, not papered over) and
the tree's file must be of the same kind and size: a PNG of the same pixel size, an SVG with the
same viewBox, or a vector icon (.icon) with the same canvas sizes (CANVAS_DIMENSIONS, in order).
Nothing else in the tree changes. apply.sh runs this in the generated commit, after
rebrand-strings.py.
"""

import os
import re
import shutil
import struct
import sys

sys.dont_write_bytecode = True

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_LOGOS = os.path.join(HERE, "..", "branding", "webui")
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"


def png_size(path):
    """The (width, height) of the PNG at path, or None when it is not a PNG."""
    with open(path, "rb") as f:
        head = f.read(24)
    if len(head) < 24 or head[:8] != PNG_SIGNATURE or head[12:16] != b"IHDR":
        return None
    return struct.unpack(">II", head[16:24])


def svg_view_box(path):
    """The viewBox of the SVG at path (its numbers as a tuple), or None when it is not an SVG."""
    with open(path, "rb") as f:
        head = f.read(4096).decode("utf-8", "replace")
    m = re.search(r"<svg\b[^>]*>", head)
    if not m:
        return None
    vb = re.search(r'viewBox="([^"]*)"', m.group(0))
    if not vb:
        return None
    try:
        return tuple(float(v) for v in vb.group(1).replace(",", " ").split())
    except ValueError:
        return None


def icon_canvases(path):
    """The CANVAS_DIMENSIONS of the vector icon at path, in order (a file without one: [])."""
    sizes = []
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.partition("//")[0].strip()
            m = re.match(r"CANVAS_DIMENSIONS\s*,\s*(\d+)", line)
            if m:
                sizes.append(int(m.group(1)))
    return sizes


# Extension -> (the kind's name, a function giving a file's size or None when it is not one).
KINDS = {
    ".png": ("PNG", png_size),
    ".svg": ("SVG", svg_view_box),
    ".icon": ("vector icon", lambda path: icon_canvases(path) or None),
}


def logo_files(logos):
    """The tree-relative paths of the files under logos, sorted."""
    found = []
    for root, _, files in os.walk(logos):
        for name in files:
            found.append(os.path.relpath(os.path.join(root, name), logos))
    return sorted(found)


def check(src, logos):
    """The problems that stop the copy (an empty list when there are none)."""
    problems = []
    files = logo_files(logos)
    if not files:
        problems.append(f"no logos in {logos} (run browser/branding/make-icons.sh webui)")
    for rel in files:
        ours = os.path.join(logos, rel)
        theirs = os.path.join(src, rel)
        kind = KINDS.get(os.path.splitext(rel)[1])
        if kind is None or kind[1](ours) is None:
            problems.append(f"{rel}: not a PNG, SVG or vector icon")
        elif not os.path.isfile(theirs):
            problems.append(f"{rel}: not in the tree (moved upstream?)")
        elif kind[1](theirs) != kind[1](ours):
            problems.append(
                f"{rel}: the tree's {kind[0]} is {kind[1](theirs)}, ours is {kind[1](ours)}")
    return problems


def main(argv):
    if len(argv) not in (2, 3):
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    src = argv[1]
    logos = argv[2] if len(argv) == 3 else DEFAULT_LOGOS
    problems = check(src, logos)
    if problems:
        for p in problems:
            print(f"error: {p}", file=sys.stderr)
        return 1
    files = logo_files(logos)
    for rel in files:
        shutil.copyfile(os.path.join(logos, rel), os.path.join(src, rel))
    print(f"copy-webui-logos: replaced {len(files)} files")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
