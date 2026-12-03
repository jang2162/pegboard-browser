# 3d단계 설계: 유지 (리베이스 자동화, 예행연습, 구버전 경고)

- 작성일: 2026-12-02
- 상태: **설계**. 사용자가 결정을 작성자에게 맡겼다(2026-12-02). 아래 표의 "제안"은 작성자가 정한 것이고 사용자가 고칠 수 있다. 사용자가 정해야 하는 것은 7절에 따로 모았다. 구현하며 처음 제안과 달라지는 곳은 3a~3c처럼 그 자리에 "처음 제안은 …"으로 적는다.
- 기반: [roadmap.md 3단계](../roadmap.md#3단계-chromium-포크-v1) 할 일 10~12, [architecture.md 5절 "업스트림 추적과 리베이스"](../architecture.md#업스트림-추적과-리베이스)(2026-11-10 사용자 결정: 혼자 개발, Extended Stable을 따른다, 보안 수정은 7일 안 목표, 넘기면 구버전 경고), [3c 설계](./2026-11-26-phase3c-release-design.md) 8절(업데이트 멈추기, EdDSA 키가 유일한 신뢰 근거)과 10절(버전 표시와 로고, canary 4로 낸다: 사용자 승인 2026-12-02), [spike-findings.md](../spike-findings.md) "3a 작업 7"(`-j 8`, 커널 패닉), "3a 작업 10 후속"(156용 임시 패치 `clipboard-mac-seqno.patch`, 157 이상에서 지운다), "3c 작업 14"(배포 단계 시간, 패치 예산 129줄)
- 3단계는 3a(포크 뼈대) → 3b(화면 패치) → 3c(배포) → 3d(유지). 앞의 셋은 끝났다. 이 문서는 3d만 다룬다.

## 1. 의도

3c로 Pegboard는 설치하고 업데이트되는 브라우저가 됐다. 그런데 고정한 Chromium `156.0.8078.109`(2026-11-17 Extended Stable)는 이미 뒤처졌다. 2026-12-02 조회로 Extended Stable(맥)에는 `156.0.8078.114`(11-23)와 `156.0.8078.129`(12-01)가 더 나왔고, 둘 다 Chrome Releases 블로그 글에 "Security Fixes"가 있고 Critical 등급 항목이 있다 [확인: 조회]. 새 판을 알아채고, 패치를 얹고, 두 번(개발·배포) 빌드하고, 시험 기기에서 시험하고, 내는 일을 지금은 모두 손으로 한다.

3d는 이것을 정해진 일로 만든다. 개발 기기의 스크립트가 날마다 업스트림 판을 보고, 새 판에 우리 패치가 얹히는지 빌드 없이 미리 본 뒤 보고서를 남긴다(10). 사람(또는 에이전트)이 명령 하나로 트리 옮기기 → 패치 → 두 빌드 → 시험 기기 시험 → 보고서를 돌리고, 결과를 받아들이면 3c의 `release.sh`로 canary를 낸다. 게시는 언제나 사용자 승인 뒤다. 다음 주 버전(160, 아래 3절)으로 실제로 한 번 옮겨 시간과 충돌을 잰다(11). 우리가 보안 수정을 기한 안에 내지 못하면, 설치된 브라우저가 서명된 appcast의 정보로 그것을 사람에게 알린다(12).

3c의 후속인 버전 표시와 로고(About 화면과 `chrome://version`이 `156.0.8078.109-pb.<N> (공식 빌드)`, 로고는 Pegboard)를 맨 앞에 두어 다음 canary(4)에 함께 낸다.

## 2. 목표, 하지 않는 것, 실패 조건

**목표**
- 배포 빌드의 About 화면(`chrome://settings/help`)과 `chrome://version`이 `<Chromium 판>-pb.<N> (공식 빌드)`를 보인다. 개발 빌드는 지금처럼 `<Chromium 판> (개발자 빌드)`다. 웹 UI의 제품 로고가 Pegboard 아이콘이다. 사용자 에이전트 문자열은 바뀌지 않는다.
- `browser/scripts/rebase.sh check`가 Extended Stable(맥)의 새 판을 찾아, 패치 판(같은 주 버전)인지 주 버전인지, 우리가 몇 판·며칠 뒤처졌는지, 새 태그의 커밋이 공개 목록의 커밋과 같은지, 패치 묶음이 새 태그에 얹히는지(패치마다 깨끗함 / 3-way로 얹힘 / 충돌), 임시 패치를 지울 수 있는지, 우리가 기대는 업스트림 파일이 바뀌었는지를 빌드 없이 보고한다. 개발 기기의 launchd가 날마다 돌리고, 알릴 것이 있으면 macOS 알림을 띄운다.
- `browser/scripts/rebase.sh run <판>`이 트리 옮기기 → `apply.sh` → 개발 빌드 → `package-dev.sh` → 시험 기기 시험 → 배포 빌드 → 보고서를 단계로 나눠 돈다. 멈추면 그 단계부터 다시 한다. 충돌은 사람이 풀고 이어 간다.
- `rebase.sh adopt <판>`이 받아들일 브랜치(새 `CHROMIUM_VERSION`, 다시 뽑은 패치, 지운 임시 패치)를 만든다. 그 뒤는 3c `release.sh canary <N>`(사용자 승인)이다.
- 156의 최신 패치 판으로 한 번(지금 스크립트로, 기준 측정), 다음 Extended 주 버전(160 예상)으로 한 번 실제로 옮겨 canary로 낸다. 160에서 `clipboard-mac-seqno.patch`를 지우고 제품 이름 문자열을 다시 만든다. 걸린 시간, 충돌, 패치 줄 수를 기록한다.
- 설치된 배포 앱이 서명된 appcast의 업스트림 정보로, 보안 수정이 기한(제안 14일)을 넘겨도 들어오지 않았거나 업데이트 정보가 오래(제안 21일) 갱신되지 않았으면 사람 창에 모달이 아닌 알림을 띄운다. "업데이트 확인"으로 Sparkle 확인을 부른다.

**하지 않는 것 (3d 범위 밖)**
- CI 러너, 자동 게시. 배포 키와 서명 ID는 개발 기기에만 있다(3c R1). 자동으로 도는 것은 조회와 미리 보기(`check`)뿐이다.
- Stable 채널 따라가기(2주 주기 주 버전). Extended Stable 그대로(5.1).
- 충돌 자동 해결. 충돌은 사람이(또는 에이전트가 사람의 지시로) 푼다.
- `is_official_build = true`, 인텔 맥, 델타 업데이트(3c와 같다).
- agent-browser와 Sparkle 판 올리기 자동화. 둘은 지금처럼 잠금 파일로 손으로 올린다(보고서가 새 판을 알리는 것은 열린 항목).
- 데몬·CLI·MCP에 구버전 상태 보이기(`browser.status`). 열린 항목.
- 깃허브 이슈 등 공개된 곳에 리베이스 보고서를 올리기. 보고서는 개발 기기에만 있다.

**실패 조건 (동작해도 이렇게 되면 실패)**
- 자동으로 도는 단계(`check`, launchd)가 빌드, 서명, 키체인 사용, 깃허브 릴리스, `gh-pages` 푸시 중 하나라도 한다. 사용자 승인 없이 무엇이든 게시된다(`release.sh advisory` 포함).
- 네트워크에서 받은 값(판 문자열, 커밋, 시각, 글 제목)이 꼴 검사 없이 셸 명령, 경로, git 참조 이름에 들어간다.
- 새 태그의 커밋이 공개 목록(chromiumdash)의 커밋과 다른데 그 태그로 빌드한다.
- 빌드가 `-j 8`보다 높은 병렬로 돌거나, 개발 기기에서 Chromium 빌드 둘이 동시에 돈다(두 트리여도).
- 주 버전 리베이스가 지금 내는 트리(주 트리)를 망가뜨려, 그동안 지금 주 버전의 보안 패치 판을 낼 수 없다.
- 업스트림이 고치지 않았는데 임시 패치를 지운다.
- 리베이스 뒤 1~3c의 보장이 약해진다(3c 계획 Global Constraints 목록 그대로: 확인 창 규칙, 배포 빌드에 시험 훅 없음, 업데이트 검증, 키체인 항목 이름, 사람 프로필에 아무것도 걸지 않기 등).
- 구버전 경고: 서명되지 않았거나 서명 뒤 바뀐 피드 정보로 판정한다. 옛 피드를 되풀이해 경고를 끌 수 있다. 에이전트나 페이지가 경고를 띄우거나 끌 수 있다. 경고가 초점을 가져가거나 에이전트 창에 뜬다. 최신 판인데 "늦음" 경고가 뜬다.
- 배포 빌드가 "개발자 빌드"로, 개발 빌드가 "공식 빌드"나 `-pb.<N>`으로 보인다. 사용자 에이전트의 판이 바뀐다.
- 비밀, 서명 ID 이름, 깃허브 소유자, 홈 디렉터리 경로, 사용자·기기 이름, 시험 기기 주소가 저장소에 들어간다.

## 3. 지금 상황 (2026-12-02 조회)

Extended Stable, 맥 (chromiumdash `fetch_releases?channel=Extended&platform=Mac`, VersionHistory API) [확인: 조회]:

| 판 | 나온 때(UTC) | 비고 |
|---|---|---|
| `156.0.8078.109` | 11-17 | 지금 고정한 판(`browser/CHROMIUM_VERSION`) |
| `156.0.8078.114` | 11-23 | 블로그 "Security Fixes", Critical 1 |
| `156.0.8078.129` | 12-01 | 블로그 "Security Fixes", Critical 여럿. 같은 날부터 25% 배포(나머지 75%는 `.114`) |

- 156은 10-07(`.13`)부터 12-01까지 Extended 판이 11번 나왔다. 대개 1주에 한 번, 가끔 두 번이다. 7일 목표를 지키려면 거의 매주 한 번 낸다.
- Extended의 주 버전: 144 → 146 → 148 → 150 → 152 → 156. Chrome의 주 버전 주기가 짧아져(157 이른 Stable 10-21, 158 11-04, 159 11-18, 160 12-09: chromiumdash 일정) Extended는 약 8주마다 주 버전 4개씩 뛴다. **157, 158, 159는 Extended가 되지 않는다.** 다음 Extended 주 버전은 160이고 12월 중순으로 본다 [미확인: 날짜. 152 → 156 전환은 156의 이른 Stable(10-07) 무렵이었다]. architecture.md의 "약 8주마다 주 버전이 바뀐다"는 기간으로는 맞고 번호로는 2가 아니라 4다.
- 태그 `156.0.8078.109`, `.114`, `.129`의 커밋(`git ls-remote`)이 chromiumdash의 `hashes.chromium`과 같다 [확인]. 이것을 태그 교차 확인으로 쓴다(5.3).
- `build/config/mac/mac_sdk.gni`의 `mac_min_system_version`은 156, 159 모두 `13.0`이다 [확인: 태그의 파일]. 160은 모른다. 시험 기기의 macOS가 새 판의 최소보다 낮으면 그 기기에서 시험할 수 없다(5절 위험 6).
- 업스트림 손 패치: 업스트림 파일 18개, +102 −27, 129줄(3c 끝). 그중 `clipboard-mac-seqno.patch`가 2개 파일 +33 −12, 45줄이다.

## 4. 결정 사항

| # | 질문 | 결정 | 누가 |
|---|---|---|---|
| D1 | 무엇을 따라가나 | **Extended Stable(맥) 그대로**. 주 버전은 160(다음 Extended)으로 간다. 157~159는 Extended가 아니므로 건너뛴다. 사용자의 "157 이상의 최신 Extended"는 160이다 | 사용자(2026-11-10, Extended) + 제안(160) |
| D2 | 새 판을 어디서 아나 | **VersionHistory API**(`versionhistory.googleapis.com/v1/chrome/platforms/mac/channels/extended/versions`)를 판 목록의 출처로, **chromiumdash** `fetch_releases`(Extended, Mac)를 나온 때와 커밋의 출처로 쓰고 둘의 판 목록이 맞는지 본다. 태그 커밋(`git ls-remote`·`git fetch`)이 chromiumdash 커밋과 같아야 한다. 하나라도 안 되면 그날은 "확인 못 함"을 보고하고 아무것도 하지 않는다. 비교는 접근 방식 | 제안 |
| D3 | 무엇이 보안 수정인가 | **같은 주 버전의 새 Extended 판은 모두 보안 수정으로 본다.** 156의 최근 판은 블로그 글마다 "Security Fixes"가 있었다. 블로그(Chrome Releases Atom 피드)에서 그 판의 글 주소와 등급별 CVE 수를 보고서에 적지만 판정에는 쓰지 않는다(글이 늦거나 꼴이 바뀌어도 판정이 흔들리지 않게) | 제안 |
| D4 | 어디서, 어떻게 도나 | **개발 기기, 스크립트**(CI 없음, 3c R1과 같은 이유). `check`만 launchd 사용자 에이전트가 날마다 09:30과 로그인 때 돌린다. `run`(빌드·시험)과 `adopt`, 게시는 사람이 시작한다: 빈 상태 빌드는 기기를 몇 시간 `-j 8`로 쓰고, 시험 기기는 화면 잠금 풀림과 원격 데스크톱 끊김이 필요하며, 게시는 언제나 승인이 필요하다 | 사용자(이 기기, CI 없음) + 제안(launchd는 `check`만) |
| D5 | 어느 트리에서 | **패치 판은 주 트리를 옮긴다**(`fetch.sh`가 새 태그로, `apply.sh`가 `pegboard-work`를 다시 만들고 옛 것은 `pegboard-work-prev`). 앞으로만 가므로 옛 판을 다시 빌드할 일이 없다. **주 버전은 둘째 트리**(`PEGBOARD_REBASE_SRC`)에서 한다. 받아들이면 둘째가 주 트리가 되고, 옛 트리는 산출 디렉터리를 지우고 소스를 남겨 다음 주 버전에 다시 쓴다 | 제안 |
| D6 | 빌드 없이 패치를 미리 보는 법 | 주 트리의 깃에 새 태그만 받고(`git fetch --depth 1`, 작업 트리를 건드리지 않음), 임시 인덱스(`GIT_INDEX_FILE`)에 새 태그를 읽어 패치마다 `git apply --cached --3way`를 차례로 얹는다. 결과는 패치마다 `clean`, `merged`(3-way로 얹힘), `conflict`(파일 목록). 문자열 생성(`rebrand-strings.py`)은 `run`에서 본다 | 제안 |
| D7 | 임시 패치 | `browser/patches/temporary`(새 파일)에 `<패치> <업스트림 출처> <지울 조건>` 한 줄씩. `clipboard-mac-seqno.patch crbug.com/568453825 >=157`. `check`는 새 태그에 그 패치가 **거꾸로 깨끗이** 얹히는지(`git apply --cached -R --check`) 본다: 얹히면 업스트림에 같은 변경이 있다는 뜻이다. 조건이 맞고 거꾸로 얹힐 때만 "지움", 조건만 맞으면 "사람이 볼 것"(업스트림이 다른 꼴로 고쳤을 수 있다) | 제안 |
| D8 | 버전에 민감한 업스트림 자리 | `browser/rebase/watch`(새 파일)에 우리가 기대는 업스트림 파일을 적는다: 패치가 건드리는 파일 전부(자동), 그리고 패치 밖에서 이름으로 기대는 것(서명 부품 목록 `chrome/installer/mac/signing/parts.py`와 엔타이틀먼트, `MainParts`가 쓰는 설정·기능 이름이 있는 파일, `mac_sdk.gni` 등). `check`가 옛 태그와 새 태그 사이의 차이 통계를 보고서에 적는다 | 제안 |
| D9 | 빌드 | 개발(`out/Pegboard`)과 배포(`out/Release`)를 **차례로**, 둘 다 `build.sh` 경유 `-j 8`, `nice`. 한 기기에서 Chromium 빌드는 한 번에 하나(잠금 파일 `target/rebase/build.lock`). `run`은 언제나 `nohup … &`로 떼어 돈다 | 사용자(`-j 8`) + 제안 |
| D10 | 시험 | 시험 기기의 GUI 세션에서 `browser/scripts/remote-test.sh`(새로)가 돌린다: SSH로 저장소와 앱을 옮기고, 그 세션의 터미널 앱이 명령 파일을 실행하게 하고(3a부터 쓴 방식), 끝 표시를 기다려 기록을 받아 묶음별 통과·실패 수를 낸다. 시작 전에 화면 잠금, 남은 Pegboard·Chrome for Testing, 클립보드(서식 없는 글)를 본다. 안 되면 사람에게 할 일을 말하고 멈춘다. 묶음은 포크 구성 `pegboard-core` 전체와 `pegboard-cli` 중 포크에서 도는 것(3c 작업 12의 퇴행 명령) | 사용자(시험 기기) + 제안 |
| D11 | 보고서와 알림 | `target/rebase/<판>/report.md`와 `state.json`(깃이 무시하는 `target/`), 가장 최근 것은 `target/rebase/latest.json`. 알림은 macOS 알림(`osascript … display notification`) 한 줄. 새 판이 생기거나, 충돌이 생기거나, 7일 목표를 넘겼거나, 피드 서명이 10일을 넘었을 때만 | 제안 |
| D12 | 받아들이기 | `rebase.sh run`은 이 저장소의 작업 트리를 건드리지 않고 `target/rebase/<판>/repo`(브랜치 `rebase/<판>`의 git worktree)에서 `CHROMIUM_VERSION`을 바꿔 돈다. `adopt`는 그 브랜치에 다시 뽑은 패치와 지운 임시 패치를 커밋한다. 푸시와 main 병합은 사람(컨트롤러)이 한다. 그 뒤 `release.sh canary <N>`은 3c 그대로이고 **게시는 사용자 승인 뒤** | 제안 |
| D13 | 기기 설정 | 저장소에 쓰지 않는 값(트리 두 곳, 시험 기기의 SSH 대상과 디렉터리)은 `target/dev.env`(깃이 무시함)에 둔다. `rebase.sh`, `remote-test.sh`, `release.sh`가 환경 변수가 없을 때 읽는다. 주 버전을 받아들이면 `adopt`가 두 트리 값을 바꾼다 | 제안 |
| D14 | 버전 표시 | 배포 빌드에서 `Info.plist`의 `PegboardVersion`(3c R13, `release.sh`가 이미 넣는다)이 있으면 그 값과 "공식 빌드"를, 없으면 업스트림 그대로("개발자 빌드"). `//pegboard/common/product_version`(새로)이 읽고, `chrome/browser/ui/webui/version/version_ui.cc`의 네 자리(판 두 곳, 공식 여부 두 곳)를 그 함수로 바꾸는 패치 `pegboard-version-ui.patch`, **10줄 이하**. `version_info`와 사용자 에이전트는 건드리지 않는다 | 사용자(표시, 2026-12-02) + 제안(방법) |
| D15 | 로고 | `browser/branding/make-icons.sh`가 `icon.swift`에서 웹 UI 로고 PNG(About 화면의 `current-channel-logo` = `IDR_PRODUCT_LOGO_32`와 그 2배, 그 밖에 Chromium 브랜딩의 `product_logo_*`)도 만들고, `apply.sh`가 문자열 생성과 같은 생성 커밋 `rebrand-strings (generated)`에서 `chrome/app/theme/…/chromium/`의 그 파일들을 덮어쓴다. 손 패치 0줄(그림 파일은 생성 커밋, `budget.sh`가 따로 센다). 정확한 파일 목록은 작업에서 트리의 `theme_resources.grd`로 정한다 | 사용자(로고) + 제안(방법) |
| D16 | 일정 순서 | **canary 4 = 버전 표시·로고 + 156의 최신 패치 판**(지금 스크립트로 손으로 옮김, 자동화의 기준 측정). 그다음 자동화. 그다음 160 예행연습(canary). 156 패치 판이 더 나오면 자동화로 한 번 더 낸다. 리베이스가 막히면 canary 4는 버전 표시만으로 낸다 | 제안 |
| D17 | 구버전 경고의 데이터 | **서명된 appcast**(새 신뢰 근거 없음). 각 항목에 `pegboard:status` 요소(피드 서명 시각, 업스트림 Extended 최근 판과 나온 때 10개)를 둔다. 피드는 통째로 EdDSA 서명되므로(`SURequireSignedFeed`) 이 값도 서명 안에 있다. 브라우저는 Sparkle이 서명을 확인하고 읽은 appcast(위임자 `updater:didFinishLoadingAppcast:`)의 항목 속성에서 이 값을 읽는다 [미확인: Sparkle 2.10.1이 서명 확인 뒤에 위임자를 부르고 항목의 알 수 없는 요소를 속성으로 주는지. 작업 9 첫 단계에서 Sparkle 소스로 확인]. 앱 안의 기준값은 `Info.plist`의 `PegboardUpdateStatus`(묶을 때의 같은 값) | 사용자(서명된 자체 피드 예시) + 제안(꼴) |
| D18 | 판정 | 지금 상태 = 서명 시각이 가장 늦은 것(앱 안 기준값, 지금까지 확인한 피드 중 Local State에 둔 것). **늦음**: 내 Chromium 판보다 큰 업스트림 판 중 가장 이른 것이 나온 지 `W`일 넘음. **오래됨**: 지금 상태의 서명 시각이 `S`일 넘음. 제안 `W` = 14, `S` = 21(7절에서 사용자 확인). 저장한 상태는 서명 시각이 더 늦은 것으로만 바뀐다(옛 피드 되풀이로 되돌릴 수 없다). 7일은 그대로 **우리 일정의 목표**이고 `check`가 넘으면 알린다 | 사용자(7일 목표, 2026-11-10) + 제안(W, S) |
| D19 | 경고 화면 | 3b의 데몬 포기 알림 꼴(`//pegboard/ui/daemon_notice`, 3c에서 버튼 모양 고침): 사람 프로필의 가장 최근 일반 창에 모달이 아닌 자식 창을 비활성으로 띄우고 초점을 가져가지 않는다. 에이전트 창에는 띄우지 않는다. Dock을 튕기지 않는다. 버튼 "업데이트 확인"(Sparkle `checkForUpdates:`)과 "닫기"(기본, 24시간 다시 띄우지 않음, Local State). 판정은 시작 때, 피드를 읽은 뒤, 그리고 한 시간마다. 업스트림 줄 0 | 사용자(3b 알림 재사용) + 제안 |
| D20 | 피드 상태 갱신 | `release.sh`의 `publish`와 `promote`가 피드를 서명하기 전에 `pegboard:status`를 새로 쓴다. 그 사이에는 `release.sh advisory`(새로: 상태만 다시 쓰고 서명·확인·푸시)를 쓴다. 이것도 게시이므로 **사용자 승인 뒤**. `check`가 새 업스트림 판을 찾거나 피드 서명이 10일을 넘으면 보고서와 알림이 `advisory`를 권한다 | 제안 |
| D21 | 패치 예산 | 3d의 손 패치 증가 **10줄 이하**(버전 표시). 160에서 `clipboard-mac-seqno.patch` 45줄을 지운다. 리베이스로 패치가 커지거나 작아진 줄 수는 보고서와 spike-findings에 적는다 | 제안 |
| D22 | 검토 | `check`(네트워크 값 다루기, 자동 실행에 서명·게시 길이 없음), 피드 상태와 `advisory`, 구버전 경고는 구현 검토와 따로 **보안 검토** | 제안 |

**사용자 답 (2026-12-02, 7절의 질문).** 제안을 모두 받아들였다.

- 경고 기한 `W` = 14일, `S` = 21일(D18, 7절 1).
- 공개 appcast에 "업스트림보다 몇 판 뒤인지"(`pegboard:status`)를 싣는 것은 괜찮다(D17, 7절 2).
- `release.sh advisory`(피드 상태만 갱신하는 푸시)는 **미리 허락**(상시 승인)했다. 새 판의 릴리스(canary, stable)는 여전히 매번 승인을 받는다(D20, 7절 3).
- Extended를 그대로 따르고 160을 기다린다(D1, 7절 4).
- 둘째 트리의 디스크(약 80 GB)를 허락했다(D5, 7절 6).
- launchd 등록과 알림 허용은 요청하면 사용자가 한다(D4, 7절 7).

**Sparkle 안전 모드 (2026-12-03, 작업 9 0단계 뒤 결정).** Sparkle 2.10.1은 피드 서명 확인이 `SUSignedFeedFailureExpirationInterval`(기본 20일) 넘게 실패하면 키 바꾸기 대비로 서명 없는 피드를 해석해 위임자에게 넘긴다(그때 `SUAppcast.signingValidationStatus` = `Failed`). `SUSignedFeedFailureExpirationInterval = 0`은 **두지 않는다**(키 바꾸기 길을 남긴다). 대신 브라우저는 `signingValidationStatus`가 `Succeeded`인 appcast에서만 `pegboard:status`를 읽는다. 그 밖의 appcast는 새 정보가 없는 것으로 보고 버리며, 이미 떠 있는 경고를 지우지도 않는다(D17, 작업 10).

### 접근 방식

**새 판을 어디서 아나 (D2)**

| 출처 | 장점 | 단점 |
|---|---|---|
| **VersionHistory API (선택, 판 목록)** | 구글이 공개 문서로 둔 API로 안다 [미확인: 문서와 사용 조건은 작업 4에서]. 채널·플랫폼별 판 목록, 배포 중인 판과 비율 | 커밋 해시와 주 버전 번호가 없다 |
| **chromiumdash `fetch_releases` (선택, 때와 커밋)** | 판마다 나온 때, 주 버전, 이전 판, 저장소별 커밋 해시 | 문서가 없는 내부 도구의 엔드포인트다. 꼴이 바뀔 수 있다 |
| Chrome Releases 블로그 Atom 피드 (정보만) | 보안 수정 목록과 등급 | 사람이 쓰는 글이라 늦거나 꼴이 바뀐다. 판정에 쓰지 않는다 |
| 깃 태그만(`git ls-remote`) | 받을 대상 그 자체 | 어느 태그가 Extended인지 모른다 |

둘을 겹쳐 쓰는 이유: 한쪽만 바뀌거나 틀리면 그날은 "확인 못 함"으로 멈춘다. 받은 태그의 커밋을 chromiumdash 해시와 맞춰, 판 이름과 받은 코드가 같은 것인지 본다.

**어느 트리에서 (D5)**

| 길 | 장점 | 단점 |
|---|---|---|
| **패치 판은 주 트리, 주 버전은 둘째 트리 (선택)** | 패치 판은 디스크가 더 들지 않고 증분 빌드에 가깝다. 주 버전이 몇 날 막혀도 주 트리로 156 패치 판을 낼 수 있다 | 둘째 트리가 약 80 GB(소스 약 62 GB + 두 산출 디렉터리 약 17 GB). 지금 여유 약 176 GiB → 약 95 GiB |
| 언제나 주 트리 하나 | 디스크가 가장 적다 | 주 버전이 막히는 동안 보안 패치 판을 내려면 트리를 되돌리고 두 번 빈 상태로 다시 빌드한다(약 5시간씩) |
| 언제나 둘째 트리 | 주 트리가 언제나 안전 | 패치 판마다 두 트리의 의존성을 맞추고 둘 다 빌드한다 |

**구버전 경고의 데이터 (D17)**
- **A. 서명된 appcast (선택).** 이미 날마다 받고 EdDSA로 확인하는 피드다. 새 신뢰 근거와 새 연결이 없다. 공격자가 피드를 막거나 옛 피드를 되풀이하면 "오래됨"이 뜬다(3c 8절의 업데이트 멈추기에 대한 대응). 우리가 기한을 넘겨도 피드를 갱신하면 "늦음"이 뜬다. 우리가 아무것도 하지 않으면 "오래됨"이 뜬다.
- **B. 브라우저가 VersionHistory API를 직접.** 우리 없이도 늦음을 안다. 그러나 날마다 구글에 새 요청이 생기고, 서명 없는 HTTPS 값으로 화면을 바꾸며, API가 바뀌면 모든 설치본이 거짓 경고를 띄운다. 버렸다.
- **C. 빌드 나이만.** 앱 안의 날짜에서 며칠 지나면 경고. 데이터가 필요 없지만, Extended의 보안 판 주기(약 1주)와 상관없이 오래된 것만 안다. B보다 낫지만 A가 이것을 포함한다(앱 안 기준값의 "오래됨").
- 피드 값을 Sparkle을 거치지 않고 우리가 직접 받아 EdDSA를 확인하는 길(BoringSSL의 Ed25519)은 D17의 [미확인]이 틀렸을 때의 대안이다. 보안 검토 범위가 커지므로 그때 멈추고 사용자에게 묻는다.

## 5. 설계

### 5.1 버전 표시와 로고 (D14, D15)

- `//pegboard/common/product_version.{h,cc}`, `product_version_mac.mm`: `std::optional<std::string> pegboard::ReleaseVersion()`. 맥에서 주 번들의 `Info.plist` `PegboardVersion`이 `^\d+\.\d+\.\d+\.\d+-pb\.\d+$`이면 그 값, 아니면 없음. 다른 플랫폼은 언제나 없음. 처음 부를 때 한 번 읽는다.
- 패치 `pegboard-version-ui.patch`: `VersionUI::AddVersionDetailStrings`와 `GetAnnotatedVersionStringForUi`에서 `version_info::GetVersionNumber()` → `ReleaseVersion()`이 있으면 그 값, `version_info::IsOfficialBuild()` → `ReleaseVersion().has_value() || IsOfficialBuild()`. 꼴은 작업에서 가장 짧게(도움 함수 둘을 `//pegboard`에 두고 패치는 이름만 바꾸는 꼴). `#include` 한 줄과 의존 한 줄. 10줄을 넘으면 멈추고 보고한다.
- 한국어 화면: `156.0.8078.109-pb.4(공식 빌드) (arm64)`처럼 업스트림 문자열 틀 그대로. "공식 빌드"·"Official Build" 문자열은 업스트림 것이다.
- 개발 빌드(`package-dev.sh`)에는 `PegboardVersion`이 없으므로 그대로 "개발자 빌드"다. 시험은 개발 앱의 APFS 사본에 그 키를 넣고 임시 서명해 배포 모양을 본다(3c `e2e_updater`의 방식).
- 로고: `make-icons.sh`가 웹 UI용 PNG를 `browser/branding/webui/<트리 상대 경로>`에 만든다(커밋한다). `apply.sh`의 생성 단계가 `rebrand-strings.py` 뒤에 그 파일들을 트리에 복사하고 같은 생성 커밋에 넣는다. 같은 크기·이름의 파일만 덮어쓰고, 트리에 그 경로가 없으면 실패한다(업스트림이 파일을 옮기면 알아챈다). `chrome://version`의 로고와 파비콘도 같은 자원을 쓰는지는 작업에서 본다.

### 5.2 업스트림 판 조회 (`browser/scripts/upstream.py`, D2, D3)

파이썬 표준 라이브러리만(`urllib.request`, `json`, `xml.etree`). HTTPS만, 시간 제한 20초, 응답 크기 상한(4 MB, 블로그는 8 MB), 리다이렉트는 같은 호스트만.

```text
upstream.py releases --channel extended --platform mac [--fixtures DIR]
    → [{"version", "milestone", "released" (UTC ISO), "commit"}] 새것부터, 두 출처를 맞춘 것
upstream.py newer --than <판> [...]              → 위 목록 중 <판>보다 큰 것, 오래된 것부터
upstream.py status --signed-at <ISO> [...]        → 피드 상태 JSON(최근 10개 판, D17)
upstream.py advisory --version <판> [...]         → {"url", "cves": {"Critical": n, …}} 또는 {} (정보만)
upstream.py compare <a> <b>                       → -1/0/1
```

- 판은 `^\d{1,4}(\.\d{1,6}){3}$`, 커밋은 `^[0-9a-f]{40}$`, 때는 ISO로 읽히는 것만 받는다. 아니면 그 출처 전체를 실패로 본다.
- 두 출처의 맞추기: VersionHistory의 판 목록(최근 20개)과 chromiumdash 목록(최근 20개)의 교집합만 쓴다. 가장 새 판이 한쪽에만 있으면 "확인 못 함"(배포가 막 시작되어 한쪽이 늦을 수 있다. 다음 날 다시 본다).
- `--fixtures`: 시험용으로 세 응답을 파일에서 읽는다(네트워크 없음).

### 5.3 `rebase.sh check` (D6~D8, D11)

```
check
  1. upstream.py releases → 새 판 V(가장 새 것), 종류(none | patch | major), 늦은 판 목록과 가장 이른 것의 일수
  2. git -C <주 트리> fetch --depth 1 origin refs/tags/V:refs/tags/V  (이미 있으면 건너뜀)
     V^{commit} == chromiumdash 커밋인지. 다르면 멈춤("태그 불일치")
  3. 임시 인덱스: git read-tree V → 패치마다 git apply --cached --3way → clean | merged | conflict(파일)
     (충돌이 나도 다음 패치를 계속 얹어 본다. 충돌한 패치는 건너뛴 것으로 적는다)
  4. 임시 패치(browser/patches/temporary): 조건과 V에 거꾸로 얹히는지 → 지움 | 사람이 볼 것 | 둠
  5. 옛 태그..V 차이 통계: 패치가 건드리는 파일 + browser/rebase/watch, 그리고 mac_min_system_version
  6. 피드: 지금 appcast(Pages 주소)의 pegboard:status 서명 시각, 최고 N
  7. target/rebase/V/{report.md,state.json}, target/rebase/latest.json
  8. 알림(D11의 경우에만, 같은 내용은 하루 한 번)
```

- 하는 것은 조회, 태그 받기(작업 트리와 브랜치를 바꾸지 않는다), 임시 인덱스 쓰기, `target/` 아래 파일 쓰기뿐이다. 키체인, `codesign`, `sign_update`, `gh release`, `git push`를 부르지 않는다(시험이 가짜 도구로 확인한다).
- 주 트리에 다른 작업(빌드, `apply.sh`)이 돌고 있으면(`target/rebase/build.lock`) 2~4를 건너뛰고 조회 결과만 보고한다.
- `V`가 지금 판과 같으면 1과 6만 하고 "새 판 없음".
- 보고서 꼴: 머리(지금 판, `V`, 종류, 늦은 일수, 블로그 링크와 CVE 수), 패치 표(이름, 결과, 3-way면 바뀐 파일), 임시 패치, 기대는 파일의 차이, 최소 macOS, 피드 상태, 다음 할 일(명령 그대로: `run`, 필요하면 `advisory`, 그리고 "게시는 승인 뒤").

### 5.4 `rebase.sh run <판>`, `adopt <판>` (D5, D9, D12, D13)

```
run V
  preflight      V가 latest.json의 판이고 지금 판보다 큼, 디스크(주 트리 30 GiB 이상, 둘째 트리를 새로 만들면 100 GiB 이상 여유),
                 build.lock 없음, PEGBOARD_BUILD_JOBS ≤ 8, 시험 기기 연결(시험 단계를 돌 때)
  repo           target/rebase/V/repo = 브랜치 rebase/V의 worktree(main에서). CHROMIUM_VERSION = V. 임시 패치 "지움"이면 series와 파일에서 빼고 커밋
  tree           patch: 주 트리에 fetch.sh(새 태그, gclient sync -D). major: 둘째 트리에 fetch.sh(없으면 새로 받음), 옛 태그도 --depth 1로 받음(3-way의 원본 블롭)
  apply          PEGBOARD_APPLY_FORCE=1 apply.sh. 충돌이면 멈추고 보고서에 이어 가는 명령(아래)
  build-dev      build.sh <tree> dev
  package-dev    package-dev.sh
  test           remote-test.sh <앱> 표준 묶음(5.5)
  build-release  build.sh <tree> release
  report         보고서 마무리: 단계별 시간, budget.sh 전·후, rebrand-strings 수(바꾼 메시지·번역), 시험 결과와 앞 보고서의 차이, 디스크
adopt V
  export.sh <tree> → worktree에 patches/와 pegboard/ 되돌려 씀 → 커밋 "build(browser): Chromium V"
  major면 target/dev.env의 PEGBOARD_SRC ↔ PEGBOARD_REBASE_SRC를 바꾸고, 옛 트리의 out/Pegboard, out/Release를 지운다(사람에게 묻고)
  출력: 병합·푸시할 브랜치, 다음 N, release.sh 명령(게시는 승인 뒤)
```

- 단계 끝 표시 `target/rebase/V/stages/<단계>.done`, `PEGBOARD_REBASE_FROM`/`PEGBOARD_REBASE_TO`(3c `release.sh`와 같은 꼴), 기록 `run.log`.
- 충돌 뒤 이어 가기: 사람이 트리에서 고쳐 그 패치 이름으로 커밋하고 `PEGBOARD_APPLY_FROM=<다음 패치> apply.sh <tree>`(지금 `apply.sh`가 알려 주는 것), 그다음 `PEGBOARD_REBASE_FROM=build-dev rebase.sh run V`. `build-dev`의 시작 검사는 트리가 `pegboard-work`이고 V 위이며 생성 커밋이 맨 끝인지 본다.
- 패치 판이 실패해 되돌릴 때: 주 트리에서 `fetch.sh`를 옛 판의 `CHROMIUM_VERSION`(main의 것)으로, `PEGBOARD_APPLY_FORCE=1 apply.sh`. 산출 디렉터리는 다시 빌드된다(얼마나 걸리는지 작업 2에서 잰다).
- `release.sh`는 `PEGBOARD_SRC`가 없으면 `target/dev.env`에서 읽는다(D13). 그 밖은 3c 그대로다.

### 5.5 시험 기기에서 시험 (`browser/scripts/remote-test.sh`, D10)

```
remote-test.sh <앱> [묶음 …]      (기본: browser/rebase/suites의 표준 묶음)
  1. 연결: PEGBOARD_TEST_HOST(SSH 대상), PEGBOARD_TEST_DIR(원격 홈 아래 상대 경로). target/dev.env에서
  2. 사전 확인(원격): 화면 잠김(ioreg의 CGSSessionScreenIsLocked), 남은 Pegboard·Chrome for Testing 프로세스,
     클립보드가 서식 없는 글인지. 안 되면 "사람이 할 일"을 말하고 멈춤
  3. 옮기기: git ls-files 목록 + Cargo.lock + 앱(rsync)
  4. 실행: 명령 파일(.command)을 원격에 쓰고 `open -g -a Terminal <파일>`(GUI 세션의 터미널이 돌림), 끝 표시를 기다림(묶음별 시간 상한)
  5. 받기: 기록을 target/rebase/V/test/로, `test result:` 줄을 묶음별 {passed, failed, ignored}로
  6. 정리: 이 실행이 띄우고 남은 agent-browser 프로세스(시작 시각과 부모로 고름)를 지움
```

- 원격 데스크톱 연결이 클립보드 시험을 흔든다(3a 작업 10). 연결 여부를 확실히 알 방법이 없으면 [미확인] 사전 확인 목록에 "사람에게 끊어 달라고 한다"로 남긴다.
- 표준 묶음: 3c 작업 12 6단계의 두 명령(포크 `pegboard-core` 전체, 포크에서 도는 `pegboard-cli` 묶음)과 3c에서 더한 `e2e_updater`, `e2e_branding`. 순정 구성(Chrome for Testing)은 리베이스와 상관없어 넣지 않는다.
- 판정: 앞 보고서(지금 판)와 묶음별 수를 비교해 줄어든 통과, 새 실패를 적는다. 하나라도 실패면 `run`은 `test`에서 멈추지 않고 배포 빌드까지 돈 뒤 보고서에 "받아들이기 전 고칠 것"으로 남긴다(배포 빌드를 밤새 돌리기 위해). 받아들이기는 실패 0일 때만 권한다.

### 5.6 일정 (launchd, D4)

- `rebase.sh schedule install`이 `~/Library/LaunchAgents/app.pegboard.rebase-check.plist`를 만든다(이 저장소 주 작업 트리의 절대 경로, `StartCalendarInterval` 09:30, `RunAtLoad`, 기록 `target/rebase/check.log`, `PATH`에 `git`, `python3`, `curl`만). 불러오기(`launchctl bootstrap gui/<uid> <plist>`)는 **사람이** 한다. `schedule status|uninstall`.
- 잠자던 기기는 깨어날 때 지난 예정을 한 번 돈다(launchd 규칙).
- 알림 권한: 처음 알림 때 macOS가 묻을 수 있다 [미확인]. 사람이 허용한다.

### 5.7 받아들이기와 배포

- `adopt` 뒤 컨트롤러가 브랜치를 main에 병합하고 푸시한다. 그다음 `release.sh preflight`(터미널), `nohup release.sh canary <N> …` 중 `PEGBOARD_RELEASE_TO=dmg`까지 돌리고, `PEGBOARD_RELEASE_FROM=publish … --dry-run`의 출력과 보고서 요약으로 **사용자 승인을 받은 뒤** 게시한다. stable 올리기도 승인 뒤다.
- canary를 낸 뒤 확인: 설치본이 업데이트되고(3c 왕복과 같은 확인), About 화면이 새 판을 보인다.

### 5.8 구버전 경고 (D17~D20)

**피드 상태**
- 꼴(각 `<item>` 안, 모든 항목이 같은 값):

```xml
<pegboard:status>{"signedAt":"2026-12-02T03:00:00Z","upstream":[["156.0.8078.129","2026-12-01T19:43:48Z"],["156.0.8078.114","2026-11-23T20:46:40Z"], …]}</pegboard:status>
```

  요소의 글로 둔다(속성이 아니라). Sparkle이 항목의 알 수 없는 요소를 글 값으로 주는 것으로 보기 때문이다 [미확인, D17]. 맞지 않으면 꼴만 바꾼다.
- `appcast.py status --appcast F --status S`: 모든 항목의 상태를 바꾼다. 새 `signedAt`이 지금 피드의 것보다 늦지 않으면 거부한다. `check`는 모든 항목에 같은 상태가 있고 꼴이 맞는지 본다. `promote`는 채널 줄과 상태만 바꾼다(3c의 "채널 줄만"이 바뀐다).
- `release.sh`: `package`가 `upstream.py status`로 만든 값을 `Info.plist` `PegboardUpdateStatus`에 넣고(조회가 안 되면 멈춘다), `publish`·`promote`가 서명 전에 상태를 새로 쓰고, `advisory`가 상태만 바꿔 서명 → `appcast.py check --signed` → 푸시 → Pages에서 다시 받아 비교. `--dry-run`이 있다.

**브라우저**
- `//pegboard/updater/update_status.{h,cc}`(판정, 플랫폼과 무관), `//pegboard/updater/updater_mac.mm`(위임자에서 상태 받기), `//pegboard/ui/outdated_notice.{h,cc}`(알림 창). `Updater`가 판정기를 쥔다. 업데이터가 서지 않는 실행(Sparkle 없음, `--user-data-dir`)에서는 판정도 없다.
- 받기: `updater:didFinishLoadingAppcast:`에서 모든 항목의 `pegboard:status`를 읽어 꼴이 맞는 것 중 `signedAt`이 가장 늦은 것. 그것이 Local State `pegboard.update_status`보다 늦을 때만 저장한다. `signedAt`이 지금보다 하루 넘게 미래면 버린다.
- 판정(`Evaluate(status, own_version, now, W, S)` → `{ok | late(days) | stale(days)}`): 상태 = 저장한 것과 앱 안 기준값 중 늦은 것. 늦음이 오래됨보다 앞선다. 내 판은 `version_info::GetVersionNumber()`(Chromium 판).
- 알림 문구(한국어 하나, 3b와 같다):
  - 늦음: "Pegboard 보안 업데이트가 늦어지고 있습니다" / "이 Pegboard(Chromium <내 판>)에는 <n>일 전에 나온 Chromium 보안 수정이 들어 있지 않습니다. 업데이트를 확인하세요. 새 판이 아직 없으면 준비 중입니다."
  - 오래됨: "Pegboard가 <n>일 동안 업데이트 정보를 받지 못했습니다" / "네트워크나 업데이트 서버에 문제가 있을 수 있습니다. 그동안 나온 Chromium 보안 수정이 빠졌을 수 있습니다."
- 자리와 동작은 데몬 포기 알림 그대로(D19). "닫기"는 `pegboard.outdated_notice_closed_at`에 시각을 두고 24시간 뒤 다시 판정한다. 판정이 `ok`가 되면 떠 있는 알림을 닫는다.
- 시험 훅(시험 훅 빌드에만): `PEGBOARD_TEST_UPDATE_STATUS=<파일>`(한 줄에 상태 하나, 차례로 "받은" 것으로 처리), `PEGBOARD_TEST_NOW=<ISO>`, `PEGBOARD_TEST_OUTDATED_DAYS=<W>,<S>`(시험만), 기록은 `PEGBOARD_TEST_DIALOG_LOG`에 `{"kind":"outdated","state","days","shown","window"}`. 업데이터 시작 조건의 시험 훅(`PEGBOARD_TEST_UPDATER=1`)을 그대로 쓴다.
- 에이전트가 닿는 길: 판정 값은 서명된 피드와 앱 번들 안의 값뿐이다. Local State는 CDP로 쓸 수 없다. 사용자 기본값(`defaults`)은 읽지 않는다.

### 5.9 시험과 예행연습

- **이 기기(브라우저 없음)**: 파이썬(`upstream.py`의 맞추기·거부, 피드 상태의 쓰기·거부·`promote`), 셸(`rebase.sh`의 단계·검사를 가짜 `git`/`curl`/`ssh`/`osascript`로, 작은 깃 저장소로 만든 패치 미리 보기와 임시 패치 판정, `check`가 서명·게시 도구를 부르지 않음), `shellcheck`.
- **시험 기기, 개발 빌드(시험 훅)**: 버전 표시(배포 모양 사본 포함), 로고(사람이 화면으로), 구버전 경고의 판정과 창, 3c까지의 퇴행.
- **개발 기기, 리허설 피드(3c 작업 13의 길)**: 서명 뒤 상태를 한 글자 바꾼 피드 → 앱이 상태를 저장하지 않음. 옛 `signedAt` 피드 → 저장한 상태가 바뀌지 않음.
- **예행연습**: (1) 156 최신 패치 판으로 손으로(작업 2, 기준) (2) 다음 156 패치 판이 나오면 자동화로 (3) 160으로 자동화와 둘째 트리로. 각각 `check` → `run` → `adopt` → canary(승인)의 시간, 충돌, 사람 손이 든 곳을 기록한다.
- 모든 C++ 변경에는 변형 확인을 붙인다(3a~3c와 같다).

### 5.10 빌드, 디스크, 시간

- 빈 상태 빌드(`-j 8`): 개발 2시간 23분~2시간 44분(3a), 배포 약 2시간 28분(3c). 주 버전 리베이스는 둘 다 빈 상태라 **약 5시간**, 둘째 트리를 새로 받으면 받기·동기화 30분~1시간 더(0단계 실측 30분 남짓, 요청 제한으로 늘 수 있다) [미확인].
- 패치 판의 빌드 시간은 모른다 [미확인]. v8, skia, angle 등의 커밋이 바뀌므로 증분이지만 클 수 있다. 작업 2에서 잰다.
- `//pegboard`만 고친 증분은 30초~3분, 배포 단계는 `package` 약 40초, 공증 약 2분, DMG 약 2분, `publish` 약 1분 30초(3c).
- 디스크: 주 트리 약 80 GB(소스와 `out/Pegboard` 72 GB(11-24) + `out/Release` 7.3 GB), 둘째 트리 약 80 GB. 지금 여유 약 176 GiB. 패치 판 미리 보기의 태그 받기는 수백 MB로 본다 [미확인].

## 6. 위험과 측정할 것

1. **패치 판의 빌드가 길다.** 업스트림 의존성 여러 개가 바뀌어 증분이 빈 상태에 가까우면 매주 약 5시간이다. 작업 2에서 잰다. 길면 패치 판에서 개발 빌드를 건너뛰고 배포 빌드만 하는 길(시험은 시험 훅이 필요해 개발 빌드가 있어야 한다)을 사용자와 다시 정한다.
2. **160의 충돌.** 4개 주 버전을 한 번에 넘는다. `MainParts`가 기대는 설정·기능 이름(`browser_parts/profile_defaults`의 `CHECK`, `agent_profiles`, `was.restarted`), 서명 부품 목록, Sparkle과 상관없는 맥 메뉴 빌더가 바뀌었을 수 있다. `check`의 `watch` 차이로 먼저 본다.
3. **Sparkle이 피드 상태를 주지 않는다**(D17 [미확인]). 그러면 작업 9를 멈추고 대안(직접 받아 확인)을 사용자에게 묻는다.
4. **거짓 경고.** 사람 기기의 시계가 틀리면 늦음·오래됨이 틀린다. 피드가 21일 넘게 갱신되지 않는 조용한 때(업스트림 판이 없음)에도 오래됨이 뜬다: `check`가 10일에 `advisory`를 권하는 것으로 막는다. 사람이 오래 오프라인이면 오래됨이 뜨는 것은 맞는 동작이다.
5. **7일 목표와 실제 속도.** 156은 주 1회 이상 판이 나왔다. 사람 승인 둘(게시, 필요하면 `advisory`)과 시험 기기 준비가 매주 든다. 작업 2와 11에서 한 번에 드는 사람 시간을 잰다.
6. **시험 기기의 macOS.** 새 판의 `mac_min_system_version`이 시험 기기보다 높으면 그 기기에서 시험할 수 없다. `check`가 보고하고, 사용자에게 시험 기기를 올리거나 다른 기기로 시험할지 묻는다.
7. **둘째 트리의 디스크.** 약 80 GB를 더 쓰면 여유가 약 95 GiB가 된다. `preflight`가 100 GiB 미만이면 멈춘다.
8. **API 꼴 바뀜, 요청 제한.** 조회가 실패하면 "확인 못 함"을 보고한다. 사흘 이어지면 알림을 띄운다.
9. **launchd와 알림.** 사용자 에이전트가 로그인 세션 밖에서는 돌지 않는다. 기기가 꺼져 있으면 그날은 없다(다음 로그인 때 돈다).
10. **시험 기기 화면(3c 위험 9 그대로).** 잠김, 원격 데스크톱, 창 복원으로 남은 인스턴스. `remote-test.sh`의 사전 확인이 멈추고 사람에게 부탁한다.

## 7. 사용자에게 물을 것

작성자가 정할 수 없거나 공개에 걸리는 것만 모았다. 답이 없으면 괄호 안의 제안으로 진행하되, 공개 게시는 답 없이 하지 않는다.

1. **경고 기한 `W`와 `S`** (제안 `W` = 14일, `S` = 21일). 7일 목표는 그대로 두고 경고는 그 두 배로 늦췄다. 156은 거의 매주 판이 나와 `W` = 7이면 평소에도 자주 뜰 것이다.
2. **피드 상태의 공개.** `pegboard:status`는 공개 appcast에 들어간다. 누구나 "Pegboard가 업스트림보다 몇 판 뒤인지"를 볼 수 있다(릴리스 태그로도 이미 알 수 있는 정보다). 괜찮은지.
3. **`advisory` 승인 방식.** 피드 상태만 갱신하는 푸시도 게시라 매번 승인을 받는다(제안). 이것만은 미리 한 번에 허락(상시 승인)할지.
4. **주 버전 목표 160.** 157~159는 Extended가 되지 않는다. 160이 Extended에 오기를 기다려 예행연습한다(제안). Extended가 아니라 Stable을 따르는 쪽으로 바꾸는 것은 architecture.md의 사용자 결정을 바꾸는 일이라 하지 않았다.
5. **canary 4와 stable.** canary 4(버전 표시·로고 + 156 최신 판)의 게시, 그리고 언제 stable로 올릴지(제안: canary를 하루 이상 써 본 뒤).
6. **둘째 트리의 디스크 약 80 GB와 옛 트리의 산출 디렉터리 지우기**(제안: 받아들인 뒤 지움).
7. **launchd 등록과 알림 허용**은 사용자가 기기에서 한다(작업 8).
8. 시험 기기의 macOS가 160의 최소보다 낮으면 어떻게 할지(위험 6).

## 8. 만드는 쪽에 맡긴 것과 정한 값

- 맡긴 것: `version_ui.cc` 패치의 정확한 꼴, 웹 UI 로고 파일 목록과 크기, `remote-test.sh`의 원격 실행 세부(명령 파일 꼴, 끝 표시), 묶음별 시간 상한, 블로그 글 해석, 알림 창의 문구 다듬기(뜻은 그대로).
- 정한 값(제안): 조회 09:30과 로그인 때, 업스트림 판 10개를 피드에, `W` 14일, `S` 21일, 피드 서명 권고 10일, 닫기 24시간, 판정 1시간마다, 미래 시각 허용 1일, 디스크 하한 주 트리 30 GiB·둘째 트리 100 GiB, 버전 표시 패치 10줄, 3d 손 패치 증가 10줄, `-j 8`, 보고서 자리 `target/rebase/`, 기기 설정 `target/dev.env`.

## 9. 끝나는 조건

- 2절의 목표가 모두 시험이나 기록으로 고정되어 있다. canary 4(버전 표시·로고 + 156 최신 판)와 160 canary를 사용자 승인으로 냈고, 설치본이 그 둘로 업데이트되었다.
- `check`가 launchd로 날마다 돌고 있다. 자동화(`run` → `adopt`)로 적어도 한 번(160) 옮겼다.
- 구버전 경고가 시험 훅 빌드에서 판정·창·되풀이 방지까지 시험으로, 배포 빌드에서 서명된 피드 상태를 읽는 것까지 리허설로 확인됐다.
- 3c까지의 포크 시험 전체가 160에서 통과한다(퇴행 없음). `clipboard-mac-seqno.patch`가 지워졌고 `allow_clipboard_opens_it`이 통과한다.
- 모든 C++ 변경에 변형 확인이 있고, D22의 세 곳은 보안 검토를 받았다.
- 패치 판과 주 버전 리베이스 각각의 단계별 시간, 충돌, 사람 시간, 패치별 줄 수, 디스크를 spike-findings에 적었다.
- `browser/README.md`(리베이스, 두 트리, `target/dev.env`), `browser/release/README.md`(`advisory`, 사람이 한 번 할 일에 launchd), architecture.md(5절 업스트림 추적: Extended 주기와 판정, 11절 남는 위험), roadmap.md(할 일 10~12, 진행 현황)를 고쳤다.

## 10. 남는 위험

설계 때 보인 것:
- **우리가 기한을 지키는지는 사람에게 달렸다.** 자동화는 알아채고 미리 보고 빌드까지 하지만, 게시는 언제나 사람 승인이다. 혼자 개발하는 동안 쉬는 주가 있으면 경고가 뜬다(그것이 경고의 목적이다).
- **경고는 알릴 뿐이다.** 늦은 판을 막거나 기능을 끄지 않는다.
- **피드 상태는 우리가 쓴다.** 우리가 틀린 상태(예: 업스트림 판을 빼먹음)를 서명하면 경고가 늦는다. `advisory`와 `publish`는 `upstream.py`의 결과만 쓰고 손으로 고칠 길을 두지 않는다.
- **조회 출처는 구글의 공개 엔드포인트다.** 꼴이 바뀌면 그날부터 `check`가 "확인 못 함"이다. 브라우저 쪽 경고는 영향이 없다(피드만 본다).
- **패치 판 리베이스 중에는 주 트리를 쓸 수 없다.** 그동안 급한 수정(예: 우리 코드의 버그)은 리베이스가 끝난 뒤에 낸다.
- **둘째 트리의 디스크.** 두 트리를 늘 두면 약 160 GB다.

## 11. 만든 그대로 (작업 1~10, 2026-12-03)

작업 11(다음 156 패치 판을 자동화로), 12(160), 13의 측정 일부는 업스트림 판을 기다린다. 아래는 작업 1~10까지 만든 것과 설계의 차이다. 측정과 시험은 `docs/spike-findings.md`의 "3d 작업 1" ~ "3d 작업 10"과 리허설.

- **버전 표시(5.1)**: 설계대로. 패치는 정확히 10줄(D21 상한). 웹 UI 로고는 PNG 14개(About, `chrome://version` 밝은·어두운, 파비콘, 16px, 이름 든 로고, 각 100·200%). 설정 화면과 메뉴의 단색 SVG 로고는 남았다(열린 항목). 로고는 생성 커밋의 덮어쓰기(`copy-webui-logos.py`)다: 손 패치 0줄, 업스트림이 파일을 옮기면 `apply.sh`가 실패한다. 이 때문에 `export.sh`가 생성 커밋의 `branding/webui` 파일을 허용하게 고쳤다(작업 10에서 발견).
- **156 최신 패치 판(D16, 작업 2)**: `.109` → `.129`, 패치 충돌 0. 걸린 시간은 설계 6절 위험 1의 답이다: 패치 판도 `chrome/VERSION`과 DEPS(v8, skia, angle, dawn 등)가 바뀌어 `.o` 대부분을 다시 만든다. 개발 1시간 39분 + 배포 1시간 25분. 패치 판마다 약 3시간의 기계 시간이 든다(사람 시간은 승인과 시험 기기 준비).
- **canary 4**: `156.0.8078.129-pb.4`를 2026-12-02 사용자 승인으로 냈다.
- **조회(5.2)**: 블로그 피드는 `?redirect=false`가 있어야 HTTPS로 받는다(없으면 다른 호스트로 HTTP 리다이렉트). 보안 검토로 응답 하나 60초 상한, DOCTYPE·ENTITY 거부, 받은 글을 보고서·알림에 넣지 않음(출처 이름과 고정 문구만)을 더했다.
- **`check`(5.3)**: 설계에 더해 한쪽 출처에만 있는 판(`pendingSince`, 이틀이면 알림), 21일 넘게 새 Extended가 없음(출처 멈춤 의심), 실패도 기록과 알림(`tree: "error"`)을 남긴다. git은 안전 옵션과 깨끗한 환경으로 부르고, 트리를 쓰는 동안 빌드 잠금을 잡는다.
- **`run`/`adopt`(5.4)**: 빌드 잠금은 `lib.sh`의 `mkdir` 잠금(주인 없는 잠금은 다시 잡음)이고 `release.sh`의 build도 잡는다. `adopt`는 내보내기 전에 트리 상태를 확인하고, 시험 결과가 없거나 실패면 크게 경고한다. 실제 `run`은 새 판이 없어 아직 돌지 않았다(작업 11).
- **시험 기기(5.5)**: `remote-test.sh` 종료 코드 3(사전 확인). `fork-cli` 묶음은 `e2e_cli`로 줄였다: pegboard-cli의 나머지는 스톡 Chrome의 `DevToolsActivePort`로 사람 역할을 해서 포크에서 돌 수 없다. 클립보드 시험이 서식 있는 글을 남겨 다음 사전 확인을 멈추게 해서, 정리 단계에 클립보드 되돌리기를 넣었다.
- **launchd(5.6)**: 만들었으나 등록은 main 병합 뒤 사용자가 main 체크아웃에서 한다.
- **피드 상태와 `advisory`(5.8, 작업 9)**: Sparkle 2.10.1 소스로 확인: 서명 확인이 해석보다 먼저이고, 상태는 `propertiesDictionary["pegboard:status"]`로 오며, 위임자는 채널로 거르기 전의 appcast 전체를 받는다. 안전 모드 결정은 4절. `advisory`는 보안 검토로 되돌린 피드(최고 N이 릴리스보다 낮음, 이 기기가 마지막으로 푸시한 커밋의 자손 아님, `signedAt`이 늦지 않음, 상태 말고 다른 줄이 바뀜)를 거부한다.
- **구버전 경고(5.8, 작업 10)**: 처음 제안은 상태와 닫은 시각을 Local State에 두는 것이었으나, 설정 등록이 업스트림 `browser_prefs.cc`를 고쳐야 해서 사용자 데이터 디렉터리의 파일 `Pegboard Update Status`에 둔다(업스트림 0줄). 보안 검토로 더한 것: 파일은 막히지 않게 열고 작은 일반 파일만 읽음(FIFO), 판정은 받은 모든 상태의 업스트림 판을 합쳐서(같은 사용자 권한의 위조로 알려진 판을 숨기지 못함), 파일에서 읽은 `signedAt`은 지금 이전만, 같은 JSON 키 두 번 거부.
- **리허설(작업 9 4단계, 작업 10 5단계)**: 리허설 피드로 배포 서명 앱이 서명된 상태를 저장하고(`advisory`로 새로 한 것도), 서명 뒤 고친 피드와 올바르게 서명된 옛 `signedAt` 피드를 무시하는 것을 확인했다. 시험 기기에서 `SULastCheckTime`을 이틀 전으로 두고 실행해 사람이 누를 것이 없었다.

**열린 항목**
- 작업 11: 다음 156 패치 판이 나오면 `check` → `run` → `adopt` → canary(승인)로 자동화의 실제 시간과 사람 시간을 잰다.
- 작업 12: 160이 Extended(맥)에 오면 둘째 트리로 옮기고 `clipboard-mac-seqno.patch`를 지운다. 시험 기기의 macOS와 160의 최소 macOS를 본다.
- launchd 등록과 알림 허용(사용자, main 병합 뒤).
- `remote-test.sh` 사전 확인의 잠긴 화면 경우는 아직 실제로 보지 않았다.
- ~~설정 화면과 메뉴의 단색 로고(SVG).~~ 벡터 로고로 바꿨다(작업 1 뒤, `vector-logos.py`).
