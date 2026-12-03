// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_BOOKMARKS_SET_SELECTOR_H_
#define PEGBOARD_BOOKMARKS_SET_SELECTOR_H_

#include <memory>
#include <string>
#include <vector>

#include "base/memory/raw_ptr.h"
#include "base/scoped_observation.h"
#include "chrome/browser/ui/views/bookmarks/bookmark_menu_button_base.h"
#include "pegboard/bookmarks/bookmark_sets.h"
#include "ui/base/metadata/metadata_header_macros.h"
#include "ui/menus/simple_menu_model.h"
#include "ui/views/controls/separator.h"

class BookmarkBarView;
class BookmarkMergedSurfaceService;

namespace views {
class MenuRunner;
}  // namespace views

namespace pegboard {

// The bookmark set selector at the left of a person's bookmark bar
// (`[name ▾]`, design K8, K9): it shows the shown set's name ("기본" for the
// default) and, as an observer of the profile's bookmark sets, redraws its
// bar whenever the shown folder may change (K7). Its menu: the default and
// the sets (the shown one checked), then "new set", "rename", "delete" (off
// for the default) and "open in the bookmark manager" (off without a
// container). It lives as long as its bar
// (a child view), and stops observing when the service shuts down first.
class SetSelector : public BookmarkMenuButtonBase,
                    public BookmarkSets::Observer,
                    public ui::SimpleMenuModel::Delegate {
  METADATA_HEADER(SetSelector, BookmarkMenuButtonBase)

 public:
  // About 12em: longer names are elided (the accessible name keeps all).
  static constexpr int kMaxWidth = 160;

  SetSelector(BookmarkBarView* bar, BookmarkSets* sets);
  SetSelector(const SetSelector&) = delete;
  SetSelector& operator=(const SetSelector&) = delete;
  ~SetSelector() override;

  // The shown set's name, or "기본".
  std::u16string ShownName() const;

  // views::View:
  void OnThemeChanged() override;

  // The menu as it would open now. Its items run through ExecuteCommand,
  // which the test hook calls as a click does.
  std::unique_ptr<ui::SimpleMenuModel> BuildMenuModel();

  // ui::SimpleMenuModel::Delegate:
  bool IsCommandIdChecked(int command_id) const override;
  bool IsCommandIdEnabled(int command_id) const override;
  void ExecuteCommand(int command_id, int event_flags) override;

  // BookmarkSets::Observer:
  void OnShownFolderMayChange() override;
  void OnBookmarkSetsShutdown() override;

 private:
  void Update();
  void OnPressed();

  const raw_ptr<BookmarkBarView> bar_;
  raw_ptr<BookmarkSets> sets_;
  // The bar's data layer; it outlives `sets_` (BookmarkSetsFactory depends on
  // its factory), so it is dropped with `sets_`.
  raw_ptr<BookmarkMergedSurfaceService> merged_;
  base::ScopedObservation<BookmarkSets, BookmarkSets::Observer> observation_{
      this};
  // The sets the last built menu lists, by UUID (a set may go away while the
  // menu is open), in the order of their commands.
  std::vector<std::string> menu_sets_;
  std::unique_ptr<ui::SimpleMenuModel> menu_model_;
  std::unique_ptr<views::MenuRunner> menu_runner_;
};

// The vertical line between the selector and the rest of the bar.
class SetSelectorSeparator : public views::Separator {
  METADATA_HEADER(SetSelectorSeparator, views::Separator)

 public:
  SetSelectorSeparator();
  ~SetSelectorSeparator() override;
};

}  // namespace pegboard

#endif  // PEGBOARD_BOOKMARKS_SET_SELECTOR_H_
