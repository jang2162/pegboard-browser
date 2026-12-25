// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_BOOKMARKS_STRINGS_H_
#define PEGBOARD_BOOKMARKS_STRINGS_H_

// What bookmark sets show a person (K1, K19): Korean only, like the rest of
// Pegboard's own UI (3b B14), all in this one place.
namespace pegboard::bookmark_sets::strings {

// The default: the bookmark bar folder itself.
inline constexpr char16_t kDefault[] = u"기본";
// The container folder's name in "Other bookmarks" (the UI name of a set).
inline constexpr char16_t kContainerTitle[] = u"북마크 세트";
// The selector's accessible name: "<kAccessiblePrefix><name>".
inline constexpr char16_t kAccessiblePrefix[] = u"북마크 세트: ";

// The selector's menu.
inline constexpr char16_t kNewSet[] = u"새 세트…";
inline constexpr char16_t kRenameSet[] = u"세트 이름 바꾸기…";
inline constexpr char16_t kDeleteSet[] = u"세트 삭제…";
inline constexpr char16_t kOpenManager[] = u"북마크 관리자에서 열기";

// The name dialog.
inline constexpr char16_t kNewSetTitle[] = u"새 세트";
inline constexpr char16_t kRenameSetTitle[] = u"세트 이름 바꾸기";
inline constexpr char16_t kNameLabel[] = u"이름";
inline constexpr char16_t kCreate[] = u"만들기";
inline constexpr char16_t kRename[] = u"이름 바꾸기";
inline constexpr char16_t kCancel[] = u"취소";
inline constexpr char16_t kNameEmpty[] = u"이름을 입력하세요.";
inline constexpr char16_t kNameTooLong[] = u"이름은 40자까지 입력할 수 있습니다.";
inline constexpr char16_t kNameBadCharacter[] =
    u"줄바꿈이나 제어 문자는 사용할 수 없습니다.";
inline constexpr char16_t kNameReserved[] =
    u"‘기본’은 세트 이름으로 사용할 수 없습니다.";
inline constexpr char16_t kNameTaken[] = u"같은 이름의 세트가 있습니다.";
inline constexpr char16_t kUnavailable[] =
    u"북마크 세트 폴더를 만들지 못했습니다. 북마크 관리자에서 확인하세요.";

// The delete dialog: "‘<name>’ 세트를 삭제할까요?" and the count line.
inline constexpr char16_t kDeleteTitle[] = u"세트 삭제";
inline constexpr char16_t kDeleteMoveToOther[] = u"기타 북마크로 이동";
inline constexpr char16_t kDeleteWithContents[] = u"북마크도 삭제";

}  // namespace pegboard::bookmark_sets::strings

#endif  // PEGBOARD_BOOKMARKS_STRINGS_H_
