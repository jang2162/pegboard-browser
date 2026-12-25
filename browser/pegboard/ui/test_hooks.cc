// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/ui/test_hooks.h"

#include <memory>
#include <string_view>
#include <utility>
#include <vector>

#include "base/environment.h"
#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "base/json/json_writer.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_split.h"
#include "base/strings/cstring_view.h"
#include "base/threading/thread_restrictions.h"
#include "pegboard/ui/buildflags.h"

namespace pegboard::test_hooks {

namespace {

constexpr base::TimeDelta kDefaultAnswerAfter = base::Milliseconds(1700);

}  // namespace

#if BUILDFLAG(PEGBOARD_TEST_HOOKS)

namespace {

constexpr char kHooks[] = "PEGBOARD_TEST_HOOKS";
constexpr char kLog[] = "PEGBOARD_TEST_DIALOG_LOG";
constexpr char kAnswer[] = "PEGBOARD_TEST_DIALOG_ANSWER";
constexpr char kAnswerAfter[] = "PEGBOARD_TEST_DIALOG_ANSWER_AFTER_MS";
constexpr char kInputAt[] = "PEGBOARD_TEST_DIALOG_INPUT_AT_MS";
constexpr char kUpdater[] = "PEGBOARD_TEST_UPDATER";
constexpr char kUpdaterLog[] = "PEGBOARD_TEST_UPDATER_LOG";
constexpr char kUpdaterRelaunch[] = "PEGBOARD_TEST_UPDATER_RELAUNCH";
constexpr char kUpdaterChoose[] = "PEGBOARD_TEST_UPDATER_CHOOSE";
constexpr char kUpdateStatus[] = "PEGBOARD_TEST_UPDATE_STATUS";
constexpr char kNow[] = "PEGBOARD_TEST_NOW";
constexpr char kOutdatedDays[] = "PEGBOARD_TEST_OUTDATED_DAYS";
constexpr char kBookmarkCommands[] = "PEGBOARD_TEST_BOOKMARK_COMMANDS";
constexpr char kBookmarkLog[] = "PEGBOARD_TEST_BOOKMARK_LOG";
constexpr char kUiCommands[] = "PEGBOARD_TEST_UI_COMMANDS";
constexpr char kUiLog[] = "PEGBOARD_TEST_UI_LOG";

// The value of the test variable `name`, only with test hooks on.
std::optional<std::string> Var(base::cstring_view name) {
  if (!Enabled()) {
    return std::nullopt;
  }
  return base::Environment::Create()->GetVar(name);
}

// Appends `entry` as one JSON line to the file the test variable `log` names.
void AppendJsonLine(base::cstring_view log, const base::DictValue& entry) {
  std::optional<std::string> path = Var(log);
  if (!path || path->empty()) {
    return;
  }
  std::optional<std::string> line = base::WriteJson(entry);
  if (!line) {
    return;
  }
  line->push_back('\n');
  // Written before what the line reports goes on (a dialog's answer goes
  // out), so a test that sees it happen finds the line. Test runs only.
  base::ScopedAllowBlockingForTesting allow_blocking;
  const base::FilePath file(*path);
  // AppendToFile does not make the file.
  if (!base::PathExists(file)) {
    base::WriteFile(file, *line);
    return;
  }
  base::AppendToFile(file, *line);
}

}  // namespace

bool Enabled() {
  return base::Environment::Create()->HasVar(kHooks);
}

void LogDialog(const base::DictValue& entry) {
  AppendJsonLine(kLog, entry);
}

std::optional<std::string> AnswerFor(const std::string& session_name) {
  std::optional<std::string> spec = Var(kAnswer);
  if (!spec) {
    return std::nullopt;
  }
  std::optional<std::string> any;
  for (std::string_view item : base::SplitStringPiece(
           *spec, ",", base::TRIM_WHITESPACE, base::SPLIT_WANT_NONEMPTY)) {
    const size_t eq = item.rfind('=');
    if (eq == std::string_view::npos) {
      continue;
    }
    const std::string_view name = item.substr(0, eq);
    const std::string answer(item.substr(eq + 1));
    if (name == session_name) {
      return answer;
    }
    if (name == "*" && !any) {
      any = answer;
    }
  }
  return any;
}

base::TimeDelta AnswerAfter() {
  std::optional<std::string> ms = Var(kAnswerAfter);
  int value = 0;
  if (!ms || !base::StringToInt(*ms, &value) || value < 0) {
    return kDefaultAnswerAfter;
  }
  return base::Milliseconds(value);
}

std::vector<Click> InputAt() {
  std::vector<Click> clicks;
  std::optional<std::string> spec = Var(kInputAt);
  if (!spec) {
    return clicks;
  }
  for (std::string_view item : base::SplitStringPiece(
           *spec, ",", base::TRIM_WHITESPACE, base::SPLIT_WANT_NONEMPTY)) {
    Click click;
    click.button = "approve";
    if (const size_t colon = item.find(':'); colon != std::string_view::npos) {
      click.button = std::string(item.substr(0, colon));
      item.remove_prefix(colon + 1);
    }
    const size_t dash = item.find('-');
    const std::string_view press = item.substr(0, dash);
    const std::string_view release =
        dash == std::string_view::npos ? press : item.substr(dash + 1);
    int press_ms = 0;
    int release_ms = 0;
    if (base::StringToInt(press, &press_ms) &&
        base::StringToInt(release, &release_ms) && press_ms >= 0 &&
        release_ms >= press_ms) {
      click.press = base::Milliseconds(press_ms);
      click.release = base::Milliseconds(release_ms);
      clicks.push_back(std::move(click));
    }
  }
  return clicks;
}

bool UpdaterForced() {
  return Var(kUpdater) == "1";
}

void LogUpdater(const base::DictValue& entry) {
  AppendJsonLine(kUpdaterLog, entry);
}

bool UpdaterRelaunch() {
  return Var(kUpdaterRelaunch) == "1";
}

std::optional<std::string> UpdaterChoose() {
  return Var(kUpdaterChoose);
}

std::vector<std::string> UpdateStatusLines() {
  std::optional<std::string> path = Var(kUpdateStatus);
  std::string text;
  if (!path || path->empty()) {
    return {};
  }
  base::ScopedAllowBlockingForTesting allow_blocking;
  if (!base::ReadFileToString(base::FilePath(*path), &text)) {
    return {};
  }
  return base::SplitString(text, "\n", base::TRIM_WHITESPACE,
                           base::SPLIT_WANT_NONEMPTY);
}

std::optional<base::Time> Now() {
  std::optional<std::string> value = Var(kNow);
  base::Time t;
  if (!value || !base::Time::FromUTCString(value->c_str(), &t)) {
    return std::nullopt;
  }
  return t;
}

std::optional<std::pair<int, int>> OutdatedDays() {
  std::optional<std::string> value = Var(kOutdatedDays);
  if (!value) {
    return std::nullopt;
  }
  std::vector<std::string_view> parts = base::SplitStringPiece(
      *value, ",", base::TRIM_WHITESPACE, base::SPLIT_WANT_NONEMPTY);
  int late = 0;
  int stale = 0;
  if (parts.size() != 2 || !base::StringToInt(parts[0], &late) ||
      !base::StringToInt(parts[1], &stale) || late < 0 || stale < 0) {
    return std::nullopt;
  }
  return std::make_pair(late, stale);
}

std::optional<base::FilePath> BookmarkCommandsFile() {
  std::optional<std::string> path = Var(kBookmarkCommands);
  if (!path || path->empty()) {
    return std::nullopt;
  }
  return base::FilePath(*path);
}

void LogBookmark(const base::DictValue& entry) {
  AppendJsonLine(kBookmarkLog, entry);
}

std::optional<base::FilePath> UiCommandsFile() {
  std::optional<std::string> path = Var(kUiCommands);
  if (!path || path->empty()) {
    return std::nullopt;
  }
  return base::FilePath(*path);
}

void LogUi(const base::DictValue& entry) {
  AppendJsonLine(kUiLog, entry);
}

#else  // BUILDFLAG(PEGBOARD_TEST_HOOKS)

// A build without test hooks (the release build): no hook's name and no
// environment read is compiled in; each hook is off.

bool Enabled() {
  return false;
}

void LogDialog(const base::DictValue& entry) {}

std::optional<std::string> AnswerFor(const std::string& session_name) {
  return std::nullopt;
}

base::TimeDelta AnswerAfter() {
  return kDefaultAnswerAfter;
}

std::vector<Click> InputAt() {
  return {};
}

bool UpdaterForced() {
  return false;
}

void LogUpdater(const base::DictValue& entry) {}

bool UpdaterRelaunch() {
  return false;
}

std::optional<std::string> UpdaterChoose() {
  return std::nullopt;
}

std::vector<std::string> UpdateStatusLines() {
  return {};
}

std::optional<base::Time> Now() {
  return std::nullopt;
}

std::optional<std::pair<int, int>> OutdatedDays() {
  return std::nullopt;
}

std::optional<base::FilePath> BookmarkCommandsFile() {
  return std::nullopt;
}

void LogBookmark(const base::DictValue& entry) {}

std::optional<base::FilePath> UiCommandsFile() {
  return std::nullopt;
}

void LogUi(const base::DictValue& entry) {}

#endif  // BUILDFLAG(PEGBOARD_TEST_HOOKS)

}  // namespace pegboard::test_hooks
