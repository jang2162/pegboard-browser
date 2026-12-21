// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef PEGBOARD_WEBUI_UI_BROKER_H_
#define PEGBOARD_WEBUI_UI_BROKER_H_

#include <map>
#include <memory>
#include <optional>
#include <string>
#include <variant>
#include <vector>

#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/observer_list.h"
#include "base/observer_list_types.h"
#include "base/timer/timer.h"
#include "base/types/expected.h"
#include "base/values.h"

namespace pegboard::webui {

// Why a request of the page failed: a code the page turns into words and a
// short English message.
struct UiError {
  std::string code;
  std::string message;
};

using JsonCallback =
    base::OnceCallback<void(base::expected<base::Value, UiError>)>;
using FrameCallback =
    base::OnceCallback<void(base::expected<std::string, UiError>)>;

// The owner of the Pegboard CDP domain (the daemon's control session), as the
// broker sees it: something that sends Pegboard.uiRequest.
class UiOwner {
public:
  virtual void SendUiRequest(int request_id, const std::string &method,
                             const std::string &params) = 0;

protected:
  virtual ~UiOwner() = default;
};

// Carries chrome://pegboard's requests to the domain's owner and its answers
// back (3-3 design 5.3). One per browser process, UI thread only. It checks
// the method list, the sizes and the number waiting itself; the owner answers
// each request once (OnRespond), an answer for a request that is not waiting
// (answered, timed out, from before this owner) is dropped. When the owner
// goes every waiting request fails (daemon_unavailable).
class UiBroker {
public:
  class Observer : public base::CheckedObserver {
  public:
    // Topics the daemon says changed (known ones only).
    virtual void OnUiTopics(const std::vector<std::string> &topics) {}
    // An owner came (true) or went (false).
    virtual void OnUiConnection(bool connected) {}
  };

  // Largest params of a request (a JSON object as text).
  static constexpr size_t kMaxParamsBytes = 64 * 1024;
  // Largest result (JSON text) and frame accepted.
  static constexpr size_t kMaxResultBytes = 32 * 1024 * 1024;
  static constexpr size_t kMaxFrameBytes = 8 * 1024 * 1024;
  // Requests waiting at once, per page and in all.
  static constexpr size_t kMaxPerPage = 16;
  static constexpr size_t kMaxWaiting = 64;

  static UiBroker &Get();

  UiBroker();
  UiBroker(const UiBroker &) = delete;
  UiBroker &operator=(const UiBroker &) = delete;
  ~UiBroker();

  // A number for a page's requests (its limit and its cancel).
  int NewPage();
  // The page went: its waiting requests fail at once (page_gone) and their
  // answers are dropped.
  void ForgetPage(int page);

  // Asks the owner `method` (one of kUiMethods) with `params` (a JSON
  // object). Answers `done` once: the result, or an error.
  void Request(int page, const std::string &method, const std::string &params,
               JsonCallback done);
  // Asks the owner for frame `name` of recording `recording_id` (forms
  // checked by the caller) for `page` (the page that shows it: its limit), of
  // the remote browser `browser` (a relay's member id), or of this machine
  // when `browser` is empty.
  void RequestFrame(int page, const std::string &browser,
                    const std::string &recording_id, const std::string &name,
                    FrameCallback done);

  // Asks the owner for the next frame of live remote screen `stream` (form
  // checked by the caller), the page's image `number`, for `page` (phase 5
  // task 10b: remote.screen.frame; the daemon waits up to 2 s for it).
  void RequestLive(int page, const std::string &stream, int number,
                   FrameCallback done);

  // From the domain (the owner's own calls; the handler checked it is the
  // owner).
  void SetOwner(UiOwner *owner);
  void ClearOwner(UiOwner *owner);
  void OnRespond(UiOwner *owner, int request_id,
                 std::optional<std::string> result,
                 std::optional<std::string> data,
                 std::optional<std::string> error,
                 std::optional<std::string> message);
  void OnNotify(UiOwner *owner, const std::vector<std::string> &topics);

  bool connected() const { return owner_ != nullptr; }
  // How many requests wait (test hook `state`).
  size_t waiting() const { return pending_.size(); }

  void AddObserver(Observer *observer);
  void RemoveObserver(Observer *observer);

private:
  struct Pending {
    Pending();
    ~Pending();
    int page = 0;
    std::variant<JsonCallback, FrameCallback> done;
    base::OneShotTimer timer;
  };

  void Send(int page, const std::string &method, const std::string &params,
            std::variant<JsonCallback, FrameCallback> done);
  void Fail(int request_id, UiError error);
  static void Answer(
      std::variant<JsonCallback, FrameCallback> done,
      base::expected<std::variant<base::Value, std::string>, UiError> answer);

  raw_ptr<UiOwner> owner_ = nullptr;
  // Request id -> what waits for it. Ids go on across owners.
  std::map<int, std::unique_ptr<Pending>> pending_;
  int next_request_ = 1;
  int next_page_ = 1;
  base::ObserverList<Observer> observers_;
};

} // namespace pegboard::webui

#endif // PEGBOARD_WEBUI_UI_BROKER_H_
