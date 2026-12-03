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
#include "chrome/browser/ui/color/chrome_color_id.h"
#include "chrome/browser/ui/layout_constants.h"
#include "chrome/browser/ui/views/bookmarks/bookmark_bar_view.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "components/vector_icons/vector_icons.h"
#include "pegboard/bookmarks/strings.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/base/models/image_model.h"
#include "ui/color/color_provider.h"
#include "ui/gfx/geometry/size.h"
#include "ui/views/accessibility/view_accessibility.h"

namespace pegboard {

namespace {

constexpr int kArrowSize = 16;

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

void SetSelector::OnPressed() {}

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
