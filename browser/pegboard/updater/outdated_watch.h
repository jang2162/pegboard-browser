// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_UPDATER_OUTDATED_WATCH_H_
#define PEGBOARD_UPDATER_OUTDATED_WATCH_H_

#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "base/files/file_path.h"
#include "base/functional/callback.h"
#include "base/memory/weak_ptr.h"
#include "base/task/sequenced_task_runner.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "base/version.h"
#include "pegboard/updater/update_status.h"

namespace pegboard {

class DaemonNotice;

// The outdated-version notice's judge (phase 3d design 5.8, D17-D19). The
// updater owns it, so there is none where the updater does not start.
//
// What it judges from: the newest of the Info.plist's PegboardUpdateStatus
// (the baseline), the status it saved, and the statuses of signed feeds
// (UpdateStatusStore: only a later signedAt counts). It judges at the start,
// after a feed was read, and every hour; late (an upstream security release
// this Chromium lacks came out more than 14 days ago) or stale (the status is
// more than 21 days old) shows the notice, unless the person closed it less
// than 24 hours ago; ok closes it.
//
// It keeps the status and when the notice was closed in the user data
// directory's "Pegboard Update Status" file (not a preference: nothing a page,
// an agent or the DevTools protocol can set; a status read back from it is
// checked again and still has to be the newest).
class OutdatedWatch {
 public:
  // `baseline_json`: the Info.plist's status (may be empty). `check` runs
  // when the notice's 업데이트 확인 is pressed.
  OutdatedWatch(std::string baseline_json, base::RepeatingClosure check);
  OutdatedWatch(const OutdatedWatch&) = delete;
  OutdatedWatch& operator=(const OutdatedWatch&) = delete;
  ~OutdatedWatch();

  // The pegboard:status texts of a feed whose signature Sparkle verified.
  void OfferFromSignedFeed(const std::vector<std::string>& statuses);

 private:
  void Loaded(std::optional<std::string> saved);
  void Judge();
  void Save();
  void Closed(bool checked);
  base::Time Now() const;

  const base::Version own_;
  base::RepeatingClosure check_;
  base::FilePath file_;
  scoped_refptr<base::SequencedTaskRunner> io_;
  UpdateStatusStore store_;
  std::optional<base::Time> closed_at_;
  bool loaded_ = false;
  // Statuses that came before the saved file was read.
  std::vector<std::string> early_;
  std::unique_ptr<DaemonNotice> notice_;
  int notice_kind_ = -1;
  base::RepeatingTimer hourly_;
  base::WeakPtrFactory<OutdatedWatch> weak_factory_{this};
};

}  // namespace pegboard

#endif  // PEGBOARD_UPDATER_OUTDATED_WATCH_H_
