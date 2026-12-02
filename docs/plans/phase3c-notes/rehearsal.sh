#!/usr/bin/env bash
# Phase 3c task 13: the rehearsal feed's bad updates, one at a time (run on the build machine).
#
#   rehearsal.sh prepare        the ad hoc signed N=3 DMG (from the rehearsal-3 package)
#   rehearsal.sh plan           prints what upload and each case would publish (changes nothing)
#   rehearsal.sh upload [N...]  GitHub pre-releases rehearsal-v<display> (N=2..5 by default) with their DMGs
#   rehearsal.sh feed <case>    rehearsal/appcast.xml on gh-pages holding only that case's item
#                               (wrongkey, adhoc, lower, badfeed, good), pushed, served by Pages
#   rehearsal.sh clean          deletes the rehearsal pre-releases and tags and rehearsal/ on gh-pages
#
# The rehearsal app (N=1, built with `release.sh canary 1 --feed rehearsal`) trusts only the
# rehearsal update key (keychain account pegboard-rehearsal). The cases (design 4.10):
#   wrongkey  N=2, a good DMG whose item carries an EdDSA signature by another key (the real one)
#   adhoc     N=3, the item's EdDSA is right but the app inside is signed ad hoc
#   lower     an item whose sparkle:version is 8078.109.0 (lower than the app's), rightly signed
#   badfeed   N=4, all right, but one character of the feed changed after it was signed
#   good      N=5, all right: installed when the app quits
# Each case's item is made by appcast.py (its checks apply), then the one bad part is made here.
set -euo pipefail
SCRIPTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../browser/scripts" && pwd)"
# shellcheck disable=SC1091,SC2034 # release.sh is sourced for its functions; its settings are read there
. "$SCRIPTS_DIR/release.sh"

# shellcheck disable=SC2034 # read by release.sh functions
FEED_KIND=rehearsal
SLUG="$(repo_slug)"
FEED="$(release_feed_url)"
WORKS="$REPO_ROOT/target/release-pegboard"
PAGES_DIR="$WORKS/rehearsal-pages"

display_of() { python3 -I "$SCRIPTS_DIR/appcast.py" version --chromium "$(chromium_tag)" --n "$1" | json_get display; }
bundle_of() { python3 -I "$SCRIPTS_DIR/appcast.py" version --chromium "$(chromium_tag)" --n "$1" | json_get bundle_version; }
dmg_of() { echo "$WORKS/rehearsal-$1/Pegboard-$(display_of "$1").dmg"; }
tag_of() { echo "rehearsal-v$(display_of "$1")"; }
url_of() { echo "https://github.com/$SLUG/releases/download/$(tag_of "$1")/Pegboard-$(display_of "$1").dmg"; }
rehearsal_sig() { "$SPARKLE_BIN/sign_update" --account "$REHEARSAL_KEY_ACCOUNT" -p "$1"; }
real_sig() { "$SPARKLE_BIN/sign_update" -p "$1"; }

prepare() {
  local app="$WORKS/rehearsal-3/Pegboard.app" root dmg
  [ -d "$app" ] || die "no $app (release.sh canary 3 --feed rehearsal, PEGBOARD_RELEASE_TO=package)"
  root="$WORKS/rehearsal-3/adhoc-root"
  dmg="$(dmg_of 3)"
  rm -rf "$root" "$dmg"
  mkdir -p "$root"
  ditto "$app" "$root/Pegboard.app"
  # The bad sample: the whole app signed ad hoc (--deep only for making this sample).
  codesign --force --deep -s - "$root/Pegboard.app"
  ln -s /Applications "$root/Applications"
  hdiutil create -quiet -volname Pegboard -fs HFS+ -format ULFO -srcfolder "$root" "$dmg"
  rm -rf "$root"
  echo "ad hoc DMG: $dmg ($(du -h "$dmg" | cut -f1))"
}

# item <appcast> <n> <url> <dmg> <signature>: one stable item through appcast.py's checks.
item() {
  local file="$1" n="$2" url="$3" dmg="$4" sig="$5"
  python3 -I "$SCRIPTS_DIR/appcast.py" add --appcast "$file" --n "$n" --chromium "$(chromium_tag)" \
    --bundle-version "$(bundle_of "$n")" --display "$(display_of "$n")" --url "$url" \
    --length "$(stat -f %z "$dmg")" --ed-signature "$sig" --min-system 13.0 --channel stable \
    --app-feed-url "$FEED" --feed-url "$FEED" --slug "$SLUG" --keep "$APPCAST_KEEP"
}

# The case's feed, signed, in <file>.
make_feed() {
  local case="$1" file="$2"
  rm -f "$file"
  case "$case" in
    wrongkey) item "$file" 2 "$(url_of 2)" "$(dmg_of 2)" "$(real_sig "$(dmg_of 2)")" ;;
    adhoc) item "$file" 3 "$(url_of 3)" "$(dmg_of 3)" "$(rehearsal_sig "$(dmg_of 3)")" ;;
    lower)
      item "$file" 5 "$(url_of 5)" "$(dmg_of 5)" "$(rehearsal_sig "$(dmg_of 5)")"
      # appcast.py never writes a lower version: the bad part is made here.
      sed -i '' -e "s|<sparkle:version>$(bundle_of 5)</sparkle:version>|<sparkle:version>8078.109.0</sparkle:version>|" "$file"
      ;;
    badfeed | good) item "$file" "$([ "$case" = good ] && echo 5 || echo 4)" \
      "$(url_of "$([ "$case" = good ] && echo 5 || echo 4)")" "$(dmg_of "$([ "$case" = good ] && echo 5 || echo 4)")" \
      "$(rehearsal_sig "$(dmg_of "$([ "$case" = good ] && echo 5 || echo 4)")")" ;;
    *) die "unknown case $case" ;;
  esac
  "$SPARKLE_BIN/sign_update" --account "$REHEARSAL_KEY_ACCOUNT" --disable-signing-warning "$file" > /dev/null
  if [ "$case" = badfeed ]; then
    # One character after signing: the feed's signature no longer holds.
    sed -i '' -e 's|<title>Pegboard</title>|<title>Pegboarc</title>|' "$file"
  fi
  "$SPARKLE_BIN/sign_update" --account "$REHEARSAL_KEY_ACCOUNT" --verify "$file" > /dev/null 2>&1 &&
    echo "feed signature: verifies" || echo "feed signature: does not verify"
}

case "${1:-}" in
  prepare) prepare ;;
  plan)
    echo "repository $SLUG, rehearsal feed $FEED"
    for n in 2 3 4 5; do
      echo "pre-release $(tag_of "$n") (title 'rehearsal $(display_of "$n")'): $(basename "$(dmg_of "$n")") $(du -h "$(dmg_of "$n")" | cut -f1) sha256 $(file_sha "$(dmg_of "$n")")"
    done
    for c in wrongkey adhoc lower badfeed good; do
      # sign_update embeds a feed's signature only in a .xml file.
      d="$(mktemp -d)"
      f="$d/$APPCAST_FILE"
      echo "== case $c: $(make_feed "$c" "$f")"
      grep -E "<pegboard:n>|<sparkle:version>|enclosure" "$f" | sed 's/^ */   /'
      rm -rf "$d"
    done
    ;;
  upload)
    shift
    ns=("$@")
    [ ${#ns[@]} -gt 0 ] || ns=(2 3 4 5)
    for n in "${ns[@]}"; do
      gh release view "$(tag_of "$n")" > /dev/null 2>&1 && { echo "$(tag_of "$n") exists"; continue; }
      gh release create "$(tag_of "$n")" "$(dmg_of "$n")" --prerelease --title "rehearsal $(display_of "$n")" \
        --notes "Phase 3c rehearsal sample (a bad or test update for the rehearsal feed only). Deleted after the rehearsal; never install it." \
        --target "$(git -C "$REPO_ROOT" rev-parse HEAD)"
    done
    ;;
  feed)
    c="${2:?case}"
    git -C "$REPO_ROOT" fetch -q origin "+refs/heads/$PAGES_BRANCH:refs/remotes/origin/$PAGES_BRANCH"
    rm -rf "$PAGES_DIR"; git -C "$REPO_ROOT" worktree prune
    git -C "$REPO_ROOT" worktree add -q --detach "$PAGES_DIR" "origin/$PAGES_BRANCH"
    mkdir -p "$PAGES_DIR/rehearsal"
    make_feed "$c" "$PAGES_DIR/rehearsal/$APPCAST_FILE"
    git -C "$PAGES_DIR" add rehearsal
    git -C "$PAGES_DIR" commit -q -m "rehearsal feed: $c (phase 3c task 13)"
    git -C "$PAGES_DIR" push -q origin "HEAD:refs/heads/$PAGES_BRANCH"
    # shellcheck disable=SC2034 # read by wait_for_pages (release.sh)
    PAGES_POLL_SECS=10 WORK="$WORKS"
    wait_for_pages "$FEED" "$PAGES_DIR/rehearsal/$APPCAST_FILE"
    ;;
  clean)
    for n in 2 3 4 5; do gh release delete "$(tag_of "$n")" --cleanup-tag -y 2> /dev/null || true; done
    git -C "$REPO_ROOT" fetch -q origin "+refs/heads/$PAGES_BRANCH:refs/remotes/origin/$PAGES_BRANCH"
    rm -rf "$PAGES_DIR"; git -C "$REPO_ROOT" worktree prune
    git -C "$REPO_ROOT" worktree add -q --detach "$PAGES_DIR" "origin/$PAGES_BRANCH"
    if [ -d "$PAGES_DIR/rehearsal" ]; then
      git -C "$PAGES_DIR" rm -q -r rehearsal
      git -C "$PAGES_DIR" commit -q -m "rehearsal feed: removed (phase 3c task 13 done)"
      git -C "$PAGES_DIR" push -q origin "HEAD:refs/heads/$PAGES_BRANCH"
    fi
    ;;
  *) die "usage: rehearsal.sh prepare|plan|upload|feed <case>|clean" ;;
esac
