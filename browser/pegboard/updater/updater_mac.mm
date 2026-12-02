// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/updater/updater.h"

#import <AppKit/AppKit.h>

#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#include "base/apple/bundle_locations.h"
#include "base/apple/foundation_util.h"
#include "base/command_line.h"
#include "base/functional/bind.h"
#include "base/location.h"
#include "base/logging.h"
#include "base/strings/sys_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "base/values.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/browser_process.h"
#include "chrome/common/chrome_switches.h"
#include "chrome/common/pref_names.h"
#include "components/prefs/pref_service.h"
#include "pegboard/ui/test_hooks.h"
#import "pegboard/updater/sparkle_interface.h"

namespace {

// The user default that holds the chosen channel.
NSString* const kChannelDefault = @"PegboardUpdateChannel";
NSString* const kCanary = @"canary";
NSString* const kStable = @"stable";

NSString* const kCheckTitle = @"업데이트 확인…";
NSString* const kChannelTitle = @"업데이트 채널";
NSString* const kStableTitle = @"안정";
NSString* const kCanaryTitle = @"카나리";

// Test hooks builds: when the menu is logged again (after the first windows
// opened).
constexpr base::TimeDelta kLogLaterAfter = base::Seconds(8);

// The chosen channel: the app's own persistent user defaults only (what the
// channel menu writes), never the argument domain (-PegboardUpdateChannel on
// the command line) or another domain that the standard search list reads.
NSString* ChosenChannel() {
  NSString* domain = base::apple::OuterBundle().bundleIdentifier;
  id value = domain ? [[NSUserDefaults.standardUserDefaults
                          persistentDomainForName:domain] objectForKey:kChannelDefault]
                    : nil;
  return base::apple::ObjCCast<NSString>(value);
}

bool CanaryChosen() {
  return [ChosenChannel() isEqualToString:kCanary];
}

// The application menu ("Pegboard"), as //chrome's main menu builder made it.
NSMenu* AppMenu() {
  NSMenuItem* item = [NSApp.mainMenu itemWithTag:IDC_CHROME_MENU];
  return item.submenu;
}

// Local State's was.restarted makes the next start restore the last session
// (StartupBrowserCreator::WasRestarted), as after chrome::AttemptRestart. Not
// restart.last.session.on.shutdown: with it the browser would relaunch itself
// at shutdown as well, racing Sparkle's install and relaunch.
void PrepareRelaunch() {
  PrefService* local_state =
      g_browser_process ? g_browser_process->local_state() : nullptr;
  if (!local_state) {
    return;
  }
  local_state->SetBoolean(prefs::kWasRestarted, true);
  local_state->CommitPendingWrite(base::BindOnce([] {
    pegboard::test_hooks::LogUpdater(
        base::DictValue().Set("kind", "updater").Set("relaunchPrepared", true));
  }));
}

}  // namespace

// Sparkle's delegate and the target of the channel menu.
@interface PegboardUpdaterBridge
    : NSObject <SPUUpdaterDelegate, NSMenuItemValidation>
// The Info.plist's SUFeedURL, the only feed.
@property(nonatomic, copy) NSString* feedURL;
// Sparkle's updater, so a channel change starts its update cycle again.
@property(nonatomic, weak) SPUUpdater* updater;
@property(nonatomic, weak) NSMenuItem* stableItem;
@property(nonatomic, weak) NSMenuItem* canaryItem;
// Called after the channel changed (test hooks builds log it).
@property(nonatomic, copy) void (^channelChanged)(void);
// Called with each appcast's pegboard:status texts and whether Sparkle
// verified its signature (signingValidationStatus Succeeded).
@property(nonatomic, copy) void (^statusesReceived)
    (bool verified, std::vector<std::string> statuses);
- (void)chooseStable:(id)sender;
- (void)chooseCanary:(id)sender;
@end

@implementation PegboardUpdaterBridge

@synthesize feedURL = _feedURL;
@synthesize updater = _updater;
@synthesize stableItem = _stableItem;
@synthesize canaryItem = _canaryItem;
@synthesize channelChanged = _channelChanged;
@synthesize statusesReceived = _statusesReceived;

- (NSSet<NSString*>*)allowedChannelsForUpdater:(SPUUpdater*)updater {
  return CanaryChosen() ? [NSSet setWithObject:kCanary] : [NSSet set];
}

- (NSString*)feedURLStringForUpdater:(SPUUpdater*)updater {
  return _feedURL;
}

- (void)updaterWillRelaunchApplication:(SPUUpdater*)updater {
  PrepareRelaunch();
}

- (void)updater:(SPUUpdater*)updater
    didFinishLoadingAppcast:(SUAppcast*)appcast {
  // Only Succeeded: Failed is Sparkle's recovery mode (a feed whose signature
  // did not verify, taken after SUSignedFeedFailureExpirationInterval) and
  // Skipped a feed it did not have to verify.
  const bool verified = [appcast respondsToSelector:@selector(
                            signingValidationStatus)] &&
                        appcast.signingValidationStatus ==
                            SPUAppcastSigningValidationStatusSucceeded;
  std::vector<std::string> statuses;
  if (verified) {
    for (SUAppcastItem* item in appcast.items) {
      NSString* status = base::apple::ObjCCast<NSString>(
          [item.propertiesDictionary objectForKey:@"pegboard:status"]);
      if (status) {
        statuses.push_back(base::SysNSStringToUTF8(status));
      }
    }
  }
  if (_statusesReceived) {
    _statusesReceived(verified, std::move(statuses));
  }
}

- (void)chooseStable:(id)sender {
  [self choose:kStable];
}

- (void)chooseCanary:(id)sender {
  [self choose:kCanary];
}

- (void)choose:(NSString*)channel {
  [NSUserDefaults.standardUserDefaults setObject:channel
                                          forKey:kChannelDefault];
  [self updateMarks];
  // The next scheduled check takes the new channel.
  [_updater resetUpdateCycle];
  if (_channelChanged) {
    _channelChanged();
  }
}

- (void)updateMarks {
  const bool canary = CanaryChosen();
  _stableItem.state = canary ? NSControlStateValueOff : NSControlStateValueOn;
  _canaryItem.state = canary ? NSControlStateValueOn : NSControlStateValueOff;
}

- (BOOL)validateMenuItem:(NSMenuItem*)item {
  // The default can change while the app runs (defaults write).
  [self updateMarks];
  return YES;
}

@end

namespace pegboard {

struct Updater::Objects {
  SPUStandardUpdaterController* __strong controller;
  PegboardUpdaterBridge* __strong bridge;
  NSMenuItem* __strong check_item;
  NSMenuItem* __strong channel_item;
  NSMenu* __strong main_menu;
};

namespace {

// Test hooks builds: one log line of the updater's state.
void LogState(const Updater::Objects& objects,
              std::string_view stage,
              SPUUpdater* u) {
  if (!test_hooks::Enabled()) {
    return;
  }
  base::ListValue channels;
  NSArray<NSString*>* allowed = [[objects.bridge allowedChannelsForUpdater:u]
      sortedArrayUsingDescriptors:@[ [NSSortDescriptor
                                      sortDescriptorWithKey:@"self"
                                                  ascending:YES] ]];
  for (NSString* channel in allowed) {
    channels.Append(base::SysNSStringToUTF8(channel));
  }
  // Our items as they are in the application menu now.
  base::ListValue menu;
  base::ListValue channel_menu;
  NSMenu* app_menu = AppMenu();
  for (NSMenuItem* item in app_menu.itemArray) {
    if (item == objects.check_item || item == objects.channel_item) {
      menu.Append(base::SysNSStringToUTF8(item.title));
    }
  }
  for (NSMenuItem* item in objects.channel_item.submenu.itemArray) {
    [objects.bridge validateMenuItem:item];
    channel_menu.Append(
        base::DictValue()
            .Set("title", base::SysNSStringToUTF8(item.title))
            .Set("checked", item.state == NSControlStateValueOn));
  }
  NSString* chosen = ChosenChannel();
  test_hooks::LogUpdater(
      base::DictValue()
          .Set("kind", "updater")
          .Set("stage", stage)
          .Set("started", true)
          .Set("feedURL", base::SysNSStringToUTF8(u.feedURL.absoluteString))
          .Set("channels", std::move(channels))
          .Set("channelDefault",
               chosen ? base::Value(base::SysNSStringToUTF8(chosen))
                      : base::Value())
          .Set("menu", std::move(menu))
          .Set("channelMenu", std::move(channel_menu))
          .Set("sameMainMenu", NSApp.mainMenu == objects.main_menu)
          .Set("automaticChecks", static_cast<bool>(
                                      u.automaticallyChecksForUpdates))
          .Set("automaticDownloads", static_cast<bool>(
                                         u.automaticallyDownloadsUpdates))
          .Set("interval", u.updateCheckInterval));
}

void LogNotStarted(std::string_view reason) {
  test_hooks::LogUpdater(base::DictValue()
                             .Set("kind", "updater")
                             .Set("stage", "start")
                             .Set("started", false)
                             .Set("reason", reason));
}

NSMenuItem* ChannelItem(NSString* title, SEL action, id target) {
  NSMenuItem* item = [[NSMenuItem alloc] initWithTitle:title
                                                action:action
                                         keyEquivalent:@""];
  item.target = target;
  return item;
}

}  // namespace

// static
std::unique_ptr<Updater> Updater::MaybeStart() {
  NSBundle* app = base::apple::OuterBundle();
  NSString* framework_path = [app.privateFrameworksPath
      stringByAppendingPathComponent:@"Sparkle.framework"];
  if (![NSFileManager.defaultManager fileExistsAtPath:framework_path]) {
    LogNotStarted("no-framework");
    return nullptr;
  }
  if (base::CommandLine::ForCurrentProcess()->HasSwitch(
          switches::kUserDataDir) &&
      !test_hooks::UpdaterForced()) {
    LogNotStarted("user-data-dir");
    return nullptr;
  }
  // objectForInfoDictionaryKey: reads the Info.plist only, never the user
  // defaults.
  NSString* feed = base::apple::ObjCCast<NSString>(
      [app objectForInfoDictionaryKey:@"SUFeedURL"]);
  NSString* key = base::apple::ObjCCast<NSString>(
      [app objectForInfoDictionaryKey:@"SUPublicEDKey"]);
  if (![feed hasPrefix:@"https://"] || key.length == 0) {
    LogNotStarted("plist");
    return nullptr;
  }

  NSBundle* sparkle = [NSBundle bundleWithPath:framework_path];
  NSError* error = nil;
  Class controller_class = nil;
  if ([sparkle loadAndReturnError:&error]) {
    controller_class = NSClassFromString(@"SPUStandardUpdaterController");
  }
  if (!controller_class) {
    LogNotStarted("load-failed");
    return nullptr;
  }

  auto objects = std::make_unique<Objects>();
  objects->bridge = [[PegboardUpdaterBridge alloc] init];
  objects->bridge.feedURL = feed;
  // Started below, so a failure is logged instead of Sparkle's alert for a
  // misconfigured app.
  objects->controller = [[controller_class alloc]
      initWithStartingUpdater:NO
              updaterDelegate:objects->bridge
           userDriverDelegate:nil];
  objects->bridge.updater = objects->controller.updater;
  if (![objects->controller.updater startUpdater:&error]) {
    LOG(ERROR) << "Sparkle did not start: "
               << base::SysNSStringToUTF8(error.localizedDescription);
    LogNotStarted("start-failed");
    return nullptr;
  }

  // The menu, under "About Pegboard".
  NSMenu* app_menu = AppMenu();
  const NSInteger about = [app_menu indexOfItemWithTag:IDC_ABOUT];
  objects->check_item =
      [[NSMenuItem alloc] initWithTitle:kCheckTitle
                                 action:@selector(checkForUpdates:)
                          keyEquivalent:@""];
  objects->check_item.target = objects->controller;
  NSMenu* channels = [[NSMenu alloc] initWithTitle:kChannelTitle];
  NSMenuItem* stable =
      ChannelItem(kStableTitle, @selector(chooseStable:), objects->bridge);
  NSMenuItem* canary =
      ChannelItem(kCanaryTitle, @selector(chooseCanary:), objects->bridge);
  [channels addItem:stable];
  [channels addItem:canary];
  objects->bridge.stableItem = stable;
  objects->bridge.canaryItem = canary;
  [objects->bridge updateMarks];
  objects->channel_item = [[NSMenuItem alloc] initWithTitle:kChannelTitle
                                                     action:nil
                                              keyEquivalent:@""];
  objects->channel_item.submenu = channels;
  if (app_menu) {
    const NSInteger at = about >= 0 ? about + 1 : 0;
    [app_menu insertItem:objects->check_item atIndex:at];
    [app_menu insertItem:objects->channel_item atIndex:at + 1];
  }
  objects->main_menu = NSApp.mainMenu;

  // The outdated-version judge: the baseline is the Info.plist's (never the
  // user defaults').
  NSString* baseline = base::apple::ObjCCast<NSString>(
      [app objectForInfoDictionaryKey:@"PegboardUpdateStatus"]);
  std::unique_ptr<Updater> updater(new Updater(std::move(objects)));
  updater->watch_ = std::make_unique<OutdatedWatch>(
      baseline ? base::SysNSStringToUTF8(baseline) : std::string(),
      base::BindRepeating(&Updater::CheckForUpdates,
                          updater->weak_factory_.GetWeakPtr()));
  Updater* self_ptr = updater.get();
  updater->objects_->bridge.statusesReceived =
      ^(bool verified, std::vector<std::string> statuses) {
        self_ptr->OnAppcast(verified, std::move(statuses));
      };
  // Test hooks builds: each line of PEGBOARD_TEST_UPDATE_STATUS as the status
  // of an appcast, verified, or "unverified <status>" for one whose signature
  // did not verify (Sparkle's recovery mode).
  for (std::string& line : test_hooks::UpdateStatusLines()) {
    constexpr std::string_view kUnverified = "unverified ";
    const bool verified = !line.starts_with(kUnverified);
    self_ptr->OnAppcast(verified,
                        {verified ? line : line.substr(kUnverified.size())});
  }
  Objects* logged = updater->objects_.get();
  SPUUpdater* sparkle_updater = logged->controller.updater;
  LogState(*logged, "start", sparkle_updater);
  if (test_hooks::Enabled()) {
    logged->bridge.channelChanged = ^{
      LogState(*logged, "channel", sparkle_updater);
    };
    if (std::optional<std::string> choose = test_hooks::UpdaterChoose()) {
      NSMenuItem* item = *choose == "canary" ? canary : stable;
      [channels performActionForItemAtIndex:[channels indexOfItem:item]];
    }
    if (test_hooks::UpdaterRelaunch()) {
      [logged->bridge updaterWillRelaunchApplication:sparkle_updater];
    }
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostDelayedTask(
        FROM_HERE,
        base::BindOnce(&Updater::LogLater, updater->weak_factory_.GetWeakPtr()),
        kLogLaterAfter);
  }
  return updater;
}

Updater::Updater(std::unique_ptr<Objects> objects)
    : objects_(std::move(objects)) {}

Updater::~Updater() {
  objects_->bridge.channelChanged = nil;
  objects_->bridge.statusesReceived = nil;
  for (NSMenuItem* item in @[ objects_->check_item, objects_->channel_item ]) {
    [item.menu removeItem:item];
  }
}

void Updater::CheckForUpdates() {
  test_hooks::LogUpdater(base::DictValue()
                             .Set("kind", "updater")
                             .Set("stage", "check")
                             .Set("by", "outdated_notice"));
  [objects_->controller checkForUpdates:nil];
}

void Updater::OnAppcast(bool verified, std::vector<std::string> statuses) {
  test_hooks::LogUpdater(base::DictValue()
                             .Set("kind", "updater")
                             .Set("stage", "appcast")
                             .Set("verified", verified)
                             .Set("statuses", static_cast<int>(statuses.size())));
  // An appcast whose signature was not verified gives nothing and changes
  // nothing (an earlier verdict, a shown notice, stay).
  if (!verified || !watch_) {
    return;
  }
  watch_->OfferFromSignedFeed(statuses);
}

void Updater::LogLater() {
  LogState(*objects_, "later", objects_->controller.updater);
}

}  // namespace pegboard
