# 3-2단계: 북마크 프로필(북마크 세트) 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 사람 프로필의 북마크바 맨 왼쪽 선택기에서 북마크 세트(세트 묶음 폴더의 바로 아래 폴더)를 고르면 그 프로필의 모든 창 북마크바가 그 폴더를 보이고, 세트를 만들고 이름을 바꾸고 지울 수 있으며, 별표와 "북마크바에 추가"가 현재 세트를 기본 위치로 쓴다. 에이전트 프로필은 아무것도 바뀌지 않는다. canary로 낸다(게시는 사용자 승인 뒤).

**Architecture:** 북마크 저장소는 하나 그대로이고 세트는 폴더다(architecture.md 결정 8). `//pegboard/bookmarks`의 keyed service(`BookmarkSets`)가 프로필 설정 `pegboard.bookmark_sets.selected`(세트 폴더 UUID, 동기화 안 함)를 쥐고, "지금 보일 폴더"를 상태 없이 부를 때마다 푼다. 업스트림 패치 `pegboard-bookmark-sets.patch` 하나가 `bookmark_bar_view.cc`의 북마크바 폴더 17자리와 `bookmark_context_menu_controller.cc`의 네 자리를 `pegboard::BarFolder(profile)`로 바꾸고 `Layout` 맨 앞에 선택기 갈고리 한 줄을 넣는다(60줄 이하). 선택기는 서비스의 관찰자로서 자기 막대를 `BookmarkAllUserNodesRemoved()`(공개 함수)로 다시 그리게 한다. 별표의 기본 위치는 업스트림의 저장 위치 제안자 등록(0줄), 설정 등록은 factory의 `RegisterProfilePrefs`(0줄), factory는 `MainParts::PreProfileInit`에서 만든다.

**Tech Stack:** Chromium `156.0.8078.129`(또는 그때 주 트리의 판) C++·GN/ninja, Views(`MenuButton`, `DialogDelegate`, `Textfield`), `components/bookmarks`, `power_bookmarks::SuggestedSaveLocationProvider`, Rust e2e(`pegboard-core`, 브라우저 쪽 시험 훅), 3c의 `release.sh`, 3d의 `remote-test.sh`.

**Spec:** [2026-12-03-phase3-2-bookmark-profiles-design.md](./2026-12-03-phase3-2-bookmark-profiles-design.md). 앞 문서: [3d 설계](./2026-12-02-phase3d-rebase-design.md)와 [3d 계획](./2026-12-02-phase3d-rebase.md), [3b 설계](./2026-11-25-phase3b-browser-ui-design.md), [browser/README.md](../../browser/README.md), [architecture.md 14절](../architecture.md#14-북마크-프로필).

## Global Constraints

- 설계 2절의 실패 조건이 하나라도 생기면 그 작업은 끝난 것이 아니다: 에이전트 프로필에 무엇이든 바뀐다, 에이전트·페이지가 세트에 닿는 새 길, 기본일 때 업스트림과 다른 동작, 해제된 노드를 가리키는 막대, 북마크를 잃음, 보이지 않는 세트에 별표 저장, 손 패치 60줄 초과나 `//pegboard` 밖 새 파일, 1~3d 보장 약화, 비밀·이름·경로가 저장소에.
- 3d 계획 Global Constraints의 보장 목록을 약하게 만들지 않는다(확인 창 규칙, 시험 훅은 `pegboard_test_hooks` 빌드에만, 배포 빌드의 데몬에 `PEGBOARD_TEST_*` 없음, 업데이트 검증 키와 `Info.plist` 표, 키체인 항목 `Pegboard Safe Storage`, 사람 프로필에 에이전트 표시를 걸지 않기, 구버전 경고 규칙).
- **3d 작업 11·12(보안 판 옮기기)가 언제나 앞선다**(설계 K23). 3-2 도중 새 업스트림 판이 오면 3-2를 멈추고 3d 절차를 먼저 하고, 그 트리에서 3-2 패치를 다시 얹는다. Chromium 빌드는 한 번에 하나(`target/rebase/build.lock`, `lib.sh`의 잠금).
- **게시는 언제나 사용자 승인 뒤.** 깃허브 릴리스, `gh-pages` 푸시, stable 올리기는 컨트롤러가 `--dry-run` 출력과 바뀐 것 요약을 사용자에게 보이고 그 게시를 허락받은 뒤에만 한다(`release.sh advisory`의 상시 승인은 3d 그대로이고 3-2와 상관없다). 키체인 창, 설치본 확인의 사람 몫은 사용자가 한다.
- **저장소에 쓰지 않는 것**: 서명 ID 이름, 팀 ID, 깃허브 소유자, Apple ID, 비밀 키, 홈 디렉터리 경로, 사용자·기기 이름, 시험 기기의 SSH 대상과 디렉터리, Chromium 트리의 실제 경로. 문서에는 "개발 기기", "시험 기기", "주 트리"로 쓴다. 기기 값은 `target/dev.env`와 환경 변수로만.
- **빌드는 언제나 `-j 8`**(`build.sh` 경유, `nice`), 도구 시간 제한에 끊기지 않게 `nohup … &`로 떼어 돌리고 로그 끝의 `== built in …`을 본다. 바꾼 `//pegboard`와 패치는 `out/Pegboard`와 `out/Release` 둘 다 증분 빌드한다(배포 쪽은 작업 4부터).
- **Chromium 작업**은 개발 기기의 주 트리에서 `browser/scripts/{apply,export,build,package-dev,budget}.sh`로 한다. 패치 커밋을 고치거나 더하기 전에 맨 끝의 생성 커밋을 빼고(`git -C <src> reset --hard HEAD~1`), 다시 만드는 것은 `apply.sh`다(`browser/README.md` "패치 고치기"). 새 소스는 `pegboard` 커밋에, 업스트림 수정은 제목이 `pegboard-bookmark-sets.patch`인 커밋 하나에. `patches/series`에서 이 패치는 `pegboard-version-ui.patch` 뒤.
- **개발 기기에서 브라우저를 켜지 않는다.** 실제 브라우저 시험은 시험 기기의 GUI 세션에서 `browser/scripts/remote-test.sh`(3d 작업 7)로: 화면 잠금 풀림(잠겨 있으면 사용자에게 부탁), 원격 데스크톱 연결 끊음, 남은 Pegboard 인스턴스 끔, 클립보드에 서식 없는 글, `--test-threads=1`, 끝나면 남은 agent-browser 정리. 개발 빌드를 띄우는 시험은 언제나 `--use-mock-keychain`, 임시 사용자 데이터 디렉터리, 임시 `PEGBOARD_HOME`.
- **모든 C++ 변경에는 변형 확인**("이 줄을 이렇게 바꾸면 시험 X가 실패한다")을 적고 컨트롤러가 증분 빌드해 시험 기기에서 확인한다. 업스트림 패치의 줄은 하나도 빠짐없이 변형 확인이나 사람 확인 항목에 묶인다(작업 2의 표).
- **패치 예산**: 3d 끝 20개 파일, 139줄. 3-2 증가 **60줄 이하**(어림 약 52). `budget.sh`가 60을 넘기면 멈추고 보고한다. 패치 머리말에 목적과 건드리는 업스트림 파일을 적는다(다른 패치와 같은 꼴).
- **검토**: 작업 2는 구현 검토와 따로 **안전 검토**(해제된 노드, 알림 순서, 기본에서 업스트림과 같음). 작업 1과 3은 **보안 검토**(에이전트 프로필 무영향, 에이전트·페이지가 닿는 길 없음, 시험 훅이 배포 빌드에 없음).
- 문서는 한국어. 커밋 메시지는 영어, 끝에 `Co-Authored-By: <구현한 모델 이름> <noreply@anthropic.com>`. 푸시와 main 병합은 컨트롤러가 한다.

## Review Focus

설계가 암시하지만 시험이 놓치기 쉬운 것. 각 줄의 시험은 괄호 안 작업에 넣었다.

1. **기본에서 한 글자라도 다르다.** 세트를 만들기 전과 기본을 고른 동안 17+4자리가 모두 원래 식과 같은 값이다. `BarFolder`가 서비스 없음·모델 안 읽음·설정 꼴 틀림에서 언제나 `BookmarkBarFolder()`를 돌려준다(작업 1 `resolve_*`, 작업 2 `default_bar_is_upstream`).
2. **해제된 노드.** 보이는 세트, 그 조상(묶음 폴더), 그 안의 폴더를 관리자 길(`model.remove`)로 지울 때 막대 버튼이 지우기 전에 비워진다. 지우는 중 넘침 메뉴가 떠 있는 경우는 사람 확인(작업 2 `removing_the_shown_set_*`, 작업 4).
3. **에이전트 프로필.** 서비스 없음, 선택기 없음, 막대·별표·컨텍스트 메뉴 업스트림 그대로, `Bookmarks`·`Preferences` 파일에 묶음 UUID와 `pegboard.bookmark_sets`가 없음. 시크릿은 원래 프로필을 따르지만 에이전트 프로필의 시크릿도 서비스 없음(작업 1 `agent_profile_*`, 작업 2 `agent_window_bar_is_upstream`, 작업 3 `agent_window_has_no_selector`).
4. **보이지 않는 곳에 저장.** 세트 S에서 별표 → S 안. 최근에 바뀐 폴더가 다른 세트 안이어도 S 안. 기본에서 별표 → 묶음 밖. "북마크바에 추가"는 현재 세트 끝(작업 1 `star_*`, 작업 2 `add_to_bar_*`).
5. **관리자에서의 구조 바꿈.** 묶음 폴더를 옮기거나 이름을 바꿔도 세트가 남고, 세트를 묶음 밖으로 옮기면 세트가 아니고(선택되어 있었으면 기본), 세트 안 폴더는 세트가 아니다(작업 1 `container_*`, `moved_out_*`).
6. **다시 켜도 남고 프로필마다 따로.** 설정은 프로필별, 동기화 표시 없음(작업 1 `selection_survives_restart`, `selection_is_per_profile`).
7. **시험 훅이 배포 빌드에 들어간다.** 배포 프레임워크에 `PEGBOARD_TEST_BOOKMARK_` 문자열이 없다(작업 4).

## 파일 구조

| 파일 | 할 일 | 작업 |
|---|---|---|
| `browser/pegboard/bookmarks/BUILD.gn`, `sets_model.{h,cc}` | 세트 규칙(설계 5.1): 묶음 찾기·만들기, 목록, 해석, 이름 규칙, 만들기·이름 바꾸기·삭제, 저장 위치 | 1 |
| `browser/pegboard/bookmarks/bookmark_sets.{h,cc}` | 서비스·factory·설정 등록·저장 위치 제안자·바뀜 알림(설계 5.2) | 1 |
| `browser/pegboard/bookmarks/strings.h` | 한국어 문구(K1, K19) | 1, 3 |
| `browser/pegboard/browser_parts/main_parts.cc`, `BUILD.gn` | `PreProfileInit`에서 `BookmarkSetsFactory::GetInstance()` | 1 |
| `browser/pegboard/ui/test_hooks.{h,cc}`, `browser/pegboard/bookmarks/test_commands.{h,cc}` | 명령 파일과 기록(설계 5.6) | 1, 2, 3 |
| `browser/pegboard/bookmarks/bar_hooks.{h,cc}` | `BarFolder`, `LayoutBookmarkSetSelector` | 2 |
| `browser/pegboard/bookmarks/set_selector.{h,cc}` | 선택기 뷰(작업 2는 글자와 갱신만, 작업 3에서 메뉴·모양) | 2, 3 |
| `browser/pegboard/bookmarks/set_dialogs.{h,cc}` | 이름 창, 삭제 창 | 3 |
| `browser/patches/pegboard-bookmark-sets.patch`, `patches/series` | `bookmark_bar_view.cc` 17자리 + 갈고리, `bookmark_context_menu_controller.cc` 4자리, `BUILD.gn` 둘 | 2 |
| `browser/pegboard/BUILD.gn` | 맨 위 설명에 `//pegboard/bookmarks` | 2 |
| `crates/pegboard-core/tests/e2e_bookmark_sets.rs`, `crates/pegboard-core/tests/common/…`(필요하면 명령 파일 도우미) | 시험 기기 e2e | 1, 2, 3 |
| `browser/rebase/suites` | `fork-core`가 새 시험 파일을 포함하는지 확인(이미 `-p pegboard-core` 전체) | 4 |
| `docs/plans/phase3-2-notes/manual-check.md` | 사람 확인 목록과 결과 | 4 |
| `browser/rebase/watch`, `browser/scripts/rebase.sh`(보고서에 남은 자리 수 한 줄), `browser/scripts/test_rebase.sh` | 감시 파일, 놓친 자리 세기 | 5 |
| `docs/spike-findings.md`, `docs/architecture.md`, `docs/roadmap.md`, `docs/open-questions.md`, `browser/README.md` | 측정과 결과 | 1~7 |

## 예산 한눈에

| 작업 | 예산(일, 사람·에이전트 시간) | 기계 시간과 기다림 |
|---|---|---|
| 1 세트 규칙과 서비스 | 1.5 | 개발 증분 빌드 약 4번(각 5~15분 [미확인]), 시험 기기 2~3바퀴(각 10~20분) |
| 2 업스트림 패치(막대, 컨텍스트 메뉴) | 2 | 개발 증분 약 6번(변형 확인 포함), 시험 기기 3~4바퀴 |
| 3 선택기 메뉴와 창 | 1.5 | 개발 증분 약 4번, 시험 기기 2바퀴 |
| 4 전체 확인과 사람 확인 | 1 | 배포 증분 1번, 표준 묶음 1~1.5시간, 사람 확인 약 1시간(사용자) |
| 5 리베이스 미리 보기와 감시 | 0.5 | 태그 받기 몇 분, 빌드 없음 |
| 6 canary | 0.5 | `release.sh` 약 5분 + 사용자 승인, 설치 확인 |
| 7 문서 | 0.5 | 없음 |
| 합계 | **약 7.5일** | 증분 빌드 약 15번(개발)과 3번(배포), 빈 상태 빌드 없음. 3d 작업 11·12가 끼면 그만큼(패치 판 하나에 기계 약 3시간) 늦어진다 |

로드맵의 어림(1~2주) 안이다.

---

### Task 1: 세트 규칙과 서비스 (C++, `//pegboard`만, 업스트림 0줄)

**Files:**
- Create: `browser/pegboard/bookmarks/BUILD.gn`, `sets_model.h`, `sets_model.cc`, `bookmark_sets.h`, `bookmark_sets.cc`, `strings.h`, `test_commands.h`, `test_commands.cc`, `crates/pegboard-core/tests/e2e_bookmark_sets.rs`
- Modify: `browser/pegboard/browser_parts/main_parts.cc`, `browser/pegboard/browser_parts/BUILD.gn`, `browser/pegboard/ui/test_hooks.{h,cc}`

**Interfaces:**
- Produces: 설계 5.1의 `pegboard::bookmark_sets::*` 함수, 5.2의 `BookmarkSets`(`Get`, `Selected`, `Select`, `Create`, `Rename`, `Delete`, `Observer::OnShownFolderMayChange`)와 `BookmarkSetsFactory`.
- 시험 훅(설계 5.6): `PEGBOARD_TEST_BOOKMARK_COMMANDS`, `PEGBOARD_TEST_BOOKMARK_LOG`. 이 작업의 명령: `model.*`, `sets.*`, `star`, `allTabs`, `state`(창 부분은 `selector: null`, `buttons`만).

- [ ] **Step 0: 조사 고정.** 주 트리에서 (1) `BookmarkClientBase`의 제안이 고정 폴더(북마크바)일 때 `was_folder_suggested` 메타 정보가 붙는 곳과 저장 꼴(`bookmark_codec.cc`가 고정 폴더의 메타 정보를 쓰는지)을 읽는다(설계 5.2 [미확인]). (2) `third_party/blink/public/devtools_protocol/*.pdl`과 `protocol.json`에서 북마크 도메인이 없는지 검색한다(설계 5.5 [미확인]). (3) `GetParentForNewNodes(model)`(모든 탭 북마크)이 제안자를 거치는지 읽는다. 결과를 보고서에 적고, (1)이 틀리면 설계 5.2의 대안(기본에서는 `nullptr`)으로 간다.
- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
// e2e_bookmark_sets.rs (포크, 시험 훅 빌드, 시험 기기). 모든 시험은 새 사용자 데이터 디렉터리.
#[tokio::test] #[ignore] async fn no_container_until_first_set()          // state: sets [], container null; Bookmarks 파일에 31a36e41-… 없음
#[tokio::test] #[ignore] async fn create_makes_container_in_other()        // sets.create 업무 → container가 other의 마지막 자식, 제목 "북마크 세트", UUID 고정; set 하나
#[tokio::test] #[ignore] async fn names_are_checked()                      // ""·"  "·"기본"·41자·"a\nb"·같은 이름 → error 이유; " 업무 " → "업무"
#[tokio::test] #[ignore] async fn select_and_resolve()                     // select 업무 → selected = 그 UUID; select default → ""
#[tokio::test] #[ignore] async fn resolve_falls_back_to_default()          // Preferences에 꼴 틀린 값·없는 UUID·묶음 밖 폴더 UUID를 넣고 켬 → selected 해석 ""(파일 값은 그대로)
#[tokio::test] #[ignore] async fn selection_survives_restart()             // 업무 선택 → 끄고 같은 디렉터리로 켬 → 업무
#[tokio::test] #[ignore] async fn selection_is_per_profile()               // 사람 프로필 둘: 하나만 업무, 다른 것은 기본
#[tokio::test] #[ignore] async fn container_found_after_rename_and_move()  // model.rename 묶음 "x", model.move 묶음 → bar 안 폴더 아래 → sets 그대로
#[tokio::test] #[ignore] async fn moved_out_set_is_not_a_set()             // 선택한 세트를 model.move로 other로 → sets에서 빠지고 selected 해석 "", 알림 기록
#[tokio::test] #[ignore] async fn nested_folder_is_not_a_set()             // 세트 안 폴더는 sets에 없음
#[tokio::test] #[ignore] async fn delete_move_keeps_every_bookmark()       // 세트(북마크 3, 폴더 1 안에 2) → delete move → other 끝에 같은 폴더, 노드 수와 URL 같음; 선택되어 있었으면 ""
#[tokio::test] #[ignore] async fn delete_with_contents()                   // delete delete → 그 UUID들이 tree에 없음
#[tokio::test] #[ignore] async fn recreate_container_after_manual_delete() // model.remove 묶음 → sets [] → sets.create → 같은 UUID로 다시
#[tokio::test] #[ignore] async fn star_saves_into_selected_set()           // 업무 선택, star → 새 북마크의 부모 = 업무
#[tokio::test] #[ignore] async fn star_prefers_recent_folder_inside_set()  // 업무/하위에 model.add → star → 업무/하위
#[tokio::test] #[ignore] async fn star_ignores_recent_folder_in_other_set() // 개인에 model.add(최근 폴더가 개인) 뒤 업무 선택, star → 업무
#[tokio::test] #[ignore] async fn star_in_default_stays_outside_sets()     // 업무에 model.add 뒤 기본 선택, star → 묶음 밖(bar 또는 최근 폴더)
#[tokio::test] #[ignore] async fn all_tabs_parent_follows_set()            // allTabs → 업무
#[tokio::test] #[ignore] async fn agent_profile_has_no_service()           // 데몬으로 에이전트 프로필 창: state service false; sets.* error "no service"; star → 업스트림 규칙(최근 폴더)
#[tokio::test] #[ignore] async fn agent_profile_files_are_untouched()      // 위 뒤 브라우저를 끄고 에이전트 프로필의 Bookmarks에 31a36e41-… 없음, Preferences에 "bookmark_sets" 없음
#[tokio::test] #[ignore] async fn incognito_follows_the_original()         // 사람 프로필의 시크릿 창에서 state: 같은 selected; sets.select가 원래 프로필에 적용
```

- [ ] **Step 2: `cargo test -p pegboard-core --test e2e_bookmark_sets --no-run`, 그리고 시험이 브라우저 없이 건너뛰는 꼴(다른 e2e처럼 `PEGBOARD_TEST_BROWSER` 없으면 SKIPPED)인지 확인.**
- [ ] **Step 3: 트리에서 구현한다**(생성 커밋을 뺀 뒤 `pegboard` 커밋에, `apply.sh`로 다시). `//pegboard/bookmarks`는 `//pegboard/browser_parts`처럼 `check_includes = false`, `public_deps = [ "//chrome/browser:browser_public_dependencies" ]`, `visibility`를 `//pegboard/*`(작업 2에서 업스트림 두 타깃 추가)로. 시험 명령의 처리는 `#if BUILDFLAG(PEGBOARD_TEST_HOOKS)` 안에만(3b `test_hooks.gni`). 개발 빌드 증분(떼어 돌림, `-j 8`).
- [ ] **Step 4: `package-dev.sh`, 시험 기기에서 `remote-test.sh <앱>`의 사용자 묶음으로 `e2e_bookmark_sets`.** 기대: PASS. 변형:
  - 해석에서 "묶음의 바로 아래" 검사를 빼면(어느 폴더든 세트) → `moved_out_set_is_not_a_set`, `nested_folder_is_not_a_set` 실패.
  - 묶음을 UUID 대신 이름으로 찾으면 → `container_found_after_rename_and_move` 실패.
  - factory가 에이전트 프로필에도 서비스를 만들면 → `agent_profile_has_no_service` 실패.
  - 설정을 동기화 표시로 등록하면 → 시험 대신 코드 검토 항목(동기화 없음. 보고서에 적는다).
  - `SaveLocation`이 언제나 `nullptr`(업스트림) → `star_ignores_recent_folder_in_other_set` 실패.
  - `DeleteSet(kMoveToOther)`가 자식만 옮기고 폴더를 지우면 → `delete_move_keeps_every_bookmark`(같은 폴더 UUID) 실패.
- [ ] **Step 5: 보안 검토**(에이전트 프로필, 시험 훅 경계, 설정 값 읽기). **Step 6: `export.sh`, `budget.sh`(그대로 139줄이어야 한다), 커밋** `feat(browser): bookmark sets service — sets as folders, per-profile selection, save location`

**예산:** 1.5일. 개발 증분 약 4번, 시험 기기 2~3바퀴.

---

### Task 2: 업스트림 패치 — 북마크바가 선택한 세트를 보인다 (C++, `pegboard-bookmark-sets.patch`)

**Files:**
- Create: `browser/pegboard/bookmarks/bar_hooks.{h,cc}`, `browser/pegboard/bookmarks/set_selector.{h,cc}`(이 작업에서는 글자 버튼과 갱신만), `browser/patches/pegboard-bookmark-sets.patch`
- Modify: `browser/patches/series`, `browser/pegboard/bookmarks/BUILD.gn`(`bar_hooks` 타깃과 `visibility`), `browser/pegboard/BUILD.gn`(설명), `browser/pegboard/bookmarks/test_commands.cc`, `crates/pegboard-core/tests/e2e_bookmark_sets.rs`

**Interfaces:**
- Produces: 설계 5.3의 `pegboard::BarFolder(Profile*)`, `pegboard::LayoutBookmarkSetSelector(BookmarkBarView*, Browser*, int x, int y, int height) -> int`.
- 패치(설계 5.3): `chrome/browser/ui/views/bookmarks/bookmark_bar_view.cc` 17자리 + 갈고리 한 줄 + `#include`, `chrome/browser/ui/bookmarks/bookmark_context_menu_controller.cc` 4자리 + `#include`, 두 `BUILD.gn`의 `impl` 타깃 `deps`에 `//pegboard/bookmarks:bar_hooks`. **60줄 이하**. 넘으면 멈추고 보고한다.
- 시험 명령 추가: `bar.addToBar`, `bar.removeFromBar`, `bar.folderMenu`, `bar.overflowMenu`, `state`의 창 부분(`selector` 글자, `focusFirst`, `buttons`, `hidden`).

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[tokio::test] #[ignore] async fn default_bar_is_upstream()                // 세트 없음: buttons = bar의 자식 제목들; 세트 만든 뒤 기본: 같음
#[tokio::test] #[ignore] async fn bar_shows_selected_set()                 // 업무(북마크 a,b) 선택 → buttons [a,b]; 기본 → bar의 것
#[tokio::test] #[ignore] async fn all_windows_switch_together()            // 창 둘 + 시크릿 창 하나: 셋 모두 같은 buttons
#[tokio::test] #[ignore] async fn added_bookmark_appears_in_place()        // 업무 보이는 중 model.add index 0 → buttons 맨 앞(재배치 없이)
#[tokio::test] #[ignore] async fn removed_bookmark_disappears()            // model.remove 업무의 b → buttons [a]
#[tokio::test] #[ignore] async fn moved_within_set_reorders()              // model.move a → 끝 → [b,a]
#[tokio::test] #[ignore] async fn renamed_bookmark_updates()               // model.rename a → "A2" → buttons에 A2
#[tokio::test] #[ignore] async fn sorted_set_reorders_bar()                // model.sort 업무 → 제목 순
#[tokio::test] #[ignore] async fn removing_the_shown_set_falls_back()      // 업무 보이는 중 model.remove 업무 → 충돌 없음, buttons = bar의 것, selector "기본"
#[tokio::test] #[ignore] async fn removing_the_container_falls_back()      // model.remove 묶음 → 같음
#[tokio::test] #[ignore] async fn moving_the_shown_set_out_falls_back()    // model.move 업무 → other → 같음
#[tokio::test] #[ignore] async fn overflow_menu_starts_at_first_hidden()   // 업무에 북마크 40개, 좁은 창: hidden > 0, bar.overflowMenu 항목 = 숨은 것부터
#[tokio::test] #[ignore] async fn folder_menu_of_a_set_folder()            // 업무/폴더 f(자식 x,y): bar.folderMenu f → [x,y]
#[tokio::test] #[ignore] async fn add_to_bar_goes_to_current_set()         // 업무 선택, other의 북마크 n: bar.addToBar n → visible true, 업무 끝으로
#[tokio::test] #[ignore] async fn add_to_bar_hidden_for_current_set_items() // 업무의 a: addToBar visible false, removeFromBar visible true → other로
#[tokio::test] #[ignore] async fn add_to_bar_in_default_is_upstream()      // 기본: bar로, bar 자식이면 숨김
#[tokio::test] #[ignore] async fn selector_is_leftmost_and_first_in_focus() // state: selector "기본", focusFirst true, 선택기 x < 앱 바로가기·북마크 버튼 x
#[tokio::test] #[ignore] async fn agent_window_bar_is_upstream()           // 에이전트 창: selector null, buttons = 에이전트 프로필 bar의 것, 사람 쪽 업무 선택과 상관없음
```

- [ ] **Step 2: FAIL 확인**(작업 1의 앱으로: 창 상태가 기본 막대를 보인다).
- [ ] **Step 3: 트리에서 구현한다.** 생성 커밋을 빼고, `//pegboard/bookmarks`(`bar_hooks`, `set_selector`)는 `pegboard` 커밋에, 업스트림 줄은 새 커밋 `pegboard-bookmark-sets.patch`(머리말: 목적, 파일 넷, "기본이면 모든 자리가 원래 식과 같다", 갈고리 한 줄의 뜻)에. 각 자리는 한 줄을 한 줄로 바꾸고 clang-format이 줄을 늘리면 식을 줄인다(`Profile* p` 지역 변수 같은 것은 줄을 늘리므로 쓰지 않는다). `apply.sh`로 다시 얹고 `budget.sh`로 증가를 잰다. 개발 증분(떼어 돌림).
- [ ] **Step 4: `package-dev.sh`, 시험 기기에서 `e2e_bookmark_sets` 전체(작업 1 포함).** 기대: PASS. **변형(업스트림 줄마다)**: 아래 표의 줄을 원래 식으로 되돌리면 그 시험이 실패한다. 같은 시험이 잡는 줄은 한 번의 빌드로 묶어 확인한다(묶음 A~E, 다섯 번의 증분).

| 묶음 | 줄 (`bookmark_bar_view.cc`, 156 기준) | 되돌리면 실패하는 시험 |
|---|---|---|
| A | 754(배치) | `bar_shows_selected_set` |
| B | 1782(추가), 1804~1805(이동·삭제), 1245(삭제 알림), 1830(바뀜) | `added_bookmark_appears_in_place`, `moved_within_set_reorders`, `removed_bookmark_disappears`, `renamed_bookmark_updates` |
| C | 1291(정렬), 1681·2023(넘침 시작 번호), 543·550(메뉴 버튼) | `sorted_set_reorders_bar`, `overflow_menu_starts_at_first_hidden`, `folder_menu_of_a_set_folder` |
| D | 컨텍스트 메뉴 4자리 | `add_to_bar_goes_to_current_set`, `add_to_bar_hidden_for_current_set_items` |
| E | 갈고리 한 줄 | `selector_is_leftmost_and_first_in_focus`, `removing_the_shown_set_falls_back`(선택기가 없으면 갱신도 없다) |
| 사람 확인 | 524·1045·2004·2236(끌어다 놓기와 넘침 위 놓기), 1594(넘침 버튼 누름), 1459(배경 오른쪽 클릭 대상), 1864(끌기 중 넘침 메뉴) | 작업 4의 사람 확인 목록 1~5번 |

  그 밖의 변형: `OnWillRemoveBookmarks`에서 알리지 않고 `BookmarkNodeRemoved`(지운 뒤)에서 알리면 → `removing_the_shown_set_falls_back`이 실패하거나(충돌) 막대가 지운 노드의 제목을 보인다. 결과를 보고서에 적는다(실패의 꼴이 무엇이든 실패해야 한다).
- [ ] **Step 5: 안전 검토**(설계 6절 위험 2, Review Focus 1·2). **Step 6: `export.sh`, `budget.sh`(증가와 파일별 줄 수), 커밋** `feat(browser): the bookmark bar shows the selected bookmark set (pegboard-bookmark-sets.patch)`

**예산:** 2일. 개발 증분 약 6번(구현 1~2, 변형 5), 시험 기기 3~4바퀴. 첫 증분 빌드 시간(두 `BUILD.gn`을 바꾼 뒤)을 잰다(설계 5.9 [미확인]).

---

### Task 3: 선택기 메뉴와 창 (C++, `//pegboard`만)

**Files:**
- Create: `browser/pegboard/bookmarks/set_dialogs.{h,cc}`
- Modify: `browser/pegboard/bookmarks/set_selector.{h,cc}`, `strings.h`, `BUILD.gn`, `test_commands.cc`, `crates/pegboard-core/tests/e2e_bookmark_sets.rs`

**Interfaces:**
- 설계 5.4: 메뉴(K9), 이름 창, 삭제 창(K11), "북마크 관리자에서 열기". 모양은 막대의 색 ID와 레이아웃 상수, 삭제 창의 "함께 삭제"는 `//pegboard/ui/button_look`의 주의 모양.
- 시험 명령 추가: `selector.menu`, `selector.press`, `dialog.type`, `dialog.press`. 항목·버튼은 사람의 클릭과 같은 함수로 누른다(3b 답 훅의 규칙).

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[tokio::test] #[ignore] async fn menu_lists_default_and_sets_in_order()   // [기본✓, 업무, 개인 | 새 세트…, 세트 이름 바꾸기…(꺼짐), 세트 삭제…(꺼짐), 북마크 관리자에서 열기]
#[tokio::test] #[ignore] async fn menu_follows_manager_reorder()           // model.move 개인 → 묶음 맨 앞 → 메뉴 순서 바뀜
#[tokio::test] #[ignore] async fn pressing_a_set_switches_every_window()   // selector.press 업무 → 모든 창 buttons, selector "업무"
#[tokio::test] #[ignore] async fn new_set_via_dialog()                     // press 새 세트… → dialog.type " 여행 " → press 확인 → sets 끝에 "여행", 모든 창이 "여행"으로 바뀜(K9: 만든 세트로 바로 바꾼다)
#[tokio::test] #[ignore] async fn dialog_rejects_bad_names()               // 빈 이름·같은 이름·"기본": 확인 꺼짐, 이유 글자
#[tokio::test] #[ignore] async fn rename_via_dialog()                      // 업무 선택, 이름 바꾸기 → "일" → selector "일", 폴더 제목 "일"
#[tokio::test] #[ignore] async fn default_cannot_be_renamed_or_deleted()   // 기본 선택: 두 항목 꺼짐, press해도 아무 일 없음
#[tokio::test] #[ignore] async fn delete_dialog_moves_by_default()         // 삭제 → dialog.press 기본 버튼 → other 끝에 폴더, selector "기본"
#[tokio::test] #[ignore] async fn delete_dialog_with_contents()            // dialog.press 함께 삭제 → 노드 없음
#[tokio::test] #[ignore] async fn delete_dialog_cancel_changes_nothing()   // 취소 → tree 그대로
#[tokio::test] #[ignore] async fn manager_item_opens_the_container()       // press 북마크 관리자에서 열기 → 새 탭 주소 chrome://bookmarks/?id=<묶음 id>; 묶음 없으면 꺼짐
#[tokio::test] #[ignore] async fn long_names_are_elided()                  // 40자 이름: selector 너비 ≤ 상한, 접근성 이름은 전체
#[tokio::test] #[ignore] async fn agent_window_has_no_selector()           // 에이전트 창: selector.menu error "no selector"
```

- [ ] **Step 2: FAIL 확인. Step 3: 구현, 개발 증분.**
- [ ] **Step 4: 시험 기기에서 `e2e_bookmark_sets` 전체.** 기대: PASS. 변형: 메뉴 항목의 체크를 언제나 기본에 → `menu_lists_default_and_sets_in_order` 실패; 이름 창이 `CheckName`을 건너뛰면 → `dialog_rejects_bad_names` 실패; 삭제 창의 기본 버튼을 "함께 삭제"로 → `delete_dialog_moves_by_default` 실패; 선택기 생성의 에이전트 검사를 빼면(서비스 없음을 무시하고 버튼만 만듦) → `agent_window_has_no_selector` 실패. 사람이 볼 것: 화면 사진(밝은·어두운)으로 선택기와 두 창(보고서에 붙임).
- [ ] **Step 5: 보안 검토**(창이 사람 창에만, 에이전트 창에 선택기 없음, 시험 명령이 배포 빌드에 없음). **Step 6: `export.sh`, `budget.sh`(작업 2와 같아야 한다), 커밋** `feat(browser): bookmark set selector menu and dialogs`

**예산:** 1.5일. 개발 증분 약 4번, 시험 기기 2바퀴.

---

### Task 4: 전체 확인, 배포 빌드, 사람 확인

**Files:**
- Create: `docs/plans/phase3-2-notes/manual-check.md`
- Modify: `docs/spike-findings.md`("3-2 작업 4")

- [ ] **Step 1: 시험 기기 표준 묶음**: `remote-test.sh <개발 앱>`(기본 묶음 `fork-core`, `fork-cli`. `fork-core`는 `e2e_bookmark_sets`를 포함한다). 기대: 3d 끝의 수 + 3-2의 시험, 실패 0.
- [ ] **Step 2: 배포 빌드 증분**(`build.sh <src> release`, 떼어 돌림) **과 정적 확인**: 프레임워크에 `PEGBOARD_TEST_BOOKMARK_` 없음, `pegboard.bookmark_sets.selected`와 묶음 UUID 있음, 3d의 정적 확인(시험 훅 이름 없음, `Pegboard Safe Storage`) 그대로.
- [ ] **Step 3: 사람 확인 목록을 쓰고 사용자(또는 사용자가 허락하면 시험 기기 GUI 자동화)와 한다.** 개발 앱, 임시 프로필, 시험 기기 GUI 세션:
  1. 웹 페이지의 링크를 업무 세트가 보이는 막대의 두 버튼 사이로 끌어 놓기 → 업무에 그 자리로(524·2004·2236행).
  2. 막대 안 버튼 순서를 끌어 바꾸기, 넘침 `»` 위로 끌고 가 메뉴가 열리고 그 안에 놓기(1045·1864행).
  3. 넘침 `»` 누르기 → 숨은 업무 북마크부터(1594행).
  4. 막대 빈 곳 오른쪽 클릭 → "페이지 추가…" → 편집 창의 폴더가 업무, 저장 위치 업무(1459행).
  5. 업무 폴더 메뉴가 떠 있는 동안 다른 창의 관리자에서 업무 삭제 → 충돌 없음, 메뉴 닫힘 여부 기록(설계 5.3 [미확인]).
  6. 밝은·어두운 화면, 사용자 색 테마에서 선택기 모양. 긴 이름.
  7. 키보드: 막대로 초점(F6/Tab) → 선택기가 처음, 화살표·Return으로 메뉴. VoiceOver가 "북마크 세트: 업무"와 순서를 읽는 자리(설계 6절 위험 5).
  8. 북마크 관리자에서 세트 사이 끌기, 세트 순서 바꾸기 → 선택기 메뉴 순서. 세트 삭제 뒤 관리자의 실행 취소(Cmd+Z) → 세트가 돌아오는지(설계 5.1 [미확인]).
  9. 내보내기(HTML) → 파일에서 "기타 북마크/북마크 세트/업무" 확인. 새 프로필로 가져오기 → 기본(북마크바)으로, 세트 아님. 관리자에서 묶음 폴더 안으로 끌면 세트가 된다(K15).
  10. 앱 메뉴(⋮) "북마크"와 맥 메뉴 막대 "북마크"가 기본을 보인다(K14, 사용자 답에 따라 기록만).
  11. 에이전트 창(데몬으로 연 것)에 선택기가 없다.
- [ ] **Step 4: 결과를 `manual-check.md`와 spike-findings "3-2 작업 4"에 적고 커밋** `docs: phase 3-2 full check and manual checks`

**예산:** 1일(사람 확인 약 1시간은 사용자 일정).

---

### Task 5: 리베이스 미리 보기와 감시

**Files:**
- Modify: `browser/rebase/watch`, `browser/scripts/rebase.sh`, `browser/scripts/test_rebase.sh`, `docs/spike-findings.md`("3-2 작업 5")

- [ ] **Step 1: `watch`에 설계 5.8의 파일을 더한다**(한 줄에 하나, 뜻을 주석으로).
- [ ] **Step 2: `rebase.sh check` 보고서에 "막대 파일의 남은 북마크바 자리" 한 줄**: 새 태그의 `bookmark_bar_view.cc`에 패치를 얹은 결과에서 `BookmarkBarFolder()`, `kBookmarkBarNode`, `BOOKMARK_BAR`가 남은 수(0이 아니면 "사람이 볼 것"). 시험: `test_rebase.sh`에 작은 가짜 파일로 `bar_sites_left_reported`. 네트워크 값이 경로에 들어가지 않게 3d 규칙 그대로.
- [ ] **Step 3: 가장 새 업스트림 태그에 빌드 없이 얹어 본다.** 그때 Extended에 160이 있으면 160, 없으면 가장 새 Stable 태그(`git ls-remote`로 고르고 태그만 `--depth 1`로 받는다). 임시 인덱스에 차례로 `git apply --cached --3way`(3d 작업 2 2단계와 같은 손 절차, 또는 `rebase.sh check`가 그 판을 대상으로 할 수 있으면 그것). 패치마다 `clean | merged | conflict`, 특히 `pegboard-bookmark-sets.patch`의 결과와 남은 자리 수를 적는다. 충돌이면 원인(업스트림의 어떤 바뀜)만 적고 고치지 않는다(실제 옮기기는 3d 작업 12).
- [ ] **Step 4: `shellcheck`, `test_rebase.sh` 통과, 커밋** `build(browser): watch the files bookmark sets rely on; report bar sites left on rebase`

**예산:** 0.5일. 태그 받기 몇 분, 빌드 없음.

---

### Task 6: canary (사용자 승인)

**Files:**
- Modify: `docs/spike-findings.md`("3-2 작업 6")

- [ ] **Step 1: 작업 1~5를 main에 병합한 상태에서 사용자가 터미널에서 `release.sh preflight`.**
- [ ] **Step 2: `nohup release.sh canary <N> …`를 `PEGBOARD_RELEASE_TO=dmg`까지(떼어 돌림). `<N>`은 그때 appcast의 가장 큰 N + 1.** 단계별 시간을 적는다.
- [ ] **Step 3: 멈추고 사용자 승인을 받는다**: `PEGBOARD_RELEASE_FROM=publish release.sh canary <N> --dry-run` 출력, 판, 바뀐 것(북마크 세트, 패치 줄 수, 알려진 한계: 설계 2절 "하지 않는 것"과 7절 답). 승인 뒤 게시.
- [ ] **Step 4: 설치본 확인(사용자가 고른 기기, 사용자의 실제 프로필이므로 사람이 한다)**: 업데이트, About 판, 세트 하나 만들기·전환·브라우저 다시 켜기·기본으로 돌아가기, 기존 북마크가 기본에 그대로. 필요 없으면 그 세트를 지운다(옮기기).
- [ ] **Step 5: stable은 사용자가 정한 때에 승인을 받고 `release.sh stable <N>`. 결과를 적고 커밋** `docs: phase 3-2 canary <N> (bookmark sets)`

**예산:** 0.5일(사람 승인과 설치 확인 포함).

---

### Task 7: 문서

**Files:**
- Modify: `docs/plans/2026-12-03-phase3-2-bookmark-profiles-design.md`(만든 그대로 절), `docs/architecture.md`(14절: 결정 8을 만든 그대로, 이름, Q12 답. 5절 패치 표의 "북마크 프로필" 줄과 예산 합계), `docs/roadmap.md`(3-2 할 일 1~6과 진행 현황 표), `docs/open-questions.md`(Q12 답), `browser/README.md`(새 절 "북마크 세트": 코드 자리, 시험 훅, 패치가 기대는 것, 리베이스 때 볼 것)

- [ ] **Step 1: 만든 그대로를 적는다**(처음 제안과 다른 곳은 "처음 제안은 …"). **Step 2: 숫자 확인**: 패치 예산, 증분 빌드 시간, 시험 수가 spike-findings와 같다. **Step 3: 커밋** `docs: phase 3-2 as built (bookmark sets)`

**예산:** 0.5일.

## 사람이 하는 일 (모아 보기)

- 7절의 답(화면 이름, 선택기 언제나 보이기, 막대 밖 메뉴): 작업 3 전에 있으면 좋다. 없으면 제안값으로 하고 문자열·조건만 나중에 바꾼다.
- 시험 기기 준비(화면 잠금 풀기, 원격 데스크톱 끊기): 작업 1~4의 시험 기기 바퀴마다.
- 사람 확인 11항목(작업 4 3단계): 약 1시간.
- `release.sh preflight`(터미널, 키체인 창), canary 게시 승인, 설치본 확인, stable 승인(작업 6).
