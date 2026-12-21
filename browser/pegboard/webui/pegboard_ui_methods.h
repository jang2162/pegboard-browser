// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_WEBUI_PEGBOARD_UI_METHODS_H_
#define PEGBOARD_WEBUI_PEGBOARD_UI_METHODS_H_

#include <array>
#include <optional>
#include <string_view>

namespace pegboard::webui {

// The methods chrome://pegboard may ask the daemon (Pegboard.uiRequest), and
// whether each changes something. Changes are sent only when the page's frame
// consumes a person's input for them (user activation). The daemon keeps the
// same list (crates/pegboard-core/src/ui/methods.rs) and checks it again; tests
// (e2e_webui method_lists_match, ui_remote method_lists_match_including_phase5)
// keep the two equal. Phase 5a: docs/plans/phase5-notes/ui-protocol-5a.md.
struct UiMethod {
  std::string_view name;
  bool change;
};

inline constexpr std::array<UiMethod, 34> kUiMethods = {{
    {"overview", false},
    {"recordings.list", false},
    {"recordings.get", false},
    {"recordings.frame", false},
    {"recordings.keep", true},
    {"recordings.delete", true},
    {"confirmations.history", false},
    {"confirmations.respond", true},
    {"sessions.tabs", false},
    {"sessions.close", true},
    {"settings.get", false},
    {"settings.set", true},
    // Phase 5a: remote browsers, the account, the machine's own policy.
    {"remote.browsers", false},
    {"remote.sessions", false},
    {"remote.recordings.list", false},
    {"remote.recordings.get", false},
    {"remote.confirm.respond", true},
    {"account.members", false},
    {"account.grant", true},
    {"account.ungrant", true},
    {"account.rename", true},
    {"account.remove", true},
    {"account.audit", false},
    {"settings.sync.get", false},
    {"settings.sync.set", true},
    {"policy.local.get", false},
    {"policy.local.set", true},
    // Phase 5 task 10b: the live remote screen (design 6.6, S38). Their own rules in
    // UiHandler::HandleRequest: control is a change and holds this page's grant; input
    // needs that grant, the tab in front and, for a press, a person's input; release and
    // close are never refused. Frames come by the data source's live/ path.
    {"remote.screen.open", false},
    {"remote.screen.frame", false},
    {"remote.screen.control", true},
    {"remote.screen.release", false},
    {"remote.screen.input", true},
    {"remote.screen.close", false},
    // Design 3a-100: what a live screen shows now ({control, mayInput}), read when
    // a uiNotify names "screens".
    {"remote.screen.state", false},
}};

// The live remote screen's methods the handler treats on their own.
inline constexpr std::string_view kScreenFrame = "remote.screen.frame";
inline constexpr std::string_view kScreenControl = "remote.screen.control";
inline constexpr std::string_view kScreenRelease = "remote.screen.release";
inline constexpr std::string_view kScreenInput = "remote.screen.input";
inline constexpr std::string_view kScreenClose = "remote.screen.close";

// The method named `name`; none for one the page may not call.
inline std::optional<UiMethod> FindUiMethod(std::string_view name) {
  for (const UiMethod& m : kUiMethods) {
    if (m.name == name) {
      return m;
    }
  }
  return std::nullopt;
}

// What a uiNotify may name; any other topic is dropped.
inline constexpr std::array<std::string_view, 6> kUiTopics = {
    "sessions", "confirmations", "recordings", "settings", "devices", "screens"};

}  // namespace pegboard::webui

#endif  // PEGBOARD_WEBUI_PEGBOARD_UI_METHODS_H_
