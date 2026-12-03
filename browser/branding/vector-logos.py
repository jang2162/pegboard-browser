#!/usr/bin/env python3
"""Writes the Pegboard vector logos that replace Chromium's in the tree (phase 3d).

Usage: vector-logos.py <out-dir>

<out-dir> (make-icons.sh passes branding/webui) mirrors tree paths, like the PNG logos there;
apply.sh copies each file over the tree's file of the same path (scripts/copy-webui-logos.py,
which checks that the tree has the file, with the same canvas sizes or SVG viewBox).

The design is icon.swift's small one, flat: a rounded board, a 3 x 3 grid of holes, the top
right hole holding the peg.
  - monochrome .icon (drawn in the caller's colour): the board with the holes cut out; the peg is
    a round head inside a wider hole, so the board, a gap and the head read as a peg in a hole
  - the colour .icon and the SVGs: an orange board, dark holes, a white peg head on a short shaft
    out of its hole (down and left)
Everything is on a 24-unit grid scaled to each file's canvas. The output is the same every run.
"""

import math
import os
import sys

sys.dont_write_bytecode = True

# Tree path -> (kind, canvas sizes or SVG viewBox size). The sizes are the upstream file's
# CANVAS_DIMENSIONS (one per representation, in order) or the SVG's viewBox.
MONO_ICONS = {
    # vector_icons::kProductIcon (permission prompts, first-run dialogs)
    "components/vector_icons/chromium/product.icon": [24],
    # omnibox::kChromeProductIcon (chrome:// pages' location icon, "Set as default" menu item,
    # infobars) and the older one it replaces when rounded icons are off
    "components/omnibox/browser/vector_icons/chrome_product.icon": [24],
    "components/omnibox/browser/vector_icons/product_chrome_refresh_old.icon": [15],
    "components/omnibox/browser/vector_icons/product_old.icon": [32, 16],
    # kChromeProductIcon in chrome/app (toasts)
    "chrome/app/vector_icons/chrome_product.icon": [16],
    # message_center (notification headers)
    "ui/message_center/vector_icons/chrome_product.icon": [24],
    "ui/message_center/vector_icons/product_old.icon": [96],
}
COLOR_ICONS = {
    # vector_icons::kProductRefreshIcon (default browser bubble and infobars, PDF infobar)
    "components/vector_icons/chromium/product_refresh.icon": [24],
}
SVGS = {
    # The dark-mode logo of the WebUI toolbars (settings, history, downloads, extensions, ...):
    # white on the dark toolbar. Light mode uses chrome://theme/current-channel-logo (a PNG).
    "ui/webui/resources/images/chrome_logo_dark.svg": (24, "white"),
    # IDR_PRODUCT_LOGO_SVG (intro, profile picker, search engine choice, default browser pages)
    "chrome/app/theme/chromium/product_logo.svg": (256, "color"),
    # IDR_PRODUCT_LOGO_ANIMATION_SVG (the intro's logo): the same logo, not animated
    "chrome/app/theme/chromium/product_logo_animation.svg": (160, "color"),
}

ORANGE = (232, 120, 40)
ORANGE_TOP = (250, 160, 72)
ORANGE_BOTTOM = (222, 98, 30)
HOLE = (110, 42, 8)
HEAD = (255, 255, 255)
SHAFT = (236, 236, 240)

# The geometry on a 24-unit canvas (icon.swift's small design: board inset, 3 x 3 holes).
BOARD = (2.0, 2.0, 20.0, 20.0)
BOARD_R = 4.5
GRID = [6.8, 12.0, 17.2]
HOLE_R = 1.7
PEG = (17.2, 6.8)  # top right
# Monochrome: the peg's hole is wider and the head sits in it.
MONO_PEG_HOLE_R = 2.8
MONO_HEAD_R = 1.7
# Colour: the head out of its hole toward the viewer, down and left.
HEAD_OFFSET = 5.2 * 0.36
HEAD_R = 2.4
SHAFT_W = 2.2

HEADER = "// Pegboard logo, written by browser/branding/vector-logos.py (do not edit).\n"


def num(v):
    """A short decimal for an .icon or SVG number."""
    s = f"{v:.3f}".rstrip("0").rstrip(".")
    return "0" if s in ("-0", "") else s


def holes():
    return [(x, y) for y in GRID for x in GRID if (x, y) != PEG]


def head_centre():
    return (PEG[0] - HEAD_OFFSET, PEG[1] + HEAD_OFFSET)


def shaft_polygon():
    """The shaft from the peg's hole to its head, as four corners (a straight band)."""
    (x0, y0), (x1, y1) = PEG, head_centre()
    dx, dy = x1 - x0, y1 - y0
    length = math.hypot(dx, dy)
    nx, ny = -dy / length * SHAFT_W / 2, dx / length * SHAFT_W / 2
    return [(x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny), (x0 - nx, y0 - ny)]


def icon_rep(canvas, color):
    """One .icon representation for a canvas of the given size."""
    k = canvas / 24.0
    out = [f"CANVAS_DIMENSIONS, {canvas},"]
    x, y, w, h = BOARD
    if not color:
        # One even-odd path: board, holes (cut), the peg's wider hole (cut), its head (filled).
        out.append(f"ROUND_RECT, {num(x * k)}, {num(y * k)}, {num(w * k)}, {num(h * k)}, "
                   f"{num(BOARD_R * k)},")
        for cx, cy in holes():
            out.append(f"CIRCLE, {num(cx * k)}, {num(cy * k)}, {num(HOLE_R * k)},")
        out.append(f"CIRCLE, {num(PEG[0] * k)}, {num(PEG[1] * k)}, {num(MONO_PEG_HOLE_R * k)},")
        out.append(f"CIRCLE, {num(PEG[0] * k)}, {num(PEG[1] * k)}, {num(MONO_HEAD_R * k)},")
        return out
    out.append("PATH_COLOR_ARGB, 0xFF, 0x%02X, 0x%02X, 0x%02X," % ORANGE)
    out.append(f"ROUND_RECT, {num(x * k)}, {num(y * k)}, {num(w * k)}, {num(h * k)}, "
               f"{num(BOARD_R * k)},")
    out.append("NEW_PATH,")
    out.append("PATH_COLOR_ARGB, 0xFF, 0x%02X, 0x%02X, 0x%02X," % HOLE)
    for cx, cy in holes() + [PEG]:
        out.append(f"CIRCLE, {num(cx * k)}, {num(cy * k)}, {num(HOLE_R * k)},")
    out.append("NEW_PATH,")
    out.append("PATH_COLOR_ARGB, 0xFF, 0x%02X, 0x%02X, 0x%02X," % SHAFT)
    out.append("FILL_RULE_NONZERO,")
    pts = shaft_polygon()
    out.append(f"MOVE_TO, {num(pts[0][0] * k)}, {num(pts[0][1] * k)},")
    for px, py in pts[1:]:
        out.append(f"LINE_TO, {num(px * k)}, {num(py * k)},")
    out.append("CLOSE,")
    out.append("NEW_PATH,")
    out.append("PATH_COLOR_ARGB, 0xFF, 0x%02X, 0x%02X, 0x%02X," % HEAD)
    hx, hy = head_centre()
    out.append(f"CIRCLE, {num(hx * k)}, {num(hy * k)}, {num(HEAD_R * k)},")
    return out


def icon_file(canvases, color):
    reps = ["\n".join(icon_rep(c, color)) for c in canvases]
    return HEADER + "\n" + "\n\n".join(reps) + "\n"


def rgb(c):
    return "#%02x%02x%02x" % c


def svg_file(size, kind):
    k = size / 24.0
    x, y, w, h = BOARD
    rect = (f'x="{num(x * k)}" y="{num(y * k)}" width="{num(w * k)}" height="{num(h * k)}" '
            f'rx="{num(BOARD_R * k)}"')

    def circle_d(cx, cy, r):
        # A circle as a path (two arcs), so holes can be cut with even-odd.
        return (f"M{num((cx - r) * k)} {num(cy * k)}a{num(r * k)} {num(r * k)} 0 1 0 "
                f"{num(2 * r * k)} 0a{num(r * k)} {num(r * k)} 0 1 0 {num(-2 * r * k)} 0z")

    head = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" ' \
           f'width="{size}" height="{size}">'
    if kind == "white":
        bw, bh, br = w * k, h * k, BOARD_R * k
        bx, by = x * k, y * k
        board = (f"M{num(bx + br)} {num(by)}h{num(bw - 2 * br)}a{num(br)} {num(br)} 0 0 1 "
                 f"{num(br)} {num(br)}v{num(bh - 2 * br)}a{num(br)} {num(br)} 0 0 1 "
                 f"{num(-br)} {num(br)}h{num(-(bw - 2 * br))}a{num(br)} {num(br)} 0 0 1 "
                 f"{num(-br)} {num(-br)}v{num(-(bh - 2 * br))}a{num(br)} {num(br)} 0 0 1 "
                 f"{num(br)} {num(-br)}z")
        d = board + "".join(circle_d(cx, cy, HOLE_R) for cx, cy in holes())
        d += circle_d(PEG[0], PEG[1], MONO_PEG_HOLE_R) + circle_d(PEG[0], PEG[1], MONO_HEAD_R)
        return f'{head}<path fill="#fff" fill-rule="evenodd" d="{d}"/></svg>\n'
    hx, hy = head_centre()
    pts = " ".join(f"{num(px * k)},{num(py * k)}" for px, py in shaft_polygon())
    parts = [
        head,
        '<defs><linearGradient id="pb" x1="0" y1="0" x2="0" y2="1">'
        f'<stop offset="0" stop-color="{rgb(ORANGE_TOP)}"/>'
        f'<stop offset="1" stop-color="{rgb(ORANGE_BOTTOM)}"/></linearGradient></defs>',
        f'<rect {rect} fill="url(#pb)"/>',
    ]
    parts += [f'<circle cx="{num(cx * k)}" cy="{num(cy * k)}" r="{num(HOLE_R * k)}" '
              f'fill="{rgb(HOLE)}"/>' for cx, cy in holes() + [PEG]]
    parts.append(f'<polygon points="{pts}" fill="{rgb(SHAFT)}"/>')
    parts.append(f'<circle cx="{num(hx * k)}" cy="{num(hy * k)}" r="{num(HEAD_R * k)}" '
                 f'fill="{rgb(HEAD)}"/>')
    parts.append("</svg>\n")
    return "".join(parts)


def outputs():
    """Tree path -> file content, for every vector logo."""
    files = {}
    for path, canvases in MONO_ICONS.items():
        files[path] = icon_file(canvases, color=False)
    for path, canvases in COLOR_ICONS.items():
        files[path] = icon_file(canvases, color=True)
    for path, (size, kind) in SVGS.items():
        files[path] = svg_file(size, kind)
    return files


def main(argv):
    if len(argv) != 2:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    for path, text in outputs().items():
        out = os.path.join(argv[1], path)
        os.makedirs(os.path.dirname(out), exist_ok=True)
        with open(out, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
    print(f"vector-logos: wrote {len(outputs())} files")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
