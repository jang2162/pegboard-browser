// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/webui/pegboard_ui.h"

#include <memory>
#include <utility>

#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/memory/ref_counted_memory.h"
#include "base/strings/string_util.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/url_data_source.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_ui.h"
#include "pegboard/webui/pegboard_ui_config.h"
#include "pegboard/webui/resources.h"
#include "pegboard/webui/ui_broker.h"
#include "pegboard/webui/ui_handler.h"
#include "services/network/public/mojom/content_security_policy.mojom.h"
#include "url/gurl.h"

namespace pegboard::webui {

namespace {

bool AllOf(std::string_view s, bool (*ok)(char)) {
  for (char c : s) {
    if (!ok(c)) {
      return false;
    }
  }
  return true;
}

bool IsBase32Lower(char c) {
  return (c >= 'a' && c <= 'z') || (c >= '2' && c <= '7');
}

bool IsUpperHex(char c) {
  return base::IsAsciiDigit(c) || (c >= 'A' && c <= 'F');
}

bool IsDigit(char c) { return base::IsAsciiDigit(c); }

bool IsLowerHex(char c) {
  return base::IsAsciiDigit(c) || (c >= 'a' && c <= 'f');
}

// The built-in resource of `path`; index.html for anything that is no
// resource (the page's own paths: /, /recordings/<id>, /settings, ...).
const Resource &ResourceFor(std::string_view path) {
  for (const Resource &r : kResources) {
    if (path == r.path) {
      return r;
    }
  }
  for (const Resource &r : kResources) {
    if (r.path == "index.html") {
      return r;
    }
  }
  return kResources[0];
}

using Directive = network::mojom::CSPDirectiveName;

// The page's CSP: its own scripts and styles, frames as images, nothing else;
// Trusted Types without a policy (no string ever becomes HTML or a script).
constexpr std::pair<Directive, const char *> kCsp[] = {
    {Directive::DefaultSrc, "default-src 'none';"},
    {Directive::ScriptSrc, "script-src 'self' chrome://resources;"},
    {Directive::StyleSrc, "style-src 'self';"},
    {Directive::ImgSrc, "img-src 'self';"},
    {Directive::ConnectSrc, "connect-src 'none';"},
    {Directive::FontSrc, "font-src 'none';"},
    {Directive::ChildSrc, "child-src 'none';"},
    {Directive::FrameSrc, "frame-src 'none';"},
    {Directive::FencedFrameSrc, "fenced-frame-src 'none';"},
    {Directive::WorkerSrc, "worker-src 'none';"},
    {Directive::ObjectSrc, "object-src 'none';"},
    {Directive::MediaSrc, "media-src 'none';"},
    {Directive::BaseURI, "base-uri 'none';"},
    {Directive::FormAction, "form-action 'none';"},
    {Directive::FrameAncestors, "frame-ancestors 'none';"},
    {Directive::RequireTrustedTypesFor, "require-trusted-types-for 'script';"},
    {Directive::TrustedTypes, "trusted-types;"},
};

// chrome://pegboard's data: the built-in resources, the recordings' frames and
// the live remote screens' frames (live/) for the Pegboard page that asks
// (wc_getter), counted against that page and never for a tab being captured.
// A live frame is served only when the daemon's bytes are a JPEG, as
// image/jpeg, never cached (AllowCaching: no-cache; chrome:// responses do not
// enter the HTTP cache) and kept nowhere but in memory.
class PegboardDataSource : public content::URLDataSource {
public:
  PegboardDataSource() = default;
  PegboardDataSource(const PegboardDataSource &) = delete;
  PegboardDataSource &operator=(const PegboardDataSource &) = delete;
  ~PegboardDataSource() override = default;

  // content::URLDataSource:
  std::string GetSource() override { return kPegboardHost; }

  void StartDataRequest(const GURL &url,
                        const content::WebContents::Getter &wc_getter,
                        GotDataCallback done) override {
    const std::string path = URLDataSource::URLToRequestPath(url);
    if (path.starts_with("frame/")) {
      ServeFrame(path, wc_getter, std::move(done));
      return;
    }
    if (path.starts_with("live/")) {
      ServeLive(path, wc_getter, std::move(done));
      return;
    }
    const Resource &r = ResourceFor(path);
    std::move(done).Run(base::MakeRefCounted<base::RefCountedStaticMemory>(
        base::as_byte_span(r.bytes)));
  }

  std::string GetMimeType(const GURL &url) override {
    const std::string_view path = url.path();
    if (path.ends_with(".js")) {
      return "text/javascript";
    }
    if (path.ends_with(".svg")) {
      return "image/svg+xml";
    }
    if (path.ends_with(".css")) {
      return "text/css";
    }
    if (path.ends_with(".jpg") || path.starts_with("/live/")) {
      return "image/jpeg";
    }
    return "text/html";
  }

  // The type goes in Content-Type (a module script needs it).
  bool ShouldServeMimeTypeAsContentTypeHeader() override { return true; }

  bool AllowCaching() override { return false; }

  std::string GetContentSecurityPolicy(Directive directive) override {
    for (const auto &[d, value] : kCsp) {
      if (d == directive) {
        return value;
      }
    }
    return std::string();
  }

  // Frames and resources are for this page only.
  std::string GetCrossOriginResourcePolicy() override { return "same-origin"; }

private:
  // The page in `contents` that may get a frame: 0 for none, or while it is
  // being captured.
  static int FramePage(const content::WebContents::Getter &wc_getter) {
    content::WebContents *contents =
        wc_getter.is_null() ? nullptr : wc_getter.Run();
    const int page = contents ? UiHandler::PageOf(contents) : 0;
    if (!page || contents->IsBeingCaptured()) {
      return 0;
    }
    return page;
  }

  static void ServeLive(const std::string &path,
                        const content::WebContents::Getter &wc_getter,
                        GotDataCallback done) {
    std::string stream;
    int number = 0;
    const int page = ParseLivePath(path, &stream, &number)
                         ? FramePage(wc_getter)
                         : 0;
    if (!page) {
      std::move(done).Run(nullptr);
      return;
    }
    UiBroker::Get().RequestLive(
        page, stream, number,
        base::BindOnce(
            [](GotDataCallback done,
               base::expected<std::string, UiError> frame) {
              // Nothing but a JPEG from the daemon becomes the image.
              if (!frame.has_value() || !IsJpeg(*frame)) {
                std::move(done).Run(nullptr);
                return;
              }
              std::move(done).Run(base::MakeRefCounted<base::RefCountedString>(
                  std::move(*frame)));
            },
            std::move(done)));
  }

  static void ServeFrame(const std::string &path,
                         const content::WebContents::Getter &wc_getter,
                         GotDataCallback done) {
    std::string browser;
    std::string recording_id;
    std::string name;
    if (!ParseFramePath(path, &browser, &recording_id, &name)) {
      std::move(done).Run(nullptr);
      return;
    }
    content::WebContents *contents =
        wc_getter.is_null() ? nullptr : wc_getter.Run();
    const int page = contents ? UiHandler::PageOf(contents) : 0;
    if (!page || contents->IsBeingCaptured()) {
      std::move(done).Run(nullptr);
      return;
    }
    UiBroker::Get().RequestFrame(
        page, browser, recording_id, name,
        base::BindOnce(
            [](GotDataCallback done,
               base::expected<std::string, UiError> frame) {
              if (!frame.has_value()) {
                std::move(done).Run(nullptr);
                return;
              }
              std::move(done).Run(base::MakeRefCounted<base::RefCountedString>(
                  std::move(*frame)));
            },
            std::move(done)));
  }
};

} // namespace

bool ParseFramePath(std::string_view path, std::string *browser,
                    std::string *recording_id, std::string *name) {
  // frame/ [r_<16 base32> /] r_xxxxxxxx / <32 hex> / <digits>.jpg
  constexpr std::string_view kPrefix = "frame/";
  if (!path.starts_with(kPrefix)) {
    return false;
  }
  std::string_view rest = path.substr(kPrefix.size());
  // A relay's member id (18 characters) first: a remote browser's frame. A
  // recording id is 10 characters, so the two never mix.
  std::string_view relay;
  if (rest.size() > 19 && rest[18] == '/') {
    relay = rest.substr(0, 18);
    if (relay.substr(0, 2) != "r_" || !AllOf(relay.substr(2), IsBase32Lower)) {
      return false;
    }
    rest = rest.substr(19);
  }
  if (rest.size() < 11 || rest.substr(0, 2) != "r_" || rest[10] != '/') {
    return false;
  }
  const std::string_view id = rest.substr(0, 10);
  if (!AllOf(id.substr(2), IsBase32Lower)) {
    return false;
  }
  rest = rest.substr(11);
  if (rest.size() < 33 || rest[32] != '/' ||
      !AllOf(rest.substr(0, 32), IsUpperHex)) {
    return false;
  }
  const std::string_view frame = rest;
  std::string_view file = rest.substr(33);
  if (!file.ends_with(".jpg")) {
    return false;
  }
  const std::string_view number = file.substr(0, file.size() - 4);
  if (number.size() < 6 || number.size() > 10 || !AllOf(number, IsDigit)) {
    return false;
  }
  *browser = std::string(relay);
  *recording_id = std::string(id);
  *name = std::string(frame);
  return true;
}

bool ParseLivePath(std::string_view path, std::string *stream, int *number) {
  // live/ v_<16 of 0-9a-f> / <1 to 9 digits, no leading zero>
  constexpr std::string_view kPrefix = "live/";
  if (!path.starts_with(kPrefix)) {
    return false;
  }
  std::string_view rest = path.substr(kPrefix.size());
  if (rest.size() < 20 || rest.substr(0, 2) != "v_" || rest[18] != '/') {
    return false;
  }
  const std::string_view id = rest.substr(0, 18);
  if (!AllOf(id.substr(2), IsLowerHex)) {
    return false;
  }
  const std::string_view n = rest.substr(19);
  if (n.empty() || n.size() > 9 || n[0] == '0' || !AllOf(n, IsDigit)) {
    return false;
  }
  int value = 0;
  for (char c : n) {
    value = value * 10 + (c - '0');
  }
  *stream = std::string(id);
  *number = value;
  return true;
}

bool IsJpeg(std::string_view bytes) {
  return bytes.size() >= 3 && static_cast<unsigned char>(bytes[0]) == 0xFF &&
         static_cast<unsigned char>(bytes[1]) == 0xD8 &&
         static_cast<unsigned char>(bytes[2]) == 0xFF;
}

PegboardUI::PegboardUI(content::WebUI *web_ui)
    : content::WebUIController(web_ui) {
  content::URLDataSource::Add(web_ui->GetWebContents()->GetBrowserContext(),
                              std::make_unique<PegboardDataSource>());
  web_ui->AddMessageHandler(std::make_unique<UiHandler>());
}

PegboardUI::~PegboardUI() = default;

WEB_UI_CONTROLLER_TYPE_IMPL(PegboardUI)

} // namespace pegboard::webui
