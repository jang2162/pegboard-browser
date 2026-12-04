// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_BOOKMARKS_SETS_MODEL_H_
#define PEGBOARD_BOOKMARKS_SETS_MODEL_H_

#include <string>
#include <string_view>
#include <vector>

#include "base/types/expected.h"

namespace bookmarks {
class BookmarkModel;
class BookmarkNode;
}  // namespace bookmarks

// The rules of bookmark sets (phase 3-2 design 5.1), on the BookmarkModel
// alone: no profile, no UI. A set is a folder directly inside the container
// folder, which "Other bookmarks" gets the first time a set is made and which
// is known by its fixed UUID (not by its name or place). The default is the
// bookmark bar folder itself.
namespace pegboard::bookmark_sets {

inline constexpr char kContainerUuid[] = "31a36e41-9c43-4ed9-8cc0-03df17ddcb53";
inline constexpr size_t kMaxNameLength = 40;

// Why a set name is refused (K10).
enum class NameError {
  kEmpty,
  kTooLong,
  kBadCharacter,
  kReserved,
  kTaken,
  // Not a name problem: the container cannot be made (its UUID is taken by
  // a node that is not a usable folder).
  kUnavailable,
};

// The container folder (the local node with kContainerUuid, a folder that is
// not permanent), or nullptr.
const bookmarks::BookmarkNode* FindContainer(
    const bookmarks::BookmarkModel& model);

// The sets: the folders directly inside the container, in its order. Empty
// without a container.
std::vector<const bookmarks::BookmarkNode*> ListSets(
    const bookmarks::BookmarkModel& model);

// The set `uuid` names (lowercase, 36 characters), or nullptr when it names
// none: malformed, missing, not a folder, not directly inside the container,
// or the model is not loaded yet.
const bookmarks::BookmarkNode* ResolveSet(const bookmarks::BookmarkModel& model,
                                          std::string_view uuid);

// The name rule: whitespace trimmed at both ends, 1 to 40 characters, no line
// break or control character, not the default's name, not another set's name
// (`renaming`, when given, is the set being renamed). The trimmed name, or why
// not.
base::expected<std::u16string, NameError> CheckName(
    const bookmarks::BookmarkModel& model,
    std::u16string_view name,
    const bookmarks::BookmarkNode* renaming);

// Makes a set named `name` (already checked) at the end of the container,
// making the container first when there is none. nullptr when a node with the
// container's UUID exists but is not a usable folder (left as it is).
const bookmarks::BookmarkNode* CreateSet(bookmarks::BookmarkModel& model,
                                         const std::u16string& name);

void RenameSet(bookmarks::BookmarkModel& model,
               const bookmarks::BookmarkNode* set,
               const std::u16string& name);

enum class DeleteMode {
  // The set folder, whole, goes to the end of "Other bookmarks" (a plain
  // folder from then on; no bookmark is removed).
  kMoveToOther,
  // The set folder and everything in it are removed.
  kDeleteContents,
};

void DeleteSet(bookmarks::BookmarkModel& model,
               const bookmarks::BookmarkNode* set,
               DeleteMode mode);

// Where a new bookmark goes (K12) while `set` is shown (nullptr: the
// default), as a save location suggestion, or nullptr for no suggestion.
// - A set: the most recently modified folder in the set (the set itself
//   included), else the set.
// - The default: nullptr (upstream's own rule) when there is no container or
//   when upstream's rule picks a folder outside the container; else the most
//   recently modified folder outside the container. So before the first set
//   nothing changes, not even the suggestion mark upstream puts on a
//   suggested folder.
const bookmarks::BookmarkNode* SaveLocation(bookmarks::BookmarkModel& model,
                                            const bookmarks::BookmarkNode* set);

}  // namespace pegboard::bookmark_sets

#endif  // PEGBOARD_BOOKMARKS_SETS_MODEL_H_
