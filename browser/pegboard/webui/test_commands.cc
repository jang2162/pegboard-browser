// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/webui/test_commands.h"

#include "pegboard/ui/buildflags.h"

#if BUILDFLAG(PEGBOARD_TEST_HOOKS)

#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/no_destructor.h"
#include "base/strings/string_split.h"
#include "base/strings/utf_string_conversions.h"
#include "base/threading/thread_restrictions.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/tab_list/tab_list_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/common/isolated_world_ids.h"
#include "pegboard/common/agent_profile.h"
#include "pegboard/ui/test_hooks.h"
#include "pegboard/webui/open_ui.h"
#include "pegboard/webui/pegboard_ui_config.h"
#include "pegboard/webui/ui_broker.h"

namespace pegboard::webui {

namespace {

constexpr base::TimeDelta kPollEvery = base::Milliseconds(200);

std::string DirOf(content::WebContents* contents) {
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  return profile->GetOriginalProfile()->GetBaseName().AsUTF8Unsafe();
}

// Every tab of every window, the most recently active window first.
std::vector<content::WebContents*> AllTabs() {
  std::vector<content::WebContents*> all;
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
      [&all](BrowserWindowInterface* window) {
        if (TabListInterface* list = TabListInterface::From(window)) {
          // The active tab first, then the others once each.
          tabs::TabInterface* active = list->GetActiveTab();
          if (active) {
            all.push_back(active->GetContents());
          }
          for (tabs::TabInterface* tab : list->GetAllTabs()) {
            if (tab != active) {
              all.push_back(tab->GetContents());
            }
          }
        }
        return true;
      });
  return all;
}

void Log(const base::Value* id, base::DictValue entry) {
  if (id) {
    entry.Set("id", id->Clone());
  }
  test_hooks::LogUi(entry);
}

void Run(const base::DictValue& command) {
  const base::Value* id = command.Find("id");
  const std::string* cmd = command.FindString("cmd");
  base::DictValue entry;
  entry.Set("ok", true);
  if (!cmd) {
    entry.Set("ok", false);
    entry.Set("error", "missing cmd");
  } else if (*cmd == "open") {
    const std::string* path = command.FindString("path");
    std::string error;
    content::WebContents* opened =
        OpenPegboardUI(path ? *path : std::string(), &error);
    entry.Set("ok", opened != nullptr);
    if (opened) {
      entry.Set("url", opened->GetVisibleURL().spec());
      entry.Set("profile", DirOf(opened));
    } else {
      entry.Set("error", error);
    }
  } else if (*cmd == "eval") {
    const std::string* expr = command.FindString("expr");
    const bool gesture = command.FindBool("gesture").value_or(false);
    content::WebContents* page = nullptr;
    for (content::WebContents* c : AllTabs()) {
      if (c->GetLastCommittedURL().host() == kPegboardHost && c->GetWebUI()) {
        page = c;
        break;
      }
    }
    if (!expr || !page) {
      entry.Set("ok", false);
      entry.Set("error", expr ? "no page" : "missing expr");
    } else {
      content::RenderFrameHost* frame = page->GetPrimaryMainFrame();
      auto done = base::BindOnce(
          [](std::optional<base::Value> id, base::Value result) {
            base::DictValue e;
            e.Set("ok", true);
            e.Set("result", std::move(result));
            Log(id ? &*id : nullptr, std::move(e));
          },
          id ? std::optional<base::Value>(id->Clone()) : std::nullopt);
      if (gesture) {
        frame->ExecuteJavaScriptWithUserGestureForTests(
            base::UTF8ToUTF16(*expr), std::move(done),
            content::ISOLATED_WORLD_ID_GLOBAL);
      } else {
        frame->ExecuteJavaScriptForTests(base::UTF8ToUTF16(*expr),
                                         std::move(done),
                                         content::ISOLATED_WORLD_ID_GLOBAL);
      }
      return;  // Logged when the result comes.
    }
  } else if (*cmd == "tabs") {
    base::ListValue tabs;
    for (content::WebContents* c : AllTabs()) {
      base::DictValue t;
      t.Set("url", c->GetLastCommittedURL().spec());
      t.Set("profile", DirOf(c));
      t.Set("agent", IsAgentDirectoryName(DirOf(c)));
      t.Set("offTheRecord", c->GetBrowserContext()->IsOffTheRecord());
      t.Set("webui", c->GetWebUI() != nullptr);
      tabs.Append(std::move(t));
    }
    entry.Set("tabs", std::move(tabs));
  } else if (*cmd == "state") {
    entry.Set("connected", UiBroker::Get().connected());
    entry.Set("waiting", static_cast<int>(UiBroker::Get().waiting()));
    entry.Set("menu", HasAppMenuItem());
  } else if (*cmd == "menu") {
    entry.Set("menu", HasAppMenuItem());
    RunAppMenuItem();
  } else {
    entry.Set("ok", false);
    entry.Set("error", "unknown command");
  }
  Log(id, std::move(entry));
}

class TestCommands {
 public:
  explicit TestCommands(base::FilePath file) : file_(std::move(file)) {
    timer_.Start(
        FROM_HERE, kPollEvery,
        base::BindRepeating(&TestCommands::Poll, base::Unretained(this)));
  }

 private:
  void Poll() {
    std::string text;
    {
      base::ScopedAllowBlockingForTesting allow_blocking;
      if (!base::ReadFileToString(file_, &text)) {
        return;
      }
    }
    const size_t end = text.rfind('\n');
    if (end == std::string::npos) {
      return;
    }
    std::vector<std::string> lines = base::SplitString(
        text.substr(0, end), "\n", base::KEEP_WHITESPACE, base::SPLIT_WANT_ALL);
    while (done_ < lines.size()) {
      const std::string line = lines[done_++];
      if (line.empty()) {
        continue;
      }
      std::optional<base::Value> parsed =
          base::JSONReader::Read(line, base::JSON_PARSE_RFC);
      if (!parsed || !parsed->is_dict()) {
        Log(nullptr, base::DictValue()
                         .Set("ok", false)
                         .Set("error", "not a JSON object"));
        continue;
      }
      Run(parsed->GetDict());
    }
  }

  const base::FilePath file_;
  size_t done_ = 0;
  base::RepeatingTimer timer_;
};

std::unique_ptr<TestCommands>& Instance() {
  static base::NoDestructor<std::unique_ptr<TestCommands>> instance;
  return *instance;
}

}  // namespace

void StartTestCommands() {
  std::optional<base::FilePath> file = test_hooks::UiCommandsFile();
  if (file) {
    Instance() = std::make_unique<TestCommands>(*file);
  }
}

void StopTestCommands() {
  Instance().reset();
}

}  // namespace pegboard::webui

#else  // BUILDFLAG(PEGBOARD_TEST_HOOKS)

namespace pegboard::webui {

void StartTestCommands() {}
void StopTestCommands() {}

}  // namespace pegboard::webui

#endif  // BUILDFLAG(PEGBOARD_TEST_HOOKS)
