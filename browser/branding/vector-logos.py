#!/usr/bin/env python3
"""Writes the Pegboard vector logos that replace Chromium's in the tree (phase 3d).

Usage: vector-logos.py <out-dir>
       vector-logos.py --flat <out-dir>

<out-dir> (make-icons.sh passes branding/webui) mirrors tree paths, like the PNG logos there;
apply.sh copies each file over the tree's file of the same path (scripts/copy-webui-logos.py,
which checks that the tree has the file, with the same canvas sizes or SVG viewBox).

Every shape comes from the logo's own SVGs in source/ (never drawn again here):
  - monochrome .icon (drawn in the caller's colour): the small mark, mark-small-current.svg
  - the colour .icon: favicon.svg. The format has no gradient, so its plate is the logo's
    primary colour, flat
  - the SVGs: app-icon.svg as it is, and the small mark in the logo's colour for dark pages
The output is the same every run.

--flat writes the sources for icon.swift, which draws the PNGs: the same pictures without mask
and paint-order, which AppKit's SVG renderer does not draw properly.
"""

import copy
import math
import os
import re
import sys
import xml.etree.ElementTree as ET

sys.dont_write_bytecode = True

SOURCE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "source")
SVG_NS = "http://www.w3.org/2000/svg"
ET.register_namespace("", SVG_NS)

# Tree path -> canvas sizes, the upstream file's CANVAS_DIMENSIONS (one per representation, in
# order). All are shown at 24 px or less: the small mark.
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
    # vector_icons::kProductRefreshIcon (infobars, notifications, the default browser bubble)
    "components/vector_icons/chromium/product_refresh.icon": [24],
}
# Tree path -> (viewBox size, "color": app-icon.svg, or "dark": the small mark for dark pages).
SVGS = {
    # The dark-mode logo of the WebUI toolbars (settings, history, downloads, extensions, ...),
    # 24 px. Light mode uses chrome://theme/current-channel-logo (a PNG).
    "ui/webui/resources/images/chrome_logo_dark.svg": (24, "dark"),
    # IDR_PRODUCT_LOGO_SVG (intro, profile picker, search engine choice, default browser pages)
    "chrome/app/theme/chromium/product_logo.svg": (256, "color"),
    # IDR_PRODUCT_LOGO_ANIMATION_SVG (the intro's logo): the same logo, not animated
    "chrome/app/theme/chromium/product_logo_animation.svg": (160, "color"),
}

PRIMARY = "#3E63DD"
# The mark on a dark page (logo-dark.svg's), and on a light one in one colour (logo-light.svg's
# name, mark-black.svg).
ON_DARK = "#6B8BFF"
BLACK = "#141414"

HEADER = "// Pegboard logo, written by browser/branding/vector-logos.py (do not edit).\n"


def num(v):
    """A short decimal for an .icon or SVG number."""
    s = f"{v:.3f}".rstrip("0").rstrip(".")
    return "0" if s in ("-0", "") else s


def tag(el):
    return el.tag.rpartition("}")[2]


def source(name):
    return ET.parse(os.path.join(SOURCE, name)).getroot()


def polygon(d):
    """The corners of a path made of M, l and z only (the cursor)."""
    if not re.fullmatch(r"M[^A-Za-z]+l[^A-Za-z]+z", d):
        raise ValueError(f"not a simple polygon: {d}")
    v = [float(n) for n in re.findall(r"-?(?:\d+\.?\d*|\.\d+)", d)]
    points = [(v[0], v[1])]
    for dx, dy in zip(v[2::2], v[3::2]):
        points.append((points[-1][0] + dx, points[-1][1] + dy))
    return points


def distance(p, a, b):
    """From the point p to the segment a-b."""
    (px, py), (ax, ay), (bx, by) = p, a, b
    dx, dy = bx - ax, by - ay
    t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)))
    return math.hypot(px - ax - t * dx, py - ay - t * dy)


def unmasked(mask, fill):
    """What a rect of the given fill shows through the mark's mask: its white shapes. The mask
    also has a black line around the cursor, which would cut the holes it touches; it touches
    none, so there is nothing to cut. Checked here: a mark where it does must not pass."""
    group = ET.Element(f"{{{SVG_NS}}}g", {"fill": fill})
    circles, cursors = [], []
    for el in mask.iter():
        if tag(el) == "circle":
            circles.append(el)
        elif tag(el) == "path":
            cursors.append(el)
        elif tag(el) not in ("mask", "g"):
            raise ValueError(f"unexpected <{tag(el)}> in a mask")
    for cursor in cursors:
        points = polygon(cursor.get("d"))
        for c in circles:
            centre = (float(c.get("cx")), float(c.get("cy")))
            gap = min(distance(centre, a, b) for a, b in zip(points, points[1:] + points[:1]))
            if gap <= float(c.get("r")) + float(cursor.get("stroke-width")) / 2:
                raise ValueError("the cursor's outline cuts a hole: it needs a real path")
    for c in circles:
        group.append(ET.Element(c.tag, {k: c.get(k) for k in ("cx", "cy", "r")}))
    for cursor in cursors:
        group.append(ET.Element(cursor.tag, {"d": cursor.get("d")}))
    return group


def flat(root):
    """The same picture without mask and paint-order."""
    root = copy.deepcopy(root)
    masks = {m.get("id"): m for m in root.iter() if tag(m) == "mask"}
    for parent in list(root.iter()):
        for i, el in reversed(list(enumerate(parent))):
            if el.get("mask"):
                parent[i] = unmasked(masks[el.get("mask")[len("url(#"):-1]], el.get("fill"))
            elif el.get("paint-order") == "stroke" and tag(parent) != "mask":
                # The stroke first, then the fill over it.
                line, inside = copy.deepcopy(el), copy.deepcopy(el)
                line.set("fill", "none")
                for shape in (line, inside):
                    del shape.attrib["paint-order"]
                for name in ("stroke", "stroke-width", "stroke-linejoin"):
                    del inside.attrib[name]
                parent[i:i + 1] = [line, inside]
    for parent in list(root.iter()):
        for el in [e for e in parent if tag(e) == "mask"]:
            parent.remove(el)
    return root


def shapes(el, k=1.0, dx=0.0, dy=0.0, fill=None):
    """The drawn shapes under el, transforms applied: (kind, numbers, attributes, scale)."""
    m = re.fullmatch(r"(?:translate\(([\d.]+) ([\d.]+)\) )?(?:scale\(([\d.]+)\))?",
                     el.get("transform", ""))
    if not m:
        raise ValueError(f"unexpected transform: {el.get('transform')}")
    dx, dy = dx + k * float(m[1] or 0), dy + k * float(m[2] or 0)
    k *= float(m[3] or 1)
    fill = el.get("fill", fill)
    attrs = {"fill": fill, **{n: el.get(n) for n in ("stroke", "stroke-opacity", "stroke-width")}}
    get = lambda name: float(el.get(name, 0))
    if tag(el) == "circle":
        yield "circle", (dx + k * get("cx"), dy + k * get("cy"), k * get("r")), attrs, k
    elif tag(el) == "rect":
        yield ("rect", (dx + k * get("x"), dy + k * get("y"), k * get("width"),
                        k * get("height"), k * get("rx")), attrs, k)
    elif tag(el) == "path":
        yield "polygon", [(dx + k * x, dy + k * y) for x, y in polygon(el.get("d"))], attrs, k
    elif tag(el) in ("svg", "g"):
        for child in el:
            yield from shapes(child, k, dx, dy, fill)
    elif tag(el) != "defs":
        raise ValueError(f"unexpected <{tag(el)}>")


def icon_shape(kind, n):
    """The .icon commands of one shape."""
    if kind == "circle":
        return ["CIRCLE, " + ", ".join(map(num, n)) + ","]
    if kind == "rect":
        return ["ROUND_RECT, " + ", ".join(map(num, n)) + ","]
    moves = ["MOVE_TO"] + ["LINE_TO"] * (len(n) - 1)
    return [f"{move}, {num(x)}, {num(y)}," for move, (x, y) in zip(moves, n)] + ["CLOSE,"]


def argb(color, opacity=1.0):
    parts = [round(255 * opacity)] + [int(color[i:i + 2], 16) for i in (1, 3, 5)]
    return "PATH_COLOR_ARGB, " + ", ".join("0x%02X" % p for p in parts) + ","


def icon_rep(canvas, color):
    """One .icon representation for a canvas of the given size."""
    out = [f"CANVAS_DIMENSIONS, {canvas},"]
    if not color:
        mark = flat(source("mark-small-current.svg"))
        for kind, n, _, _ in shapes(mark, canvas / 64):
            out += icon_shape(kind, n)
        return out
    previous = None
    for kind, n, attrs, k in shapes(flat(source("favicon.svg")), canvas / 96):
        if attrs["stroke"] == PRIMARY:
            continue  # the line around the cursor has the flat plate's colour: not seen
        if attrs["stroke"]:
            white = "#FFFFFF" if attrs["stroke"] == "#fff" else attrs["stroke"]
            paint = [argb(white, float(attrs["stroke-opacity"])),
                     f"STROKE, {num(float(attrs['stroke-width']) * k)},"]
        else:
            paint = [argb(PRIMARY if attrs["fill"].startswith("url(") else attrs["fill"])]
        if paint != previous:
            out += (["NEW_PATH,"] if previous else []) + paint
        previous = paint
        out += icon_shape(kind, n)
    return out


def icon_file(canvases, color):
    reps = ["\n".join(icon_rep(c, color)) for c in canvases]
    return HEADER + "\n" + "\n\n".join(reps) + "\n"


def svg_file(size, kind):
    """A source SVG in a viewBox of size x size, its own scaled to it."""
    root = source("app-icon.svg") if kind == "color" else colored_mark(ON_DARK)
    box = float(root.get("viewBox").split()[2])
    out = ET.Element(f"{{{SVG_NS}}}svg", {
        "viewBox": f"0 0 {size} {size}", "width": str(size), "height": str(size)})
    group = ET.SubElement(out, f"{{{SVG_NS}}}g", {"transform": f"scale({size / box:.6g})"})
    group.extend(list(root))
    return text(out)


def colored_mark(color):
    """The small mark, flat, in one colour."""
    root = flat(source("mark-small-current.svg"))
    for el in root.iter():
        if el.get("fill") == "currentColor":
            el.set("fill", color)
    for el in [e for e in root if tag(e) == "defs"]:
        root.remove(el)
    return root


def text(root):
    return ET.tostring(root, encoding="unicode") + "\n"


def mac_small():
    """The small drawing in the frame of app-icon-macos.svg: an 824 px plate in 1024, clear
    around it. macOS lays an icon without that margin on a grey plate."""
    root = source("favicon.svg")
    out = ET.Element(f"{{{SVG_NS}}}svg", {"viewBox": "0 0 1024 1024"})
    group = ET.SubElement(out, f"{{{SVG_NS}}}g",
                          {"transform": f"translate(100 100) scale({824 / 96})"})
    group.extend(list(root))
    return out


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


def flat_outputs():
    """File name -> content, for icon.swift."""
    names = ["app-icon.svg", "app-icon-macos.svg", "favicon.svg", "logo-light.svg",
             "logo-dark.svg"]
    files = {name: text(flat(source(name))) for name in names}
    files["favicon-macos.svg"] = text(flat(mac_small()))
    files["mark-small-black.svg"] = text(colored_mark(BLACK))
    return files


def main(argv):
    flat_only = argv[1:2] == ["--flat"]
    if len(argv) != (3 if flat_only else 2):
        print("\n".join(__doc__.strip().splitlines()[2:4]), file=sys.stderr)
        return 2
    files = flat_outputs() if flat_only else outputs()
    for path, content in files.items():
        out = os.path.join(argv[-1], path)
        os.makedirs(os.path.dirname(out), exist_ok=True)
        with open(out, "w", encoding="utf-8", newline="\n") as f:
            f.write(content)
    print(f"vector-logos: wrote {len(files)} files")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
