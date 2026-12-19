#!/usr/bin/env python3
"""Tests copy-webui-logos.py on a small fake tree, and the logo files made by branding/.

Usage: python3 browser/scripts/test_copy_webui_logos.py
"""

import importlib.util
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET
import zlib

sys.dont_write_bytecode = True

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "copy-webui-logos.py")
LOGO = "chrome/app/theme/default_100_percent/chromium/product_logo_32.png"
LOGO_2X = "chrome/app/theme/default_200_percent/chromium/product_logo_32.png"
OTHER = "chrome/app/theme/default_100_percent/chromium/product_logo_16.png"
SVG = "ui/webui/resources/images/chrome_logo_dark.svg"
ICON = "components/omnibox/browser/vector_icons/product_old.icon"


def svg(size, colour):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}">'
            f'<rect width="{size}" height="{size}" fill="{colour}"/></svg>\n').encode()


def icon(*canvases):
    return "".join(f"// x\nCANVAS_DIMENSIONS, {c},\nCIRCLE, 1, 1, 1,\n\n"
                   for c in canvases).encode()


def png(width, height, shade):
    """A grey PNG of the given size."""
    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data
                + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF))
    rows = b"".join(b"\x00" + bytes([shade]) * width for _ in range(height))
    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def write(root, rel, data):
    path = os.path.join(root, rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


def read(root, rel):
    with open(os.path.join(root, rel), "rb") as f:
        return f.read()


class CopyWebuiLogosTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.src = os.path.join(self.dir.name, "src")
        self.logos = os.path.join(self.dir.name, "webui")
        # The tree: two listed logos and one we do not make.
        write(self.src, LOGO, png(32, 32, 10))
        write(self.src, LOGO_2X, png(64, 64, 10))
        write(self.src, OTHER, png(16, 16, 10))
        write(self.logos, LOGO, png(32, 32, 200))
        write(self.logos, LOGO_2X, png(64, 64, 200))
        write(self.src, SVG, svg(24, "#000"))
        write(self.logos, SVG, svg(24, "#fff"))
        write(self.src, ICON, icon(32, 16) + b"MOVE_TO, 2, 2,\n")
        write(self.logos, ICON, icon(32, 16))

    def tearDown(self):
        self.dir.cleanup()

    def run_script(self):
        return subprocess.run([sys.executable, "-I", SCRIPT, self.src, self.logos],
                              capture_output=True, text=True)

    def test_logo_copy_replaces_only_listed_files(self):
        r = self.run_script()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(read(self.src, LOGO), png(32, 32, 200))
        self.assertEqual(read(self.src, LOGO_2X), png(64, 64, 200))
        self.assertEqual(read(self.src, OTHER), png(16, 16, 10))
        self.assertEqual(read(self.src, SVG), svg(24, "#fff"))
        self.assertEqual(read(self.src, ICON), icon(32, 16))
        self.assertIn("replaced 4 files", r.stdout)

    def test_logo_copy_fails_on_another_svg_view_box(self):
        write(self.src, SVG, svg(32, "#000"))
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertIn("SVG is (0.0, 0.0, 32.0, 32.0)", r.stderr)
        self.assertEqual(read(self.src, LOGO), png(32, 32, 10))
        self.assertEqual(read(self.src, SVG), svg(32, "#000"))

    def test_logo_copy_fails_on_other_icon_canvases(self):
        # Upstream drops or reorders a representation: our file would no longer match it.
        write(self.src, ICON, icon(16, 32))
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertIn("vector icon is [16, 32]", r.stderr)
        self.assertEqual(read(self.src, LOGO), png(32, 32, 10))
        write(self.logos, ICON, b"// no canvas\n")
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertIn("not a PNG, SVG or vector icon", r.stderr)

    def test_logo_copy_fails_on_a_missing_tree_path(self):
        os.remove(os.path.join(self.src, LOGO_2X))
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertIn("not in the tree", r.stderr)
        # Nothing was copied, not even the file that could have been.
        self.assertEqual(read(self.src, LOGO), png(32, 32, 10))
        self.assertFalse(os.path.exists(os.path.join(self.src, LOGO_2X)))

    def test_logo_copy_fails_on_a_size_mismatch(self):
        write(self.src, LOGO_2X, png(64, 32, 10))
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertIn("(64, 32)", r.stderr)
        self.assertEqual(read(self.src, LOGO), png(32, 32, 10))
        self.assertEqual(read(self.src, LOGO_2X), png(64, 32, 10))

    def test_logo_copy_fails_on_a_file_that_is_not_a_png(self):
        write(self.logos, LOGO, b"not a png")
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertIn("not a PNG", r.stderr)
        self.assertEqual(read(self.src, LOGO), png(32, 32, 10))

    def test_logo_copy_fails_without_logos(self):
        empty = os.path.join(self.dir.name, "empty")
        os.makedirs(empty)
        r = subprocess.run([sys.executable, "-I", SCRIPT, self.src, empty],
                           capture_output=True, text=True)
        self.assertEqual(r.returncode, 1)
        self.assertIn("no logos", r.stderr)

    def test_the_committed_logos_have_the_sizes_make_icons_lists(self):
        logos = os.path.join(HERE, "..", "branding", "webui")
        sizes = {}
        vector = []
        for root, _, files in os.walk(logos):
            for name in files:
                rel = os.path.relpath(os.path.join(root, name), logos)
                if not rel.endswith(".png"):
                    vector.append(rel)
                    continue
                with open(os.path.join(root, name), "rb") as f:
                    sizes[rel] = struct.unpack(">II", f.read(24)[16:24])
        self.assertEqual(len(sizes), 16, sorted(sizes))
        for rel, (w, h) in sizes.items():
            if "default_200_percent" in rel:
                one = rel.replace("default_200_percent", "default_100_percent")
                self.assertEqual(sizes[one], (w // 2, h // 2), rel)
        self.assertEqual(sizes[LOGO], (32, 32))
        self.assertEqual(
            sizes["components/resources/default_100_percent/chromium/product_logo.png"],
            (171, 32))
        # The vector logos are vector-logos.py's output, byte for byte.
        out = os.path.join(self.dir.name, "vector")
        subprocess.run([sys.executable, "-I", os.path.join(HERE, "..", "branding",
                                                           "vector-logos.py"), out], check=True,
                       capture_output=True)
        made = []
        for root, _, files in os.walk(out):
            for name in files:
                made.append(os.path.relpath(os.path.join(root, name), out))
        self.assertEqual(sorted(vector), sorted(made))
        self.assertEqual(len(made), 11)
        for rel in made:
            self.assertEqual(read(out, rel), read(logos, rel), rel)


class LogoSourcesTest(unittest.TestCase):
    def setUp(self):
        path = os.path.join(HERE, "..", "branding", "vector-logos.py")
        spec = importlib.util.spec_from_file_location("vector_logos", path)
        self.v = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.v)

    def test_the_drawings_for_appkit_have_no_mask_or_paint_order(self):
        for name, text in self.v.flat_outputs().items():
            self.assertNotIn("mask", text, name)
            self.assertNotIn("paint-order", text, name)
            # The cursor is whole: its fill is drawn after its line, without one of its own.
            cursors = [e for e in ET.fromstring(text).iter()
                       if self.v.tag(e) == "path" and (e.get("d") or "").endswith("z")
                       and e.get("d").startswith(("M41 39", "M36 34"))]
            self.assertIsNone(cursors[-1].get("stroke"), name)
            self.assertNotEqual(cursors[-1].get("fill"), "none", name)

    def test_a_cursor_whose_outline_cuts_a_hole_is_refused(self):
        root = self.v.source("mark-small-current.svg")
        hole = next(e for e in root.iter() if self.v.tag(e) == "circle")
        hole.set("cx", "34")
        hole.set("cy", "34")
        with self.assertRaises(ValueError):
            self.v.flat(root)

    def test_the_bridge_extension_has_the_icons_its_manifest_names(self):
        bridge = os.path.join(HERE, "..", "..", "extension", "bridge")
        with open(os.path.join(bridge, "manifest.json"), encoding="utf-8") as f:
            icons = json.load(f)["icons"]
        self.assertEqual(sorted(icons.values()),
                         sorted("icons/" + n for n in os.listdir(os.path.join(bridge, "icons"))))
        for px, name in icons.items():
            with open(os.path.join(bridge, name), "rb") as f:
                self.assertEqual(struct.unpack(">II", f.read(24)[16:24]), (int(px), int(px)))


if __name__ == "__main__":
    unittest.main()
