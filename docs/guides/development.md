# 개발과 시험

저장소를 빌드하고, `Pegboard.app` 개발판을 만들고, 시험을 돌리는 사람을 위한 글이다. Chromium 을 받아 패치하고 빌드하는 자세한 방법은 `browser/README.md`, 릴리스는 `browser/release/README.md` 에 있다.

## 준비

- macOS(Apple 실리콘).
- Rust. 판은 `rust-toolchain.toml` 이 고정하고 rustup 이 알아서 받는다.
- agent-browser 0.42.0. `scripts/fetch-agent-browser.sh` 가 npm 레지스트리에서 받아 `vendor/agent-browser/` 에 두고 sha256 을 확인한다. 라이선스는 `THIRD_PARTY.md`.
- Chrome for Testing(순정 모드에서만). `~/.agent-browser/browsers/chrome-*` 아래의 가장 새 것을 쓴다. 없으면 `vendor/agent-browser/agent-browser install` 로 받거나 실행 파일 경로를 `PEGBOARD_CHROME` 에 준다.

```bash
cargo build --release
scripts/fetch-agent-browser.sh
export PATH="$PWD/target/release:$PATH"
```

데이터는 `~/Library/Application Support/Pegboard Agent` 에 쌓인다. 다른 곳을 쓰려면 `PEGBOARD_HOME` 을 지정한다. 유닉스 소켓 경로의 길이 제한 때문에 짧아야 한다.

`browser/scripts/` 의 도구는 시험 기기 같은 기기 값을 `target/dev.env` 에서 읽는다(git 이 무시한다). Orca 로 만든 워크트리에는 셋업이 최상위 체크아웃의 것을 복사한다.

## 브라우저 고르기

`pegboard browser start` 가 띄우는 브라우저는 `config.toml` 의 `[browser] kind` 가 정한다. 없으면 `/Applications` 나 `~/Applications` 에 `Pegboard.app` 이 있을 때 `fork`, 없으면 `stock` 이다.

- `fork`: 앱을 켜고(`open -b app.pegboard.browser`) 앱이 띄운 데몬이 응답할 때까지 20초 기다린다.
- `stock`: 데몬이 Chrome for Testing 을 띄우고 끈다. 개발과 시험에만 쓴다.

## 포크 모드

디스크 100GB 이상, Xcode 와 Metal 도구 모음이 있어야 한다. 빈 상태 빌드는 동시 작업 8개로 2시간 반 안팎이다.

```bash
browser/scripts/fetch.sh <src>                            # Chromium 소스 받기 (<src>는 .../chromium/src)
browser/scripts/apply.sh <src>                            # 패치 얹기
browser/scripts/build.sh <src>                            # <src>/out/Pegboard/Pegboard.app
browser/scripts/package-dev.sh <src> ~/Applications/Pegboard.app   # pegboard와 agent-browser를 넣고 임시 서명
```

- `package-dev.sh`는 이 저장소의 `pegboard`를 배포용으로 빌드해 `Contents/Helpers/pegboard`에, agent-browser를 `Contents/Helpers/agent-browser`에 넣는다. Rust만 고쳤으면 Chromium을 다시 빌드하지 않고 이것만 다시 돌린다.
- 켜기: Dock이나 Finder, `open -a Pegboard`, 또는 `pegboard browser start`(앱이 `/Applications`나 `~/Applications`에 있으면 기본이 포크다. 「브라우저 고르기」). 브라우저 데이터는 `~/Library/Application Support/Pegboard`, pegboard 데이터는 `.../Pegboard Agent`에 있다.
- 앱이 켜지면 데몬(`pegboard daemon --cdp-pipe`)이 따라 뜬다. CLI와 MCP는 순정 모드와 똑같이 쓴다. CLI는 앱 안의 `Contents/Helpers/pegboard`를 쓰거나 같은 판으로 빌드한 것을 쓴다(데몬과 판이 다르면 세션 만들기가 거부될 수 있다).
- 데몬이 죽으면 앱이 1초 뒤 다시 띄운다. 1분 안에 3번까지이고, 넘으면 다시 띄우지 않고 사람 창에 알림 "Pegboard 에이전트 데몬이 종료되었습니다"를 띄운다(초점을 가져가지 않는다). **다시 시작**을 누르면 횟수를 비우고 데몬을 띄운다. 닫기를 누르면 브라우저를 다시 켤 때까지 데몬 없이 간다. 다른 데몬(순정 모드 데몬 등)이 이미 같은 홈을 쥐고 있으면 앱의 데몬은 종료 코드 4로 끝나고 다시 띄우지 않는다.
- 새 데몬은 시작할 때 에이전트 프로필에 남은 탭을 닫고 이전 세션의 녹화를 마감한다. 세션은 이어지지 않으므로 에이전트는 세션을 다시 만든다.
- 브라우저를 끄면(Cmd-Q, `pegboard browser stop`) 데몬은 파이프가 끝난 것을 보고 세션을 정리한 뒤 끝난다. 5초 안에 끝나지 않으면 브라우저가 `SIGTERM`을, 다시 3초 뒤 `SIGKILL`을 보낸다.
- 에이전트 프로필은 디렉터리 이름이 `PegboardAgent` 또는 `PegboardAgent-`로 시작하는 프로필이다. 그 밖의 모든 프로필(사람이 더 만든 프로필 포함)은 사람 것이고, 브라우저의 `Pegboard` 도메인이 그 컨텍스트와 탭을 거부한다.
- 에이전트 프로필의 창은 짙은 호박색 테마이고 제목이 "Pegboard 에이전트"다(창 메뉴, Mission Control). 에이전트 프로필은 프로필 메뉴와 프로필 선택 화면에 나오지 않고, 그 때문에 시작할 때 선택 화면이 뜨지 않는다(사람 프로필이 둘 이상이면 업스트림대로 뜬다). 지난번에 열려 있던 에이전트 창은 다시 열리지 않고, 다른 앱에서 연 링크는 사람 프로필에서 열린다.
- 구글 로그인 허용, 비밀번호 저장 제안, 자동 로그인, 패스키 저장은 모든 프로필에서 기본으로 꺼져 있다. 기본값만 바꾼 것이라 설정에서 다시 켤 수 있다. 비밀번호는 Bitwarden 같은 확장으로 관리한다.
- **키체인**: 브라우저는 키체인 항목 `Pegboard Safe Storage`(계정 `Pegboard`)를 쓴다. 항목을 새로 만들 때는 묻지 않고, 다른 서명의 앱이 만든 항목을 처음 읽을 때 한 번 묻는다(임시 서명한 개발 빌드는 다시 서명할 때마다 다른 앱이다). 답할 때까지 모든 HTTP 요청이 멈춘다(에이전트 세션의 탐색도). 사람이 화면 앞에서 "항상 허용"으로 답한다. 시험은 `--use-mock-keychain`으로 피한다.
- 시험·개발용으로 데몬이 포크를 직접 띄우는 구성도 있다: `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>`(「시험」).
- 포크에서는 브라우저가 데몬을 `pegboard daemon --cdp-pipe` 로 띄우고 DevTools 파이프(fd 3 읽기, fd 4 쓰기)를 넘긴다. 이 데몬은 `<PEGBOARD_HOME>/daemon.log` 에 기록한다. 브라우저가 띄운 데몬은 `browser.stop` API 를 거부한다: 데몬만 끄면 브라우저가 다시 띄우기 때문이다.

## 확인에 API 로 답하기

사람의 확인은 확인 창 말고 데몬 소켓(`<PEGBOARD_HOME>/pegboardd.sock`)으로도 답할 수 있다. 확인 창이 없는 순정 모드의 시험이 이 길을 쓴다.

- `confirm.subscribe` 를 보낸 연결로 `confirm.required`(`{confirmId, sessionId, sessionName, profile, class, details, offerAllowForSession, expiresAt}`)와 `confirm.resolved` 알림이 한 줄씩 온다.
- 지금 기다리는 것은 `confirm.list`, 답은 `confirm.respond {"confirmId": …, "answer": "approve" | "deny" | "allowForSession"}` 다.
- 먼저 온 답이 이기고, 늦은 답은 `confirm_not_found` 다. 순정 모드에서 구독자가 없으면 바로 거부된다.

```bash
sock="$HOME/Library/Application Support/Pegboard Agent/pegboardd.sock"   # under PEGBOARD_HOME when it is set
# Keep reading notifications (Ctrl-C ends it); cat holds the write side open.
{ printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"confirm.subscribe","params":{}}'; cat; } | nc -U "$sock"
# One answer; sleep holds the write side open until the reply comes.
{ printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"confirm.respond","params":{"confirmId":"<confirmId>","answer":"deny"}}'; sleep 1; } | nc -U "$sock"
```

서버는 요청을 보낸 연결의 쓰기 쪽이 닫히면(EOF) 클라이언트가 떠난 것으로 보고 답을 보내지 않는다. 그래서 위처럼 열어 둔다.

`pegboard confirm` 같은 CLI 명령과 MCP 도구는 일부러 두지 않았다. 셸을 가진 에이전트가 스스로 승인하기 쉬워질 뿐이다.

## 시험

```bash
cargo test --workspace                                               # 브라우저 없이 도는 시험
cargo test -p pegboard-cli --test e2e_isolation -- --ignored --test-threads=1       # 격리 시험 묶음 (CLI)
cargo test -p pegboard-cli --test e2e_mcp_isolation -- --ignored --test-threads=1   # 격리 시험 묶음 (MCP)
# 실제 브라우저를 띄우는 순정 구성의 전체 시험 (20분 안팎, 창이 뜬다). compose 시험은 scripts/compose-e2e.sh 가, ssh 시험은 PEGBOARD_TEST_SSH_URL 을 줘서 따로 돌린다
cargo test --workspace -- --ignored --test-threads=1 --skip diag_ --skip cli_against_a_compose_server --skip ssh_roundtrip_to_the_test_machine
cargo test -p pegboard-core --test e2e_clipboard -- --ignored --test-threads=1  # 클립보드 시험
cargo test -p pegboard-cli --test e2e_recording -- --ignored --test-threads=1 --skip diag_   # 녹화 시험
cargo test -p pegboard-core --test e2e_replay -- --ignored --test-threads=1     # 재생 화면 시험
PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<Pegboard.app> cargo test -p pegboard-core --test e2e_webui -- --ignored --test-threads=1   # chrome://pegboard (포크만)
cargo test -p pegboard-cli --release --test e2e_recording recording_overhead_meets_the_targets -- --ignored --nocapture   # 녹화가 명령에 더하는 시간 (배포용 빌드)
PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<Pegboard.app> PEGBOARD_TEST_APP=<Pegboard.app> \
  cargo test -p pegboard-core -- --ignored --test-threads=1            # pegboard-core 전체를 포크 구성으로 (25분 안팎. 데몬이 포크를 파이프로 띄운다)
PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<Pegboard.app> cargo test -p pegboard-cli --test e2e_cli -- --ignored --test-threads=1   # 포크 구성의 CLI. 다른 pegboard-cli 묶음은 순정 구성만 지원한다
```

포크 구성(`PEGBOARD_TEST_BROWSER=fork:<앱>`)에서는 데몬이 포크를 `--remote-debugging-pipe --pegboard-no-daemon --use-mock-keychain`으로 띄우고 브리지는 `Pegboard` 도메인 판을 쓴다. 포크에서만 도는 시험이 있다: `e2e_domain`(도메인, 확인 창의 도메인 검사, 에이전트 창 표시와 숨기기), `e2e_branding`(제품 이름, 로그인·비밀번호 기본값), `e2e_confirm`의 확인 창 시험(순정에서는 API 구독자가 답하는 시험만 돌고, 답할 곳이 없어야 하는 시험은 순정 전용이다), `e2e_bootstrap`(앱이 데몬을 띄우고 다시 띄우고 끈다. `package-dev.sh`로 만든 앱을 `PEGBOARD_TEST_APP`에 준다), `e2e_browser`의 `hosted_start_closes_leftover_agent_tabs`. 순정 구성에서는 건너뛴다. 전체 실행 뒤에는 시험이 남긴 agent-browser 데몬이 남을 수 있다. `pkill -f` 로 한꺼번에 끄지 않는다(다른 워크트리의 것도 꺼진다). 시험 전에 `pgrep -f "$PWD/vendor/agent-browser/agent-browser"` 의 PID 를 적어 두고, 끝난 뒤 같은 명령에 새로 나온 PID 만 `kill` 한다. `remote-test.sh` 는 스스로 이렇게 정리한다.

클립보드 시험과 MCP 격리 시험 묶음의 `mcp_agent_cannot_write_the_clipboard`는 시스템 클립보드를 저장하고 표식을 넣었다가 되돌린다(비어 있었으면 다시 비운다). 텍스트가 아닌 내용(그림, 서식 있는 글)이 있으면 돌지 않는다. 돌리기 전에 `printf x | pbcopy`처럼 클립보드를 일반 텍스트로 바꿔 둔다.

녹화 시험의 `diag_bridge_worker_stop_and_wake`는 측정용 진단이다(약 15분, 판정하지 않는다). 위처럼 `--skip diag_`로 뺀다(전체 시험 `cargo test --workspace -- --ignored`에도 들어 있으니 거기에도 `--skip diag_`를 붙인다). `recording_overhead_meets_the_targets`는 디버그 빌드로도 돌지만 기준(중앙값 60ms)은 배포용 빌드에 대한 것이다.

격리 시험 묶음의 `agent_actions_do_not_change_the_humans_active_tab`은 시험용 브라우저 창이 완전히 가려지거나, 최소화되거나, 다른 Space에 있거나, 화면이 잠긴 상태면 "cannot determine"으로 실패한다(활성 탭을 `visibilityState`로 판정하기 때문이다). 시험 중에는 그 창을 가리지 않는다. `mcp_agent_cannot_reach_pegboards_own_ports_or_the_private_network`는 기본 경로의 네트워크 인터페이스에 사설(RFC 1918) IPv4 주소가 있어야 돈다.

실제 브라우저를 띄우는 시험은 `#[ignore]`가 붙어 있고, 임시 `PEGBOARD_HOME`에서 돌며 끝나면 브라우저를 정리한다. 격리 시험 묶음 둘은 에이전트가 할 수 있는 일을 시도한다. CLI 묶음(`crates/pegboard-cli/tests/e2e_isolation.rs`)은 세션 핸들 하나로 agent-browser 명령만 쓰는 에이전트가 사람 프로필, 다른 세션, 세션 밖의 브라우저, 토큰에 닿지 못함을 확인한다(CLI 전체를 가진 에이전트는 사람의 권한이라 정책을 넓히는 시도는 다루지 않는다). MCP 묶음(`e2e_mcp_isolation.rs`)은 MCP 도구만으로 같은 것에 더해 더 넓은 정책과 세션 밖에 남는 탭에 닿지 못함을 확인한다. 시험마다 새 브라우저를 띄우며, 이후 모든 단계에서 유지한다.

할 일: `e2e_bookmark_sets`의 `delete_dialog_moves_by_default`가 드물게 떨어진다(2026-12-26에 한 번, 이어서 세 번은 통과). 위험색 대신 회색(`154,160,166`)이 읽힌다. 시험은 단추에 지금 그려진 색(`GetCurrentTextColor`)을 읽고 macOS는 앞에 있지 않은 창의 단추를 회색으로 그리므로, 그 순간 다른 창이 앞에 있었다고 추정한다. 확인하지 못했다. 고칠 때는 창을 뒤로 보내고 떨어지는지부터 본다.

구성이 맞지 않는 시험은 실패하지 않고 건너뛰며, `test result` 에는 passed 로 세어진다. 통과 수를 보고하기 전에 `--nocapture` 로 돌려 `skipped:` 줄을 센다. `e2e_webui`, `e2e_remote_ui`, `e2e_bookmark_sets`도 포크에서만 돈다. `e2e_updater`와 `e2e_outdated`는 `PEGBOARD_DEV_SPARKLE=1 browser/scripts/package-dev.sh`로 만든 앱을 `PEGBOARD_TEST_APP`에, `e2e_release`는 설치한 배포 앱을 `PEGBOARD_TEST_RELEASE_APP`에 줘야 돈다.

## 시험용 환경 변수

시험용 환경 변수는 모두 `PEGBOARD_TEST_HOOKS`를 함께 줄 때만 읽는다(실제 사용에서는 주지 않는다). 아래는 자주 쓰는 것이고, 나머지는 `git grep -hoE 'PEGBOARD_TEST_[A-Z_]+' -- crates browser/pegboard | sort -u` 로 찾아 정의한 자리의 주석을 읽는다.

- 데몬과 CLI: `PEGBOARD_TEST_HOST_RULES`, `PEGBOARD_TEST_BROWSER_HOST_RULES`, `PEGBOARD_TEST_IP_SPACE_OVERRIDES`, `PEGBOARD_TEST_LAUNCH_LOG`, `PEGBOARD_TEST_IDLE_SECS`, `PEGBOARD_TEST_DOWNLOAD_LIMITS`, `PEGBOARD_TEST_NO_CLIPBOARD_SHIELD`, `PEGBOARD_TEST_CAPTURE_DELAY_MS`(직후 캡처를 늦춘다), `PEGBOARD_TEST_EVENT_DELAY_MS`(녹화기가 주 프레임 탐색 이벤트를 늦게 처리한다), `PEGBOARD_TEST_PRUNE_SECS`(정리 주기), `PEGBOARD_TEST_REPLAY_TTL_SECS`(재생 링크의 수명), `PEGBOARD_TEST_OPEN_LOG`(CLI가 `recording open`에서 `open`을 부르지 않고 링크를 그 파일에 적는다).
- `PEGBOARD_TEST_HOOKS`는 데몬의 시험용 메서드와 진단 기록(daemon.log)도 켠다.
- 녹화의 시험용 메서드는 모두 세션 토큰이 필요하다: `test.recordTarget`(탭이 녹화되는지), `test.setScreen`(세션의 화면 기록을 끄고 켠다), `test.dropRecorder`(녹화기 연결을 끊어 둔다), `test.detachBridge`(브리지가 워커에서 떨어진다). `test.linkStats`(데몬의 한 브라우저 연결 위에 열린 가상 연결 수)도 세션 토큰이 필요하다.
- 확인: `PEGBOARD_TEST_CONFIRM_TIMEOUT_MS`(확인 대기를 줄이기만 한다. 데몬에는 자동으로 답하는 훅이 없다), `PEGBOARD_TEST_BROWSER_NO_HOOKS`(시험 데몬이 띄우는 포크의 환경에서 `PEGBOARD_TEST_HOOKS`를 뺀다).
- 포크 브라우저 자신의 시험 훅은 브라우저 환경에 `PEGBOARD_TEST_HOOKS`가 있고 빌드가 GN 인자 `pegboard_test_hooks`를 켰을 때만 읽는다: `PEGBOARD_TEST_DIALOG_LOG`(확인 창과 알림이 보인 글, 키 창, 누름을 한 줄씩), `PEGBOARD_TEST_DIALOG_ANSWER`(`<세션 이름>=<답>` 쉼표 목록, `*`는 나머지. 답 `approve`, `deny`, `allowForSession`, `none`, 알림의 `restart`, `close`), `PEGBOARD_TEST_DIALOG_ANSWER_AFTER_MS`(기본 1,700), `PEGBOARD_TEST_DIALOG_INPUT_AT_MS`(단추에 오는 마우스. `[<단추>:]<누름 ms>[-<뗌 ms>]` 쉼표 목록, 단추의 기본은 `approve`).
- `PEGBOARD_TEST_MCP_SLOW_CREATE`는 디버그 빌드의 MCP 서버에만 있다.

## 사용자 문서의 그림

`docs/manual/images/pegboard-page.png` 는 `browser/pegboard/webui/resources/` 의 실제 화면 소스를 로컬 웹 서버로 띄우고, 브라우저가 주는 `chrome://resources/js/cr.js` 자리에 지어낸 세션과 확인을 돌려주는 모듈을 넣어 1280×780, 다크로 찍은 것이다(`browser/webui/test/server.mjs` 의 `on`). 화면을 바꾸면 같은 방법으로 다시 찍는다. 실제 세션, 계정, 경로가 보이는 화면은 쓰지 않는다.

로고(`docs/manual/images/logo-*.svg`)는 `browser/branding/source/` 의 사본이다. 원본을 바꾸면 함께 복사한다.
