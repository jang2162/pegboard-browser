// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_BOOKMARKS_BOOKMARK_SETS_H_
#define PEGBOARD_BOOKMARKS_BOOKMARK_SETS_H_

#include <memory>
#include <string>
#include <string_view>
#include <vector>

#include "base/memory/raw_ptr.h"
#include "base/no_destructor.h"
#include "base/observer_list.h"
#include "base/observer_list_types.h"
#include "base/types/expected.h"
#include "chrome/browser/profiles/profile_keyed_service_factory.h"
#include "components/bookmarks/browser/base_bookmark_model_observer.h"
#include "components/keyed_service/core/keyed_service.h"
#include "components/power_bookmarks/core/suggested_save_location_provider.h"
#include "components/prefs/pref_change_registrar.h"
#include "pegboard/bookmarks/sets_model.h"

class PrefService;
class Profile;

namespace pegboard {

// The profile preference holding the shown set: its folder's UUID, empty for
// the default. Per profile and per device (not synced, K4).
inline constexpr char kSelectedSetPref[] = "pegboard.bookmark_sets.selected";

// A person's profile's bookmark sets (phase 3-2 design 5.2): which folder its
// bookmark bars show, the set rules of sets_model.h with a notice to
// observers whenever the shown folder may change, and the save location of
// new bookmarks (a suggestion provider of the bookmark client). Agent, guest
// and system profiles have none (BookmarkSets::Get is nullptr): their bars,
// star and menus are upstream's.
class BookmarkSets : public KeyedService,
                     public bookmarks::BaseBookmarkModelObserver,
                     public power_bookmarks::SuggestedSaveLocationProvider {
 public:
  class Observer : public base::CheckedObserver {
   public:
    // The shown folder, or the shown set's name, may have changed. Comes
    // before a shown set (or a folder holding it) is removed, while its
    // nodes are still alive, and after the selection changed.
    virtual void OnShownFolderMayChange() = 0;
    // The service is going away (profile shutdown): stop observing.
    virtual void OnBookmarkSetsShutdown() {}
  };

  // The service of `profile`'s original profile (an incognito profile shares
  // it), or nullptr for agent, guest and system profiles.
  static BookmarkSets* Get(Profile* profile);

  BookmarkSets(PrefService* prefs, bookmarks::BookmarkModel* model);
  BookmarkSets(const BookmarkSets&) = delete;
  BookmarkSets& operator=(const BookmarkSets&) = delete;
  ~BookmarkSets() override;

  bookmarks::BookmarkModel* model() const { return model_; }

  // The shown set, resolved anew on every call (K5), or nullptr: the default.
  const bookmarks::BookmarkNode* Selected() const;
  // The sets in order, and the container (or nullptr).
  std::vector<const bookmarks::BookmarkNode*> Sets() const;
  const bookmarks::BookmarkNode* Container() const;

  // Shows `set` (nullptr: the default). A node that is not a set is ignored.
  void Select(const bookmarks::BookmarkNode* set);
  // Makes a set and shows it (K9).
  base::expected<const bookmarks::BookmarkNode*, bookmark_sets::NameError>
  Create(std::u16string_view name);
  base::expected<void, bookmark_sets::NameError> Rename(
      const bookmarks::BookmarkNode* set,
      std::u16string_view name);
  // Deletes `set` (K11); the default is shown if it was.
  void Delete(const bookmarks::BookmarkNode* set,
              bookmark_sets::DeleteMode mode);

  void AddObserver(Observer* observer);
  void RemoveObserver(Observer* observer);

  // KeyedService:
  void Shutdown() override;

  // bookmarks::BaseBookmarkModelObserver:
  void BookmarkModelChanged() override;
  void BookmarkModelLoaded(bool ids_reassigned) override;
  void BookmarkNodeMoved(const bookmarks::BookmarkNode* old_parent,
                         size_t old_index,
                         const bookmarks::BookmarkNode* new_parent,
                         size_t new_index) override;
  void BookmarkNodeAdded(const bookmarks::BookmarkNode* parent,
                         size_t index,
                         bool added_by_user) override;
  void OnWillRemoveBookmarks(const bookmarks::BookmarkNode* parent,
                             size_t old_index,
                             const bookmarks::BookmarkNode* node,
                             const base::Location& location) override;
  void BookmarkNodeRemoved(const bookmarks::BookmarkNode* parent,
                           size_t old_index,
                           const bookmarks::BookmarkNode* node,
                           const std::set<GURL>& no_longer_bookmarked,
                           const base::Location& location) override;
  void BookmarkNodeChanged(const bookmarks::BookmarkNode* node) override;
  void BookmarkAllUserNodesRemoved(const std::set<GURL>& removed_urls,
                                   const base::Location& location) override;

  // power_bookmarks::SuggestedSaveLocationProvider:
  const bookmarks::BookmarkNode* GetSuggestion(const GURL& url) override;
  base::TimeDelta GetBackoffTime() override;
  std::string GetFeatureNameForMetrics() override;
  void OnSuggestionRejected() override;

 private:
  // Resolves the shown folder again and tells the observers when it, or its
  // name, differs from what they were last told (always with `force`).
  void Refresh(bool force);

  raw_ptr<PrefService> prefs_;
  raw_ptr<bookmarks::BookmarkModel> model_;
  PrefChangeRegistrar registrar_;
  base::ObserverList<Observer> observers_;
  // What the observers were last told: the shown set's UUID (empty: the
  // default) and name. Compared only, never used to find a node.
  std::string told_uuid_;
  std::u16string told_title_;
};

class BookmarkSetsFactory : public ProfileKeyedServiceFactory {
 public:
  static BookmarkSetsFactory* GetInstance();

  // The service of `profile` (redirected from incognito), or nullptr.
  BookmarkSets* GetExisting(Profile* profile);

  BookmarkSetsFactory(const BookmarkSetsFactory&) = delete;
  BookmarkSetsFactory& operator=(const BookmarkSetsFactory&) = delete;

 private:
  friend base::NoDestructor<BookmarkSetsFactory>;

  BookmarkSetsFactory();
  ~BookmarkSetsFactory() override;

  // BrowserContextKeyedServiceFactory:
  std::unique_ptr<KeyedService> BuildServiceInstanceForBrowserContext(
      content::BrowserContext* context) const override;
  void RegisterProfilePrefs(
      user_prefs::PrefRegistrySyncable* registry) override;
  bool ServiceIsCreatedWithBrowserContext() const override;
};

}  // namespace pegboard

#endif  // PEGBOARD_BOOKMARKS_BOOKMARK_SETS_H_
