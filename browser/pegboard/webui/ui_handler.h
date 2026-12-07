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
// Listeners: pegboard-changed (topics), pegboard-connection (bool),
// pegboard-capture (bool: the tab is being captured; reads are refused).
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

private:
  void OnAnswer(base::Value callback_id,
                base::expected<base::Value, UiError> answer);
  void OnSessionTabs(base::Value callback_id,
                     base::expected<base::Value, UiError> answer);

  // Looks at the tab (every kWatchEvery, and before a click counts): when it
  // came forward or its window became active the page settles again; a
  // change of capture is told to the page.
  void Watch();

  const int page_;
  base::RepeatingTimer watch_;
  bool in_front_ = false;
  bool window_active_ = false;
  bool captured_ = false;
  // Changes count from this time on.
  base::TimeTicks settled_at_;
  base::ScopedObservation<UiBroker, UiBroker::Observer> observation_{this};
  base::WeakPtrFactory<UiHandler> weak_factory_{this};
};

} // namespace pegboard::webui

#endif // PEGBOARD_WEBUI_UI_HANDLER_H_
