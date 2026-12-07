// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/webui/pegboard_ui_config.h"

#include "chrome/browser/browser_process.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "content/public/browser/webui_config_map.h"
#include "content/public/common/url_constants.h"
#include "pegboard/common/agent_profile.h"
#include "pegboard/webui/pegboard_ui.h"

namespace pegboard::webui {

bool IsPegboardUIProfile(Profile* profile) {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!profile || !manager || profile->IsOffTheRecord() ||
      profile->IsGuestSession() || profile->IsSystemProfile()) {
    return false;
  }
  const base::FilePath path = profile->GetPath();
  return path.DirName() == manager->user_data_dir() &&
         !IsAgentDirectoryName(path.BaseName().AsUTF8Unsafe());
}

PegboardUIConfig::PegboardUIConfig()
    : content::WebUIConfig(content::kChromeUIScheme, kPegboardHost) {}

PegboardUIConfig::~PegboardUIConfig() = default;

// static
void PegboardUIConfig::Register() {
  content::WebUIConfigMap::GetInstance().AddWebUIConfig(
      std::make_unique<PegboardUIConfig>());
}

bool PegboardUIConfig::IsWebUIEnabled(
    content::BrowserContext* browser_context) {
  return IsPegboardUIProfile(Profile::FromBrowserContext(browser_context));
}

std::unique_ptr<content::WebUIController>
PegboardUIConfig::CreateWebUIController(content::WebUI* web_ui,
                                        const GURL& url) {
  return std::make_unique<PegboardUI>(web_ui);
}

}  // namespace pegboard::webui
