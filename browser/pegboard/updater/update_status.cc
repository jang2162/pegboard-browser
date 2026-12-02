// Copyright 2026 The Pegboard Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "pegboard/updater/update_status.h"

#include "base/json/json_reader.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_util.h"
#include "base/values.h"

namespace pegboard {

namespace {

constexpr size_t kMaxUpstream = 20;
// A status is a few hundred bytes; anything far larger is not one.
constexpr size_t kMaxJson = 8192;

bool Digits(std::string_view s, int* out) {
  for (char c : s) {
    if (!base::IsAsciiDigit(c)) {
      return false;
    }
  }
  return !s.empty() && base::StringToInt(s, out);
}

// Four dot-separated numbers of 1 to 6 digits (the first at most 4).
bool IsChromiumVersion(std::string_view v) {
  int parts = 0;
  size_t start = 0;
  while (true) {
    size_t dot = v.find('.', start);
    std::string_view part = v.substr(start, dot == std::string_view::npos
                                                ? std::string_view::npos
                                                : dot - start);
    int ignored = 0;
    // No leading zeros ("0" itself is a number).
    if (part.size() > (parts == 0 ? 4u : 6u) || !Digits(part, &ignored) ||
        (part.size() > 1 && part[0] == '0')) {
      return false;
    }
    ++parts;
    if (dot == std::string_view::npos) {
      break;
    }
    start = dot + 1;
  }
  return parts == 4;
}

}  // namespace

UpdateStatus::UpdateStatus() = default;
UpdateStatus::UpdateStatus(const UpdateStatus&) = default;
UpdateStatus& UpdateStatus::operator=(const UpdateStatus&) = default;
UpdateStatus::~UpdateStatus() = default;

std::optional<base::Time> ParseUtcTime(std::string_view t) {
  // YYYY-MM-DDTHH:MM:SSZ
  if (t.size() != 20 || t[4] != '-' || t[7] != '-' || t[10] != 'T' ||
      t[13] != ':' || t[16] != ':' || t[19] != 'Z') {
    return std::nullopt;
  }
  base::Time::Exploded e = {};
  if (!Digits(t.substr(0, 4), &e.year) || !Digits(t.substr(5, 2), &e.month) ||
      !Digits(t.substr(8, 2), &e.day_of_month) ||
      !Digits(t.substr(11, 2), &e.hour) || !Digits(t.substr(14, 2), &e.minute) ||
      !Digits(t.substr(17, 2), &e.second)) {
    return std::nullopt;
  }
  base::Time out;
  if (!base::Time::FromUTCExploded(e, &out)) {
    return std::nullopt;
  }
  return out;
}

// static
std::optional<UpdateStatus> UpdateStatus::Parse(std::string_view json) {
  if (json.size() > kMaxJson) {
    return std::nullopt;
  }
  // Each key once (the reader would keep the last of a repeated key). Neither
  // name can be inside a value: values are versions and times.
  for (std::string_view key : {"\"signedAt\"", "\"upstream\""}) {
    const size_t at = json.find(key);
    if (at == std::string_view::npos ||
        json.find(key, at + key.size()) != std::string_view::npos) {
      return std::nullopt;
    }
  }
  std::optional<base::Value> value =
      base::JSONReader::Read(json, base::JSON_PARSE_RFC);
  if (!value || !value->is_dict() || value->GetDict().size() != 2) {
    return std::nullopt;
  }
  const base::DictValue& dict = value->GetDict();
  const std::string* signed_at = dict.FindString("signedAt");
  const base::ListValue* upstream = dict.FindList("upstream");
  if (!signed_at || !upstream || upstream->empty() ||
      upstream->size() > kMaxUpstream) {
    return std::nullopt;
  }
  UpdateStatus status;
  std::optional<base::Time> t = ParseUtcTime(*signed_at);
  if (!t) {
    return std::nullopt;
  }
  status.signed_at = *t;
  for (const base::Value& release : *upstream) {
    if (!release.is_list() || release.GetList().size() != 2 ||
        !release.GetList()[0].is_string() ||
        !release.GetList()[1].is_string()) {
      return std::nullopt;
    }
    const std::string& v = release.GetList()[0].GetString();
    std::optional<base::Time> at = ParseUtcTime(release.GetList()[1].GetString());
    base::Version version(v);
    // An upstream release cannot have come out after the status was signed.
    if (!IsChromiumVersion(v) || !version.IsValid() || !at ||
        *at > status.signed_at) {
      return std::nullopt;
    }
    status.upstream.emplace_back(std::move(version), *at);
  }
  return status;
}

Verdict Evaluate(const UpdateStatus& status,
                 const base::Version& own,
                 base::Time now,
                 base::TimeDelta late_after,
                 base::TimeDelta stale_after) {
  std::optional<base::Time> oldest_missing;
  for (const auto& [version, released] : status.upstream) {
    if (own.IsValid() && version.CompareTo(own) > 0 &&
        (!oldest_missing || released < *oldest_missing)) {
      oldest_missing = released;
    }
  }
  if (oldest_missing && now - *oldest_missing > late_after) {
    return {Verdict::kLate, (now - *oldest_missing).InDays()};
  }
  if (now - status.signed_at > stale_after) {
    return {Verdict::kStale, (now - status.signed_at).InDays()};
  }
  return {};
}

UpdateStatusStore::UpdateStatusStore() = default;
UpdateStatusStore::~UpdateStatusStore() = default;

bool UpdateStatusStore::Offer(const UpdateStatus& status,
                              base::Time now,
                              base::TimeDelta slack) {
  if (status.signed_at > now + slack) {
    return false;
  }
  if (current_ && status.signed_at <= current_->signed_at) {
    return false;
  }
  current_ = status;
  for (const auto& [version, released] : status.upstream) {
    auto [it, added] = known_.emplace(version, released);
    if (!added && released < it->second) {
      it->second = released;
    }
  }
  return true;
}

bool UpdateStatusStore::OfferJson(std::string_view json,
                                  base::Time now,
                                  base::TimeDelta slack) {
  std::optional<UpdateStatus> status = UpdateStatus::Parse(json);
  if (!status || !Offer(*status, now, slack)) {
    return false;
  }
  current_json_ = std::string(json);
  return true;
}

std::optional<UpdateStatus> UpdateStatusStore::ForJudging() const {
  if (!current_) {
    return std::nullopt;
  }
  UpdateStatus judged;
  judged.signed_at = current_->signed_at;
  for (const auto& [version, released] : known_) {
    judged.upstream.emplace_back(version, released);
  }
  return judged;
}

}  // namespace pegboard
