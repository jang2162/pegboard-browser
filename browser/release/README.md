# 배포: 사람이 한 번 하는 일

`browser/scripts/release.sh`는 서명 ID, 공증 자격 증명, 업데이트 키를 **읽기만** 한다. 만들고 허락하는 것은 사람이 개발 기기에서 한 번 한다. 에이전트는 이 단계들을 대신 하지 않고, 그 출력의 비밀을 받지 않는다. 저장소에는 비밀도 이름(서명 ID의 이름, 팀 ID, Apple ID, 깃허브 소유자)도 쓰지 않는다. 실행 때 키체인과 `gh`에서 찾는다.

이 디렉터리:

| 파일 | 내용 |
|---|---|
| `config.sh` | 비밀이 아닌 배포 설정(공증 프로필 이름 `pegboard-notary`, 채널 이름, 확인 주기, appcast 파일 이름 등) |
| `sparkle-public-ed-key` | 업데이트 키(EdDSA)의 **공개** 키 한 줄. 앱 `Info.plist`의 `SUPublicEDKey`가 된다 |
| `sparkle-public-ed-key.rehearsal` | 리허설 피드 전용 업데이트 키의 공개 키 한 줄. 리허설 앱만 이 키를 믿는다. 아래 5단계 뒤에 생긴다 |
| `notices.sh` | 앱의 `Contents/Resources/Notices/`(라이선스 고지)를 만든다 |
| `crate-notices.sh`, `crate_notices.py`, `about.toml` | `pegboard`와 agent-browser에 정적으로 링크된 Rust 크레이트의 고지(고정한 cargo-about, agent-browser는 고정한 태그 커밋의 `Cargo.lock`). 실행 파일이 이름을 가진 크레이트가 목록에 없으면 실패 |

## 한 번 하는 단계

1. **공증 프로필.** 터미널에서

   ```sh
   xcrun notarytool store-credentials pegboard-notary
   ```

   Apple ID와 앱 암호(appleid.apple.com에서 만든 "앱 암호", 또는 App Store Connect API 키)와 팀 ID를 묻는다. 프로필은 로그인 키체인에 저장되고, 배포는 `--keychain-profile pegboard-notary`로만 쓴다.

2. **업데이트 키(EdDSA).** Sparkle을 받은 뒤(`scripts/fetch-sparkle.sh`)

   ```sh
   vendor/sparkle/bin/generate_keys
   ```

   비밀 키를 로그인 키체인에 만들고 공개 키를 출력한다. 공개 키 한 줄을 `browser/release/sparkle-public-ed-key`에 넣어 커밋한다(비밀이 아니다). 이미 키가 있으면 새로 만들지 않고 그 공개 키를 보여 준다(`generate_keys -p`도 같다).

   **백업**: `vendor/sparkle/bin/generate_keys -x <파일>`로 비밀 키를 파일로 내보내 안전한 곳(암호화된 저장소, 오프라인 매체)에 둔다. 어디에 둘지는 사람이 정한다. 그 파일은 저장소, 클라우드 동기화 폴더, 채팅에 두지 않는다. 다른 기기로 옮길 때는 `generate_keys -f <파일>`로 들여온다.

3. **깃허브 Pages.** 저장소 설정 → Pages → "Deploy from a branch", 브랜치 `gh-pages`, 폴더 `/ (root)`, 그리고 "Enforce HTTPS"를 켠다. 사용자 도메인은 두지 않는다(앱의 `SUFeedURL`은 `https://<소유자>.github.io/<저장소>/appcast.xml`). `gh-pages` 브랜치가 없으면 먼저 만든다(`appcast.xml` 없이 `index.html` 하나).

4. **키체인 허락.** 터미널에서 직접(떼어 돌리지 않고)

   ```sh
   browser/scripts/release.sh preflight
   ```

   를 돌린다. 처음에는 macOS가 코드 서명 키와 Sparkle 키를 쓰게 할지 묻는다. 둘 다 **"항상 허용"**을 고르고 로그인 키체인 암호를 친다. 다시 돌려 `preflight: PASS`가 키체인 창 없이 나오면 끝이다. 배포(`release.sh canary <N>`)는 몇 시간 걸려 떼어 돌리므로, 그때 창이 뜨면 답할 사람이 없어 멈춘다. 그래서 배포 전에는 언제나 `preflight`를 터미널에서 먼저 돌린다.

5. **리허설 키(리허설 전에만).** 리허설 피드와 리허설 DMG는 운영 키가 아닌 **따로 만든 키**로 서명한다. 그래서 리허설로 서명한 것은 설치된 운영 앱이 어떤 경우에도 받아들이지 않는다. 터미널에서

   ```sh
   vendor/sparkle/bin/generate_keys --account pegboard-rehearsal
   ```

   을 돌려 키체인의 다른 항목(계정 `pegboard-rehearsal`)에 키를 만들고, 출력된 공개 키 한 줄을 `browser/release/sparkle-public-ed-key.rehearsal`에 넣어 커밋한다. 그다음 `browser/scripts/release.sh preflight --feed rehearsal`을 터미널에서 돌려 키체인 창에 "항상 허용"을 고른다. 이 키는 백업하지 않아도 된다(잃으면 다시 만들고 리허설 앱을 다시 묶는다). `preflight --feed rehearsal`은 키가 없으면 위 명령을 말하고 실패한다. 키를 만들지는 않는다.

`preflight`가 보는 것: Developer ID Application 서명 ID가 하나(여럿이면 `PEGBOARD_SIGN_IDENTITY`에 SHA-1), 그것으로 타임스탬프·hardened runtime 서명, 공증 프로필, 업데이트 키로 서명, 공개 키 파일이 키체인 키의 공개 키와 같음, `gh` 로그인, Pages 설정, 고정된 동봉물(Sparkle, agent-browser), `N`이 appcast의 가장 큰 `N`과 깃허브 릴리스(`gh release list`)의 가장 큰 `N`보다 큼. appcast가 없는데 그 피드의 릴리스가 있으면(피드를 잃음) 실패한다: `gh-pages`의 기록에서 피드를 되살리거나, 새 피드로 시작하려면 `--new-feed`를 준다. `--feed rehearsal`이면 리허설 키와 리허설 피드·릴리스를 본다. 안 되는 것마다 할 일을 한 줄씩 말한다.

## 릴리스 내기

명령과 단계, 다시 하기는 [../README.md](../README.md) "릴리스 (`release.sh`)". 순서: **시험 기기에서 볼 것 끝내기**(아래 목록의 첫 항목. Chromium 빌드가 들어 몇 시간 걸린다) → 아래 「내기 전에 볼 것」의 나머지 → `preflight`를 터미널에서 → `release.sh canary <N>`(떼어 돌림) → 실제 기기에서 업데이트 확인 → `release.sh stable <N>`. 낸 릴리스는 공개 저장소에 영구히 남는다.

### 내기 전에 볼 것

확인하지 못한 항목은 체크하지 않고 남은 일로 보고한다.

- [ ] [웹 화면 설계](../../docs/plans/2026-12-24-react-ui-design.md)의 「다음 릴리스 전에 시험 기기에서 볼 것」 표(「고친 시험」 절 안)를 모두 끝냈다. 돌릴 명령은 바로 위의 「시험 기기에서 한 번에 돌릴 것」에 있다. **C++ 확인 창의 틈은 아직 고치지 않았으므로 먼저 고친다.** 끝나지 않았으면 릴리스하지 않는다
- [ ] `CHANGELOG.md`에 이번 버전이 있다
- [ ] `README.md`의 한 줄 설명이 저장소 About과 같다
- [ ] `README.md`와 `docs/manual/en/`의 변경이 `README.ko.md`와 `docs/manual/ko/`에도 있다
- [ ] 안정판으로 올린다면, README와 매뉴얼에서 「카나리 …부터」라고 적은 기능 가운데 이번 안정판에 들어간 것의 문구를 지웠다
- [ ] `docs/manual/images/`의 화면이 지금 화면과 맞고, 모든 이미지에 alt가 있고, 개인 정보가 보이지 않는다
- [ ] 설치 안내를 새 사용자 계정에서 그대로 따라 해 성공했다
- [ ] 빠른 시작의 명령 출력이 실제와 같다
- [ ] 요구 사항의 macOS 판과 칩이 이번 빌드와 맞다(`Info.plist`의 `LSMinimumSystemVersion`)
- [ ] 문서의 모든 링크가 열리고 `TODO`나 빈 절이 없다
- [ ] GitHub에서 밝은 화면과 어두운 화면으로 README를 보았다

## 피드 상태 갱신 (`advisory`)

appcast의 모든 항목에는 `pegboard:status`(피드를 서명한 때와 업스트림 Extended Stable 최근 판들, `upstream.py status`)가 같은 값으로 들어 있다. 설치된 앱의 구버전 경고는 이것을 서명된 피드 안에서만 읽는다. `publish`와 `stable`(promote)은 서명 전에 이 값을 새로 쓰고, 배포 앱의 `Info.plist` `PegboardUpdateStatus`에는 묶을 때의 값이 들어간다(조회가 안 되면 `package`가 멈춘다).

새 판을 내지 않는 동안 상태만 새로 하려면(`rebase.sh check`가 권할 때: 새 업스트림 판, 또는 서명이 10일을 넘음):

```sh
browser/scripts/release.sh advisory --dry-run   # 무엇을 푸시할지 본다(아무것도 바꾸지 않음)
browser/scripts/release.sh advisory             # 상태 쓰기 → 서명 → 검사 → gh-pages 푸시 → Pages 확인
```

- 피드의 다른 것은 바뀌지 않는다. 새 `signedAt`이 지금 피드의 것보다 늦지 않으면 거부한다.
- 이것도 게시다. 사용자가 `advisory`는 미리 허락했다. 돌릴 때마다 보고한다. 새 판의 릴리스는 여전히 매번 승인을 받는다.
- `--feed rehearsal`은 리허설 피드와 리허설 키로 한다.

## 낸 빌드에 문제가 있을 때

낸 빌드 `N`에 문제가 있으면 appcast를 고치지 않고 다음처럼 한다(이미 받은 앱은 내려가지 않는다. 내리기는 Sparkle이 막는다).

1. 그 릴리스의 DMG 자산을 지운다: `gh release delete-asset v<보이는 버전> Pegboard-<보이는 버전>.dmg`. 아직 받지 않은 앱은 그 항목을 보고도 내려받기가 실패해 설치하지 않는다. 릴리스와 태그는 **지우지 않는다**: 다음 `N`을 고를 때 `preflight`가 릴리스의 `N`도 세므로, 남겨 두면 같은 `N`을 다시 쓰지 않는다.
2. 고친 빌드를 `N+1`로 낸다(`release.sh canary <N+1>`). appcast에서 더 높은 버전이므로 앱은 `N+1`을 받는다. canary를 stable로 올린 뒤라면 고친 `N+1`도 canary로 낸 뒤 `release.sh stable <N+1>`로 올린다.

appcast에서 항목을 지우는 `appcast.py remove`는 쓰지 않아도 된다. 쓰려면 지운 뒤 서명(`sign_update --disable-signing-warning`)·`appcast.py check`·푸시를 `publish`와 같은 순서로 손으로 해야 한다.

## 날마다 확인 (launchd)

`rebase.sh check`를 09:30과 로그인 때 돌리는 사용자 에이전트다. main을 병합한 뒤 main 체크아웃에서 한 번:

```sh
browser/scripts/rebase.sh schedule install     # ~/Library/LaunchAgents/app.pegboard.rebase-check.plist를 쓰고 launchctl 명령을 출력
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/app.pegboard.rebase-check.plist   # 출력된 명령을 사람이
browser/scripts/rebase.sh schedule status
```

- 처음 알림이 뜰 때 macOS가 묻는 알림 허용에 "허용"한다.
- plist는 `rebase.sh check` 하나만 돌리고 `PATH`는 시스템 디렉터리와 git·python3 위치로 좁힌다. 키체인과 게시 도구에는 닿지 않는다.
- 체크아웃을 옮기면 `schedule uninstall`(내리는 명령을 출력) 뒤 새 위치에서 다시 install한다.

## 업데이트 키 보관

설치된 앱은 업데이트 EdDSA 비밀 키로 서명된 업데이트면 **무엇이든** 설치한다. Sparkle 2는 EdDSA 서명이 맞으면 새 앱의 Apple 코드 서명이 유효한지만 보고, 같은 Developer ID 팀인지는 보지 않는다(Sparkle 2.10.1 `SUUpdateValidator.m`, 3c 작업 13 리허설에서 임시 서명 앱이 설치됨). 코드 서명 일치는 EdDSA가 틀릴 때의 대안(키 바꾸기)으로만 쓰인다. 그래서 이 키가 업데이트의 **유일한 신뢰 근거**다(사용자 결정).

- 운영 키(키체인 기본 계정)와 리허설 키(계정 `pegboard-rehearsal`)의 비밀 키는 **이 개발 기기의 로그인 키체인**과 **사용자의 오프라인 백업**(`~/macos-app-release`)에만 둔다. 둘째 오프라인 사본(다른 매체, 다른 장소)을 하나 더 두기를 권한다. 백업은 `vendor/sparkle/bin/generate_keys -x <파일>`(리허설 키는 `--account pegboard-rehearsal`를 더함)로 만들고 사람이 옮긴다.
- 다른 기기, CI, 클라우드 동기화 폴더, 채팅, 이 저장소 어디에도 두지 않는다. 에이전트는 비밀 키를 내보내거나 읽지 않는다: 쓰는 길은 키체인에서 서명만 하는 `sign_update`뿐이다.
- 저장소에는 공개 키(`sparkle-public-ed-key`, `sparkle-public-ed-key.rehearsal`)만 커밋한다.

### 잃었을 때 (기기 고장, 키체인 초기화, 백업도 없음)

설치된 앱은 앱 안의 `SUPublicEDKey`와 맞는 서명만 받는다(피드도 `SURequireSignedFeed`로 같은 키의 서명이 있어야 한다). 새 키로는 피드 서명부터 틀리므로 이미 설치된 앱에는 **더 이상 업데이트를 보낼 수 없다**. 새 키(`generate_keys`)를 만들고 그 공개 키를 넣은 앱의 DMG를 내고, 사람들에게 깃허브 릴리스에서 받아 **직접 다시 설치**하라고 알린다. 그 뒤로는 새 키로 업데이트된다. 백업이 있으면 `generate_keys -f <파일>`로 들여와 그대로 이어 간다.

### 새었을 때 (다른 사람이 비밀 키를 가졌을 수 있음)

1. 깃허브 계정(피드와 릴리스를 쥔 계정)의 자격 증명과 2단계 인증, Apple 계정의 자격 증명을 바로 바꾼다. 새 키만으로는 피드를 바꿀 수 없으므로, 공격자가 피드를 쥐지 못하게 하는 것이 먼저다.
2. 새 키를 만든다: `vendor/sparkle/bin/generate_keys --account pegboard-update-2`(예). 공개 키를 `sparkle-public-ed-key`에 넣는다.
3. **키 바꾸기 릴리스** `N`(새 키의 공개 키를 넣은 앱)을 낸다. 설치된 앱은 아직 옛 키만 믿으므로:
   - 그 릴리스의 피드(`appcast.xml`)는 **옛 키**로 서명한다(옛 앱의 `SURequireSignedFeed`).
   - DMG의 EdDSA는 **옛 키**로 서명한다. 옛 앱은 옛 키 서명을 확인하고 설치한다. (옛 키를 쓸 수 없으면, 대신 DMG를 **새 키**로 서명하고 앱을 **같은 Developer ID 팀**으로 서명한다: Sparkle은 옛 키 확인이 실패하면 새 앱의 코드 서명이 옛 앱과 맞는지 보고, 맞으면 새 앱에 든 새 키로 DMG를 확인한다. 같은 릴리스 안에서 코드 서명 일치와 새 키 서명이 둘 다 있어야 한다.)
   - `release.sh`는 키를 하나만 쓰므로 이 릴리스는 손으로 한다: `release.sh canary N`을 `PEGBOARD_RELEASE_TO=dmg`까지 돌리고, 서명·피드 단계를 해당 계정(`sign_update --account …`)으로 바꿔 `publish`와 같은 순서로 한다.
4. 키 바꾸기 릴리스를 stable까지 올리고 충분히 오래(몇 주) 마지막 릴리스로 둔다. 그동안 옛 키를 가진 공격자도 옛 앱에 업데이트를 보낼 수 있다는 점은 피할 수 없다(피드를 지키는 것이 1단계인 이유).
5. 다음 릴리스부터 피드와 DMG를 **새 키**로 서명한다. 그때까지 키 바꾸기 릴리스를 받지 못한 앱은 새 키 피드를 거부하므로 사람이 직접 다시 설치해야 한다. 옛 키는 키체인과 백업에서 지운다. `release.sh`는 운영 키를 키체인의 기본 계정에서 쓰므로, 이때 새 키를 기본 계정으로 옮긴다(새 키를 `generate_keys --account pegboard-update-2 -x <파일>`로 내보내고, 기본 계정의 옛 키를 키체인 접근에서 지운 뒤 `generate_keys -f <파일>`로 들여온다).

### 그 밖의 자격 증명

- 공증 프로필을 잃는 것은 해가 없다: 1단계를 다시 하면 된다. 서명 ID를 잃으면 Apple 개발자 계정에서 새로 받는다. 팀이 같으면 키체인 항목(지정 요구 사항)이 그대로 맞고, 키 바꾸기 릴리스의 코드 서명 대안도 쓸 수 있다.
