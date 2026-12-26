#!/usr/bin/env bash
# package-dev.sh <src-dir> <out.app>: a development Pegboard.app. Builds pegboard (release),
# copies the built Pegboard.app to <out.app>, puts pegboard and agent-browser in
# Contents/Helpers/, and signs the bundle ad hoc.
# PEGBOARD_DEV_SPARKLE=1 also puts the pinned Sparkle.framework (vendor/sparkle) in
# Contents/Frameworks/, as the release package does, for the updater's tests
# (crates/pegboard-core/tests/e2e_updater.rs). The Info.plist gets no Sparkle keys: the tests
# add them to their own copies.
set -euo pipefail
. "$(dirname "$0")/lib.sh"

[ $# -eq 2 ] || die "usage: package-dev.sh <src-dir> <out.app>"
src="$(src_dir_arg "$1")"
out="$2"
app="$src/$OUT_DIR/Pegboard.app"
[ -d "$app" ] || die "$app does not exist (run build.sh)"
case "$out" in
  *.app) ;;
  *) die "<out.app> must end in .app" ;;
esac
out_parent="$(mkdir -p "$(dirname "$out")" && cd "$(dirname "$out")" && pwd -P)"
[ "$out_parent/$(basename "$out")" != "$(cd "$app" && pwd -P)" ] ||
  die "<out.app> is the build's own app; give another path"

# As the browser was built, whatever args.gn says now.
features="$(cli_features_for "$src/$OUT_DIR/args.gn")" || exit 1
(cd "$REPO_ROOT" && cargo build --release -p pegboard-cli "$features")
agent_browser="$REPO_ROOT/vendor/agent-browser/agent-browser"
[ -x "$agent_browser" ] || "$REPO_ROOT/scripts/fetch-agent-browser.sh"
sparkle="${PEGBOARD_DEV_SPARKLE:-}"
case "$sparkle" in
  "" | 0) sparkle="" ;;
  1) "$REPO_ROOT/scripts/fetch-sparkle.sh" ;;
  *) die "PEGBOARD_DEV_SPARKLE must be 1 or unset" ;;
esac

rm -rf "$out"
mkdir -p "$(dirname "$out")"
ditto "$app" "$out"
mkdir -p "$out/Contents/Helpers"
install -m 0755 "$REPO_ROOT/target/release/pegboard" "$out/Contents/Helpers/pegboard"
install -m 0755 "$agent_browser" "$out/Contents/Helpers/agent-browser"
if [ -n "$sparkle" ]; then
  ditto "$REPO_ROOT/vendor/sparkle/Sparkle.framework" "$out/Contents/Frameworks/Sparkle.framework"
  # As in the release package: the app is not sandboxed, Sparkle's XPC services are not needed.
  rm -rf "$out/Contents/Frameworks/Sparkle.framework/Versions/B/XPCServices" \
    "$out/Contents/Frameworks/Sparkle.framework/XPCServices"
fi
codesign --force --deep -s - "$out"
echo "== $out"
