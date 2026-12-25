// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/bookmarks/set_dialogs.h"

#include <memory>
#include <utility>

#include "base/functional/bind.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "components/bookmarks/browser/bookmark_model.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "components/constrained_window/constrained_window_views.h"
#include "pegboard/bookmarks/bookmark_sets.h"
#include "pegboard/bookmarks/sets_model.h"
#include "pegboard/bookmarks/strings.h"
#include "pegboard/ui/buildflags.h"
#include "pegboard/ui/danger_color.h"
#include "ui/base/base_window.h"
#include "ui/base/mojom/dialog_button.mojom.h"
#include "ui/base/mojom/ui_base_types.mojom-shared.h"
#include "ui/color/color_id.h"
#include "ui/color/color_provider.h"
#include "ui/gfx/color_utils.h"
#include "ui/views/accessibility/view_accessibility.h"
#include "ui/gfx/font_list.h"
#include "ui/views/controls/button/md_text_button.h"
#include "ui/views/controls/label.h"
#include "ui/views/controls/textfield/textfield.h"
#include "ui/views/layout/box_layout.h"
#include "ui/views/layout/layout_provider.h"
#include "ui/views/widget/widget.h"

namespace pegboard {

namespace {

using bookmark_sets::NameError;
using bookmarks::BookmarkNode;

// The dialog shown now (the test hook's view of it).
SetDialog* g_current = nullptr;

std::u16string NameErrorText(NameError error) {
  namespace s = bookmark_sets::strings;
  switch (error) {
    case NameError::kEmpty:
      return s::kNameEmpty;
    case NameError::kTooLong:
      return s::kNameTooLong;
    case NameError::kBadCharacter:
      return s::kNameBadCharacter;
    case NameError::kReserved:
      return s::kNameReserved;
    case NameError::kTaken:
      return s::kNameTaken;
    case NameError::kUnavailable:
      return s::kUnavailable;
  }
  return std::u16string();
}

size_t CountUrls(const BookmarkNode* node) {
  if (node->is_url()) {
    return 1;
  }
  size_t n = 0;
  for (const auto& child : node->children()) {
    n += CountUrls(child.get());
  }
  return n;
}

}  // namespace

// static
void SetDialog::ShowNew(BrowserWindowInterface* browser) {
  Show(browser, base::WrapUnique(
                    new SetDialog(Kind::kNew, browser->GetProfile(), nullptr)));
}

// static
void SetDialog::ShowRename(BrowserWindowInterface* browser,
                           const BookmarkNode* set) {
  Show(browser, base::WrapUnique(
                    new SetDialog(Kind::kRename, browser->GetProfile(), set)));
}

// static
void SetDialog::ShowDelete(BrowserWindowInterface* browser,
                           const BookmarkNode* set) {
  Show(browser, base::WrapUnique(
                    new SetDialog(Kind::kDelete, browser->GetProfile(), set)));
}

// static
void SetDialog::Show(BrowserWindowInterface* browser,
                     std::unique_ptr<SetDialog> dialog) {
  if (g_current != dialog.get()) {
    // One at a time: the one shown stays and comes to the front.
    if (g_current && g_current->widget_) {
      g_current->widget_->Activate();
    }
    return;
  }
  SetDialog* d = dialog.release();  // Deleted when its widget goes.
  d->widget_.reset(constrained_window::CreateBrowserModalDialogViews(
      d->delegate_.get(), browser->GetWindow()->GetNativeWindow()));
  d->widget_observation_.Observe(d->widget_.get());
  d->UpdateDangerColor();
  d->widget_->Show();
}

void SetDialog::OnWidgetDestroying(views::Widget* widget) {
  widget_observation_.Reset();
  if (g_current == this) {
    g_current = nullptr;
  }
  base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(FROM_HERE, this);
}

void SetDialog::OnWidgetThemeChanged(views::Widget* widget) {
  UpdateDangerColor();
}

void SetDialog::UpdateDangerColor() {
  const bool dark = color_utils::IsDark(
      widget_->GetColorProvider()->GetColor(ui::kColorDialogBackground));
  const SkColor color = dark ? kDangerTextDark : kDangerTextLight;
  if (delete_contents_) {
    delete_contents_->SetEnabledTextColors(color);
  }
  if (error_) {
    error_->SetEnabledColor(color);
  }
}

SetDialog::SetDialog(Kind kind, Profile* profile, const BookmarkNode* set)
    : delegate_(std::make_unique<views::DialogDelegate>()),
      kind_(kind),
      profile_(profile),
      set_uuid_(set ? set->uuid().AsLowercaseString() : std::string()) {
  if (!g_current) {
    g_current = this;
  }
  namespace s = bookmark_sets::strings;
  views::DialogDelegate* d = delegate_.get();
  d->SetOwnershipOfNewWidget(views::Widget::InitParams::CLIENT_OWNS_WIDGET);
  d->SetModalType(ui::mojom::ModalType::kWindow);
  d->SetShowCloseButton(false);
  const views::LayoutProvider* provider = views::LayoutProvider::Get();
  d->set_margins(provider->GetDialogInsetsForContentType(
      views::DialogContentType::kText, views::DialogContentType::kControl));
  auto contents = std::make_unique<views::View>();
  contents->SetLayoutManager(std::make_unique<views::BoxLayout>(
      views::BoxLayout::Orientation::kVertical, gfx::Insets(),
      provider->GetDistanceMetric(views::DISTANCE_RELATED_CONTROL_VERTICAL)));
  views::View* body = contents.get();

  if (kind_ == Kind::kDelete) {
    d->SetTitle(s::kDeleteTitle);
    const BookmarkNode* node = Set();
    const std::u16string name = node ? node->GetTitle() : std::u16string();
    const size_t count = node ? CountUrls(node) : 0;
    message_ = body->AddChildView(std::make_unique<views::Label>(
        u"‘" + name + u"’ 세트를 삭제할까요? 북마크 " +
        base::NumberToString16(count) + u"개를 어떻게 할지 선택하세요."));
    message_->SetMultiLine(true);
    message_->SetHorizontalAlignment(gfx::ALIGN_LEFT);
    d->SetButtonLabel(ui::mojom::DialogButton::kOk, s::kDeleteMoveToOther);
    d->SetButtonLabel(ui::mojom::DialogButton::kCancel, s::kCancel);
    d->SetDefaultButton(static_cast<int>(ui::mojom::DialogButton::kOk));
    auto delete_contents = std::make_unique<views::MdTextButton>(
        base::BindRepeating(&SetDialog::OnDeleteContents,
                            base::Unretained(this)),
        s::kDeleteWithContents);
    delete_contents_ = d->SetExtraView(std::move(delete_contents));
  } else {
    d->SetTitle(kind_ == Kind::kNew ? s::kNewSetTitle : s::kRenameSetTitle);
    auto* label =
        body->AddChildView(std::make_unique<views::Label>(s::kNameLabel));
    label->SetHorizontalAlignment(gfx::ALIGN_LEFT);
    name_ = body->AddChildView(std::make_unique<views::Textfield>());
    name_->SetController(this);
    name_->GetViewAccessibility().SetName(std::u16string(s::kNameLabel));
    // Its width in characters; its height is the text field's own (a
    // preferred size here would set the height too).
    name_->SetDefaultWidthInChars(24);
    if (const BookmarkNode* node = Set()) {
      name_->SetText(node->GetTitle());
      name_->SelectAll(false);
    }
    error_ = body->AddChildView(std::make_unique<views::Label>());
    error_->SetHorizontalAlignment(gfx::ALIGN_LEFT);
    d->SetButtonLabel(ui::mojom::DialogButton::kOk,
                      kind_ == Kind::kNew ? s::kCreate : s::kRename);
    d->SetButtonLabel(ui::mojom::DialogButton::kCancel, s::kCancel);
    d->SetInitiallyFocusedView(name_);
    UpdateName();
  }
  d->SetAcceptCallbackWithClose(
      base::BindRepeating(&SetDialog::OnAcceptPressed, base::Unretained(this)));
  d->SetContentsView(std::move(contents));
}

SetDialog::~SetDialog() {
  if (g_current == this) {
    g_current = nullptr;
  }
}

bool SetDialog::OnAcceptPressed() {
  return OnAccept();
}

const BookmarkNode* SetDialog::Set() const {
  BookmarkSets* sets = BookmarkSets::Get(profile_);
  if (!sets || set_uuid_.empty()) {
    return nullptr;
  }
  return bookmark_sets::ResolveSet(*sets->model(), set_uuid_);
}

void SetDialog::ContentsChanged(views::Textfield* sender,
                                const std::u16string& new_contents) {
  UpdateName();
}

void SetDialog::UpdateName() {
  BookmarkSets* sets = BookmarkSets::Get(profile_);
  const std::u16string text(name_->GetText());
  auto checked =
      sets ? bookmark_sets::CheckName(*sets->model(), text,
                                      kind_ == Kind::kRename ? Set() : nullptr)
           : base::unexpected(NameError::kEmpty);
  // Nothing typed yet is not an error to show, only an OK to keep off.
  error_->SetText(checked.has_value() || text.empty()
                      ? std::u16string()
                      : NameErrorText(checked.error()));
  delegate_->SetButtonEnabled(ui::mojom::DialogButton::kOk,
                              checked.has_value());
}

bool SetDialog::OnAccept() {
  BookmarkSets* sets = BookmarkSets::Get(profile_);
  if (!sets) {
    return true;
  }
  switch (kind_) {
    case Kind::kNew: {
      // Makes the set and shows it (K9). When it cannot be made the dialog
      // stays, with the reason.
      auto made = sets->Create(name_->GetText());
      if (!made.has_value()) {
        error_->SetText(NameErrorText(made.error()));
        delegate_->SetButtonEnabled(ui::mojom::DialogButton::kOk, false);
        return false;
      }
      return true;
    }
    case Kind::kRename:
      if (const BookmarkNode* set = Set()) {
        std::ignore = sets->Rename(set, name_->GetText());
      }
      return true;
    case Kind::kDelete:
      if (const BookmarkNode* set = Set()) {
        sets->Delete(set, bookmark_sets::DeleteMode::kMoveToOther);
      }
      return true;
  }
  return true;
}

void SetDialog::OnDeleteContents() {
  BookmarkSets* sets = BookmarkSets::Get(profile_);
  if (const BookmarkNode* set = sets ? Set() : nullptr) {
    sets->Delete(set, bookmark_sets::DeleteMode::kDeleteContents);
  }
  widget_->Close();
}

#if BUILDFLAG(PEGBOARD_TEST_HOOKS)

// static
SetDialog* SetDialog::CurrentForTesting() {
  return g_current;
}

void SetDialog::TypeForTesting(std::u16string_view text) {
  if (!name_) {
    return;
  }
  name_->SetText(text);
  ContentsChanged(name_, std::u16string(text));
}

bool SetDialog::PressForTesting(std::string_view button) {
  if (button == "ok") {
    if (!delegate_->IsDialogButtonEnabled(ui::mojom::DialogButton::kOk)) {
      return false;
    }
    delegate_->AcceptDialog();
    return true;
  }
  if (button == "cancel") {
    delegate_->CancelDialog();
    return true;
  }
  if (button == "deleteContents" && kind_ == Kind::kDelete) {
    OnDeleteContents();
    return true;
  }
  return false;
}

base::DictValue SetDialog::DescribeForTesting() const {
  base::DictValue out;
  out.Set("kind", kind_ == Kind::kNew      ? "new"
                  : kind_ == Kind::kRename ? "rename"
                                           : "delete");
  out.Set("title", base::UTF16ToUTF8(delegate_->GetWindowTitle()));
  out.Set("okEnabled",
          delegate_->IsDialogButtonEnabled(ui::mojom::DialogButton::kOk));
  out.Set("defaultButton",
          delegate_->GetDefaultDialogButton() ==
                  static_cast<int>(ui::mojom::DialogButton::kOk)
              ? "ok"
              : "other");
  if (name_) {
    out.Set("text", base::UTF16ToUTF8(name_->GetText()));
    // What a person sees of the field: laid out with a height that holds a
    // line of text.
    out.Set("fieldWidth", name_->width());
    out.Set("fieldHeight", name_->height());
    out.Set("fieldLineHeight", name_->GetFontList().GetHeight());
    out.Set("error", base::UTF16ToUTF8(error_->GetText()));
  }
  if (message_) {
    out.Set("message", base::UTF16ToUTF8(message_->GetText()));
  }
  // The colour of what destroys (deleting) or of the error (naming).
  const SkColor danger = delete_contents_
                             ? delete_contents_->GetCurrentTextColor()
                             : error_->GetEnabledColor();
  out.Set("dangerColor", color_utils::SkColorToRgbString(danger));
  return out;
}

#endif  // BUILDFLAG(PEGBOARD_TEST_HOOKS)

}  // namespace pegboard
