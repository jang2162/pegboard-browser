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

inline constexpr std::array<UiMethod, 27> kUiMethods = {{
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
}};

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
inline constexpr std::array<std::string_view, 5> kUiTopics = {
    "sessions", "confirmations", "recordings", "settings", "devices"};

}  // namespace pegboard::webui

#endif  // PEGBOARD_WEBUI_PEGBOARD_UI_METHODS_H_
