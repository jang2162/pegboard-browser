// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/webui/ui_handler.h"

#include <map>
#include <utility>

#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/no_destructor.h"
#include "base/strings/utf_string_conversion_utils.h"
#include "base/strings/utf_string_conversions.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_ui.h"
#include "pegboard/webui/open_ui.h"
#include "pegboard/webui/pegboard_ui_methods.h"
#include "ui/base/clipboard/clipboard_buffer.h"
#include "ui/base/clipboard/scoped_clipboard_writer.h"

namespace pegboard::webui {

namespace {

// Longest text `copy` puts on the clipboard.
constexpr size_t kMaxCopyBytes = 4 * 1024;

// A change is refused this long after the page's document loaded, its tab came
// forward or its window became active: a click meant for what was there before
// does not count (as the confirmation dialog's lock, //pegboard/ui
// confirm_dialog.cc kLock).
constexpr base::TimeDelta kSettle = base::Seconds(1);
// How often the tab is looked at.
constexpr base::TimeDelta kWatchEvery = base::Milliseconds(100);

// The handler of the page each WebContents shows (the newest one).
std::map<content::WebContents *, UiHandler *> &Handlers() {
  static base::NoDestructor<std::map<content::WebContents *, UiHandler *>> map;
  return *map;
}

// What the page's plain() turns into marks and the daemon's display_text
// escapes: control, format (bidi, joiners, separators) and invisible
// characters.
bool IsHidden(base_icu::UChar32 c) {
  return c < 0x20 || (c >= 0x7F && c <= 0x9F) || c == 0xAD ||
         (c >= 0x600 && c <= 0x605) || c == 0x61C || c == 0x6DD || c == 0x70F ||
         c == 0x890 || c == 0x891 || c == 0x8E2 || c == 0x180E ||
         (c >= 0x200B && c <= 0x200F) || (c >= 0x2028 && c <= 0x202E) ||
         (c >= 0x2060 && c <= 0x2064) || (c >= 0x2066 && c <= 0x206F) ||
         c == 0xFEFF || (c >= 0xFFF9 && c <= 0xFFFB) || c == 0x110BD ||
         c == 0x110CD || (c >= 0x13430 && c <= 0x1343F) ||
         (c >= 0x1BCA0 && c <= 0x1BCA3) || (c >= 0x1D173 && c <= 0x1D17A) ||
         c == 0xE0001 || (c >= 0xE0020 && c <= 0xE007F) || c == 0x34F ||
         c == 0x115F || c == 0x1160 || c == 0x3164 || c == 0xFFA0 ||
         (c >= 0xFE00 && c <= 0xFE0F) || (c >= 0xE0100 && c <= 0xE01EF);
}

bool ShowsPlainly(const std::string &text) {
  // (ReadUnicodeCharacter leaves the index on the character's last byte.)
  for (size_t i = 0; i < text.size(); ++i) {
    base_icu::UChar32 c;
    if (!base::ReadUnicodeCharacter(text, &i, &c) || IsHidden(c)) {
      return false;
    }
  }
  return true;
}

// Whether live screen input `params` holds an event a person's press makes
// (down, click, keydown), or anything that is not a list of events of the other
// kinds (move, up, wheel, keyup): such input is sent only with a person's input.
bool HasPress(const std::string &params) {
  std::optional<base::Value> v =
      base::JSONReader::Read(params, base::JSON_PARSE_RFC);
  const base::ListValue *events =
      v && v->is_dict() ? v->GetDict().FindList("events") : nullptr;
  if (!events) {
    return true;
  }
  for (const base::Value &e : *events) {
    const std::string *type = e.is_dict() ? e.GetDict().FindString("type")
                                          : nullptr;
    if (!type || !(*type == "move" || *type == "up" || *type == "wheel" ||
                   *type == "keyup")) {
      return true;
    }
  }
  return false;
}

} // namespace

UiHandler::UiHandler() : page_(UiBroker::Get().NewPage()) {
  observation_.Observe(&UiBroker::Get());
}

UiHandler::~UiHandler() {
  // The page goes: a live screen's control it held ends.
  LetGo(false);
  // What waits for an answer is dropped before the broker fails it.
  weak_factory_.InvalidateWeakPtrs();
  for (auto it = Handlers().begin(); it != Handlers().end(); ++it) {
    if (it->second == this) {
      Handlers().erase(it);
      break;
    }
  }
  UiBroker::Get().ForgetPage(page_);
}

// static
int UiHandler::PageOf(content::WebContents *contents) {
  auto it = Handlers().find(contents);
  return it == Handlers().end() ? 0 : it->second->page_;
}

void UiHandler::Watch() {
  content::WebContents *contents = web_ui()->GetWebContents();
  tabs::TabInterface *tab = tabs::TabInterface::MaybeGetFromContents(contents);
  const bool in_front =
      contents->GetVisibility() == content::Visibility::VISIBLE &&
      (!tab || tab->IsActivated());
  BrowserWindowInterface *window =
      tab ? tab->GetBrowserWindowInterface() : nullptr;
  const bool window_active = window && window->IsActive();
  if ((in_front && !in_front_) || (window_active && !window_active_)) {
    settled_at_ = base::TimeTicks::Now() + kSettle;
  }
  const bool captured = contents->IsBeingCaptured();
  // A live screen's control is the person's only while this tab is theirs: it
  // is let go when the tab leaves the front, its window stops being the active
  // one, or the tab is captured.
  const bool lost =
      !in_front || (window_active_ && !window_active) || captured;
  in_front_ = in_front;
  window_active_ = window_active;
  if (captured != captured_) {
    captured_ = captured;
    if (IsJavascriptAllowed()) {
      FireWebUIListener("pegboard-capture", base::Value(captured));
    }
  }
  if (lost) {
    LetGo(true);
  }
}

void UiHandler::LetGo(bool tell_page) {
  if (!controlling_) {
    return;
  }
  controlling_ = false;
  // Every live screen of the daemon (a release without a stream): what this
  // page showed is among them.
  UiBroker::Get().Request(page_, std::string(kScreenRelease), "{}",
                          base::DoNothing());
  if (tell_page && IsJavascriptAllowed()) {
    FireWebUIListener("pegboard-control", base::Value(false));
  }
}

std::string UiHandler::TakeClick() {
  // A change since the last look counts now.
  Watch();
  if (base::TimeTicks::Now() < settled_at_) {
    return "too_soon";
  }
  if (!ConsumeActivation()) {
    return "needs_click";
  }
  return std::string();
}

void UiHandler::RegisterMessages() {
  Handlers()[web_ui()->GetWebContents()] = this;
  watch_.Start(FROM_HERE, kWatchEvery,
               base::BindRepeating(&UiHandler::Watch, base::Unretained(this)));
  web_ui()->RegisterMessageCallback(
      "ready",
      base::BindRepeating(&UiHandler::HandleReady, base::Unretained(this)));
  web_ui()->RegisterMessageCallback(
      "request",
      base::BindRepeating(&UiHandler::HandleRequest, base::Unretained(this)));
  web_ui()->RegisterMessageCallback(
      "showSession", base::BindRepeating(&UiHandler::HandleShowSession,
                                         base::Unretained(this)));
  web_ui()->RegisterMessageCallback(
      "copy",
      base::BindRepeating(&UiHandler::HandleCopy, base::Unretained(this)));
}

void UiHandler::HandleShowSession(const base::ListValue &args) {
  if (args.size() != 2 || !args[1].is_string()) {
    return;
  }
  AllowJavascript();
  if (std::string refused = TakeClick(); !refused.empty()) {
    Reject(args[0], refused, "this needs a click on a settled page");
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
  const base::ListValue *targets =
      answer->is_dict() ? answer->GetDict().FindList("targetIds") : nullptr;
  if (targets) {
    for (const base::Value &t : *targets) {
      if (!t.is_string()) {
        continue;
      }
      // The daemon names the tab; the browser judges it: only an agent
      // profile's tab is brought forward.
      scoped_refptr<content::DevToolsAgentHost> host =
          content::DevToolsAgentHost::GetForId(t.GetString());
      content::WebContents *contents =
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

void UiHandler::HandleCopy(const base::ListValue &args) {
  if (args.size() != 2 || !args[1].is_string()) {
    return;
  }
  AllowJavascript();
  const std::string &text = args[1].GetString();
  if (text.size() > kMaxCopyBytes) {
    Reject(args[0], "too_large", "too long to copy");
    return;
  }
  // What is copied is what the page shows: nothing hidden in it.
  if (!ShowsPlainly(text)) {
    Reject(args[0], "bad_params", "hidden characters are not copied");
    return;
  }
  if (std::string refused = TakeClick(); !refused.empty()) {
    Reject(args[0], refused, "this needs a click on a settled page");
    return;
  }
  ui::ScopedClipboardWriter(ui::ClipboardBuffer::kCopyPaste)
      .WriteText(base::UTF8ToUTF16(text));
  ResolveJavascriptCallback(args[0], base::DictValue());
}

void UiHandler::OnJavascriptDisallowed() {
  // The page is going (reload, navigation): a live screen's control it held
  // ends, what it waits for is dropped.
  LetGo(false);
  weak_factory_.InvalidateWeakPtrs();
  UiBroker::Get().ForgetPage(page_);
}

void UiHandler::HandleReady(const base::ListValue &args) {
  if (args.size() != 1) {
    return;
  }
  AllowJavascript();
  // A document that just loaded settles first.
  settled_at_ = base::TimeTicks::Now() + kSettle;
  Watch();
  base::DictValue state;
  state.Set("connected", UiBroker::Get().connected());
  state.Set("captured", captured_);
  ResolveJavascriptCallback(args[0], state);
}

bool UiHandler::ConsumeActivation() {
  content::RenderFrameHost *frame = web_ui()->GetRenderFrameHost();
  return frame && frame->ConsumeTransientUserActivation();
}

bool UiHandler::HasActivation() {
  content::RenderFrameHost *frame = web_ui()->GetRenderFrameHost();
  return frame && frame->HasTransientUserActivation();
}

void UiHandler::Reject(const base::Value &callback_id, const std::string &code,
                       const std::string &message) {
  base::DictValue error;
  error.Set("code", code);
  error.Set("message", message);
  RejectJavascriptCallback(callback_id, error);
}

void UiHandler::HandleRequest(const base::ListValue &args) {
  if (args.size() != 3 || !args[1].is_string() || !args[2].is_string()) {
    return;
  }
  AllowJavascript();
  const base::Value &callback_id = args[0];
  const std::string &method = args[1].GetString();
  std::optional<UiMethod> m = FindUiMethod(method);
  if (!m) {
    Reject(callback_id, "bad_params", "not a method of the Pegboard page");
    return;
  }
  const std::string &params = args[2].GetString();
  auto send = [&] {
    UiBroker::Get().Request(page_, method, params,
                            base::BindOnce(&UiHandler::OnAnswer,
                                           weak_factory_.GetWeakPtr(),
                                           callback_id.Clone()));
  };
  // Letting go of a live remote screen is never refused (not while captured,
  // not without a click).
  if (method == kScreenRelease || method == kScreenClose) {
    controlling_ = false;
    send();
    return;
  }
  // Live screen input: only while this page holds the grant a person's input
  // gave (remote.screen.control) and the tab is theirs; a press only with a
  // person's input to this frame (failure condition 10).
  if (method == kScreenInput) {
    Watch();
    if (!controlling_) {
      Reject(callback_id, "control_off",
             "control of the remote screen is not on in this tab");
      return;
    }
    if (HasPress(params) && !HasActivation()) {
      Reject(callback_id, "needs_click", "a press needs a person's input");
      return;
    }
    send();
    return;
  }
  if (m->change) {
    if (std::string refused = TakeClick(); !refused.empty()) {
      Reject(callback_id, refused, "a change needs a click on a settled page");
      return;
    }
  } else if (web_ui()->GetWebContents()->IsBeingCaptured()) {
    // Nothing is read for a tab being captured (the page shows why).
    Reject(callback_id, "being_captured", "the tab is being captured");
    return;
  }
  if (method == kScreenControl) {
    if (captured_) {
      Reject(callback_id, "being_captured", "the tab is being captured");
      return;
    }
    if (!in_front_) {
      Reject(callback_id, "needs_click", "control needs the tab in front");
      return;
    }
    controlling_ = true;
    UiBroker::Get().Request(page_, method, params,
                            base::BindOnce(&UiHandler::OnControl,
                                           weak_factory_.GetWeakPtr(),
                                           callback_id.Clone()));
    return;
  }
  send();
}

void UiHandler::OnControl(base::Value callback_id,
                          base::expected<base::Value, UiError> answer) {
  if (!answer.has_value()) {
    controlling_ = false;
  }
  OnAnswer(std::move(callback_id), std::move(answer));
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

void UiHandler::OnUiTopics(const std::vector<std::string> &topics) {
  if (!IsJavascriptAllowed()) {
    return;
  }
  base::ListValue list;
  for (const std::string &t : topics) {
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

} // namespace pegboard::webui
