// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/webui/ui_handler.h"

#include <utility>

#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/strings/utf_string_conversions.h"
#include "content/public/browser/devtools_agent_host.h"
#include "pegboard/webui/open_ui.h"
#include "ui/base/clipboard/clipboard_buffer.h"
#include "ui/base/clipboard/scoped_clipboard_writer.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_ui.h"
#include "pegboard/webui/pegboard_ui_methods.h"

namespace pegboard::webui {

namespace {

// Longest text `copy` puts on the clipboard.
constexpr size_t kMaxCopyBytes = 4 * 1024;

}  // namespace

UiHandler::UiHandler() : page_(UiBroker::Get().NewPage()) {
  observation_.Observe(&UiBroker::Get());
}

UiHandler::~UiHandler() {
  UiBroker::Get().ForgetPage(page_);
}

void UiHandler::RegisterMessages() {
  web_ui()->RegisterMessageCallback(
      "ready", base::BindRepeating(&UiHandler::HandleReady,
                                   base::Unretained(this)));
  web_ui()->RegisterMessageCallback(
      "request", base::BindRepeating(&UiHandler::HandleRequest,
                                     base::Unretained(this)));
  web_ui()->RegisterMessageCallback(
      "showSession", base::BindRepeating(&UiHandler::HandleShowSession,
                                         base::Unretained(this)));
  web_ui()->RegisterMessageCallback(
      "copy",
      base::BindRepeating(&UiHandler::HandleCopy, base::Unretained(this)));
}

void UiHandler::HandleShowSession(const base::ListValue& args) {
  if (args.size() != 2 || !args[1].is_string()) {
    return;
  }
  AllowJavascript();
  if (!ConsumeActivation()) {
    Reject(args[0], "needs_click", "this needs a click");
    return;
  }
  base::DictValue params;
  params.Set("sessionId", args[1].GetString());
  UiBroker::Get().Request(
      page_, "sessions.tabs", base::WriteJson(params).value_or("{}"),
      base::BindOnce(&UiHandler::OnSessionTabs, weak_factory_.GetWeakPtr(),
                     args[0].Clone()));
}

void UiHandler::OnSessionTabs(base::Value callback_id,
                              base::expected<base::Value, UiError> answer) {
  if (!IsJavascriptAllowed()) {
    return;
  }
  if (!answer.has_value()) {
    Reject(callback_id, answer.error().code, answer.error().message);
    return;
  }
  bool shown = false;
  const base::ListValue* targets =
      answer->is_dict() ? answer->GetDict().FindList("targetIds") : nullptr;
  if (targets) {
    for (const base::Value& t : *targets) {
      if (!t.is_string()) {
        continue;
      }
      // The daemon names the tab; the browser judges it: only an agent
      // profile's tab is brought forward.
      scoped_refptr<content::DevToolsAgentHost> host =
          content::DevToolsAgentHost::GetForId(t.GetString());
      content::WebContents* contents =
          host && host->GetType() == content::DevToolsAgentHost::kTypePage
              ? host->GetWebContents()
              : nullptr;
      if (IsAgentTab(contents)) {
        ShowAgentTab(contents);
        shown = true;
        break;
      }
    }
  }
  base::DictValue result;
  result.Set("shown", shown);
  ResolveJavascriptCallback(callback_id, result);
}

void UiHandler::HandleCopy(const base::ListValue& args) {
  if (args.size() != 2 || !args[1].is_string()) {
    return;
  }
  AllowJavascript();
  const std::string& text = args[1].GetString();
  if (text.size() > kMaxCopyBytes) {
    Reject(args[0], "too_large", "too long to copy");
    return;
  }
  if (!ConsumeActivation()) {
    Reject(args[0], "needs_click", "this needs a click");
    return;
  }
  ui::ScopedClipboardWriter(ui::ClipboardBuffer::kCopyPaste)
      .WriteText(base::UTF8ToUTF16(text));
  ResolveJavascriptCallback(args[0], base::DictValue());
}

void UiHandler::OnJavascriptDisallowed() {
  // The page is going (reload, navigation): what it waits for is dropped.
  weak_factory_.InvalidateWeakPtrs();
  UiBroker::Get().ForgetPage(page_);
}

void UiHandler::HandleReady(const base::ListValue& args) {
  if (args.size() != 1) {
    return;
  }
  AllowJavascript();
  base::DictValue state;
  state.Set("connected", UiBroker::Get().connected());
  ResolveJavascriptCallback(args[0], state);
}

bool UiHandler::ConsumeActivation() {
  content::RenderFrameHost* frame = web_ui()->GetRenderFrameHost();
  return frame && frame->ConsumeTransientUserActivation();
}

void UiHandler::Reject(const base::Value& callback_id,
                       const std::string& code,
                       const std::string& message) {
  base::DictValue error;
  error.Set("code", code);
  error.Set("message", message);
  RejectJavascriptCallback(callback_id, error);
}

void UiHandler::HandleRequest(const base::ListValue& args) {
  if (args.size() != 3 || !args[1].is_string() || !args[2].is_string()) {
    return;
  }
  AllowJavascript();
  const base::Value& callback_id = args[0];
  const std::string& method = args[1].GetString();
  std::optional<UiMethod> m = FindUiMethod(method);
  if (!m) {
    Reject(callback_id, "bad_params", "not a method of the Pegboard page");
    return;
  }
  if (m->change && !ConsumeActivation()) {
    Reject(callback_id, "needs_click", "a change needs a click");
    return;
  }
  UiBroker::Get().Request(
      page_, method, args[2].GetString(),
      base::BindOnce(&UiHandler::OnAnswer, weak_factory_.GetWeakPtr(),
                     callback_id.Clone()));
}

void UiHandler::OnAnswer(base::Value callback_id,
                         base::expected<base::Value, UiError> answer) {
  if (!IsJavascriptAllowed()) {
    return;
  }
  if (!answer.has_value()) {
    Reject(callback_id, answer.error().code, answer.error().message);
    return;
  }
  ResolveJavascriptCallback(callback_id, *answer);
}

void UiHandler::OnUiTopics(const std::vector<std::string>& topics) {
  if (!IsJavascriptAllowed()) {
    return;
  }
  base::ListValue list;
  for (const std::string& t : topics) {
    list.Append(t);
  }
  FireWebUIListener("pegboard-changed", list);
}

void UiHandler::OnUiConnection(bool connected) {
  if (!IsJavascriptAllowed()) {
    return;
  }
  FireWebUIListener("pegboard-connection", base::Value(connected));
}

}  // namespace pegboard::webui
