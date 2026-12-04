// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/bookmarks/bookmark_sets.h"

#include <utility>

#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/types/expected_macros.h"
#include "base/uuid.h"
#include "chrome/browser/bookmarks/bookmark_merged_surface_service_factory.h"
#include "chrome/browser/bookmarks/bookmark_model_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "components/bookmarks/browser/bookmark_model.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "components/power_bookmarks/core/bookmark_client_base.h"
#include "components/pref_registry/pref_registry_syncable.h"
#include "components/prefs/pref_service.h"
#include "pegboard/common/agent_profile.h"

namespace pegboard {

namespace {

using bookmarks::BookmarkModel;
using bookmarks::BookmarkNode;

// The bookmark client of every Chrome profile is a ChromeBookmarkClient
// (chrome/browser/bookmarks/bookmark_model_factory.cc), which is a
// BookmarkClientBase: it takes save location providers.
power_bookmarks::BookmarkClientBase* ClientOf(BookmarkModel* model) {
  return static_cast<power_bookmarks::BookmarkClientBase*>(model->client());
}

}  // namespace

// static
BookmarkSets* BookmarkSets::Get(Profile* profile) {
  if (!profile) {
    return nullptr;
  }
  return BookmarkSetsFactory::GetInstance()->GetExisting(profile);
}

BookmarkSets::BookmarkSets(PrefService* prefs, BookmarkModel* model)
    : prefs_(prefs), model_(model) {
  registrar_.Init(prefs_);
  registrar_.Add(kSelectedSetPref,
                 base::BindRepeating(&BookmarkSets::Refresh,
                                     base::Unretained(this), /*force=*/true));
  model_->AddObserver(this);
  ClientOf(model_)->AddSuggestedSaveLocationProvider(this);
  Refresh(/*force=*/false);
}

BookmarkSets::~BookmarkSets() = default;

const BookmarkNode* BookmarkSets::Selected() const {
  // Read strictly, never rewritten here: a value of the wrong form is the
  // default.
  return bookmark_sets::ResolveSet(*model_,
                                   prefs_->GetString(kSelectedSetPref));
}

std::vector<const BookmarkNode*> BookmarkSets::Sets() const {
  return bookmark_sets::ListSets(*model_);
}

const BookmarkNode* BookmarkSets::Container() const {
  return bookmark_sets::FindContainer(*model_);
}

void BookmarkSets::Select(const BookmarkNode* set) {
  if (!set) {
    prefs_->ClearPref(kSelectedSetPref);
    return;
  }
  const std::string uuid = set->uuid().AsLowercaseString();
  if (bookmark_sets::ResolveSet(*model_, uuid) != set) {
    return;
  }
  prefs_->SetString(kSelectedSetPref, uuid);
}

base::expected<const BookmarkNode*, bookmark_sets::NameError>
BookmarkSets::Create(std::u16string_view name) {
  ASSIGN_OR_RETURN(std::u16string checked,
                   bookmark_sets::CheckName(*model_, name, nullptr));
  const BookmarkNode* set = bookmark_sets::CreateSet(*model_, checked);
  if (!set) {
    // The container's UUID is taken by something else (not a folder, or in
    // the account storage): nothing is made, and the person is told so.
    return base::unexpected(bookmark_sets::NameError::kUnavailable);
  }
  Select(set);
  return set;
}

base::expected<void, bookmark_sets::NameError> BookmarkSets::Rename(
    const BookmarkNode* set,
    std::u16string_view name) {
  ASSIGN_OR_RETURN(std::u16string checked,
                   bookmark_sets::CheckName(*model_, name, set));
  if (bookmark_sets::ResolveSet(*model_, set->uuid().AsLowercaseString()) ==
      set) {
    bookmark_sets::RenameSet(*model_, set, checked);
  }
  return base::ok();
}

void BookmarkSets::Delete(const BookmarkNode* set,
                          bookmark_sets::DeleteMode mode) {
  if (bookmark_sets::ResolveSet(*model_, set->uuid().AsLowercaseString()) !=
      set) {
    return;
  }
  if (Selected() == set) {
    Select(nullptr);
  }
  bookmark_sets::DeleteSet(*model_, set, mode);
}

void BookmarkSets::AddObserver(Observer* observer) {
  observers_.AddObserver(observer);
}

void BookmarkSets::RemoveObserver(Observer* observer) {
  observers_.RemoveObserver(observer);
}

void BookmarkSets::Shutdown() {
  for (Observer& observer : observers_) {
    observer.OnBookmarkSetsShutdown();
  }
  ClientOf(model_)->RemoveSuggestedSaveLocationProvider(this);
  model_->RemoveObserver(this);
  registrar_.RemoveAll();
}

void BookmarkSets::Refresh(bool force) {
  const BookmarkNode* shown = Selected();
  std::string uuid = shown ? shown->uuid().AsLowercaseString() : std::string();
  std::u16string title = shown ? shown->GetTitle() : std::u16string();
  if (!force && uuid == told_uuid_ && title == told_title_) {
    return;
  }
  told_uuid_ = std::move(uuid);
  told_title_ = std::move(title);
  for (Observer& observer : observers_) {
    observer.OnShownFolderMayChange();
  }
}

// Other changes (favicons, meta info, reordering) change neither the shown
// folder nor its name.
void BookmarkSets::BookmarkModelChanged() {}

void BookmarkSets::BookmarkModelLoaded(bool ids_reassigned) {
  Refresh(/*force=*/true);
}

void BookmarkSets::BookmarkNodeMoved(const BookmarkNode* old_parent,
                                     size_t old_index,
                                     const BookmarkNode* new_parent,
                                     size_t new_index) {
  // A shown set moved out of the container (or a folder with the selected
  // UUID moved in) changes what resolves; the bars' buttons are still alive.
  Refresh(/*force=*/false);
}

void BookmarkSets::BookmarkNodeAdded(const BookmarkNode* parent,
                                     size_t index,
                                     bool added_by_user) {
  Refresh(/*force=*/false);
}

void BookmarkSets::OnWillRemoveBookmarks(const BookmarkNode* parent,
                                         size_t old_index,
                                         const BookmarkNode* node,
                                         const base::Location& location) {
  const BookmarkNode* shown = Selected();
  if (!shown || !shown->HasAncestor(node)) {
    return;
  }
  // The shown set, or a folder holding it, is about to be removed: the
  // selection goes back to the default first, so that the bars, told now
  // while every node is still alive, drop their buttons and show the default
  // (the preference change tells them).
  prefs_->ClearPref(kSelectedSetPref);
  Refresh(/*force=*/false);
}

void BookmarkSets::BookmarkNodeRemoved(
    const BookmarkNode* parent,
    size_t old_index,
    const BookmarkNode* node,
    const std::set<GURL>& no_longer_bookmarked,
    const base::Location& location) {
  Refresh(/*force=*/false);
}

void BookmarkSets::BookmarkNodeChanged(const BookmarkNode* node) {
  Refresh(/*force=*/false);
}

void BookmarkSets::BookmarkAllUserNodesRemoved(
    const std::set<GURL>& removed_urls,
    const base::Location& location) {
  // The bars drop their buttons themselves; the selection now resolves to
  // the default.
  Refresh(/*force=*/false);
}

const BookmarkNode* BookmarkSets::GetSuggestion(const GURL& url) {
  return bookmark_sets::SaveLocation(*model_, Selected());
}

// Even right after the person moved a bookmark out of the suggested folder,
// the next one goes to the shown set again.
base::TimeDelta BookmarkSets::GetBackoffTime() {
  // (Upstream keeps a rejected folder out while its back-off time is still
  // ahead: 1 ms is over by the next save.)
  return base::Milliseconds(1);
}

std::string BookmarkSets::GetFeatureNameForMetrics() {
  return "PegboardBookmarkSets";
}

void BookmarkSets::OnSuggestionRejected() {}

BookmarkSets* BookmarkSetsFactory::GetExisting(Profile* profile) {
  // Made with the profile (ServiceIsCreatedWithBrowserContext), so never
  // made here: also safe while the profile's services shut down.
  return static_cast<BookmarkSets*>(
      GetServiceForBrowserContext(profile, /*create=*/false));
}

// static
BookmarkSetsFactory* BookmarkSetsFactory::GetInstance() {
  static base::NoDestructor<BookmarkSetsFactory> instance;
  return instance.get();
}

BookmarkSetsFactory::BookmarkSetsFactory()
    : ProfileKeyedServiceFactory(
          "PegboardBookmarkSets",
          ProfileSelections::BuildRedirectedInIncognito()) {
  DependsOn(BookmarkModelFactory::GetInstance());
  // The bars' data layer goes away after this service (its observers, the
  // set selectors, stop observing first).
  DependsOn(BookmarkMergedSurfaceServiceFactory::GetInstance());
}

BookmarkSetsFactory::~BookmarkSetsFactory() = default;

std::unique_ptr<KeyedService>
BookmarkSetsFactory::BuildServiceInstanceForBrowserContext(
    content::BrowserContext* context) const {
  Profile* profile = Profile::FromBrowserContext(context);
  // Agent profiles keep upstream's bookmark bar, star and menus (K17).
  if (IsAgentDirectoryName(profile->GetBaseName().AsUTF8Unsafe())) {
    return nullptr;
  }
  BookmarkModel* model = BookmarkModelFactory::GetForBrowserContext(profile);
  if (!model) {
    return nullptr;
  }
  return std::make_unique<BookmarkSets>(profile->GetPrefs(), model);
}

void BookmarkSetsFactory::RegisterProfilePrefs(
    user_prefs::PrefRegistrySyncable* registry) {
  // No sync flag: the selection stays on this device (Q12 (c)).
  registry->RegisterStringPref(kSelectedSetPref, std::string());
}

bool BookmarkSetsFactory::ServiceIsCreatedWithBrowserContext() const {
  // Early, so that the save location provider is there for the first star.
  return true;
}

}  // namespace pegboard
