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
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_ui.h"
#include "content/public/browser/web_ui_data_source.h"
#include "pegboard/webui/pegboard_ui_config.h"
#include "pegboard/webui/resources.h"
#include "pegboard/webui/ui_broker.h"
#include "pegboard/webui/ui_handler.h"
#include "services/network/public/mojom/content_security_policy.mojom.h"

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

bool IsDigit(char c) {
  return base::IsAsciiDigit(c);
}

// The built-in resource of `path`; index.html for anything that is no
// resource (the page's own paths: /, /recordings/<id>, /settings, ...).
const Resource& ResourceFor(std::string_view path) {
  for (const Resource& r : kResources) {
    if (path == r.path) {
      return r;
    }
  }
  for (const Resource& r : kResources) {
    if (r.path == "index.html") {
      return r;
    }
  }
  return kResources[0];
}

void Serve(const std::string& path,
           content::WebUIDataSource::GotDataCallback done) {
  std::string recording_id;
  std::string name;
  if (path.starts_with("frame/")) {
    if (!ParseFramePath(path, &recording_id, &name)) {
      std::move(done).Run(nullptr);
      return;
    }
    UiBroker::Get().RequestFrame(
        recording_id, name,
        base::BindOnce(
            [](content::WebUIDataSource::GotDataCallback done,
               base::expected<std::string, UiError> frame) {
              if (!frame.has_value()) {
                std::move(done).Run(nullptr);
                return;
              }
              std::move(done).Run(
                  base::MakeRefCounted<base::RefCountedString>(
                      std::move(*frame)));
            },
            std::move(done)));
    return;
  }
  const Resource& r = ResourceFor(path);
  std::move(done).Run(base::MakeRefCounted<base::RefCountedStaticMemory>(
      base::as_byte_span(r.bytes)));
}

}  // namespace

bool ParseFramePath(std::string_view path,
                    std::string* recording_id,
                    std::string* name) {
  // frame/ r_xxxxxxxx / <32 hex> / <digits>.jpg
  constexpr std::string_view kPrefix = "frame/";
  if (!path.starts_with(kPrefix)) {
    return false;
  }
  std::string_view rest = path.substr(kPrefix.size());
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
  *recording_id = std::string(id);
  *name = std::string(frame);
  return true;
}

PegboardUI::PegboardUI(content::WebUI* web_ui)
    : content::WebUIController(web_ui) {
  content::WebUIDataSource* source = content::WebUIDataSource::CreateAndAdd(
      web_ui->GetWebContents()->GetBrowserContext(), kPegboardHost);
  using Directive = network::mojom::CSPDirectiveName;
  const std::pair<Directive, const char*> kCsp[] = {
      {Directive::DefaultSrc, "default-src 'none';"},
      {Directive::ScriptSrc, "script-src 'self' chrome://resources;"},
      {Directive::StyleSrc, "style-src 'self';"},
      {Directive::ImgSrc, "img-src 'self';"},
      {Directive::ConnectSrc, "connect-src 'none';"},
      {Directive::FontSrc, "font-src 'none';"},
      {Directive::ChildSrc, "child-src 'none';"},
      {Directive::FrameSrc, "frame-src 'none';"},
      {Directive::WorkerSrc, "worker-src 'none';"},
      {Directive::ObjectSrc, "object-src 'none';"},
      {Directive::MediaSrc, "media-src 'none';"},
      {Directive::BaseURI, "base-uri 'none';"},
      {Directive::FormAction, "form-action 'none';"},
      {Directive::FrameAncestors, "frame-ancestors 'none';"},
      // No policy: no string ever becomes HTML or a script.
      {Directive::RequireTrustedTypesFor, "require-trusted-types-for 'script';"},
      {Directive::TrustedTypes, "trusted-types;"},
  };
  for (const auto& [directive, value] : kCsp) {
    source->OverrideContentSecurityPolicy(directive, value);
  }
  source->SetRequestFilter(
      base::BindRepeating([](const std::string&) { return true; }),
      base::BindRepeating(&Serve));
  web_ui->AddMessageHandler(std::make_unique<UiHandler>());
}

PegboardUI::~PegboardUI() = default;

WEB_UI_CONTROLLER_TYPE_IMPL(PegboardUI)

}  // namespace pegboard::webui
