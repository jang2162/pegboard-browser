#!/usr/bin/env bash
# Regenerates the app icon (mac/app.icns, mac/Assets.car), the web UI logos (webui/) and the
# bridge extension's icons (extension/bridge/icons/) from the logo's SVGs in source/. Needs Xcode
# (swift, actool) and iconutil. The outputs are committed; run this only to change the logo.
# `make-icons.sh webui` makes only the web UI logos.
#
# vector-logos.py --flat prepares the SVGs and icon.swift draws them. What is shown at 32 px or
# less uses the logo's own small drawing (favicon.svg: three holes and the cursor), at 2x too;
# the rest the full one (app-icon.svg, and app-icon-macos.svg with the macOS margin).
#
# webui/ mirrors Chromium tree paths: apply.sh copies each file over the tree's file of the same
# path and pixel size (scripts/copy-webui-logos.py) in the generated commit. The files are the
# Chromium-branded product logos the web UI shows (chrome/app/theme/theme_resources.grd,
# components/resources/version_ui_scaled_resources.grdp), at 100% and 200%:
#   product_logo_32   IDR_PRODUCT_LOGO_32: the help page (chrome://theme/current-channel-logo)
#   product_logo_16   IDR_PRODUCT_LOGO_16: the task manager's and tab icon's browser icon
#   product_logo_name_22(_white)  IDR_PRODUCT_LOGO_NAME_22: the logo with the name (payments)
#   product_logo(_white)          IDR_PRODUCT_LOGO: chrome://version (light and dark)
#   favicon_product   IDR_PRODUCT_FAVICON: chrome://version's tab icon
#   common/favicon_ntp  IDR_NTP_FAVICON: the new tab page's tab icon (monochrome; Chromium
#                       recolours it to the theme)
# and vector-logos.py's vector logos (its header lists them): the WebUI toolbars' dark-mode logo
# (settings, history, ...), IDR_PRODUCT_LOGO_SVG, and the product vector icons of menus, the
# location bar's chrome:// icon, infobars, toasts and notifications.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

swiftc -O -o "$tmp/icon" "$here/icon.swift"
python3 -I "$here/vector-logos.py" --flat "$tmp/svg"
draw() { "$tmp/icon" "$tmp/svg/$1.svg" "$2" "$3" "$4"; }  # <drawing> <width> <height> <out.png>

# <tree path under default_<scale>_percent/chromium> <1x width> <1x height> <drawing>
webui_logos="chrome/app/theme product_logo_32.png 32 32 favicon
chrome/app/theme product_logo_16.png 16 16 favicon
chrome/app/theme product_logo_name_22.png 97 22 logo-light
chrome/app/theme product_logo_name_22_white.png 97 22 logo-dark
components/resources product_logo.png 171 32 logo-light
components/resources product_logo_white.png 171 32 logo-dark
components/resources favicon_product.png 16 16 favicon
chrome/app/theme favicon_ntp.png 16 16 mark-small-black"
rm -rf "$here/webui"
while read -r dir file w h drawing; do
  for scale in 1 2; do
    # common/: shared by every branding (the new tab page's tab icon was Chromium's wheel there).
    brand=chromium
    [ "$file" != favicon_ntp.png ] || brand=common
    out="$here/webui/$dir/default_${scale}00_percent/$brand/$file"
    mkdir -p "$(dirname "$out")"
    draw "$drawing" $((w * scale)) $((h * scale)) "$out"
  done
done <<< "$webui_logos"
# The vector logos (monochrome and colour .icon files, SVGs) beside them: vector-logos.py.
python3 -I "$here/vector-logos.py" "$here/webui"
echo "wrote $here/webui"
[ "${1:-}" != webui ] || exit 0

extension="$here/../../extension/bridge"
rm -rf "$extension/icons"
mkdir "$extension/icons"
for px in 16 32 48 128; do
  drawing=app-icon
  [ "$px" -gt 32 ] || drawing=favicon
  draw "$drawing" "$px" "$px" "$extension/icons/$px.png"
done
echo "wrote $extension/icons"

iconset="$tmp/app.iconset"
appicon="$tmp/Assets.xcassets/AppIcon.appiconset"
mkdir -p "$iconset" "$appicon"
printf '{"info":{"author":"xcode","version":1}}\n' > "$tmp/Assets.xcassets/Contents.json"

# No 1x cell of 16 or 32 points: macOS 27 takes one in an .icns for an icon of the wrong shape,
# whatever its margin, and lays it on a grey plate. Without them it scales a larger cell down.
# Assets.car (used first, by CFBundleIconName) has the same cells. Seen by drawing
# NSWorkspace.icon(forFile:) of a bundle with these files.
images=""
for cell in 16@2x 32@2x 128 128@2x 256 256@2x 512 512@2x; do
  pt="${cell%@2x}"
  scale=1
  [ "$cell" = "$pt" ] || scale=2
  px=$((pt * scale))
  name="icon_${pt}x${pt}${cell#"$pt"}.png"
  drawing=app-icon-macos
  [ "$px" -gt 32 ] || drawing=favicon-macos
  draw "$drawing" "$px" "$px" "$iconset/$name"
  cp "$iconset/$name" "$appicon/$name"
  images="$images{\"idiom\":\"mac\",\"size\":\"${pt}x${pt}\",\"scale\":\"${scale}x\",\"filename\":\"$name\"},"
done
printf '{"images":[%s],"info":{"author":"xcode","version":1}}\n' "${images%,}" > "$appicon/Contents.json"

mkdir -p "$here/mac" "$tmp/car"
iconutil -c icns -o "$here/mac/app.icns" "$iconset"
xcrun actool --compile "$tmp/car" --platform macosx --minimum-deployment-target 12.0 \
  --app-icon AppIcon --output-partial-info-plist "$tmp/partial.plist" \
  --output-format human-readable-text --errors --warnings "$tmp/Assets.xcassets" > "$tmp/actool.log"
cp "$tmp/car/Assets.car" "$here/mac/Assets.car"
echo "wrote $here/mac/app.icns and $here/mac/Assets.car"
