// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_UI_CONFIRM_DIALOG_H_
#define PEGBOARD_UI_CONFIRM_DIALOG_H_

#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "chrome/browser/picture_in_picture/picture_in_picture_occlusion_observer.h"
#include "ui/events/event_handler.h"
#include "ui/events/types/event_type.h"
#include "ui/views/input_event_activation_protector.h"
#include "ui/views/widget/widget.h"
#include "ui/views/widget/widget_observer.h"

class BrowserWindowInterface;
class ScopedPictureInPictureOcclusionObservation;

namespace views {
class DialogDelegate;
class MdTextButton;
}  // namespace views

namespace pegboard {

enum class ConfirmAnswer { kApprove, kDeny, kAllowForSession };

// The wire names of Pegboard.confirmationAnswered: "approve", "deny",
// "allowForSession".
std::string_view AnswerName(ConfirmAnswer answer);
std::optional<ConfirmAnswer> AnswerOf(std::string_view name);

// What a dialog asks (pegboard_protocol.pdl requestConfirmation `kind`):
// a command of this machine's agent session (3b), a command of a remote
// session under its relay's name, or a change of the account (phase 5a,
// docs/plans/phase5-notes/ui-protocol-5a.md section 4).
enum class ConfirmKind { kCommand, kRemoteCommand, kAccount };

// Pegboard.requestConfirmation's parameters (pegboard_protocol.pdl), as the
// domain checked them. `details` in the daemon's order.
struct ConfirmRequest {
  ConfirmRequest();
  ConfirmRequest(ConfirmRequest&&);
  ConfirmRequest& operator=(ConfirmRequest&&);
  ~ConfirmRequest();

  ConfirmRequest Clone() const;

  std::string confirm_id;
  ConfirmKind kind = ConfirmKind::kCommand;
  // Commands (kCommand, kRemoteCommand). For a remote one the profile
  // directory is the remote machine's (shown only).
  std::string session_id;
  std::string session_name;
  std::string profile_directory;
  // "upload" or "state".
  std::string action_class;
  // kRemoteCommand: the relay's member id and its name.
  std::string relay;
  std::string relay_name;
  // kAccount: the change in one sentence.
  std::string summary;
  // (label, value)
  std::vector<std::pair<std::string, std::string>> details;
  bool offer_allow_for_session = false;
};

// A person's confirmation: a dialog of browser UI (not web content), a child
// window over `browser`'s window. It is shown without activating anything: no
// app activation, no window brought to the front, no key window change. (Not
// window-modal: on macOS that is a sheet, which AppKit makes the key window.) When the app is not the active
// one the Dock icon bounces once.
//
// Its buttons are 허용 (approve), 거부 (deny: it has the initial focus, and Esc
// is 거부) and, when offered, 이 세션에서 계속 허용 (allowForSession), all drawn
// alike. Return presses none but the focused one. An
// account change's are 승인 (approve) and 취소 (deny, as 거부), its
// sentence's quoted names each in an isolate of their own. A remote session's
// command has its own title (원격 기기의 에이전트가 허용을 요청합니다) and the
// large line "원격: <relay's name> (<relay's member ID>)" first, then what a
// local one shows, with the remote machine's profile directory.
// Every press is ignored while it is locked: for at least 1 s after it is
// shown and until 500 ms have passed without a key or a click on it (so a
// person clicking or typing on and on, at a spot a page made them click, does
// not answer it), then for 500 ms more once its buttons are enabled, and while
// a picture-in-picture window covers it (and 500 ms after). A mouse press
// counts by when it began as well as by when it ended.
//
// `done` runs once, in a task of its own, with the answer; the dialog closing
// in any other way than Close() (its window or tab closing, Deny()) is kDeny.
// It never runs after Close() or the dialog's destruction.
class ConfirmDialog : public views::WidgetObserver,
                      public PictureInPictureOcclusionObserver {
 public:
  using Done = base::OnceCallback<void(ConfirmAnswer)>;

  // The dialog on `browser`'s window; nullptr when it cannot be shown there.
  static std::unique_ptr<ConfirmDialog> Show(BrowserWindowInterface* browser,
                                             ConfirmRequest request,
                                             Done done);

  ConfirmDialog(const ConfirmDialog&) = delete;
  ConfirmDialog& operator=(const ConfirmDialog&) = delete;
  // As Close("destroyed").
  ~ConfirmDialog() override;

  // Closes it without an answer (`why` goes to the test hook's log).
  void Close(std::string_view why);
  // Closes it with kDeny, as closing it would (also during the lock).
  void Deny(std::string_view why);

  // views::WidgetObserver:
  void OnWidgetClosing(views::Widget* widget) override;
  void OnWidgetDestroying(views::Widget* widget) override;

  // PictureInPictureOcclusionObserver:
  void OnOcclusionStateChanged(bool occluded) override;

 private:
  // Sees the keys and clicks on the dialog (a pre-target handler of its root
  // view) before any of its views does.
  class LockInputHandler : public ui::EventHandler {
   public:
    explicit LockInputHandler(ConfirmDialog* dialog) : dialog_(dialog) {}
    void OnKeyEvent(ui::KeyEvent* event) override;
    void OnMouseEvent(ui::MouseEvent* event) override;
    void OnGestureEvent(ui::GestureEvent* event) override;

   private:
    raw_ptr<ConfirmDialog> dialog_;
  };

  enum class State { kOpen, kAnswered, kClosed };

  ConfirmDialog(ConfirmRequest request, Done done);

  bool Open(BrowserWindowInterface* browser);
  // A button (or the answer hook, `by` "hook"): ignored while locked.
  void Press(ConfirmAnswer answer, std::string_view by);
  void OnAllowForSessionPressed(const ui::Event& event);
  // A key or a click during the lock: it lasts kQuiet more from now.
  void OnInputDuringLock();
  // The left mouse button went down, or up, on the dialog, or a key did:
  // whether the press could answer when it began goes with its release.
  void OnMouseDown();
  void OnMouseUp();
  void ForgetMousePress(int press);
  void OnKeyDown();
  // Why no press may answer now ("locked", "just_unlocked", "occluded"), or
  // "" when one may.
  std::string_view WhyIgnored() const;
  // The test hook's clicks (PEGBOARD_TEST_DIALOG_INPUT_AT_MS): the mouse
  // button pressed or released on `button` ("approve", "deny",
  // "allowForSession"), handed to the widget as a person's would come.
  void SendTestMouse(const std::string& button, ui::EventType type);
  void Ignored(std::string_view why);
  void StopTimers();
  void Finish(ConfirmAnswer answer, std::string_view by, std::string_view why);
  // Its window closed or is being destroyed (Deny, or for a remote one no
  // answer).
  void WindowGone();
  void RunDone(ConfirmAnswer answer);
  void Unlock();
  void SampleFocus();
  // The dialog's buttons (허용, 거부, and 이 세션에서 계속 허용 when offered).
  std::vector<views::MdTextButton*> Buttons() const;
  // Test hooks: how each button is drawn now (its style and visual state).
  base::ListValue ButtonsLook() const;
  // Test hooks: whether views draws the dialog as in an active window (it or
  // the agent's window behind it).
  bool PaintsAsActive() const;
  void DestroyWidget();
  // The test hooks' name of its kind: command, remote or account.
  std::string_view KindName() const;
  void Log(std::optional<ConfirmAnswer> answer,
           std::string_view by,
           std::string_view why);

  const ConfirmRequest request_;
  Done done_;
  State state_ = State::kOpen;
  std::string profile_;
  base::TimeTicks shown_at_;
  // What the test hook's log records (only with test hooks on).
  base::ListValue lines_;
  base::ListValue buttons_;
  base::DictValue focus_;
  base::ListValue ignored_;
  int lock_inputs_ = 0;
  bool locked_ = true;
  base::TimeTicks unlocked_at_;
  bool occluded_ = false;
  // The mouse press under way began while no press could answer.
  bool mouse_press_refused_ = false;
  int mouse_presses_ = 0;
  views::InputEventActivationProtector allow_for_session_protector_;

  // The widget goes before its delegate.
  std::unique_ptr<views::DialogDelegate> delegate_;
  std::unique_ptr<views::Widget> widget_;
  raw_ptr<views::MdTextButton> allow_for_session_button_ = nullptr;
  base::ScopedObservation<views::Widget, views::WidgetObserver>
      widget_observation_{this};
  base::OneShotTimer unlock_timer_;
  base::OneShotTimer sample_timer_;
  base::OneShotTimer hook_timer_;
  std::vector<std::unique_ptr<base::OneShotTimer>> input_timers_;
  std::unique_ptr<LockInputHandler> lock_input_handler_;
  std::unique_ptr<ScopedPictureInPictureOcclusionObservation>
      occlusion_observation_;
  base::WeakPtrFactory<ConfirmDialog> weak_factory_{this};
};

}  // namespace pegboard

#endif  // PEGBOARD_UI_CONFIRM_DIALOG_H_
