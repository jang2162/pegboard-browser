// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_COMMON_PRODUCT_VERSION_H_
#define PEGBOARD_COMMON_PRODUCT_VERSION_H_

#include <optional>
#include <string>
#include <string_view>

namespace pegboard {

// Whether `value` has the form of a release version: the Chromium version and
// the build number, "156.0.8078.109-pb.4" (four numbers, "-pb.", a number;
// each number at most six digits).
bool IsReleaseVersion(std::string_view value);

// The release version ("156.0.8078.109-pb.4") from the app's Info.plist
// PegboardVersion (written by browser/scripts/release.sh), when it has that
// form; nullopt otherwise (development builds, non-mac). Read once.
std::optional<std::string> ReleaseVersion();

// The version chrome://version and the help page show: ReleaseVersion(), or
// Chromium's version_info::GetVersionNumber() when there is none.
std::string VersionForUi();

// Whether those pages say "Official Build": a release version is there, or
// Chromium's version_info::IsOfficialBuild().
bool IsOfficialForUi();

}  // namespace pegboard

#endif  // PEGBOARD_COMMON_PRODUCT_VERSION_H_
