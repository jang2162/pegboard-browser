// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_BOOKMARKS_BAR_HOOKS_H_
#define PEGBOARD_BOOKMARKS_BAR_HOOKS_H_

#include "chrome/browser/bookmarks/bookmark_node_types.h"
#include "chrome/browser/bookmarks/bookmark_parent_folder.h"

class BookmarkBarView;
class BrowserWindowInterface;
class Profile;

// What pegboard-bookmark-sets.patch calls from the bookmark bar
// (bookmark_bar_view.cc) and the bookmark context menu
// (bookmark_context_menu_controller.cc), each in place of "the bookmark bar
// folder" (phase 3-2 design 5.3). With no set shown (no set made yet, the
// default chosen, or a profile without bookmark sets: agent, guest, system)
// each is exactly what the upstream expression was.
namespace pegboard {

// The folder `profile`'s bookmark bars show: the shown set, else
// BookmarkParentFolder::BookmarkBarFolder().
BookmarkParentFolder BarFolder(Profile* profile);
BookmarkParentFolder BarFolder(BrowserWindowInterface* browser);

// BarFolder as a node ID: the shown set's ID, else
// PermanentFolderType::kBookmarkBarNode.
bookmarks::BookmarkNodeId BarNodeId(BrowserWindowInterface* browser);

// At the start of BookmarkBarView::Layout: in a person's profile, lays out
// the set selector and its separator at `x` (making them on the first call)
// and returns the next x; elsewhere returns `x`. The selector observes the
// profile's bookmark sets and redraws its bar when the shown folder may
// change.
int LayoutBookmarkSetSelector(BookmarkBarView* bar, int x, int y, int height);

}  // namespace pegboard

#endif  // PEGBOARD_BOOKMARKS_BAR_HOOKS_H_
