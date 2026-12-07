// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_WEBUI_OPEN_UI_H_
#define PEGBOARD_WEBUI_OPEN_UI_H_

#include <string>
#include <string_view>

class BrowserWindowInterface;

namespace content {
class WebContents;
}  // namespace content

namespace pegboard::webui {

// Whether chrome://pegboard/<path> may be opened by Pegboard itself: "" or
// "recordings/r_" and 8 of [a-z2-7] (a recording id).
bool IsOpenablePath(std::string_view path);

// Opens chrome://pegboard/<path> (3-3 design U23) in the most recently active
// normal window of a person's regular profile, in the tab already showing that
// address if there is one, and brings the window to the front; in a new window
// of a loaded person's profile when none has a window. Never in an agent
// profile's window (even when one is in front). The tab, or an error.
content::WebContents* OpenPegboardUI(std::string_view path, std::string* error);

// The most recently active normal window of a person's regular profile that
// is not closing (where OpenPegboardUI opens the page, and where the phase 5a
// remote and account confirmations show); nullptr when there is none. Never an
// agent profile's window, even when one is in front.
BrowserWindowInterface* PersonWindow();

// Whether `window` is a normal window of a person's regular profile (the
// profiles chrome://pegboard may exist in) that is not closing.
bool IsPersonWindow(BrowserWindowInterface* window);

// Whether `contents` is the tab of an agent profile's normal window (the
// built-in page brings only such a tab forward: "에이전트 창 보기").
bool IsAgentTab(content::WebContents* contents);

// Activates that tab and brings its window to the front.
void ShowAgentTab(content::WebContents* contents);

// The app menu's "Pegboard 열기" (macOS; nothing elsewhere), and the action
// it runs (also the test hooks' `menu`).
void InstallAppMenu();
void RemoveAppMenu();
void RunAppMenuItem();
// Whether the menu item is in the app menu now (test hooks).
bool HasAppMenuItem();

}  // namespace pegboard::webui

#endif  // PEGBOARD_WEBUI_OPEN_UI_H_
