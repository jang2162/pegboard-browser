#!/usr/bin/env python3
"""The words that two places say are the same: the native dialog (ui/confirm_dialog.cc) and the
request's card (webui/resources/app.js), and the levels' names in the daemon's dialog text
(crates/pegboard-core/src/ui/remote.rs) and on the page.

    python3 browser/scripts/test_webui_words.py
"""
import os
import re
import unittest

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")


def read(*path):
    with open(os.path.join(ROOT, *path), encoding="utf-8") as f:
        return f.read()


def body(source, head):
    """A function's text, from `head` to the first line that is only its closing brace."""
    start = source.index(head)
    return source[start:source.index("\n}\n", start)]


class Words(unittest.TestCase):
    def test_the_dialog_and_the_card_say_the_same_sentence(self):
        dialog = body(read("browser", "pegboard", "ui", "confirm_dialog.cc"),
                      "std::u16string Sentence(")
        card = body(read("browser", "pegboard", "webui", "resources", "app.js"),
                    "function confirmSentence(")
        # What is shown (the dialog's are u"…"), in the order of the branches, and the names of the
        # details they look for.
        shown = re.findall(r'u"([^"]*)"', dialog)
        keys = re.findall(r'(?<!u)"([^"]*[가-힣][^"]*)"', dialog)
        of_card = re.findall(r"'([^']*[가-힣][^']*)'", card)
        self.assertEqual(len(shown), 7)
        self.assertEqual([w for w in of_card if w not in keys], shown)
        self.assertEqual([w for w in of_card if w in keys], keys)

    def test_a_level_has_one_name(self):
        daemon = read("crates", "pegboard-core", "src", "ui", "remote.rs")
        daemon = daemon[daemon.index("pub const LEVELS:"):]
        daemon = dict(re.findall(r'\("([a-z.]+)", "([^"]+)"\)', daemon[:daemon.index("];")]))
        page = read("browser", "pegboard", "webui", "resources", "app.js")
        page = page[page.index("const LEVEL_WORD = {"):]
        page = dict(re.findall(r"'?([a-z.]+)'?: '([^']+)'", page[:page.index("};")]))
        self.assertEqual(len(daemon), 7)
        self.assertEqual(page, daemon)


if __name__ == "__main__":
    unittest.main()
