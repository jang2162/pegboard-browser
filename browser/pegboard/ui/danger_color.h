// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_UI_DANGER_COLOR_H_
#define PEGBOARD_UI_DANGER_COLOR_H_

#include "third_party/skia/include/core/SkColor.h"

// The text of a button that destroys something, and of an error, in
// Pegboard's own dialogs: the web page's --ui-danger-text
// (browser/webui/src/brand.css; browser/scripts/test_webui_react.py compares
// them).
namespace pegboard {

inline constexpr SkColor kDangerTextLight = SkColorSetRGB(0x9d, 0x35, 0x33);
inline constexpr SkColor kDangerTextDark = SkColorSetRGB(0xff, 0xa0, 0x98);

}  // namespace pegboard

#endif  // PEGBOARD_UI_DANGER_COLOR_H_
