// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_WEBUI_UI_HANDLER_H_
#define PEGBOARD_WEBUI_UI_HANDLER_H_

#include <string>
#include <vector>

#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "content/public/browser/web_ui_message_handler.h"
#include "pegboard/webui/ui_broker.h"

namespace content {
class WebContents;
}

namespace pegboard::webui {

// chrome://pegboard's messages (chrome.send, cr.js sendWithPromise):
// - ready [callbackId] -> {connected, captured}: the page's script is up.
// - request [callbackId, method, paramsJson] -> the daemon's answer, or a
//   rejection {code, message}. Only methods of kUiMethods; a change only when
//   this frame consumes a person's input (user activation) for it and the page
//   has settled (too_soon: less than a second since its document loaded, its
//   tab came forward or its window became active); a read not while the tab
//   is being captured (being_captured: tab capture, screen sharing of the
//   tab, thumbnails).
// - showSession [callbackId, sessionId] -> {shown}: brings the session's tab
//   forward when it is an agent profile's (never a person's tab); needs a
//   click.
// - copy [callbackId, text] -> {}: plain text of at most 4 KiB to the
//   clipboard (a visited address), without control, format or invisible
//   characters (what is copied is what is shown); needs a click.
// Clicks (showSession, copy) settle as changes do.
// The live remote screen (phase 5 task 10b, design 6.6, S16; failure condition
// 10): remote.screen.control is a change, and a sent one gives this page the
// grant to send input; remote.screen.input needs that grant and the tab in
// front and not captured (control_off), and for a press (down, click,
// keydown, or events it cannot read) a person's input to this frame within the
// last seconds, not consumed (needs_click). The grant ends, and every live
// screen's control is let go (remote.screen.release without a stream), when
// the tab leaves the front, its window stops being the active one, the tab is
// captured, or the page goes. remote.screen.release and remote.screen.close
// are never refused.
// Listeners: pegboard-changed (topics), pegboard-connection (bool),
// pegboard-capture (bool: the tab is being captured; reads are refused),
// pegboard-control (false: the browser let go of the live screen's control).
class UiHandler : public content::WebUIMessageHandler,
                  public UiBroker::Observer {
public:
  UiHandler();
  UiHandler(const UiHandler &) = delete;
  UiHandler &operator=(const UiHandler &) = delete;
  ~UiHandler() override;

  // The page number of the Pegboard page shown in `contents` (its frames'
  // requests count against that page), or 0.
  static int PageOf(content::WebContents *contents);

  // content::WebUIMessageHandler:
  void RegisterMessages() override;
  void OnJavascriptDisallowed() override;

  // UiBroker::Observer:
  void OnUiTopics(const std::vector<std::string> &topics) override;
  void OnUiConnection(bool connected) override;

protected:
  // Messages of handlers that extend this one (UiHandler::Extend).
  void HandleReady(const base::ListValue &args);
  void HandleRequest(const base::ListValue &args);
  void HandleShowSession(const base::ListValue &args);
  void HandleCopy(const base::ListValue &args);
  // Rejects `callback_id` with {code, message}.
  void Reject(const base::Value &callback_id, const std::string &code,
              const std::string &message);
  // Empty when this message comes with a person's input (consumed: one input,
  // one change) on a settled page; else why not (too_soon, needs_click).
  std::string TakeClick();
  // Whether this frame consumed a person's input now.
  bool ConsumeActivation();
  // Whether this frame has had a person's input in the last seconds (not
  // consumed).
  bool HasActivation();

private:
  void OnAnswer(base::Value callback_id,
                base::expected<base::Value, UiError> answer);
  // remote.screen.control's answer: a refused one ends the grant.
  void OnControl(base::Value callback_id,
                 base::expected<base::Value, UiError> answer);
  void OnSessionTabs(base::Value callback_id,
                     base::expected<base::Value, UiError> answer);

  // Looks at the tab (every kWatchEvery, and before a click counts): when it
  // came forward or its window became active the page settles again; a
  // change of capture is told to the page; the live screen's control is let
  // go when the tab is no longer the person's (LetGo).
  void Watch();
  // Ends this page's grant to send live screen input and turns every live
  // screen's control off; tells the page when `tell_page`.
  void LetGo(bool tell_page);

  const int page_;
  base::RepeatingTimer watch_;
  bool in_front_ = false;
  bool window_active_ = false;
  bool captured_ = false;
  // This page may send live screen input (a person turned control on).
  bool controlling_ = false;
  // Changes count from this time on.
  base::TimeTicks settled_at_;
  base::ScopedObservation<UiBroker, UiBroker::Observer> observation_{this};
  base::WeakPtrFactory<UiHandler> weak_factory_{this};
};

} // namespace pegboard::webui

#endif // PEGBOARD_WEBUI_UI_HANDLER_H_
