// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/bookmarks/set_selector.h"

#include <utility>

#include "base/functional/bind.h"
#include "chrome/browser/bookmarks/bookmark_merged_surface_service.h"
#include "chrome/browser/bookmarks/bookmark_merged_surface_service_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/chrome_pages.h"
#include "chrome/browser/ui/color/chrome_color_id.h"
#include "chrome/browser/ui/layout_constants.h"
#include "chrome/browser/ui/views/bookmarks/bookmark_bar_view.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "components/vector_icons/vector_icons.h"
#include "pegboard/bookmarks/set_dialogs.h"
#include "pegboard/bookmarks/sets_model.h"
#include "pegboard/bookmarks/strings.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/base/models/image_model.h"
#include "ui/base/mojom/menu_source_type.mojom.h"
#include "ui/color/color_provider.h"
#include "ui/gfx/geometry/size.h"
#include "ui/views/accessibility/view_accessibility.h"
#include "ui/views/controls/menu/menu_runner.h"

namespace pegboard {

namespace {

constexpr int kArrowSize = 16;

// The menu's commands; the sets' follow kFirstSet in their order.
enum Command {
  kDefault = 1,
  kNewSet,
  kRenameSet,
  kDeleteSet,
  kOpenManager,
  kFirstSet = 100,
};

}  // namespace

SetSelector::SetSelector(BookmarkBarView* bar, BookmarkSets* sets)
    : BookmarkMenuButtonBase(
          base::BindRepeating(&SetSelector::OnPressed, base::Unretained(this)),
          base::BindRepeating([] { return false; })),
      bar_(bar),
      sets_(sets),
      merged_(BookmarkMergedSurfaceServiceFactory::GetForProfile(
          bar->browser()->GetProfile())) {
  // The name, then the arrow.
  SetHorizontalAlignment(gfx::ALIGN_RIGHT);
  SetImageLabelSpacing(
      GetLayoutConstant(LayoutConstant::kBookmarkBarButtonImageLabelPadding));
  SetMaxSize(gfx::Size(kMaxWidth, 0));
  observation_.Observe(sets_);
  Update();
}

SetSelector::~SetSelector() = default;

std::u16string SetSelector::ShownName() const {
  const bookmarks::BookmarkNode* set = sets_ ? sets_->Selected() : nullptr;
  return set ? set->GetTitle()
             : std::u16string(bookmark_sets::strings::kDefault);
}

void SetSelector::OnThemeChanged() {
  BookmarkMenuButtonBase::OnThemeChanged();
  SetEnabledTextColors(
      GetColorProvider()->GetColor(kColorBookmarkBarForeground));
  SetImageModel(
      views::Button::STATE_NORMAL,
      ui::ImageModel::FromVectorIcon(vector_icons::kKeyboardArrowDownIcon,
                                     kColorBookmarkBarForeground, kArrowSize));
}

void SetSelector::OnShownFolderMayChange() {
  Update();
  // Before the bookmark data has loaded the bar has nothing to drop; it
  // builds its buttons from the shown folder once it loads.
  if (merged_ && merged_->loaded()) {
    // Drops every bookmark button now (a shown set about to be removed is
    // still alive) and lays the bar out again from the folder now shown.
    bar_->BookmarkAllUserNodesRemoved();
  }
}

void SetSelector::OnBookmarkSetsShutdown() {
  observation_.Reset();
  sets_ = nullptr;
  merged_ = nullptr;
}

void SetSelector::Update() {
  const std::u16string name = ShownName();
  SetText(name);
  const std::u16string accessible =
      std::u16string(bookmark_sets::strings::kAccessiblePrefix) + name;
  GetViewAccessibility().SetName(accessible);
  SetTooltipText(accessible);
  PreferredSizeChanged();
}

void SetSelector::OnPressed() {
  if (!sets_) {
    return;
  }
  menu_model_ = BuildMenuModel();
  menu_runner_ =
      std::make_unique<views::MenuRunner>(menu_model_.get(), /*run_types=*/0);
  menu_runner_->RunMenuAt(
      GetWidget(), button_controller(), GetAnchorBoundsInScreen(),
      views::MenuAnchorPosition::kTopLeft, ui::mojom::MenuSourceType::kNone);
}

std::unique_ptr<ui::SimpleMenuModel> SetSelector::BuildMenuModel() {
  namespace s = bookmark_sets::strings;
  auto model = std::make_unique<ui::SimpleMenuModel>(this);
  menu_sets_.clear();
  model->AddCheckItem(kDefault, s::kDefault);
  if (sets_) {
    for (const bookmarks::BookmarkNode* set : sets_->Sets()) {
      model->AddCheckItem(kFirstSet + static_cast<int>(menu_sets_.size()),
                          set->GetTitle());
      menu_sets_.push_back(set->uuid().AsLowercaseString());
    }
  }
  model->AddSeparator(ui::NORMAL_SEPARATOR);
  model->AddItem(kNewSet, s::kNewSet);
  model->AddItem(kRenameSet, s::kRenameSet);
  model->AddItem(kDeleteSet, s::kDeleteSet);
  model->AddSeparator(ui::NORMAL_SEPARATOR);
  model->AddItem(kOpenManager, s::kOpenManager);
  return model;
}

bool SetSelector::IsCommandIdChecked(int command_id) const {
  const bookmarks::BookmarkNode* shown = sets_ ? sets_->Selected() : nullptr;
  if (command_id == kDefault) {
    return !shown;
  }
  const size_t i = static_cast<size_t>(command_id - kFirstSet);
  return command_id >= kFirstSet && i < menu_sets_.size() && shown &&
         shown->uuid().AsLowercaseString() == menu_sets_[i];
}

bool SetSelector::IsCommandIdEnabled(int command_id) const {
  if (!sets_) {
    return false;
  }
  switch (command_id) {
    case kRenameSet:
    case kDeleteSet:
      return sets_->Selected() != nullptr;
    case kOpenManager:
      return sets_->Container() != nullptr;
    default:
      return true;
  }
}

void SetSelector::ExecuteCommand(int command_id, int event_flags) {
  if (!sets_ || !IsCommandIdEnabled(command_id)) {
    return;
  }
  BrowserWindowInterface* browser = bar_->browser();
  switch (command_id) {
    case kDefault:
      sets_->Select(nullptr);
      return;
    case kNewSet:
      SetDialog::ShowNew(browser);
      return;
    case kRenameSet:
      SetDialog::ShowRename(browser, sets_->Selected());
      return;
    case kDeleteSet:
      SetDialog::ShowDelete(browser, sets_->Selected());
      return;
    case kOpenManager:
      chrome::ShowBookmarkManagerForNode(browser, sets_->Container()->id());
      return;
  }
  const size_t i = static_cast<size_t>(command_id - kFirstSet);
  if (command_id >= kFirstSet && i < menu_sets_.size()) {
    // A set gone meanwhile resolves to nothing and is not selected.
    sets_->Select(bookmark_sets::ResolveSet(*sets_->model(), menu_sets_[i]));
  }
}

BEGIN_METADATA(SetSelector)
END_METADATA

SetSelectorSeparator::SetSelectorSeparator() {
  SetOrientation(views::Separator::Orientation::kVertical);
  SetColorId(kColorBookmarkBarSeparatorChromeRefresh);
}

SetSelectorSeparator::~SetSelectorSeparator() = default;

BEGIN_METADATA(SetSelectorSeparator)
END_METADATA

}  // namespace pegboard
