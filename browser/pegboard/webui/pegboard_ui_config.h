// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_WEBUI_PEGBOARD_UI_CONFIG_H_
#define PEGBOARD_WEBUI_PEGBOARD_UI_CONFIG_H_

#include <memory>

#include "content/public/browser/webui_config.h"

class Profile;

namespace pegboard::webui {

// chrome://pegboard's host.
inline constexpr char kPegboardHost[] = "pegboard";

// Whether chrome://pegboard may exist in `profile`: a person's regular profile
// of the user data directory. Never an agent profile (its directory makes it
// one), an incognito, guest or system profile (3-3 design U3).
bool IsPegboardUIProfile(Profile* profile);

// chrome://pegboard, registered with content's WebUIConfigMap from
// //pegboard/browser_parts (MainParts::PreProfileInit), before any profile.
// In a profile where IsWebUIEnabled is false no WebUI and no data source is
// made: the URL is an unknown chrome:// page there.
class PegboardUIConfig : public content::WebUIConfig {
 public:
  PegboardUIConfig();
  ~PegboardUIConfig() override;

  // Adds it to content's map (once).
  static void Register();

  // content::WebUIConfig:
  bool IsWebUIEnabled(content::BrowserContext* browser_context) override;
  std::unique_ptr<content::WebUIController> CreateWebUIController(
      content::WebUI* web_ui,
      const GURL& url) override;
};

}  // namespace pegboard::webui

#endif  // PEGBOARD_WEBUI_PEGBOARD_UI_CONFIG_H_
