// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_WEBUI_UI_HANDLER_H_
#define PEGBOARD_WEBUI_UI_HANDLER_H_

#include <string>
#include <vector>

#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/values.h"
#include "content/public/browser/web_ui_message_handler.h"
#include "pegboard/webui/ui_broker.h"

namespace pegboard::webui {

// chrome://pegboard's messages (chrome.send, cr.js sendWithPromise):
// - ready [callbackId] -> {connected}: the page's script is up.
// - request [callbackId, method, paramsJson] -> the daemon's answer, or a
//   rejection {code, message}. Only methods of kUiMethods; a change only when
//   this frame consumes a person's input (user activation) for it.
// - showSession [callbackId, sessionId] -> {shown}: brings the session's tab
//   forward when it is an agent profile's (never a person's tab); needs a
//   click.
// - copy [callbackId, text] -> {}: plain text of at most 4 KiB to the
//   clipboard (a visited address); needs a click.
// Listeners: pegboard-changed (topics), pegboard-connection (bool).
class UiHandler : public content::WebUIMessageHandler,
                  public UiBroker::Observer {
 public:
  UiHandler();
  UiHandler(const UiHandler&) = delete;
  UiHandler& operator=(const UiHandler&) = delete;
  ~UiHandler() override;

  // content::WebUIMessageHandler:
  void RegisterMessages() override;
  void OnJavascriptDisallowed() override;

  // UiBroker::Observer:
  void OnUiTopics(const std::vector<std::string>& topics) override;
  void OnUiConnection(bool connected) override;

 protected:
  // Messages of handlers that extend this one (UiHandler::Extend).
  void HandleReady(const base::ListValue& args);
  void HandleRequest(const base::ListValue& args);
  void HandleShowSession(const base::ListValue& args);
  void HandleCopy(const base::ListValue& args);
  // Rejects `callback_id` with {code, message}.
  void Reject(const base::Value& callback_id,
              const std::string& code,
              const std::string& message);
  // Whether this frame consumed a person's input now (one input, one change).
  bool ConsumeActivation();

 private:
  void OnAnswer(base::Value callback_id,
                base::expected<base::Value, UiError> answer);
  void OnSessionTabs(base::Value callback_id,
                     base::expected<base::Value, UiError> answer);

  const int page_;
  base::ScopedObservation<UiBroker, UiBroker::Observer> observation_{this};
  base::WeakPtrFactory<UiHandler> weak_factory_{this};
};

}  // namespace pegboard::webui

#endif  // PEGBOARD_WEBUI_UI_HANDLER_H_
