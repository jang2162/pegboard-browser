// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_BOOKMARKS_TEST_COMMANDS_BAR_H_
#define PEGBOARD_BOOKMARKS_TEST_COMMANDS_BAR_H_

#include <string>

#include "base/functional/function_ref.h"
#include "base/values.h"

class BookmarkBarView;

// The bar, selector and dialog parts of test_commands.h (test hook builds
// only; test_commands.cc is their one caller).
namespace pegboard::bookmark_sets {

// Adds what a person sees of `bar` to `out`: "selector" (its text, or null
// without one), "focusFirst", "selectorX", "buttons" (the visible bookmark
// buttons' text, left to right), "firstButtonX", "hidden" (how many of the
// shown folder's children have no visible button).
void DescribeBar(BookmarkBarView* bar, base::DictValue& out);

// Runs the "bar.*", "selector.*" and "dialog.*" command `cmd`.
void BarCommand(const base::DictValue& command,
                const std::string& cmd,
                base::DictValue& result,
                base::FunctionRef<void(std::string)> fail);

// The removal invariant's watch (design 5.3): added to every loaded
// profile's bookmark model (after its BookmarkSets), and how many times it
// was broken so far.
void WatchRemovals();
int RemovalViolations();
void StopWatchingRemovals();

// The dialog of the selector shown now (set_dialogs.h), or null.
base::Value DescribeDialog();

}  // namespace pegboard::bookmark_sets

#endif  // PEGBOARD_BOOKMARKS_TEST_COMMANDS_BAR_H_
