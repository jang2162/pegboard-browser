// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_WEBUI_PEGBOARD_UI_H_
#define PEGBOARD_WEBUI_PEGBOARD_UI_H_

#include <string>
#include <string_view>

#include "content/public/browser/web_ui_controller.h"

namespace pegboard::webui {

// Whether `path` (after chrome://pegboard/) is a frame of a recording as the
// page asks for one: frame/r_<8 of a-z2-7>/<32 of 0-9A-F>/<6 to 10 digits>.jpg
// (this machine's), or the same after one more field, a relay's member id
// r_<16 of a-z2-7> (a remote browser's recording, phase 5a:
// frame/<relay>/<recording>/<target>/<file>). Fills the recording id, the
// frame name (<target>/<file>) and the browser: the relay's id, or empty for
// this machine's.
bool ParseFramePath(std::string_view path,
                    std::string* browser,
                    std::string* recording_id,
                    std::string* name);

// Whether `path` (after chrome://pegboard/) is a frame of a live remote screen as
// the page asks for one (phase 5 task 10b, design S38): live/v_<16 of 0-9a-f>/<n>,
// `n` 1 to 999999999 without a leading zero (the page's count of the images it
// asked for). Fills the stream and the number.
bool ParseLivePath(std::string_view path, std::string* stream, int* number);

// Whether `bytes` start as a JPEG does (FF D8 FF): what a live frame must be.
bool IsJpeg(std::string_view bytes);

// chrome://pegboard (3-3 design 5.4): its data source (the built-in
// resources and the recordings' frames, with a CSP that allows only its own
// scripts and Trusted Types without a policy) and its message handler.
class PegboardUI : public content::WebUIController {
 public:
  explicit PegboardUI(content::WebUI* web_ui);
  PegboardUI(const PegboardUI&) = delete;
  PegboardUI& operator=(const PegboardUI&) = delete;
  ~PegboardUI() override;

 private:
  WEB_UI_CONTROLLER_TYPE_DECL();
};

}  // namespace pegboard::webui

#endif  // PEGBOARD_WEBUI_PEGBOARD_UI_H_
