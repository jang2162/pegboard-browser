// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/common/product_version.h"

#include "base/strings/string_util.h"
#include "build/build_config.h"
#include "components/version_info/version_info.h"

namespace pegboard {

namespace {

// Whether `part` is a number of one to six digits.
bool IsNumber(std::string_view part) {
  if (part.empty() || part.size() > 6) {
    return false;
  }
  for (char c : part) {
    if (!base::IsAsciiDigit(c)) {
      return false;
    }
  }
  return true;
}

}  // namespace

bool IsReleaseVersion(std::string_view value) {
  constexpr std::string_view kSeparator = "-pb.";
  size_t at = value.find(kSeparator);
  if (at == std::string_view::npos ||
      !IsNumber(value.substr(at + kSeparator.size()))) {
    return false;
  }
  std::string_view chromium = value.substr(0, at);
  for (int i = 0; i < 4; ++i) {
    size_t dot = chromium.find('.');
    if ((i < 3) != (dot != std::string_view::npos)) {
      return false;
    }
    if (!IsNumber(chromium.substr(0, dot))) {
      return false;
    }
    chromium = i < 3 ? chromium.substr(dot + 1) : std::string_view();
  }
  return true;
}

#if !BUILDFLAG(IS_MAC)
std::optional<std::string> ReleaseVersion() {
  return std::nullopt;
}
#endif

std::string VersionForUi() {
  std::optional<std::string> release = ReleaseVersion();
  return release ? *release : std::string(version_info::GetVersionNumber());
}

bool IsOfficialForUi() {
  return ReleaseVersion().has_value() || version_info::IsOfficialBuild();
}

}  // namespace pegboard
