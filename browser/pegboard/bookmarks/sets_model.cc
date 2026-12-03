// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/bookmarks/sets_model.h"

#include "base/location.h"
#include "base/memory/raw_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/string_util.h"
#include "base/uuid.h"
#include "components/bookmarks/browser/bookmark_model.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "components/bookmarks/browser/bookmark_utils.h"
#include "components/bookmarks/common/bookmark_metrics.h"
#include "pegboard/bookmarks/strings.h"

namespace pegboard::bookmark_sets {

namespace {

using bookmarks::BookmarkModel;
using bookmarks::BookmarkNode;

constexpr BookmarkModel::NodeTypeForUuidLookup kLocal =
    BookmarkModel::NodeTypeForUuidLookup::kLocalOrSyncableNodes;

// The meta info key upstream's save location suggestions put on a folder a
// bookmark was saved to by suggestion
// (components/power_bookmarks/core/bookmark_client_base.cc). Its rule for
// "no suggestion" skips such folders.
constexpr char kWasSuggestedFolderKey[] = "was_folder_suggested";

const base::Uuid& ContainerUuid() {
  static const base::NoDestructor<base::Uuid> uuid(
      base::Uuid::ParseLowercase(kContainerUuid));
  return *uuid;
}

bool IsBadCharacter(char16_t c) {
  return c < 0x20 || (c >= 0x7f && c <= 0x9f) || c == 0x2028 || c == 0x2029;
}

// The folder upstream picks for a new bookmark when no feature suggests one
// (BookmarkClientBase::GetSuggestedSaveLocation's own rule, then
// bookmarks::GetParentForNewNodes's).
const BookmarkNode* UpstreamChoice(BookmarkModel& model) {
  const std::vector<raw_ptr<const BookmarkNode>> recent =
      bookmarks::GetMostRecentlyModifiedUserFolders(&model);
  for (const BookmarkNode* node : recent) {
    std::string was_suggested;
    if (!node->GetMetaInfo(kWasSuggestedFolderKey, &was_suggested) ||
        was_suggested != "true") {
      return node;
    }
  }
  return recent.empty() ? nullptr : recent.front().get();
}

}  // namespace

const BookmarkNode* FindContainer(const BookmarkModel& model) {
  if (!model.loaded()) {
    return nullptr;
  }
  const BookmarkNode* node = model.GetNodeByUuid(ContainerUuid(), kLocal);
  if (!node || !node->is_folder() || node->is_permanent_node()) {
    return nullptr;
  }
  return node;
}

std::vector<const BookmarkNode*> ListSets(const BookmarkModel& model) {
  std::vector<const BookmarkNode*> sets;
  const BookmarkNode* container = FindContainer(model);
  if (!container) {
    return sets;
  }
  for (const auto& child : container->children()) {
    if (child->is_folder()) {
      sets.push_back(child.get());
    }
  }
  return sets;
}

const BookmarkNode* ResolveSet(const BookmarkModel& model,
                               std::string_view uuid) {
  if (uuid.empty()) {
    return nullptr;
  }
  const base::Uuid parsed = base::Uuid::ParseLowercase(uuid);
  if (!parsed.is_valid()) {
    return nullptr;
  }
  const BookmarkNode* container = FindContainer(model);
  if (!container) {
    return nullptr;
  }
  const BookmarkNode* node = model.GetNodeByUuid(parsed, kLocal);
  if (!node || !node->is_folder() || node->parent() != container) {
    return nullptr;
  }
  return node;
}

base::expected<std::u16string, NameError> CheckName(
    const BookmarkModel& model,
    std::u16string_view name,
    const BookmarkNode* renaming) {
  std::u16string trimmed;
  base::TrimWhitespace(name, base::TRIM_ALL, &trimmed);
  if (trimmed.empty()) {
    return base::unexpected(NameError::kEmpty);
  }
  if (trimmed.size() > kMaxNameLength) {
    return base::unexpected(NameError::kTooLong);
  }
  for (char16_t c : trimmed) {
    if (IsBadCharacter(c)) {
      return base::unexpected(NameError::kBadCharacter);
    }
  }
  if (trimmed == strings::kDefault) {
    return base::unexpected(NameError::kReserved);
  }
  for (const BookmarkNode* set : ListSets(model)) {
    if (set != renaming && set->GetTitle() == trimmed) {
      return base::unexpected(NameError::kTaken);
    }
  }
  return trimmed;
}

const BookmarkNode* CreateSet(BookmarkModel& model,
                              const std::u16string& name) {
  if (!model.loaded()) {
    return nullptr;
  }
  const BookmarkNode* container = FindContainer(model);
  if (!container) {
    // A node with the container's UUID that is not a usable folder (or one in
    // the account storage) is left alone: no second node with that UUID.
    if (model.GetNodeByUuid(ContainerUuid(), kLocal) ||
        model.GetNodeByUuid(
            ContainerUuid(),
            BookmarkModel::NodeTypeForUuidLookup::kAccountNodes)) {
      return nullptr;
    }
    const BookmarkNode* other = model.other_node();
    container = model.AddFolder(other, other->children().size(),
                                strings::kContainerTitle, nullptr, std::nullopt,
                                ContainerUuid());
  }
  return model.AddFolder(container, container->children().size(), name);
}

void RenameSet(BookmarkModel& model,
               const BookmarkNode* set,
               const std::u16string& name) {
  model.SetTitle(set, name, bookmarks::metrics::BookmarkEditSource::kUser);
}

void DeleteSet(BookmarkModel& model, const BookmarkNode* set, DeleteMode mode) {
  switch (mode) {
    case DeleteMode::kMoveToOther: {
      const BookmarkNode* other = model.other_node();
      model.Move(set, other, other->children().size());
      return;
    }
    case DeleteMode::kDeleteContents:
      model.Remove(set, bookmarks::metrics::BookmarkEditSource::kUser,
                   FROM_HERE);
      return;
  }
}

const BookmarkNode* SaveLocation(BookmarkModel& model,
                                 const BookmarkNode* set) {
  if (!model.loaded()) {
    return nullptr;
  }
  if (set) {
    for (const BookmarkNode* node :
         bookmarks::GetMostRecentlyModifiedUserFolders(&model)) {
      if (node == set || node->HasAncestor(set)) {
        return node;
      }
    }
    return set;
  }
  const BookmarkNode* container = FindContainer(model);
  if (!container) {
    return nullptr;
  }
  const BookmarkNode* upstream = UpstreamChoice(model);
  if (!upstream || !upstream->HasAncestor(container)) {
    return nullptr;
  }
  for (const BookmarkNode* node :
       bookmarks::GetMostRecentlyModifiedUserFolders(&model)) {
    if (!node->HasAncestor(container)) {
      return node;
    }
  }
  return nullptr;
}

}  // namespace pegboard::bookmark_sets
