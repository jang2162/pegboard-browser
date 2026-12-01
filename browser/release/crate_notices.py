#!/usr/bin/env python3
"""crate_notices.py <about.json> <binary> <title> <out.txt>: the license notices of the Rust
crates in a binary, from cargo-about's JSON (`cargo-about generate --format json`).

Fails when a crate has no license text, or when the binary names a crates.io crate (its panic
locations carry .../index.crates.io-<hash>/<name>-<version>/...) that the notices do not list:
then the notices were made from another Cargo.lock than the binary's. Local paths (the build
machine's, in cargo-about's source_path) are never written.
"""

import json
import re
import sys

CRATE_PATH_RE = re.compile(
    rb"(?:index\.crates\.io|github\.com)-[0-9a-f]{16}/([A-Za-z0-9_.-]+?)-"
    rb"([0-9]+\.[0-9]+\.[0-9]+(?:[-+][A-Za-z0-9.+-]*)?)/")


def fail(msg):
    print(f"error: {msg}", file=sys.stderr)
    sys.exit(1)


def crates_in_binary(path):
    with open(path, "rb") as f:
        data = f.read()
    return {(n.decode(), v.decode()) for n, v in CRATE_PATH_RE.findall(data)}


def main(argv):
    if len(argv) != 4:
        fail("usage: crate_notices.py <about.json> <binary> <title> <out.txt>")
    about_path, binary, title, out_path = argv
    with open(about_path) as f:
        about = json.load(f)
    crates = {(c["package"]["name"], c["package"]["version"]) for c in about.get("crates", [])}
    if not crates:
        fail(f"{about_path} lists no crates")
    covered = set()
    for lic in about.get("licenses", []):
        if not (lic.get("text") or "").strip():
            fail(f"license {lic.get('id')} has no text")
        for u in lic.get("used_by", []):
            covered.add((u["crate"]["name"], u["crate"]["version"]))
    if crates - covered:
        fail("crates without a license text: " +
             ", ".join(f"{n} {v}" for n, v in sorted(crates - covered)))
    seen = crates_in_binary(binary)
    if not seen:
        fail(f"{binary} names no crates.io crate (not a Rust release binary?)")
    missing = seen - crates
    if missing:
        fail(f"{binary} has crates the notices do not list (another Cargo.lock?): " +
             ", ".join(f"{n} {v}" for n, v in sorted(missing)))

    lines = [title, "=" * len(title), "",
             "The Rust crates linked into this program and their licenses.", ""]
    lines.append("Crates:")
    for n, v in sorted(crates):
        lines.append(f"  {n} {v}")
    lines.append("")
    for lic in about["licenses"]:
        used = sorted({(u["crate"]["name"], u["crate"]["version"]) for u in lic["used_by"]})
        lines.append("-" * 72)
        lines.append(f"{lic['name']} ({lic['id']})")
        lines.append("Used by: " + ", ".join(f"{n} {v}" for n, v in used))
        lines.append("")
        lines.append(lic["text"].rstrip("\n"))
        lines.append("")
    with open(out_path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    print(f"{out_path}: {len(crates)} crates, {len(about['licenses'])} license texts, "
          f"{len(seen)} crates.io crates in the binary, all listed")


if __name__ == "__main__":
    main(sys.argv[1:])
