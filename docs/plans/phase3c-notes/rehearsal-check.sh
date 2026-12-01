#!/bin/zsh -l
# Phase 3c task 13, on the test Mac (GUI session): one case of the rehearsal feed, as the
# installed rehearsal app (N=1, /Applications/Pegboard.app) sees it on its own. Sparkle's
# automatic check runs at launch once the last check is more than a day old; with automatic
# updates on, a good update is downloaded silently and installed when the app quits.
#   rehearsal-check.sh <case>     log: ~/p3a-logs/t3c13/<case>.log
APP=/Applications/Pegboard.app
CASE=${1:?case}
L=$HOME/p3a-logs/t3c13; mkdir -p $L
OUT=$L/$CASE.log
version() { /usr/libexec/PlistBuddy -c "Print :CFBundleVersion" $APP/Contents/Info.plist; }
running() { pgrep -f "^$APP/Contents/MacOS/Pegboard" > /dev/null; }
echo "start $(date +%s) case $CASE installed $(version) feed $(/usr/libexec/PlistBuddy -c "Print :SUFeedURL" $APP/Contents/Info.plist)" > $OUT
running && { echo "Pegboard is running; quit it first" >> $OUT; exit 1; }
# Sparkle's own state only: the last check two days ago, so the launch checks at once.
defaults write app.pegboard.browser SULastCheckTime -date "$(date -u -v-2d "+%Y-%m-%d %H:%M:%S +0000")"
START=$(date "+%Y-%m-%d %H:%M:%S")
open -a $APP
sleep 90
osascript -e 'tell application id "app.pegboard.browser" to quit'
for i in $(seq 1 120); do running || break; sleep 0.5; done
# An update downloaded for "install on quit" is installed by Sparkle's installer after the quit.
sleep 45
echo "after quit: installed $(version)" >> $OUT
/usr/bin/log show --start "$START" --style compact \
  --predicate 'subsystem BEGINSWITH "org.sparkle-project" OR process == "Autoupdate" OR process == "Installer Progress"' \
  > $L/$CASE-sparkle.txt 2>&1
echo "sparkle log lines: $(wc -l < $L/$CASE-sparkle.txt)" >> $OUT
grep -iE "signature|EdDSA|code sign|downgrade|no update|up to date|appcast|install|error|reject|fail" $L/$CASE-sparkle.txt |
  sed -E 's/^[0-9-]+ [0-9:.]+ +[A-Za-z]+ +//' | cut -c1-300 | sort | uniq -c | sort -rn | head -20 >> $OUT
echo "exit 0 end $(date +%s)" >> $OUT
