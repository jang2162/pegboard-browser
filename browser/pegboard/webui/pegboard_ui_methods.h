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
// same list (crates/pegboard-core/src/ui/methods.rs) and checks it again; a
// test (e2e_webui method_lists_match) keeps the two equal.
struct UiMethod {
  std::string_view name;
  bool change;
};

inline constexpr std::array<UiMethod, 12> kUiMethods = {{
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
inline constexpr std::array<std::string_view, 4> kUiTopics = {
    "sessions", "confirmations", "recordings", "settings"};

}  // namespace pegboard::webui

#endif  // PEGBOARD_WEBUI_PEGBOARD_UI_METHODS_H_
