// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/updater/version_updater_disabled.h"

#include <string>

#include "chrome/browser/ui/webui/help/version_updater.h"

namespace pegboard {

namespace {

class DisabledVersionUpdater : public VersionUpdater {
 public:
  DisabledVersionUpdater() = default;
  DisabledVersionUpdater(const DisabledVersionUpdater&) = delete;
  DisabledVersionUpdater& operator=(const DisabledVersionUpdater&) = delete;
  ~DisabledVersionUpdater() override = default;

  // VersionUpdater:
  void CheckForUpdate(StatusCallback status_callback,
                      PromoteCallback promote_callback) override {
    status_callback.Run(DISABLED, /*progress=*/0, /*rollback=*/false,
                        /*powerwash=*/false, std::string(),
                        /*update_size=*/0, std::u16string());
  }
  void PromoteUpdater() override {}
};

}  // namespace

std::unique_ptr<VersionUpdater> CreateDisabledVersionUpdater() {
  return std::make_unique<DisabledVersionUpdater>();
}

}  // namespace pegboard
