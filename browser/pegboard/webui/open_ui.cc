// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/webui/open_ui.h"

#include <string>

#include "base/strings/string_util.h"
#include "build/build_config.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/tab_list/tab_list_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "chrome/browser/ui/browser_window/public/desktop_browser_window_capabilities.h"
#include "chrome/browser/ui/navigator/browser_navigator.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/web_contents.h"
#include "pegboard/common/agent_profile.h"
#include "pegboard/webui/pegboard_ui_config.h"
#include "ui/base/base_window.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/window_open_disposition.h"
#include "url/gurl.h"

namespace pegboard::webui {

namespace {

bool IsNormalWindow(BrowserWindowInterface* window) {
  return window && window->GetType() == BrowserWindowInterface::TYPE_NORMAL &&
         !window->capabilities()->IsAttemptingToCloseBrowser();
}

// A loaded person's profile: the last used one if it is one, else any.
Profile* PersonProfile() {
  ProfileManager* manager = g_browser_process->profile_manager();
  if (!manager) {
    return nullptr;
  }
  Profile* last = ProfileManager::GetLastUsedProfileIfLoaded();
  if (last && IsPegboardUIProfile(last->GetOriginalProfile())) {
    return last->GetOriginalProfile();
  }
  for (Profile* p : manager->GetLoadedProfiles()) {
    if (IsPegboardUIProfile(p)) {
      return p;
    }
  }
  return nullptr;
}

}  // namespace

bool IsPersonWindow(BrowserWindowInterface* window) {
  return IsNormalWindow(window) && IsPegboardUIProfile(window->GetProfile());
}

BrowserWindowInterface* PersonWindow() {
  BrowserWindowInterface* window = nullptr;
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
      [&window](BrowserWindowInterface* w) {
        if (IsPersonWindow(w)) {
          window = w;
          return false;
        }
        return true;
      });
  return window;
}

bool IsOpenablePath(std::string_view path) {
  if (path.empty()) {
    return true;
  }
  constexpr std::string_view kRecording = "recordings/r_";
  if (!path.starts_with(kRecording) || path.size() != kRecording.size() + 8) {
    return false;
  }
  for (char c : path.substr(kRecording.size())) {
    if (!((c >= 'a' && c <= 'z') || (c >= '2' && c <= '7'))) {
      return false;
    }
  }
  return true;
}

content::WebContents* OpenPegboardUI(std::string_view path,
                                     std::string* error) {
  if (!IsOpenablePath(path)) {
    *error = "not a path of the Pegboard page";
    return nullptr;
  }
  BrowserWindowInterface* window = PersonWindow();
  Profile* profile = window ? window->GetProfile() : PersonProfile();
  if (!profile) {
    *error = "no person's profile is open";
    return nullptr;
  }
  const GURL url(std::string("chrome://") + kPegboardHost + "/" +
                 std::string(path));
  NavigateParams params(profile, url, ui::PAGE_TRANSITION_AUTO_TOPLEVEL);
  if (window) {
    params.browser = window;
    params.disposition = WindowOpenDisposition::SINGLETON_TAB;
  } else {
    params.disposition = WindowOpenDisposition::NEW_WINDOW;
  }
  params.path_behavior = NavigateParams::RESPECT;
  params.window_action = NavigateParams::WindowAction::kShowWindow;
  Navigate(&params);
  content::WebContents* contents = params.navigated_or_inserted_contents;
  if (!contents) {
    *error = "could not open the page";
    return nullptr;
  }
  // Wherever Navigate put it, it must be a person's profile.
  Profile* opened = Profile::FromBrowserContext(contents->GetBrowserContext());
  if (!IsPegboardUIProfile(opened)) {
    *error = "opened in the wrong profile";
    return nullptr;
  }
  return contents;
}

bool IsAgentTab(content::WebContents* contents) {
  tabs::TabInterface* tab =
      contents ? tabs::TabInterface::MaybeGetFromContents(contents) : nullptr;
  if (!tab) {
    return false;
  }
  BrowserWindowInterface* window = tab->GetBrowserWindowInterface();
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  ProfileManager* manager = g_browser_process->profile_manager();
  return manager && window &&
         window->GetType() == BrowserWindowInterface::TYPE_NORMAL &&
         window->GetProfile() == profile && !profile->IsOffTheRecord() &&
         profile->GetPath().DirName() == manager->user_data_dir() &&
         IsAgentDirectoryName(profile->GetBaseName().AsUTF8Unsafe());
}

void ShowAgentTab(content::WebContents* contents) {
  if (!IsAgentTab(contents)) {
    return;
  }
  tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(contents);
  BrowserWindowInterface* window = tab->GetBrowserWindowInterface();
  if (TabListInterface* list = TabListInterface::From(window)) {
    list->ActivateTab(tab->GetHandle());
  }
  if (ui::BaseWindow* w = window->GetWindow()) {
    w->Show();
    w->Activate();
  }
}

void RunAppMenuItem() {
  std::string error;
  OpenPegboardUI("", &error);
}

#if !BUILDFLAG(IS_MAC)
void InstallAppMenu() {}
void RemoveAppMenu() {}
bool HasAppMenuItem() {
  return false;
}
#endif

}  // namespace pegboard::webui
