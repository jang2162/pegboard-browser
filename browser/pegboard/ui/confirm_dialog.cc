// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/ui/confirm_dialog.h"

#include <algorithm>

#include "base/functional/bind.h"
#include "base/strings/strcat.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "chrome/browser/picture_in_picture/scoped_picture_in_picture_occlusion_observation.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "pegboard/ui/button_look.h"
#include "pegboard/ui/display_text.h"
#include "pegboard/ui/platform.h"
#include "pegboard/ui/test_hooks.h"
#include "pegboard/ui/window_focus.h"
#include "ui/base/base_window.h"
#include "ui/base/mojom/dialog_button.mojom.h"
#include "ui/base/mojom/ui_base_types.mojom-shared.h"
#include "ui/base/ui_base_types.h"
#include "ui/gfx/text_constants.h"
#include "ui/events/event.h"
#include "ui/views/border.h"
#include "ui/views/controls/button/md_text_button.h"
#include "ui/views/controls/label.h"
#include "ui/views/controls/scroll_view.h"
#include "ui/views/layout/box_layout.h"
#include "ui/views/layout/box_layout_view.h"
#include "ui/views/layout/layout_provider.h"
#include "ui/views/style/typography.h"
#include "ui/views/view_class_properties.h"
#include "ui/views/window/dialog_client_view.h"
#include "ui/views/window/dialog_delegate.h"

namespace pegboard {

namespace {

using ui::mojom::DialogButton;

// Presses are ignored at least this long after the dialog is shown...
constexpr base::TimeDelta kLock = base::Seconds(1);
// ...and until this long has passed without a key or a click on the dialog
// (a person clicking or typing on and on does not answer it) ...
constexpr base::TimeDelta kQuiet = base::Milliseconds(500);
// ...and then this long more once the buttons are enabled, and as long after
// the dialog stops being covered by a picture-in-picture window.
constexpr base::TimeDelta kAfterUnlock = base::Milliseconds(500);
// When the test hook's log samples the key window a second time.
constexpr base::TimeDelta kFocusSample = base::Milliseconds(200);

// The most of a session's name, an ID, a profile directory and a label shown.
constexpr size_t kNameChars = 60;
constexpr size_t kIdChars = 64;
constexpr size_t kLabelChars = 40;
// The most of a value shown: the domain refuses a longer one, so nothing is
// cut (and a path the daemon lets through is shown exactly).
constexpr size_t kValueChars = 1000;
// The detail rows scroll beyond this height, and never take less (the dialog
// may then reach past a small window).
constexpr int kDetailsMaxHeight = 320;
constexpr int kDetailsMinHeight = 160;
// A detail's value is indented under its label, so no wrapped line of a value
// can look like a label of its own.
constexpr int kValueIndent = 16;
constexpr int kMinWidth = 480;
// How far below the top of the agent's window the dialog sits (under its
// toolbar).
constexpr int kTopOffset = 90;

constexpr char16_t kLri = 0x2066;  // LEFT-TO-RIGHT ISOLATE
constexpr char16_t kFsi = 0x2068;  // FIRST STRONG ISOLATE
constexpr char16_t kPdi = 0x2069;  // POP DIRECTIONAL ISOLATE
constexpr char16_t kLrm = 0x200E;  // LEFT-TO-RIGHT MARK
constexpr char16_t kOpenQuote = 0x300C;   // 「 LEFT CORNER BRACKET
constexpr char16_t kCloseQuote = 0x300D;  // 」 RIGHT CORNER BRACKET

constexpr char16_t kTitle[] = u"에이전트가 허용을 요청합니다";
// A remote session's command: its own title, so it is not taken for one of
// this machine's agents.
constexpr char16_t kRemoteTitle[] = u"원격 기기의 에이전트가 허용을 요청합니다";
constexpr char16_t kApproveLabel[] = u"허용";
constexpr char16_t kDenyLabel[] = u"거부";
constexpr char16_t kAllowForSessionLabel[] = u"이 세션에서 계속 허용";
constexpr char16_t kFooter[] = u"60초 안에 답하지 않으면 거부됩니다";
// An account change (phase 5a).
constexpr char16_t kAccountTitle[] = u"Pegboard 계정 변경";
constexpr char16_t kAccountApproveLabel[] = u"승인";
constexpr char16_t kAccountDenyLabel[] = u"취소";
constexpr char16_t kAccountFooter[] = u"60초 안에 답하지 않으면 취소됩니다";
// The most of an account change's sentence and of a relay's name shown (the
// domain refuses longer ones).
constexpr size_t kSummaryChars = 300;
constexpr size_t kRelayNameChars = 61;

// Text inside a sentence of the other language direction kept apart from it.
std::u16string Isolated(std::u16string text, char16_t opener) {
  return base::StrCat({std::u16string(1, opener), text, std::u16string(1, kPdi)});
}

// An account change's text with each name it quotes in 「」 (the daemon's
// rule, ui-protocol-5a.md section 4) kept apart from the words around it: a
// name in a right-to-left script does not reorder the sentence. The daemon
// escaped every bidirectional control already (so it cannot send these
// isolates itself); this is the direction of the name's own letters. A 」 in
// a name ends its isolate early: the rest then reads as before, no worse.
std::u16string IsolateQuoted(const std::u16string& text) {
  std::u16string out;
  out.reserve(text.size() + 8);
  bool inside = false;
  for (char16_t c : text) {
    if (c == kCloseQuote && inside) {
      out.push_back(kPdi);
      inside = false;
    }
    out.push_back(c);
    if (c == kOpenQuote && !inside) {
      out.push_back(kFsi);
      inside = true;
    }
  }
  if (inside) {
    out.push_back(kPdi);
  }
  return out;
}

// A path left to right, its directories in their order also when some are in
// a right-to-left script: a mark after each '/' keeps a separator between two
// right-to-left names from joining them into one reversed run.
std::u16string PathText(std::u16string path) {
  std::u16string out;
  out.reserve(path.size() * 2);
  for (char16_t c : path) {
    out.push_back(c);
    if (c == u'/') {
      out.push_back(kLrm);
    }
  }
  return out;
}

// A session's name (or a relay's) as shown: DisplayText, and the characters
// the dialog's own lines use around names and IDs (« » ( ) ·) escaped too, so
// that a name cannot imitate them.
std::u16string NameText(const std::string& name, size_t max_chars = kNameChars) {
  std::u16string out;
  for (char16_t c : DisplayText(name, max_chars)) {
    if (c == u'«' || c == u'»' || c == u'(' || c == u')' || c == u'·') {
      out += base::ASCIIToUTF16(base::StringPrintf("\\u{%x}", c));
    } else {
      out.push_back(c);
    }
  }
  return out;
}

bool IsPathLabel(std::string_view label) {
  return label == "파일" || label == "경로";
}

const std::string* DetailValue(const ConfirmRequest& request,
                               std::string_view label) {
  for (const auto& [l, v] : request.details) {
    if (l == label) {
      return &v;
    }
  }
  return nullptr;
}

// The second line: what the agent wants to do, in a sentence.
std::u16string Sentence(const ConfirmRequest& request) {
  auto shown = [](const std::string& v) {
    return Isolated(DisplayText(v, kValueChars), kLri);
  };
  if (request.action_class == "upload") {
    const size_t files = std::ranges::count_if(
        request.details, [](const auto& d) { return d.first == "파일"; });
    const std::u16string count =
        base::StrCat({u"파일 ", base::NumberToString16(files), u"개를 "});
    if (const std::string* page = DetailValue(request, "대상 페이지")) {
      return base::StrCat({count, shown(*page), u"에 업로드하려고 합니다"});
    }
    return base::StrCat({count, u"업로드하려고 합니다"});
  }
  if (const std::string* origin = DetailValue(request, "출처")) {
    return base::StrCat({shown(*origin), u"의 저장소를 변경하려고 합니다"});
  }
  if (const std::string* host = DetailValue(request, "호스트")) {
    return base::StrCat({shown(*host), u"의 쿠키를 저장하려고 합니다"});
  }
  return u"쿠키나 저장소를 변경하려고 합니다";
}

std::unique_ptr<views::Label> MakeLabel(
    const std::u16string& text,
    int width,
    int style,
    bool left_to_right,
    base::ListValue* lines,
    int indent = 0,
    int context = views::style::CONTEXT_DIALOG_BODY_TEXT) {
  auto label = std::make_unique<views::Label>(text, context, style);
  label->SetMultiLine(true);
  // Long words (a path) wrap instead of being cut, and nothing is elided.
  label->SetAllowCharacterBreak(true);
  label->SetElideBehavior(gfx::NO_ELIDE);
  label->SetMaximumWidth(width - indent);
  label->SetHorizontalAlignment(gfx::ALIGN_LEFT);
  if (indent) {
    label->SetBorder(
        views::CreateEmptyBorder(gfx::Insets::TLBR(0, indent, 0, 0)));
  }
  if (left_to_right) {
    label->SetDirectionalityMode(gfx::DIRECTIONALITY_FORCE_LTR);
  }
  lines->Append(base::UTF16ToUTF8(text));
  return label;
}

// The dialog's contents: who asks, what, every detail row in order, and the
// time limit. `lines` gets each text shown, in order.
std::unique_ptr<views::View> MakeContents(const ConfirmRequest& request,
                                          const std::string& profile,
                                          int width,
                                          base::ListValue* lines) {
  views::LayoutProvider* layout = views::LayoutProvider::Get();
  const int related =
      layout->GetDistanceMetric(views::DISTANCE_RELATED_CONTROL_VERTICAL);
  const int unrelated =
      layout->GetDistanceMetric(views::DISTANCE_UNRELATED_CONTROL_VERTICAL);

  auto contents = std::make_unique<views::BoxLayoutView>();
  contents->SetOrientation(views::BoxLayout::Orientation::kVertical);
  contents->SetCrossAxisAlignment(
      views::BoxLayout::CrossAxisAlignment::kStretch);
  contents->SetBetweenChildSpacing(related);

  if (request.kind == ConfirmKind::kAccount) {
    // The change in one sentence, large; the daemon made it from the names in
    // the account's verified log. Text of a label, never markup.
    contents->AddChildView(MakeLabel(
        IsolateQuoted(DisplayText(request.summary, kSummaryChars)), width,
        views::style::STYLE_PRIMARY, false, lines, 0,
        views::style::CONTEXT_DIALOG_TITLE));
  } else {
    if (request.kind == ConfirmKind::kRemoteCommand) {
      // Which relay asks, before anything a remote machine chose: its name and
      // its member ID (a relay named as another still shows its own ID), in
      // large type, so the head reads apart from a local dialog's.
      contents->AddChildView(MakeLabel(
          base::StrCat(
              {u"원격: ",
               Isolated(NameText(request.relay_name, kRelayNameChars), kFsi),
               u" (", Isolated(DisplayText(request.relay, kIdChars), kLri),
               u")"}),
          width, views::style::STYLE_PRIMARY, false, lines, 0,
          views::style::CONTEXT_DIALOG_TITLE));
    }
    // First what the daemon and the browser know: the session's ID and the
    // window's profile (a remote session's: the remote machine's profile
    // directory). The name an agent chose comes after, on a line of its own
    // that says so, in another style, its « » ( ) · escaped.
    contents->AddChildView(MakeLabel(
        base::StrCat({u"세션 ",
                      Isolated(DisplayText(request.session_id, kIdChars), kLri),
                      u" · 프로필 ",
                      Isolated(DisplayText(profile, kNameChars), kLri)}),
        width, views::style::STYLE_EMPHASIZED, false, lines));
    contents->AddChildView(MakeLabel(
        base::StrCat({u"에이전트가 붙인 세션 이름: «",
                      Isolated(NameText(request.session_name), kFsi), u"»"}),
        width, views::style::STYLE_SECONDARY, false, lines));
    contents->AddChildView(MakeLabel(Sentence(request), width,
                                     views::style::STYLE_EMPHASIZED, false,
                                     lines));
  }

  auto rows = std::make_unique<views::BoxLayoutView>();
  rows->SetOrientation(views::BoxLayout::Orientation::kVertical);
  rows->SetCrossAxisAlignment(views::BoxLayout::CrossAxisAlignment::kStretch);
  rows->SetBetweenChildSpacing(related / 2);
  // Room for a vertical scroll bar.
  const int row_width = width - 16;
  for (const auto& [label, value] : request.details) {
    rows->AddChildView(MakeLabel(DisplayText(label, kLabelChars), row_width,
                                 views::style::STYLE_SECONDARY, false, lines));
    std::u16string shown = DisplayText(value, kValueChars);
    if (request.kind == ConfirmKind::kAccount) {
      // The relay's and the device's names in 「」 (and the "주의" line's).
      shown = IsolateQuoted(shown);
    } else if (IsPathLabel(label)) {
      shown = PathText(std::move(shown));
    }
    rows->AddChildView(MakeLabel(shown, row_width, views::style::STYLE_PRIMARY,
                                 true, lines, kValueIndent));
  }
  auto scroll = std::make_unique<views::ScrollView>();
  scroll->SetHorizontalScrollBarMode(
      views::ScrollView::ScrollBarMode::kDisabled);
  scroll->ClipHeightTo(
      std::min(kDetailsMinHeight, rows->GetHeightForWidth(row_width)),
      kDetailsMaxHeight);
  scroll->SetContents(std::move(rows));
  views::View* scroll_view = contents->AddChildView(std::move(scroll));
  scroll_view->SetProperty(views::kMarginsKey, gfx::Insets::VH(unrelated, 0));

  contents->AddChildView(MakeLabel(
      request.kind == ConfirmKind::kAccount ? kAccountFooter : kFooter, width,
      views::style::STYLE_SECONDARY, false, lines));
  return contents;
}

}  // namespace

std::string_view AnswerName(ConfirmAnswer answer) {
  switch (answer) {
    case ConfirmAnswer::kApprove:
      return "approve";
    case ConfirmAnswer::kDeny:
      return "deny";
    case ConfirmAnswer::kAllowForSession:
      return "allowForSession";
  }
}

std::optional<ConfirmAnswer> AnswerOf(std::string_view name) {
  for (ConfirmAnswer a : {ConfirmAnswer::kApprove, ConfirmAnswer::kDeny,
                          ConfirmAnswer::kAllowForSession}) {
    if (AnswerName(a) == name) {
      return a;
    }
  }
  return std::nullopt;
}

ConfirmRequest::ConfirmRequest() = default;
ConfirmRequest::ConfirmRequest(ConfirmRequest&&) = default;
ConfirmRequest& ConfirmRequest::operator=(ConfirmRequest&&) = default;
ConfirmRequest::~ConfirmRequest() = default;

ConfirmRequest ConfirmRequest::Clone() const {
  ConfirmRequest copy;
  copy.confirm_id = confirm_id;
  copy.kind = kind;
  copy.session_id = session_id;
  copy.session_name = session_name;
  copy.profile_directory = profile_directory;
  copy.action_class = action_class;
  copy.relay = relay;
  copy.relay_name = relay_name;
  copy.summary = summary;
  copy.details = details;
  copy.offer_allow_for_session = offer_allow_for_session;
  return copy;
}

// static
std::unique_ptr<ConfirmDialog> ConfirmDialog::Show(
    BrowserWindowInterface* browser,
    ConfirmRequest request,
    Done done) {
  std::unique_ptr<ConfirmDialog> dialog(
      new ConfirmDialog(std::move(request), std::move(done)));
  if (!dialog->Open(browser)) {
    dialog->state_ = State::kClosed;
    return nullptr;
  }
  return dialog;
}

ConfirmDialog::ConfirmDialog(ConfirmRequest request, Done done)
    : request_(std::move(request)), done_(std::move(done)) {}

ConfirmDialog::~ConfirmDialog() {
  Close("destroyed");
}

bool ConfirmDialog::Open(BrowserWindowInterface* browser) {
  ui::BaseWindow* window = browser ? browser->GetWindow() : nullptr;
  if (!window) {
    return false;
  }
  profile_ = ProfileDirectoryOf(browser);
  views::LayoutProvider* layout = views::LayoutProvider::Get();
  const int width = std::max(
      kMinWidth,
      layout->GetDistanceMetric(views::DISTANCE_MODAL_DIALOG_PREFERRED_WIDTH));
  const gfx::Insets margins = layout->GetDialogInsetsForContentType(
      views::DialogContentType::kText, views::DialogContentType::kText);

  views::Widget* parent =
      views::Widget::GetWidgetForNativeWindow(window->GetNativeWindow());
  if (!parent) {
    return false;
  }
  delegate_ = std::make_unique<views::DialogDelegate>();
  delegate_->SetOwnershipOfNewWidget(
      views::Widget::InitParams::CLIENT_OWNS_WIDGET);
  // A child window of the agent's window, outside its web contents. Not
  // window-modal: on macOS that is a sheet, and AppKit makes a sheet the key
  // window as it appears, taking the keyboard from the person's window.
  delegate_->SetModalType(ui::mojom::ModalType::kNone);
  // (A person can still use the agent's window meanwhile.)
  const bool account = request_.kind == ConfirmKind::kAccount;
  const std::u16string approve_label =
      account ? kAccountApproveLabel : kApproveLabel;
  const std::u16string deny_label = account ? kAccountDenyLabel : kDenyLabel;
  const std::u16string title =
      account ? kAccountTitle
              : (request_.kind == ConfirmKind::kRemoteCommand ? kRemoteTitle
                                                             : kTitle);
  delegate_->SetTitle(title);
  delegate_->SetShowCloseButton(false);
  delegate_->set_fixed_width(width);
  delegate_->set_margins(margins);
  lines_.Append(base::UTF16ToUTF8(title));
  // A remote session's profile is the remote machine's directory (3a-8); the
  // window here is a person's.
  delegate_->SetContentsView(MakeContents(
      request_,
      request_.kind == ConfirmKind::kRemoteCommand ? request_.profile_directory
                                                   : profile_,
      width - margins.width(), &lines_));

  delegate_->SetButtons(static_cast<int>(DialogButton::kOk) |
                        static_cast<int>(DialogButton::kCancel));
  delegate_->SetButtonLabel(DialogButton::kOk, approve_label);
  delegate_->SetButtonLabel(DialogButton::kCancel, deny_label);
  // The initial focus is 거부 (취소), never 허용 (승인). On macOS views makes no
  // cancel button the default one, so Return presses neither. Both are drawn
  // alike, set here rather than left to the dialog's default styles: the
  // dialog does not lean to an answer.
  delegate_->SetDefaultButton(static_cast<int>(DialogButton::kCancel));
  delegate_->SetButtonStyle(DialogButton::kOk, ui::ButtonStyle::kDefault);
  delegate_->SetButtonStyle(DialogButton::kCancel, ui::ButtonStyle::kDefault);
  // The dialog never closes itself on a button: Press decides (the lock).
  delegate_->SetAcceptCallbackWithClose(base::BindRepeating(
      [](ConfirmDialog* d) {
        d->Press(ConfirmAnswer::kApprove, "button");
        return false;
      },
      base::Unretained(this)));
  // The cancel button and Esc.
  delegate_->SetCancelCallbackWithClose(base::BindRepeating(
      [](ConfirmDialog* d) {
        d->Press(ConfirmAnswer::kDeny, "button");
        return false;
      },
      base::Unretained(this)));
  buttons_.Append(base::UTF16ToUTF8(approve_label));
  buttons_.Append(base::UTF16ToUTF8(deny_label));
  // (The domain refuses allowForSession for an account change.)
  if (request_.offer_allow_for_session && !account) {
    allow_for_session_button_ =
        delegate_->SetExtraView(std::make_unique<views::MdTextButton>(
            base::BindRepeating(&ConfirmDialog::OnAllowForSessionPressed,
                                base::Unretained(this)),
            kAllowForSessionLabel));
    buttons_.Append(base::UTF16ToUTF8(kAllowForSessionLabel));
  }
  // Locked until Unlock().
  delegate_->SetButtonEnabled(DialogButton::kOk, false);
  delegate_->SetButtonEnabled(DialogButton::kCancel, false);
  if (allow_for_session_button_) {
    allow_for_session_button_->SetEnabled(false);
  }

  const bool hooks = test_hooks::Enabled();
  if (hooks) {
    focus_.Set("keyWindowProfileBefore", KeyWindowProfile());
    focus_.Set("appActiveBefore", platform::AppIsActive());
  }
  widget_.reset(views::DialogDelegate::CreateDialogWidget(
      delegate_.get(), gfx::NativeWindow(), parent->GetNativeView()));
  if (!widget_) {
    return false;
  }
  widget_observation_.Observe(widget_.get());
  // Keys and clicks on the dialog during the lock prolong it.
  lock_input_handler_ = std::make_unique<LockInputHandler>(this);
  widget_->GetRootView()->AddPreTargetHandler(lock_input_handler_.get());
  // Centered across the top of the agent's window, as a browser dialog; at
  // its full size also over a smaller window.
  const gfx::Rect over = parent->GetWindowBoundsInScreen();
  const gfx::Size size = widget_->GetRootView()->GetPreferredSize({});
  widget_->SetBounds(gfx::Rect(
      over.x() + (over.width() - size.width()) / 2,
      over.y() + std::max(0, std::min(kTopOffset,
                                      over.height() - size.height())),
      size.width(), size.height()));
  // Never Show(): that makes the dialog the key window and activates the app.
  // Shown inactive, a child window is ordered above its parent and nothing
  // else.
  widget_->ShowInactive();
  // On macOS a button of a window that is not active (this one never is, and
  // the agent's window behind it usually is not either) is drawn disabled
  // whatever its state: the lock did not show. The buttons are drawn by their
  // own state instead: dimmed while locked (SetEnabled(false)).
  for (views::MdTextButton* button : Buttons()) {
    button_look::FollowOwnState(button);
  }
  shown_at_ = base::TimeTicks::Now();
  allow_for_session_protector_.VisibilityChanged(true);
  // A picture-in-picture window over the dialog: no answer counts meanwhile.
  occlusion_observation_ =
      std::make_unique<ScopedPictureInPictureOcclusionObservation>(this);
  occlusion_observation_->Observe(widget_.get());
  const bool attention = platform::RequestAttentionIfInactive();
  unlock_timer_.Start(FROM_HERE, kLock,
                      base::BindOnce(&ConfirmDialog::Unlock,
                                     base::Unretained(this)));

  if (hooks) {
    focus_.Set("keyWindowProfileAt0", KeyWindowProfile());
    focus_.Set("appActiveAt0", platform::AppIsActive());
    focus_.Set("attention", attention);
    sample_timer_.Start(FROM_HERE, kFocusSample,
                        base::BindOnce(&ConfirmDialog::SampleFocus,
                                       base::Unretained(this)));
    base::DictValue shown;
    shown.Set("kind", "confirm_shown");
    shown.Set("confirmId", request_.confirm_id);
    shown.Set("profile", profile_);
    shown.Set("dialogKind", KindName());
    if (views::MdTextButton* deny = delegate_->GetCancelButton()) {
      shown.Set("defaultButtonStyle",
                *button_look::Describe(*deny).FindString("style"));
      shown.Set("defaultButtonIsDefault", deny->GetIsDefault());
    }
    // Return must never press the approve button.
    if (views::MdTextButton* approve = delegate_->GetOkButton()) {
      shown.Set("approveIsDefault", approve->GetIsDefault());
    }
    shown.Set("buttonsLookLocked", ButtonsLook());
    shown.Set("paintsAsActive", PaintsAsActive());
    test_hooks::LogDialog(shown);
    // An account change has no session: its hook entry is named by its
    // sentence.
    std::optional<std::string> hook = test_hooks::AnswerFor(
        request_.kind == ConfirmKind::kAccount ? request_.summary
                                               : request_.session_name);
    std::optional<ConfirmAnswer> answer =
        hook ? AnswerOf(*hook) : std::nullopt;
    // Only a button the dialog has.
    if (answer == ConfirmAnswer::kAllowForSession &&
        !request_.offer_allow_for_session) {
      answer = std::nullopt;
    }
    if (answer) {
      hook_timer_.Start(FROM_HERE, test_hooks::AnswerAfter(),
                        base::BindOnce(&ConfirmDialog::Press,
                                       base::Unretained(this), *answer,
                                       "hook"));
    }
    // Clicks a person might make on the dialog, through the widget's own
    // event path.
    const auto send_at = [this](base::TimeDelta at, const std::string& button,
                                ui::EventType type) {
      auto timer = std::make_unique<base::OneShotTimer>();
      timer->Start(FROM_HERE, at,
                   base::BindOnce(&ConfirmDialog::SendTestMouse,
                                  base::Unretained(this), button, type));
      input_timers_.push_back(std::move(timer));
    };
    for (const test_hooks::Click& click : test_hooks::InputAt()) {
      send_at(click.press, click.button, ui::EventType::kMousePressed);
      send_at(click.release, click.button, ui::EventType::kMouseReleased);
    }
  }
  return true;
}

void ConfirmDialog::LockInputHandler::OnKeyEvent(ui::KeyEvent* event) {
  if (event->type() == ui::EventType::kKeyPressed) {
    dialog_->OnInputDuringLock();
    dialog_->OnKeyDown();
  }
}

void ConfirmDialog::LockInputHandler::OnMouseEvent(ui::MouseEvent* event) {
  const bool left =
      (event->changed_button_flags() & ui::EF_LEFT_MOUSE_BUTTON) != 0;
  if (event->type() == ui::EventType::kMousePressed) {
    dialog_->OnInputDuringLock();
    if (left) {
      dialog_->OnMouseDown();
    }
  } else if (event->type() == ui::EventType::kMouseReleased && left) {
    dialog_->OnMouseUp();
  }
}

void ConfirmDialog::LockInputHandler::OnGestureEvent(
    ui::GestureEvent* event) {
  if (event->type() == ui::EventType::kGestureTapDown) {
    dialog_->OnInputDuringLock();
  }
}

void ConfirmDialog::OnInputDuringLock() {
  if (state_ != State::kOpen || !locked_) {
    return;
  }
  ++lock_inputs_;
  // Unlocked once there has been no input for kQuiet, and not before kLock.
  const base::TimeDelta left =
      std::max(kQuiet, kLock - (base::TimeTicks::Now() - shown_at_));
  unlock_timer_.Start(FROM_HERE, left,
                      base::BindOnce(&ConfirmDialog::Unlock,
                                     base::Unretained(this)));
}

void ConfirmDialog::OnMouseDown() {
  mouse_press_refused_ = !WhyIgnored().empty();
  ++mouse_presses_;
}

void ConfirmDialog::OnMouseUp() {
  // After the button took this release: what comes next without a mouse (a
  // key, an accessibility action) is judged by itself.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&ConfirmDialog::ForgetMousePress,
                                weak_factory_.GetWeakPtr(), mouse_presses_));
}

void ConfirmDialog::ForgetMousePress(int press) {
  if (press == mouse_presses_) {
    mouse_press_refused_ = false;
  }
}

void ConfirmDialog::OnKeyDown() {
  // (A release may never come: another window took the mouse.)
  if (!platform::IsMouseButtonDown()) {
    mouse_press_refused_ = false;
  }
}

void ConfirmDialog::SendTestMouse(const std::string& button,
                                  ui::EventType type) {
  if (!widget_ || state_ != State::kOpen) {
    return;
  }
  views::MdTextButton* target =
      button == "deny"              ? delegate_->GetCancelButton()
      : button == "allowForSession" ? allow_for_session_button_.get()
                                    : delegate_->GetOkButton();
  if (!target) {
    return;
  }
  // At the button's middle, as the window system hands one to the widget.
  const gfx::Point at =
      target->ConvertRectToWidget(target->GetLocalBounds()).CenterPoint();
  ui::MouseEvent event(type, at, at, base::TimeTicks::Now(),
                       ui::EF_LEFT_MOUSE_BUTTON, ui::EF_LEFT_MOUSE_BUTTON);
  widget_->OnMouseEvent(&event);
}

void ConfirmDialog::OnAllowForSessionPressed(const ui::Event& event) {
  // As the dialog's own buttons: not a click too soon after it showed or
  // after another one.
  if (allow_for_session_protector_.IsPossiblyUnintendedInteraction(
          event, /*allow_key_events=*/true)) {
    Ignored("unintended");
    return;
  }
  Press(ConfirmAnswer::kAllowForSession, "button");
}

void ConfirmDialog::OnOcclusionStateChanged(bool occluded) {
  if (occluded_ && !occluded) {
    // Uncovered: as just unlocked.
    unlocked_at_ = base::TimeTicks::Now();
    if (views::DialogClientView* client = delegate_->GetDialogClientView()) {
      client->TriggerInputProtection();
    }
    allow_for_session_protector_.MaybeUpdateViewProtectedTimeStamp(true);
  }
  occluded_ = occluded;
}

void ConfirmDialog::Ignored(std::string_view why) {
  ignored_.Append(why);
}

std::string_view ConfirmDialog::WhyIgnored() const {
  if (locked_) {
    return "locked";
  }
  if (base::TimeTicks::Now() - unlocked_at_ < kAfterUnlock) {
    return "just_unlocked";
  }
  if (occluded_) {
    return "occluded";
  }
  return "";
}

void ConfirmDialog::Press(ConfirmAnswer answer, std::string_view by) {
  if (state_ != State::kOpen) {
    return;
  }
  if (std::string_view why = WhyIgnored(); !why.empty()) {
    Ignored(why);
    return;
  }
  if (by == "button" && mouse_press_refused_) {
    Ignored("press_began_locked");
    return;
  }
  Finish(answer, by, "answered");
}

void ConfirmDialog::Deny(std::string_view why) {
  Finish(ConfirmAnswer::kDeny, "", why);
}

void ConfirmDialog::WindowGone() {
  // A remote confirmation is answered by a person here, or by the remote's own
  // time limit and screen: its window going (the browser quitting) answers
  // nothing, or the remote would take the deny as a person's. Others are
  // denied (a command of this machine's).
  if (request_.kind != ConfirmKind::kRemoteCommand) {
    Deny("window_closed");
    return;
  }
  if (state_ != State::kOpen) {
    return;
  }
  Log(std::nullopt, "", "window_closed");
  state_ = State::kClosed;
  StopTimers();
  done_.Reset();
  // As after an answer: not from inside the widget's own close.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&ConfirmDialog::DestroyWidget,
                                weak_factory_.GetWeakPtr()));
}

void ConfirmDialog::Finish(ConfirmAnswer answer,
                           std::string_view by,
                           std::string_view why) {
  if (state_ != State::kOpen) {
    return;
  }
  state_ = State::kAnswered;
  StopTimers();
  Log(answer, by, why);
  // Not from inside the widget's own event handling: `done` may delete this.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&ConfirmDialog::RunDone,
                                weak_factory_.GetWeakPtr(), answer));
}

void ConfirmDialog::RunDone(ConfirmAnswer answer) {
  DestroyWidget();
  // May delete this.
  std::move(done_).Run(answer);
}

void ConfirmDialog::Close(std::string_view why) {
  weak_factory_.InvalidateWeakPtrs();
  if (state_ == State::kOpen) {
    Log(std::nullopt, "", why);
  }
  state_ = State::kClosed;
  StopTimers();
  done_.Reset();
  DestroyWidget();
}

void ConfirmDialog::StopTimers() {
  unlock_timer_.Stop();
  sample_timer_.Stop();
  hook_timer_.Stop();
  input_timers_.clear();
}

void ConfirmDialog::DestroyWidget() {
  if (widget_ && lock_input_handler_) {
    widget_->GetRootView()->RemovePreTargetHandler(lock_input_handler_.get());
  }
  lock_input_handler_.reset();
  occlusion_observation_.reset();
  widget_observation_.Reset();
  allow_for_session_button_ = nullptr;
  widget_.reset();
}

void ConfirmDialog::OnWidgetClosing(views::Widget* widget) {
  // Its window closing closes it.
  WindowGone();
}

void ConfirmDialog::OnWidgetDestroying(views::Widget* widget) {
  WindowGone();
  if (lock_input_handler_) {
    widget->GetRootView()->RemovePreTargetHandler(lock_input_handler_.get());
    lock_input_handler_.reset();
  }
  widget_observation_.Reset();
  allow_for_session_button_ = nullptr;
}

void ConfirmDialog::Unlock() {
  if (state_ != State::kOpen || !delegate_) {
    return;
  }
  locked_ = false;
  unlocked_at_ = base::TimeTicks::Now();
  // The dialog's own click protection starts again from now.
  if (views::DialogClientView* client = delegate_->GetDialogClientView()) {
    client->TriggerInputProtection();
  }
  allow_for_session_protector_.MaybeUpdateViewProtectedTimeStamp(true);
  delegate_->SetButtonEnabled(DialogButton::kOk, true);
  delegate_->SetButtonEnabled(DialogButton::kCancel, true);
  if (allow_for_session_button_) {
    allow_for_session_button_->SetEnabled(true);
  }
  if (test_hooks::Enabled()) {
    base::DictValue unlocked;
    unlocked.Set("kind", "confirm_unlocked");
    unlocked.Set("confirmId", request_.confirm_id);
    unlocked.Set("buttonsLookUnlocked", ButtonsLook());
    unlocked.Set("paintsAsActive", PaintsAsActive());
    test_hooks::LogDialog(unlocked);
  }
}

std::vector<views::MdTextButton*> ConfirmDialog::Buttons() const {
  std::vector<views::MdTextButton*> buttons;
  if (!delegate_) {
    return buttons;
  }
  for (views::MdTextButton* button :
       {delegate_->GetOkButton(), delegate_->GetCancelButton(),
        allow_for_session_button_.get()}) {
    if (button) {
      buttons.push_back(button);
    }
  }
  return buttons;
}

bool ConfirmDialog::PaintsAsActive() const {
  return widget_ &&
         (widget_->ShouldPaintAsActive() ||
          (widget_->parent() && widget_->parent()->ShouldPaintAsActive()));
}

base::ListValue ConfirmDialog::ButtonsLook() const {
  base::ListValue look;
  for (views::MdTextButton* button : Buttons()) {
    look.Append(button_look::Describe(*button));
  }
  return look;
}

std::string_view ConfirmDialog::KindName() const {
  switch (request_.kind) {
    case ConfirmKind::kCommand:
      return "command";
    case ConfirmKind::kRemoteCommand:
      return "remote";
    case ConfirmKind::kAccount:
      return "account";
  }
}

void ConfirmDialog::SampleFocus() {
  focus_.Set("keyWindowProfileAt200ms", KeyWindowProfile());
  focus_.Set("appActiveAt200ms", platform::AppIsActive());
}

void ConfirmDialog::Log(std::optional<ConfirmAnswer> answer,
                        std::string_view by,
                        std::string_view why) {
  if (!test_hooks::Enabled()) {
    return;
  }
  base::DictValue entry;
  entry.Set("kind", "confirm");
  entry.Set("confirmId", request_.confirm_id);
  entry.Set("sessionId", request_.session_id);
  entry.Set("profile", profile_);
  entry.Set("lines", lines_.Clone());
  entry.Set("buttons", buttons_.Clone());
  entry.Set("defaultButton",
            base::UTF16ToUTF8(request_.kind == ConfirmKind::kAccount
                                  ? kAccountDenyLabel
                                  : kDenyLabel));
  entry.Set("dialogKind", KindName());
  entry.Merge(focus_.Clone());
  if (answer) {
    entry.Set("pressed", AnswerName(*answer));
  } else {
    entry.Set("pressed", base::Value());
  }
  if (!by.empty()) {
    entry.Set("by", by);
  }
  entry.Set("closed", why);
  if (!ignored_.empty()) {
    entry.Set("ignored", ignored_.front().Clone());
    entry.Set("ignoredAll", ignored_.Clone());
  }
  entry.Set("lockInputs", lock_inputs_);
  test_hooks::LogDialog(entry);
}

}  // namespace pegboard
