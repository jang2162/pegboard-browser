// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_UI_TEST_HOOKS_H_
#define PEGBOARD_UI_TEST_HOOKS_H_

#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/files/file_path.h"
#include "base/time/time.h"
#include "base/values.h"

// Test hooks of the browser's own windows and of its updater, read from the browser's own
// environment. They exist only in a build with the GN argument
// pegboard_test_hooks = true (test_hooks.gni; development and test builds),
// and even there every one needs PEGBOARD_TEST_HOOKS in that environment: a
// product launch (Dock, open) has no such variable. Otherwise each function
// here does nothing (Enabled() false, the rest empty). Nothing here answers for a
// person on its own: an answer hook presses a dialog's button through the
// same function a click runs, so the dialog's own rules (its 1 s lock) hold.
namespace pegboard::test_hooks {

// PEGBOARD_TEST_HOOKS is set in the browser's environment.
bool Enabled();

// Appends `entry` as one JSON line to the file PEGBOARD_TEST_DIALOG_LOG names.
void LogDialog(const base::DictValue& entry);

// The answer PEGBOARD_TEST_DIALOG_ANSWER gives a dialog of the session named
// `session_name`: a comma-separated list of "<session name>=<answer>", where
// "*" stands for any other name and an answer is "approve", "deny",
// "allowForSession" or "none" (press nothing). The first entry for the name
// counts, else the first "*". Nothing when no entry fits. (An account change's
// dialog has no session: its sentence stands for the name.)
std::optional<std::string> AnswerFor(const std::string& session_name);

// When the answer hook presses, after the dialog is shown:
// PEGBOARD_TEST_DIALOG_ANSWER_AFTER_MS, by default 1700 ms (just after the
// dialog's lock: 1 s, then 500 ms after its buttons are enabled).
base::TimeDelta AnswerAfter();

// The clicks that come to a dialog, as a person's would:
// PEGBOARD_TEST_DIALOG_INPUT_AT_MS, a comma-separated list of
// "[<button>:]<press>[-<release>]" in milliseconds after the dialog is shown.
// The button is "approve" (the default), "deny" or "allowForSession"; without
// a release the press ends at once.
struct Click {
  std::string button;
  base::TimeDelta press;
  base::TimeDelta release;
};
std::vector<Click> InputAt();

// The updater's hooks (//pegboard/updater/updater.h).
// PEGBOARD_TEST_UPDATER=1: the updater starts even with --user-data-dir (a
// test launch has one), so a test sees it start.
bool UpdaterForced();

// Appends `entry` as one JSON line to the file PEGBOARD_TEST_UPDATER_LOG names.
void LogUpdater(const base::DictValue& entry);

// PEGBOARD_TEST_UPDATER_RELAUNCH=1: once started, the updater runs its
// delegate's relaunch handler (what Sparkle calls before it relaunches the
// app after an update).
bool UpdaterRelaunch();

// PEGBOARD_TEST_UPDATER_CHOOSE=<stable|canary>: once started, the updater
// presses that item of its channel menu (the item's own action, as a click).
std::optional<std::string> UpdaterChoose();

// The outdated-version notice's hooks (//pegboard/updater/update_status.h).
// PEGBOARD_TEST_UPDATE_STATUS=<file>: once the updater started, each line of
// that file is taken as a status read from the signed feed, in order.
std::vector<std::string> UpdateStatusLines();

// PEGBOARD_TEST_NOW=<YYYY-MM-DDTHH:MM:SSZ>: the time the judgement uses.
std::optional<base::Time> Now();

// PEGBOARD_TEST_OUTDATED_DAYS=<W>,<S>: the days after which a missing upstream
// release (W) and an old feed status (S) count.
std::optional<std::pair<int, int>> OutdatedDays();

// The bookmark sets' hooks (//pegboard/bookmarks/test_commands.h).
// PEGBOARD_TEST_BOOKMARK_COMMANDS=<file>: the browser reads that file again
// and again and runs each new line as one command.
std::optional<base::FilePath> BookmarkCommandsFile();

// Appends `entry` as one JSON line to the file PEGBOARD_TEST_BOOKMARK_LOG
// names (each command's result).
void LogBookmark(const base::DictValue& entry);

// chrome://pegboard's test commands (3-3): PEGBOARD_TEST_UI_COMMANDS names a
// file of JSON lines (//pegboard/webui/test_commands), PEGBOARD_TEST_UI_LOG the
// file their results go to.
std::optional<base::FilePath> UiCommandsFile();

void LogUi(const base::DictValue& entry);

}  // namespace pegboard::test_hooks

#endif  // PEGBOARD_UI_TEST_HOOKS_H_
