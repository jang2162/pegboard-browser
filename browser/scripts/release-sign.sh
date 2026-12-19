#!/usr/bin/env bash
# release-sign.sh <app> <identity-sha1> <entitlements-dir>: signs a release Pegboard.app with a
# Developer ID Application identity, inside out (phase 3c design, "서명"), without --deep.
#
# <entitlements-dir> holds the entitlement files to sign with: app-entitlements.plist,
# helper-renderer-entitlements.plist and helper-gpu-entitlements.plist (release.sh makes them
# from the Chromium tree's chrome/app/ files, without the keys that need a provisioning profile).
#
# Order and options (Chromium's: chrome/installer/mac/signing/parts.py, the Chromium-branded
# configuration: no provisioning profile, no extra requirements; that tool is not built for this
# build, so this script follows its parts list, phase 3c design, "결정 사항" approach B):
#   1. Sparkle.framework: Autoupdate, Updater.app, then the framework. Sparkle ships them ad hoc
#      signed; Autoupdate carries a com.apple.application-identifier entitlement that is not
#      ours, so nothing of Sparkle's signature is preserved (no --preserve-metadata).
#   2. Contents/Helpers/agent-browser, Contents/Helpers/pegboard (no entitlements).
#   3. In the Chromium framework: chrome_crashpad_handler, the helper apps, app_mode_loader,
#      web_app_shortcut_copier, the dylibs; then the framework.
#   4. The outer app, with app-entitlements.plist.
# Every signature has a secure timestamp. Executables get the hardened runtime: Chromium's
# "kill,library,restrict,runtime", minus library validation for the renderer and GPU helpers
# (it conflicts with their allow-jit entitlement); ours and Sparkle's "runtime". The identity is
# used by its SHA-1 only; codesign's output is filtered so its name and team never show.
set -euo pipefail
. "$(dirname "$0")/lib.sh"

[ $# -eq 3 ] || die "usage: release-sign.sh <app> <identity-sha1> <entitlements-dir>"
app="$1"
id="$2"
ent="$3"
[ -d "$app/Contents" ] || die "$app is not an app bundle"
[[ "$id" =~ ^[0-9A-F]{40}$ ]] || die "the identity must be a SHA-1 (40 upper-case hex digits)"
for f in app-entitlements.plist helper-renderer-entitlements.plist helper-gpu-entitlements.plist; do
  [ -f "$ent/$f" ] || die "no $ent/$f"
done

product="$(/usr/libexec/PlistBuddy -c "Print :CFBundleName" "$app/Contents/Info.plist")"
bundle_id="$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "$app/Contents/Info.plist")"
fw="$app/Contents/Frameworks/$product Framework.framework"
fw_helpers="$fw/Versions/Current/Helpers"
fw_libs="$fw/Versions/Current/Libraries"
sparkle="$app/Contents/Frameworks/Sparkle.framework"
[ -d "$fw" ] || die "no $fw"
[ -d "$sparkle" ] || die "no $sparkle"

full="kill,library,restrict,runtime"
jit="kill,restrict,runtime"

# Hides signing identity names and team IDs in codesign's messages.
redact() {
  sed -E -e 's/(Developer ID Application|Apple Development|Apple Distribution|Mac Developer)(: [^"]*)?/\1: <hidden>/g' \
    -e 's/\([A-Z0-9]{10}\)/(<hidden>)/g'
}

signed=0
# sign <path> [codesign options...]: one codesign call, its output filtered.
sign() {
  local path="$1" out
  shift
  [ -e "$path" ] || die "nothing to sign at ${path#"$app"/}"
  if ! out="$(codesign --sign "$id" --force --timestamp "$@" "$path" 2>&1)"; then
    printf '%s\n' "$out" | redact >&2
    die "codesign failed: ${path#"$app"/}"
  fi
  signed=$((signed + 1))
  echo "signed ${path#"$app"/}${*:+ ($*)}"
}

# Detritus (Finder information, quarantine) makes codesign refuse; the app is a fresh copy.
xattr -cr "$app"

# 1. Sparkle (its XPC services are not in the app: it is not sandboxed).
[ ! -e "$sparkle/Versions/B/XPCServices" ] && [ ! -L "$sparkle/XPCServices" ] ||
  die "Sparkle.framework still has XPCServices (release.sh removes them)"
sign "$sparkle/Versions/B/Autoupdate" --options runtime --identifier org.sparkle-project.Sparkle.Autoupdate
sign "$sparkle/Versions/B/Updater.app" --options runtime
sign "$sparkle" --options runtime

# 2. What release.sh put in Contents/Helpers.
sign "$app/Contents/Helpers/agent-browser" --options runtime --identifier "$bundle_id.agent-browser"
sign "$app/Contents/Helpers/pegboard" --options runtime --identifier "$bundle_id.pegboard"

# 3. The Chromium framework's parts, in parts.py's order, then the framework (a dylib: no options).
sign "$fw_helpers/chrome_crashpad_handler" --options "$full"
sign "$fw_helpers/$product Helper.app" --options "$full"
sign "$fw_helpers/$product Helper (Renderer).app" --options "$jit" --entitlements "$ent/helper-renderer-entitlements.plist"
sign "$fw_helpers/$product Helper (GPU).app" --options "$jit" --entitlements "$ent/helper-gpu-entitlements.plist"
sign "$fw_helpers/$product Helper (Aperitif).app" --options "$full"
sign "$fw_helpers/$product Helper (Aperitif Renderer).app" --options "$jit" --entitlements "$ent/helper-renderer-entitlements.plist"
sign "$fw_helpers/$product Helper (Aperitif GPU).app" --options "$jit" --entitlements "$ent/helper-gpu-entitlements.plist"
sign "$fw_helpers/$product Helper (Aperitif Alerts).app" --options "$full"
sign "$fw_helpers/$product Helper (Alerts).app" --options "$full"
sign "$fw_helpers/app_mode_loader" --options "$full"
sign "$fw_helpers/web_app_shortcut_copier" --options "$full" --identifier "$bundle_id.web_app_shortcut_copier"
for lib in libaperitif.dylib libvk_swiftshader.dylib libvulkan.dylib libEGL.dylib libGLESv2.dylib; do
  # libEGL and libGLESv2 exist only without static ANGLE (parts.py's use_static_angle).
  if [ -e "$fw_libs/$lib" ]; then
    sign "$fw_libs/$lib"
  fi
done
sign "$fw"

# 4. The outer app.
sign "$app" --options "$full" --entitlements "$ent/app-entitlements.plist"
echo "== signed $signed parts inside out"
