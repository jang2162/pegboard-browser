// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_UI_OUTDATED_NOTICE_H_
#define PEGBOARD_UI_OUTDATED_NOTICE_H_

#include <string_view>

#include "pegboard/ui/daemon_notice.h"

namespace pegboard {

// The words of the outdated-version notice (phase 3d design 5.8), shown as a
// DaemonNotice (the same window, placement and focus rules: the person's most
// recent normal window, never an agent's, shown inactive). `late`: an upstream
// Chromium security release this app lacks came out `days` ago; otherwise the
// app has not had update information for `days` days. Buttons 업데이트 확인
// (answer hook "check") and 닫기 (the default). Test hooks log kinds
// "outdated_notice" and "outdated_notice_closed".
NoticeText OutdatedNoticeText(bool late, int days, std::string_view own_version);

}  // namespace pegboard

#endif  // PEGBOARD_UI_OUTDATED_NOTICE_H_
