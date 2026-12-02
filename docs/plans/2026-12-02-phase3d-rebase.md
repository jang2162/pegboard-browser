# 3d단계: 유지 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 배포 빌드가 자기 판(`<Chromium>-pb.<N> (공식 빌드)`)과 Pegboard 로고를 보이고, 개발 기기의 `rebase.sh`가 새 Extended Stable 판을 날마다 찾아 패치를 미리 얹어 보고 명령 하나로 트리 옮기기·두 빌드·시험 기기 시험·보고서를 돌리며, 156 최신 판과 160으로 실제로 옮겨 canary로 내고(게시는 사용자 승인 뒤), 설치된 앱이 서명된 appcast의 업스트림 정보로 보안 수정이 늦거나 업데이트 정보가 오래되면 사람 창에 알린다.

**Architecture:** 조회(`upstream.py`)와 미리 보기(`rebase.sh check`)는 키와 게시에 닿지 않는 자동 단계이고 launchd가 날마다 돌린다. 빌드·시험은 단계로 나뉜 `rebase.sh run`(3c `release.sh`와 같은 끝 표시·다시 하기)이 저장소의 별도 worktree와 Chromium 트리(패치 판은 주 트리, 주 버전은 둘째 트리)에서 기존 `fetch/apply/build/package-dev/export/budget.sh`를 차례로 부른다. 시험은 `remote-test.sh`가 시험 기기의 GUI 세션 터미널로 돌린다. 경고 데이터는 appcast 항목의 `pegboard:status`(피드 EdDSA 서명 안)이고, 브라우저는 Sparkle이 확인한 appcast에서 읽어 `//pegboard`의 판정기와 3b 알림 꼴의 창으로 보인다(업스트림 줄 0). 버전 표시만 `version_ui.cc` 패치(10줄 이하)이고 로고는 생성 커밋이다.

**Tech Stack:** bash, Python 3 표준 라이브러리(`urllib.request`, `json`, `xml.etree`), launchd, `git`(임시 인덱스 `git apply --cached --3way`), Chromium Extended Stable `156.0.8078.109` → 156 최신 패치 판 → 160(C++, Objective-C++, GN/ninja), Sparkle 2.10.1, 3c의 `release.sh`/`appcast.py`, SSH·rsync(시험 기기).

**Spec:** [2026-12-02-phase3d-rebase-design.md](./2026-12-02-phase3d-rebase-design.md). 앞 문서: [3c 설계](./2026-11-26-phase3c-release-design.md)와 [3c 계획](./2026-11-26-phase3c-release.md), [3b 설계](./2026-11-25-phase3b-browser-ui-design.md), [browser/README.md](../../browser/README.md), [browser/release/README.md](../../browser/release/README.md).

## Global Constraints

- 설계 2절의 실패 조건이 하나라도 생기면 그 작업은 끝난 것이 아니다: 자동 단계가 빌드·서명·키체인·게시를 한다, 승인 없이 게시된다, 네트워크 값이 검사 없이 명령에 들어간다, 태그 커밋이 공개 목록과 다른데 빌드한다, `-j 8` 초과나 빌드 둘이 동시, 주 버전 리베이스가 주 트리를 망가뜨린다, 임시 패치를 일찍 지운다, 1~3c의 보장이 약해진다, 경고가 서명 밖 값으로 판정하거나 되풀이로 꺼지거나 에이전트가 건드리거나 초점을 가져간다, 버전 표시가 개발·배포를 바꿔 보인다, 비밀·이름·경로·시험 기기 주소가 저장소에 들어간다.
- 3c 계획 Global Constraints의 보장 목록을 약하게 만들지 않는다(확인 창 규칙, 시험 훅은 `pegboard_test_hooks` 빌드에만, 배포 빌드의 데몬에 `PEGBOARD_TEST_*` 없음, 업데이트 검증 키와 `Info.plist` 표, 키체인 항목 `Pegboard Safe Storage`, 사람 프로필에 아무것도 걸지 않기, 프록시·요청 가드).
- **게시는 언제나 사용자 승인 뒤.** 깃허브 릴리스, `gh-pages` 푸시(`advisory` 포함), stable 올리기는 컨트롤러가 `--dry-run` 출력과 보고서 요약을 사용자에게 보이고, 사용자가 그 게시를 허락한 뒤에만 한다. 허락은 한 게시에 하나다(설계 7절 3의 답이 오기 전까지 `advisory`도 같다). 키체인 창, 공증 프로필, launchd 불러오기, 알림 허용은 사용자가 한다.
- **저장소에 쓰지 않는 것**: 서명 ID 이름, 팀 ID, 깃허브 소유자, Apple ID, 비밀 키, 홈 디렉터리 경로, 사용자·기기 이름, 시험 기기의 SSH 대상과 디렉터리, Chromium 트리의 실제 경로. 기기 값은 `target/dev.env`(깃이 무시함, D13)와 환경 변수로만. 문서에는 "개발 기기", "시험 기기", "주 트리", "둘째 트리"로 쓴다.
- **빌드는 언제나 `-j 8`**(`build.sh` 경유, `nice`), 개발 기기에서 Chromium 빌드는 한 번에 하나(`target/rebase/build.lock`), 도구 시간 제한에 끊기지 않게 `nohup … &`로 떼어 돌리고 로그와 끝 표시를 본다. 빈 상태 빌드는 개발·배포 각 약 2시간 30분이다.
- **Chromium 작업**은 개발 기기의 트리에서 `browser/scripts/{fetch,apply,export,build,package-dev,budget}.sh`로 한다. 패치 커밋을 고치기 전에 맨 끝의 생성 커밋을 빼고, 다시 만드는 것은 `apply.sh`다(`browser/README.md` "패치 고치기"). 바꾼 `//pegboard`는 `out/Pegboard`와 `out/Release` 둘 다 증분 빌드한다.
- **개발 기기에서 브라우저를 켜지 않는다**(3c 작업 14의 업데이트 왕복처럼 사용자가 고른 경우만 예외). 실제 브라우저 시험은 시험 기기의 GUI 세션에서: GUI 세션의 터미널 앱이 명령 파일을 실행하게 하고(작업 7부터는 `remote-test.sh`), 화면 잠금 풀림(잠겨 있으면 사용자에게 부탁), 원격 데스크톱 연결 끊음, 남은 Pegboard 인스턴스 끔, 클립보드에 서식 없는 글, `--test-threads=1`, 끝나면 남은 agent-browser 프로세스 정리. 개발 빌드를 띄우는 시험은 언제나 `--use-mock-keychain`, 임시 `PEGBOARD_HOME`.
- **Rust·파이썬·셸 작업의 구현 에이전트**는 코드, 브라우저 없는 시험(`cargo test --workspace`, `python3 browser/scripts/test_*.py`, `bash browser/scripts/test_*.sh`), `cargo fmt --check`, `cargo clippy --workspace --tests -- -D warnings`, `shellcheck browser/scripts/*.sh scripts/*.sh`까지 하고, 보고서에 시험 기기에서 돌릴 명령과 기대 결과, 새 실제 시험마다 변형 하나를 적는다.
- 모든 C++ 변경에는 변형 확인("이 줄을 이렇게 바꾸면 시험 X가 실패한다")을 적고 컨트롤러가 빌드해 확인한다. 작업 5, 9, 10은 구현 검토와 따로 **보안 검토자**가 본다.
- 네트워크에서 받은 값은 `upstream.py`가 꼴을 검사한 뒤에만 쓴다(판 `^\d{1,4}(\.\d{1,6}){3}$`, 커밋 `^[0-9a-f]{40}$`, ISO 시각). 셸은 그 값을 언제나 따옴표로 넘기고 `eval`하지 않는다.
- 업스트림 손 패치: 3c 끝 18개 파일, 129줄. 3d 증가 10줄 이하(작업 1). 160에서 `clipboard-mac-seqno.patch`(45줄)를 지운다. 패치마다 `budget.sh` 값을 보고서에 적는다.
- 문서는 한국어. 커밋 메시지는 영어, 끝에 `Co-Authored-By: <구현한 모델 이름> <noreply@anthropic.com>`. 푸시와 main 병합은 컨트롤러가 한다.

## Review Focus

설계가 암시하지만 시험이 놓치기 쉬운 것. 각 줄의 시험은 괄호 안 작업에 넣었다.

1. **자동 단계가 키나 게시에 닿는다.** `check`가 `codesign`, `security`, `sign_update`, `gh release`, `git push`, `build.sh`를 한 번도 부르지 않는다. launchd plist의 `PATH`와 명령이 `check`뿐이다(작업 5 `check_never_signs_builds_or_publishes`, 작업 8 `plist_runs_only_check`).
2. **네트워크 값이 명령이 된다.** 판에 `;`, 공백, `..`, `refs/` 같은 것이 섞인 응답, 두 출처가 다른 응답, 태그 커밋이 다른 응답에서 아무것도 받거나 빌드하지 않는다(작업 4 `rejects_malformed_versions`, `sources_must_agree`, 작업 5 `tag_commit_mismatch_stops`).
3. **임시 패치를 일찍 지운다.** 조건(`>=157`)은 맞지만 업스트림이 그 변경을 갖지 않은 태그에서는 지우지 않는다(작업 5 `temporary_patch_kept_without_the_upstream_change`).
4. **리베이스 뒤 보장이 약해진다.** 포크 시험 전체와 `e2e_release`가 새 판에서 통과하고, `profile_defaults`의 설정 이름 `CHECK`, 서명 부품 목록(`parts.py` 차이), 키체인 이름, 업데이터 메뉴가 그대로다(작업 2, 12).
5. **경고가 틀리거나 꺼진다.** 최신 판에는 없음, `W`일 전에는 없음, 옛 `signedAt` 피드가 저장한 상태를 되돌리지 못함, 서명 뒤 고친 피드의 상태는 저장되지 않음, 에이전트 창에는 뜨지 않음, 초점을 가져가지 않음(작업 10).
6. **버전 표시가 섞인다.** `PegboardVersion` 없는 개발 앱은 "개발자 빌드"와 `-pb` 없음, 있는 사본은 `-pb.<N>`과 "공식 빌드", 사용자 에이전트는 둘 다 같다(작업 1).
7. **주 트리를 잃는다.** 주 버전은 둘째 트리에서만, 패치 판 실패 때 되돌리는 명령이 보고서에 있고 실제로 된다(작업 2에서 한 번 잰다, 작업 6 `major_uses_the_second_tree`).

## 파일 구조

| 파일 | 할 일 | 작업 |
|---|---|---|
| `browser/pegboard/common/product_version.{h,cc}`, `product_version_mac.mm`, `common/BUILD.gn` | `Info.plist`의 `PegboardVersion` 읽기 | 1 |
| `browser/patches/pegboard-version-ui.patch`, `patches/series` | `version_ui.cc`의 판·공식 여부 네 자리 | 1 |
| `browser/branding/make-icons.sh`, `browser/branding/webui/…`, `browser/scripts/apply.sh` | 웹 UI 로고 만들기와 생성 커밋에 복사 | 1 |
| `crates/pegboard-core/tests/e2e_branding.rs` | 버전 표시, 로고 자원 | 1 |
| `browser/CHROMIUM_VERSION`, `browser/patches/*`(필요하면) | 156 최신 판, 160 | 2, 11, 12 |
| `browser/scripts/upstream.py`, `browser/scripts/test_upstream.py`, `browser/scripts/fixtures/upstream/` | 판 조회와 맞추기, 피드 상태 값 | 4 |
| `browser/scripts/rebase.sh`, `browser/scripts/test_rebase.sh`, `browser/patches/temporary`, `browser/rebase/{watch,suites}` | `check`, `run`, `adopt`, `schedule` | 5, 6, 8 |
| `browser/scripts/lib.sh` | `target/dev.env` 읽기, 빌드 잠금 | 6 |
| `browser/scripts/remote-test.sh`, `browser/scripts/test_remote_test.sh` | 시험 기기 실행 | 7 |
| `browser/rebase/app.pegboard.rebase-check.plist.in` | launchd 틀 | 8 |
| `browser/scripts/appcast.py`, `test_appcast.py`, `release.sh`, `test_release.sh` | 피드 상태, `advisory`, `Info.plist` 기준값, `dev.env` | 9 |
| `browser/pegboard/updater/{update_status.h,update_status.cc,updater_mac.mm,updater.h,BUILD.gn}`, `browser/pegboard/ui/{outdated_notice.h,outdated_notice.cc,BUILD.gn}`, `ui/test_hooks.*` | 판정, 피드 상태 받기, 알림 창 | 10 |
| `crates/pegboard-core/tests/e2e_outdated.rs` | 경고 시험 | 10 |
| `docs/…`, `browser/README.md`, `browser/release/README.md` | 결과, 리베이스 절차 | 13 |

## 예산 한눈에

| 작업 | 예산(일, 사람·에이전트 시간) | 기계 시간과 기다림 |
|---|---|---|
| 1 버전 표시와 로고 | 0.5 | 증분 빌드 두 번(각 5분 안팎), 시험 기기 30분 |
| 2 156 최신 판, 손으로 | 0.5 | 동기화 + 두 빌드 [미확인, 잰다], 시험 1~1.5시간 |
| 3 canary 4 | 0.5 | `release.sh` 약 10분 + 사용자 승인 |
| 4 `upstream.py` | 0.5 | 없음 |
| 5 `check` | 1 | 없음 |
| 6 `run`, `adopt` | 1 | 없음(가짜 도구) |
| 7 `remote-test.sh` | 1 | 시험 기기 한 바퀴 1~1.5시간 |
| 8 launchd | 0.5 | 사용자 등록 |
| 9 피드 상태, `advisory` | 1 | 없음 |
| 10 구버전 경고 | 1.5 | 증분 빌드, 시험 기기, 리허설 0.5 |
| 11 자동화 실전(156 패치 판, 있으면) | 0.5 | 동기화 + 두 빌드 + 시험, 사용자 승인 |
| 12 160 예행연습 | 2~3 | 받기 0.5~1시간 + 빈 상태 빌드 둘 약 5시간 + 시험 + 사용자 승인. 160이 Extended에 오기를 기다림 |
| 13 문서 | 0.5 | 없음 |
| 합계 | 약 11~12일 | 160의 날짜와 사용자 승인에 따라 달력은 더 길다 |

---

### Task 1: 버전 표시와 로고 (C++, 156.0.8078.109 트리)

**Files:**
- Create: `browser/pegboard/common/product_version.h`, `product_version.cc`(맥 아닌 곳: 언제나 없음), `product_version_mac.mm`, `browser/patches/pegboard-version-ui.patch`, `browser/branding/webui/…`(생성한 PNG)
- Modify: `browser/pegboard/common/BUILD.gn`, `browser/patches/series`, `browser/branding/make-icons.sh`, `browser/scripts/apply.sh`, `browser/scripts/test_rebrand_strings.py`(복사 함수 시험) 또는 새 `test_apply.sh`, `crates/pegboard-core/tests/e2e_branding.rs`

**Interfaces:**
- Produces:

```cpp
namespace pegboard {
// The release version ("156.0.8078.109-pb.4") from the main bundle's Info.plist
// PegboardVersion (written by release.sh), when it has that form; nullopt otherwise
// (development builds, non-mac). Read once.
std::optional<std::string> ReleaseVersion();
// version_ui's two spots: the version to show and whether to say "Official Build".
std::string VersionForUi();      // ReleaseVersion() or version_info::GetVersionNumber()
bool IsOfficialForUi();          // ReleaseVersion().has_value() || version_info::IsOfficialBuild()
}  // namespace pegboard
```

- 패치: `chrome/browser/ui/webui/version/version_ui.cc`의 `AddVersionDetailStrings`(`kOfficial`, `kVersion`)와 `GetAnnotatedVersionStringForUi`의 `GetVersionNumber()`·`IsOfficialBuild()` 네 자리를 위 두 함수로, `#include` 한 줄, 그 파일이 속한 타깃에 `//pegboard/common` 의존 한 줄. **10줄 이하**. 넘으면 멈추고 보고한다.
- 로고: `make-icons.sh`가 `chrome/app/theme/theme_resources.grd`의 Chromium 브랜딩 `product_logo_*` 중 웹 UI가 쓰는 것(최소 `IDR_PRODUCT_LOGO_32`의 100%·200% 파일)을 같은 크기로 `browser/branding/webui/<트리 상대 경로>`에 만든다. `apply.sh`는 `rebrand-strings.py` 뒤, 생성 커밋 전에 그 디렉터리의 파일을 트리의 같은 경로에 복사한다. 트리에 그 경로가 없거나 크기(픽셀)가 다르면 실패한다.

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
// e2e_branding.rs (포크, 시험 훅 빌드, 시험 기기)
#[tokio::test] #[ignore] async fn dev_build_says_developer_build()       // chrome://version과 chrome://settings/help(--lang=ko): "(개발자 빌드)", "-pb." 없음
#[tokio::test] #[ignore] async fn release_plist_shows_the_release_version() // 앱의 APFS 사본 Info.plist에 PegboardVersion=156.0.8078.109-pb.99, 임시 서명 → 두 화면에 "156.0.8078.109-pb.99"와 "(공식 빌드)"; --lang=en-US면 "(Official Build)"
#[tokio::test] #[ignore] async fn a_malformed_plist_version_is_ignored()  // PegboardVersion="evil<b>" → 개발자 빌드 표시 그대로
#[tokio::test] #[ignore] async fn user_agent_is_unchanged()               // 두 앱의 navigator.userAgent가 같고 "-pb"가 없다
#[tokio::test] #[ignore] async fn about_logo_is_pegboards()               // chrome://settings/help의 로고 img를 캔버스에 그린 픽셀 해시 == browser/branding/webui의 그 PNG를 같은 크기로 그린 해시(시험이 두 그림을 같은 페이지에서 그린다)
```

`test_apply.sh`(또는 파이썬): `logo_copy_replaces_only_listed_files`, `logo_copy_fails_on_a_missing_tree_path`, `logo_copy_fails_on_a_size_mismatch`(작은 가짜 트리).
- [ ] **Step 2: `cargo test --no-run`, 셸·파이썬 시험 FAIL 확인.**
- [ ] **Step 3: 트리에서 구현하고(생성 커밋을 뺀 뒤 `pegboard` 커밋과 새 패치 커밋, 다시 `apply.sh`) 두 산출 디렉터리를 증분 빌드한다(떼어 돌림, `-j 8`).** 로고 파일 목록은 트리의 `theme_resources.grd`와 About 화면(`about_page.html.ts`의 `current-channel-logo`), `chrome://version`이 쓰는 자원에서 정하고 보고서에 적는다.
- [ ] **Step 4: `package-dev.sh`, 시험 기기에서 `e2e_branding` 전체.** 기대: PASS. 변형: `VersionForUi`가 언제나 업스트림 값 → `release_plist_shows_the_release_version` 실패; `IsOfficialForUi`가 언제나 참 → `dev_build_says_developer_build` 실패; 판 꼴 검사 제거 → `a_malformed_plist_version_is_ignored` 실패; 로고 복사 제거 → `about_logo_is_pegboards` 실패. 사람이 볼 것: agent-desktop 화면 사진으로 About 화면과 `chrome://version`의 로고·판(보고서에 붙임).
- [ ] **Step 5: `export.sh`, `budget.sh`(패치 줄 수와 생성 커밋), 커밋** `feat(browser): release builds show <chromium>-pb.<N> (Official Build) and the Pegboard logo`

**예산:** 0.5일. 증분 빌드 개발·배포 각 5분 안팎(`version_ui.cc`와 자원 묶음 다시 만들기), 시험 기기 30분.

---

### Task 2: 156 최신 패치 판으로 손으로 옮기기 (기준 측정)

자동화보다 먼저 한다: 지금 판은 Critical 보안 수정이 든 두 판 뒤이고(설계 3절), 이 실행이 자동화의 기준 시간이 된다. 지금 스크립트만 쓴다.

**Files:**
- Modify: `browser/CHROMIUM_VERSION`, `browser/patches/*`(3-way로 바뀐 것만), `docs/spike-findings.md`("3d 작업 2")

- [ ] **Step 1: 대상 판을 정한다.** chromiumdash와 VersionHistory에서 Extended(맥)의 가장 새 156 판(2026-12-02 기준 `156.0.8078.129`)을 고르고, `git ls-remote` 태그 커밋이 chromiumdash `hashes.chromium`과 같은지 본다. 다르면 멈추고 보고한다.
- [ ] **Step 2: 미리 본다(빌드 없이).** 주 트리의 깃에 태그만 받고(`git fetch --depth 1 origin refs/tags/<V>:refs/tags/<V>`), 임시 인덱스에서 패치를 차례로 얹어 본다(설계 5.3의 3번을 손으로). 패치마다 결과와 걸린 시간을 적는다. 이 손 절차가 작업 5의 시험 사례가 된다.
- [ ] **Step 3: 이 저장소의 브랜치에서 `CHROMIUM_VERSION`을 바꾸고, 주 트리에서 `fetch.sh`(새 태그, `gclient sync -D`) → `PEGBOARD_APPLY_FORCE=1 apply.sh`.** 각 시간, 받은 양(`du`의 차이), 충돌을 적는다. 충돌이면 풀고 `export.sh`.
- [ ] **Step 4: 개발 빌드, 그다음 배포 빌드(차례로, 떼어 돌림).** 단계 수와 시간을 적는다(설계 6절 위험 1의 답).
- [ ] **Step 5: `package-dev.sh`, 시험 기기에서 3c 작업 12 6단계의 퇴행 두 명령과 `e2e_updater`, `e2e_branding`.** 기대: 3c 끝과 같은 수(+작업 1의 시험), 실패 0.
- [ ] **Step 6: 되돌리기를 한 번 잰다(선택, 시간이 되면).** 주 트리에서 옛 판으로 `fetch.sh` + `apply.sh`만 하고(빌드는 하지 않는다) 걸린 시간을 적은 뒤 다시 새 판으로. 이 절차를 보고서 꼴(작업 6)에 넣는다.
- [ ] **Step 7: spike-findings "3d 작업 2"에 적고 커밋** `build(browser): Chromium <V> (Extended Stable security release)`

**예산:** 0.5일. 기계 시간 모름 [미확인]: 동기화 10~30분, 두 빌드 각 20분~2시간 반으로 본다. 시험 기기 1~1.5시간(사람이 화면 잠금을 풀어 둔다).

---

### Task 3: canary 4 (버전 표시·로고 + 156 최신 판, 사용자 승인)

**Files:**
- Modify: `docs/spike-findings.md`("3d 작업 3")

- [ ] **Step 1: 작업 1, 2를 main에 병합한 상태에서 `release.sh preflight`를 사용자가 터미널에서 돌린다(키체인 창이 뜨면 "항상 허용").**
- [ ] **Step 2: `nohup release.sh canary 4 …`를 `PEGBOARD_RELEASE_TO=dmg`까지(떼어 돌림). 각 단계 시간을 적는다.**
- [ ] **Step 3: 멈추고 사용자에게 승인을 받는다.** `PEGBOARD_RELEASE_FROM=publish release.sh canary 4 --dry-run`의 출력, 판(`<V>-pb.4`), 바뀐 것(버전 표시, 로고, Chromium 판과 그 블로그 링크)을 보인다. 승인 뒤 게시.
- [ ] **Step 4: 설치본이 업데이트되는지 본다**(3c 작업 14와 같은 확인을 사용자가 고른 기기에서): 새 `CFBundleVersion`, 데몬 판, About 화면에 `<V>-pb.4(공식 빌드)`와 Pegboard 로고(화면 사진), 키체인 창 없음.
- [ ] **Step 5: stable 올리기는 사용자가 정한 때(설계 7절 5)에 승인을 받고 `release.sh stable 4`.** 결과를 적고 커밋 `docs: phase 3d canary 4 (version display, logo, Chromium <V>)`

**예산:** 0.5일(사람 승인과 설치 확인 포함). 리베이스(작업 2)가 막히면 작업 1만으로 canary 4를 낸다(설계 D16).

---

### Task 4: 업스트림 판 조회 `upstream.py` (파이썬)

**Files:**
- Create: `browser/scripts/upstream.py`, `browser/scripts/test_upstream.py`, `browser/scripts/fixtures/upstream/{versionhistory,chromiumdash,blog}*.json|xml`(작은 손으로 쓴 예제와 실제 응답을 줄인 것)

**Interfaces:**
- Produces: 설계 5.2의 하위 명령. 출력은 JSON 한 줄. 실패는 종료 코드 2와 `stderr`에 이유 한 줄("확인 못 함"의 근거).

```text
upstream.py releases --channel extended --platform mac [--fixtures DIR]
upstream.py newer    --than V [--fixtures DIR]
upstream.py status   --signed-at ISO [--keep 10] [--fixtures DIR]
upstream.py advisory --version V [--fixtures DIR]
upstream.py compare  A B
```

- 맞추기: 두 출처의 최근 20개 판의 교집합. 나온 때는 chromiumdash `time`(밀리초) → UTC ISO. 가장 새 판이 한쪽에만 있으면 그 판은 빼고 `"pending": [V]`로 알린다.
- `advisory`: 블로그 Atom에서 제목에 "Extended Stable"이 있고 본문에 그 판이 있는 글의 주소와 `(Critical|High|Medium|Low) CVE-` 수. 못 찾으면 `{}`(실패가 아니다).

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```python
def test_releases_merges_both_sources()            # 예제: 판, 주 버전, 나온 때, 커밋
def test_sources_must_agree()                      # 한쪽에만 있는 가장 새 판 → pending, 목록에서 빠짐
def test_rejects_malformed_versions()              # "156.0.8078.129;rm", "156..1", "refs/tags/x", 5자리 → 그 출처 실패(종료 2)
def test_rejects_malformed_commits_and_times()
def test_newer_than_is_ascending()                 # .109보다 큰 것 → [.114, .129]
def test_status_keeps_ten_newest_and_signed_at()
def test_compare_is_numeric()                      # 156.0.8078.99 < 156.0.8078.109 < 160.0.1.0
def test_advisory_counts_severities()              # 블로그 예제 → url, {"Critical": 1}
def test_advisory_missing_post_is_empty()
def test_only_https_and_size_limit()               # 내부 함수: http:// 거부, 상한 넘는 응답 거부
```

- [ ] **Step 2: FAIL 확인.** **Step 3: 구현한다.** VersionHistory API의 문서와 사용 조건을 한 번 읽고 보고서에 주소와 요지를 적는다(설계 D2의 [미확인]).
- [ ] **Step 4: 실제로 한 번 부른다**(개발 기기, 읽기만): `releases`, `newer --than 156.0.8078.109`, `advisory --version <가장 새 것>`의 출력을 보고서에.
- [ ] **Step 5: 시험 통과, 커밋** `build: upstream.py — Extended Stable releases from two public sources, checked and merged`

**예산:** 0.5일.

---

### Task 5: `rebase.sh check` (셸, 보안 검토 대상)

**Files:**
- Create: `browser/scripts/rebase.sh`(뼈대와 `check`), `browser/scripts/test_rebase.sh`, `browser/patches/temporary`, `browser/rebase/watch`
- Modify: `browser/scripts/lib.sh`(`target/dev.env` 읽기 `load_dev_env`, 빌드 잠금 `build_lock_held`)

**Interfaces:**
- Consumes: 작업 4의 `upstream.py`
- Produces: 설계 5.3. 기록 `target/rebase/<V>/{report.md,state.json}`, `target/rebase/latest.json`(`{"current","latest","kind","late":[[V,released]…],"oldestLateDays","patches":[{name,result,files}],"temporary":[{name,verdict}],"watch":{file:stat},"minMacos","feed":{"signedAt","maxN"},"checkedAt","sourcesOk"}`). 알림은 `osascript -e 'display notification …'`(설계 D11의 경우만, 같은 내용은 하루 한 번: `target/rebase/notified`).
- `browser/patches/temporary`: `clipboard-mac-seqno.patch crbug.com/568453825 >=157`.
- `browser/rebase/watch`: 한 줄에 업스트림 경로 하나와 이유 주석(설계 D8). 패치가 건드리는 파일은 `check`가 패치에서 뽑아 더한다.
- `PEGBOARD_SRC`(주 트리)는 환경 또는 `target/dev.env`. 없으면 조회만 하고 "트리 없음".

- [ ] **Step 1: 실패하는 시험을 쓴다**(`test_rebase.sh`, 가짜 `curl`·`osascript`와 기록하는 가짜 `codesign`/`security`/`sign_update`/`gh`/`ninja`를 `PATH` 앞에, 작은 깃 저장소 두 태그로 만든 가짜 트리, `upstream.py --fixtures`):
  `no_new_version_reports_none`, `patch_release_is_classified_patch`, `major_release_is_classified_major`, `tag_commit_mismatch_stops`(가짜 원격 태그가 다른 커밋 → 패치 미리 보기 없음, 보고서에 "태그 불일치"), `dry_run_marks_clean_merged_and_conflict`(세 패치가 각각 그렇게 되는 가짜 트리), `dry_run_does_not_touch_the_worktree_or_branches`(전후 `git status`, `HEAD`, 브랜치 목록 같음), `temporary_patch_dropped_when_upstream_has_it`, `temporary_patch_kept_without_the_upstream_change`(조건은 맞지만 거꾸로 안 얹힘 → "사람이 볼 것"), `temporary_patch_kept_below_the_condition`, `watch_diff_is_reported`, `build_lock_skips_the_tree_steps`, `sources_down_reports_unchecked`, `notifies_once_a_day`, `check_never_signs_builds_or_publishes`(기록하는 가짜 도구의 기록이 비어 있음), `report_has_the_next_commands`.
- [ ] **Step 2: FAIL 확인.** **Step 3: 구현, 시험·`shellcheck` 통과.** 네트워크 값은 `upstream.py`의 JSON에서만 읽고(파이썬 한 줄로 필드를 뽑아) 셸 변수에 따옴표로 둔다.
- [ ] **Step 4: 실제로 한 번 돌린다**(개발 기기, 주 트리): 작업 2 이후면 "새 판 없음" 또는 그 뒤 판, 작업 2 전이면 작업 2 2단계의 손 결과와 같은지. `watch` 차이와 `mac_min_system_version`이 보고서에 있는지. 시간과 받은 양.
- [ ] **Step 5: 보안 검토자가 본다**(네트워크 값의 검사와 따옴표, 태그 받기가 작업 트리를 바꾸지 않는지, 임시 인덱스 파일이 `target/` 밖에 남지 않는지, 키·게시 도구를 부르는 길이 없는지, 알림 문구에 받은 글이 그대로 들어가지 않는지). 반영 뒤 커밋 `build: rebase.sh check — new Extended Stable releases, a build-free patch dry run, a local report`

**예산:** 1일.

---

### Task 6: `rebase.sh run`과 `adopt` (셸)

**Files:**
- Modify: `browser/scripts/rebase.sh`, `browser/scripts/test_rebase.sh`, `browser/scripts/lib.sh`, `browser/scripts/release.sh`(`PEGBOARD_SRC`가 없으면 `target/dev.env`), `browser/scripts/test_release.sh`(그 한 줄)

**Interfaces:**
- Consumes: 작업 5의 `latest.json`, 기존 `fetch/apply/build/package-dev/export/budget.sh`
- Produces: 설계 5.4. 단계 `preflight repo tree apply build-dev package-dev test build-release report`, 끝 표시 `target/rebase/<V>/stages/<단계>.done`, `PEGBOARD_REBASE_FROM`/`PEGBOARD_REBASE_TO`, 기록 `run.log`(단계마다 시작·끝 시각). `test` 단계는 작업 7 전까지는 "건너뜀(시험 명령은 보고서에)"으로 끝난다. `adopt <V>`.
- 트리: `kind == patch` → `PEGBOARD_SRC`, `major` → `PEGBOARD_REBASE_SRC`(없으면 멈춤: 사람이 `target/dev.env`에 둔다). 둘째 트리가 없으면 `fetch.sh`가 새로 받는다(그 전에 디스크 100 GiB 확인).
- 잠금: `build-dev`, `build-release`, `tree`, `apply`는 `target/rebase/build.lock`(내용: 판, 단계, pid)을 잡는다. `release.sh build`도 같은 잠금을 본다.

- [ ] **Step 1: 실패하는 시험을 쓴다**(가짜 스크립트로 `fetch/apply/build/package-dev/export/budget.sh`를 바꿔 끼울 수 있게 `PEGBOARD_REBASE_TOOLS_DIR`(시험 전용)): `stage_order_and_resume`, `from_needs_the_earlier_stages`, `patch_uses_the_main_tree`, `major_uses_the_second_tree`, `major_without_a_second_tree_stops`, `low_disk_stops`(가짜 `df`), `build_jobs_above_8_are_refused`, `a_held_build_lock_stops`, `repo_worktree_changes_only_the_branch`(이 저장소의 작업 트리와 `main`이 그대로), `temporary_patch_marked_drop_leaves_series`, `apply_conflict_stops_with_the_resume_commands`, `build_dev_checks_the_tree_head`(생성 커밋이 맨 끝이 아니면 멈춤), `adopt_commits_exported_patches`, `adopt_major_swaps_the_trees_in_dev_env`, `release_reads_dev_env_when_src_is_unset`.
- [ ] **Step 2: FAIL 확인.** **Step 3: 구현, 시험·`shellcheck` 통과.**
- [ ] **Step 4: 개발 기기에서 `preflight`와 `repo`만 실제로**(`PEGBOARD_REBASE_TO=repo`, 지금 판과 같은 판이면 거부되는지도): 만든 worktree와 브랜치를 보고 지운다.
- [ ] **Step 5: 커밋** `build: rebase.sh run and adopt — tree, apply, both builds, a report; nothing is published`

**예산:** 1일.

---

### Task 7: 시험 기기 실행 `remote-test.sh`

**Files:**
- Create: `browser/scripts/remote-test.sh`, `browser/scripts/test_remote_test.sh`, `browser/rebase/suites`
- Modify: `browser/scripts/rebase.sh`(`test` 단계)

**Interfaces:**
- Produces: 설계 5.5. `remote-test.sh <앱> [묶음 …]` → `target/rebase/<V>/test/<묶음>.log`와 `summary.json`(`{묶음: {passed, failed, ignored, seconds}}`), 종료 코드(0 모두 통과, 1 실패 있음, 3 사전 확인 실패: 사람이 할 일을 출력).
- `browser/rebase/suites`: 묶음 이름, 환경(포크 구성의 `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<앱> PEGBOARD_TEST_APP=<앱>` 등), `cargo test` 인자, 시간 상한. 3c 작업 12 6단계의 명령에서 옮긴다.
- 연결 값은 `PEGBOARD_TEST_HOST`, `PEGBOARD_TEST_DIR`(환경 또는 `target/dev.env`). 원격 경로는 원격 홈 아래 상대 경로만 받는다(`..`, 절대 경로 거부).

- [ ] **Step 1: 실패하는 시험을 쓴다**(가짜 `ssh`/`rsync`가 명령을 기록하고 정해진 답을 낸다): `locked_screen_stops_with_a_request`, `a_running_pegboard_stops_with_a_request`, `rich_clipboard_stops_with_a_request`, `runs_through_the_gui_terminal`(원격 명령이 `open -g -a Terminal <명령 파일>`), `parses_test_result_lines`, `a_timeout_reports_the_suite`, `remote_dir_must_be_relative`, `cleans_only_its_own_agent_browser_processes`.
- [ ] **Step 2: FAIL 확인.** **Step 3: 구현, 시험·`shellcheck` 통과.** 화면 잠김은 `ioreg -n Root -d1 -a`의 `CGSSessionScreenIsLocked`로 본다 [미확인: 시험 기기의 macOS에서 먼저 한 번 손으로 확인]. 원격 데스크톱 연결은 알 수 있는 길이 확실하지 않으면 사전 확인 출력에 "원격 데스크톱 연결을 끊어 주세요"를 언제나 적는다.
- [ ] **Step 4: 시험 기기에서 실제로**(사용자에게 화면 잠금을 풀고 원격 연결을 끊어 달라고 한 뒤): 작업 2(또는 3)의 개발 앱으로 표준 묶음 전체. 손으로 돌린 작업 2 5단계의 수와 같은지. 사전 확인이 잠긴 화면에서 멈추는지도 한 번(사용자가 잠근 채).
- [ ] **Step 5: 커밋** `build: remote-test.sh — the fork test suites on the test machine's GUI session, with preflight checks`

**예산:** 1일. 시험 기기 한 바퀴 1~1.5시간 두 번.

---

### Task 8: 날마다 `check` (launchd, 사용자가 켠다)

**Files:**
- Create: `browser/rebase/app.pegboard.rebase-check.plist.in`
- Modify: `browser/scripts/rebase.sh`(`schedule install|status|uninstall`), `browser/scripts/test_rebase.sh`

**Interfaces:**
- Produces: 설계 5.6. `schedule install`은 틀에 이 저장소의 절대 경로와 `PATH`(`/usr/bin:/bin:/usr/sbin:/sbin`와 `git`·`python3`가 있는 디렉터리만)를 채워 `~/Library/LaunchAgents/app.pegboard.rebase-check.plist`에 쓰고, 불러오는 명령(`launchctl bootstrap gui/$(id -u) <plist>`)을 **출력만** 한다. `status`는 `launchctl print gui/$(id -u)/app.pegboard.rebase-check`의 마지막 종료 코드와 `target/rebase/check.log` 끝 줄.

- [ ] **Step 1: 시험:** `plist_runs_only_check`(만든 plist의 `ProgramArguments`가 `rebase.sh check` 하나, 환경에 `PEGBOARD_SIGN_IDENTITY` 등 배포 값 없음, `PATH`에 depot_tools 없음), `install_does_not_load`(가짜 `launchctl`이 불리지 않음), `plist_lint`(`plutil -lint`).
- [ ] **Step 2: 구현, 시험·`shellcheck`.**
- [ ] **Step 3: 멈추고 사용자에게 부탁한다:** `browser/scripts/rebase.sh schedule install`이 출력한 `launchctl bootstrap …`을 터미널에서 돌리고, 처음 알림 때 macOS가 묻으면 허용한다. 그다음 `launchctl kickstart gui/$(id -u)/app.pegboard.rebase-check`로 한 번 돌려 알림과 보고서를 본다.
- [ ] **Step 4: 다음 날 `schedule status`로 예정 실행이 돌았는지 본다. 커밋** `build: a daily rebase check from launchd (installed by a person)`

**예산:** 0.5일(사용자 등록 기다림 별도).

---

### Task 9: 피드 상태와 `release.sh advisory` (보안 검토 대상)

**Files:**
- Modify: `browser/scripts/appcast.py`, `browser/scripts/test_appcast.py`, `browser/scripts/release.sh`, `browser/scripts/test_release.sh`, `browser/release/README.md`

**Interfaces:**
- Consumes: 작업 4의 `upstream.py status`
- Produces:
  - `appcast.py status --appcast F --status S`: 모든 `<item>`에 `pegboard:status`(설계 5.8의 JSON 글)를 쓰거나 바꾼다. 새 `signedAt` ≤ 지금 것이면 거부. `check`(그리고 `check --signed`)가 모든 항목의 상태가 같고 꼴이 맞는지 본다. `add`는 새 항목에 지금 상태를 복사한다. `promote`는 채널 줄과 상태만 바꾼다.
  - `release.sh`: `package`가 `PegboardUpdateStatus`(같은 JSON, `signedAt` = 묶은 때)를 `Info.plist`에 넣는다(설계 4.2 표에 한 줄. 조회 실패면 멈춘다). `publish`·`promote`는 서명 전에 `upstream.py status --signed-at <지금>` → `appcast.py status`. 새 `advisory` 명령: `preflight`의 피드·키·`gh` 부분 → 상태 쓰기 → `sign_update` → `appcast.py check --signed` → 커밋 `appcast: status <signedAt>`·푸시 → Pages 다시 받아 비교. `--dry-run`, `--feed rehearsal`.
- [ ] **Step 0: Sparkle에서 확인한다**(설계 D17의 [미확인], 코드 쓰기 전에): Sparkle 2.10.1 소스(깃허브 태그)에서 (1) `SURequireSignedFeed`일 때 서명 확인이 appcast 해석과 `updater:didFinishLoadingAppcast:` 호출보다 먼저인지, (2) `SUAppcastItem.propertiesDictionary`가 알 수 없는 이름공간 요소를 어떤 키(`pegboard:status`?)와 어떤 값(글?)으로 주는지, (3) 채널로 걸러지는 항목도 위임자에 오는지. 답과 소스 위치를 보고서에. (1)이 아니면 **멈추고** 사용자에게 설계 4절 접근 방식의 대안을 묻는다. (2)의 꼴이 다르면 요소 꼴만 맞춘다.
- [ ] **Step 1: 실패하는 시험을 쓴다.**

```python
def test_status_is_written_into_every_item()
def test_status_refuses_an_older_or_equal_signed_at()
def test_check_requires_the_same_valid_status_everywhere()   # 한 항목만 다름, JSON 깨짐, 판 꼴 틀림 → 1
def test_add_copies_the_status()
def test_promote_changes_only_the_channel_and_the_status()   # 3c의 "채널만" 시험을 바꾼다
def test_status_survives_signing_byte_for_byte()             # 쓰기 → 서명 주석 → check --signed
```

`test_release.sh`: `package_writes_the_update_status_plist`, `package_stops_when_upstream_is_unreachable`, `publish_refreshes_the_status_before_signing`, `advisory_dry_run_pushes_nothing`, `advisory_needs_a_newer_signed_at`, `advisory_rehearsal_uses_the_rehearsal_key_and_feed`.
- [ ] **Step 2: FAIL 확인.** **Step 3: 구현, 시험·`shellcheck` 통과.** `browser/release/README.md`에 `advisory`(언제, 승인, 명령)를 더한다.
- [ ] **Step 4: 리허설 피드에서 한 번**(개발 기기, `--feed rehearsal`, 리허설 키): `advisory --feed rehearsal --dry-run` → 사용자 승인 → `advisory --feed rehearsal`. 리허설 피드는 공개 Pages 아래에 있으므로 이것도 게시다.
- [ ] **Step 5: 보안 검토자가 본다**(상태가 서명 안에 있는지, 서명 뒤 고치는 길이 없는지, `signedAt`이 뒤로 가지 않는지, `advisory`가 키를 `sign_update`로만 쓰는지, 리허설과 운영이 섞이지 않는지, 공개되는 정보가 설계 7절 2의 범위인지). 반영 뒤 커밋 `build: signed update status in the appcast; release.sh advisory refreshes it`

**예산:** 1일.

---

### Task 10: 구버전 경고 (C++, 보안 검토 대상)

**Files:**
- Create: `browser/pegboard/updater/update_status.{h,cc}`, `browser/pegboard/ui/outdated_notice.{h,cc}`, `crates/pegboard-core/tests/e2e_outdated.rs`
- Modify: `browser/pegboard/updater/{updater.h,updater_mac.mm,sparkle_interface.h,BUILD.gn}`, `browser/pegboard/ui/{BUILD.gn,test_hooks.h,test_hooks.cc}`, Local State 등록(업데이터가 쓰는 설정 이름 셋)

**Interfaces:**
- Consumes: 작업 9의 `pegboard:status`와 `PegboardUpdateStatus`, 3b·3c의 `daemon_notice`와 `button_look`
- Produces:

```cpp
namespace pegboard {
struct UpdateStatus {               // parsed from the feed or Info.plist; invalid input → nullopt
  base::Time signed_at;
  std::vector<std::pair<base::Version, base::Time>> upstream;   // newest first, <= 20
  static std::optional<UpdateStatus> Parse(std::string_view json);
};
struct Verdict { enum Kind { kOk, kLate, kStale } kind; int days; };
// late: the oldest upstream release newer than |own| is older than |late_after|;
// stale: |status.signed_at| is older than |stale_after|. Late wins.
Verdict Evaluate(const UpdateStatus& status, const base::Version& own, base::Time now,
                 base::TimeDelta late_after /*14d*/, base::TimeDelta stale_after /*21d*/);
// Keeps the newest status: Info.plist baseline, Local State "pegboard.update_status",
// and feeds seen (only a later signed_at replaces; more than 1 day in the future is dropped).
class UpdateStatusStore { … };
// The notice (3b daemon_notice look and placement): human profile's most recent normal
// window, inactive child window, no Dock bounce; "업데이트 확인" → Updater::CheckForUpdates,
// "닫기" (default) → "pegboard.outdated_notice_closed_at", shown again after 24 h.
class OutdatedNotice { … };
}  // namespace pegboard
```

- 위임자 `updater:didFinishLoadingAppcast:`에서 모든 항목의 상태를 읽어 저장소에 넘긴다(작업 9 0단계의 답대로). 판정은 시작 때(기준값과 저장한 상태로), 피드를 읽은 뒤, 한 시간마다(`base::RepeatingTimer`).
- 시험 훅(시험 훅 빌드에만, 설계 5.8): `PEGBOARD_TEST_UPDATE_STATUS`, `PEGBOARD_TEST_NOW`, `PEGBOARD_TEST_OUTDATED_DAYS`, 기록 `{"kind":"outdated","state","days","shown","window","profile"}`. 배포 빌드에는 이 이름들이 없다(3c 작업 11과 같은 `strings` 검사).

- [ ] **Step 1: 실패하는 시험을 쓴다** (`e2e_outdated.rs`, `#[ignore]`, `PEGBOARD_DEV_SPARKLE=1 package-dev.sh`로 만든 앱, `PEGBOARD_TEST_UPDATER=1`):

```rust
#[tokio::test] #[ignore] async fn current_build_shows_nothing()              // 상태의 가장 새 판 == 내 판 → state ok, shown false
#[tokio::test] #[ignore] async fn late_after_w_days_shows_the_notice()       // 더 새 판이 W+1일 전 → late, days, shown, 사람 창
#[tokio::test] #[ignore] async fn not_late_before_w_days()                   // W−1일 → ok
#[tokio::test] #[ignore] async fn late_counts_from_the_oldest_missing_release() // 두 판 뒤 → 이른 판의 일수
#[tokio::test] #[ignore] async fn stale_feed_shows_the_notice()              // signedAt이 S+1일 전 → stale
#[tokio::test] #[ignore] async fn an_older_status_does_not_replace_a_newer_one() // 상태 파일에 새것 뒤 옛것 → 판정은 새것 기준
#[tokio::test] #[ignore] async fn a_future_status_is_dropped()
#[tokio::test] #[ignore] async fn malformed_status_is_ignored()
#[tokio::test] #[ignore] async fn the_notice_takes_no_focus()                // 3b 알림 시험의 키 창·앞 앱 단언 그대로
#[tokio::test] #[ignore] async fn agent_windows_never_get_the_notice()       // 에이전트 창만 열려 있으면 띄우지 않고, 사람 창이 열리면 거기
#[tokio::test] #[ignore] async fn close_snoozes_for_a_day()                  // ANSWER=close → 같은 NOW로 다시 판정해도 shown false, NOW+25h → shown
#[tokio::test] #[ignore] async fn check_button_starts_a_sparkle_check()      // ANSWER=check → 업데이터 기록에 사용자 확인 시작
#[tokio::test] #[ignore] async fn no_judgement_without_the_updater()         // --user-data-dir로 띄움(훅 없이) → 기록 없음
```

- [ ] **Step 2: 컴파일 확인.** **Step 3: 트리에서 구현하고 두 산출 디렉터리 증분 빌드.** 업스트림 줄이 필요해지면 멈추고 보고한다(목표 0).
- [ ] **Step 4: `package-dev.sh`, 시험 기기에서 `e2e_outdated`와 퇴행으로 `e2e_updater`, `e2e_bootstrap`.** 기대: PASS. 변형: `Evaluate`의 `late_after` 비교 제거 → `not_late_before_w_days` 실패; 저장소의 `signed_at` 비교 제거 → `an_older_status_does_not_replace_a_newer_one` 실패; 창 자리를 "아무 프로필의 마지막 창"으로 → `agent_windows_never_get_the_notice` 실패; 닫기 시각 저장 제거 → `close_snoozes_for_a_day` 실패. 사람이 볼 것: 알림 창의 모양과 문구(화면 사진).
- [ ] **Step 5: 배포 빌드로 리허설한다**(개발 기기에서 사용자가 고른 기기, 3c 작업 13의 길): 리허설 앱(`--feed rehearsal`, `PEGBOARD_RELEASE_TO=dmg`)을 설치하고 (1) 작업 9 4단계의 리허설 피드 → Local State에 그 상태가 저장됨 (2) 서명 뒤 상태 한 글자를 바꾼 리허설 피드(사용자 승인 뒤 푸시) → 저장된 상태가 바뀌지 않음, Sparkle 기록에 피드 거부 (3) `signedAt`이 옛것인 서명된 피드 → 바뀌지 않음. 리허설 피드를 끝나면 지운다. 배포 프레임워크에 시험 훅 이름이 없는지 `strings`.
- [ ] **Step 6: 보안 검토자가 본다**(판정 값이 서명된 피드와 번들 안 값뿐인지, 되풀이·미래 시각, 에이전트·CDP·사용자 기본값으로 닿는 길, 초점, 배포 빌드의 시험 훅). 반영 뒤 `export.sh`, `budget.sh`(증가 0), 커밋 `feat(browser): outdated-version notice from the signed update status`

**예산:** 1.5일(리허설 0.5일 포함). 증분 빌드 각 1~3분.

---

### Task 11: 자동화 실전 — 다음 156 패치 판 (있을 때만)

작업 5~8이 끝난 뒤 `check`가 새 156 판을 보고하면 한다. 160이 먼저 Extended에 오면 건너뛰고 작업 12로 간다.

- [ ] **Step 1: `check` 보고서를 본다(패치 결과, 늦은 일수).**
- [ ] **Step 2: `nohup rebase.sh run <V> …`(떼어 돌림), 사용자에게 시험 기기 준비를 부탁한다(`test` 단계 전에).** 단계별 시간, 사람이 손댄 곳을 적는다.
- [ ] **Step 3: `adopt <V>`, 병합, `release.sh canary <N>`을 `dmg`까지, `--dry-run`과 보고서 요약으로 사용자 승인, 게시.** 이때 `publish`가 피드 상태를 새로 쓴다(작업 9).
- [ ] **Step 4: 작업 2(손)와 시간을 비교해 spike-findings "3d 작업 11"에 적고 커밋** `build(browser): Chromium <V> through rebase.sh`

**예산:** 0.5~1일(대부분 기계 시간과 승인 기다림).

---

### Task 12: 160 예행연습 (둘째 트리, 임시 패치 지우기)

160이 Extended(맥)에 오면 한다 [미확인: 12월 중순 예상]. 그 전에 할 수 있는 것: 둘째 트리를 160의 Stable 태그로 미리 받아 두기(1단계).

**Files:**
- Modify: `browser/CHROMIUM_VERSION`, `browser/patches/series`, `browser/patches/*`, `browser/patches/temporary`(빈 파일 또는 그 줄 지움), 필요하면 `browser/pegboard/**`(바뀐 업스트림 이름), `browser/scripts/release-sign.sh`(`parts.py`가 바뀌었으면), `docs/spike-findings.md`("3d 작업 12")

- [ ] **Step 1: 둘째 트리를 준비한다**(사용자에게 디스크 약 80 GB를 쓴다고 알린 뒤, 설계 7절 6): `target/dev.env`에 `PEGBOARD_REBASE_SRC`를 두고, 160의 가장 새 Stable 태그로 `fetch.sh`(떼어 돌림). 받기·동기화 시간과 디스크를 적는다. Extended 160이 나오면 그 태그로 다시 `fetch.sh`(증분 동기화).
- [ ] **Step 2: `check` 보고서로 시작한다.** 패치별 결과, `clipboard-mac-seqno.patch`가 "지움"인지(거꾸로 얹힘), `watch` 차이(서명 부품, 엔타이틀먼트, 메뉴 빌더, 설정·기능 이름), `mac_min_system_version`과 시험 기기의 macOS(설계 위험 6, 낮으면 멈추고 사용자에게 묻는다).
- [ ] **Step 3: `nohup rebase.sh run <V> …`.** 충돌은 풀고 이어 간다(설계 5.4). `rebrand-strings.py` 출력(바꾼 메시지·번역 수, 제외 수)을 156과 비교해 줄어든 번역이 없는지. `MainParts`가 시작에서 `CHECK`로 멈추면(설정 이름 바뀜) 새 이름을 찾아 고친다. 단계마다 시간.
- [ ] **Step 4: 시험(사용자에게 시험 기기 준비를 부탁):** 표준 묶음 전체. 특히 `e2e_clipboard`의 `allow_clipboard_opens_it`이 임시 패치 없이 통과하는지(통과하지 않으면 패치를 되살리고 `temporary`의 조건을 고친다). `e2e_branding`(문자열과 로고), `e2e_updater`, `e2e_outdated`.
- [ ] **Step 5: 배포 빌드로 `release.sh canary <N>`을 `dmg`까지.** 서명 부품이 바뀌었으면 `release-sign.sh`를 고치고 3c 작업 6의 검증. 사용자가 고른 기기에서 배포 앱을 설치해 `e2e_release`, 키체인 창 없음, `AperitifHelpers`(3c R14, 다시 재 볼 만하면), 버전 표시.
- [ ] **Step 6: `adopt`(두 트리 바꾸기, 옛 트리의 산출 디렉터리 지우기는 사용자에게 묻고), 병합, `--dry-run`과 보고서로 사용자 승인, canary 게시. 설치본이 160으로 업데이트되는지(3c 왕복과 같은 확인). stable은 사용자가 정한 때 승인 뒤.**
- [ ] **Step 7: 기록:** 단계별 시간(받기, 동기화, 미리 보기, 충돌 풀기, 두 빈 빌드, 시험, 배포), 충돌 목록과 원인, 패치별 줄 수(156 대비, 임시 패치 −45), 디스크, 사람 시간. spike-findings "3d 작업 12"에 적고 커밋 `build(browser): Chromium <V> (Extended Stable 160), the temporary clipboard patch dropped`

**예산:** 2~3일. 기계 시간: 받기·동기화 0.5~1시간 [미확인], 빈 상태 빌드 둘 약 5시간, 시험 1~1.5시간, 배포 약 10분. 충돌 풀이는 모른다.

---

### Task 13: 문서와 측정

**Files:**
- Modify: 설계 문서(만든 그대로, "처음 제안은 …", 결과 절과 열린 항목), `docs/spike-findings.md`(3d 정리), `docs/architecture.md`(5절 "업스트림 추적과 리베이스": Extended 주기가 번호 4씩, 판정 기준과 경고, 자동화 구조, 패치 표에 `pegboard-version-ui.patch`와 지운 임시 패치. 11절 남는 위험), `docs/roadmap.md`(할 일 10~12, 진행 현황과 3단계 끝), `browser/README.md`(리베이스 절차, 두 트리, `target/dev.env`, `check`/`run`/`adopt`, 로고 생성), `browser/release/README.md`(`advisory`, launchd 등록)

- [ ] **Step 1: 측정을 모은다:** 패치 판(손, 자동)과 주 버전의 단계별 시간, 사람 시간, 충돌, 패치 예산(3d 끝의 업스트림 파일 수와 줄 수), `//pegboard` 3d 줄 수, 디스크.
- [ ] **Step 2: 저장소에 비밀·이름이 없는지 본다:** `git grep -nE "Developer ID Application:|BEGIN PRIVATE|/Users/|ssh [a-z0-9_.-]+@"` 와 `target/dev.env`의 값(시험 기기 주소, 트리 경로)이 문서의 일반 설명과 시험의 가짜 값 말고는 없음.
- [ ] **Step 3: 문서를 고치고 커밋** `docs: phase 3d done (rebase automation, Chromium 160, outdated-version notice), measurements`

**예산:** 0.5일.

---

## 작업 순서와 의존

1 → 2 → 3이 먼저다(canary 4를 빨리, 보안 판이 이미 늦었다). 2의 빌드를 떼어 돌리는 동안 4(파이썬)를 시작할 수 있다.
4 → 5 → 6 → 7 → 8은 차례로(같은 스크립트). 9는 4 뒤 언제든. 10은 9의 0단계 답과 9 뒤, 3 뒤(주 트리가 156 최신 판일 때).
11은 5~8과 9 뒤, 새 156 판이 있을 때만. 12는 5~10 뒤, 160이 Extended에 왔을 때(1단계의 미리 받기는 6 뒤 언제든). 13은 마지막.
개발 기기에서 Chromium 빌드는 한 번에 하나다: 2, 10, 11, 12의 빌드가 겹치지 않게 잠금(작업 6 이후)과 컨트롤러가 순서를 지킨다.

## 사람이 하는 일 (모아 보기)

| 언제 | 무엇 | 작업 |
|---|---|---|
| 게시마다 | `--dry-run`과 보고서를 보고 승인(canary, stable, `advisory`, 리허설 피드 푸시) | 3, 9, 10, 11, 12 |
| 배포 전마다 | `release.sh preflight`를 터미널에서(키체인 창이 뜨면 "항상 허용") | 3, 11, 12 |
| 시험 기기 시험 전마다 | 화면 잠금 풀기, 원격 데스크톱 연결 끊기 | 1, 2, 7, 10, 11, 12 |
| 한 번 | launchd 불러오기, 알림 허용 | 8 |
| 한 번씩 정함 | 설계 7절의 질문(경고 기한, 피드 상태 공개, `advisory` 승인 방식, 160, stable 시기, 디스크, 시험 기기 macOS) | 3, 9, 10, 12 |
| 설치 확인 | 사용자가 고른 기기에서 업데이트 받기와 About 화면 보기 | 3, 11, 12 |

## 설계와의 차이, 이 계획이 정한 것

- 156 최신 판으로의 첫 리베이스(작업 2)를 자동화보다 먼저, 지금 스크립트로 한다. 자동화의 기준 시간과 시험 사례가 된다.
- 기기 설정 파일을 `target/dev.env`로 두고 `release.sh`도 읽게 했다(작업 6).
- 시험 훅 `PEGBOARD_TEST_UPDATE_STATUS`, `PEGBOARD_TEST_NOW`, `PEGBOARD_TEST_OUTDATED_DAYS`와 `remote-test.sh`의 종료 코드 3(사전 확인 실패)을 정했다.
- `run`의 `test` 단계가 실패해도 배포 빌드까지 돌고, 받아들이기만 실패 0일 때 권한다(밤새 돌리기 위해).
