// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_UPDATER_UPDATE_STATUS_H_
#define PEGBOARD_UPDATER_UPDATE_STATUS_H_

#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "base/time/time.h"
#include "base/version.h"

namespace pegboard {

// How far ahead of the clock a signedAt (or a saved time) may be and still
// count: clocks differ a little.
inline constexpr base::TimeDelta kFutureSlack = base::Days(1);

// The upstream status the signed appcast carries in every item
// (pegboard:status) and the app's Info.plist carries from when it was packaged
// (PegboardUpdateStatus), phase 3d design 5.8:
//   {"signedAt":"2026-12-02T03:00:00Z","upstream":[["156.0.8078.129",
//    "2026-12-01T19:43:48Z"],...]}
// Only this form is accepted: exactly those two keys, a UTC time
// YYYY-MM-DDTHH:MM:SSZ, 1 to 20 upstream releases of a four-number version
// (no leading zeros) and a UTC time no later than signedAt. Nothing depends on
// the releases' order.
struct UpdateStatus {
  UpdateStatus();
  UpdateStatus(const UpdateStatus&);
  UpdateStatus& operator=(const UpdateStatus&);
  ~UpdateStatus();

  base::Time signed_at;
  // As in the status (newest first).
  std::vector<std::pair<base::Version, base::Time>> upstream;

  // The status in `json`, or nullopt when it does not have the form above.
  static std::optional<UpdateStatus> Parse(std::string_view json);
};

// A UTC time YYYY-MM-DDTHH:MM:SSZ (only that form), or nullopt.
std::optional<base::Time> ParseUtcTime(std::string_view text);

struct Verdict {
  enum Kind { kOk, kLate, kStale };
  Kind kind = kOk;
  // Late: days since the oldest upstream release newer than this app came out.
  // Stale: days since the status was signed. Ok: 0.
  int days = 0;
};

// Late: an upstream release newer than `own` came out more than `late_after`
// ago (counted from the oldest such release). Stale: the status was signed
// more than `stale_after` ago. Late comes first.
Verdict Evaluate(const UpdateStatus& status,
                 const base::Version& own,
                 base::Time now,
                 base::TimeDelta late_after,
                 base::TimeDelta stale_after);

// The newest status the app has seen: the one in its Info.plist, the one it
// saved, and the ones it read from signed feeds. A status replaces the current
// one only when it was signed later; one signed more than `slack` after `now`
// is dropped (a feed cannot move the judgement forward or back by its clock).
//
// The upstream releases of every status it took (and of the baseline) stay
// known for good: lateness is judged over all of them, so a later status that
// leaves a release out (a forged saved file, say) cannot hide it.
class UpdateStatusStore {
 public:
  UpdateStatusStore();
  ~UpdateStatusStore();

  // Parses `json` and takes it when it is newer (see above). False for a
  // status not in its form, or not newer.
  bool OfferJson(std::string_view json,
                 base::Time now,
                 base::TimeDelta slack = kFutureSlack);

  const std::optional<UpdateStatus>& current() const { return current_; }
  // The current status's text (as it was offered), for saving.
  const std::string& current_json() const { return current_json_; }
  // What is judged: the current status's signedAt with every upstream release
  // taken so far (earliest time seen for each version). Nullopt without one.
  std::optional<UpdateStatus> ForJudging() const;

 private:
  bool Offer(const UpdateStatus& status, base::Time now, base::TimeDelta slack);

  std::optional<UpdateStatus> current_;
  std::string current_json_;
  std::map<base::Version, base::Time> known_;
};

}  // namespace pegboard

#endif  // PEGBOARD_UPDATER_UPDATE_STATUS_H_
