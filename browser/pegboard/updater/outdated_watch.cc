// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/updater/outdated_watch.h"

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

#include <utility>

#include "base/files/file_util.h"
#include "base/files/scoped_file.h"
#include "base/posix/eintr_wrapper.h"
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

std::string TimeText(base::Time t) {
  base::Time::Exploded e;
  t.UTCExplode(&e);
  return base::StringPrintf("%04d-%02d-%02dT%02d:%02d:%02dZ", e.year, e.month,
                            e.day_of_month, e.hour, e.minute, e.second);
}

// The saved file's text: a regular file of at most kMaxFile bytes only. Opened
// without blocking (a FIFO or device put there must not hold the read).
std::optional<std::string> ReadSaved(base::FilePath file) {
  if (file.empty()) {
    return std::nullopt;
  }
  base::ScopedFD fd(HANDLE_EINTR(
      open(file.value().c_str(), O_RDONLY | O_NONBLOCK | O_NOFOLLOW | O_CLOEXEC)));
  struct stat info;
  if (!fd.is_valid() || fstat(fd.get(), &info) != 0 || !S_ISREG(info.st_mode) ||
      info.st_size < 0 || static_cast<size_t>(info.st_size) > kMaxFile) {
    return std::nullopt;
  }
  std::string text(static_cast<size_t>(info.st_size), '\0');
  if (!text.empty() && !base::ReadFromFD(fd.get(), text)) {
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
      read_io_(base::ThreadPool::CreateSequencedTaskRunner(
          {base::MayBlock(), base::TaskPriority::USER_VISIBLE,
           base::TaskShutdownBehavior::SKIP_ON_SHUTDOWN})),
      write_io_(base::ThreadPool::CreateSequencedTaskRunner(
          {base::MayBlock(), base::TaskPriority::BEST_EFFORT,
           base::TaskShutdownBehavior::BLOCK_SHUTDOWN})) {
  base::FilePath dir;
  if (base::PathService::Get(chrome::DIR_USER_DATA, &dir)) {
    file_ = dir.Append(kFileName);
  }
  store_.OfferJson(baseline_json, Now());
  // Judged from the baseline at once, and every hour, whatever becomes of the
  // saved file's read.
  Judge();
  hourly_.Start(FROM_HERE, kEvery,
                base::BindRepeating(&OutdatedWatch::Judge,
                                    base::Unretained(this)));
  read_io_->PostTaskAndReplyWithResult(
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
      // The saved status counts only up to now (no slack: whatever wrote the
      // file has the same clock); one ahead of it is kept, not judged with.
      if (const std::string* status = value->GetDict().FindString("status")) {
        if (!store_.OfferJson(*status, now, base::TimeDelta())) {
          std::optional<UpdateStatus> parsed = UpdateStatus::Parse(*status);
          if (parsed && parsed->signed_at > now) {
            kept_status_ = *status;
          }
        }
      }
      if (const std::string* closed = value->GetDict().FindString("closedAt")) {
        std::optional<base::Time> t = ParseUtcTime(*closed);
        if (t && *t <= now) {
          closed_at_ = *t;
        } else if (t) {
          kept_closed_at_ = *closed;
        }
      }
    }
  }
  loaded_ = true;
  std::vector<std::string> statuses = std::move(early_);
  if (!statuses.empty()) {
    OfferFromSignedFeed(statuses);
  } else {
    Judge();
  }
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
  // A status kept from before a clock went back stays until a later one
  // replaces it.
  std::string status = store_.current_json();
  if (!kept_status_.empty()) {
    std::optional<UpdateStatus> kept = UpdateStatus::Parse(kept_status_);
    if (kept && (!store_.current() || kept->signed_at > store_.current()->signed_at)) {
      status = kept_status_;
    }
  }
  if (!status.empty()) {
    saved.Set("status", status);
  }
  if (closed_at_) {
    saved.Set("closedAt", TimeText(*closed_at_));
  } else if (!kept_closed_at_.empty()) {
    saved.Set("closedAt", kept_closed_at_);
  }
  std::optional<std::string> text = base::WriteJson(saved);
  if (text) {
    write_io_->PostTask(FROM_HERE, base::BindOnce(&WriteSaved, file_, *text));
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
  // Every upstream release taken so far, with the current signedAt; nothing
  // ahead of the clock (it went back) is judged with.
  std::optional<UpdateStatus> status = store_.ForJudging();
  if (status && status->signed_at > now + kFutureSlack) {
    status.reset();
  }
  if (status) {
    verdict = Evaluate(*status, own_, now, late_after, stale_after);
  }
  const bool snoozed =
      closed_at_ && *closed_at_ <= now && now < *closed_at_ + kSnooze;
  if (verdict.kind == Verdict::kOk || snoozed) {
    // (Snoozed: a notice shown from the baseline before the saved closedAt was
    // read goes too.)
    notice_.reset();
    notice_kind_ = -1;
    notice_days_ = -1;
  } else if (!snoozed && (!notice_ || notice_kind_ != verdict.kind ||
                          notice_days_ != verdict.days)) {
    // A new verdict, or the same one a day on (its words name the days).
    notice_kind_ = verdict.kind;
    notice_days_ = verdict.days;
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
            .Set("loaded", loaded_)
            .Set("signedAt", status ? TimeText(status->signed_at) : ""));
  }
}

void OutdatedWatch::Closed(bool checked) {
  // The notice closed (its button); it goes in a task of its own.
  base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(
      FROM_HERE, std::move(notice_));
  notice_kind_ = -1;
  notice_days_ = -1;
  closed_at_ = Now();
  kept_closed_at_.clear();
  Save();
  if (checked && check_) {
    check_.Run();
  }
}

}  // namespace pegboard
