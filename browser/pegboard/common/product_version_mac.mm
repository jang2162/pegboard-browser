// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/common/product_version.h"

#import <Foundation/Foundation.h>

#include "base/apple/bundle_locations.h"
#include "base/apple/foundation_util.h"
#include "base/no_destructor.h"
#include "base/strings/sys_string_conversions.h"

namespace pegboard {

std::optional<std::string> ReleaseVersion() {
  static const base::NoDestructor<std::optional<std::string>> version([] {
    // objectForInfoDictionaryKey: reads the Info.plist only, never the user
    // defaults.
    NSString* value = base::apple::ObjCCast<NSString>([base::apple::OuterBundle()
        objectForInfoDictionaryKey:@"PegboardVersion"]);
    if (!value) {
      return std::optional<std::string>();
    }
    std::string utf8 = base::SysNSStringToUTF8(value);
    return IsReleaseVersion(utf8) ? std::optional<std::string>(utf8)
                                  : std::optional<std::string>();
  }());
  return *version;
}

}  // namespace pegboard
