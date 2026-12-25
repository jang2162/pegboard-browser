// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/ui/daemon_notice.h"

#include <algorithm>
#include <optional>
#include <utility>

#include "base/functional/bind.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "chrome/browser/ui/browser_window/public/desktop_browser_window_capabilities.h"
#include "chrome/browser/ui/browser_window/public/global_browser_collection.h"
#include "pegboard/common/agent_profile.h"
#include "pegboard/ui/button_look.h"
#include "pegboard/ui/platform.h"
#include "pegboard/ui/test_hooks.h"
#include "pegboard/ui/window_focus.h"
#include "ui/base/base_window.h"
#include "ui/base/mojom/dialog_button.mojom.h"
#include "ui/base/mojom/ui_base_types.mojom-shared.h"
#include "ui/base/ui_base_types.h"
#include "ui/views/controls/button/md_text_button.h"
#include "ui/views/controls/label.h"
#include "ui/views/layout/layout_provider.h"
#include "ui/views/style/typography.h"
#include "ui/views/window/dialog_delegate.h"

namespace pegboard {

namespace {

using ui::mojom::DialogButton;

constexpr char16_t kTitle[] = u"Pegboard 에이전트 데몬이 종료되었습니다";
constexpr char16_t kBody[] =
    u"1분 안에 네 번 종료되어 자동으로 다시 시작하지 않습니다. 에이전트 "
    u"기능을 사용하려면 다시 시작하세요.";
constexpr char16_t kRestartLabel[] = u"다시 시작";
constexpr char16_t kCloseLabel[] = u"닫기";

// When the test hook's log samples the key window a second time.
constexpr base::TimeDelta kFocusSample = base::Milliseconds(200);
// 다시 시작 is disabled this long after the notice shows (the confirmation
// dialog's kLock).
constexpr base::TimeDelta kLock = base::Seconds(1);
// A window that is not on screen yet (just made) is tried again this often,
// this many times; then the notice goes over it anyway.
constexpr base::TimeDelta kRetry = base::Milliseconds(250);
constexpr int kMaxRetries = 20;
// How far below the top of the window the notice sits (under its toolbar).
constexpr int kTopOffset = 90;

// A person's normal window that is not closing: not an agent profile's (by the
// agent profile rule, of the original profile for an incognito window).
bool IsPersonsWindow(BrowserWindowInterface* browser) {
  if (!browser || browser->GetType() != BrowserWindowInterface::TYPE_NORMAL ||
      browser->capabilities()->IsAttemptingToCloseBrowser()) {
    return false;
  }
  Profile* profile = browser->GetProfile();
  return profile && !IsAgentDirectoryName(
                        profile->GetOriginalProfile()->GetBaseName().AsUTF8Unsafe());
}

bool IsOnScreen(BrowserWindowInterface* browser) {
  ui::BaseWindow* window = browser->GetWindow();
  return window && window->IsVisible() && !window->IsMinimized();
}

}  // namespace

DaemonNotice::DaemonNotice(base::OnceClosure restart)
    : DaemonNotice(NoticeText{kTitle, kBody, kRestartLabel, "restart",
                              "daemon_stopped", "daemon_notice_closed"},
                   std::move(restart),
                   base::OnceClosure()) {}

DaemonNotice::DaemonNotice(NoticeText text,
                           base::OnceClosure accept,
                           base::OnceClosure closed)
    : text_(std::move(text)),
      restart_(std::move(accept)),
      closed_(std::move(closed)) {
  browsers_observation_.Observe(GlobalBrowserCollection::GetInstance());
  TryShow();
}

DaemonNotice::~DaemonNotice() {
  Close("destroyed");
}

void DaemonNotice::OnBrowserCreated(BrowserWindowInterface* browser) {
  if (state_ != State::kWaiting || !IsPersonsWindow(browser)) {
    return;
  }
  retries_ = 0;
  // Not from inside the window's creation.
  retry_timer_.Start(FROM_HERE, base::TimeDelta(),
                     base::BindOnce(&DaemonNotice::TryShow,
                                    base::Unretained(this)));
}

void DaemonNotice::TryShow() {
  if (state_ != State::kWaiting) {
    return;
  }
  BrowserWindowInterface* on_screen = nullptr;
  BrowserWindowInterface* any = nullptr;
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
      [&](BrowserWindowInterface* browser) {
        if (!IsPersonsWindow(browser)) {
          return true;
        }
        if (!any) {
          any = browser;
        }
        if (IsOnScreen(browser)) {
          on_screen = browser;
          return false;
        }
        return true;
      });
  BrowserWindowInterface* over = on_screen;
  if (!over && any && retries_ >= kMaxRetries) {
    over = any;
  }
  if (over && ShowOver(over)) {
    return;
  }
  if (any && retries_ < kMaxRetries) {
    ++retries_;
    retry_timer_.Start(FROM_HERE, kRetry,
                       base::BindOnce(&DaemonNotice::TryShow,
                                      base::Unretained(this)));
  }
  // Otherwise the next person's window that opens (OnBrowserCreated).
}

bool DaemonNotice::ShowOver(BrowserWindowInterface* browser) {
  ui::BaseWindow* window = browser->GetWindow();
  views::Widget* parent =
      window ? views::Widget::GetWidgetForNativeWindow(window->GetNativeWindow())
             : nullptr;
  if (!parent) {
    return false;
  }
  // What is left of an earlier showing (its window closed): the widget before
  // its delegate.
  widget_observation_.Reset();
  widget_.reset();
  delegate_.reset();
  views::LayoutProvider* layout = views::LayoutProvider::Get();
  const int width =
      layout->GetDistanceMetric(views::DISTANCE_MODAL_DIALOG_PREFERRED_WIDTH);
  const gfx::Insets margins = layout->GetDialogInsetsForContentType(
      views::DialogContentType::kText, views::DialogContentType::kText);

  delegate_ = std::make_unique<views::DialogDelegate>();
  delegate_->SetOwnershipOfNewWidget(
      views::Widget::InitParams::CLIENT_OWNS_WIDGET);
  delegate_->SetModalType(ui::mojom::ModalType::kNone);
  delegate_->SetTitle(text_.title);
  delegate_->SetShowCloseButton(false);
  delegate_->set_fixed_width(width);
  delegate_->set_margins(margins);
  auto body = std::make_unique<views::Label>(
      text_.body, views::style::CONTEXT_DIALOG_BODY_TEXT,
      views::style::STYLE_PRIMARY);
  body->SetMultiLine(true);
  body->SetHorizontalAlignment(gfx::ALIGN_LEFT);
  body->SetMaximumWidth(width - margins.width());
  delegate_->SetContentsView(std::move(body));
  delegate_->SetButtons(static_cast<int>(DialogButton::kOk) |
                        static_cast<int>(DialogButton::kCancel));
  delegate_->SetButtonLabel(DialogButton::kOk, text_.accept);
  delegate_->SetButtonLabel(DialogButton::kCancel, kCloseLabel);
  // Return closes it; restarting takes the button. 닫기 is also drawn as the
  // default button (prominent): on macOS views never makes a cancel button the
  // default one itself.
  delegate_->SetDefaultButton(static_cast<int>(DialogButton::kCancel));
  delegate_->SetButtonStyle(DialogButton::kCancel, ui::ButtonStyle::kProminent);
  delegate_->SetAcceptCallbackWithClose(base::BindRepeating(
      [](DaemonNotice* n) {
        n->Press(true, "button");
        return false;
      },
      base::Unretained(this)));
  // 닫기, Return (the default button) and Esc.
  delegate_->SetCancelCallbackWithClose(base::BindRepeating(
      [](DaemonNotice* n) {
        n->Press(false, "button");
        return false;
      },
      base::Unretained(this)));

  delegate_->SetButtonEnabled(DialogButton::kOk, false);
  locked_ = true;

  const bool hooks = test_hooks::Enabled();
  if (hooks) {
    focus_.Set("keyWindowProfileBefore", KeyWindowProfile());
    focus_.Set("appActiveBefore", platform::AppIsActive());
  }
  widget_.reset(views::DialogDelegate::CreateDialogWidget(
      delegate_.get(), gfx::NativeWindow(), parent->GetNativeView()));
  if (!widget_) {
    delegate_.reset();
    return false;
  }
  widget_observation_.Observe(widget_.get());
  const gfx::Rect over = parent->GetWindowBoundsInScreen();
  const gfx::Size size = widget_->GetRootView()->GetPreferredSize({});
  widget_->SetBounds(gfx::Rect(
      over.x() + (over.width() - size.width()) / 2,
      over.y() + std::max(0, std::min(kTopOffset,
                                      over.height() - size.height())),
      size.width(), size.height()));
  // Never Show(): that makes the notice the key window and activates the app.
  widget_->ShowInactive();
  // Drawn by their own state although the notice's window is never active
  // (button_look.h): 다시 시작 dimmed only during its lock.
  for (views::MdTextButton* button :
       {delegate_->GetOkButton(), delegate_->GetCancelButton()}) {
    if (button) {
      button_look::FollowOwnState(button);
    }
  }
  state_ = State::kShown;
  stopped_logged_ = false;
  profile_ = ProfileDirectoryOf(browser);
  unlock_timer_.Start(FROM_HERE, kLock,
                      base::BindOnce(&DaemonNotice::Unlock,
                                     base::Unretained(this)));
  browsers_observation_.Reset();
  const bool attention = platform::RequestAttentionIfInactive();

  if (hooks) {
    focus_.Set("keyWindowProfileAt0", KeyWindowProfile());
    focus_.Set("appActiveAt0", platform::AppIsActive());
    focus_.Set("attention", attention);
    sample_timer_.Start(FROM_HERE, kFocusSample,
                        base::BindOnce(&DaemonNotice::SampleFocus,
                                       base::Unretained(this)));
    // The answer hook: "*=<accept answer>" or "*=close" (any other name does
    // not fit: the notice is of no session).
    std::optional<std::string> answer = test_hooks::AnswerFor(std::string());
    if (answer == text_.accept_answer || answer == "close") {
      // After the focus sample (and, for 다시 시작, the lock).
      hook_timer_.Start(FROM_HERE,
                        std::max(test_hooks::AnswerAfter(),
                                 kFocusSample + base::Milliseconds(100)),
                        base::BindOnce(&DaemonNotice::Press,
                                       base::Unretained(this),
                                       *answer == text_.accept_answer, "hook"));
    }
  }
  return true;
}

void DaemonNotice::Unlock() {
  locked_ = false;
  if (state_ == State::kShown && delegate_) {
    delegate_->SetButtonEnabled(DialogButton::kOk, true);
  }
}

void DaemonNotice::SampleFocus() {
  if (state_ != State::kShown) {
    return;
  }
  focus_.Set("keyWindowProfileAt200ms", KeyWindowProfile());
  focus_.Set("appActiveAt200ms", platform::AppIsActive());
  LogStopped();
}

void DaemonNotice::LogStopped() {
  if (stopped_logged_ || !test_hooks::Enabled()) {
    return;
  }
  stopped_logged_ = true;
  base::DictValue entry;
  entry.Set("kind", text_.shown_kind);
  entry.Set("profile", profile_);
  base::ListValue look;
  if (delegate_) {
    for (views::MdTextButton* button :
         {delegate_->GetOkButton(), delegate_->GetCancelButton()}) {
      if (button) {
        look.Append(button_look::Describe(*button));
      }
    }
  }
  entry.Set("buttonsLook", std::move(look));
  entry.Merge(focus_.Clone());
  test_hooks::LogDialog(entry);
}

void DaemonNotice::Press(bool restart, std::string_view by) {
  if (state_ != State::kShown) {
    return;
  }
  if (restart && locked_) {
    return;
  }
  const std::string pressed = restart ? text_.accept_answer : "close";
  state_ = State::kClosed;
  LogStopped();
  sample_timer_.Stop();
  hook_timer_.Stop();
  unlock_timer_.Stop();
  LogClosed(pressed, by, "answered");
  // Not from inside the widget's own event handling: `restart` may delete
  // this.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&DaemonNotice::Finish,
                                weak_factory_.GetWeakPtr(), restart));
}

void DaemonNotice::Finish(bool restart) {
  widget_observation_.Reset();
  widget_.reset();
  delegate_.reset();
  base::OnceClosure run = restart ? std::move(restart_) : std::move(closed_);
  if (!run) {
    return;
  }
  // May delete this.
  std::move(run).Run();
}

void DaemonNotice::Close(std::string_view why) {
  weak_factory_.InvalidateWeakPtrs();
  if (state_ == State::kShown) {
    LogStopped();
    LogClosed("", "", why);
  }
  state_ = State::kClosed;
  retry_timer_.Stop();
  sample_timer_.Stop();
  hook_timer_.Stop();
  unlock_timer_.Stop();
  restart_.Reset();
  closed_.Reset();
  browsers_observation_.Reset();
  widget_observation_.Reset();
  widget_.reset();
  delegate_.reset();
}

void DaemonNotice::OnWidgetDestroying(views::Widget* widget) {
  // Its window closed: the notice went with it (no restart).
  widget_observation_.Reset();
  if (state_ != State::kShown) {
    return;
  }
  LogStopped();
  sample_timer_.Stop();
  hook_timer_.Stop();
  unlock_timer_.Stop();
  if (browser_shutdown::IsTryingToQuit()) {
    LogClosed("", "", "window_closed");
    state_ = State::kClosed;
    return;
  }
  // The browser goes on (the person closed that window): the next person's
  // window gets the notice. The widget and its delegate go in a task of their
  // own (not from inside the widget's destruction).
  LogClosed("", "", "window_closed_waiting");
  state_ = State::kWaiting;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(&DaemonNotice::WaitAgain, weak_factory_.GetWeakPtr()));
}

void DaemonNotice::WaitAgain() {
  if (state_ != State::kWaiting) {
    return;
  }
  widget_.reset();
  delegate_.reset();
  focus_.clear();
  retries_ = 0;
  if (!browsers_observation_.IsObserving()) {
    browsers_observation_.Observe(GlobalBrowserCollection::GetInstance());
  }
  TryShow();
}

void DaemonNotice::LogClosed(std::string_view pressed,
                             std::string_view by,
                             std::string_view why) {
  if (!test_hooks::Enabled()) {
    return;
  }
  base::DictValue entry;
  entry.Set("kind", text_.closed_kind);
  entry.Set("profile", profile_);
  if (pressed.empty()) {
    entry.Set("pressed", base::Value());
  } else {
    entry.Set("pressed", pressed);
  }
  if (!by.empty()) {
    entry.Set("by", by);
  }
  entry.Set("closed", why);
  test_hooks::LogDialog(entry);
}

}  // namespace pegboard
