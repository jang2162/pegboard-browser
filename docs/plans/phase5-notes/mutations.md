# 5단계 변형 확인

보안 판정 줄마다 그 줄을 꺼 보고 어느 시험이 잡는지 적는다. "잡음"은 그 시험이 실패했다는 뜻이다.

## 작업 2 (기록 수준, `op`, 판 관문, 채널)

| 변형 | 잡은 시험 |
|---|---|
| `log.rs` 서명자 종류 검사(`signer.kind != Kind::Device`)를 끔 | `relay_cannot_sign_settings_or_key_entries` 잡음 |
| `key.epoch` 살아 있는 구성원 집합 비교를 끔 | `key_epoch_must_wrap_every_live_member_and_no_removed_one` 잡음 |
| `Channel::Credential.required`에서 `ScreenView` 뺌 | `channel_requires_its_levels` 잡음 |
| `RELAY_ADD_LEVELS`에 `CredentialProvide` 더함 | `input_and_credential_levels_need_an_explicit_grant` 잡음 |
| `settings.set`의 `epoch_stale` 검사를 끔 | `settings_need_a_new_epoch_after_a_removal` 잡음 |
| `can_sign_phase5`의 판 비교를 끔 | `device_refuses_to_sign_while_a_member_is_on_phase4` 잡음 |
| 신용 없는 채널의 `open`이 신용 레코드를 `Ok(None)`으로 넘김 | `credit_header_is_refused_outside_the_screen_channel` 잡음 |

처음에는 신용 거부가 두 겹(`open_inner`의 갈래와 `open`의 대응)이라 한쪽을 꺼도 살아남았다. 안쪽 갈래를 지우고 `open` 한 곳에만 두었다.

## 작업 3 (계정 키, 봉인한 설정)

| 변형 | 잡은 시험 |
|---|---|
| 설정 연관 데이터에서 판(`version`) 뺌 | `sealed_settings_are_bound_to_account_epoch_and_version` 잡음 |
| 설정 연관 데이터에서 세대 뺌 | `sealed_settings_are_bound_to_account_epoch_and_version` 잡음 |
| HPKE `info`에서 구성원 뺌 | `wrap_is_bound_to_account_epoch_and_member` 잡음 |
| HPKE `info`에서 세대 뺌 | `removed_member_cannot_open_the_next_epoch` 잡음 |
| `unwrap`의 "내 몫인가" 검사 뺌 | `wrap_unwrap_roundtrip_for_the_named_member_only` 잡음 |

의존성: `hpke =0.15.2`(MSRV 1.87, 기능 `alloc`·`x25519`·`chacha`·`getrandom`), `chacha20poly1305 0.11`. 설계 8절의 묶음(X25519·HKDF-SHA256·ChaCha20-Poly1305, base)과 같다. `hpke`는 유료 감사가 없다(README). RFC 9180 A.2.1 벡터로 묶음을 확인한다. 구성원의 X25519 키는 Noise 정적 키와 같은 키다(설계 S6가 그렇게 정함). 두 쓰임이 섞이지 않는 근거는 키 유도가 다르다는 것이다: Noise `IK`는 BLAKE2s 기반 HKDF와 Noise 프로토콜 이름을, HPKE는 HKDF-SHA256과 `HPKE-v1`·`suite_id` 라벨, `eae_prk`, `kem_context`(enc ‖ 받는 쪽 공개 키)를 쓴다. (처음 적은 "`info`와 프롤로그가 다르다"는 근거가 아니었다. 작업 3 검토로 고침.) 시드에서 HPKE 전용 X25519 키를 따로 유도하는 것은 열린 항목(설계 12절)이다.

## 작업 2 검토 고침

| 변형 | 잡은 시험 |
|---|---|
| 릴레이의 안쪽 `open.channel == core` 검사를 끔 | `relay_judges_the_channel_inside_the_handshake` 잡음 |
| accept에 기기의 모든 수준을 실음 | `session_create_and_exec_through_the_relay` 잡음 |
| `accept_levels`가 `core`에 5단계 수준도 실음 | `accept_on_core_names_only_phase4_levels` 잡음 |
| `relay.add`의 암묵 수준에 `screen.view` 더함 | `a_phase4_relay_add_read_again_gives_no_new_levels` 잡음 |
| `key.wrap` 서명자의 키 보유 검사를 끔 | `only_a_holder_of_the_epoch_key_signs_settings_or_wraps_it` 잡음 |
| `settings.set` 서명자의 키 보유 검사를 끔 | 같은 시험 잡음 |
| 구성원 상한을 1000으로 | `members_are_capped_so_a_key_epoch_fits_in_an_entry` 잡음 |
| `append`의 판 관문을 끔 | `phase5_grant_waits_for_a_member_on_phase4` 잡음 |
| 판 관문이 `ungrant`도 막음 | 같은 시험 잡음 |

## 작업 3 검토 고침

| 변형 | 잡은 시험 |
|---|---|
| HPKE `info`에서 계정 뺌 | `wrap_is_bound_to_account_epoch_and_member` 잡음 |
| 설정 연관 데이터에서 계정 뺌 | `sealed_settings_are_bound_to_account_epoch_and_version` 잡음 |
| `open_settings`의 SHA-256 대조를 끔 | `blob_must_be_the_one_the_log_names` 잡음 |
| `open_settings`의 크기 대조를 끔 | 같은 시험 잡음 |
| `open_settings`의 세대 대조를 끔 | `sealed_settings_are_bound_to_account_epoch_and_version` 잡음 |
| 설정 AEAD 키로 하위 키 대신 계정 키 자체를 씀 | `the_settings_key_is_derived_not_the_account_key` 잡음 |
| 길이 접두를 뺌 | **살아남음(같은 동작)**: 넣는 칸이 모두 고정 길이다(용도 문자열, 계정 ID, 4바이트 세대, 8바이트 판, 구성원 ID). 접두는 칸이 가변이 될 때를 위한 방어로 둔다 |
| `wrap`의 `keys_usable` 검사를 끔 | **살아남음(같은 동작)**: 낮은 차수 키는 `hpke`가 스스로 거부하고 그것도 `BadKey`가 된다. 두 겹으로 둔다 |

## 6329eae 재검증 고침

| 변형 | 잡은 시험 |
|---|---|
| 판 보고가 실패해도 성공으로 표시 | `the_rules_report_is_retried_until_it_succeeds` 잡음 |
| 일주일 지난 features 행도 그대로 줌 | `features_are_reported_by_each_member_about_itself` 잡음 |

## 작업 4: 설정 동기화 (fb3105a, f60db8d)

| 변형 | 잡은 시험 |
|---|---|
| `tighten`의 `deny`를 교집합으로 | `tighten_is_never_wider_than_local/_synced`, `per_field_directions_match_the_design_table` 잡음 |
| `maxAgeDays`를 max로 | `per_field_directions_match_the_design_table` 잡음 |
| `check_session`이 `deny` 분류의 `--allow`를 거절 대신 조용히 뺌 | 처음엔 **살아남음** → 시험 보강 뒤 `request_wider_than_effective_is_refused_with_sync_cap` 잡음 |
| 열린 세션에서 `forbidRecordExtras` 빼기 제거 | 처음엔 **살아남음** → `open_sessions_lose_record_extras_the_rules_forbid` 추가로 잡음 |
| 가드의 `policy_of`가 조임을 무시 | `tightening_applies_to_open_sessions_and_loosening_waits`(e2e, 순정 Chrome) 잡음 |
| 서버 PUT의 크기·해시 대조 제거 | `blob_put_requires_the_logged_hash` 잡음 |
| `remove` 뒤 세대 교체 호출 제거 | `remove_rotates_the_epoch_and_reseals` 잡음 |
| 승인 뒤 `key.wrap` 호출 제거 | `settings_from_one_device_apply_on_the_other_and_the_relay` 잡음 |
| `publish`의 `based_on` 대조 제거 | `concurrent_edits_get_409_and_rebase` 잡음 |
| 릴레이 `effective`가 동기화 caps 무시 | `settings_from_one_device_apply_on_the_other_and_the_relay` 잡음 |
| 처음 읽기 실패 때 unreadable을 쓰지 않음 | 처음엔 **살아남음** → `server_cannot_read_change_or_roll_back_settings`에 단계 추가로 잡음 |

## 작업 5 일부: 계정 역할 (4b87515)

| 변형 | 잡은 시험 |
|---|---|
| `state::save`의 옛 머리 가드 제거 | `agent_and_cli_share_remote_json_without_losing_the_head` 잡음 |
| 에이전트 한 바퀴에서 `settings::apply` 제거 | `agent_keeps_this_devices_settings_read` 잡음 |
| 소켓 디스패치에 `account.grant` 추가 | `socket_offers_no_viewer_methods` 잡음 |

## 작업 4 보안 검토 고침 (C1, I1~I6, 사소한 것)

| 변형 | 잡은 시험 |
|---|---|
| `merge`가 읽을 수 없는 쪽이 있으면 아는 설정을 버림(`last: None`) | `unreadable_settings_keep_what_was_known`, `the_device_and_relay_files_both_only_tighten` 잡음 |
| `synced_rules`가 읽을 수 없을 때 `last`를 무시 | 같은 두 시험과 `a_broken_config_keeps_the_last_policy_and_new_settings_still_tighten` 잡음 |
| `tighten_recording`이 읽을 수 없을 때 `last`를 무시 | `unreadable_settings_keep_what_was_known`, `tightened_recording_is_never_wider` 잡음 |
| `apply`의 키 없음 경로가 `last`를 버림 | `a_member_without_the_key_writes_unreadable` 잡음 |
| `kept`가 `SyncedFile::None`을 "읽은 적 있음"으로 침 | `server_cannot_read_change_or_roll_back_settings` 잡음 |
| 덩어리 GET 오류를 `?`로 돌려줌(파일을 안 씀) | 같은 시험 잡음 |
| 깨진 `config.toml`이 마지막 `[policy]`를 버림 | `a_broken_config_keeps_the_last_policy_and_new_settings_still_tighten` 잡음 |
| 동기화 파일이 깨지면 알던 설정을 버림(`RulesReader`) | 같은 시험 잡음 |
| 파일 스탬프를 길이만으로 | 같은 시험 잡음 |
| 열린 세션이 곧바로 풀림(`SharedRules::set`이 조임 없이 새 값) | `open_sessions_tighten_at_once_and_loosen_only_after` 잡음 |
| 계정 역할이 놓친 세대 교체를 하지 않음 | `agent_changes_the_key_after_a_removal_that_did_not` 잡음 |
| 동기화 `neverSkipConfirm`의 분류 검사를 끔 | `synced_never_skip_confirm_takes_only_asking_classes` 잡음 |
| `parse`의 판 대조를 끔 | `disk_sizes_paths_and_allow_domains_are_never_synced` 잡음 |
| `tighten`의 `neverSkipConfirm`·`forbidRecordExtras`를 교집합으로 | `per_field_directions_match_the_design_table`, `tighten_is_never_wider_than_local/_synced` 잡음 |
| `tighten`의 `forceNoLocalhost`·`forbidPrivateNetwork`·`forbidClipboard`·`requireAllowDomain`·`unreadable`을 AND로(하나씩) | 각각 `tighten_is_never_wider_than_local/_synced` 잡음(`unreadable` 말고는 `per_field_directions_…`도) |
| 녹화 화면 끄기 도메인을 로컬 것만 | `per_field_directions_match_the_design_table`, `tightened_recording_is_never_wider` 잡음 |
| 릴레이 `effective`가 읽을 수 없을 때 세션 수를 그대로 | 처음엔 **살아남음** → `unreadable_settings_allow_no_session_and_keep_what_was_known` 추가로 잡음 |
| `check_session`이 `unreadable`을 무시 | `request_wider_than_effective_is_refused_with_sync_cap` 잡음 |
| 서버 PUT의 크기·해시 대조만 끔 | **살아남음(같은 동작)**: 저장 잠금 안의 재대조가 같은 조건으로 거절한다 |
| 서버 PUT의 잠금 안 재대조만 끔 | **살아남음(같은 동작)**: 앞의 대조가 거절한다. 경합(I5)은 결정적으로 재현하는 시험이 없다. 둘을 함께 끄면 `blob_put_requires_the_logged_hash` 잡음 |

시험 없이 남은 것(시험 기기 e2e가 필요): `forbidClipboard`가 켜지면 클립보드를 허용한 열린 세션을 닫고 새 타깃에 쉴드를 넣는 것(I3, `end_sessions_the_rules_forbid`와 `clipboard_of`), `requireAllowDomain`이 켜지면 `--allow-domain` 없는 열린 세션을 닫는 것.

## 작업 7

| 변형 | 잡은 시험 |
|---|---|
| `valid_frame_name`을 `!name.contains("..")`만으로 | `recording_frame_refuses_bad_names_links_and_outside_paths`(와 단위 시험 `frame_names_are_a_target_and_a_numbered_jpeg`, `routes`) 잡음 |
| `read_named_frame`의 이름 검사만 제거 | **살아남음(같은 동작)**: `read_frame`과 `frame_recorded`가 같은 `valid_frame_name`으로 다시 거절한다. 세 곳을 함께 `contains("..")`로 바꾸면 `recording_frame_refuses_…` 잡음 |
| `recording.frame`의 8 MiB 상한 제거 | `recording_frame_refuses_bad_names_links_and_outside_paths` 잡음 |
| `recording.model`의 16 MiB 상한 제거 | `recording_model_matches_the_ui_channel_model` 잡음 |
| `recording.frame`이 `frame_recorded`(화면 색인 대조)를 건너뜀 | `screen_off_frames_are_never_served_by_recording_frame` 잡음 |
| `frame_recorded`가 지금 설정의 화면 끄기 도메인(`screen_off`)을 무시 | 같은 시험 잡음 |
| `frame_recorded`가 그 탭의 `off` 표시 호스트를 무시 | 같은 시험 잡음 |
| `frame_recorded`가 표시 줄(`off`·`capped`)의 파일도 받음 | 같은 시험 잡음 |
| `frame_recorded`가 색인에 없는 파일도 받음 | 같은 시험 잡음 |
| `is_device_id`가 `d_` 뒤를 보지 않음 | `confirm_respond_accepts_remote_by_and_logs_it`(와 `confirmation_types_are_camel_case`) 잡음 |
| `confirm.respond`가 `remote:` 말고 다른 `by`(`browser`, `ui`, `session`, `api`)도 받음 | `confirm_respond_accepts_remote_by_and_logs_it` 잡음 |

## 작업 4 재검증 고침 (I-1~I-5, m-1~m-6, 8e5f2c8)

| 변형 | 잡은 시험 |
|---|---|
| 파일별 기억(`keep_known`)이 깨진 파일의 알던 설정을 버림 | `one_file_breaking_keeps_what_it_said_beside_the_other`, `a_broken_config_keeps_the_last_policy_and_new_settings_still_tighten` 잡음 |
| 릴레이 파일의 "읽을 수 없음"이 이 머신의 새 세션도 막음 | `the_device_and_relay_files_both_only_tighten`, `one_file_breaking_…` 잡음 |
| `apply`가 깨진 파일을 "읽을 수 없음(last 없음)"으로 덮어씀 | `kept_settings_say_they_are_behind_and_never_go_back` 잡음 |
| `apply`가 더 옛 판으로 되돌림 | 같은 시험 잡음 |
| 숨겨진 새 판을 파일에 적지 않음(`behind`) | 같은 시험 잡음 |
| 계정 역할이 옛 세대로 봉인된 설정을 다시 봉인하지 않음 | `agent_seals_settings_again_after_a_key_change_that_did_not` 잡음 |
| 동기화 녹화 설정이 열린 세션 동안에도 곧바로 풀림 | `synced_recording_loosens_only_when_no_session_is_open` 잡음 |
| `tighten_open`이 `requireAllowDomain`을 무시 | `open_sessions_without_a_domain_reach_no_site_once_one_is_required` 잡음 |

시험 없이 남은 것: 금지된 열린 세션 닫기의 주기 재시도(I-2)와 만들어지는 중인 세션의 닫기(I-3)는 데몬과 브라우저가 필요하다(시험 기기 e2e). 서버 상태 캐시를 저장 잠금 안에서 채우는 것(I-4)은 경합을 결정적으로 재현하는 시험이 없다.

## 작업 6

릴레이 새 채널과 계정 역할의 스트림(작업 5 나머지). 시험은 `crates/pegboard-remote/tests/{relay_channels.rs,agent.rs}`, 종단 간 세션은 `pegboard-tunnel` 단위 시험.

| 변형 | 잡은 시험 |
|---|---|
| 열 때의 채널 수준 검사 제거(`run.rs` `!ch.allowed(&levels)`) | `each_channel_refuses_a_device_without_its_level` 잡음 |
| 녹화 목록의 출처 거르기 제거 | `recordings_are_filtered_to_the_devices_sessions_unless_manage` 잡음 |
| 녹화 하나(`recording.model`·`frame`)의 출처 검사 제거 | 같은 시험 잡음 |
| 녹화 목록의 합계를 보이는 것으로 다시 세지 않음 | 같은 시험 잡음 |
| 확인 알림의 출처 거르기 제거 | `confirmations_go_only_to_the_origin_device` 잡음 |
| `confirm.list`의 출처 거르기 제거 | 같은 시험 잡음 |
| `confirm.respond`가 이 스트림에 보낸 확인만 받는 검사 제거 | 같은 시험 잡음 |
| `confirm.gone`을 보낸 확인에만 보내는 검사 제거 | 같은 시험 잡음(시험에 "d1의 답 뒤 d2는 아무것도 못 들음"을 더함) |
| 데몬에 보내는 `by: remote:<기기>`를 뺌 | `remote_confirm_answer_is_recorded_as_remote_by` 잡음 |
| `ungrant` 때 그 채널의 열린 스트림 닫기 제거(`close_revoked`를 4단계의 `use` 검사로) | `ungrant_closes_open_streams_of_that_channel_within_10s` 잡음 |
| 안쪽 채널 대신 바깥 이름(서버 프레임은 언제나 `core`: `let ch = Channel::Core`) | `relay_judges_the_channel_inside_the_handshake`(relay.rs, `use`만 가진 기기로 바꿈) 잡음 |
| 세션의 신용 채널 묶음 제거(`open_with_credit`) | `credit_records_only_on_screen_and_capped`, 단위 `credit_is_bound_to_the_sessions_channel` 잡음 |
| `seal_credit`의 채널 검사 제거 | 단위 `credit_is_bound_to_the_sessions_channel` 잡음 |
| 신용 상한 제거(`saturating_add().min(64)` → `+=`) | `credit_records_only_on_screen_and_capped` 잡음(넘침 패닉으로 스트림이 답하지 않음) |
| 채널 허용목록 제거(`channels::handle`) | `channel_methods_outside_their_list_answer_unknown_method` 잡음(`recording.delete` 등이 데몬에 닿음) |
| `confirm` 채널의 허용목록 검사 제거 | **살아남음(같은 동작)**: 확인 채널의 `match`가 목록 밖 이름을 `unknown_method`로 답한다 |
| `admin`의 `manage` 검사(`admin::decide`) 제거 | **살아남음(같은 동작)**: 채널을 열 때와 요청마다 `Channel::Admin`의 요구 수준(`manage`)이 먼저 거른다 |
| `Channel::Admin`의 요구 수준을 비움(`pegboard-tunnel`) | `admin_needs_manage_and_audit_tail_has_no_secrets`, `each_channel_refuses_…` 잡음 |
| 열 때의 `allow_login_help` 검사 제거 | `allow_login_help_false_refuses_the_credential_channel` 잡음 |
| `credential::decide`의 `allow_login_help` 검사 제거 | **살아남음(같은 동작)**: 채널이 열리지 않는다(`relay.toml`은 시작 때만 읽음) |
| 주장 대기 중 새 채널 스트림을 엶(열 때의 `stale` 검사 제거) | `new_channels_are_not_served_while_a_claim_waits` 잡음 |
| 요청·알림마다의 `stale` 검사 제거(`still_allowed`) | **살아남음(같은 동작)**: 주장이 생기는 순간 `enforce`가 처리 중인 스트림을 모두 닫는다 |
| `screen`·`credential`의 세션 출처 검사 제거 | `screen_and_credential_refuse_another_devices_session` 잡음 |
| `screen.input`의 `screen.input` 수준 검사 제거 | 처음엔 **살아남음**(아직 처리하지 않아 어느 쪽이든 `unknown_method`) → 수준 없이 남의·없는 세션에도 `unknown_method`(세션 검사보다 먼저)인지 보는 줄을 더해 잡음 |
| 계정 역할: 릴레이마다 링크 하나 검사 제거 | `agent_keeps_one_confirm_stream_per_relay_with_the_level` 잡음 |
| 계정 역할: `confirm` 수준 없는 릴레이에도 링크 | 같은 시험 잡음 |
| 계정 역할: 다시 붙기 기다림을 0으로 | 처음엔 **살아남음**(100 ms 하한, 느슨한 상한) → 하한 300 ms와 "실패마다 300 ms 이상" 상한으로 고쳐 잡음 |
| 계정 역할: 스트림 한도(12, screen 2, credential 1) 제거 | `agent_stream_counts_stay_under_the_device_limit` 잡음 |
| 새 스트림 전에 가져온 기록을 릴레이에 주지 않음(`open_after_sync`의 `entries`를 `None`) | `agent_brings_a_withheld_log_like_the_cli` 잡음 |

시험 없이 남은 것: `confirm_on_relay_screen = false`의 적용(데몬이 `relay.toml`을 읽어야 함, 작업 8 이후). 데몬의 구독 한도(8)를 넘을 때 확인 스트림이 `busy`로 닫히는 것.

## 작업 8 (Rust)

데몬 쪽(`ui/remote.rs`, `ui/policy.rs`, `ui/methods.rs`, `service.rs`, `pegboard-remote` `agent/page.rs`). 시험은 `crates/pegboard-core/tests/ui_remote.rs`(가짜 계정 역할과 가짜 확인 창), `service.rs` 단위, `crates/pegboard-remote/tests/ui_page.rs`(루프백 서버, 실제 릴레이, 가짜 데몬). 모두 되돌렸다.

| 바꾼 것 | 결과 |
|---|---|
| 데몬 목록에서 `account.grant`의 change 제거(`Writes` → `Read`) | `method_lists_match_including_phase5` 잡음 |
| `account.grant`가 확인 창 없이 기록(`self.ask(…)` 제거) | `account_changes_need_activation_and_the_native_confirm` 잡음 |
| `ask`가 언제나 승인으로 끝남(모든 계정 바꾸기·동기화 설정) | 같은 시험 잡음 |
| 확인 창의 `allowForSession`도 승인으로 침 | 같은 시험 잡음 |
| grant의 `manage` 재검사 제거(`view.manages(&relay)` → `true`) | `grant_button_hidden_and_refused_without_manage` 잡음 |
| 원격 프레임을 임시 파일에도 씀(`std::env::temp_dir()`) | `remote_recording_frames_never_touch_disk` 잡음 |
| 프레임 메모리 상한(64 MiB) 제거 | 같은 시험 잡음 |
| 소켓 디스패치에 `"remote.browsers"` 추가 | `socket_offers_no_viewer_methods` 잡음 |
| 원격 확인 창에 릴레이의 `confirmId`를 그대로 씀 | `remote_confirm_shows_on_the_native_dialog_and_answers` 잡음 |
| 확인 창이 받지 않는 분류(`eval`)의 원격 확인도 보임 | 같은 시험 잡음 |
| 화면의 답이 네이티브 창을 닫지 않음(`cancel` 제거) | 같은 시험 잡음 |
| 원격 세션 목록의 `origin.device` 거르기 제거 | `remote_text_is_passed_as_json_strings` 잡음 |
| 원격 세션 이름을 이스케이프하지 않음 | 같은 시험 잡음 |

시험 없이 남은 것: 브라우저의 활성화 소비(★)와 확인 창의 그리기·잠금은 C++ 쪽(다른 에이전트, `e2e_remote_ui`). `remote_recording_frames_never_touch_disk`는 `TMPDIR`과 홈을 새 디렉터리로 두고 그 아래만 비교한다(다른 경로에 직접 쓰는 변형은 잡지 못함; 데몬 코드는 원격 프레임에 경로를 받지 않는다). 계정 역할의 `recording` 스트림 다시 쓰기(`page.rs`)는 성능용이라 변형하지 않았다.

## 작업 8 (브라우저) — 조정자가 돌릴 변형

C++·JS라 이 에이전트는 빌드하지 못했다. 조정자가 주 트리에서 한 줄씩 바꿔 증분 빌드하고, 시험 기기에서 `remote-test.sh`로 표의 시험만 돌린 뒤 되돌린다(`e2e_remote_ui`, `e2e_webui`; 환경 `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<app>`). 경로는 `browser/pegboard/` 아래.

| 파일·바꿀 줄 | 바꿈 | 기대되는 실패 시험 |
|---|---|---|
| `webui/pegboard_ui_methods.h` `{"account.grant", true}` | `false` | `remote_cards_and_device_buttons_are_dim_for_a_second`(needs_click 대신 데몬에 닿음), 데몬 `method_lists_match_including_phase5` |
| 같은 파일, 나머지 새 ★ 6개(`remote.confirm.respond`, `account.ungrant/rename/remove`, `settings.sync.set`, `policy.local.set`) 하나씩 | `false` | 같은 시험(메서드마다 `needs_click` 단언) |
| `webui/ui_handler.cc` `HandleRequest`의 `if (m->change) { … TakeClick() … }` | 블록 제거 | `remote_cards_and_device_buttons_are_dim_for_a_second`, 3-3 `changes_need_a_gesture` |
| `webui/ui_handler.cc` `TakeClick`의 `if (!ConsumeActivation())` | 제거 | 같은 시험 |
| `webui/ui_broker.cc` `TimeoutOf`의 다섯 메서드 → `kPersonTimeout` | 그 `if` 제거(15초) | `account_changes_wait_past_fifteen_seconds` |
| 같은 함수 `method == "remote.recordings.get"` | 제거 | `account_changes_wait_past_fifteen_seconds`(둘째 단언) |
| `webui/pegboard_ui.cc` `ParseFramePath`의 `!AllOf(relay.substr(2), IsBase32Lower)` | 제거 | `remote_frame_paths_are_checked` |
| 같은 함수 `relay.substr(0, 2) != "r_"` | 제거 | `remote_frame_paths_are_checked`(`d_…`) |
| 같은 함수 `rest[18] == '/'` → `rest.find('/') >= 18` 류로 길이 검사 느슨하게 | 바꿈 | `remote_frame_paths_are_checked`(17·19자) |
| `webui/ui_broker.cc` `RequestFrame`의 `if (!browser.empty())` | `browser`를 넣지 않음 | `remote_recordings_play_in_the_page`, `remote_frame_paths_are_checked` |
| `devtools/pegboard_handler.cc` `RequestConfirmation`의 `else { return …"unknown kind" }` | `which = ConfirmKind::kAccount` | `confirmation_kinds_are_checked` |
| 같은 함수 `account ? has_any_session : !has_session` | `!account && !has_session` | `confirmation_kinds_are_checked`(account + sessionId) |
| 같은 함수 `if (account != summary.has_value())` | 제거 | `confirmation_kinds_are_checked` |
| 같은 함수 `CharCount(*summary) > kMaxSummaryChars` | 제거 | `confirmation_kinds_are_checked`(301자) |
| 같은 함수 `if (account && offer_allow_for_session)` | 제거 | `confirmation_kinds_are_checked` |
| 같은 함수 `!IsRelayId(remote->GetRelay())` | 제거 | `confirmation_kinds_are_checked`(대문자·짧은 relay) |
| 같은 함수 `relay_name.empty() \|\| CharCount(relay_name) > kMaxRelayNameChars` | 제거 | `confirmation_kinds_are_checked`(62자·빈 이름) |
| 같은 함수 `!IsAgentDirectoryName(*profile_directory)` | 제거 | `confirmation_kinds_are_checked`(`Default`) |
| 같은 함수 첫 `if (local != (browser_context_id.has_value() && …))` 와 다음 `if (!local && …)` | 둘 다 제거 | `confirmation_kinds_are_checked`(원격·account에 context, context 없는 로컬 명령), 3b `domain_refuses_confirmations_for_human_contexts` |
| 같은 함수 `confirmations_->persons() >= kMaxPersonConfirmations` | 제거 | `confirmation_kinds_are_checked`(9번째 account) |
| 같은 함수 `confirmations_->HasRelay(request.relay)` | 제거 | `confirmation_kinds_are_checked`(같은 릴레이 둘째) |
| 같은 함수 `webui::PersonWindow()` | `TabbedWindowOf(AgentProfileOf(…))` 류의 에이전트 창 | `remote_confirmation_shows_a_remote_header_and_answers`(`profile` `Default`) |
| `ui/confirm_dialog.cc` `MakeContents`의 `원격: ` 줄 | 제거 | `remote_confirmation_shows_a_remote_header_and_answers` |
| `ui/confirm_dialog.cc` `Open`의 원격 프로필(`request_.profile_directory`) | `profile_`(창의 프로필) | `remote_confirmation_shows_a_remote_header_and_answers` |
| `ui/confirm_dialog.cc` `SetDefaultButton(kCancel)` | `kOk` | 3b `e2e_domain`의 기본 단추 시험, `remote_confirmation_shows_…`(`defaultButton`은 로그 값이라 못 잡음: 3b 시험이 잡는 것) |
| `ui/confirm_dialog.cc` `if (request_.offer_allow_for_session && !account)`의 `&& !account` | 제거 | 잡는 시험 없음(도메인이 account의 `offerAllowForSession: true`를 먼저 거절: 위 줄의 변형이 잡힘) |
| `resources/app.js` `confirmCard`의 `if (card.dataset.ready !== 'true') return;` | 제거 | `remote_cards_and_device_buttons_are_dim_for_a_second`(원격 카드) |
| `resources/app.js` `tickConfirms`의 `now - e.since >= SETTLE_MS` | `true` | 같은 시험(원격 카드·기기 단추 둘 다) |
| `resources/devices.js` `grantsTable`의 `if (!page.isSteady(cell)) return;`(권한 주기) | 제거, 그리고 `page.steady(cell, [give])` 제거 | 같은 시험(기기 단추) |
| `resources/devices.js` `const manages = view.manages.includes(r.id)` | `true` | `devices_view_shows_the_verified_log_not_presence_names` |
| `resources/devices.js` `memberRow`의 `if (!me)`(폐기 단추) | 제거 | 같은 시험 |
| `resources/remote.js` `remoteSessionCard`의 `el('span', 'meta', …)` | `meta.innerHTML = …`(Trusted Types가 막음: 예외로 화면이 빔) | `remote_text_is_text_in_every_new_view` |
| `resources/app.js` `confirmCard`의 `'원격: ' + nameText(remote.relayName, 61) + ' '`(검토 뒤 꼴) | 제거 | `remote_confirmation_shows_…`, `remote_text_is_text_…` |
| `resources/app.js` 기록 목록의 `if (RECORDING_ID.test(id))` | 제거 | `remote_recordings_play_in_the_page`(`../x`가 경로로) |
| `resources/app.js` `renderSettings`의 `if (!remote.noAccount)` | 제거 | `settings_scopes_this_device_and_all_devices`(계정 없음) |
| `resources/app.js` `VIEWS`의 `['devices', '기기']` | 제거 | `left_links_are_five_…`, `remote_text_is_text_…`, 3-3 `visited_pages_are_text_with_copy` |
| `resources/app.js` `route`의 `state.view === 'remote' ? 'now'` | `state.view` | `left_links_are_five_…` |
| `resources/app.js` `render`의 `if (!state.connected \|\| state.captured)` | `!state.connected`만 | `remote_views_hide_while_the_tab_is_captured`(`#app` 비지 않음; 읽기는 브라우저가 계속 막음) |
| **브라우저 검토 고침(아래 줄들)** | | |
| `resources/app.js` `renderNow`가 `loadOverview()`만 기다림 | 옛 꼴: `const [o, remote] = await Promise.all([loadOverview(), loadRemote()]); const groups = await remoteGroups(page, remote);` 뒤에 카드 놓기 | `local_cards_come_first_and_remote_reads_take_turns`(5초 안에 로컬 카드 없음) |
| `resources/app.js` `request`의 `REMOTE_READS.has(method) ? remoteRead(…) : send()` | 언제나 `send()` | 같은 시험(`remote.sessions` 20개가 한꺼번에, 알림의 `overview`가 `busy`라 `#app > p.error`) |
| `resources/app.js` `remoteTurn`의 `remoteRunningAll < REMOTE_MOST` | 조건 제거 | 같은 시험(원격 읽기 6개 넘음) |
| `resources/app.js` `remoteTurn`의 릴레이당 `>= REMOTE_PER_RELAY` 검사 | 제거 | 잡는 시험 없음(시험의 릴레이마다 읽기가 하나뿐; `REMOTE_MOST`가 받침) |
| `resources/app.js` `fillRemoteSlot`의 `if (remoteReading) { remoteAgain = true; return; }` | 제거 | 잡는 시험 없음(기다리는 줄이 늘 뿐 동시 개수는 `REMOTE_MOST`가 막음) |
| `resources/app.js` `renderConfirmations`의 지난 결정을 카드 뒤에 | `Promise.all([loadOverview(), request('confirmations.history')])`로 되돌림 | 잡는 시험 없음(가짜 데몬의 history는 곧바로 답함) |
| `devtools/pegboard_handler.cc` `RequestConfirmation`의 `if (confirmations_->persons() >= kMaxPersonConfirmations)` | `if (!local)` 블록 밖(종류와 상관없이 검사)으로 옮김 | `person_dialogs_leave_room_for_local_ones`(로컬이 거절됨; `confirmation_kinds_are_checked`는 못 잡음) |
| 같은 함수 `confirmations_->size() >= kMaxConfirmations` | `confirmations_->size() >= kMaxPersonConfirmations` | `person_dialogs_leave_room_for_local_ones` |
| `devtools/pegboard_handler.cc` `kMaxConfirmations = 16` | `9` | `person_dialogs_leave_room_for_local_ones`(둘째 로컬부터 거절) |
| `webui/ui_broker.cc` `TimeoutOf`의 `account.grant`, `account.ungrant`, `account.remove`, `settings.sync.set` 각각(`account.rename`은 위 줄) | 그 비교 하나씩 제거(15초) | `account_changes_wait_past_fifteen_seconds`(그 메서드의 `ok` 없음) |
| `resources/app.js` `steady()`의 `card.dataset.ready = 'false'; e.where = '';`(이미 있는 상자에도) | 새 상자일 때만 `ready = 'false'`(옛 꼴) | `every_change_button_is_dim_after_a_render`(막 나온 이름 저장이 곧바로 보냄) |
| `resources/app.js` `placeOf`의 `for (const b of e.buttons)` 고리 | 제거(상자 자리만) | `a_button_that_moves_in_a_still_part_waits_again` |
| `resources/app.js` `renderUnlessEditing`의 `if (holdsEdits()) {…}` | 제거(언제나 `render()`) | `every_change_button_is_dim_after_a_render`(알림 뒤 이름 칸이 사라짐) |
| `resources/devices.js` 이름 바꾸기의 `row.dataset.dirty = 'true'` | 제거 | 같은 시험(같은 단언; 칸에 포커스가 없어 표시만이 붙잡음) |
| `resources/devices.js` 이름 바꾸기의 `input.value = asLogged ? shown : ''` | `input.value = shown` | 같은 시험(이스케이프한 이름이 칸에) |
| `resources/devices.js` 폐기의 `setTimeout(… disarm() …, ARMED_MS)` | 제거 | 같은 시험(5.6초 뒤에도 `data-armed="true"`) |
| `resources/devices.js` 폐기의 `what.hidden = false` | 제거 | 같은 시험(결과 줄이 숨음) |
| `resources/devices.js` 폐기의 `if (!page.isSteady(row)) return;`와 `page.steady(row, [remove])` | 둘 다 제거 | 같은 시험(다시 그린 곧바로 눌러 `data-armed="true"`) |
| `resources/devices.js` 빼기의 `if (!page.isSteady(cell)) return;`와 `page.steady(cell, [take])` | 둘 다 제거 | 같은 시험(곧바로 `account.ungrant`) |
| `resources/devices.js` 이름 바꾸기(열기)의 `if (!page.isSteady(row)) return;`와 `page.steady(row, [rename])` | 둘 다 제거 | 같은 시험(곧바로 칸이 열림) |
| `resources/devices.js` 이름 저장의 `if (!page.isSteady(row)) return;`와 `page.steady(row, [ok])` | 둘 다 제거 | 같은 시험(곧바로 `account.rename`) |
| `resources/app.js` `syncSection`·`localPolicySection`의 `if (!isSteady(box)) return;`와 `steady(box, [save])` 각각 | 둘 다 제거 | 같은 시험(곧바로 `settings.sync.set`·`policy.local.set`) |
| `resources/devices.js` `const danger = LEVEL_DANGER[pick.value]` | `undefined` | `dangerous_levels_say_what_they_give` |
| `resources/app.js` `LEVEL_WORD`의 `'screen.input': '원격 화면 조작'` | `'화면 조작'` | 같은 시험 |
| `ui/confirm_dialog.cc` `MakeContents`의 `IsolateQuoted(DisplayText(request.summary, …))` | `DisplayText(request.summary, …)` | `remote_confirmation_shows_a_remote_header_and_answers`(날 줄에 U+2068 없음) |
| `ui/confirm_dialog.cc` 줄 값의 `if (request.kind == ConfirmKind::kAccount) { shown = IsolateQuoted(shown); }` | 제거 | 같은 시험("주의" 줄) |
| `ui/confirm_dialog.cc` `Open`의 `kRemoteTitle` | `kTitle` | 같은 시험(`lines[0]`) |
| `ui/confirm_dialog.cc` 원격 머리의 `u" (", Isolated(DisplayText(request.relay, kIdChars), kLri), u")"` | 제거 | 같은 시험, `a_relay_name_cannot_pose_as_the_remote_head` |
| `ui/confirm_dialog.cc` 원격 머리의 `NameText(request.relay_name, kRelayNameChars)` | `DisplayText(request.relay_name, kRelayNameChars)` | `a_relay_name_cannot_pose_as_the_remote_head`(`«`·`·`·`(`가 그대로) |
| `resources/app.js` `confirmCard`의 `nameText(remote.relayName, 61)`(머리) | `plain(remote.relayName, 61)` | 같은 시험(화면 카드) |
| `resources/app.js` `confirmCard`의 `head.append(el('span', 'relay-id', …))` | 제거 | `remote_confirmation_shows_…`, `remote_text_is_text_…`, `a_relay_name_…` |
| `resources/app.js` `saveError`의 `else if (splits && e && e.code === 'bad_params')` 가지 | 제거 | `settings_scopes_this_device_and_all_devices`("나눠" 없음) |
| `resources/devices.js` `auditLine` | `plain(JSON.stringify(ev), 500)`(옛 꼴) | 잡는 시험 없음(둘 다 글이고 이름·메서드가 들어 있음) |
| `resources/app.js` `policyLine`의 `domains.map((d) => plain(d, 253))`, `classWord`, `clock`의 `plain(ts || '', 40)`, 녹화 목록의 `plain(rec.commands, 12)` 등, `word(by, v.by, 20)` | 옛 꼴(그대로 넣기) | 잡는 시험 없음: 모두 `textContent`라 HTML은 원래 글이고, `plain`은 제어·서식 문자만 바꿈(시험의 이름에 그런 문자가 없음) |

시험 없이 남은 것: 응답 머리 `X-Content-Type-Options: nosniff`는 content의 `URLDataSource`가 붙이지 않고(`url_data_manager_backend.cc`가 CSP·X-Frame-Options·`Cache-Control: no-cache`·Content-Type·CORP만) 업스트림 패치 없이는 더할 곳이 없다(5a 증가 0줄). 프레임은 `image/jpeg`로만, 페이지 CSP `default-src 'none'`·`img-src 'self'`와 CORP `same-origin` 그대로.

## 작업 8 데몬 보안 검토 고침

`ui/remote.rs`, 새 `ui/remote_model.rs`, `pegboard-remote` `agent/{streams,page}.rs`. 시험은 `crates/pegboard-core/tests/ui_remote.rs`(가짜 계정 역할·가짜 확인 창), `ui::remote_model` 단위, `agent::streams`·`agent::page` 단위. 고친 줄마다 하나씩 꺼서 돌리고 모두 되돌렸다(proptest-regressions 없음).

| 바꾼 것 | 결과 |
|---|---|
| I1 릴레이당 대기 상한(8) 제거 | `remote_confirmations_have_limits` 잡음 |
| I1 전체 대기 상한(32) 제거 | 같은 시험 잡음 |
| I1 넘친 확인에 원격 `deny`를 보내지 않음 | 같은 시험 잡음 |
| I1 릴레이당 네이티브 창 하나 검사 제거 | 같은 시험 잡음 |
| I1 릴레이당 분당 창 6개 상한 제거 | 같은 시험 잡음 |
| I1 데몬 마감 타이머 제거 | `remote_confirmations_expire_here_too` 잡음 |
| I1 마감 상한 5분 제거 | 같은 시험 잡음 |
| I1 지난 마감 검사(`left <= 0`) 제거 | **살아남음, 동치**: 음수 기간은 `Duration::try_from`이 실패해 같은 `None`(차이는 정확히 0초뿐) |
| I1 계정 역할 링크의 대기 상한(32) 제거 | `a_link_holds_a_confirmation_once_and_so_many` 잡음 |
| M9 원격 창의 1초 안 답도 받음 | `answers_within_the_guard_count_for_nothing` 잡음 |
| M9 계정 질문의 1초 안 답을 그대로 | 같은 시험 잡음 |
| M3 창의 `allowForSession`(제안 안 함)도 받음 | `the_dialog_cannot_allow_for_the_session_unoffered` 잡음 |
| M7 전달 실패 때 카드 복원 안 함 | `an_answer_that_did_not_go_leaves_the_card` 잡음 |
| M6 Resync가 없는 카드를 지우지 않음 | `a_resync_and_a_rename_set_the_cards_right` 잡음 |
| M6 `Renamed` 무시 | 같은 시험 잡음 |
| M6 계정 역할이 `Lagged`를 넘김(다시 맞추지 않음) | `lost_events_become_a_resync` 잡음(첫 변형은 컴파일 오류라 고쳐 다시 돌림) |
| M1 릴레이의 `not_allowed`에 프레임 캐시를 비우지 않음 | `kept_frames_go_with_the_level_and_are_jpeg` 잡음 |
| M1 기록에서 수준이 빠져도 캐시를 비우지 않음 | 같은 시험 잡음 |
| M2 JPEG 매직 검사 제거 | 같은 시험 잡음 |
| I2 재생 모델을 그대로 넘김 | `relay_answers_are_typed` 잡음 |
| I2 감사를 그대로 넘김 | 같은 시험 잡음 |
| I2 재사용 타입(`Manifest`·`ActionEntry`·줄)의 모르는 칸 검사 제거 | `a_remote_model_is_taken_as_types_and_cleaned` 잡음 |
| I2 동작·사건 프레임 이름 꼴 검사 제거 | 같은 시험 잡음 |
| I2 보기 화면의 프레임 이름 검사 제거 | 같은 시험 잡음 |
| I2 세션 이름 이스케이프 제거 | 같은 시험 잡음 |
| I2 이미 이스케이프된 이름을 또 이스케이프 | 같은 시험 잡음 |
| I2 배열 개수 상한 제거 | 같은 시험 잡음 |
| I2 보기 범위 검사 제거 | 같은 시험 잡음 |
| I2 탭 ID 꼴 검사 제거 | 처음엔 **살아남음**(`tabInfo` 불일치가 먼저 잡음) → 모든 곳의 탭 ID를 같이 바꾼 모델을 더해 잡음 |
| I2 다른 녹화 ID의 모델 받음 | 같은 시험 잡음 |
| I2 감사 줄 글 이스케이프 제거 | `the_audit_keeps_its_own_fields_as_text` 잡음 |
| I2 감사 줄 수 검사 제거 | 같은 시험 잡음 |
| I3 40줄 초과 거절 제거 | `the_synced_settings_dialog_hides_nothing` 잡음 |
| I3 값 1000자 초과 거절 제거 | 같은 시험 잡음 |
| I3 푸는 바뀜 표시(`푼다 · `) 제거 | 같은 시험 잡음 |
| I3 `profiles` 방향을 합집합처럼 뒤집음 | 처음엔 **살아남음** → `profiles` 더하기·빼기·없애기 단계를 더해 잡음 |
| M4 grant 창의 기기 이름을 두 번 이스케이프 | `account_dialog_names_are_shown_once_and_twins_warned` 잡음 |
| M5 이름을 「」로 감싸지 않음 | 같은 시험과 `account_changes_need_activation_and_the_native_confirm` 잡음 |
| M5 같은 이름 경고 제거 | `account_dialog_names_are_shown_once_and_twins_warned` 잡음 |
| M8 `relays` 키가 계정 릴레이인지 검사 제거 | `the_synced_settings_dialog_hides_nothing` 잡음 |
| M8 원격 녹화 목록의 ID 꼴 검사 제거 | `relay_answers_are_typed` 잡음 |

시험 없이 남은 것: 계정 역할이 릴레이 이름을 이스케이프하지 않고 넘기는 것(이중 이스케이프 방지; `ui_page`의 이름은 특수 문자가 없어 어느 쪽이든 같다). 창을 띄우지 못한 카드를 다시 띄우지 않는 것. 브라우저 쪽 실제 창(`e2e_remote_ui`)은 이 고침을 아직 모른다.

## 작업 6·7 보안 검토 고침

확인 구독의 범위(I-1)와 Minor M-1~M-9(설계 3a-53~60). 시험은 `pegboard-core`의 `confirm/tests.rs`·`tests/api_server.rs`·`tests/remote_methods.rs`·`replay/remote.rs`, `pegboard-remote`의 `relay/{channels,confirm,recording,audit,caps}.rs` 단위 시험과 `tests/relay_channels.rs`.

| 변형 | 잡은 시험 |
|---|---|
| 브로커가 범위 있는 구독자를 응답자로 세지 않음(`subscribed_for`가 범위 없는 것만) | `a_scoped_subscriber_answers_only_its_origins_sessions`, `a_scoped_subscriber_leaving_…`, `the_browser_dropping_out_keeps_…`, `subscribe_takes_an_origin_scope`, `a_confirm_stream_answers_only_for_its_devices_sessions`, `confirmations_go_only_to_the_origin_device`, `remote_confirm_answer_is_recorded_as_remote_by` 잡음 |
| 범위 있는 구독자가 하나라도 있으면 모든 세션의 응답자(고치기 전 동작) | `a_scoped_subscriber_answers_only_…`, `a_scoped_subscriber_leaving_…`, `the_browser_dropping_out_…`, `subscribe_takes_an_origin_scope`, `a_confirm_stream_answers_only_for_its_devices_sessions` 잡음 |
| `end_unanswerable`이 범위를 무시(범위 없는 구독자만 봄) | `a_scoped_subscriber_leaving_ends_only_its_origins_questions` 잡음 |
| `browser_dropped_out`이 범위를 무시 | `the_browser_dropping_out_keeps_a_question_its_origin_answers`(와 `a_browser_that_cannot_show_drops_out`) 잡음 |
| `has_responder`(업로드 사전 검사)가 세션 출처를 무시 | `a_scoped_subscriber_answers_only_…`, `subscribe_takes_an_origin_scope`, `a_confirm_stream_answers_only_for_its_devices_sessions` 잡음 |
| 범위 있는 구독의 `recv`가 모든 세션의 알림을 넘김 | 처음엔 **살아남음**(다른 세션의 질문은 응답자가 없어 알림 없이 끝남) → API 시험에 범위 없는 구독자를 두어 다른 세션의 질문이 알려지게 하고, 범위 있는 연결의 첫 줄이 자기 세션 것인지 보게 고쳐 `subscribe_takes_an_origin_scope` 잡음 |
| 범위 있는 구독의 `try_recv`가 모든 세션의 알림을 넘김 | `a_scoped_subscriber_answers_only_its_origins_sessions` 잡음 |
| 한 출처 한도(2) 제거 | `scoped_subscribers_never_take_the_places_of_others` 잡음 |
| 범위 있는 것 전체 한도(40) 제거 | 같은 시험 잡음 |
| 범위 있는 구독이 범위 없는 8 자리도 차지 | `scoped_subscribers_never_take_…`, `one_device_cannot_use_up_the_confirm_subscriptions` 등 잡음 |
| `relay_device`가 ssh 출처도 기기로 봄 | `only_a_relay_origin_names_a_device` 잡음 |
| `confirm.subscribe`가 기기 ID 아닌 `origin`도 받음 | `subscribe_takes_an_origin_scope` 잡음 |
| 릴레이가 범위 없이 구독(`params: {}`) | `a_confirm_stream_answers_only_for_its_devices_sessions`, `one_device_cannot_use_up_the_confirm_subscriptions` 잡음 |
| 새 확인 스트림이 옛 것을 닫지 않음 | `one_device_cannot_use_up_the_confirm_subscriptions` 잡음 |
| 릴레이의 기기당 스트림 상한(16) 제거 | `one_device_holds_at_most_16_streams_on_the_relay`(서버의 기기당 한도를 끈 hostile 서버) 잡음 |
| 확인 채널이 실패한 출처 조회를 "아님"으로 기억 | `a_failed_owner_lookup_is_not_kept` 잡음 |
| `lookup_owner`가 데몬 오류를 "아님"으로 | `lookup_owner_tells_a_failure_from_another_devices_session`, `a_failed_owner_lookup_is_not_kept` 잡음 |
| `confirm.pending` 감사 줄 제거 | `a_failed_owner_lookup_is_not_kept` 잡음 |
| `Audit::repeated`가 매번 씀 | `repeated_calls_are_one_line_a_window_and_a_count`, `calls_are_audited_once_a_minute_a_kind_and_answers_always` 잡음 |
| `call.repeated`(센 수) 줄을 쓰지 않음 | `repeated_calls_are_one_line_a_window_and_a_count` 잡음 |
| `audit_call`이 묶지 않고 매번 씀 | `calls_are_audited_once_a_minute_a_kind_and_answers_always` 잡음 |
| 성공한 `confirm.respond`도 묶음 | 같은 시험 잡음 |
| 목록 밖 메서드를 이름마다 따로 셈 | 같은 시험 잡음 |
| 녹화 기억의 기기당 상한(200) 제거 | `origins_are_kept_newest_and_capped` 잡음 |
| `Origins::load`가 4096으로 자르지 않음 | `origins_load_caps_what_it_reads` 잡음 |
| `Origins::load`의 크기 상한(2 MiB) 제거 | 같은 시험 잡음 |
| 기억을 데몬의 열린 세션 출처보다 먼저(고치기 전 순서) | `an_open_session_is_judged_by_the_daemon_and_memory_only_by_its_own_recording` 잡음 |
| 기억이 생성 시각을 무시 | 같은 시험과 `origins_are_kept_newest_and_capped` 잡음 |
| 열린 세션을 세션 ID만으로 같은 녹화로 봄 | `an_open_session_is_judged_by_the_daemon_…` 잡음 |
| `frame_recorded`가 주소 없는 프레임 줄을 통과(`is_none_or`) | `screen_off_frames_are_never_served_by_recording_frame` 잡음 |
| 모델 크기 상한에 봉투 몫을 빼지 않음 | `the_model_leaves_room_for_its_envelope` 잡음 |
| `confirm_on_relay_screen = false`를 받음 | `confirm_on_relay_screen_false_is_refused_until_it_is_applied` 잡음 |
| `admin::decide`의 `manage` 검사 제거(안쪽 층, Ctx 직접) | `admin_decide_needs_manage_by_itself` 잡음(작업 6에서 살아남던 것) |
| `credential::decide`의 `allow_login_help` 검사 제거(안쪽 층, Ctx 직접) | `credential_decide_refuses_when_login_help_is_off_by_itself` 잡음(작업 6에서 살아남던 것) |

시험 없이 남은 것: 데몬(`service.rs`)이 브로커에 출처 조회(`set_origin_lookup` → `relay_device`)를 거는 연결과 `daemon.rs`의 업로드 사전 검사가 그 세션 ID로 `has_responder`를 부르는 것은 브라우저가 있는 e2e에서만 돈다(브로커 쪽 판정은 위 시험이 고정). `relay.toml`을 시작 때만 읽는 것은 문서화(설계 3a-40). M-1(로컬 소켓의 `by: "remote:…"` 위조)은 설계 11절에 적고 주석만 고쳤다.

## 작업 8 데몬 재검증 고침

재검증 지적(설계 3a-72~80)의 판정 줄을 하나씩 끄거나 바꾸고 시험이 잡는지 봤다(모두 되돌림).

| 변형 | 결과 |
|---|---|
| `sync_set`이 바뀐 `relays` 키 중 첫째만 검사 | `the_synced_settings_dialog_hides_nothing` 잡음(살아 있는 키 + 계정에 없는 키) |
| 감사 묶음 키에서 결과를 뺌 | `a_counted_call_keeps_its_outcome` 잡음 |
| `call.repeated` 줄에서 `outcome`을 뺌 | 같은 시험 잡음 |
| `account.audit`가 `count`를 버림 | `relay_answers_are_typed` 잡음 |
| `account.audit`가 `since`를 버림 | 같은 시험 잡음 |
| 확인 스트림이 구독 전에 자리를 잡음(고치기 전 순서) | `a_new_confirm_stream_that_cannot_subscribe_leaves_the_old_one` 잡음 |
| 릴레이당 8 상한 제거 | `remote_confirmations_have_limits` 잡음 |
| 전체 32 상한 제거 | 같은 시험 잡음 |
| 원격 마감의 최소(60초) 제거, 지난 것 버림 | `a_clock_ahead_of_the_remotes_still_shows_its_confirmations` 잡음 |
| 원격 마감의 최대(5분) 제거 | `remote_confirmations_expire_here_too` 잡음 |
| `tabInfo.label` 이스케이프·자르기 제거 | `a_remote_models_labels_are_escaped_and_addresses_cut` 잡음 |
| `firstUrl`·`opener`·동작·방문·네트워크·보기·화면 주소 자르기 각각 제거 | 같은 시험 잡음(일곱 모두) |
| 모르는 칸 메시지의 "relay is newer" 제거 | `a_remote_model_is_taken_as_types_and_cleaned` 잡음 |
| 프레임 적중 때 기록 다시 읽기 제거 | `a_kept_frame_is_served_only_with_the_level` 잡음 |
| 무시된 창 답 뒤 다시 띄우기 제거 | `answers_within_the_guard_count_for_nothing` 잡음 |
| 다시 띄우기를 한 번으로 묶지 않음 | 같은 시험 잡음 |
| 답한 원격 확인 기억 제거 | `a_resync_does_not_bring_back_what_was_answered` 잡음 |

시험 없이 남은 것: 넘친 확인을 데몬이 `deny`하지 않는 것은 위 상한 시험이 "사람의 답만 갔다"(`responds` 6)로 고정한다. 브라우저가 같은 `confirmId`의 두 번째 창을 받는지는 브라우저 쪽 일이다.

### 작업 8 (브라우저) 변형 결과 — 시험 기기, 2026-12-07 (일부)

빌드 9c6df40, 변형마다 증분 빌드 하나, `e2e_remote_ui` 전체(필요하면 `e2e_webui`의 그 시험도). 49개 중 16번째에서 멈췄다: 시험 기기 SSH가 "호스트 키가 바뀜"으로 거절됐고(그 직후 이름 풀이도 실패) 규칙대로 거기서 멈췄다. m16~m49는 아직 안 돌았다.

| # | 변형 | 결과 |
|---|---|---|
| m01~m07 | 새 ★ 7개를 하나씩 `false`(`account.grant`, `remote.confirm.respond`, `account.ungrant/rename/remove`, `settings.sync.set`, `policy.local.set`) | 모두 잡힘: `remote_cards_and_device_buttons_are_dim_for_a_second` |
| m08 | `HandleRequest`의 `TakeClick` 블록 제거 | 잡힘: 같은 시험, 3-3 `changes_need_a_gesture` |
| m09 | `TakeClick`의 `ConsumeActivation` 제거 | 잡힘: 같은 두 시험 |
| m10 | `TimeoutOf`의 다섯 메서드 90초 `if` 제거 | 컴파일 안 됨(`kPersonTimeout` 안 쓰임, `-Werror`). 다음 바퀴에 상수를 15초로 바꾸는 꼴로 |
| m11 | `remote.recordings.get` 30초 제거 | 잡힘: `account_changes_wait_past_fifteen_seconds` |
| m12 | 릴레이 칸의 base32 검사 제거 | 잡힘: `remote_frame_paths_are_checked` |
| m13 | 릴레이 칸의 `r_` 검사 제거 | 잡힘: 같은 시험 |
| m14 | 릴레이 칸 길이 17~19 허용 | 잡힘: 같은 시험 |
| m15 | 프레임 요청에 `browser` 칸 안 넣음 | 잡힘: 같은 시험, `remote_recordings_play_in_the_page` |

흔들림: `settings_scopes_this_device_and_all_devices`가 상관없는 변형 세 번(m05, m08, m11)에서 함께 실패했다. 변형 없는 바퀴(9c6df40)에서는 통과했으니 시간에 따라 흔들리는 것으로 보인다. 다음 바퀴에서 따로 여러 번 돌려 볼 것.

### 작업 8 (브라우저) 변형 결과 — 둘째 바퀴 (2026-12-08, 일부)

표는 브라우저 검토 고침으로 늘어 모두 83개(+ 컴파일되는 꼴로 다시 쓴 `b` 8개). 시험 기기 SSH가 다시 "호스트 키가 바뀜"으로 거절돼(VPN이 빠져 이름이 공용 DNS로 풀림) m37에서 멈췄다. m37~m75와 `b` 대부분은 아직 안 돌았다.

| # | 결과 |
|---|---|
| m10 (90초 상수를 15초로, 첫 바퀴의 컴파일 실패를 다시) | 잡힘: `account_changes_wait_past_fifteen_seconds` |
| m16, m18, m20, m23, m24, m26 (확인 요청 칸 검사) | 잡힘: `confirmation_kinds_are_checked` |
| m17, m19, m21, m22, m25, m28 | 컴파일 안 됨(`-Werror` 안 쓰이는 것). `false &&` 꼴 `m17b`…`m28b`로 다시(미실행) |
| m27 (원격 창을 에이전트 창에) | 잡힘: 네 시험 |
| m27b (에이전트 창이 있으면 그쪽, 없으면 사람 창) | 처음 살아남음 → 시험이 원격 창 전에 에이전트 창을 열게 고침(`remote_confirmation_shows_a_remote_header_and_answers`) → 잡힘 |
| m29 (원격 머리 줄) | 잡힘: `remote_confirmation_shows_a_remote_header_and_answers` |
| m30 (확인 창 기본 단추를 승인으로) | 살아남음 두 번: 로그의 `defaultButton`은 고정 글자, 거부 단추의 prominent 모양은 따로 지정돼 바뀌지 않는다. 시험 훅 로그에 `approveIsDefault`를 더하고 3b·원격·계정 시험이 거짓을 단언(재실행 전) |
| m31 (카드 클릭의 ready 검사 제거) | 살아남음, 동치로 본다: 준비 전 단추는 `disabled`라 클릭이 처리기에 닿지 않는다(이중 방어의 둘째 줄) |
| m32, m33 (1초 흐림) | 잡힘: `a_button_that_moves_in_a_still_part_waits_again` 외 |
| m34, m35 (기기 화면의 manage·자기 기기) | 잡힘: `devices_view_shows_the_verified_log_not_presence_names` |
| m36 (원격 묶음의 innerHTML) | 잡힘: 세 시험 |

흔들림 원인(`settings_scopes_this_device_and_all_devices`): 동기화 저장이 성공하면 `render()`로 화면을 다시 그리는데, 시험이 옛 부분의 `data-ready`를 보고 사라질 단추를 눌렀다. 시험이 다시 그려진 뒤 다시 누르게 고쳤다(반복 실행은 아직).

### 작업 8 (브라우저) 변형 결과 — 셋째 바퀴, 끝 (2026-12-08)

시험 기기(VPN이 빠질 때마다 이름이 VPN 주소로 다시 풀릴 때까지 기다렸다 이어서), 검사 사본 07b4d80(시험 보강 c583862·5b02828·620d732·c772197 포함). 둘째 바퀴까지와 합쳐 **표의 모든 줄이 실행됐다.**

| # | 잡은 시험 |
|---|---|
| m30 (기본 단추를 승인으로) 재확인 | `approveIsDefault` 단언으로 잡힘: `remote_confirmation_shows_a_remote_header_and_answers` |
| m37, m71~m74 (원격 머리·릴레이 이름 정리) | `a_relay_name_cannot_pose_as_the_remote_head` 외 |
| m38 | `remote_recordings_play_in_the_page` |
| m39, m75 (계정 없을 때 "모든 기기", 나눠 저장 안내) | `settings_scopes_this_device_and_all_devices` |
| m40 | 세 시험 + 3-3 `visited_pages_are_text_with_copy` |
| m41 | `left_links_are_five_with_devices_and_remote_view_marks_now` |
| m42 | `remote_views_hide_while_the_tab_is_captured` |
| m43~m45 (로컬 카드 먼저, 원격 읽기 차례) | `local_cards_come_first_and_remote_reads_take_turns` |
| m46, m48, m47b (창 몫) | `person_dialogs_leave_room_for_local_ones` |
| m49~m52, m10b (90초·30초) | `account_changes_wait_past_fifteen_seconds` |
| m53~m65 (1초 흐림, 편집 중 보류, 폐기 5초) | `every_change_button_is_dim_after_a_render`, `a_button_that_moves_in_a_still_part_waits_again` |
| m66, m67 (위험 수준) | `dangerous_levels_say_what_they_give` |
| m68, m69, m70c (원격 창 제목·머리) | `remote_confirmation_shows_a_remote_header_and_answers` |
| m17b, m19b, m21c, m22b, m25b (확인 요청 칸·몫) | `confirmation_kinds_are_checked`(m25b는 `person_dialogs_leave_room_for_local_ones`도) |
| m28c (원격 머리 줄 없음) | 두 시험 |

컴파일 안 됨: m47, m70(안 쓰이는 상수), m21b, m28b, m70b(`false &&`가 닿지 않는 코드 오류) → 같은 뜻의 다른 꼴(`b`: 상수 대신 조건, `c`: 실행 때만 거짓인 `base::TimeTicks::Now().is_null()`)로 다시 돌려 모두 잡혔다.

**합계**: 표의 줄이 모두 잡히거나 동치다. 살아남은 것은 m31 하나(카드 클릭의 `ready` 검사 제거: 준비 전 단추는 `disabled`라 클릭이 처리기에 닿지 않는 이중 방어의 둘째 줄, 동치로 본다). 처음 살아남은 m27b·m30은 시험을 보강해 잡았다.

**흔들림**: `settings_scopes_this_device_and_all_devices`는 620d732로 고친 뒤 따로 5번 모두 통과했고, 변형 바퀴에서 이 시험이 실패한 것은 설정 화면을 바꾸는 변형(m39, m64, m65, m75)뿐이었다.
