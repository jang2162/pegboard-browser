#!/usr/bin/env bash
# Regenerates the app icon (mac/app.icns, mac/Assets.car) and the web UI logos (webui/) from
# icon.swift. Needs Xcode (swift, actool) and iconutil. The outputs are committed; run this
# only to change the icon. `make-icons.sh webui` makes only the web UI logos.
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

# <tree path under default_<scale>_percent/chromium> <1x width> <1x height> <square|dark|white>
webui_logos="chrome/app/theme product_logo_32.png 32 32 square
chrome/app/theme product_logo_16.png 16 16 square
chrome/app/theme product_logo_name_22.png 97 22 dark
chrome/app/theme product_logo_name_22_white.png 97 22 white
components/resources product_logo.png 171 32 dark
components/resources product_logo_white.png 171 32 white
components/resources favicon_product.png 16 16 square
chrome/app/theme favicon_ntp.png 16 16 mono"
rm -rf "$here/webui"
while read -r dir file w h kind; do
  for scale in 1 2; do
    # common/: shared by every branding (the new tab page's tab icon was Chromium's wheel there).
    brand=chromium
    [ "$kind" != mono ] || brand=common
    out="$here/webui/$dir/default_${scale}00_percent/$brand/$file"
    mkdir -p "$(dirname "$out")"
    if [ "$kind" = square ]; then
      "$tmp/icon" $((w * scale)) "$out"
    elif [ "$kind" = mono ]; then
      "$tmp/icon" mono $((w * scale)) "$out"
    else
      "$tmp/icon" logo $((w * scale)) $((h * scale)) "$kind" "$out"
    fi
  done
done <<< "$webui_logos"
# The vector logos (monochrome and colour .icon files, SVGs) beside them: vector-logos.py.
python3 -I "$here/vector-logos.py" "$here/webui"
echo "wrote $here/webui"
[ "${1:-}" != webui ] || exit 0

iconset="$tmp/app.iconset"
appicon="$tmp/Assets.xcassets/AppIcon.appiconset"
mkdir -p "$iconset" "$appicon"
printf '{"info":{"author":"xcode","version":1}}\n' > "$tmp/Assets.xcassets/Contents.json"

images=""
for pt in 16 32 128 256 512; do
  for scale in 1 2; do
    px=$((pt * scale))
    if [ "$scale" -eq 1 ]; then name="icon_${pt}x${pt}.png"; else name="icon_${pt}x${pt}@2x.png"; fi
    "$tmp/icon" "$px" "$iconset/$name"
    cp "$iconset/$name" "$appicon/$name"
    images="$images{\"idiom\":\"mac\",\"size\":\"${pt}x${pt}\",\"scale\":\"${scale}x\",\"filename\":\"$name\"},"
  done
done
printf '{"images":[%s],"info":{"author":"xcode","version":1}}\n' "${images%,}" > "$appicon/Contents.json"

mkdir -p "$here/mac" "$tmp/car"
iconutil -c icns -o "$here/mac/app.icns" "$iconset"
xcrun actool --compile "$tmp/car" --platform macosx --minimum-deployment-target 12.0 \
  --app-icon AppIcon --output-partial-info-plist "$tmp/partial.plist" \
  --output-format human-readable-text --errors --warnings "$tmp/Assets.xcassets" > "$tmp/actool.log"
cp "$tmp/car/Assets.car" "$here/mac/Assets.car"
echo "wrote $here/mac/app.icns and $here/mac/Assets.car"
