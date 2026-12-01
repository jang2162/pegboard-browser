// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_UI_BUTTON_LOOK_H_
#define PEGBOARD_UI_BUTTON_LOOK_H_

#include "base/values.h"

namespace views {
class MdTextButton;
}

// How the buttons of Pegboard's own dialogs (the confirmation dialog, the
// daemon notice) are drawn. Both are shown inactive and never become the key
// window; on macOS views draws every button of a window that is not active
// (nor its parent) as disabled, so their lock and their default button did not
// show (phase 3b manual check).
namespace pegboard::button_look {

// Draws `button` by its own state also in a window that is not active: dimmed
// only while it is disabled, its style (the default button's prominent) kept.
void FollowOwnState(views::MdTextButton* button);

// Test hooks: what `button` is drawn with now: its label, style ("prominent",
// "tonal", "default", "text"), enabled state and visual state ("normal",
// "hovered", "pressed", "disabled").
base::DictValue Describe(const views::MdTextButton& button);

}  // namespace pegboard::button_look

#endif  // PEGBOARD_UI_BUTTON_LOOK_H_
