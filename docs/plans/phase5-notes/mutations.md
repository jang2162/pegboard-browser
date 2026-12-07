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
