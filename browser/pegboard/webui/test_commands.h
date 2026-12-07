// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_WEBUI_TEST_COMMANDS_H_
#define PEGBOARD_WEBUI_TEST_COMMANDS_H_

namespace pegboard::webui {

// chrome://pegboard's test hooks (builds with pegboard_test_hooks only; empty
// otherwise): with PEGBOARD_TEST_HOOKS and PEGBOARD_TEST_UI_COMMANDS=<file>,
// each new line of the file (a JSON object {id, cmd, ...}) runs and its result
// goes to PEGBOARD_TEST_UI_LOG:
// - open {path}: OpenPegboardUI.
// - eval {expr, gesture}: in the most recently active chrome://pegboard tab
//   (its main frame; with a person's input when gesture).
// - tabs: every tab: url, profile directory, agent, webui.
// - state: the broker (connected, waiting) and whether the menu item is there.
// - menu: what the app menu's "Pegboard 열기" does.
void StartTestCommands();
void StopTestCommands();

}  // namespace pegboard::webui

#endif  // PEGBOARD_WEBUI_TEST_COMMANDS_H_
