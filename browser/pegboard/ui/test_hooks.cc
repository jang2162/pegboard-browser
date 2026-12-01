// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/ui/test_hooks.h"

#include <memory>
#include <string_view>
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

std::vector<base::TimeDelta> InputAt() {
  std::vector<base::TimeDelta> at;
  std::optional<std::string> spec = Var(kInputAt);
  if (!spec) {
    return at;
  }
  for (std::string_view item : base::SplitStringPiece(
           *spec, ",", base::TRIM_WHITESPACE, base::SPLIT_WANT_NONEMPTY)) {
    int ms = 0;
    if (base::StringToInt(item, &ms) && ms >= 0) {
      at.push_back(base::Milliseconds(ms));
    }
  }
  return at;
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

std::vector<base::TimeDelta> InputAt() {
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

#endif  // BUILDFLAG(PEGBOARD_TEST_HOOKS)

}  // namespace pegboard::test_hooks
