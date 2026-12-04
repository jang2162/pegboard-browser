# 3-2단계 설계: 북마크 프로필 (북마크 세트)

- 작성일: 2026-12-03
- 상태: **작업 1~5 구현(2026-12-03)**, 사람 확인·canary·안전 검토 전. 만든 그대로는 11절. 사용자가 결정을 작성자에게 맡겼다(2026-12-03). 아래 표의 "제안"은 작성자가 정한 것이고 사용자가 고칠 수 있다. 사용자가 정해야 하는 것은 7절에 따로 모았다. 구현하며 처음 제안과 달라지는 곳은 3a~3d처럼 그 자리에 "처음 제안은 …"으로 적는다.
- 기반: [roadmap.md 3-2단계](../roadmap.md#3-2단계-북마크-프로필) 할 일 1~6, [architecture.md 14절](../architecture.md#14-북마크-프로필)(결정 8: 최상위 폴더로 표현하고 북마크바가 보여 줄 폴더를 바꾼다, 사용자 결정 2026-11-11: 선택은 브라우저 프로필 전체), [open-questions.md Q12](../open-questions.md#q12-북마크-프로필의-동작)(나머지는 제안값으로 진행), [architecture.md 5절](../architecture.md#5-chromium-포크-전략)(포크 범위 최소화, 패치 예산), [3b 설계](./2026-11-25-phase3b-browser-ui-design.md)(업스트림 0줄로 거는 방식, 한국어 문구 B14, 브라우저 쪽 시험 훅), [3d 설계](./2026-12-02-phase3d-rebase-design.md)(리베이스 미리 보기, `browser/rebase/watch`, 게시는 승인 뒤), [spike-findings.md](../spike-findings.md) "3a 작업 7"(`-j 8`), "3b 작업 9"(설정 기본값을 keyed service factory로 바꿈), "3d 작업 2"(패치 판 빌드 시간)
- 소스 조사 기준: Chromium `156.0.8078.129`(주 트리의 `pegboard-work`). 줄 번호는 그 태그의 것이다.

## 용어

- **브라우저 프로필**: Chromium의 프로필(쿠키, 설정, 확장 프로그램, 북마크 저장소를 나누는 단위). 사람 프로필과 에이전트 프로필이 있다(architecture.md 결정 6).
- **북마크 세트**: 로드맵과 architecture.md 14절의 "북마크 프로필"이다. 한 브라우저 프로필 안의 북마크 묶음 하나. 화면 이름은 Q12 (라)이고 이 문서는 "북마크 세트"(줄여 "세트")를 제안한다(K1, 7절 1). 코드 이름은 `bookmark_sets`.
- **기본**: 북마크바 폴더 그 자체. 세트를 하나도 만들지 않은 사람은 지금과 똑같다.
- **세트 묶음 폴더**: 세트 폴더들을 담는 폴더 하나("기타 북마크" 아래의 "북마크 세트"). 세트 = 이 폴더의 바로 아래 폴더.

## 1. 의도

사람은 북마크바 하나에 업무용과 개인용 북마크를 섞어 쓴다. 브라우저 프로필을 나누면 로그인과 탭까지 나뉜다. 3-2는 한 브라우저 프로필 안에서 북마크바에 보일 묶음을 바꾸게 한다. 북마크바 맨 왼쪽의 선택기에서 "업무"를 고르면 그 프로필의 모든 창 북마크바가 업무 세트의 북마크로 바뀌고, 탭·로그인·확장 프로그램은 그대로다.

북마크 저장소는 하나 그대로다(결정 8). 세트는 폴더이므로 저장, 북마크 관리자, 검색, 가져오기·내보내기, 그리고 6단계의 동기화가 지금 구조대로 동작한다. 브라우저가 하는 일은 "북마크바가 어느 폴더를 보여 주나"를 고정값에서 선택값으로 바꾸는 것과, 그 선택을 고르는 버튼을 다는 것이다.

이것은 에이전트 기능과 무관한 첫 화면 패치이고, 업스트림에서 자주 바뀌는 북마크바 코드(2,337줄)를 건드린다. 그래서 패치를 "자리마다 한 줄"로 좁히고, 나머지(서비스, 선택기, 창, 저장 위치)는 모두 `//pegboard` 안에서 업스트림의 기존 기능으로 건다.

## 2. 목표, 하지 않는 것, 실패 조건

**목표**
- 사람 프로필의 모든 북마크바 맨 왼쪽에 선택기(`[세트 이름 ▾]`)가 있다. 메뉴에서 기본과 세트들 중 하나를 고르면 그 프로필의 모든 창(시크릿 창 포함)의 북마크바가 함께 그 폴더의 내용으로 바뀐다.
- 메뉴에서 세트를 새로 만들고, 이름을 바꾸고, 지운다. 지울 때는 안의 북마크를 "기타 북마크"로 옮길지 함께 지울지 묻는다.
- 북마크바의 모든 동작(끌어다 놓기, 넘치는 항목 메뉴 `»`, 폴더 메뉴, 이름 바꾸기·정렬의 즉시 반영, 배경의 오른쪽 클릭 "페이지 추가"·"폴더 추가")이 선택한 세트에서 기본에서와 같이 동작한다.
- 별표 버튼(이 탭 북마크)과 "모든 탭 북마크"의 기본 저장 위치가 현재 세트 안이다. 북마크 컨텍스트 메뉴의 "북마크바에 추가"·"북마크바에서 삭제"가 현재 세트를 대상으로 한다.
- 선택은 브라우저 프로필마다 따로, 브라우저를 다시 켜도 남는다. 기존 북마크는 "기본"에 그대로 있다. 세트를 만들기 전에는 북마크 데이터가 한 바이트도 바뀌지 않는다.
- 에이전트 프로필은 아무것도 바뀌지 않는다: 선택기가 없고, 북마크바·별표·메뉴가 업스트림 그대로이고, 그 프로필의 북마크와 설정 파일에 3-2가 쓰는 것이 없다.

**하지 않는 것 (3-2 범위 밖)**
- 앱 메뉴(⋮)의 "북마크" 하위 메뉴, 맥 메뉴 막대의 "북마크" 메뉴, 북마크 사이드 패널, 북마크 관리자를 세트에 맞추기. 이 화면들은 지금처럼 북마크바 폴더(기본)와 기타 북마크를 보이고, 세트는 "기타 북마크/북마크 세트" 아래 폴더로 보인다(K13, 7절 3).
- 주소창 제안과 북마크 검색을 현재 세트로 거르기. 모든 세트가 나온다(Q12 (나) 제안값, K14).
- 선택의 기기 간 동기화(Q12 (다) 제안값: 기기마다 따로), 6단계 동기화 자체.
- 창마다 다른 세트(사용자 결정 2026-11-11로 하지 않음).
- 세트 전환 단축키, 선택기로 끌어다 놓아 다른 세트로 옮기기, 세트별 아이콘·색. 열린 항목.
- 번역. 문구는 한국어 하나(3b B14와 같다).
- 북마크 관련 CDP 메서드나 `Pegboard` 도메인 메서드. 데몬·CLI·MCP는 바뀌지 않는다.

**실패 조건 (동작해도 이렇게 되면 실패)**
- 에이전트 프로필에 선택기가 보이거나, 그 북마크바·별표·컨텍스트 메뉴의 동작이 업스트림과 다르거나, 그 프로필의 `Bookmarks`·`Preferences` 파일에 세트 묶음 폴더나 `pegboard.bookmark_sets.*` 값이 생긴다.
- 에이전트(CDP, 세션 프록시, `Pegboard` 도메인, MCP)나 웹 페이지가 사람 프로필의 세트 선택을 바꾸거나 읽을 새 길이 생긴다.
- 세트를 만들기 전, 또는 기본을 고른 동안의 북마크바 동작이 업스트림과 한 곳이라도 다르다(패치의 모든 자리는 기본에서 원래 식과 같은 값이어야 한다).
- 보이는 세트(또는 그 조상)가 지워질 때 북마크바가 해제된 노드를 가리킨다(충돌, 잘못된 버튼). 북마크 관리자, 확장 프로그램 API, 가져오기 어느 길로 지워도 같다.
- 북마크를 잃는다: 세트 삭제의 "옮기기"가 안의 북마크를 하나라도 빠뜨린다, 묶음 폴더나 세트가 사람 몰래 지워지거나 옮겨진다, 가져오기·내보내기에서 세트 안의 북마크가 빠진다.
- 별표가 사람에게 보이지 않는 곳(현재 세트가 아닌 세트)에 저장한다(사람이 버블에서 직접 고른 경우는 예외).
- 업스트림 손 패치 증가가 60줄을 넘는다(K20). 패치가 `//pegboard` 밖에 새 파일을 만든다.
- 1~3d의 보장이 약해진다(3d 계획 Global Constraints의 목록 그대로: 확인 창 규칙, 배포 빌드에 시험 훅 없음, 업데이트 검증, 키체인 항목 이름, 사람 프로필에 에이전트 표시를 걸지 않기, 구버전 경고 규칙).
- 비밀, 홈 디렉터리 경로, 사용자·기기 이름, 시험 기기 주소가 저장소에 들어간다.

## 3. 지금 상황 (소스 조사, `156.0.8078.129`)

**북마크바** (`chrome/browser/ui/views/bookmarks/bookmark_bar_view.cc`, 2,337줄) [확인]
- 막대는 `BookmarkModel`이 아니라 `BookmarkMergedSurfaceService`(로컬과 계정 북마크를 합쳐 보이는 층)를 통해 `BookmarkParentFolder` 값으로 폴더를 다룬다. 이 서비스의 `GetChildren`, `GetChildrenCount`, `GetNodeAtIndex`와 관찰자 알림(`BookmarkNodeAdded/Moved/NodesRemoved/ParentFolderChildrenReordered`)은 고정 폴더뿐 아니라 일반 폴더(`BookmarkParentFolder::FromFolderNode`)에도 그대로 동작한다(`bookmark_merged_surface_service.cc` 218, 484~590행).
- 막대가 "북마크바 폴더"를 가리키는 곳은 17자리다. architecture.md 14절의 "8곳"은 `BookmarkBarFolder()` 호출만 센 것이었다.

| 종류 | 줄 | 하는 일 |
|---|---|---|
| `BookmarkParentFolder::BookmarkBarFolder()` | 524, 754, 1045, 1245, 1594, 1681, 2004, 2236 | 위치의 폴더(넘침 버튼), 배치할 자식 목록, 끌기 중 넘침 메뉴, 삭제 알림, 넘침 버튼 누름, 넘침 메뉴의 시작 번호, 놓기 판정, 놓을 폴더 |
| `… == PermanentFolderType::kBookmarkBarNode` | 543, 1291, 1459, 1782, 1804~1805, 1864, 2023 | 폴더의 메뉴 버튼(넘침), 정렬 알림, 배경 오른쪽 클릭 메뉴의 대상, 추가 알림, 이동·삭제 알림, 끌기 중 메뉴 시작 번호, 폴더 메뉴 시작 번호 |
| `node->parent()->type() == / != BookmarkNode::BOOKMARK_BAR` | 550, 1830 | 막대 위 폴더의 메뉴 버튼(못 찾으면 `CHECK`), 이름·주소가 바뀐 북마크가 막대 위의 것인지 |

- 왼쪽부터의 배치(`Layout`, 684행): 앞 여백 `GetLeadingMargin()`(6px) → 앱 바로가기 → 관리 북마크 버튼 → 저장된 탭그룹 막대와 구분선 → 북마크 버튼들 → 넘침 `»` → "모든 북마크"(기타 북마크) 버튼. 자식 뷰 순서는 `Init`(1509행)에서 정해지고 `InsertBookmarkButtonAtIndex`의 DCHECK(2172행)가 앞 넷의 순서를 검사한다.
- `BookmarkAllUserNodesRemoved()`(공개 관찰자 함수)는 버튼을 모두 지우고 다시 배치한다. 배치는 `GetChildren(<막대 폴더>)`에서 버튼을 새로 만든다.
- 맥 북마크바도 이 Views 코드다(Cocoa 막대 없음).

**막대 밖에서 북마크바 폴더를 기본으로 쓰는 곳** [확인]
- 별표(`chrome::BookmarkCurrentTab` → `bookmarks::AddIfNotBookmarked` → `GetParentForNewNodes(model, url)`, `components/bookmarks/browser/bookmark_utils.cc` 553행): 먼저 `model->client()->GetSuggestedSaveLocation(url)`, 없으면 **가장 최근에 바뀐 폴더**. 업스트림의 별표 기본값은 "북마크바"가 아니라 최근 폴더다. 클라이언트(`ChromeBookmarkClient`)는 `power_bookmarks::BookmarkClientBase`이고, 저장 위치 제안자(`SuggestedSaveLocationProvider`)를 공개 함수 `AddSuggestedSaveLocationProvider`로 더 받는다(`bookmark_client_base.h` 70행). 지금 등록된 것은 쇼핑 제안자 하나다(`chrome_bookmark_client.cc` 129행).
- "모든 탭 북마크"(`bookmark_utils_desktop.cc` 462행)도 `GetParentForNewNodes`를 쓴다.
- 북마크 컨텍스트 메뉴(`chrome/browser/ui/bookmarks/bookmark_context_menu_controller.cc`): "북마크바에 추가"(441~451행 옮기기, 746~752행 보이기)와 "북마크바에서 삭제"(453~463행, 754~760행)가 북마크바 폴더를 직접 본다. "페이지 추가"·"폴더 추가"는 메뉴를 연 대상 폴더를 쓴다(막대 배경이면 위 표의 1459행).
- 앱 메뉴의 북마크 하위 메뉴(`views/bookmarks/bookmark_menu_delegate.cc` 329, 999행 등), 맥 메뉴 막대(`cocoa/bookmarks/bookmark_menu_bridge.mm` 134행), 사이드 패널(`bookmarks_page_handler.cc`)도 북마크바 폴더를 직접 쓴다.
- 북마크바를 보일지(`bookmark_bar_controller.cc` 223행)는 북마크가 하나라도 있는지(`HasBookmarks`)로 보므로 세트와 상관없다.

**가져오기·내보내기** [확인]
- 가져오기(`chrome/browser/importer/profile_writer.cc` 130행~): 북마크바 폴더가 비어 있으면 거기에, 아니면 북마크바 안의 새 폴더("…에서 가져옴")에 넣는다. 계정 북마크바가 있으면 그쪽.
- 내보내기(`bookmark_html_writer.cc` 171행): 북마크바, 기타 북마크(와 계정 노드)를 HTML로 쓴다. 메타 정보와 UUID는 쓰지 않는다.

**저장과 등록** [확인]
- `BookmarkModel::AddFolder`는 UUID를 받을 수 있다(`bookmark_model.h` 330행). `GetNodeByUuid(uuid, NodeTypeForUuidLookup)`는 색인으로 찾는다(297행).
- 프로필 설정은 keyed service factory의 `RegisterProfilePrefs`로 업스트림 줄 없이 등록된다. 3b의 `ProfileDefaults`가 `MainParts::PreProfileInit`에서 factory를 만들어 같은 길로 기본값을 바꿨다(spike-findings.md "3b 작업 9"). 3d가 상태를 파일에 둔 것은 Local State(브라우저 전체) 설정이라 이 길이 없었기 때문이다(3d 설계 11절).
- `ChromeBrowserMainExtraParts::PostProfileInit`은 시작 때의 프로필과 그 뒤에 만들어지는 모든 프로필에 불린다(`chrome_browser_main.cc` 694~760행).
- 계정 북마크(계정 저장소)는 구글 로그인 때만 생긴다. 이 빌드는 로그인 기본값이 꺼져 있고 OAuth 클라이언트도 없다(3b B13) → 사람 프로필의 북마크는 로컬 저장소뿐이다.

**패치 예산** [확인: spike-findings.md "3d 작업 2"]: 3d 끝 업스트림 손 패치는 파일 20개, 139줄(`budget.sh`, 추가+삭제).

## 4. 결정 사항

| # | 질문 | 결정 | 누가 |
|---|---|---|---|
| K1 | 화면 이름 | **"북마크 세트"**. 메뉴는 "새 세트…", "세트 이름 바꾸기…", "세트 삭제…", 묶음 폴더 이름은 "북마크 세트". 문자열은 `//pegboard/bookmarks/strings.h` 한 곳에 둬서 바꾸기 쉽게 한다 | 제안(7절 1에서 사용자 확인) |
| K2 | 세트의 표현 | **결정 8 그대로**: 북마크 저장소는 하나, 세트는 세트 묶음 폴더의 바로 아래 폴더, 기본은 북마크바 폴더. 세트 안의 폴더는 보통 폴더다. 세트 순서는 묶음 폴더 안의 순서(북마크 관리자에서 바꿀 수 있다) | 사용자(결정 8 승인) + 제안(세부) |
| K3 | 묶음 폴더 | "기타 북마크" 끝에 폴더 "북마크 세트"를 **고정 UUID `31a36e41-9c43-4ed9-8cc0-03df17ddcb53`**로 만든다. 이름이나 자리가 아니라 UUID로 찾으므로 사람이 이름을 바꾸거나 옮겨도 그대로다. **첫 세트를 만들 때** 만든다(그 전에는 모델을 건드리지 않는다). 마지막 세트를 지워도 묶음 폴더는 남긴다. 사람이 지우면 다음 "새 세트"가 같은 UUID로 다시 만든다 | 제안 |
| K4 | 선택의 저장 | 프로필 설정 **`pegboard.bookmark_sets.selected`**(문자열, 세트 폴더의 UUID. 빈 값 = 기본). 동기화하지 않는 설정으로 등록한다(기기마다 따로, Q12 (다) 제안값). 등록은 서비스 factory의 `RegisterProfilePrefs`(3b `ProfileDefaults`와 같은 길, 업스트림 0줄) | 사용자(프로필 설정 값 하나, 2026-11-11) + 제안(이름, 길) |
| K5 | 지금 보일 폴더의 결정 | **상태 없이 부를 때마다 푼다**: 설정의 UUID → `GetNodeByUuid` → 그 노드가 묶음 폴더의 바로 아래 폴더면 그 폴더, 아니면(값 없음, 꼴이 틀림, 지워짐, 묶음 밖으로 옮겨짐, 모델을 아직 안 읽음) 기본. 서비스가 없는 프로필(에이전트, 게스트, 시스템)은 언제나 기본. 시크릿 프로필은 원래 프로필의 서비스를 쓴다 | 제안 |
| K6 | 북마크바 패치 | `bookmark_bar_view.cc`의 17자리를 **자리마다 한 줄**로 `pegboard::BarFolder(profile)`(K5의 결과, `BookmarkParentFolder`)과 비교·호출로 바꾼다. 기본일 때 그 값은 `BookmarkBarFolder()`이므로 모든 자리가 원래 식과 같은 값이 된다. `#include` 한 줄, `BUILD.gn` 의존 한 줄 | 제안 |
| K7 | 바뀜을 막대에 알리기 | 서비스가 "보일 폴더가 바뀔 수 있는 일"(설정 바뀜, 보이는 세트나 그 조상의 삭제 **직전**(`OnWillRemoveBookmarks`), 보이는 세트가 묶음 밖으로 옮겨짐, 묶음 폴더 아래의 이름·구조 바뀜)을 알리면, 각 막대의 선택기(서비스 관찰자)가 그 막대의 `BookmarkAllUserNodesRemoved()`(공개 함수: 버튼을 비우고 다시 배치)를 부르고 선택기 글자를 고친다. 삭제는 노드가 해제되기 전에 버튼을 비운다 | 제안 |
| K8 | 선택기의 자리 | 북마크바 **맨 왼쪽**(앱 바로가기 앞). `Layout`의 앞(앱 바로가기 배치 바로 위)에 갈고리 한 줄 `x = pegboard::LayoutBookmarkSetSelector(this, browser_, x, y, button_height);`: 사람 프로필이면 선택기와 구분선을 (없으면 만들어) 놓고 `x`를 민다. 자식 목록의 **맨 뒤**에 붙이고(업스트림 DCHECK가 검사하는 앞 넷의 순서를 깨지 않게) 초점 순서만 맨 앞으로 옮긴다(`InsertBeforeInFocusList`) | 사용자(북마크바 왼쪽) + 제안(방법) |
| K9 | 선택기의 모양과 메뉴 | `[아이콘 세트이름 ▾]`(버튼 높이는 북마크 버튼과 같음, 이름은 최대 약 12em에서 줄임표) + 세로 구분선. 메뉴: 기본과 세트들(현재 것에 체크) / 새 세트… / 세트 이름 바꾸기… / 세트 삭제… / 북마크 관리자에서 열기(묶음 폴더). 새 세트를 만들면 그 세트로 바로 바꾼다(빈 막대에 끌어 넣기 시작하게). 기본이 선택되어 있으면 이름 바꾸기·삭제는 흐리게. 접근성 이름 "북마크 세트: <이름>". **사람 프로필에서는 언제나 보인다**(세트가 없어도: 첫 세트를 만드는 입구다) | 제안(7절 2) |
| K10 | 이름 규칙 | 앞뒤 공백을 지우고 1~40자, 줄바꿈과 제어 문자 거부, 같은 이름의 세트 거부(대소문자 구분), "기본" 거부. 북마크 관리자에서 바꾼 이름은 규칙 밖이어도 그대로 보인다(관리자에서 바꾸는 것은 막지 않는다) | 제안 |
| K11 | 세트 삭제 | 확인 창: "‘<이름>’ 세트를 삭제합니다. 안의 북마크 <n>개는?" 버튼 **기타 북마크로 옮기기**(기본 버튼: 세트 폴더를 통째로 "기타 북마크" 끝으로 옮긴다. 보통 폴더가 되고 북마크는 하나도 지워지지 않는다) / **함께 삭제** / 취소. 지우는 세트가 선택되어 있었으면 기본으로 | 사용자(묻기, architecture 14절) + 제안(통째로 옮기기) |
| K12 | 새 북마크의 기본 위치 | 업스트림의 **저장 위치 제안자에 등록**한다(`BookmarkClientBase::AddSuggestedSaveLocationProvider`, 업스트림 0줄). 규칙: 세트 S를 고른 동안은 "최근에 바뀐 폴더" 중 S 안(S 포함)의 첫 폴더, 없으면 S. 기본을 고른 동안은 최근에 바뀐 폴더 중 묶음 폴더 밖의 첫 폴더(대개 업스트림과 같다). 별표와 "모든 탭 북마크"에 적용되고, 버블·편집 창에서 사람이 고른 폴더가 이긴다 | 사용자(roadmap 할 일 4) + 제안(방법) |
| K13 | "북마크바에 추가/삭제"와 막대 배경 메뉴 | 컨텍스트 메뉴의 "북마크바에 추가"는 현재 세트(또는 기본)의 끝으로, "북마크바에서 삭제"는 현재 세트에서 "기타 북마크"로. 보이기 조건도 현재 세트 기준. `bookmark_context_menu_controller.cc` 네 자리 + `#include` + 의존 한 줄. 막대 배경의 메뉴 대상(1459행)은 K6 안에 있다 | 사용자(roadmap 할 일 4) + 제안 |
| K14 | 다른 화면들 | 앱 메뉴와 맥 메뉴 막대의 "북마크" 메뉴, 사이드 패널, 북마크 관리자, 주소창 제안은 **업스트림 그대로**. 세트는 "기타 북마크/북마크 세트/<이름>" 폴더로 보이고, 북마크 관리자에서 세트 사이로 끌어 옮길 수 있다 | 제안(7절 3) + Q12 (나) 제안값 |
| K15 | 가져오기·내보내기 | 업스트림 그대로. 가져오기는 기본(북마크바 폴더)으로 들어간다. 내보낸 HTML에서 세트는 "기타 북마크/북마크 세트/<이름>" 폴더다. HTML을 다시 가져오면 그 폴더는 세트가 아니다(UUID가 없다): 북마크 관리자에서 묶음 폴더 안으로 끌어 넣으면 세트가 된다(K2) | 제안 |
| K16 | 동기화 (6단계) | 지금은 동기화가 없다(3b). 6단계에서 세트와 북마크는 폴더로 따라가고, 묶음 폴더는 고정 UUID라 기기 사이에 하나로 합쳐질 것으로 본다 [미확인: 6단계 조사]. 선택은 동기화하지 않는다 | 제안 |
| K17 | 에이전트 프로필 | factory가 에이전트 프로필(F10 규칙, `//pegboard/common/agent_profile.h`)·게스트·시스템 프로필에 **서비스를 만들지 않는다** → K5에 따라 언제나 기본, 선택기 없음, 저장 위치 제안자 없음. 설정 이름은 모든 프로필에 등록되지만 값은 사람 프로필에서만 쓴다. CDP·`Pegboard` 도메인에 새 것 없음 | 사용자(에이전트 영향 없음) + 제안 |
| K18 | 코드 자리 | `//pegboard/bookmarks`: 세트 규칙(`sets_model`), 서비스와 factory(`bookmark_sets`), 막대 갈고리와 연결(`bar_hooks`), 선택기와 창(`set_selector`, `set_dialogs`), 문구(`strings.h`). `MainParts::PreProfileInit`이 factory를 만든다. 업스트림 패치는 **하나** `pegboard-bookmark-sets.patch`(머리말에 목적과 파일) | 제안 |
| K19 | 문구 | 한국어 하나, `//pegboard`에 박는다(3b B14) | 제안 |
| K20 | 패치 예산 | 3-2의 손 패치 증가 **60줄 이하**(어림 약 52: 막대 약 38, 컨텍스트 메뉴 약 11, `BUILD.gn` 둘 2~6). 넘으면 멈추고 보고한다 | 제안 |
| K21 | 시험 | 브라우저 쪽 시험 훅(명령 파일과 기록, 시험 훅 빌드에만)으로 시험 기기 e2e `e2e_bookmark_sets`. 업스트림 줄마다 변형 확인. 시험으로 못 하는 것(끌어다 놓기, 넘침 메뉴 화면, 모양, VoiceOver, 북마크 관리자 끌기, 내보내기·가져오기)은 사람 확인 목록 | 제안 |
| K22 | 리베이스 | `browser/rebase/watch`에 이름으로 기대는 업스트림 파일을 더한다(5.8). 끝나기 전에 그때 가장 새 업스트림 태그(160이 나왔으면 160)에 패치를 빌드 없이 얹어 본다(3d 작업 2 2단계의 손 절차) | 사용자(roadmap 할 일 6) + 제안 |
| K23 | 순서 | 3d 작업 11(156 패치 판)·12(160)는 보안 일이라 **언제나 앞선다**. 3-2는 그때의 주 트리(`pegboard-work`) 위에서 하고, 빌드 잠금(`target/rebase/build.lock`)을 따른다. 160 옮기기가 3-2 중간에 오면 멈추고 160에서 다시 얹는다 | 제안 |
| K24 | 배포 | 다음 canary(`<그때 판>-pb.<N>`)에 넣어 `release.sh`로 낸다. **게시는 사용자 승인 뒤**. stable은 사용자가 canary를 며칠 써 본 뒤 승인으로 | 사용자(release.sh, 승인) |
| K25 | 검토 | 작업 2(업스트림 패치, 노드 수명)는 구현 검토와 따로 **안전 검토**(해제된 노드, 알림 순서, 기본에서 업스트림과 같음). 작업 1·3은 에이전트·페이지가 닿는 길이 없는지 보는 가벼운 보안 검토 | 제안 |

### 접근 방식

**세트를 어디에 두나 (K2, K3)**

| 길 | 장점 | 단점 |
|---|---|---|
| **A. 폴더 (선택, 결정 8)** | 저장·관리자·검색·가져오기·내보내기·동기화가 그대로. 막대는 보일 폴더만 바꾼다 | 세트가 관리자와 메뉴에 폴더로 보인다. 막대 패치가 자리 17개 |
| B. 세트마다 `BookmarkModel` | 완전히 나뉜다 | 저장, 동기화, 관리자, 가져오기, 확장 API가 모두 "모델 하나"를 전제한다. 혼자 유지할 패치가 아니다(결정 8의 버린 대안) |
| C. 바꿀 때 북마크바 내용을 맞바꾸기 | 막대 패치 0줄(선택기만) | 바꿀 때마다 대량 이동. 6단계에서 다른 기기의 북마크바까지 바뀐다(선택을 기기마다 따로 둘 수 없다). 중간에 끊기면 섞인다 |
| D. 북마크바 폴더 안에 두고 메타 정보로 걸러 보이기 | 폴더가 늘지 않는다 | 막대의 번호(놓기 위치, 넘침 시작 번호)를 거른 목록과 실제 목록 사이에서 바꿔야 한다. 관리자에서는 모두 섞여 보인다. 패치가 크다 |

**묶음 폴더를 어떻게 알아보나 (K3)**: 고정 UUID(선택) / 메타 정보 키(내보내기에서 사라지는 것은 같고, 6단계에서 두 기기가 각자 만든 묶음이 둘로 남는다) / 이름(사람이 바꾸면 잃는다).

**선택을 어디에 두나 (K4)**: 프로필 설정(선택, 업스트림 0줄로 등록 가능) / 묶음 폴더의 메타 정보(6단계에서 동기화되어 기기마다 따로 둘 수 없다) / 프로필 디렉터리의 파일(3d식. 설정 등록 길이 있으니 필요 없다).

**막대를 어떻게 바꾸나 (K6)**

| 길 | 장점 | 단점 |
|---|---|---|
| **자리마다 한 줄 (선택)** | 읽으면 바로 뜻이 보인다. 리베이스 충돌이 나도 자리마다 같은 꼴로 푼다 | 약 38줄. 업스트림이 새 자리를 더하면 놓친다(5.8 watch와 시험으로 본다) |
| 매크로로 `BookmarkBarFolder`를 덮기(Brave `chromium_src` 식) | 줄이 적다 | `kBookmarkBarNode` 비교 7자리는 덮을 수 없다. 읽는 사람이 속는다 |
| `BookmarkMergedSurfaceService`가 북마크바 폴더 대신 세트를 돌려주게 | 막대 패치 0줄 | 사이드 패널, 메뉴, 관리자, 별표까지 모든 화면의 "북마크바"가 바뀐다. 노드의 실제 부모와 화면의 부모가 어긋나 놓기·옮기기가 틀린다 |
| `BookmarkBarView`의 하위 클래스 | 업스트림 파일 수정이 적을 수도 | 가상 함수가 아니다. 만드는 곳(`BrowserView`)도 고쳐야 한다 |

**선택기를 어떻게 다나 (K8)**: `Layout` 갈고리 한 줄(선택) / 생성자(`Init`)에서 붙이고 `Layout`에서 자리를 주는 두 줄(같은 효과, 한 줄 더) / 도구 모음 버튼(업스트림 0줄로 가능하지만 요구가 "북마크바 왼쪽"이다) / 막대 위에 겹친 창(크기·테마·초점을 따로 맞춰야 한다).

**별표의 기본 위치 (K12)**: 저장 위치 제안자(선택, 업스트림 0줄, 업스트림의 "사람이 버블에서 다른 폴더를 고르면 그 폴더를 존중" 규칙이 그대로) / `GetParentForNewNodes` 패치(2~4줄, `components/`를 건드림) / 그대로 두기(최근 폴더가 다른 세트 안이면 보이지 않는 곳에 저장된다: 실패 조건).

## 5. 설계

### 5.1 세트 규칙 (`//pegboard/bookmarks/sets_model.{h,cc}`)

`BookmarkModel`만 쓰는 함수들. 화면과 프로필을 모른다.

```cpp
namespace pegboard::bookmark_sets {
inline constexpr char kContainerUuid[] = "31a36e41-9c43-4ed9-8cc0-03df17ddcb53";
// 묶음 폴더(로컬 저장소에서 kContainerUuid). 없으면 nullptr.
const bookmarks::BookmarkNode* FindContainer(const bookmarks::BookmarkModel&);
// 세트들: 묶음 폴더의 바로 아래 폴더, 그 순서대로. 묶음이 없으면 빈 목록.
std::vector<const bookmarks::BookmarkNode*> ListSets(const bookmarks::BookmarkModel&);
// `uuid`가 가리키는 세트. 세트가 아니면(없음, 꼴 틀림, 묶음 밖, 폴더 아님) nullptr.
const bookmarks::BookmarkNode* ResolveSet(const bookmarks::BookmarkModel&, std::string_view uuid);
// 이름 규칙(K10). 맞으면 다듬은 이름, 아니면 이유.
base::expected<std::u16string, NameError> CheckName(const bookmarks::BookmarkModel&,
                                                     std::u16string_view name,
                                                     const bookmarks::BookmarkNode* renaming);
const bookmarks::BookmarkNode* CreateSet(bookmarks::BookmarkModel&, const std::u16string& name);  // 묶음이 없으면 만든다(K3)
void RenameSet(bookmarks::BookmarkModel&, const bookmarks::BookmarkNode* set, const std::u16string& name);
enum class DeleteMode { kMoveToOther, kDeleteContents };
void DeleteSet(bookmarks::BookmarkModel&, const bookmarks::BookmarkNode* set, DeleteMode);
// K12: 새 북마크를 둘 폴더. `set`이 nullptr이면 기본.
const bookmarks::BookmarkNode* SaveLocation(bookmarks::BookmarkModel&, const bookmarks::BookmarkNode* set);
}
```

- `CreateSet`은 묶음 폴더를 `AddFolder(other_node, end, u"북마크 세트", nullptr, nullopt, Uuid(kContainerUuid))`로 만든다. 같은 UUID의 노드가 이미 있는데 폴더가 아니거나 로컬 저장소가 아니면 만들지 않고 실패를 돌려준다(이상한 상태를 고치려 하지 않는다).
- `DeleteSet(kMoveToOther)`는 세트 폴더 하나를 `Move(set, other_node, end)`. 이름이 기타 북마크의 다른 폴더와 겹쳐도 그대로 둔다(업스트림 관리자와 같다).
- 모든 변경은 `BookmarkModel`의 공개 함수로만 한다(실행 취소 서비스가 기록한다 [미확인: 관리자의 실행 취소로 세트 삭제가 되돌려지는지, 작업 4 사람 확인]).

### 5.2 서비스 (`//pegboard/bookmarks/bookmark_sets.{h,cc}`)

```cpp
namespace pegboard {
class BookmarkSets : public KeyedService,
                     public bookmarks::BaseBookmarkModelObserver,
                     public power_bookmarks::SuggestedSaveLocationProvider {
 public:
  static BookmarkSets* Get(Profile* profile);     // 시크릿 → 원래 프로필. 에이전트·게스트·시스템 → nullptr
  const bookmarks::BookmarkNode* Selected() const; // K5. nullptr = 기본
  void Select(const bookmarks::BookmarkNode* set);  // nullptr = 기본
  // 5.1 함수들을 감싸고, 바뀌면 관찰자에게 알린다.
  base::expected<const bookmarks::BookmarkNode*, NameError> Create(std::u16string_view name);
  ...
  class Observer : public base::CheckedObserver { virtual void OnShownFolderMayChange() = 0; };
};
class BookmarkSetsFactory : public ProfileKeyedServiceFactory { ... };
}
```

- factory: `ProfileSelections`는 일반 프로필 → 자기, 시크릿 → 원래 프로필, 게스트·시스템 → 없음. `BuildServiceInstanceForBrowserContext`가 에이전트 프로필(`IsAgentDirectoryName(profile->GetBaseName())`)이면 `nullptr`. `DependsOn(BookmarkModelFactory)`. `RegisterProfilePrefs`가 `pegboard.bookmark_sets.selected`(빈 문자열, 동기화 표시 없음)를 등록한다. `MainParts::PreProfileInit`에서 `BookmarkSetsFactory::GetInstance()`를 불러 첫 프로필보다 먼저 등록한다(3b `ProfileDefaults::Register`와 같다). 서비스는 `ServiceIsCreatedWithBrowserContext() = true`(저장 위치 제안자를 일찍 등록하려고).
- 저장 위치 제안자: 생성 때 `static_cast<power_bookmarks::BookmarkClientBase*>(model->client())->AddSuggestedSaveLocationProvider(this)`, `Shutdown()`에서 뺀다. 크롬에서 클라이언트는 언제나 `ChromeBookmarkClient`다(`chrome/browser/bookmarks/bookmark_model_factory.cc`) [확인]. `GetSuggestion(url)` = `SaveLocation(model, Selected())`. `GetBackoffTime()` = 0(사람이 옮긴 직후에도 다음 별표는 다시 세트로), `GetFeatureNameForMetrics()` = `"PegboardBookmarkSets"`.
  - 업스트림 부작용: 제안이 쓰이면 그 폴더에 메타 정보 `was_folder_suggested`가 붙는다(`bookmark_client_base.cc` 156행). 기본을 고른 동안 돌려주는 폴더가 북마크바 같은 고정 폴더일 수 있다 [미확인: 고정 폴더에 그 메타 정보를 붙여도 저장·관리자에 문제가 없는지. 작업 1에서 시험으로 본다. 문제가 있으면 기본일 때는 고정 폴더 대신 `nullptr`을 돌려주고 업스트림 규칙에 맡긴다].
- 바뀜 알림(K7): 설정 관찰(`PrefChangeRegistrar`) → 알림. 모델 관찰: `OnWillRemoveBookmarks(parent, i, node)`에서 지금 보이는 세트가 `node`이거나 그 아래면 **먼저 알리고**(막대가 버튼을 비운다) 설정을 비운다. `BookmarkNodeMoved`에서 보이는 세트가 묶음 밖으로 나갔거나 묶음 폴더 자체가 옮겨졌으면 알림(K5는 묶음의 바로 아래인지만 보므로 묶음이 옮겨진 것은 상관없지만 선택기 글자를 위해 알린다). 묶음 폴더 아래의 `BookmarkNodeChanged`(이름), 추가·삭제·정렬(메뉴 목록)도 알림. `BookmarkAllUserNodesRemoved`는 막대가 스스로 처리하고 설정은 다음 해석에서 기본이 된다.
- 설정의 값은 꼴(UUID 소문자 36자)이 틀리면 기본으로 보고 지우지 않는다(사람이 손으로 고친 값이 다음 판에서 뜻을 가질 수 있다. 읽기만 엄격히).

### 5.3 막대 패치 (`pegboard-bookmark-sets.patch`, K6, K8, K13)

`//pegboard/bookmarks/bar_hooks.h`:

```cpp
namespace pegboard {
// 이 프로필의 북마크바가 보여 줄 폴더(K5). 서비스가 없거나 기본이면 BookmarkBarFolder().
BookmarkParentFolder BarFolder(Profile* profile);
// BookmarkBarView::Layout의 맨 앞: 사람 프로필이면 선택기와 구분선을 (없으면 만들어) 놓고
// 다음 x를 돌려준다. 선택기가 서비스의 관찰자로 그 막대의 갱신을 맡는다(K7). 아니면 x 그대로.
int LayoutBookmarkSetSelector(BookmarkBarView* bar, Browser* browser, int x, int y, int height);
}
```

`bookmark_bar_view.cc` 바꿈(3절 표의 17자리, 식은 모두 "기본이면 원래와 같음"):
- `BookmarkParentFolder::BookmarkBarFolder()` 8곳 → `pegboard::BarFolder(browser_->GetProfile())`.
- `x.as_permanent_folder() == PermanentFolderType::kBookmarkBarNode` 6곳 → `x == pegboard::BarFolder(browser_->GetProfile())`(`!=`도 같은 꼴). 543행은 `type == kBookmarkBarNode` → `folder == pegboard::BarFolder(…)`.
- 1459행 `target = kBookmarkBarNode` → `target = chrome::ToNodeId(pegboard::BarFolder(…))`.
- 550행 `node->parent()->type() == BookmarkNode::Type::BOOKMARK_BAR` → `pegboard::BarFolder(…).HasDirectChildNode(node)`, 1830행 `!= BOOKMARK_BAR` → 그 부정. 550행을 그대로 두면 세트가 보이는 동안 기본 막대의 폴더에 대해 버튼을 찾다가 `CHECK`로 멈출 수 있다(그 반대도).
- `Layout`의 앱 바로가기 배치 바로 위 한 줄(K8), `#include "pegboard/bookmarks/bar_hooks.h"`.

`bookmark_context_menu_controller.cc` 바꿈(K13): 445·447행의 `BookmarkBarFolder()` → `pegboard::BarFolder(profile_)`, 749행 `node->parent()->type() == BOOKMARK_BAR` → `pegboard::BarFolder(profile_).HasDirectChildNode(node)`, 757행은 그 부정, `#include` 한 줄.

`BUILD.gn` 둘: `chrome/browser/ui/views/bookmarks:impl`과 `chrome/browser/ui/bookmarks:impl`의 `deps`에 `//pegboard/bookmarks:bar_hooks`. `//pegboard/bookmarks`는 `//pegboard/browser_parts`처럼 `//chrome/browser` 헤더를 의존 선언 없이 쓰고(순환 의존 회피) `check_includes = false`, `visibility`는 그 두 타깃과 `//pegboard/*`로 좁힌다.

- **막대와 서비스의 연결**: 따로 연결 객체를 두지 않고 선택기 뷰 자체가 서비스 관찰자다. `OnShownFolderMayChange()`에서 (1) 부모 막대의 `BookmarkAllUserNodesRemoved()`를 부르고 (2) 자기 글자를 고친다. 선택기는 막대가 처음 배치될 때 생기므로 화면에 나온 모든 사람 프로필 막대에 하나씩 있다. 막대가 없어지면 선택기도 없어지고 관찰도 끝난다(`ScopedObservation`).
- **삭제 순서**: `OnWillRemoveBookmarks`(노드가 살아 있음) → 선택기 → `BookmarkAllUserNodesRemoved()`가 `bookmark_buttons_`를 비운다(동기) → 모델이 노드를 지우고 `BookmarkMergedSurfaceService`가 막대에 `BookmarkNodesRemoved(묶음 또는 기타 북마크)`를 알린다(막대 폴더가 아니므로 무시) → 다음 배치에서 `BarFolder`가 기본으로 풀린다. 서비스는 모델 관찰자로 등록되고 막대는 합침 서비스의 관찰자이므로 "삭제 직전" 알림은 언제나 막대보다 먼저 온다 [미확인: 합침 서비스가 `OnWillRemoveBookmarks`를 막대에 넘기지 않는 것은 확인, 순서 전체는 작업 2의 시험으로].
- **넘침과 메뉴**: 넘침 메뉴·폴더 메뉴(`BookmarkMenuController`)는 일반 폴더도 받는다(위 표의 543, 1681, 1864, 2023행이 그 연결이다). 메뉴가 떠 있는 동안 보이는 세트가 지워지면 업스트림 처리(`BookmarkNodesRemoved`의 메뉴 닫기)에 기대지 않고 선택기 알림에서 `HideFolderMenuForFolder`가 아니라 막대 갱신만 한다. 메뉴는 모달이라 그 사이 전환은 다른 창이나 관리자에서만 생긴다 [미확인: 그때 메뉴가 닫히는지, 사람 확인 목록].

### 5.4 선택기와 창 (`//pegboard/bookmarks/set_selector.{h,cc}`, `set_dialogs.{h,cc}`)

- `SetSelector : views::MenuButton`(또는 `LabelButton` + `MenuRunner`). 아이콘은 업스트림 벡터 아이콘 중 하나(예: 폴더 아이콘), 색은 북마크 버튼과 같은 색 ID(`kColorBookmarkBarForeground` 등)로 테마를 따른다. 버튼 높이·여백은 `GetLayoutConstant(kBookmarkBarButtonHeight/Padding)`. 구분선은 `views::Separator`(세로)로 같은 자리에 놓는다.
- 메뉴(`ui::SimpleMenuModel`): K9. 항목의 동작은 서비스 함수 하나씩이고, 시험 훅도 같은 함수를 부른다.
- 이름 창(`set_dialogs`): `views::DialogDelegate` + `Textfield`, 제목 "새 세트"/"세트 이름 바꾸기", 확인 버튼은 `CheckName`이 맞을 때만 켜지고 틀리면 이유 한 줄. 사람 창의 창 모달(브라우저 창에 붙음). 확인 창 규칙(3b 4.5)과 다르게 초점을 가져가는 것이 맞다(사람이 연 창이다).
- 삭제 창: K11의 세 버튼, 기본 버튼은 "기타 북마크로 옮기기"(`Return`), "함께 삭제"는 기본 버튼이 아니고 3b 버튼 모양(`//pegboard/ui/button_look`)의 주의 색.
- "북마크 관리자에서 열기": `chrome://bookmarks/?id=<묶음 폴더 id>`를 새 탭으로(묶음이 없으면 흐리게).
- 문구(`strings.h`, 한국어): 기본, 북마크 세트, 새 세트…, 세트 이름 바꾸기…, 세트 삭제…, 북마크 관리자에서 열기, 이름 규칙의 이유 넷, 삭제 창의 질문과 버튼 셋.

### 5.5 에이전트 프로필과 사람 경계 (K17)

- 서비스가 없으므로: `BarFolder` = `BookmarkBarFolder()`(17자리 모두 원래 식), `LayoutBookmarkSetSelector`는 `x` 그대로(선택기 없음), 저장 위치 제안자 없음(별표는 업스트림 규칙), 컨텍스트 메뉴 두 항목은 원래 식.
- 설정 이름은 모든 프로필의 레지스트리에 기본값으로 있지만 `Preferences` 파일에는 기본값과 다른 값만 쓰이므로 에이전트 프로필 파일에는 나타나지 않는다(작업 1 시험).
- 에이전트가 사람 프로필의 세트에 닿는 길: CDP에는 북마크 메서드가 없고 [미확인: architecture.md 14절. 작업 1에서 156의 `protocol.json`을 한 번 검색해 확인], 세션 프록시는 에이전트 프로필의 타깃만 통과시키고, 에이전트 프로필의 확장 프로그램은 사람 프로필의 북마크 API에 닿지 않는다. 3-2는 새 메서드를 더하지 않는다.
- 사람 프로필의 확장 프로그램(예: 북마크 확장)은 `chrome.bookmarks`로 묶음 폴더와 세트를 바꿀 수 있다. 그것은 사람이 설치한 확장의 권한이고 K5·K7이 어떤 바뀜도 견딘다.

### 5.6 시험 훅 (시험 훅 빌드에만, K21)

3b·3d와 같은 규칙: GN 인자 `pegboard_test_hooks = true`인 빌드에만 있고, 그 빌드에서도 브라우저 자신의 환경에 `PEGBOARD_TEST_HOOKS`가 있어야 한다. 배포 빌드에는 이름조차 없다(작업 4에서 `strings`로 확인).

- `PEGBOARD_TEST_BOOKMARK_COMMANDS=<파일>`: 브라우저가 이 파일을 200ms마다 읽어 새 줄(JSON 한 줄에 명령 하나, `id` 필수)을 차례로 실행한다.
- `PEGBOARD_TEST_BOOKMARK_LOG=<파일>`: 명령마다 결과 한 줄 `{"id", "ok", "error"?, "state"}`.
- `state`: `{"profiles":[{"dir","kind":"person|agent","service":bool,"selected":"<uuid>|","sets":[{"uuid","name"}],"container":"<uuid>|null"}], "windows":[{"profile","incognito":bool,"selector":"<글자>|null","focusFirst":bool,"buttons":["<제목>",…],"hidden":n}]}`. `buttons`는 막대의 북마크 버튼(`BookmarkButton`·`BookmarkFolderButton` 클래스. 뷰 ID `VIEW_ID_BOOKMARK_BAR_ELEMENT`는 앱 바로가기도 같이 쓴다) 중 보이는 것의 글자, `hidden`은 넘친 수.
- 명령(대상 프로필은 `"profile":"<디렉터리 이름>"`, 없으면 가장 최근 사람 창의 프로필):
  - 모델: `model.add {parent, index?, title, url?}`(폴더면 `url` 없음), `model.move {node, parent, index}`, `model.remove {node}`, `model.rename {node, title}`, `model.sort {node}`, `model.tree {}`(UUID·제목·자식). 노드는 UUID 또는 `"bar"`, `"other"`. `BookmarkModel` 공개 함수를 그대로 부른다(관리자와 확장 API가 쓰는 길).
  - 서비스(작업 1): `sets.create {name}`, `sets.rename {set, name}`, `sets.delete {set, mode}`, `sets.select {set|"default"}`, `star {}`(가장 최근 사람 창에서 `IDC_BOOKMARK_THIS_TAB`. 뜬 버블은 닫는다), `allTabs {}`(`GetParentForNewNodes` 결과만 기록. 편집 창은 띄우지 않는다).
  - 막대·메뉴(작업 2): `bar.addToBar {node}`·`bar.removeFromBar {node}`(`BookmarkContextMenuController`를 그 선택으로 만들어 `IsCommandVisible` 결과를 기록하고 `ExecuteCommand`), `bar.folderMenu {node}`(막대의 폴더 버튼 메뉴를 여는 길 `ShowFolderMenu`를 불러 열린 메뉴의 항목 글자를 기록하고 닫는다), `bar.overflowMenu {}`(같은 길로 넘침 메뉴).
  - 선택기(작업 3): `selector.menu {window?}`(메뉴 항목의 글자·켜짐·체크), `selector.press {item}`(메뉴 항목의 동작을 클릭과 같은 함수로), `dialog.type {text}`, `dialog.press {button}`(떠 있는 이름·삭제 창).
  - `state {}`.
- 결과는 실행이 끝난 뒤(막대 배치까지: 명령마다 끝에 `RunUntilIdle`이 아니라 다음 배치를 기다린 뒤) 쓴다 [미확인: 막대 배치가 끝난 것을 아는 방법. 작업 2에서 `views::View::GetWidget()->LayoutRootViewIfNecessary()`를 부르고 쓰는 것으로 시작].
- 시험 쪽(Rust): `crates/pegboard-core/tests/e2e_bookmark_sets.rs`. 포크 시험 훅 빌드를 임시 사용자 데이터 디렉터리로 띄우고(사람 프로필 `Default`), 명령 파일에 쓰고 기록을 기다린다. 에이전트 프로필은 기존 시험처럼 데몬(`Pegboard` 도메인)으로 만들고 창을 연다. 다시 켜기 시험은 같은 디렉터리로 두 번 띄운다.

### 5.7 시험

- **시험 기기, 개발 빌드(시험 훅)**: `e2e_bookmark_sets`(작업 1~3의 시험 목록), 그리고 3d까지의 표준 묶음(`browser/rebase/suites`의 `fork-core`, `fork-cli`)으로 퇴행 없음.
- **변형 확인**: 업스트림 줄마다 "이 줄을 원래대로 되돌리면 시험 X가 실패한다"를 적고 컨트롤러가 증분 빌드로 확인한다. 묶어서 확인할 수 있는 것은 묶는다(같은 시험이 여러 줄을 잡는 경우).
- **사람 확인**(`docs/plans/phase3-2-notes/manual-check.md`, 작업 4에서 씀): 페이지의 링크를 세트가 보이는 막대로 끌어 놓기, 막대 안 순서 바꾸기, 넘침 `»` 메뉴와 그 안으로 끌기, 막대 배경 오른쪽 클릭 "페이지 추가", 밝은·어두운 화면과 테마, 긴 세트 이름, 키보드(Tab·F6)와 VoiceOver의 순서와 이름, 북마크 관리자에서 세트 사이 끌기와 세트 순서 바꾸기, 세트 삭제의 실행 취소, 내보내기 HTML의 모양과 다시 가져오기, 앱 메뉴·맥 메뉴 막대의 북마크 메뉴가 기본을 보이는지(K14), 에이전트 창에 선택기가 없는지.
- **배포 빌드**: 정적 확인(시험 훅 이름 없음), canary 설치본에서 세트 만들기·전환·다시 켜기를 사람이 한 번.

### 5.8 리베이스와 감시 (K22)

`browser/rebase/watch`에 더할 것(패치가 고치는 두 파일은 `check`가 자동으로 넣는다):
- `components/power_bookmarks/core/bookmark_client_base.h`, `suggested_save_location_provider.h`(저장 위치 제안자)
- `chrome/browser/bookmarks/chrome_bookmark_client.h`(클라이언트가 `BookmarkClientBase`인지)
- `chrome/browser/bookmarks/bookmark_parent_folder.h`, `bookmark_merged_surface_service.h`(`BarFolder`의 값과 막대의 데이터 층)
- `chrome/browser/ui/views/bookmarks/bookmark_bar_view.h`(`BookmarkAllUserNodesRemoved`가 공개인지, `Layout` 꼴)
- `chrome/browser/ui/views/frame/browser_view.h`(`bookmark_bar()`), `components/bookmarks/browser/bookmark_model.h`(`AddFolder`의 UUID, `GetNodeByUuid`), `components/bookmarks/browser/bookmark_utils.h`(`GetMostRecentlyModifiedUserFolders`)
- `chrome/browser/ui/views/bookmarks/bookmark_menu_delegate.cc`, `chrome/browser/ui/cocoa/bookmarks/bookmark_menu_bridge.mm`(K14로 그대로 둔 화면. 바뀌면 열린 항목을 다시 본다)

리베이스 때 막대 파일에 `BookmarkBarFolder()`나 `kBookmarkBarNode`가 새로 생기면 놓친 자리다. `rebase.sh check`의 보고서에 그 수를 적는 줄을 더한다(지금 17자리 중 패치가 바꾼 것을 뺀 남은 수가 0이어야 한다).

### 5.9 빌드와 시간

- 업스트림 파일은 `.cc` 둘과 `BUILD.gn` 둘. `BUILD.gn`이 바뀌면 `gn`이 다시 돌지만 컴파일은 그 두 파일과 `//pegboard/bookmarks`, 그리고 링크다. 3b의 `//pegboard`만 고친 증분이 30초~5분이었다. 3-2는 한 번에 5~15분으로 본다 [미확인: 작업 2에서 잰다]. 개발(`out/Pegboard`)과 배포(`out/Release`) 각각.
- 빈 상태 빌드는 없다. 다만 그 사이 주 트리가 새 업스트림 판으로 옮겨지면(3d 작업 11·12) 그 빌드(각 약 1시간 40분)가 먼저다.
- 증분 빌드 어림: 개발 약 15번(구현과 변형 확인), 배포 약 3번(정적 확인, canary).
- 시험 기기: `e2e_bookmark_sets` 한 바퀴 약 10~20분 [미확인], 표준 묶음 약 1~1.5시간(3d 작업 2).

## 6. 위험과 측정할 것

1. **막대 파일의 리베이스 충돌.** 17자리가 자주 바뀌는 UI 코드에 있다. 자리마다 한 줄이라 충돌은 기계적으로 풀리지만, 업스트림이 새 자리를 더하면 조용히 기본을 가리키게 된다. 5.8의 감시와 `e2e_bookmark_sets`가 잡는다. 작업 5에서 가장 새 태그에 얹어 본다.
2. **해제된 노드.** 보이는 세트가 지워질 때의 순서(5.3). 시험과 안전 검토로 막는다. 막대 밖(앱 메뉴 등)은 업스트림 그대로라 새 위험이 없다.
3. **저장 위치 제안자의 부작용**(5.2의 [미확인]). 메타 정보 `was_folder_suggested`가 세트 폴더에 붙는다. 6단계에서 동기화되는 쓰레기 값이 될 수 있다. 문제가 보이면 제안자 대신 `GetParentForNewNodes` 패치(2~4줄)로 바꾸고 사용자에게 알린다.
4. **`BookmarkAllUserNodesRemoved`의 뜻이 바뀐다.** 업스트림이 이 함수에 "모두 지워졌다"는 가정(예: 지표, 애니메이션)을 넣으면 전환이 그것을 부른다. watch에 넣고 리베이스 때 본다. 바뀌면 같은 일을 하는 공개 함수로 옮기거나 막대에 한 줄을 더한다.
5. **선택기를 맨 뒤 자식으로 두는 것.** 그림 순서와 접근성 트리 순서가 자식 순서를 따를 수 있다 [미확인]. VoiceOver가 선택기를 막대 끝에서 읽으면 사람 확인에서 보이고, 그때는 맨 앞에 넣고 업스트림 DCHECK 한 줄을 고칠지(+2줄) 정한다.
6. **사람이 메뉴를 쓰지 않고 관리자에서 구조를 바꾼다.** 묶음 폴더를 지우거나 다른 곳으로 옮기거나 세트 안에 세트를 넣는 경우. K5가 상태 없이 풀어서 어떤 경우에도 기본이나 맞는 세트로 떨어진다. 시험 목록에 넣는다.
7. **6단계 동기화.** 고정 UUID 묶음 폴더가 두 기기에서 합쳐지는지, 지웠다가 같은 UUID로 다시 만들 때 동기화 묘비(tombstone)와 부딪히는지 [미확인]. 6단계 조사 항목으로 넘긴다.
8. **일정.** 3d 작업 11·12가 언제 끼어드는지 모른다. 끼어들면 3-2는 그만큼 밀린다(K23).

## 7. 사용자에게 물을 것

작성자가 정할 수 없거나 화면에 보이는 선택만 모았다. 답이 없으면 괄호 안의 제안으로 진행하고, 게시만은 답 없이 하지 않는다.

1. **화면 이름 (Q12 (라)).** "북마크 세트"(제안) / "북마크 모음" / "스페이스" / 다른 이름. 선택기 메뉴, 확인 창, 기타 북마크 안 묶음 폴더 이름에 쓰인다. 구현 뒤에도 문자열 한 곳만 바꾸면 된다.
2. **선택기를 언제나 보일지.** 제안: 사람 프로필의 북마크바에 언제나 보인다(세트가 없어도 "기본 ▾"). 세트를 쓰지 않는 동안에도 막대 왼쪽에 약 60px를 쓴다. 숨기려면 세트를 처음 만드는 다른 입구(막대 배경 오른쪽 클릭 메뉴에 항목 하나, 업스트림 약 +6줄)가 필요하다.
3. **막대 밖의 북마크 화면.** 제안: 앱 메뉴(⋮)·맥 메뉴 막대의 "북마크" 메뉴와 사이드 패널은 기본(북마크바 폴더)을 그대로 보이고, 세트는 "기타 북마크/북마크 세트" 아래 폴더로 보인다. 그 메뉴도 현재 세트를 따르게 하려면 업스트림 파일 둘에 약 +10줄과 메뉴 갱신 갈고리가 더 든다(열린 항목으로 둔다).
4. **canary와 stable.** 3-2를 담은 canary의 게시(그때 `--dry-run` 출력과 함께 묻는다), 그리고 stable로 올릴 때(제안: canary를 며칠 써 본 뒤).

## 8. 만드는 쪽에 맡긴 것과 정한 값

- 맡긴 것: 선택기 아이콘과 정확한 여백, 이름 창·삭제 창의 배치와 문구 다듬기(뜻은 그대로), 막대 배치가 끝난 것을 기록하는 방법(5.6), 명령 파일 읽기 주기(200ms 안팎), 패치 각 줄의 정확한 꼴(clang-format에 맞추되 줄 수가 늘지 않게).
- 정한 값(제안): 묶음 폴더 UUID `31a36e41-9c43-4ed9-8cc0-03df17ddcb53`, 묶음 폴더 이름 "북마크 세트", 설정 이름 `pegboard.bookmark_sets.selected`, 이름 1~40자, 예약 이름 "기본", 선택기 이름 폭 약 12em, 제안자 물러섬 0초, 패치 증가 60줄 이하, `-j 8`.

## 9. 끝나는 조건

- 2절의 목표가 모두 시험(`e2e_bookmark_sets`)이나 사람 확인 기록으로 고정되어 있고, 실패 조건마다 막는 시험이나 검토가 있다.
- 업스트림 줄마다 변형 확인이 있다. 작업 2는 안전 검토, 작업 1·3은 보안 검토를 받았다.
- 3d까지의 표준 묶음이 3-2를 넣은 개발 빌드에서 통과한다(퇴행 없음). 배포 빌드에 시험 훅 이름이 없다.
- 패치 예산(`budget.sh`)과 증분 빌드 시간, 가장 새 태그에 얹어 본 결과를 spike-findings에 적었다.
- 3-2를 담은 canary를 사용자 승인으로 냈고, 설치본에서 세트를 만들고 바꾸고 다시 켜도 남는 것을 사람이 확인했다.
- `browser/README.md`(북마크 세트 절), architecture.md(14절을 만든 그대로, 5절 패치 표와 예산), roadmap.md(3-2 할 일과 진행 현황), open-questions.md(Q12의 답)를 고쳤다.

## 10. 열린 항목 (3-2 뒤)

- 앱 메뉴·맥 메뉴 막대의 북마크 메뉴, 사이드 패널을 현재 세트에 맞추기(7절 3의 답에 따라).
- 세트 전환 단축키, 선택기로 끌어다 놓아 다른 세트로 옮기기, 세트별 아이콘이나 색.
- 주소창 제안을 현재 세트로 거르는 선택(Q12 (나)의 다른 답).
- 6단계: 묶음 폴더 UUID의 동기화 합치기와 다시 만들기(6절 위험 7), 세트 폴더에 붙는 `was_folder_suggested`.
- 번역(3b B14와 함께).

## 11. 만든 그대로 (2026-12-03, 작업 1~5)

측정과 변형 결과는 [spike-findings.md "3-2단계 측정"](../spike-findings.md#3-2단계-측정).

- **사용자 답 (2026-12-03)**: 화면 이름 "북마크 세트"(K1 그대로), 선택기는 언제나 보인다(K9 그대로), 앱 메뉴·맥 메뉴 막대의 "북마크"는 업스트림 그대로(기본을 보인다, K14 그대로). canary 게시는 나중에 승인으로.
- **K13**: 처음 제안은 `bookmark_context_menu_controller.cc` 네 자리를 현재 세트로 바꾸는 것이었다. 156에서 그 두 명령("북마크바에 추가/삭제")은 북마크바의 오른쪽 클릭 메뉴에 없고 북마크 사이드 패널만 쓴다. 사이드 패널은 K14로 업스트림 그대로이므로, 고치면 세트가 보이는 동안 사이드 패널이 보이는 항목이 아무 일도 하지 않는다. 그래서 그 두 명령은 고치지 않았다. 막대 배경의 오른쪽 클릭 대상(1459행)은 현재 세트라 "페이지 추가"·"폴더 추가"는 세트로 들어간다. 처음 판은 그 메뉴에서 세트의 "이름 바꾸기"·"삭제"가 켜졌다(삭제 창과 이름 규칙을 건너뜀). 안전 검토(2026-12-04, I1) 뒤 컨텍스트 메뉴가 보이는 세트를 고정 폴더처럼 센다(`pegboard::AnyPermanent`, 한 줄): 이름 바꾸기·잘라내기·복사·옮기기·삭제가 꺼진다.
- **안전 검토 반영 (2026-12-04)**: 치명 없음, 해제된 노드나 `CHECK`로 가는 길 없음(지우기 전 알림은 방어). I2: `bookmark_menu_delegate.cc`의 막대 메뉴 닫기 판정 두 자리를 `BarFolder`로, 막대가 넘침 시작 번호를 보이는 폴더의 메뉴에만 알린다("모든 북마크"의 세트 하위 메뉴가 앞 항목을 숨기던 것). 패치 합계 58줄(예산 60 안). 지우기 불변식을 시험 훅의 모델 관찰자(서비스 뒤에 등록)로 고정했다. 그 밖: 기본은 `ClearPref`, 묶음을 만들 수 없을 때 이유 `kUnavailable`, 창은 하나만이고 이미 떠 있으면 앞으로, 창의 시험용 함수는 시험 훅 빌드에만, 제안 물러섬 1ms. 메뉴 모델(`BuildMenuModel`)은 클릭이 쓰므로 그대로 둔다. 묶음 밖으로 옮긴 세트의 설정 UUID는 남는다(다시 넣으면 다시 보인다).
- **K12**: 기본일 때는 묶음이 없거나 업스트림 규칙(최근 폴더 중 제안 표시가 없는 첫 것)이 묶음 밖을 고르면 제안하지 않는다(`nullptr`). 처음 제안("묶음 밖의 첫 최근 폴더")대로 하면 세트를 만들기 전에도 북마크바 폴더에 `was_folder_suggested`가 붙는다.
- **K8**: 갈고리는 `LayoutBookmarkSetSelector(this, x, y, button_height)`(브라우저는 막대에서 얻는다). 막대가 없으면 선택기도 없다: 업스트림은 북마크가 하나도 없으면 새 탭에서도 북마크바를 보이지 않으므로, 북마크가 없는 새 프로필에서는 "북마크바 항상 표시"를 켜기 전까지 선택기가 보이지 않는다(사람 확인 0번, 사용자 판단).
- **K7**: 바뀜 알림은 다시 푼 결과(UUID와 이름)가 지난번과 다를 때만. 보이는 세트(또는 조상)가 지워지기 전에는 설정을 비우고 알린다. 이 "지우기 전" 알림을 빼는 변형은 처음 시험이 잡지 못했고, 검토 뒤 불변식 시험이 잡는다.
- **K18**: `//pegboard/bookmarks`는 대상 셋 `bookmarks`(규칙과 서비스), `bar_hooks`(막대가 의존: 훅, 선택기, 창), `test_commands`(시험 훅). 
- **5.4**: 창은 `views::DialogDelegate`를 직접 가진 `SetDialog`(이 판은 `DialogDelegateView`의 새 사용처를 막았다). "함께 삭제"에 주의 색은 넣지 않았다.
- **5.6**: 시험 훅 명령은 설계 목록에 `window.new`, `window.bounds`, `bar.show`(북마크바 항상 표시)를 더했다. 상태는 막대 배치를 강제한 뒤 쓴다(`Widget::LayoutRootViewIfNecessary`).
- **K22**: 159 미리 보기에서 `pegboard-bookmark-sets.patch`가 한 자리 충돌(`ShowFolderMenuForFolder`가 `ShowFolderMenu(mojom::NodeId)`로 합쳐짐), 같은 한 줄 바꿈으로 풀린다.
- 시험: `e2e_bookmark_sets` 50개(작업 1: 21, 작업 2: 17 — `add_to_bar_*` 셋 대신 `add_to_bar_stays_upstream` 하나, 작업 3: 13).
