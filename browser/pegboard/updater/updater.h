// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_UPDATER_UPDATER_H_
#define PEGBOARD_UPDATER_UPDATER_H_

#include <memory>
#include <string>
#include <vector>

#include "base/memory/weak_ptr.h"
#include "pegboard/updater/outdated_watch.h"

namespace pegboard {

// Sparkle 2 for the app (phase 3c design 4.6). MainParts starts it after the
// browser started and drops it when the main message loop ends.
//
// It starts only when <app>/Contents/Frameworks/Sparkle.framework exists, the
// command line has no --user-data-dir (an instance someone started apart from
// the app's own data takes no updates; in a test hooks build
// PEGBOARD_TEST_UPDATER=1 lifts this rule), and the Info.plist has an https
// SUFeedURL and an SUPublicEDKey. Sparkle is loaded at run time; nothing links
// against it.
//
// The feed is the Info.plist's SUFeedURL and nothing else: the updater's
// delegate hands Sparkle that value, which Sparkle puts before an SUFeedURL in
// the app's user defaults (Sparkle 2 reads one there otherwise). Sparkle's own
// checks stay as the Info.plist sets them (EdDSA signature, signed feed, no
// downgrade, Developer ID of the same team).
//
// Adds "Check for Updates…" and "Update Channel" (Stable / Canary) under
// "About Pegboard" in the application menu (Korean titles in a Korean
// browser). The channel is the user default PegboardUpdateChannel, read from
// the app's persistent domain only (not -PegboardUpdateChannel arguments):
// "canary"
// lets Sparkle take items of the canary channel too, anything else only the
// default (stable) channel.
//
// Before Sparkle relaunches the app after an update, Local State's
// was.restarted is set (what chrome::AttemptRestart sets), so the relaunched
// browser restores the last session.
//
// It holds the outdated-version notice's judge (outdated_watch.h): the
// Info.plist's PegboardUpdateStatus, and the pegboard:status of every appcast
// Sparkle read whose signature it verified (signingValidationStatus
// Succeeded; any other appcast gives nothing and changes nothing).
class Updater {
 public:
  // The running updater, or nullptr when it does not start (see above).
  static std::unique_ptr<Updater> MaybeStart();

  Updater(const Updater&) = delete;
  Updater& operator=(const Updater&) = delete;
  // Removes the menu items and lets go of Sparkle.
  ~Updater();

  // Sparkle's objects and the menu items (updater_mac.mm).
  struct Objects;

 private:
  explicit Updater(std::unique_ptr<Objects> objects);

  // Test hooks builds: logs the menu again a while after the start.
  void LogLater();
  // What "Check for Updates…" does (the outdated notice's 업데이트 확인).
  void CheckForUpdates();
  // The pegboard:status texts of an appcast Sparkle read: given to the judge
  // only when `verified` (its signingValidationStatus is Succeeded).
  void OnAppcast(bool verified, std::vector<std::string> statuses);

  std::unique_ptr<Objects> objects_;
  std::unique_ptr<OutdatedWatch> watch_;
  base::WeakPtrFactory<Updater> weak_factory_{this};
};

}  // namespace pegboard

#endif  // PEGBOARD_UPDATER_UPDATER_H_
