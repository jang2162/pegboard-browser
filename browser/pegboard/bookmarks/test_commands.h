// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_BOOKMARKS_TEST_COMMANDS_H_
#define PEGBOARD_BOOKMARKS_TEST_COMMANDS_H_

// The bookmark sets' browser-side test hook (phase 3-2 design 5.6): with test
// hooks on and PEGBOARD_TEST_BOOKMARK_COMMANDS=<file>, the browser reads that
// file every 200 ms and runs each new line (one JSON command with an "id") in
// order, through the same functions the bookmark manager, the bar and the
// selector use; after each (and after the bars are laid out) it appends one
// line to PEGBOARD_TEST_BOOKMARK_LOG: {"id", "ok", "error"?, "result"?,
// "state"}. A build without test hooks has none of this (both functions do
// nothing).
namespace pegboard::bookmark_sets {

// From MainParts::PostBrowserStart.
void StartTestCommands();
// From MainParts::PostMainMessageLoopRun.
void StopTestCommands();

}  // namespace pegboard::bookmark_sets

#endif  // PEGBOARD_BOOKMARKS_TEST_COMMANDS_H_
