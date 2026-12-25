// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_BOOKMARKS_SET_DIALOGS_H_
#define PEGBOARD_BOOKMARKS_SET_DIALOGS_H_

#include <memory>
#include <string>
#include <string_view>

#include "base/memory/raw_ptr.h"
#include "base/scoped_observation.h"
#include "base/values.h"
#include "pegboard/ui/buildflags.h"
#include "ui/views/controls/textfield/textfield_controller.h"
#include "ui/views/widget/widget.h"
#include "ui/views/widget/widget_observer.h"
#include "ui/views/window/dialog_delegate.h"

class BrowserWindowInterface;
class Profile;

namespace bookmarks {
class BookmarkNode;
}  // namespace bookmarks

namespace views {
class Label;
class MdTextButton;
class Textfield;
}  // namespace views

namespace pegboard {

// The selector's dialogs (design 5.4, K9 to K11), modal to the person's
// browser window that opened them (a person opened them, so they take the
// focus, unlike the agent confirmation dialog): a name dialog to make or
// rename a set (its OK is on only while the name passes the rule), and the
// delete dialog (move the set to "Other bookmarks", the default button, or
// delete it with what it holds, or cancel). A dialog keeps the set's UUID,
// not the node: the set is looked up again when a button is pressed, and a
// set gone meanwhile is left alone.
// It owns its dialog delegate and widget and deletes itself once the widget
// closes.
class SetDialog : public views::TextfieldController,
                  public views::WidgetObserver {
 public:
  enum class Kind { kNew, kRename, kDelete };

  static void ShowNew(BrowserWindowInterface* browser);
  static void ShowRename(BrowserWindowInterface* browser,
                         const bookmarks::BookmarkNode* set);
  static void ShowDelete(BrowserWindowInterface* browser,
                         const bookmarks::BookmarkNode* set);

  SetDialog(const SetDialog&) = delete;
  SetDialog& operator=(const SetDialog&) = delete;
  ~SetDialog() override;

  // The test hook's view of the dialog shown now (one at a time; nullptr
  // when none), and its two actions: typing into the name field as a person
  // does, and pressing a button ("ok", "cancel", "deleteContents") through
  // the function its click runs. Pressing a disabled or missing button does
  // nothing and returns false.
#if BUILDFLAG(PEGBOARD_TEST_HOOKS)
  static SetDialog* CurrentForTesting();
  void TypeForTesting(std::u16string_view text);
  bool PressForTesting(std::string_view button);
  base::DictValue DescribeForTesting() const;
#endif  // BUILDFLAG(PEGBOARD_TEST_HOOKS)

  // views::TextfieldController:
  void ContentsChanged(views::Textfield* sender,
                       const std::u16string& new_contents) override;

  // views::WidgetObserver:
  void OnWidgetDestroying(views::Widget* widget) override;
  void OnWidgetThemeChanged(views::Widget* widget) override;

 private:
  SetDialog(Kind kind, Profile* profile, const bookmarks::BookmarkNode* set);
  static void Show(BrowserWindowInterface* browser,
                   std::unique_ptr<SetDialog> dialog);
  bool OnAcceptPressed();

  // The set this dialog is about, if it is still a set.
  const bookmarks::BookmarkNode* Set() const;
  void UpdateName();
  // Gives what destroys and what went wrong the danger colour that can be read
  // on the dialog's background.
  void UpdateDangerColor();
  bool OnAccept();
  void OnDeleteContents();

  std::unique_ptr<views::DialogDelegate> delegate_;
  std::unique_ptr<views::Widget> widget_;
  base::ScopedObservation<views::Widget, views::WidgetObserver>
      widget_observation_{this};
  const Kind kind_;
  const raw_ptr<Profile> profile_;
  const std::string set_uuid_;
  raw_ptr<views::Textfield> name_ = nullptr;
  raw_ptr<views::Label> error_ = nullptr;
  raw_ptr<views::Label> message_ = nullptr;
  raw_ptr<views::MdTextButton> delete_contents_ = nullptr;
};

}  // namespace pegboard

#endif  // PEGBOARD_BOOKMARKS_SET_DIALOGS_H_
