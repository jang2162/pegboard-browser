# 배포: 사람이 한 번 하는 일

`browser/scripts/release.sh`(3c 설계 4.1)는 서명 ID, 공증 자격 증명, 업데이트 키를 **읽기만** 한다. 만들고 허락하는 것은 사람이 개발 기기에서 한 번 한다. 에이전트는 이 단계들을 대신 하지 않고, 그 출력의 비밀을 받지 않는다. 저장소에는 비밀도 이름(서명 ID의 이름, 팀 ID, Apple ID, 깃허브 소유자)도 쓰지 않는다. 실행 때 키체인과 `gh`에서 찾는다.

이 디렉터리:

| 파일 | 내용 |
|---|---|
| `config.sh` | 비밀이 아닌 배포 설정(공증 프로필 이름 `pegboard-notary`, 채널 이름, 확인 주기, appcast 파일 이름 등) |
| `sparkle-public-ed-key` | 업데이트 키(EdDSA)의 **공개** 키 한 줄. 앱 `Info.plist`의 `SUPublicEDKey`가 된다 |
| `sparkle-public-ed-key.rehearsal` | 리허설 피드(3c 작업 13) 전용 업데이트 키의 공개 키 한 줄. 리허설 앱만 이 키를 믿는다. 아래 5단계 뒤에 생긴다 |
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

5. **리허설 키(3c 작업 13 전에만).** 리허설 피드와 리허설 DMG는 운영 키가 아닌 **따로 만든 키**로 서명한다. 그래서 리허설로 서명한 것은 설치된 운영 앱이 어떤 경우에도 받아들이지 않는다. 터미널에서

   ```sh
   vendor/sparkle/bin/generate_keys --account pegboard-rehearsal
   ```

   을 돌려 키체인의 다른 항목(계정 `pegboard-rehearsal`)에 키를 만들고, 출력된 공개 키 한 줄을 `browser/release/sparkle-public-ed-key.rehearsal`에 넣어 커밋한다. 그다음 `browser/scripts/release.sh preflight --feed rehearsal`을 터미널에서 돌려 키체인 창에 "항상 허용"을 고른다. 이 키는 백업하지 않아도 된다(잃으면 다시 만들고 리허설 앱을 다시 묶는다). `preflight --feed rehearsal`은 키가 없으면 위 명령을 말하고 실패한다. 키를 만들지는 않는다.

`preflight`가 보는 것: Developer ID Application 서명 ID가 하나(여럿이면 `PEGBOARD_SIGN_IDENTITY`에 SHA-1), 그것으로 타임스탬프·hardened runtime 서명, 공증 프로필, 업데이트 키로 서명, 공개 키 파일이 키체인 키의 공개 키와 같음, `gh` 로그인, Pages 설정, 고정된 동봉물(Sparkle, agent-browser), `N`이 appcast의 가장 큰 `N`과 깃허브 릴리스(`gh release list`)의 가장 큰 `N`보다 큼. appcast가 없는데 그 피드의 릴리스가 있으면(피드를 잃음) 실패한다: `gh-pages`의 기록에서 피드를 되살리거나, 새 피드로 시작하려면 `--new-feed`를 준다. `--feed rehearsal`이면 리허설 키와 리허설 피드·릴리스를 본다. 안 되는 것마다 할 일을 한 줄씩 말한다.

## 잘못 낸 canary 거두기

낸 빌드 `N`에 문제가 있으면 appcast를 고치지 않고 다음처럼 한다(이미 받은 앱은 내려가지 않는다. 내리기는 Sparkle이 막는다).

1. 그 릴리스의 DMG 자산을 지운다: `gh release delete-asset v<보이는 버전> Pegboard-<보이는 버전>.dmg`. 아직 받지 않은 앱은 그 항목을 보고도 내려받기가 실패해 설치하지 않는다. 릴리스와 태그는 **지우지 않는다**: 다음 `N`을 고를 때 `preflight`가 릴리스의 `N`도 세므로, 남겨 두면 같은 `N`을 다시 쓰지 않는다.
2. 고친 빌드를 `N+1`로 낸다(`release.sh canary <N+1>`). appcast에서 더 높은 버전이므로 앱은 `N+1`을 받는다. canary를 stable로 올린 뒤라면 고친 `N+1`도 canary로 낸 뒤 `release.sh stable <N+1>`로 올린다.

appcast에서 항목을 지우는 `appcast.py remove`는 쓰지 않아도 된다. 쓰려면 지운 뒤 서명(`sign_update --disable-signing-warning`)·`appcast.py check`·푸시를 `publish`와 같은 순서로 손으로 해야 한다.

## 업데이트 키를 잃으면

업데이트 키(EdDSA 비밀 키)와 서명 ID는 개발 기기의 로그인 키체인에만 있다(3c 설계 8절).

- **잃으면(기기 고장, 키체인 초기화, 백업 없음)**: 설치된 앱은 앱 안의 `SUPublicEDKey`로 서명된 업데이트만 받는다. 새 키로 서명한 업데이트는 모두 거부되므로, 이미 설치된 앱에는 **더 이상 업데이트를 보낼 수 없다**. 새 키(새 공개 키를 넣은 앱)의 DMG를 내고, 사람들이 그것을 깃허브 릴리스에서 직접 받아 다시 설치해야 한다. 그 뒤로는 새 키로 업데이트된다. 백업이 있으면 `generate_keys -f <파일>`로 들여와 그대로 이어 간다.
- **새면**: 키를 가진 사람이 피드(깃허브 Pages, 즉 깃허브 계정)까지 쥐면 서명된 appcast와 업데이트를 만들 수 있다. 앱은 업데이트의 코드 서명이 같은 Developer ID 팀인지도 보므로 서명 ID가 둘째 벽이지만, 그것도 같은 기기에 있다. 새었다고 보이면 깃허브 계정과 Apple 계정의 자격 증명을 바꾸고, 위의 "잃으면"처럼 새 키의 앱을 내고 다시 설치하게 안내한다.
- 공증 프로필을 잃는 것은 해가 없다: 1단계를 다시 하면 된다. 서명 ID를 잃으면 Apple 개발자 계정에서 새로 받는다. 팀이 같으면 설치된 앱의 업데이트(팀 확인)와 키체인 항목(지정 요구 사항)이 그대로 맞는다.
