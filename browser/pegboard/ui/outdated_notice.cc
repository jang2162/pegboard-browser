// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/ui/outdated_notice.h"

#include <string>

#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"

namespace pegboard {

NoticeText OutdatedNoticeText(bool late,
                              int days,
                              std::string_view own_version) {
  const std::u16string n = base::NumberToString16(days);
  NoticeText text;
  if (late) {
    text.title = u"Pegboard 보안 업데이트가 늦어지고 있습니다";
    text.body = u"이 Pegboard(Chromium " + base::UTF8ToUTF16(own_version) +
                u")에는 " + n +
                u"일 전에 나온 Chromium 보안 수정이 들어 있지 않습니다. "
                u"업데이트를 확인하세요. 새 버전이 없으면 아직 준비 중입니다.";
  } else {
    text.title = u"Pegboard가 " + n + u"일 동안 업데이트 정보를 받지 못했습니다";
    text.body =
        u"네트워크나 업데이트 서버에 문제가 있을 수 있습니다. 그동안 나온 "
        u"Chromium 보안 수정이 누락되었을 수 있습니다.";
  }
  text.accept = u"업데이트 확인";
  text.accept_answer = "check";
  text.shown_kind = "outdated_notice";
  text.closed_kind = "outdated_notice_closed";
  return text;
}

}  // namespace pegboard
