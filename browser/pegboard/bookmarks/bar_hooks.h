// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_BOOKMARKS_BAR_HOOKS_H_
#define PEGBOARD_BOOKMARKS_BAR_HOOKS_H_

#include <vector>

#include "base/memory/raw_ptr.h"
#include "chrome/browser/bookmarks/bookmark_node_types.h"
#include "chrome/browser/bookmarks/bookmark_parent_folder.h"

class BookmarkBarView;
class BrowserWindowInterface;
class Profile;

namespace bookmarks {
class BookmarkNode;
}  // namespace bookmarks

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

// Whether `node` is the set `profile`'s bookmark bars show now. The bookmark
// context menu treats it like the permanent folder it stands in for: opened
// on the bar's background or overflow, the menu offers no rename, cut, copy,
// move or remove of the set (those go through the selector's dialogs). Never
// true without a shown set.
bool IsShownSet(Profile* profile, const bookmarks::BookmarkNode* node);

// Whether any node of `selection` is permanent or the shown set (the
// context menu's "is any node permanent").
bool AnyPermanent(Profile* profile,
                  const std::vector<raw_ptr<const bookmarks::BookmarkNode,
                                            VectorExperimental>>& selection);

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
