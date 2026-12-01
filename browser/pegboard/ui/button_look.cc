// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/ui/button_look.h"

#include <string>

#include "base/strings/utf_string_conversions.h"
#include "ui/base/ui_base_types.h"
#include "ui/views/controls/button/button.h"
#include "ui/views/controls/button/md_text_button.h"

namespace pegboard::button_look {

namespace {

std::string StyleName(ui::ButtonStyle style) {
  switch (style) {
    case ui::ButtonStyle::kText:
      return "text";
    case ui::ButtonStyle::kDefault:
      return "default";
    case ui::ButtonStyle::kTonal:
      return "tonal";
    case ui::ButtonStyle::kProminent:
      return "prominent";
  }
  return "unknown";
}

std::string StateName(views::Button::ButtonState state) {
  switch (state) {
    case views::Button::STATE_NORMAL:
      return "normal";
    case views::Button::STATE_HOVERED:
      return "hovered";
    case views::Button::STATE_PRESSED:
      return "pressed";
    case views::Button::STATE_DISABLED:
      return "disabled";
    case views::Button::STATE_COUNT:
      break;
  }
  return "unknown";
}

}  // namespace

void FollowOwnState(views::MdTextButton* button) {
  button->SetAppearDisabledInInactiveWidget(false);
}

base::DictValue Describe(const views::MdTextButton& button) {
  return base::DictValue()
      .Set("label", base::UTF16ToUTF8(button.GetText()))
      .Set("style", StyleName(button.GetStyle()))
      .Set("enabled", button.GetEnabled())
      .Set("visualState", StateName(button.GetVisualState()));
}

}  // namespace pegboard::button_look
