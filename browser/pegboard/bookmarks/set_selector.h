// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_BOOKMARKS_SET_SELECTOR_H_
#define PEGBOARD_BOOKMARKS_SET_SELECTOR_H_

#include <memory>
#include <string>

#include "base/memory/raw_ptr.h"
#include "base/scoped_observation.h"
#include "chrome/browser/ui/views/bookmarks/bookmark_menu_button_base.h"
#include "pegboard/bookmarks/bookmark_sets.h"
#include "ui/base/metadata/metadata_header_macros.h"
#include "ui/views/controls/separator.h"

class BookmarkBarView;
class BookmarkMergedSurfaceService;

namespace pegboard {

// The bookmark set selector at the left of a person's bookmark bar
// (`[name ▾]`, design K8, K9): it shows the shown set's name ("기본" for the
// default) and, as an observer of the profile's bookmark sets, redraws its
// bar whenever the shown folder may change (K7). It lives as long as its bar
// (a child view), and stops observing when the service shuts down first.
class SetSelector : public BookmarkMenuButtonBase,
                    public BookmarkSets::Observer {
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
