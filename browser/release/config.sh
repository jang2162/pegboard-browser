# Settings of the release (release.sh and its tests source this file; it runs nothing).
# shellcheck shell=bash
# The variables are for the scripts that source this file.
# shellcheck disable=SC2034

# The notarytool keychain profile a person creates once (xcrun notarytool store-credentials).
NOTARY_PROFILE="pegboard-notary"
# The keychain account (generate_keys/sign_update --account) of the rehearsal feed's own update
# key: rehearsal builds trust only it and the real feed's apps never trust it, so nothing signed
# for a rehearsal is ever accepted by an installed app (the real key is Sparkle's default account).
REHEARSAL_KEY_ACCOUNT="pegboard-rehearsal"
# The Sparkle channel of canary items; stable items have no channel (Sparkle's default).
CANARY_CHANNEL="canary"
# Seconds between the app's automatic update checks (SUScheduledCheckInterval).
CHECK_INTERVAL=86400
# The appcast's file name on the gh-pages branch.
APPCAST_FILE="appcast.xml"
# How many items the appcast keeps (the newest).
APPCAST_KEEP=20
# How long publish waits for GitHub Pages to serve the pushed appcast.
PAGES_WAIT_SECS=600
# The most parallel jobs a build may use: more has hung the build machine (kernel panic).
MAX_BUILD_JOBS=8
# The cargo target directory of the release build of pegboard (relative to the repository):
# its own, so nothing built without PEGBOARD_RELEASE_VERSION is reused.
RELEASE_CARGO_TARGET_DIR="target/release-cargo"
# cargo-about, which makes the Rust crate notices (crate-notices.sh): this version only, and
# this binary only (the SHA-256 of the darwin-arm64 release binary of that version, as mise's
# github backend installs it): it runs on the machine that holds the signing keys.
CARGO_ABOUT_VERSION="0.9.2"
CARGO_ABOUT_SHA256="84465f88119f68b2667a66db26e4ff3480edfe45f5dbe3dd9b5f8a13f15e7f93"
