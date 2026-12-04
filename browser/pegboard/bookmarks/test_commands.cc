// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/bookmarks/test_commands.h"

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
#include "base/location.h"
#include "base/memory/raw_ref.h"
#include "base/no_destructor.h"
#include "base/strings/string_split.h"
#include "base/strings/utf_string_conversions.h"
#include "base/threading/thread_restrictions.h"
#include "base/timer/timer.h"
#include "base/uuid.h"
#include "base/values.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/bookmarks/bookmark_model_factory.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/ui/browser_commands.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "chrome/browser/ui/views/bookmarks/bookmark_bar_view.h"
#include "chrome/browser/ui/views/bookmarks/bookmark_bubble_view.h"
#include "chrome/browser/ui/views/frame/browser_view.h"
#include "components/bookmarks/browser/bookmark_model.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "components/bookmarks/browser/bookmark_utils.h"
#include "components/bookmarks/common/bookmark_metrics.h"
#include "components/bookmarks/common/bookmark_pref_names.h"
#include "components/prefs/pref_service.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/web_contents.h"
#include "pegboard/bookmarks/bookmark_sets.h"
#include "pegboard/bookmarks/sets_model.h"
#include "pegboard/bookmarks/test_commands_bar.h"
#include "pegboard/common/agent_profile.h"
#include "pegboard/ui/test_hooks.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/views/view.h"
#include "ui/views/widget/widget.h"
#include "url/gurl.h"

namespace pegboard::bookmark_sets {

namespace {

using bookmarks::BookmarkModel;
using bookmarks::BookmarkNode;

constexpr base::TimeDelta kPollEvery = base::Milliseconds(200);

std::string DirOf(Profile* profile) {
  return profile->GetOriginalProfile()->GetBaseName().AsUTF8Unsafe();
}

bool IsAgent(Profile* profile) {
  return IsAgentDirectoryName(DirOf(profile));
}

std::string Uuid(const BookmarkNode* node) {
  return node ? node->uuid().AsLowercaseString() : std::string();
}

const char* NameErrorText(NameError error) {
  switch (error) {
    case NameError::kEmpty:
      return "empty";
    case NameError::kTooLong:
      return "tooLong";
    case NameError::kBadCharacter:
      return "badCharacter";
    case NameError::kReserved:
      return "reserved";
    case NameError::kTaken:
      return "taken";
    case NameError::kUnavailable:
      return "unavailable";
  }
  return "?";
}

// The normal windows, the most recently active first.
std::vector<BrowserWindowInterface*> NormalWindows() {
  std::vector<BrowserWindowInterface*> windows;
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
      [&windows](BrowserWindowInterface* browser) {
        if (browser->GetType() == BrowserWindowInterface::TYPE_NORMAL) {
          windows.push_back(browser);
        }
        return true;
      });
  return windows;
}

// The most recent normal, not incognito window of a person's profile (or of
// the profile `dir`, when given).
BrowserWindowInterface* PersonWindow(const std::string* dir) {
  for (BrowserWindowInterface* browser : NormalWindows()) {
    Profile* profile = browser->GetProfile();
    if (profile->IsOffTheRecord()) {
      continue;
    }
    if (dir ? DirOf(profile) == *dir : !IsAgent(profile)) {
      return browser;
    }
  }
  return nullptr;
}

// One command's run: its arguments, and its outcome.
class Run {
 public:
  explicit Run(const base::DictValue& command) : command_(command) {}

  const base::DictValue& command() const { return *command_; }
  const std::string* Str(std::string_view key) const {
    return command_->FindString(key);
  }

  void Fail(std::string error) {
    if (!error_) {
      error_ = std::move(error);
    }
  }
  bool failed() const { return error_.has_value(); }
  const std::optional<std::string>& error() const { return error_; }
  base::DictValue& result() { return result_; }

  // The profile the command names ("profile": <directory>, "incognito":
  // true for its incognito profile), by default the most recent person
  // window's.
  Profile* TargetProfile() {
    Profile* profile = nullptr;
    if (const std::string* dir = Str("profile")) {
      for (Profile* p :
           g_browser_process->profile_manager()->GetLoadedProfiles()) {
        if (DirOf(p) == *dir) {
          profile = p;
        }
      }
    } else if (BrowserWindowInterface* browser = PersonWindow(nullptr)) {
      profile = browser->GetProfile();
    }
    if (!profile) {
      Fail("no profile");
      return nullptr;
    }
    if (command_->FindBool("incognito").value_or(false)) {
      profile = profile->GetPrimaryOTRProfile(/*create_if_needed=*/true);
    }
    return profile;
  }

  BookmarkModel* TargetModel() {
    Profile* profile = TargetProfile();
    if (!profile) {
      return nullptr;
    }
    BookmarkModel* model = BookmarkModelFactory::GetForBrowserContext(
        profile->GetOriginalProfile());
    if (!model || !model->loaded()) {
      Fail("no model");
      return nullptr;
    }
    return model;
  }

  BookmarkSets* TargetSets() {
    Profile* profile = TargetProfile();
    if (!profile) {
      return nullptr;
    }
    BookmarkSets* sets = BookmarkSets::Get(profile);
    if (!sets) {
      Fail("no service");
    }
    return sets;
  }

  // The node `key` names: "bar", "other", "container" or a UUID.
  const BookmarkNode* Node(BookmarkModel* model, std::string_view key) {
    const std::string* ref = Str(key);
    if (!ref) {
      Fail(std::string("missing ") + std::string(key));
      return nullptr;
    }
    const BookmarkNode* node = nullptr;
    if (*ref == "bar") {
      node = model->bookmark_bar_node();
    } else if (*ref == "other") {
      node = model->other_node();
    } else if (*ref == "container") {
      node = FindContainer(*model);
    } else {
      node = model->GetNodeByUuid(
          base::Uuid::ParseLowercase(*ref),
          BookmarkModel::NodeTypeForUuidLookup::kLocalOrSyncableNodes);
    }
    if (!node) {
      Fail("no node " + *ref);
    }
    return node;
  }

 private:
  const raw_ref<const base::DictValue> command_;
  std::optional<std::string> error_;
  base::DictValue result_;
};

base::DictValue Tree(const BookmarkNode* node) {
  base::DictValue out;
  out.Set("uuid", Uuid(node));
  out.Set("title", base::UTF16ToUTF8(node->GetTitle()));
  if (node->is_url()) {
    out.Set("url", node->url().spec());
    return out;
  }
  base::ListValue children;
  for (const auto& child : node->children()) {
    children.Append(Tree(child.get()));
  }
  out.Set("children", std::move(children));
  return out;
}

void ModelCommand(Run& run, const std::string& cmd) {
  BookmarkModel* model = run.TargetModel();
  if (!model) {
    return;
  }
  if (cmd == "model.tree") {
    run.result().Set("bar", Tree(model->bookmark_bar_node()));
    run.result().Set("other", Tree(model->other_node()));
    return;
  }
  if (cmd == "model.add") {
    const BookmarkNode* parent = run.Node(model, "parent");
    const std::string* title = run.Str("title");
    if (!parent || !title) {
      run.Fail("missing parent or title");
      return;
    }
    const size_t index = static_cast<size_t>(
        run.command().FindInt("index").value_or(parent->children().size()));
    const std::string* url = run.Str("url");
    const BookmarkNode* added =
        url ? model->AddNewURL(parent, index, base::UTF8ToUTF16(*title),
                               GURL(*url))
            : model->AddFolder(parent, index, base::UTF8ToUTF16(*title));
    run.result().Set("uuid", Uuid(added));
    return;
  }
  if (cmd == "model.move") {
    const BookmarkNode* node = run.Node(model, "node");
    const BookmarkNode* parent = run.Node(model, "parent");
    if (!node || !parent) {
      return;
    }
    const size_t index = static_cast<size_t>(
        run.command().FindInt("index").value_or(parent->children().size()));
    model->Move(node, parent, index);
    return;
  }
  if (cmd == "model.remove") {
    if (const BookmarkNode* node = run.Node(model, "node")) {
      model->Remove(node, bookmarks::metrics::BookmarkEditSource::kUser,
                    FROM_HERE);
    }
    return;
  }
  if (cmd == "model.rename") {
    const BookmarkNode* node = run.Node(model, "node");
    const std::string* title = run.Str("title");
    if (node && title) {
      model->SetTitle(node, base::UTF8ToUTF16(*title),
                      bookmarks::metrics::BookmarkEditSource::kUser);
    }
    return;
  }
  if (cmd == "model.sort") {
    if (const BookmarkNode* node = run.Node(model, "node")) {
      model->SortChildren(node);
    }
    return;
  }
  run.Fail("unknown command");
}

void SetsCommand(Run& run, const std::string& cmd) {
  BookmarkSets* sets = run.TargetSets();
  if (!sets) {
    return;
  }
  BookmarkModel* model = sets->model();
  if (cmd == "sets.create") {
    const std::string* name = run.Str("name");
    if (!name) {
      run.Fail("missing name");
      return;
    }
    auto made = sets->Create(base::UTF8ToUTF16(*name));
    if (!made.has_value()) {
      run.Fail(NameErrorText(made.error()));
      return;
    }
    run.result().Set("uuid", Uuid(*made));
    run.result().Set("name", base::UTF16ToUTF8((*made)->GetTitle()));
    return;
  }
  if (cmd == "sets.select") {
    const std::string* set = run.Str("set");
    if (set && *set == "default") {
      sets->Select(nullptr);
      return;
    }
    if (const BookmarkNode* node = run.Node(model, "set")) {
      sets->Select(node);
    }
    return;
  }
  const BookmarkNode* set = run.Node(model, "set");
  if (!set) {
    return;
  }
  if (cmd == "sets.rename") {
    const std::string* name = run.Str("name");
    if (!name) {
      run.Fail("missing name");
      return;
    }
    auto renamed = sets->Rename(set, base::UTF8ToUTF16(*name));
    if (!renamed.has_value()) {
      run.Fail(NameErrorText(renamed.error()));
    }
    return;
  }
  if (cmd == "sets.delete") {
    const std::string* mode = run.Str("mode");
    sets->Delete(set, mode && *mode == "delete" ? DeleteMode::kDeleteContents
                                                : DeleteMode::kMoveToOther);
    return;
  }
  run.Fail("unknown command");
}

// Bookmarks the active tab of the most recent person window as the star
// does (the command a click on it runs), closes the bubble and reports the
// new bookmark's folder.
void Star(Run& run) {
  const std::string* dir = run.Str("profile");
  BrowserWindowInterface* browser = PersonWindow(dir);
  if (!browser || !browser->GetActiveTabInterface()) {
    run.Fail("no window");
    return;
  }
  const GURL url =
      browser->GetActiveTabInterface()->GetContents()->GetLastCommittedURL();
  BookmarkModel* model =
      BookmarkModelFactory::GetForBrowserContext(browser->GetProfile());
  if (!chrome::ExecuteCommand(browser, IDC_BOOKMARK_THIS_TAB)) {
    run.Fail("star not run");
  }
  BookmarkBubbleView::Hide();
  const BookmarkNode* node = model->GetMostRecentlyAddedUserNodeForURL(url);
  run.result().Set("url", url.spec());
  run.result().Set("parent", node ? Uuid(node->parent()) : std::string());
}

void Window(Run& run, const std::string& cmd) {
  if (cmd == "window.new") {
    Profile* profile = run.TargetProfile();
    if (profile) {
      chrome::NewEmptyWindow(profile, /*should_trigger_session_restore=*/false);
    }
    return;
  }
  if (cmd == "window.bounds") {
    BrowserWindowInterface* browser = PersonWindow(run.Str("profile"));
    std::optional<int> width = run.command().FindInt("width");
    if (!browser || !width) {
      run.Fail("no window or width");
      return;
    }
    gfx::Rect bounds = browser->GetWindow()->GetBounds();
    bounds.set_width(*width);
    browser->GetWindow()->SetBounds(bounds);
    return;
  }
  if (cmd == "bar.show") {
    // Shows the bookmark bar on every tab of the profile (the "Show
    // bookmarks bar" setting), so that its windows have one to look at.
    if (Profile* profile = run.TargetProfile()) {
      profile->GetOriginalProfile()->GetPrefs()->SetBoolean(
          bookmarks::prefs::kShowBookmarkBar, true);
    }
    return;
  }
  run.Fail("unknown command");
}

base::DictValue State() {
  base::DictValue state;
  base::ListValue profiles;
  for (Profile* profile :
       g_browser_process->profile_manager()->GetLoadedProfiles()) {
    base::DictValue p;
    p.Set("dir", DirOf(profile));
    p.Set("kind", IsAgent(profile) ? "agent" : "person");
    BookmarkSets* sets = BookmarkSets::Get(profile);
    p.Set("service", sets != nullptr);
    p.Set("pref", profile->GetPrefs()->GetString(kSelectedSetPref));
    BookmarkModel* model = BookmarkModelFactory::GetForBrowserContext(profile);
    if (sets) {
      p.Set("selected", Uuid(sets->Selected()));
    }
    if (model && model->loaded()) {
      base::ListValue list;
      for (const BookmarkNode* set : ListSets(*model)) {
        base::DictValue s;
        s.Set("uuid", Uuid(set));
        s.Set("name", base::UTF16ToUTF8(set->GetTitle()));
        list.Append(std::move(s));
      }
      p.Set("sets", std::move(list));
      const BookmarkNode* container = FindContainer(*model);
      if (container) {
        p.Set("container", Uuid(container));
      } else {
        p.Set("container", base::Value());
      }
    }
    profiles.Append(std::move(p));
  }
  state.Set("profiles", std::move(profiles));

  base::ListValue windows;
  for (BrowserWindowInterface* browser : NormalWindows()) {
    base::DictValue w;
    w.Set("profile", DirOf(browser->GetProfile()));
    w.Set("incognito", browser->GetProfile()->IsOffTheRecord());
    BrowserView* view = BrowserView::GetBrowserViewForBrowser(browser);
    BookmarkBarView* bar = view ? view->bookmark_bar() : nullptr;
    if (bar) {
      DescribeBar(bar, w);
    } else {
      w.Set("bar", false);
    }
    windows.Append(std::move(w));
  }
  state.Set("windows", std::move(windows));
  state.Set("dialog", DescribeDialog());
  state.Set("removalViolations", RemovalViolations());
  return state;
}

// Lays out every bar now (the bars change their buttons on the spot but lay
// out later), so that the state describes what a person would see.
void LayOutBars() {
  for (BrowserWindowInterface* browser : NormalWindows()) {
    BrowserView* view = BrowserView::GetBrowserViewForBrowser(browser);
    if (view && view->GetWidget()) {
      view->GetWidget()->LayoutRootViewIfNecessary();
    }
  }
}

base::DictValue RunCommand(const base::DictValue& command) {
  WatchRemovals();
  Run run(command);
  const std::string* cmd = run.Str("cmd");
  if (!cmd) {
    run.Fail("missing cmd");
  } else if (cmd->starts_with("model.")) {
    ModelCommand(run, *cmd);
  } else if (cmd->starts_with("sets.")) {
    SetsCommand(run, *cmd);
  } else if (*cmd == "star") {
    Star(run);
  } else if (*cmd == "allTabs") {
    if (BookmarkModel* model = run.TargetModel()) {
      run.result().Set("parent", Uuid(bookmarks::GetParentForNewNodes(model)));
    }
  } else if (cmd->starts_with("window.") || *cmd == "bar.show") {
    Window(run, *cmd);
  } else if (cmd->starts_with("bar.") || cmd->starts_with("selector.") ||
             cmd->starts_with("dialog.")) {
    BarCommand(run.command(), *cmd, run.result(),
               [&run](std::string e) { run.Fail(std::move(e)); });
  } else if (*cmd != "state") {
    run.Fail("unknown command");
  }
  LayOutBars();
  base::DictValue entry;
  if (const base::Value* id = command.Find("id")) {
    entry.Set("id", id->Clone());
  }
  entry.Set("ok", !run.failed());
  if (run.error()) {
    entry.Set("error", *run.error());
  }
  entry.Set("result", std::move(run.result()));
  entry.Set("state", State());
  return entry;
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
    // Complete lines only: a command is run once its line ends.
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
          base::JSONReader::Read(line, base::JSON_PARSE_CHROMIUM_EXTENSIONS);
      if (!parsed || !parsed->is_dict()) {
        base::DictValue entry;
        entry.Set("ok", false);
        entry.Set("error", "not a JSON object");
        test_hooks::LogBookmark(entry);
        continue;
      }
      test_hooks::LogBookmark(RunCommand(parsed->GetDict()));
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
  std::optional<base::FilePath> file = test_hooks::BookmarkCommandsFile();
  if (!file) {
    return;
  }
  Instance() = std::make_unique<TestCommands>(*file);
}

void StopTestCommands() {
  Instance().reset();
  StopWatchingRemovals();
}

}  // namespace pegboard::bookmark_sets

#else  // BUILDFLAG(PEGBOARD_TEST_HOOKS)

namespace pegboard::bookmark_sets {

void StartTestCommands() {}
void StopTestCommands() {}

}  // namespace pegboard::bookmark_sets

#endif  // BUILDFLAG(PEGBOARD_TEST_HOOKS)
