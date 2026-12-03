// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/bookmarks/test_commands_bar.h"

#include <string_view>

#include "base/strings/utf_string_conversions.h"
#include "chrome/browser/bookmarks/bookmark_merged_surface_service.h"
#include "chrome/browser/bookmarks/bookmark_merged_surface_service_factory.h"
#include "chrome/browser/bookmarks/bookmark_parent_folder.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/views/bookmarks/bookmark_bar_view.h"
#include "ui/views/controls/button/label_button.h"
#include "ui/views/view.h"

namespace pegboard::bookmark_sets {

namespace {

bool IsBookmarkButton(const views::View* view) {
  const std::string_view name = view->GetClassName();
  return name == "BookmarkButton" || name == "BookmarkFolderButton";
}

}  // namespace

void DescribeBar(BookmarkBarView* bar, base::DictValue& out) {
  out.Set("bar", true);
  out.Set("selector", base::Value());
  base::ListValue buttons;
  int first_x = -1;
  size_t visible = 0;
  for (views::View* child : bar->children()) {
    if (!IsBookmarkButton(child) || !child->GetVisible()) {
      continue;
    }
    ++visible;
    if (first_x < 0 || child->x() < first_x) {
      first_x = child->x();
    }
    buttons.Append(
        base::UTF16ToUTF8(static_cast<views::LabelButton*>(child)->GetText()));
  }
  out.Set("buttons", std::move(buttons));
  out.Set("firstButtonX", first_x);
  BookmarkMergedSurfaceService* service =
      BookmarkMergedSurfaceServiceFactory::GetForProfile(
          bar->browser()->GetProfile());
  const size_t count =
      service && service->loaded()
          ? service->GetChildrenCount(BookmarkParentFolder::BookmarkBarFolder())
          : 0u;
  out.Set("hidden", static_cast<int>(count > visible ? count - visible : 0));
}

void BarCommand(const base::DictValue& command,
                const std::string& cmd,
                base::DictValue& result,
                base::FunctionRef<void(std::string)> fail) {
  fail("unknown command");
}

}  // namespace pegboard::bookmark_sets
