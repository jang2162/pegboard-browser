// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_UPDATER_VERSION_UPDATER_DISABLED_H_
#define PEGBOARD_UPDATER_VERSION_UPDATER_DISABLED_H_

#include <memory>

class VersionUpdater;

namespace pegboard {

// The help page's (chrome://settings/help) VersionUpdater on macOS
// (pegboard-about-update.patch): Chromium's own updater is not in the app,
// whose updates come from Sparkle (updater.h), so a check through it could
// only fail ("An error occurred while checking for updates"). This one answers
// every check with DISABLED, which the page shows as no update status at all.
std::unique_ptr<VersionUpdater> CreateDisabledVersionUpdater();

}  // namespace pegboard

#endif  // PEGBOARD_UPDATER_VERSION_UPDATER_DISABLED_H_
