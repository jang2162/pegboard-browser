#!/usr/bin/env python3
"""Tests the colours of chrome://pegboard and the loopback replay page: tokens.css is the one
place that sets them, and they can be read (WCAG 2.2 contrast) in both themes.

Usage: python3 browser/scripts/test_webui_colors.py
"""

import os
import re
import sys
import unittest

sys.dont_write_bytecode = True

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
WEBUI = os.path.join(ROOT, "browser", "pegboard", "webui", "resources")
REPLAY = os.path.join(ROOT, "crates", "pegboard-core", "src", "recording", "replay", "assets")
# The logo's own colours (browser/branding/source/favicon.svg, logo-dark.svg).
LOGO = {"light": "#3e63dd", "dark": "#6b8bff"}
MIXES = ("hover", "selected", "button-hover", "button-press")


def read(*path):
    with open(os.path.join(*path), encoding="utf-8") as f:
        return f.read()


def rules(css):
    """The rules without comments."""
    return re.sub(r"/\*.*?\*/", "", css, flags=re.S)


def rgb(color):
    return tuple(int(color[i:i + 2], 16) for i in (1, 3, 5))


def luminance(color):
    r, g, b = (v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4
               for v in (c / 255 for c in color))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    low, high = sorted((luminance(a), luminance(b)))
    return (high + 0.05) / (low + 0.05)


def themes():
    """{"light" | "dark": {token: value}}; dark has light's where it sets none."""
    css = rules(read(WEBUI, "tokens.css"))
    light, dark = css.split("@media (prefers-color-scheme: dark)")
    tokens = lambda text: dict(re.findall(r"--([\w-]+):\s*([^;]+);", text))
    return {"light": tokens(light), "dark": {**tokens(light), **tokens(dark)}}


def mixed(theme, name, under):
    """The colour that the color-mix token `name` gives over the token `under`."""
    m = re.fullmatch(r"color-mix\(in srgb, var\(--accent\) (\d+)%, (transparent|var\(--panel\))\)",
                     theme[name])
    share = int(m[1]) / 100
    base = rgb(theme["panel" if "panel" in m[2] else under])
    return tuple(a * share + b * (1 - share) for a, b in zip(rgb(theme["accent"]), base))


class WebuiColorsTest(unittest.TestCase):
    def check(self, least, what, color, ground):
        got = contrast(color, ground)
        self.assertGreaterEqual(round(got, 2), least, f"{what}: {got:.2f}:1")

    def test_the_accent_is_the_logos(self):
        favicon = read(ROOT, "browser", "branding", "source", "favicon.svg").lower()
        self.assertIn(LOGO["light"], favicon)
        self.assertIn(LOGO["dark"], favicon)
        for name, theme in themes().items():
            self.assertEqual(theme["accent"], LOGO[name], name)

    def test_text_can_be_read(self):
        for name, theme in themes().items():
            grounds = {g: rgb(theme[g]) for g in ("bg", "panel")}
            for mix in MIXES:
                for under in ("bg", "panel"):
                    grounds[f"{mix} over {under}"] = mixed(theme, mix, under)
            for ink in ("text", "muted", "accent-text"):
                for ground, color in grounds.items():
                    self.check(4.5, f"{name} {ink} on {ground}", rgb(theme[ink]), color)
            for state in ("failed", "denied", "human"):
                # As text: on the page, in a card, in the action list and on a button.
                for ground in ("bg", "panel", "hover over panel", "selected over panel",
                               "button-hover over panel", "button-press over panel"):
                    self.check(4.5, f"{name} {state} on {ground}", rgb(theme[state]),
                               grounds[ground])
                self.check(4.5, f"{name} on-state on {state}", rgb(theme["on-state"]),
                           rgb(theme[state]))
            self.check(4.5, f"{name} on-screen", rgb(theme["on-screen"]), rgb(theme["screen"]))

    def test_edges_and_focus_can_be_seen(self):
        for name, theme in themes().items():
            self.assertEqual(theme["focus"], "var(--accent)")
            for edge in ("accent", "control-line"):
                for ground in ("bg", "panel"):
                    self.check(3, f"{name} {edge} on {ground}", rgb(theme[edge]),
                               rgb(theme[ground]))

    def test_no_colour_is_set_outside_tokens_css(self):
        names = set(themes()["light"])
        for path in (os.path.join(WEBUI, "app.css"), os.path.join(REPLAY, "app.css")):
            css = rules(read(path))
            self.assertEqual(re.findall(r":[^;{}]*(#[0-9a-fA-F]{3,8}\b|rgba?\(|hsla?\()", css), [],
                             path)
            used = set(re.findall(r"var\(--([\w-]+)", css))
            self.assertEqual(used - names, set(), path)

    def test_both_pages_load_the_tokens(self):
        for page in (read(WEBUI, "index.html"), read(REPLAY, "index.html")):
            self.assertRegex(page, r'<link rel="stylesheet" href="/?tokens\.css">')

    def test_the_replay_rules_are_the_same_in_both_pages(self):
        shared = rules(read(REPLAY, "app.css")).strip()
        self.assertTrue(rules(read(WEBUI, "app.css")).strip().startswith(shared))


if __name__ == "__main__":
    unittest.main()
