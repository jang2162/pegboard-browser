// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#import <AppKit/AppKit.h>

#include "chrome/app/chrome_command_ids.h"
#include "pegboard/webui/open_ui.h"

// The target of "Pegboard 열기".
@interface PegboardOpenUiTarget : NSObject
- (void)openPegboard:(id)sender;
@end

@implementation PegboardOpenUiTarget
- (void)openPegboard:(id)sender {
  pegboard::webui::RunAppMenuItem();
}
@end

namespace pegboard::webui {

namespace {

// "Pegboard 열기", no key equivalent (3-3 design U23).
NSString* const kOpenTitle = @"Pegboard 열기";

PegboardOpenUiTarget* __strong g_target = nil;
NSMenuItem* __strong g_item = nil;

// The application menu ("Pegboard"), as //chrome's main menu builder made it
// (as //pegboard/updater finds it).
NSMenu* AppMenu() {
  NSMenuItem* item = [NSApp.mainMenu itemWithTag:IDC_CHROME_MENU];
  return item.submenu;
}

}  // namespace

void InstallAppMenu() {
  NSMenu* app_menu = AppMenu();
  if (!app_menu || g_item) {
    return;
  }
  g_target = [[PegboardOpenUiTarget alloc] init];
  g_item = [[NSMenuItem alloc] initWithTitle:kOpenTitle
                                      action:@selector(openPegboard:)
                               keyEquivalent:@""];
  g_item.target = g_target;
  // Right under "About Pegboard" (the updater's items follow it).
  const NSInteger about = [app_menu indexOfItemWithTag:IDC_ABOUT];
  [app_menu insertItem:g_item atIndex:about >= 0 ? about + 1 : 0];
}

bool HasAppMenuItem() {
  return g_item != nil && g_item.menu != nil;
}

void RemoveAppMenu() {
  if (g_item) {
    [g_item.menu removeItem:g_item];
  }
  g_item = nil;
  g_target = nil;
}

}  // namespace pegboard::webui
