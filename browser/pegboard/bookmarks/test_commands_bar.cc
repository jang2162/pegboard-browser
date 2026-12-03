// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/bookmarks/test_commands_bar.h"

#include <string_view>
#include <vector>

#include "base/memory/raw_ptr.h"
#include "base/strings/utf_string_conversions.h"
#include "base/uuid.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/bookmarks/bookmark_merged_surface_service.h"
#include "chrome/browser/bookmarks/bookmark_merged_surface_service_factory.h"
#include "chrome/browser/bookmarks/bookmark_model_factory.h"
#include "chrome/browser/bookmarks/bookmark_parent_folder.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/bookmarks/bookmark_context_menu_controller.h"
#include "chrome/browser/ui/bookmarks/bookmark_stats.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "chrome/browser/ui/views/bookmarks/bookmark_bar_view.h"
#include "chrome/browser/ui/views/frame/browser_view.h"
#include "components/bookmarks/browser/bookmark_model.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "pegboard/bookmarks/bar_hooks.h"
#include "pegboard/bookmarks/set_dialogs.h"
#include "pegboard/bookmarks/set_selector.h"
#include "pegboard/common/agent_profile.h"
#include "ui/base/models/menu_model.h"
#include "ui/menus/simple_menu_model.h"
#include "ui/views/controls/button/label_button.h"
#include "ui/views/controls/menu/menu_controller.h"
#include "ui/views/controls/menu/menu_item_view.h"
#include "ui/views/controls/menu/submenu_view.h"
#include "ui/views/view.h"
#include "ui/views/view_utils.h"

namespace pegboard::bookmark_sets {

namespace {

using bookmarks::BookmarkModel;
using bookmarks::BookmarkNode;

bool IsBookmarkButton(const views::View* view) {
  const std::string_view name = view->GetClassName();
  return name == "BookmarkButton" || name == "BookmarkFolderButton";
}

SetSelector* SelectorOf(BookmarkBarView* bar) {
  for (views::View* child : bar->children()) {
    if (auto* selector = views::AsViewClass<SetSelector>(child)) {
      return selector;
    }
  }
  return nullptr;
}

// The most recent normal, not incognito window of a person's profile (or of
// the profile `dir`), with its bar.
BrowserWindowInterface* Window(const std::string* dir) {
  BrowserWindowInterface* found = nullptr;
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
      [&](BrowserWindowInterface* browser) {
        Profile* profile = browser->GetProfile();
        if (browser->GetType() != BrowserWindowInterface::TYPE_NORMAL ||
            profile->IsOffTheRecord()) {
          return true;
        }
        const std::string name = profile->GetBaseName().AsUTF8Unsafe();
        if (dir ? name == *dir : !IsAgentDirectoryName(name)) {
          found = browser;
          return false;
        }
        return true;
      });
  return found;
}

BookmarkBarView* BarOf(BrowserWindowInterface* browser) {
  BrowserView* view =
      browser ? BrowserView::GetBrowserViewForBrowser(browser) : nullptr;
  return view ? view->bookmark_bar() : nullptr;
}

// The titles of the open menu's items, then closes it.
base::ListValue MenuItemsAndClose(BookmarkBarView* bar) {
  base::ListValue items;
  if (views::MenuItemView* menu = bar->GetMenu()) {
    if (menu->HasSubmenu()) {
      for (views::MenuItemView* item : menu->GetSubmenu()->GetMenuItems()) {
        items.Append(base::UTF16ToUTF8(item->title()));
      }
    }
  }
  if (views::MenuController* controller =
          views::MenuController::GetActiveInstance()) {
    controller->Cancel(views::MenuController::ExitType::kAll,
                       /*disable_animation=*/true);
  }
  return items;
}

// The "selector.*" and "dialog.*" commands: the selector's menu as it would
// open, an item run as its click does, and the dialog shown now.
void SelectorCommand(const base::DictValue& command,
                     const std::string& cmd,
                     SetSelector* selector,
                     base::DictValue& result,
                     base::FunctionRef<void(std::string)> fail) {
  if (cmd.starts_with("dialog.")) {
    SetDialog* dialog = SetDialog::CurrentForTesting();
    if (!dialog) {
      fail("no dialog");
      return;
    }
    if (cmd == "dialog.type") {
      const std::string* text = command.FindString("text");
      if (!text) {
        fail("missing text");
        return;
      }
      dialog->TypeForTesting(base::UTF8ToUTF16(*text));
      return;
    }
    if (cmd == "dialog.press") {
      const std::string* button = command.FindString("button");
      if (!button || !dialog->PressForTesting(*button)) {
        fail("not pressed");
      }
      return;
    }
    fail("unknown command");
    return;
  }
  if (!selector) {
    fail("no selector");
    return;
  }
  std::unique_ptr<ui::SimpleMenuModel> model = selector->BuildMenuModel();
  if (cmd == "selector.menu") {
    base::ListValue items;
    for (size_t i = 0; i < model->GetItemCount(); ++i) {
      base::DictValue item;
      if (model->GetTypeAt(i) == ui::MenuModel::TYPE_SEPARATOR) {
        item.Set("separator", true);
      } else {
        item.Set("label", base::UTF16ToUTF8(model->GetLabelAt(i)));
        item.Set("enabled", model->IsEnabledAt(i));
        item.Set("checked", model->IsItemCheckedAt(i));
      }
      items.Append(std::move(item));
    }
    result.Set("items", std::move(items));
    return;
  }
  if (cmd == "selector.press") {
    const std::string* label = command.FindString("item");
    if (!label) {
      fail("missing item");
      return;
    }
    for (size_t i = 0; i < model->GetItemCount(); ++i) {
      if (model->GetTypeAt(i) != ui::MenuModel::TYPE_SEPARATOR &&
          base::UTF16ToUTF8(model->GetLabelAt(i)) == *label) {
        // A disabled item does nothing when clicked.
        result.Set("enabled", model->IsEnabledAt(i));
        if (model->IsEnabledAt(i)) {
          model->ActivatedAt(i);
        }
        return;
      }
    }
    fail("no item " + *label);
    return;
  }
  fail("unknown command");
}

}  // namespace

void DescribeBar(BookmarkBarView* bar, base::DictValue& out) {
  out.Set("bar", true);
  SetSelector* selector = SelectorOf(bar);
  int leftmost_other = -1;
  base::ListValue buttons;
  int first_x = -1;
  size_t visible = 0;
  for (views::View* child : bar->children()) {
    if (!child->GetVisible() || child == selector ||
        views::IsViewClass<SetSelectorSeparator>(child)) {
      continue;
    }
    if (leftmost_other < 0 || child->x() < leftmost_other) {
      leftmost_other = child->x();
    }
    if (!IsBookmarkButton(child) || child == bar->all_bookmarks_button() ||
        child == bar->overflow_button()) {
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
  out.Set("leftmostOtherX", leftmost_other);
  if (selector) {
    out.Set("selector", base::UTF16ToUTF8(selector->ShownName()));
    out.Set("selectorText", base::UTF16ToUTF8(selector->GetText()));
    out.Set("selectorX", selector->x());
    out.Set("selectorWidth", selector->width());
    out.Set("selectorVisible", selector->GetVisible());
    const views::View::Views focus = bar->GetChildrenFocusList();
    out.Set("focusFirst", !focus.empty() && focus.front() == selector);
    out.Set(
        "selectorAccessibleName",
        base::UTF16ToUTF8(selector->GetViewAccessibility().GetCachedName()));
  } else {
    out.Set("selector", base::Value());
  }
  BookmarkMergedSurfaceService* service =
      BookmarkMergedSurfaceServiceFactory::GetForProfile(
          bar->browser()->GetProfile());
  const size_t count =
      service && service->loaded()
          ? service->GetChildrenCount(BarFolder(bar->browser()))
          : 0u;
  out.Set("hidden", static_cast<int>(count > visible ? count - visible : 0));
}

void BarCommand(const base::DictValue& command,
                const std::string& cmd,
                base::DictValue& result,
                base::FunctionRef<void(std::string)> fail) {
  BrowserWindowInterface* browser = Window(command.FindString("profile"));
  BookmarkBarView* bar = BarOf(browser);
  if (!bar) {
    fail("no bar");
    return;
  }
  Profile* profile = browser->GetProfile();
  BookmarkModel* model = BookmarkModelFactory::GetForBrowserContext(profile);
  const BookmarkNode* node = nullptr;
  if (const std::string* ref = command.FindString("node")) {
    node = model->GetNodeByUuid(
        base::Uuid::ParseLowercase(*ref),
        BookmarkModel::NodeTypeForUuidLookup::kLocalOrSyncableNodes);
    if (!node) {
      fail("no node " + *ref);
      return;
    }
  }
  if (cmd == "bar.folderMenu") {
    if (!node || !node->is_folder()) {
      fail("not a folder");
      return;
    }
    bar->ShowFolderMenu(node->id());
    result.Set("items", MenuItemsAndClose(bar));
    return;
  }
  if (cmd == "bar.overflowMenu") {
    bar->ShowFolderMenu(BarNodeId(browser));
    result.Set("items", MenuItemsAndClose(bar));
    return;
  }
  if (cmd == "bar.addToBar" || cmd == "bar.removeFromBar") {
    if (!node) {
      fail("missing node");
      return;
    }
    const int id = cmd == "bar.addToBar"
                       ? IDC_BOOKMARK_BAR_ADD_TO_BOOKMARKS_BAR
                       : IDC_BOOKMARK_BAR_REMOVE_FROM_BOOKMARKS_BAR;
    // As the bookmarks side panel does: a context menu controller for the
    // node, the command run only when enabled.
    BookmarkContextMenuController controller(
        gfx::NativeWindow(), nullptr, browser, profile,
        BookmarkLaunchLocation::kNone, {node}, /*can_paste=*/false);
    const bool enabled = controller.IsCommandIdEnabled(id);
    result.Set("enabled", enabled);
    if (enabled) {
      controller.ExecuteCommand(id, 0);
    }
    return;
  }
  SelectorCommand(command, cmd, SelectorOf(bar), result, fail);
}

base::Value DescribeDialog() {
  SetDialog* dialog = SetDialog::CurrentForTesting();
  return dialog ? base::Value(dialog->DescribeForTesting()) : base::Value();
}

}  // namespace pegboard::bookmark_sets
