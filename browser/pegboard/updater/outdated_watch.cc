// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/updater/outdated_watch.h"

#include <utility>

#include "base/files/file_util.h"
#include "base/files/important_file_writer.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/path_service.h"
#include "base/strings/stringprintf.h"
#include "base/task/thread_pool.h"
#include "base/values.h"
#include "chrome/common/chrome_paths.h"
#include "components/version_info/version_info.h"
#include "pegboard/ui/daemon_notice.h"
#include "pegboard/ui/outdated_notice.h"
#include "pegboard/ui/test_hooks.h"

namespace pegboard {

namespace {

constexpr base::FilePath::CharType kFileName[] =
    FILE_PATH_LITERAL("Pegboard Update Status");
// The file holds one small JSON object.
constexpr size_t kMaxFile = 16384;
constexpr base::TimeDelta kLateAfter = base::Days(14);
constexpr base::TimeDelta kStaleAfter = base::Days(21);
constexpr base::TimeDelta kSnooze = base::Hours(24);
constexpr base::TimeDelta kEvery = base::Hours(1);
constexpr base::TimeDelta kFutureSlack = base::Days(1);

std::string TimeText(base::Time t) {
  base::Time::Exploded e;
  t.UTCExplode(&e);
  return base::StringPrintf("%04d-%02d-%02dT%02d:%02d:%02dZ", e.year, e.month,
                            e.day_of_month, e.hour, e.minute, e.second);
}

std::optional<std::string> ReadSaved(base::FilePath file) {
  std::string text;
  if (file.empty() || !base::ReadFileToStringWithMaxSize(file, &text, kMaxFile)) {
    return std::nullopt;
  }
  return text;
}

void WriteSaved(base::FilePath file, std::string text) {
  base::ImportantFileWriter::WriteFileAtomically(file, text);
}

const char* KindName(Verdict::Kind kind) {
  switch (kind) {
    case Verdict::kOk:
      return "ok";
    case Verdict::kLate:
      return "late";
    case Verdict::kStale:
      return "stale";
  }
  return "ok";
}

}  // namespace

OutdatedWatch::OutdatedWatch(std::string baseline_json,
                             base::RepeatingClosure check)
    : own_(std::string(version_info::GetVersionNumber())),
      check_(std::move(check)),
      io_(base::ThreadPool::CreateSequencedTaskRunner(
          {base::MayBlock(), base::TaskPriority::BEST_EFFORT,
           base::TaskShutdownBehavior::BLOCK_SHUTDOWN})) {
  base::FilePath dir;
  if (base::PathService::Get(chrome::DIR_USER_DATA, &dir)) {
    file_ = dir.Append(kFileName);
  }
  store_.OfferJson(baseline_json, Now());
  io_->PostTaskAndReplyWithResult(
      FROM_HERE, base::BindOnce(&ReadSaved, file_),
      base::BindOnce(&OutdatedWatch::Loaded, weak_factory_.GetWeakPtr()));
}

OutdatedWatch::~OutdatedWatch() = default;

base::Time OutdatedWatch::Now() const {
  return test_hooks::Now().value_or(base::Time::Now());
}

void OutdatedWatch::Loaded(std::optional<std::string> saved) {
  const base::Time now = Now();
  if (saved) {
    std::optional<base::Value> value =
        base::JSONReader::Read(*saved, base::JSON_PARSE_RFC);
    if (value && value->is_dict()) {
      if (const std::string* status = value->GetDict().FindString("status")) {
        store_.OfferJson(*status, now);
      }
      if (const std::string* closed = value->GetDict().FindString("closedAt")) {
        std::optional<base::Time> t = ParseUtcTime(*closed);
        if (t && *t <= now + kFutureSlack) {
          closed_at_ = *t;
        }
      }
    }
  }
  loaded_ = true;
  // Test hooks builds: statuses "read from the signed feed", in order.
  std::vector<std::string> statuses = std::move(early_);
  for (std::string& line : test_hooks::UpdateStatusLines()) {
    statuses.push_back(std::move(line));
  }
  if (!statuses.empty()) {
    OfferFromSignedFeed(statuses);
  } else {
    Judge();
  }
  hourly_.Start(FROM_HERE, kEvery,
                base::BindRepeating(&OutdatedWatch::Judge,
                                    base::Unretained(this)));
}

void OutdatedWatch::OfferFromSignedFeed(
    const std::vector<std::string>& statuses) {
  if (!loaded_) {
    early_.insert(early_.end(), statuses.begin(), statuses.end());
    return;
  }
  const base::Time now = Now();
  bool changed = false;
  for (const std::string& status : statuses) {
    changed |= store_.OfferJson(status, now);
  }
  if (changed) {
    Save();
  }
  Judge();
}

void OutdatedWatch::Save() {
  if (file_.empty()) {
    return;
  }
  base::DictValue saved;
  if (!store_.current_json().empty()) {
    saved.Set("status", store_.current_json());
  }
  if (closed_at_) {
    saved.Set("closedAt", TimeText(*closed_at_));
  }
  std::optional<std::string> text = base::WriteJson(saved);
  if (text) {
    io_->PostTask(FROM_HERE, base::BindOnce(&WriteSaved, file_, *text));
  }
}

void OutdatedWatch::Judge() {
  const base::Time now = Now();
  base::TimeDelta late_after = kLateAfter;
  base::TimeDelta stale_after = kStaleAfter;
  if (std::optional<std::pair<int, int>> days = test_hooks::OutdatedDays()) {
    late_after = base::Days(days->first);
    stale_after = base::Days(days->second);
  }
  Verdict verdict;
  const std::optional<UpdateStatus>& status = store_.current();
  if (status) {
    verdict = Evaluate(*status, own_, now, late_after, stale_after);
  }
  const bool snoozed = closed_at_ && now < *closed_at_ + kSnooze;
  if (verdict.kind == Verdict::kOk) {
    notice_.reset();
    notice_kind_ = -1;
  } else if (!snoozed && (!notice_ || notice_kind_ != verdict.kind)) {
    notice_kind_ = verdict.kind;
    notice_ = std::make_unique<DaemonNotice>(
        OutdatedNoticeText(verdict.kind == Verdict::kLate, verdict.days,
                           own_.GetString()),
        base::BindOnce(&OutdatedWatch::Closed, weak_factory_.GetWeakPtr(),
                       true),
        base::BindOnce(&OutdatedWatch::Closed, weak_factory_.GetWeakPtr(),
                       false));
  }
  if (test_hooks::Enabled()) {
    test_hooks::LogDialog(
        base::DictValue()
            .Set("kind", "outdated")
            .Set("state", status ? KindName(verdict.kind) : "none")
            .Set("days", verdict.days)
            .Set("shown", notice_ != nullptr)
            .Set("snoozed", snoozed)
            .Set("signedAt", status ? TimeText(status->signed_at) : ""));
  }
}

void OutdatedWatch::Closed(bool checked) {
  // The notice closed (its button); it goes in a task of its own.
  base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(
      FROM_HERE, std::move(notice_));
  notice_kind_ = -1;
  closed_at_ = Now();
  Save();
  if (checked && check_) {
    check_.Run();
  }
}

}  // namespace pegboard
