#!/usr/bin/env python3
"""Tests what the React page of chrome://pegboard puts in a build (react_ui.gni), without Node:
both of our builds have it on, nothing of it is there when it is off, and it is committed files that match their sources,
cannot parse HTML, reach nothing outside and can be read in both themes.

Usage: python3 browser/scripts/test_webui_react.py
"""

import hashlib
import os
import re
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from test_webui_colors import LOGO, contrast, read, rgb  # noqa: E402

BROWSER = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
WEBUI = os.path.join(BROWSER, "pegboard", "webui")
REACT = os.path.join(WEBUI, "resources", "react")
REPLAY = os.path.join(BROWSER, "..", "crates", "pegboard-core", "src", "recording", "replay", "mod.rs")
ALWAYS = {"mark-small-current.svg", "app.css", "app.js", "devices.js", "remote.js", "remote_screen.js",
          "replay_view.js", "tokens.css", "index.html"}


def embedded(on):
    """{name: bytes} of the header a build makes with the pilot on or off."""
    gn = read(WEBUI, "BUILD.gn")
    action = gn[gn.index('action("resources")'):gn.index("outputs = [")]
    always, choice = action.split("if (pegboard_react_ui) {")
    names = lambda text: re.findall(r'"([^"]+\.(?:js|css|html|svg))"', text)
    files = names(always) + names(choice.split("} else {")[0 if on else 1])
    paths = [os.path.join(BROWSER, f[len("//pegboard/"):]) if f.startswith("//pegboard/")
             else os.path.join(WEBUI, f) for f in files]
    with tempfile.TemporaryDirectory() as tmp:
        out = os.path.join(tmp, "resources.h")
        subprocess.run([sys.executable, os.path.join(WEBUI, "embed_resources.py"), out, *paths], check=True)
        header = read(out)
    arrays = [bytes(int(b) % 256 for b in m.split(",")[:-1])
              for m in re.findall(r"kResource\d+\[\] = \{([^}]*)\}", header)]
    table = re.findall(r'\{"([^"]+)", std::string_view\(kResource(\d+), (\d+)\)\}', header)
    got = {name: arrays[int(i)][:int(size)] for name, i, size in table}
    assert len(got) == len(table) == len(files), "two resources share a name"
    return got


class WebuiReactTest(unittest.TestCase):
    def test_both_builds_ask_for_it(self):
        # One line of the argument files, so `false` there is the way back; the daemon's replay page
        # follows it (lib.sh's cli_features_for, test_release_args.sh).
        self.assertRegex(read(WEBUI, "react_ui.gni"), r"(?m)^  pegboard_react_ui = false$")
        for args in ("args.gn", "args.release.gn"):
            self.assertEqual(re.findall(r"(?m)^pegboard_react_ui *= *(\w+)$", read(BROWSER, args)), ["true"], args)

    def test_the_tab_icon_has_no_plate(self):
        # Chromium keeps only the shape of a chrome:// page's icon: a plate would be a square.
        for on in (False, True):
            got = embedded(on)
            icon = re.search(r'<link rel="icon" type="image/svg\+xml" href="/([^"]+)">', got["index.html"].decode())[1]
            svg = got[icon].decode()
            self.assertIn('fill="currentColor"', svg)
            self.assertRegex(svg, r'<rect [^>]*mask="url\(#cut\)"/>')

    def test_an_off_build_has_none_of_it(self):
        off = embedded(False)
        self.assertEqual(set(off), ALWAYS | {"pilot.js"})
        code = re.sub(r"(?m)^//.*\n", "", off["pilot.js"].decode())
        self.assertEqual(code, "export const pilot = null;\n")
        for name, data in off.items():
            self.assertNotIn(b"react/jsx", data, name)
            self.assertNotIn(b"--ui-", data, name)

    def test_an_on_build_changes_only_its_own_files(self):
        off, on = embedded(False), embedded(True)
        self.assertEqual(set(on), ALWAYS | {"pilot.js", "pilot.css", "ui_vendor.js"})
        same = {name for name in off if off[name] == on[name]}
        self.assertEqual(same, ALWAYS - {"index.html"})
        page = on["index.html"].decode()
        for new, old in ((' data-ui-density="regular" data-ui-theme="system"', ""),
                         ('<meta id="react-aria-pressable-style">\n', ""), (' class="ui-root"', ""),
                         ("/pilot.css", "/app.css")):
            self.assertEqual(page.count(new), 1, new)
            page = page.replace(new, old)
        # The shell is drawn in its places; the rest of the page is the same.
        before = off["index.html"].decode()
        shell = before[before.index('<header id="top">'):before.index("<script")]
        places = page[page.index('<div id="shell">'):page.index("<script")]
        self.assertEqual(re.findall(r'id="(\w+)"', places), ["shell", "side", "said", "app"])
        self.assertEqual(page.replace(places, shell), before)

    def test_the_files_are_what_the_sources_build(self):
        # The hashes build.mjs wrote (its --check builds them again, with Node).
        listed = [line.split("  ") for line in read(REACT, "SOURCES").splitlines()]
        for want, name in listed:
            with open(os.path.join(BROWSER, name), "rb") as f:
                self.assertEqual(hashlib.sha256(f.read()).hexdigest(), want,
                                 f"{name} changed: run `pnpm build` in browser/webui")
        names = {name for _, name in listed}
        for source in os.listdir(os.path.join(BROWSER, "webui", "src")):
            self.assertIn(f"webui/src/{source}", names)
        built = {f"pegboard/webui/resources/react/{f}" for f in os.listdir(REACT)} - {
            "pegboard/webui/resources/react/SOURCES"}
        self.assertEqual(built - names, set())

    def test_no_script_can_parse_html(self):
        # The words the replay page's test refuses (assets_never_parse_html), one list.
        test = read(REPLAY)
        test = test[test.index("fn assets_never_parse_html"):]
        words = [w.replace('\\"', '"') for w in
                 re.findall(r'"((?:[^"\\]|\\.)+)"', test[:test.index("] {")])]
        self.assertIn("innerHTML", words)
        self.assertGreaterEqual(len(words), 14)
        for name in ("pilot.js", "replay.js", "ui_vendor.js", "index.html", "replay.html"):
            code = read(REACT, name)
            for word in words:
                self.assertNotIn(word, code, name)
        # The page judges nothing itself (model.rs does): no copy of the rules, as that test says.
        rules = re.findall(r'"([^"]+)"', test[test.index("for rule in ["):test.index("APP_JS.contains(rule)")])
        self.assertIn("frame_at", rules)
        for rule in rules:
            self.assertNotIn(rule, read(REACT, "replay.js"))

    def test_no_view_names_an_html_prop(self):
        # React's own names of them, which differ in case from the words above.
        code = read(REACT, "pilot.js").lower()
        replay = read(REACT, "replay.js").lower()
        for word in ("dangerouslysetinnerhtml", "srcdoc", '"iframe"', '"script"', '"embed"'):
            self.assertNotIn(word, code)
            self.assertNotIn(word, replay)
        self.assertNotIn("href:", replay)
        # The only links are the shell's, to the page's own views: no address of a recording or a
        # remote machine is ever one.
        shell = code[code.index("// src/shell.tsx"):]
        shell = shell[:shell.index("\n// src/", 1)]
        self.assertEqual(set(re.findall(r"href: [^,]*", shell)), {"href: href(view)"})
        self.assertNotIn("href:", code.replace(shell, ""))

    def test_nothing_outside_is_reached(self):
        for name in ("pilot.js", "replay.js", "replay.html"):
            self.assertNotRegex(read(REACT, name), r"https?://", name)
        # The names of the SVG, MathML and XML vocabularies: compared, never fetched.
        self.assertEqual(set(re.findall(r"https?://[^\"'`\s]*", read(REACT, "ui_vendor.js"))),
                         {"http://www.w3.org/2000/svg", "http://www.w3.org/1998/Math/MathML",
                          "http://www.w3.org/1999/xlink", "http://www.w3.org/XML/1998/namespace"})
        css = read(REACT, "pilot.css")
        self.assertEqual(re.findall(r'@import\s*[^;]*;|url\([^)]*\)|@font-face', css),
                         ['@import"./app.css"layer(legacy);'])
        for name in ("pilot.js", "replay.js"):
            self.assertEqual(set(re.findall(r'(?m)^import .* from "([^"]+)";$', read(REACT, name))),
                             {"./ui_vendor.js"}, name)
        for name in ("pilot.js", "replay.js", "ui_vendor.js"):
            self.assertNotRegex(read(REACT, name), r"\bimport\s*\(", name)
        self.assertNotRegex(read(REACT, "ui_vendor.js"), r"\bimport\s*[{*\"']")

    def test_the_colours_can_be_read(self):
        css = read(BROWSER, "webui", "src", "brand.css")
        light, dark = css.split("@media (prefers-color-scheme: dark)")
        for name, text in (("light", light), ("dark", dark.split("[data-ui-theme=\"dark\"]")[0])):
            t = dict(re.findall(r"--ui-([\w-]+):\s*(#[0-9a-f]{6});", text))
            self.assertEqual(t["accent"], LOGO[name])
            pairs = [(ink, ground, 4.5) for ink in ("fg", "muted", "accent-text", "danger-text")
                     for ground in ("bg", "card", "sunken")]
            pairs += [("on-accent", "accent", 4.5), ("danger-text", "danger-soft", 4.5),
                      ("warn-text", "warn-soft", 4.5), ("accent-text", "accent-soft", 4.5)]
            pairs += [(edge, ground, 3) for edge in ("control", "focus", "accent") for ground in ("bg", "card")]
            for ink, ground, least in pairs:
                got = contrast(rgb(t[ink]), rgb(t[ground]))
                self.assertGreaterEqual(round(got, 2), least, f"{name} {ink} on {ground}: {got:.2f}:1")

    def test_the_dialogs_take_the_same_danger_colour(self):
        header = read(BROWSER, "pegboard", "ui", "danger_color.h")
        css = read(BROWSER, "webui", "src", "brand.css")
        inks = re.findall(r"--ui-danger-text:\s*(#[0-9a-f]{6});", css)
        named = {name: "#" + "".join(re.findall(r"0x([0-9a-f]{2})", value)) for name, value in
                 re.findall(r"kDangerText(\w+) = SkColorSetRGB\(([^)]*)\)", header)}
        self.assertEqual(named, {"Light": inks[0], "Dark": inks[1]})

    def test_the_licenses_are_there(self):
        notices = read(REACT, "NOTICES.txt")
        for package in ("react ", "react-dom ", "react-aria ", "react-aria-components ", "@develma/ui ", "cva ",
                        "tailwind-merge "):
            self.assertRegex(notices, rf"(?m)^{re.escape(package)}\d")
        self.assertIn("lucide", notices)


if __name__ == "__main__":
    unittest.main()
