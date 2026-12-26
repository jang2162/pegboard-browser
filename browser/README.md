# browser/ — Pegboard 브라우저(Chromium 포크)

Chromium 소스는 이 저장소에 넣지 않는다. 여기에는 버전, 패치, 새 소스, 스크립트만 있고, 받아 둔 Chromium 트리(`<src>`, 보통 `.../chromium/src`)에 적용해 빌드한다. 설계는 [3a 설계 4.1](../docs/plans/2026-11-21-phase3a-fork-skeleton-design.md).

| 경로 | 내용 |
|---|---|
| `CHROMIUM_VERSION` | 고정한 Chromium 태그 한 줄 |
| `args.gn` | 개발 빌드 GN 인자(`<src>/out/Pegboard/args.gn`으로 복사된다) |
| `args.release.gn` | 배포 빌드 GN 인자(`<src>/out/Release/args.gn`으로 복사된다). `args.gn`과 다른 줄은 `pegboard_test_hooks = false` 하나 |
| `patches/series` | 패치 적용 순서. 한 줄에 패치 파일 이름 하나 |
| `patches/*.patch` | 업스트림 파일 수정. 패치 하나 = 작업 브랜치의 커밋 하나. 머리말에 목적과 건드리는 파일 |
| `pegboard/` | 트리의 `//pegboard/`로 복사되는 새 소스: `devtools/`(Pegboard CDP 도메인, 확인 메서드), `bootstrap/`(데몬 띄우기, 다시 띄우기, 포기 알림 띄우기), `ui/`(확인 창 `confirm_dialog`, 데몬 포기 알림 `daemon_notice`, 글 거르기 `display_text`, 키 창 기록 `window_focus`, 브라우저 쪽 시험 훅 `test_hooks`와 그 GN 인자 `test_hooks.gni`), `updater/`(Sparkle 업데이터: 실행 중에 앱의 `Sparkle.framework`를 읽고 앱 메뉴에 "업데이트 확인…"·"업데이트 채널"을 더한다. `--user-data-dir`로 띄운 인스턴스에서는 시작하지 않는다), `bookmarks/`(북마크 세트, 아래 "북마크 세트"), `browser_parts/`(부트스트랩 패치가 넣는 `MainParts`, 에이전트 프로필 표시·숨기기 `AgentProfiles`와 맥의 마지막 프로필 되돌리기, 로그인·비밀번호 기본값 `ProfileDefaults`), `common/`(에이전트 프로필 규칙 하나) |
| `branding/` | 로고 원본(`source/`), 아이콘(`mac/app.icns`, `mac/Assets.car`)과 웹 UI 로고(`webui/`), 그 생성 스크립트. 트리의 `//pegboard/branding/`으로 복사된다 |
| `scripts/` | 아래 스크립트와 `rebrand-strings.py`(제품 이름 문자열), 그 시험 `test_rebrand_strings.py` |

## 처음부터 빌드

```sh
browser/scripts/fetch.sh <src>      # depot_tools와 소스 받기(없으면), 태그로 맞추기, gclient sync -D
browser/scripts/apply.sh <src>      # 태그에서 pegboard-work 브랜치 만들기, //pegboard 복사, 패치 적용, 문자열 생성 커밋
browser/scripts/build.sh <src>      # gn gen + autoninja chrome → <src>/out/Pegboard/Pegboard.app
browser/scripts/package-dev.sh <src> <out>/Pegboard.app   # pegboard, agent-browser를 넣고 임시 서명
```

- 소스 받기는 30분 남짓(0단계 실측), 빈 상태 빌드는 `-j 8`로 2시간 반~3시간 걸린다(`docs/spike-findings.md` "3a 작업 7"). 디스크는 100GB 이상 비워 둔다. Xcode와 Metal 도구 모음이 있어야 한다.
- `build.sh`는 `nice`로, 동시 작업 8개로 돈다. 바꾸려면 `PEGBOARD_BUILD_JOBS=<n>`. 더 높이면 빌드 기계가 멈춘 적이 있다.
- `fetch.sh`는 이미 받은 트리에서 다시 받지 않는다. 태그가 없으면 그 태그만 받고, `pegboard-work`가 그 태그 위에 있으면 그대로 두고 `gclient sync`만 한다. 익명 요청 제한(HTTP 429) 때문에 `--jobs 4`로 돌고 실패하면 5분 뒤 다시 한다(6번까지).
- depot_tools는 `PATH`, `$DEPOT_TOOLS`, `~/depot_tools` 순으로 찾는다.
- `args.gn`은 개발·시험 빌드라 `pegboard_test_hooks = true`다(브라우저 쪽 시험 훅, `//pegboard/ui/test_hooks.gni`). 사람에게 줄 빌드는 이것을 켜지 않는다: 그러면 환경 변수로도 확인 창의 자동 답을 켤 수 없다.
- `args.gn`에는 `enable_nacl`이 없다. 이 버전에서는 효과가 없다고 `gn`이 경고한다. 대신 `disable_fieldtrial_testing_config = true`가 있다. 이것이 없으면 Chromium 이름의 빌드가 `testing/variations/fieldtrial_testing_config.json`의 실험을 켜고, 그중 `AperitifHelpers`의 도우미 프로세스가 샌드박스를 못 열고 죽어 네트워크가 안 된다(작업 7에서 겪음).

## 배포 빌드

`browser/scripts/build.sh <src> release`는 `args.release.gn`으로 `<src>/out/Release/Pegboard.app`을 만든다(둘째 인자가 없거나 `dev`면 지금처럼 `args.gn` → `out/Pegboard`). 산출 디렉터리가 따로라 개발 빌드와 배포 빌드가 둘 다 증분으로 남는다. 빈 상태는 약 2시간 28분이었고(3c 작업 3: 2시간 2분에 컴파일 오류로 멈춘 뒤 이어서 25분 27초) 산출물이 약 7 GB 더 든다. 도구 시간 제한에 끊기지 않게 `nohup browser/scripts/build.sh <src> release > <로그> 2>&1 &`로 떼어 돌리고 로그 끝의 `== built in …`을 본다. `PEGBOARD_BUILD_JOBS`는 8보다 크면 거부한다. 배포 빌드는 브라우저 쪽 시험 훅이 빠져 있어 `PEGBOARD_TEST_HOOKS`를 줘도 확인 창이 자동으로 답하지 않는다. `is_official_build`는 켜지 않는다(3c 설계 R3). `bash browser/scripts/test_release_args.sh`가 두 인자 파일의 차이와 공통 설정(React 화면을 켜는 줄 포함), 재생 화면이 그 줄을 따르는지를 확인한다.

### 릴리스 (`release.sh`)

배포 빌드를 서명·공증해 깃허브 릴리스와 appcast로 내는 것은 `browser/scripts/release.sh`다(3c 설계 4.1). 사람이 한 번 하는 일(공증 프로필, 업데이트 키, Pages, 키체인 허락)과 키 보관 규칙, 잘못 낸 canary 거두기는 [release/README.md](release/README.md).

```sh
browser/scripts/release.sh preflight            # 언제나 터미널에서 먼저(키체인 창에 답할 사람이 있게)
nohup browser/scripts/release.sh canary <N> > <로그> 2>&1 &   # preflight build package notarize dmg publish
browser/scripts/release.sh stable <N>           # 이미 canary로 낸 N을 stable로 올린다(promote)
```

- `preflight`는 `browser/webui`에서 `pnpm install --frozen-lockfile`과 `pnpm check`도 돌린다(커밋된 React 파일이 소스에서 나온 것인지). Node 24와 pnpm 10이 있어야 한다.
- `N`은 빌드 번호다. 보이는 버전 `<Chromium>-pb.<N>`, `CFBundleVersion` `<BUILD>.<PATCH>.<N>`. `preflight`가 appcast와 깃허브 릴리스의 가장 큰 `N`보다 큰지 본다. 같은 Chromium으로 다시 내면 `build`는 할 일 없이 끝난다(8초).
- 작업 디렉터리 `target/release-pegboard/<N>/`에 단계마다 `stages/<단계>.done`이 남는다. `PEGBOARD_RELEASE_FROM=<단계>`는 그 앞이 모두 끝났을 때 그 단계부터, `PEGBOARD_RELEASE_TO=<단계>`는 그 단계까지만 돈다. 같은 코드의 공증이 이미 `Accepted`면 다시 내지 않는다.
- 게시 전에 `PEGBOARD_RELEASE_FROM=publish release.sh canary <N> --dry-run`(또는 `stable <N> --dry-run`)으로 만들 릴리스와 푸시할 appcast를 본다. 아무것도 바꾸지 않는다.
- `publish`는 프리릴리스를 만들고 올린 자산을 공개 주소에서 다시 받아 SHA-256을 비교하고, `gh-pages`에 서명한 `appcast.xml`을 푸시한 뒤 Pages가 같은 바이트를 내보낼 때까지 기다린다. `stable`은 올린 자산이 canary 항목의 서명과 같은 바이트인지 본 뒤 그 항목의 채널 줄만 지워 다시 서명·푸시하고 릴리스를 정식·Latest로 바꾼다.
- 걸린 시간(3c 작업 14): `package` 35~38초, 공증 약 1분 40초~2분, DMG(공증 포함) 약 2분, `publish` 1분 30초 안팎(Pages 45초 포함), `stable` 1분. DMG 약 186 MiB, 앱 568 MB.
- 리허설(`--feed rehearsal`)은 리허설 피드와 리허설 키로 같은 일을 한다(3c 작업 13, `docs/plans/phase3c-notes/rehearsal.sh`).

## Chromium 판 따라가기 (3d)

Extended Stable(맥)을 따른다. 주 버전은 약 8주마다 4씩 뛰고(156 → 160), 그 사이에 거의 매주 패치 판이 나온다. 설계는 [3d 설계](../docs/plans/2026-12-02-phase3d-rebase-design.md) 5.2~5.6.

기기 설정은 `target/dev.env`(git이 무시한다. `KEY=값` 줄만 읽고 실행하지 않는다)나 환경 변수에 둔다.

| 키 | 뜻 |
|---|---|
| `PEGBOARD_SRC` | 주 트리(패치 판을 따라가고 배포 빌드가 나오는 트리). `release.sh`도 없으면 여기서 읽는다 |
| `PEGBOARD_REBASE_SRC` | 둘째 트리(주 버전을 옮길 때만. 처음이면 `run`이 만든다, 약 80 GB) |
| `PEGBOARD_TEST_HOST` | 시험 기기 SSH 대상(`사용자@호스트`, 호스트 키가 이미 알려져 있어야 한다) |
| `PEGBOARD_TEST_DIR` | 시험 기기의 체크아웃, 원격 홈 기준 상대 경로 |

```sh
browser/scripts/rebase.sh check                 # 새 판 조회와 빌드 없는 패치 미리 보기(몇 초). 아무것도 바꾸지 않는다
nohup browser/scripts/rebase.sh run <V> > <로그> 2>&1 &   # 트리 옮기기 → 패치 → 두 빌드 → 시험 기기 시험 → 보고서
browser/scripts/rebase.sh adopt <V>             # 패치를 브랜치 rebase/<V>에 되돌려 쓰고 커밋(푸시·게시 없음)
browser/scripts/rebase.sh schedule install      # 날마다 check(launchd). 불러오는 명령은 출력만 한다
browser/scripts/remote-test.sh <앱> [묶음 ...]  # 시험 기기 GUI 세션에서 포크 시험 묶음(browser/rebase/suites)
```

- `check`: `upstream.py`(VersionHistory와 chromiumdash, 두 출처가 같은 판만)로 판을 보고, 주 트리 git에 새 태그만 받아(작업 트리·HEAD·브랜치는 그대로) `target/rebase/<V>/` 아래 임시 인덱스에 패치를 차례로 얹는다. 결과는 `target/rebase/<V>/report.md`, `state.json`과 `target/rebase/latest.json`. 새 판, 충돌, 태그 커밋 불일치, 한쪽 출처에만 이틀 넘게 있는 판, 21일 넘게 그대로인 Extended, 피드 서명이 10일 넘음(→ `release.sh advisory`), 실패는 맥 알림(같은 글은 하루 한 번)으로 알린다. 빌드·서명·키체인·게시는 하지 않는다.
- `run <V>`: 단계 `preflight repo tree apply build-dev package-dev test build-release report`. 패치 판은 주 트리, 주 버전은 둘째 트리에서 돈다. 브랜치 `rebase/<V>`는 `target/rebase/<V>/repo`의 git worktree라 이 저장소의 작업 트리와 main은 바뀌지 않는다. 단계마다 `stages/<단계>.done`이 남고 `PEGBOARD_REBASE_FROM`/`PEGBOARD_REBASE_TO`로 이어 가거나 멈춘다. 충돌이면 멈추고 이어 가는 명령을 남긴다(풀기는 위 "패치 고치기"의 5와 같다). 트리 변경과 빌드는 `target/rebase/build.lock`을 잡는다(`release.sh` build와 `check`도 따른다): Chromium 빌드는 한 번에 하나다.
- `adopt <V>`: 트리가 V 위의 `pegboard-work`이고 생성 커밋이 맨 끝인지 본 뒤 `export.sh`로 패치를 되돌려 쓰고 커밋한다. 시험 결과가 없거나 실패가 있으면 크게 경고한다. 주 버전이면 `dev.env`의 두 트리를 바꾼다(옛 트리의 산출 디렉터리 지우기는 명령만 보인다). 그다음은 사람이: 브랜치 병합, `release.sh preflight`, `release.sh canary <N>`(승인 뒤 게시).
- 임시 패치(`patches/temporary`, 지금 `clipboard-mac-seqno.patch`, 157의 수정을 들여옴)는 적힌 조건(지금은 `>=157`)이 맞고 새 태그에 거꾸로 얹힐 때 `check`가 "지움"으로 판정하고 `run`의 `repo` 단계가 지운다.
- `browser/rebase/watch`: 패치가 기대는 업스트림 파일 목록. `check`가 두 태그 사이의 변화와 최소 macOS(`mac_min_system_version`)를 보고서에 적는다.
- 걸린 시간(3d 작업 2, 156.0.8078.109 → .129, 손으로): `fetch.sh` 55초, `apply.sh` 21초, 개발 빌드 1시간 39분, 배포 빌드 1시간 25분. 패치 판도 `chrome/VERSION`과 DEPS가 바뀌어 거의 빈 상태 빌드다. `check` 몇 초.

## 패치 고치기

0. `pegboard-work`의 마지막 커밋은 생성 커밋 `rebrand-strings (generated)`다(아래 "제품 이름 문자열"). 패치 커밋을 고치거나 더하기 전에 `git -C <src> reset --hard HEAD~1`로 빼 둔다. 다시 만드는 것은 4의 `apply.sh`다. `export.sh`와 `budget.sh`는 생성 커밋이 맨 끝이 아니면 거부한다.
1. `apply.sh`가 만든 `pegboard-work`에서 고친다. 커밋 제목은 패치 파일 이름이다(`branding.patch`). 기존 패치를 고칠 때는 `git commit --fixup <그 커밋>` 뒤 `git rebase -i --autosquash <태그>`로 합친다. 새 패치는 제목이 `<이름>.patch`인 새 커밋으로 만든다.
2. 새 소스는 `<src>/pegboard/`에 두고 제목이 `pegboard`인 첫 커밋에 합친다. 패치 커밋은 `pegboard/`를 건드리지 않는다.
3. `browser/scripts/export.sh <src>`가 커밋(생성 커밋은 빼고)을 `patches/`로 다시 쓰고 `series`를 커밋 순서로 갱신하며, `//pegboard`를 `browser/pegboard/`와 `browser/branding/`으로 되돌려 복사한다. 커밋하지 않은 변경이 있으면 거부한다.
4. 다시 적용해 확인: `PEGBOARD_APPLY_FORCE=1 browser/scripts/apply.sh <src>`(기존 `pegboard-work`를 태그에서 새로 만들고, 옛 것은 `pegboard-work-prev`로 남긴다).
5. 패치가 안 맞으면 `apply.sh`가 멈추고 남은 패치와 이어 가는 명령(`PEGBOARD_APPLY_FROM=<다음 패치>`)을 알려 준다. 고쳐 커밋한 뒤 그 명령으로 나머지를 얹고 `export.sh`로 되돌려 쓴다.

버전 올리기: `CHROMIUM_VERSION`을 바꾸고 `fetch.sh`, `PEGBOARD_APPLY_FORCE=1 apply.sh`. `--3way`가 쓰려면 패치의 원본 블롭(`index` 줄)이 트리에 있어야 하므로, 옛 태그도 받아 둔 트리(`--no-history`가 아닌, 또는 `git fetch origin refs/tags/<옛 태그>`)에서 한다.

`browser/scripts/budget.sh <src>`는 `//pegboard` 밖 업스트림 파일의 추가·삭제 줄 수 합계를 낸다(패치 예산). 손으로 쓴 패치(`patches:`)와 생성 커밋(`generated:`)을 따로 센다.

## 제품 이름 문자열

`scripts/rebrand-strings.py <src>`가 `chrome/app/chromium_strings.grd`(포함하는 `.grdp` 포함)와 `components/components_chromium_strings.grd`, 그 `<translations>`의 `.xtb` 번역에서 제품 이름 "Chromium"을 "Pegboard"로 바꾼다. `apply.sh`가 패치를 모두 얹은 뒤 돌려 커밋 `rebrand-strings (generated)`로 남긴다. 손으로 쓴 패치가 아니므로 `export.sh`는 뽑지 않는다.

- 번역은 영어 원문의 지문(grit 메시지 ID)으로 이어진다. 스크립트는 트리의 `tools/grit`으로 바꾸기 전후 ID를 계산해 `.xtb`의 `id`와 번역 본문을 같이 바꾼다. 끝에 grit의 `.xtb` 읽기로 다시 세어, 번역이 있던 메시지가 하나라도 번역을 잃으면(한국어 화면이 영어로 돌아가는 경우) 실패한다.
- 바꾸지 않는 것(스크립트 맨 위 `PROTECTED`, `EXCLUDED_MESSAGES`): "The Chromium Authors", ChromiumOS("Chromium OS"), 주소, 오픈 소스 고지의 Chromium 프로젝트 링크(`BEGIN_LINK_CHROMIUM`~`END_LINK_CHROMIUM`. "Pegboard is made possible by the Chromium open source project"). 링크는 자리표시자로 찾으므로 모든 언어에서 같다.
- 한국어는 받침에 맞춰 조사를 고친다("Chromium을" → "Pegboard를", 이/가, 은/는, 과/와, 으로/로).
- 다시 돌려도 바뀌는 것이 없다. 출력: 파일마다 바꾼 메시지 수, 제외한 수(바꾼 뒤 "Chromium"이 남은 메시지), 바꾼 ID 수, 언어마다 바꾼 번역 수.
- 시험: `python3 browser/scripts/test_rebrand_strings.py --src <src>`(작은 `.grd`/`.grdp`/`.xtb` 예제. 기대 ID는 손으로 쓴 결과 `.grd`를 grit이 읽어 낸다).
- 바꾼 문자열이 쓰이는 것: 설정의 "Pegboard 정보", 기본 브라우저·업데이트·프로필·로그인 문구, `chrome://version`의 고지, 오류 페이지 안내 등. 메뉴의 "Pegboard 종료" 같은 것은 3a의 `IDS_PRODUCT_NAME`에서 온다.

## 아이콘

파란 둥근 판에 구멍 여덟 개, 그 사이로 들어온 에이전트 커서. 원본은 `branding/source/`의 SVG이고 나머지는 모두 거기서 만든다. 모양과 색은 원본에서만 바꾼다: SVG를 갈아 끼우고 `branding/make-icons.sh`를 돌린 뒤 결과 파일(`mac/app.icns`, `mac/Assets.car`, `webui/`, `../extension/bridge/icons/`)을 커밋한다.

| 원본 | 쓰는 곳 |
|---|---|
| `app-icon.svg` | 32px보다 큰 자리(`IDR_PRODUCT_LOGO_SVG`, 확장 아이콘 48·128px) |
| `app-icon-macos.svg` | macOS 앱 아이콘(1024 중 824 판, 둘레는 투명) |
| `favicon.svg` | 32px 이하의 작은 그림(구멍 셋과 커서). 녹화 재생 화면(루프백)의 탭 아이콘은 이 파일을 그대로 쓴다 |
| `mark-small-current.svg` | 판 없는 작은 마크: 단색 벡터 아이콘, 어두운 도구 막대 로고(`#6B8BFF`), 새 탭 페이지의 탭 아이콘(`#141414`), `chrome://pegboard`의 탭 아이콘(이 파일 그대로. Chromium이 `chrome://` 페이지의 아이콘은 모양만 남기고 한 색으로 칠해서, 판이 있으면 네모가 된다) |
| `logo-light.svg`, `logo-dark.svg` | 이름이 든 로고(밝은·어두운 화면) |

- 그리는 순서: `vector-logos.py --flat`이 원본에서 `mask`와 `paint-order`를 같은 모양의 경로로 펴고, `icon.swift`가 AppKit으로 PNG를 그린다. AppKit은 `paint-order`를 무시해 커서가 작아지고 `mask`를 거칠게 그리므로 원본을 바로 그리지 않는다.
- `.icns`와 `Assets.car`에는 1x 16·32pt 칸을 넣지 않는다. `.icns`에 있으면 macOS 27이 아이콘을 줄여 회색 판 위에 얹는다. 없으면 큰 칸을 줄여 그린다. 레티나 16pt 칸은 작은 그림을 같은 여백 안에 넣은 것이다.
- 웹 UI 로고(3d 작업 1): `make-icons.sh`(웹 UI만은 `make-icons.sh webui`)가 Chromium 브랜딩의 제품 로고와 같은 경로·크기의 PNG를 `branding/webui/<트리 상대 경로>`에 만든다: `chrome/app/theme/default_{100,200}_percent/chromium/`의 `product_logo_32`(About 화면 `chrome://theme/current-channel-logo`), `product_logo_16`, `product_logo_name_22(_white)`와 `components/resources/default_{100,200}_percent/chromium/`의 `product_logo(_white)`(`chrome://version`, 밝은·어두운 화면), `favicon_product`, 그리고 `chrome/app/theme/default_{100,200}_percent/common/favicon_ntp.png`(새 탭 페이지의 탭 아이콘 `IDR_NTP_FAVICON`. Chrome과 Chromium이 같이 쓰는 단색 바퀴라 `common/`에 있다. 단색 Pegboard 마크로, 탭 배경과 대비가 낮으면 Chromium이 테마 색으로 다시 칠한다). `product_logo_name_22`는 폭 97px이 자리의 한계라 이름이 든 로고가 21px 높이로 들어간다(로고 규격의 최소는 24px). `apply.sh`가 `rebrand-strings.py` 뒤에 `scripts/copy-webui-logos.py`로 트리의 같은 경로 파일을 덮어써 생성 커밋에 넣는다. 트리에 그 경로가 없거나 픽셀 크기가 다르면 아무것도 복사하지 않고 실패한다(업스트림이 파일을 옮기면 알아챈다). 시험: `python3 browser/scripts/test_copy_webui_logos.py`.
- 벡터 로고(3d, 작업 1 뒤): `make-icons.sh`가 `branding/vector-logos.py`로 같은 `webui/` 아래에 SVG와 벡터 아이콘(`.icon`)도 만든다. WebUI 도구 막대(설정, 방문 기록, 다운로드, 확장 프로그램)의 어두운 화면 로고 `ui/webui/resources/images/chrome_logo_dark.svg`(밝은 화면은 위의 `current-channel-logo` PNG), `IDR_PRODUCT_LOGO_SVG`와 그 애니메이션(시작 소개, 프로필 선택, 검색 엔진 선택, 기본 브라우저 화면. 애니메이션은 멈춘 로고), 제품 벡터 아이콘(`components/vector_icons/chromium/product(_refresh).icon`, `components/omnibox/.../chrome_product.icon`·`product_chrome_refresh_old.icon`·`product_old.icon`, `chrome/app/vector_icons/chrome_product.icon`, `ui/message_center/.../chrome_product.icon`·`product_old.icon`: chrome:// 페이지 주소창 아이콘, 앱 메뉴의 "기본 브라우저로 설정", 정보 표시줄, 토스트, 알림 머리, 권한 창). 단색 아이콘은 작은 마크다(호출한 쪽의 색으로 그린다). 색 아이콘 `product_refresh.icon`은 형식에 그라데이션이 없어 판을 기본색 `#3E63DD` 하나로 칠한다. `copy-webui-logos.py`는 SVG는 같은 viewBox, 벡터 아이콘은 같은 CANVAS_DIMENSIONS 목록일 때만 복사한다. 손 패치 0줄. 시험: `e2e_branding`의 `vector_logos_are_pegboards`.
- 버전 표시(3d 작업 1, `pegboard-version-ui.patch`): About 화면과 `chrome://version`은 앱 `Info.plist`의 `PegboardVersion`(`release.sh`가 넣는다)이 `<네 숫자>-pb.<숫자>` 꼴이면 그 값과 "공식 빌드"를, 없거나 꼴이 다르면 Chromium 판과 "개발자 빌드"를 보인다(`//pegboard/common/product_version`). 개발 빌드(`package-dev.sh`)에는 그 키가 없다. `version_info`와 사용자 에이전트는 그대로다. 

## 구버전 경고 (3d)

`//pegboard/updater/outdated_watch`가 업데이터와 함께 선다(업데이터가 서지 않으면 없음). 판정 값은 `Info.plist`의 `PegboardUpdateStatus`, 사용자 데이터 디렉터리의 `Pegboard Update Status` 파일(저장한 상태와 닫은 시각), 그리고 Sparkle이 서명을 확인한(`signingValidationStatus` Succeeded) appcast의 `pegboard:status`뿐이다. 더 늦게 서명된 상태만 받는다. 내 Chromium보다 새 업스트림 판이 14일 넘게 빠져 있으면 "늦음", 상태가 21일 넘으면 "오래됨"으로 사람 창에 알림(`ui/outdated_notice`, 데몬 알림과 같은 창)을 띄우고, 닫으면 24시간 띄우지 않는다. 시험: `PEGBOARD_TEST_APP=<Sparkle 넣은 앱> cargo test -p pegboard-core --test e2e_outdated -- --ignored --test-threads=1`.

## 북마크 세트 (3-2)

사람 프로필의 북마크바가 보여 줄 폴더를 고른다. 설계는 [3-2 설계](../docs/plans/2026-12-03-phase3-2-bookmark-profiles-design.md). 세트는 "기타 북마크/북마크 세트"(고정 UUID `31a36e41-9c43-4ed9-8cc0-03df17ddcb53`) 바로 아래 폴더이고, 선택은 프로필 설정 `pegboard.bookmark_sets.selected`(세트 UUID, 빈 값이 기본, 동기화 안 함)다.

| 자리 | 하는 일 |
|---|---|
| `pegboard/bookmarks/sets_model` | 세트 규칙: 묶음 찾기(UUID로), 목록, 해석(묶음 바로 아래 폴더만), 이름 규칙, 만들기·이름 바꾸기·삭제, 새 북마크 위치 |
| `pegboard/bookmarks/bookmark_sets` | 프로필마다 서비스(`BookmarkSets`, 에이전트·게스트·시스템 프로필에는 없음, 시크릿은 원래 프로필의 것), 설정 등록, 별표의 저장 위치 제안자, 보일 폴더가 바뀔 때의 알림(보이는 세트가 지워지기 **전**) |
| `pegboard/bookmarks/bar_hooks`, `set_selector`, `set_dialogs` | 패치가 부르는 `BarFolder`·`BarNodeId`·`LayoutBookmarkSetSelector`, 막대 왼쪽의 선택기(서비스 관찰자: 막대를 `BookmarkAllUserNodesRemoved()`로 다시 그림)와 메뉴, 이름·삭제 창 |
| `pegboard/bookmarks/test_commands` | 시험 훅(시험 훅 빌드에만): `PEGBOARD_TEST_BOOKMARK_COMMANDS=<파일>`의 새 줄(JSON 명령)을 200ms마다 실행하고 `PEGBOARD_TEST_BOOKMARK_LOG`에 결과와 상태를 쓴다 |
| `patches/pegboard-bookmark-sets.patch` | `bookmark_bar_view.cc` 17자리 + `Layout` 한 줄 + 넘침 시작 번호를 보이는 폴더의 메뉴에만, `bookmark_menu_delegate.cc` 두 자리(막대에서 연 메뉴의 닫기 판정), `bookmark_context_menu_controller.cc` 한 자리(보이는 세트를 고정 폴더처럼: 막대 배경 메뉴에 세트의 이름 바꾸기·잘라내기·복사·삭제 없음), `BUILD.gn` 둘. 세트가 보이지 않으면 모든 자리가 업스트림 식과 같은 값 |

- 시험: `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<앱> cargo test -p pegboard-core --test e2e_bookmark_sets -- --ignored --test-threads=1`(GUI 세션, 50개, 약 2분). `fork-core` 묶음에 들어 있다.
- 보이는 세트를 북마크 관리자에서 묶음 밖으로 옮기면 기본이 보이지만 설정의 UUID는 남는다: 다시 묶음 안으로 옮기면 그 세트가 다시 보인다. 지울 때와 기본을 고를 때만 설정을 비운다(`ClearPref`).
- 업스트림 그대로 둔 것: 앱 메뉴·맥 메뉴 막대의 "북마크", 사이드 패널(그 "북마크바에 추가/삭제" 포함), 북마크 관리자, 주소창 제안. 세트는 거기서 폴더로 보인다.
- 리베이스 때 볼 것: `rebase.sh check` 보고서의 "Bookmark bar sites left"(패치를 얹은 막대 파일에 남은 `BookmarkBarFolder()`·`kBookmarkBarNode`·`BOOKMARK_BAR` 자리 수, 0이어야 한다)와 `rebase/watch`의 북마크 파일들. `BookmarkAllUserNodesRemoved()`의 뜻이 바뀌면 선택기의 갱신을 다시 본다. 159에서는 `ShowFolderMenuForFolder`가 `ShowFolderMenu(mojom::NodeId)`로 합쳐져 패치가 한 자리 충돌한다(spike-findings "3-2 작업 5").

## Pegboard 화면 `chrome://pegboard` (3-3)

브라우저 안의 Pegboard 화면. 설계는 [3-3 설계](../docs/plans/2026-12-04-phase3-3-builtin-ui-design.md). 데이터는 파이프 위 `Pegboard` 도메인의 역방향 요청으로만 오간다: 페이지 → `chrome.send` → `UiBroker` → 주인 세션에 `Pegboard.uiRequest` 이벤트 → 데몬의 `ui` 모듈 → `Pegboard.uiRespond` → 페이지. 바뀜 알림은 `Pegboard.uiNotify`, 화면 열기는 `Pegboard.openUi`(주인 세션만).

| 자리 | 하는 일 |
|---|---|
| `pegboard/webui/pegboard_ui_config`, `pegboard_ui` | 호스트 `pegboard`를 `MainParts::PreProfileInit`에서 등록(업스트림 0줄). WebUI는 사람의 일반 프로필에서만 켜진다. 데이터 소스(`URLDataSource`)는 넣어 둔 리소스(`embed_resources.py`, grit 없음)와 `frame/<녹화>/<탭>/<번호>.jpg`(꼴이 맞고, 요청한 화면(`wc_getter`)이 있고 캡처 중이 아닐 때만 그 화면의 요청으로 데몬에 묻는다), 자기 CSP(Trusted Types, `connect-src 'none'`, `frame-ancestors 'none'`)와 `Cross-Origin-Resource-Policy: same-origin` |
| `pegboard/webui/pegboard_ui_methods.h` | 페이지가 부를 수 있는 메서드 12개와 바꾸는 것 표시(★). 데몬의 `ui::METHODS`와 같아야 한다(시험 `method_lists_match`) |
| `pegboard/webui/ui_handler` | 메서드 목록 밖 거부, ★는 그 프레임의 사용자 활성화를 소비해야 나감, 탭이 앞으로 오거나 창이 활성화되거나 문서가 뜬 뒤 1초는 거부(`too_soon`, 100ms마다와 클릭 때 탭을 본다), 캡처 중에는 읽기 거부(`being_captured`, 페이지에 `pegboard-capture`), `showSession`(에이전트 탭만 앞으로), `copy`(4 KiB까지, 제어·서식·안 보이는 글자 없이, 클릭 필요) |
| `pegboard/webui/ui_broker` | 요청 번호, 크기(64 KiB / 32 MiB / 프레임 8 MiB)·개수(페이지 16, 전체 64)·시간(15초, `recordings.get` 30초) 한도, 주인이 떠나면 기다리던 요청 실패와 페이지의 연결 표시 |
| `pegboard/webui/open_ui`, `menu_mac.mm` | `openUi`와 앱 메뉴 "Pegboard 열기": 사람 창(없으면 새로)에 열고 같은 경로의 탭을 다시 쓴다. 경로는 ``, `recordings`, `recordings/r_…`, `confirmations`, `settings`만 |
| `pegboard/webui/resources/` | `index.html`, `app.js`, `app.css`, `replay_view.js`(재생 보기 ES 모듈)와 `tokens.css`(색). 순정 모드의 루프백 재생 페이지도 뒤의 두 파일을 그대로 쓴다 |
| `pegboard/webui/react_ui.gni`, `resources/react/` | React 화면. `args.gn` 과 `args.release.gn` 의 `pegboard_react_ui = true` 가 켠다(`react_ui.gni` 의 기본은 `false`). 그러면 화면을 `resources/react/` 의 파일이 그린다. 루프백 재생 화면은 cargo feature `react-replay` 가 켜는데, `package-dev.sh` 와 `release.sh` 가 앱의 인자를 읽어(`lib.sh` 의 `cli_features_for`) 앱과 같은 쪽으로 빌드한다. 옛 화면으로 돌아가려면 두 줄을 `false` 로 바꾸고 다시 빌드한다. `react/` 의 파일은 `browser/webui/` 에서 묶은 것이라 직접 고치지 않는다(`browser/webui/README.md`). 시험: `python3 browser/scripts/test_webui_react.py` |
| `pegboard/webui/test_commands` | 시험 훅(시험 훅 빌드에만): `PEGBOARD_TEST_UI_COMMANDS=<파일>`의 명령(`open`, `eval`, `tabs`, `state`, `menu`)을 실행하고 `PEGBOARD_TEST_UI_LOG`에 쓴다 |
| `patches/pegboard-ui.patch` | 확장 프로그램이 이 페이지를 열지(`ExtensionTabUtil::PrepareURLForNavigation`) 찍지(`ChromeExtensionsClient::IsCapturableURL`) 못하게, `chrome://feedback`과 같은 자리에 한 줄씩. 업스트림 2파일 6줄 |

- 시험: `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<앱> cargo test -p pegboard-core --test e2e_webui -- --ignored --test-threads=1`(GUI 세션, 41개, 약 2분, 시험이 파이프 주인이 되어 데몬을 흉내 낸다). 묶음 `webui`, `fork-core`에 들어 있다. 확장 프로그램 시험은 `crates/pegboard-core/tests/fixtures/ui-probe-extension`을 쓴다.
- 색은 `tokens.css`에서만 정한다. 강조색은 로고 색(밝은 화면 `#3E63DD`, 어두운 화면 `#6B8BFF`)이고, 강조색으로 쓰는 글자는 같은 색조에서 밝기만 옮긴 `--accent-text`다. 값을 바꾸면 `python3 browser/scripts/test_webui_colors.py`로 대비(글자 4.5:1, 단추 테두리와 초점 3:1)를 확인한다. 두 화면의 재생 보기 규칙이 같은지도 이 시험이 본다. 확인 창과 요청 카드의 문장, 데몬과 웹 화면의 권한 이름이 같은지는 `python3 browser/scripts/test_webui_words.py`가 본다. 문구를 고치면 함께 돌린다.
- 리베이스 때 볼 것: `rebase.sh check` 보고서의 "chrome://pegboard host upstream" 줄(업스트림에 같은 이름의 WebUI가 생기면 시작 때 `CHECK`로 죽는다)와 `rebase/watch`의 WebUI·CSP·확장·사용자 활성화 파일.
- 사이드 패널은 없다(spike-findings "3-3 작업 10").

## 3b의 브라우저 화면

업스트림 파일은 고치지 않았다(손 패치 3a와 같음). 모두 `//pegboard` 안에서 Chromium의 기존 기능으로 건다.

- 확인 창(`ui/confirm_dialog`): 데몬이 `Pegboard.requestConfirmation`으로 띄우는 에이전트 창의 자식 창. 비활성으로 띄우고(맥의 시트는 키 창을 가져가서 쓰지 않는다) 답은 `Pegboard.confirmationAnswered`로 주인 세션에만 간다. 규칙은 [3b 설계](../docs/plans/2026-11-25-phase3b-browser-ui-design.md) 4.5.
- 에이전트 창 표시와 숨기기(`browser_parts/agent_profiles`): 브라우저가 시작할 때부터 에이전트 프로필에 테마 색과 창 제목을 걸고 프로필 목록에서 생략한다. 업스트림 기능의 이름(`SetIsOmitted`, `SetUserColorAndBrowserColorVariant`, `SetWindowUserTitle`, `browser.profile_picker_availability_on_startup`)은 버전을 올릴 때 다시 본다.
- 로그인·비밀번호 기본값(`browser_parts/profile_defaults`): 설정 등록 때 기본값을 바꾼다. 설정 이름이 사라지면 시작에서 `CHECK`로 멈춘다(버전을 올릴 때 알아챈다).
- 시험 훅은 `args.gn`의 `pegboard_test_hooks = true`인 빌드에만 있다(위 "처음부터 빌드").

## 확인

- 이름·번들 ID: `defaults read <앱>/Contents/Info CFBundleIdentifier` → `app.pegboard.browser`, `CFBundleName` → `Pegboard`.
- 기본 사용자 데이터: `~/Library/Application Support/Pegboard`.
- 파이프 위 CDP: `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<앱> cargo test -p pegboard-core --test e2e_link -- --ignored --test-threads=1`.
- 부트스트랩(앱이 데몬을 띄우고 파이프를 넘긴다, F8 재시작): `package-dev.sh`로 만든 앱으로 GUI 세션에서 `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_APP=<앱> cargo test -p pegboard-core --test e2e_bootstrap -- --ignored --test-threads=1`. `--pegboard-no-daemon`을 주거나 `--remote-debugging-pipe`로 켜면 앱은 데몬을 띄우지 않는다.
- 업데이터: `PEGBOARD_DEV_SPARKLE=1 package-dev.sh`로 Sparkle을 넣은 앱으로 GUI 세션에서 `PEGBOARD_TEST_APP=<앱> cargo test -p pegboard-core --test e2e_updater -- --ignored --test-threads=1`. 시험은 앱의 APFS 사본에 배포 `Info.plist`의 Sparkle 키(피드는 `https://pegboard.invalid/appcast.xml`)를 넣고, 사용자 기본값 `app.pegboard.browser`를 시작 전에 저장했다가 끝에 되돌린다.
- 기본 사용자 데이터 디렉터리는 `--user-data-dir`를 줘도 생긴다. 안에는 `Crashpad/`만 있다: 업스트림이 충돌 보고 위치(`DIR_CRASH_DUMPS`)를 기본 사용자 데이터 디렉터리 아래로 정한다.
- 키체인 항목은 `Pegboard Safe Storage`, 계정 `Pegboard`다(`pegboard-keychain-name.patch`. 업스트림은 Chromium 이름 빌드끼리 같은 `Chromium Safe Storage`를 쓴다). 브라우저가 켜질 때 항목이 없으면 묻지 않고 만들고, 다른 서명의 앱이 만든 항목을 처음 읽을 때 묻는다. 답할 때까지 모든 HTTP 요청이 멈춘다. 사람이 없는 시험은 `--use-mock-keychain`을 준다.
