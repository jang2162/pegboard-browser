#!/usr/bin/env bash
# crate-notices.sh <out-dir> <pegboard-binary>: the license notices of the Rust crates linked
# statically into the app's two Rust programs, written to
#   <out-dir>/pegboard-crates.txt        Contents/Helpers/pegboard (this workspace's Cargo.lock)
#   <out-dir>/agent-browser-crates.txt   Contents/Helpers/agent-browser (the Cargo.lock of
#                                        agent-browser's release tag, pinned below)
# with cargo-about (pinned: CARGO_ABOUT_VERSION and its binary's CARGO_ABOUT_SHA256 in config.sh).
# Each list is checked against its binary: every crates.io crate the binary names must be in
# it (crate_notices.py). Fails, leaving nothing, when anything is missing.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=browser/release/config.sh
. "$ROOT/browser/release/config.sh"

# agent-browser's source at its release tag v0.42.0 (the version scripts/fetch-agent-browser.sh
# pins): the commit, and the SHA-256 of cli/Cargo.toml and cli/Cargo.lock there.
AGENT_BROWSER_COMMIT="e7519957b9067c541825afa21a792fbe1f483047"
AGENT_BROWSER_CARGO_TOML_SHA256="b953020b84027dfd8b7da21a515a535405526bbc24a4c419ea9e0111713dbcde"
AGENT_BROWSER_CARGO_LOCK_SHA256="c9a1a965dfc1e517019c4eb65692b7d1ddd8663fc93e0464d7b44bef18ed9edd"
AGENT_BROWSER_RAW="https://raw.githubusercontent.com/vercel-labs/agent-browser/$AGENT_BROWSER_COMMIT/cli"

die() {
  echo "error: $*" >&2
  exit 1
}

[ $# -eq 2 ] || die "usage: $(basename "$0") <out-dir> <pegboard-binary>"
out="$1"
pegboard_bin="$2"
agent_browser_bin="$ROOT/vendor/agent-browser/agent-browser"
[ -f "$pegboard_bin" ] || die "no $pegboard_bin"
[ -f "$agent_browser_bin" ] || die "no $agent_browser_bin; run scripts/fetch-agent-browser.sh --locked"

# The cargo-about binary: CARGO_ABOUT when set, else mise's install of the pinned version, else
# the one on PATH. Whichever it is, it runs only when its SHA-256 is the pinned one.
cargo_about_path() {
  if [ -n "${CARGO_ABOUT:-}" ]; then
    echo "$CARGO_ABOUT"
  elif command -v mise > /dev/null 2>&1; then
    mise exec "github:EmbarkStudios/cargo-about@$CARGO_ABOUT_VERSION" -- sh -c 'command -v cargo-about'
  else
    command -v cargo-about
  fi
}
cargo_about_bin="$(cargo_about_path 2> /dev/null || true)"
[ -n "$cargo_about_bin" ] && [ -f "$cargo_about_bin" ] ||
  die "cargo-about $CARGO_ABOUT_VERSION is needed: mise use -g github:EmbarkStudios/cargo-about@$CARGO_ABOUT_VERSION"
have_sha="$(shasum -a 256 "$cargo_about_bin" | awk '{print $1}')"
[ "$have_sha" = "$CARGO_ABOUT_SHA256" ] ||
  die "$cargo_about_bin is not the pinned cargo-about $CARGO_ABOUT_VERSION binary (SHA-256 $have_sha, not $CARGO_ABOUT_SHA256 from config.sh)"
cargo_about() {
  "$cargo_about_bin" "$@"
}
have="$(cargo_about --version 2> /dev/null || true)"
[ "$have" = "cargo-about $CARGO_ABOUT_VERSION" ] ||
  die "cargo-about $CARGO_ABOUT_VERSION is needed (have: ${have:-none})"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# pegboard: this workspace, locked.
cargo_about generate --locked --fail --format json -c "$ROOT/browser/release/about.toml" \
  --manifest-path "$ROOT/crates/pegboard-cli/Cargo.toml" -o "$tmp/pegboard.json"

# agent-browser: its manifest and lock file at the pinned commit, checked, in a new directory
# (with an empty main: cargo reads the manifest only, nothing of agent-browser is built or run).
mkdir -p "$tmp/agent-browser/src"
for f in Cargo.toml Cargo.lock; do
  curl -fsSL --proto '=https' --tlsv1.2 "$AGENT_BROWSER_RAW/$f" -o "$tmp/agent-browser/$f"
done
[ "$(shasum -a 256 "$tmp/agent-browser/Cargo.toml" | awk '{print $1}')" = "$AGENT_BROWSER_CARGO_TOML_SHA256" ] ||
  die "agent-browser's Cargo.toml at $AGENT_BROWSER_COMMIT does not match its pinned SHA-256"
[ "$(shasum -a 256 "$tmp/agent-browser/Cargo.lock" | awk '{print $1}')" = "$AGENT_BROWSER_CARGO_LOCK_SHA256" ] ||
  die "agent-browser's Cargo.lock at $AGENT_BROWSER_COMMIT does not match its pinned SHA-256"
want_version="$(sed -n 's/^VERSION="\(.*\)"$/\1/p' "$ROOT/scripts/fetch-agent-browser.sh")"
grep -qx "version = \"$want_version\"" "$tmp/agent-browser/Cargo.toml" ||
  die "agent-browser's pinned source is not version $want_version (scripts/fetch-agent-browser.sh)"
echo 'fn main() {}' > "$tmp/agent-browser/src/main.rs"
cargo_about generate --locked --fail --format json -c "$ROOT/browser/release/about.toml" \
  --manifest-path "$tmp/agent-browser/Cargo.toml" -o "$tmp/agent-browser.json"

mkdir -p "$tmp/out"
python3 -I "$ROOT/browser/release/crate_notices.py" "$tmp/pegboard.json" "$pegboard_bin" \
  "pegboard: third-party Rust crates" "$tmp/out/pegboard-crates.txt"
python3 -I "$ROOT/browser/release/crate_notices.py" "$tmp/agent-browser.json" "$agent_browser_bin" \
  "agent-browser $want_version: third-party Rust crates" "$tmp/out/agent-browser-crates.txt"
mkdir -p "$out"
cp "$tmp/out/pegboard-crates.txt" "$tmp/out/agent-browser-crates.txt" "$out/"
echo "crate notices in $out"
