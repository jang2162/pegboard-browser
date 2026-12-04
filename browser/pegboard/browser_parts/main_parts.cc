// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/browser_parts/main_parts.h"

#include "pegboard/bookmarks/bookmark_sets.h"
#include "pegboard/bookmarks/test_commands.h"
#include "pegboard/browser_parts/profile_defaults.h"
#include "pegboard/webui/open_ui.h"
#include "pegboard/webui/pegboard_ui_config.h"
#include "pegboard/webui/test_commands.h"

namespace pegboard {

MainParts::MainParts() = default;

MainParts::~MainParts() = default;

void MainParts::PreProfileInit() {
  ProfileDefaults::Register();
  // Signs the bookmark sets' factory up (its preference and its service)
  // for every profile made from now on.
  BookmarkSetsFactory::GetInstance();
  // chrome://pegboard, before the first profile (as Chrome registers its own
  // pages right after PreProfileInit).
  webui::PegboardUIConfig::Register();
  agent_profiles_.Start();
}

void MainParts::PostProfileInit(Profile* profile, bool is_initial_profile) {
  agent_profiles_.OnProfileInit(profile);
}

void MainParts::PostBrowserStart() {
  launcher_.PostBrowserStart();
  updater_ = Updater::MaybeStart();
  bookmark_sets::StartTestCommands();
  // "Pegboard 열기" right under "About Pegboard".
  webui::InstallAppMenu();
  webui::StartTestCommands();
}

void MainParts::PostMainMessageLoopRun() {
  webui::StopTestCommands();
  webui::RemoveAppMenu();
  bookmark_sets::StopTestCommands();
  updater_.reset();
  agent_profiles_.Stop();
  launcher_.PostMainMessageLoopRun();
}

}  // namespace pegboard
