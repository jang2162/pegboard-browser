// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/webui/ui_broker.h"

#include <algorithm>
#include <utility>

#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/no_destructor.h"
#include "base/time/time.h"
#include "pegboard/webui/pegboard_ui_methods.h"

namespace pegboard::webui {

namespace {

// How long a request waits for its answer (the replay model of a long
// recording takes longer to build, also a remote one).
constexpr base::TimeDelta kTimeout = base::Seconds(15);
constexpr base::TimeDelta kLongTimeout = base::Seconds(30);
// A change of the account's log or of the synced settings: the daemon asks the
// person in the browser's own dialog (up to 60 s) within the request, then
// signs and writes it over the network (docs/plans/phase5-notes/
// ui-protocol-5a.md section 2). A shorter limit would report a timeout to the
// page while the change can still be approved.
constexpr base::TimeDelta kPersonTimeout = base::Seconds(90);

base::TimeDelta TimeoutOf(const std::string &method) {
  if (method == "account.grant" || method == "account.ungrant" ||
      method == "account.rename" || method == "account.remove" ||
      method == "settings.sync.set") {
    return kPersonTimeout;
  }
  if (method == "recordings.get" || method == "remote.recordings.get") {
    return kLongTimeout;
  }
  return kTimeout;
}

UiError Error(std::string code, std::string message) {
  return UiError{std::move(code), std::move(message)};
}

} // namespace

UiBroker::Pending::Pending() = default;
UiBroker::Pending::~Pending() = default;

// static
UiBroker &UiBroker::Get() {
  static base::NoDestructor<UiBroker> broker;
  return *broker;
}

UiBroker::UiBroker() = default;
UiBroker::~UiBroker() = default;

int UiBroker::NewPage() { return next_page_++; }

void UiBroker::ForgetPage(int page) {
  std::vector<int> ids;
  for (const auto &[id, pending] : pending_) {
    if (pending->page == page) {
      ids.push_back(id);
    }
  }
  for (int id : ids) {
    Fail(id, Error("page_gone", "the page went"));
  }
}

void UiBroker::Request(int page, const std::string &method,
                       const std::string &params, JsonCallback done) {
  if (!FindUiMethod(method)) {
    std::move(done).Run(base::unexpected(
        Error("bad_params", "not a method of the Pegboard page")));
    return;
  }
  Send(page, method, params, std::move(done));
}

void UiBroker::RequestFrame(int page, const std::string &browser,
                            const std::string &recording_id,
                            const std::string &name, FrameCallback done) {
  base::DictValue params;
  params.Set("recordingId", recording_id);
  params.Set("name", name);
  // Only a remote browser's frame names one (the daemon's 3-3 form stays).
  if (!browser.empty()) {
    params.Set("browser", browser);
  }
  std::optional<std::string> json = base::WriteJson(params);
  Send(page, "recordings.frame", json.value_or("{}"), std::move(done));
}

void UiBroker::RequestLive(int page, const std::string &stream, int number,
                           FrameCallback done) {
  base::DictValue params;
  params.Set("stream", stream);
  params.Set("n", number);
  std::optional<std::string> json = base::WriteJson(params);
  Send(page, std::string(kScreenFrame), json.value_or("{}"), std::move(done));
}

void UiBroker::Send(int page, const std::string &method,
                    const std::string &params,
                    std::variant<JsonCallback, FrameCallback> done) {
  if (params.size() > kMaxParamsBytes) {
    Answer(std::move(done),
           base::unexpected(Error("too_large", "the request is too large")));
    return;
  }
  if (!owner_) {
    Answer(std::move(done),
           base::unexpected(Error("daemon_unavailable",
                                  "the Pegboard daemon is not connected")));
    return;
  }
  const size_t of_page = std::ranges::count_if(
      pending_, [page](const auto &p) { return p.second->page == page; });
  if (pending_.size() >= kMaxWaiting || of_page >= kMaxPerPage) {
    Answer(std::move(done),
           base::unexpected(Error("busy", "too many requests at once")));
    return;
  }
  const int id = next_request_++;
  auto pending = std::make_unique<Pending>();
  pending->page = page;
  pending->done = std::move(done);
  pending->timer.Start(
      FROM_HERE, TimeoutOf(method),
      base::BindOnce(&UiBroker::Fail, base::Unretained(this), id,
                     Error("timeout", "the daemon did not answer in time")));
  pending_.emplace(id, std::move(pending));
  // The owner may answer at once (a test does): after the request waits.
  owner_->SendUiRequest(id, method, params);
}

void UiBroker::Fail(int request_id, UiError error) {
  auto it = pending_.find(request_id);
  if (it == pending_.end()) {
    return;
  }
  std::unique_ptr<Pending> pending = std::move(it->second);
  pending_.erase(it);
  Answer(std::move(pending->done), base::unexpected(std::move(error)));
}

// static
void UiBroker::Answer(
    std::variant<JsonCallback, FrameCallback> done,
    base::expected<std::variant<base::Value, std::string>, UiError> answer) {
  if (auto *json = std::get_if<JsonCallback>(&done)) {
    if (!answer.has_value()) {
      std::move(*json).Run(base::unexpected(std::move(answer.error())));
    } else if (auto *value = std::get_if<base::Value>(&*answer)) {
      std::move(*json).Run(std::move(*value));
    } else {
      std::move(*json).Run(
          base::unexpected(Error("internal", "a frame where JSON was asked")));
    }
    return;
  }
  auto &frame = std::get<FrameCallback>(done);
  if (!answer.has_value()) {
    std::move(frame).Run(base::unexpected(std::move(answer.error())));
  } else if (auto *bytes = std::get_if<std::string>(&*answer)) {
    std::move(frame).Run(std::move(*bytes));
  } else {
    std::move(frame).Run(
        base::unexpected(Error("internal", "JSON where a frame was asked")));
  }
}

void UiBroker::SetOwner(UiOwner *owner) {
  if (owner_ == owner) {
    return;
  }
  owner_ = owner;
  for (Observer &o : observers_) {
    o.OnUiConnection(true);
  }
}

void UiBroker::ClearOwner(UiOwner *owner) {
  if (owner_ != owner || !owner) {
    return;
  }
  owner_ = nullptr;
  // Nobody will answer what waits.
  std::vector<int> ids;
  for (const auto &[id, pending] : pending_) {
    ids.push_back(id);
  }
  for (int id : ids) {
    Fail(id, Error("daemon_unavailable", "the Pegboard daemon went away"));
  }
  for (Observer &o : observers_) {
    o.OnUiConnection(false);
  }
}

void UiBroker::OnRespond(UiOwner *owner, int request_id,
                         std::optional<std::string> result,
                         std::optional<std::string> data,
                         std::optional<std::string> error,
                         std::optional<std::string> message) {
  if (owner != owner_ || !owner) {
    return;
  }
  auto it = pending_.find(request_id);
  if (it == pending_.end()) {
    // Late (timed out), answered already, or never asked: dropped.
    return;
  }
  std::unique_ptr<Pending> pending = std::move(it->second);
  pending_.erase(it);
  using Answered =
      base::expected<std::variant<base::Value, std::string>, UiError>;
  Answered answer;
  if (error) {
    answer = base::unexpected(Error(*error, message.value_or("")));
  } else if (data) {
    if (data->size() > kMaxFrameBytes) {
      answer = base::unexpected(Error("too_large", "the frame is too large"));
    } else {
      answer = std::variant<base::Value, std::string>(std::move(*data));
    }
  } else if (result) {
    if (result->size() > kMaxResultBytes) {
      answer = base::unexpected(Error("too_large", "the answer is too large"));
    } else {
      std::optional<base::Value> value =
          base::JSONReader::Read(*result, base::JSON_PARSE_RFC);
      if (value) {
        answer = std::variant<base::Value, std::string>(std::move(*value));
      } else {
        answer = base::unexpected(Error("internal", "the answer is not JSON"));
      }
    }
  } else {
    answer = base::unexpected(Error("internal", "an empty answer"));
  }
  Answer(std::move(pending->done), std::move(answer));
}

void UiBroker::OnNotify(UiOwner *owner,
                        const std::vector<std::string> &topics) {
  if (owner != owner_ || !owner) {
    return;
  }
  std::vector<std::string> known;
  for (const std::string &t : topics) {
    if (std::ranges::find(kUiTopics, t) != kUiTopics.end() &&
        std::ranges::find(known, t) == known.end()) {
      known.push_back(t);
    }
  }
  if (known.empty()) {
    return;
  }
  for (Observer &o : observers_) {
    o.OnUiTopics(known);
  }
}

void UiBroker::AddObserver(Observer *observer) {
  observers_.AddObserver(observer);
}

void UiBroker::RemoveObserver(Observer *observer) {
  observers_.RemoveObserver(observer);
}

} // namespace pegboard::webui
