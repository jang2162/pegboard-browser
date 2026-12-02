// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.
//
// The part of Sparkle 2's public interface the updater uses, copied from
// Sparkle's headers (SPUStandardUpdaterController.h, SPUUpdater.h,
// SPUUpdaterDelegate.h; Sparkle 2.10.1) and cut down to what updater_mac.mm
// calls. Sparkle is loaded at run time (NSBundle), so nothing here may be
// linked against: classes are looked up with NSClassFromString, never named in
// a message to the class itself.
//
// Sparkle's notice (MIT):
//
// Copyright (c) 2006-2013 Andy Matuschak.
// Copyright (c) 2009-2013 Elgato Systems GmbH.
// Copyright (c) 2011-2014 Kornel Lesiński.
// Copyright (c) 2015-2017 Mayur Pawashe.
// Copyright (c) 2014 C.W. Betts.
// Copyright (c) 2014 Petroules Corporation.
// Copyright (c) 2014 Big Nerd Ranch.
// All rights reserved.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

#ifndef PEGBOARD_UPDATER_SPARKLE_INTERFACE_H_
#define PEGBOARD_UPDATER_SPARKLE_INTERFACE_H_

#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

@class SPUUpdater;

// SPUAppcastSigningValidationStatus.h.
typedef NS_ENUM(NSInteger, SPUAppcastSigningValidationStatus) {
  SPUAppcastSigningValidationStatusSkipped = 0,
  SPUAppcastSigningValidationStatusSucceeded,
  SPUAppcastSigningValidationStatusFailed,
};

// SUAppcastItem.h (only what the updater reads).
@interface SUAppcastItem : NSObject
// Every element of the item: an element Sparkle does not know is there under
// its qualified name ("pegboard:status") with its text, trimmed.
@property(nonatomic, readonly, copy) NSDictionary* propertiesDictionary;
@end

// SUAppcast.h (only what the updater reads).
@interface SUAppcast : NSObject
@property(readonly, nonatomic, copy) NSArray<SUAppcastItem*>* items;
// Succeeded only when the feed's EdDSA signature was verified. Failed when
// verification failed but Sparkle went on anyway (its recovery after
// SUSignedFeedFailureExpirationInterval, for a key rotation).
@property(nonatomic, readonly)
    SPUAppcastSigningValidationStatus signingValidationStatus;
@end

// SPUUpdaterDelegate.h (only the methods the updater implements).
@protocol SPUUpdaterDelegate <NSObject>
@optional
// The channels the updater may take items of besides the default channel.
- (NSSet<NSString*>*)allowedChannelsForUpdater:(SPUUpdater*)updater;
// The feed URL; when it returns non-nil, Sparkle uses it before the user
// defaults' SUFeedURL and the Info.plist's.
- (nullable NSString*)feedURLStringForUpdater:(SPUUpdater*)updater;
// Called right before Sparkle terminates the app to relaunch it after an
// update.
- (void)updaterWillRelaunchApplication:(SPUUpdater*)updater;
// Called with the appcast Sparkle read, before it looks for an update in it
// (and before it filters the items by channel).
- (void)updater:(SPUUpdater*)updater
    didFinishLoadingAppcast:(SUAppcast*)appcast;
@end

// SPUUpdater.h.
@interface SPUUpdater : NSObject
- (BOOL)startUpdater:(NSError* __autoreleasing*)error;
@property(nonatomic, readonly) BOOL canCheckForUpdates;
@property(nonatomic) BOOL automaticallyChecksForUpdates;
@property(nonatomic) NSTimeInterval updateCheckInterval;
@property(nonatomic) BOOL automaticallyDownloadsUpdates;
@property(nonatomic, readonly, nullable) NSURL* feedURL;
// Starts the update cycle again (the next scheduled check counts from now and
// takes the current settings, such as the allowed channels).
- (void)resetUpdateCycle;
@end

// SPUStandardUpdaterController.h.
@interface SPUStandardUpdaterController : NSObject
- (instancetype)initWithStartingUpdater:(BOOL)startUpdater
                        updaterDelegate:
                            (nullable id<SPUUpdaterDelegate>)updaterDelegate
                     userDriverDelegate:(nullable id)userDriverDelegate;
@property(nonatomic, readonly) SPUUpdater* updater;
- (IBAction)checkForUpdates:(nullable id)sender;
@end

NS_ASSUME_NONNULL_END

#endif  // PEGBOARD_UPDATER_SPARKLE_INTERFACE_H_
