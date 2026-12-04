// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/bookmarks/bar_hooks.h"

#include <algorithm>
#include <memory>

#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/layout_constants.h"
#include "chrome/browser/ui/views/bookmarks/bookmark_bar_view.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "pegboard/bookmarks/bookmark_sets.h"
#include "pegboard/bookmarks/set_selector.h"
#include "ui/views/controls/separator.h"
#include "ui/views/view_utils.h"

namespace pegboard {

namespace {

// The selector's separator: a vertical line like the bar's own, inset from
// the buttons' height.
constexpr int kSeparatorInset = 4;

}  // namespace

BookmarkParentFolder BarFolder(Profile* profile) {
  BookmarkSets* sets = BookmarkSets::Get(profile);
  const bookmarks::BookmarkNode* set = sets ? sets->Selected() : nullptr;
  return set ? BookmarkParentFolder::FromFolderNode(set)
             : BookmarkParentFolder::BookmarkBarFolder();
}

BookmarkParentFolder BarFolder(BrowserWindowInterface* browser) {
  return BarFolder(browser ? browser->GetProfile() : nullptr);
}

bool IsShownSet(Profile* profile, const bookmarks::BookmarkNode* node) {
  BookmarkSets* sets = BookmarkSets::Get(profile);
  return sets && node && sets->Selected() == node;
}

bool AnyPermanent(Profile* profile,
                  const std::vector<raw_ptr<const bookmarks::BookmarkNode,
                                            VectorExperimental>>& selection) {
  return std::ranges::any_of(
      selection, [profile](const bookmarks::BookmarkNode* node) {
        return node->is_permanent_node() || IsShownSet(profile, node);
      });
}

bookmarks::BookmarkNodeId BarNodeId(BrowserWindowInterface* browser) {
  BookmarkSets* sets =
      BookmarkSets::Get(browser ? browser->GetProfile() : nullptr);
  const bookmarks::BookmarkNode* set = sets ? sets->Selected() : nullptr;
  if (!set) {
    return bookmarks::PermanentFolderType::kBookmarkBarNode;
  }
  return set->id();
}

int LayoutBookmarkSetSelector(BookmarkBarView* bar, int x, int y, int height) {
  BookmarkSets* sets = BookmarkSets::Get(
      bar->browser() ? bar->browser()->GetProfile() : nullptr);
  if (!sets) {
    return x;
  }
  SetSelector* selector = nullptr;
  views::Separator* separator = nullptr;
  for (views::View* child : bar->children()) {
    if (auto* found = views::AsViewClass<SetSelector>(child)) {
      selector = found;
    } else if (auto* line = views::AsViewClass<SetSelectorSeparator>(child)) {
      separator = line;
    }
  }
  if (!selector) {
    // Appended (the bar checks the order of its first children), but first
    // in the focus order.
    views::View* first_focusable =
        bar->children().empty() ? nullptr : bar->GetChildrenFocusList().front();
    selector = bar->AddChildView(std::make_unique<SetSelector>(bar, sets));
    separator = bar->AddChildView(std::make_unique<SetSelectorSeparator>());
    if (first_focusable) {
      selector->InsertBeforeInFocusList(first_focusable);
    }
  }
  const int padding =
      GetLayoutConstant(LayoutConstant::kBookmarkBarButtonPadding);
  const int width =
      std::min(selector->GetPreferredSize().width(), SetSelector::kMaxWidth);
  selector->SetBounds(x, y, width, height);
  x += width + padding;
  const int separator_width = separator->GetPreferredSize().width();
  separator->SetBounds(x, y + kSeparatorInset, separator_width,
                       std::max(0, height - 2 * kSeparatorInset));
  return x + separator_width + padding;
}

}  // namespace pegboard
