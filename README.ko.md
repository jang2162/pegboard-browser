<!-- source: README.md @ v156.0.8078.157-pb.5 -->
<p align="center"><a href="README.md">English</a> | <b>한국어</b></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/manual/images/logo-dark.svg">
    <img src="docs/manual/images/logo-light.svg" height="48" alt="Pegboard 로고">
  </picture>
</p>

<h1 align="center">pegboard-browser</h1>

<p align="center">AI 에이전트를 위한 Chromium 기반 브라우저: 내장 agent-browser, CLI와 MCP, 탭그룹 세션의 녹화, 릴레이를 통한 원격 제어.</p>

<p align="center">
  <img src="docs/manual/images/pegboard-page.png" width="800" alt="Pegboard 화면: 에이전트가 파일을 올리겠다고 물어 허용과 거부 버튼이 보이고, 아래에 열린 에이전트 세션 두 개가 있습니다">
</p>

## 소개

평소 쓰는 브라우저를 AI 에이전트가 조종하면 로그인해 둔 모든 계정에 닿을 수 있습니다.
Pegboard는 에이전트마다 세션을 하나씩 줍니다. 세션은 분리된 프로필의 탭그룹 하나이고, 그 밖에는 닿지 못합니다.
사람은 같은 브라우저를 자기 프로필로 그대로 쓰고, 에이전트가 한 일을 나중에 되돌아볼 수 있습니다.

Pegboard는 맥에서 코딩 에이전트나 다른 AI 도구에 웹을 맡기는 사람을 위한 도구입니다.
브라우저 자동화 도구는 대개 브라우저 전체에 붙습니다. Pegboard는 그 대신 에이전트와 브라우저 사이에 걸러 주는 프록시를 둡니다.

## 주요 기능

- **에이전트를 내 데이터에서 떼어 놓습니다.** 세션은 자기 탭만 봅니다. 내 프로필의 탭, 쿠키, 설정에는 닿지 못합니다.
- **MCP 클라이언트를 연결합니다.** `pegboard mcp`가 페이지 동작을 도구로 제공합니다. 같은 동작을 `pegboard` CLI로도 씁니다.
- **무엇을 실행할지 정합니다.** 업로드와 쿠키·저장소 쓰기는 먼저 묻습니다. 세션이 열 수 있는 도메인을 제한할 수 있습니다.
- **무슨 일이 있었는지 봅니다.** 세션마다 동작과 화면을 기록하고, 입력한 비밀번호는 동작 기록에서 가립니다.
- **브라우저 안에서 살펴봅니다.** `chrome://pegboard` 한 화면에서 세션, 요청, 녹화를 봅니다(카나리).
- **다른 맥의 브라우저를 씁니다.** 원격 제어는 직접 띄운 서버를 거치고 종단 간 암호화됩니다(카나리).

「카나리」라고 적은 기능은 `156.0.8078.157-pb.5`부터의 카나리 빌드에 있고, 안정판에는 아직 없습니다.

## 설치

요구 사항: macOS 13 이상, Apple 실리콘(arm64).

1. [최신 릴리스](../../releases/latest)에서 `Pegboard-<version>.dmg`를 받으세요.
2. DMG를 열어 **Pegboard**를 **응용 프로그램**으로 끌어다 놓으세요. 그다음 DMG를 꺼내세요.
3. 응용 프로그램 폴더에서 **Pegboard**를 여세요.

> [!WARNING]
> DMG 안에서 Pegboard를 실행하지 마세요. macOS가 임시 경로에서 실행해 업데이트가 되지 않습니다.

CLI는 앱 안에 있습니다. `PATH`에 있는 디렉터리에 링크를 거세요.

```bash
mkdir -p ~/.local/bin
ln -s /Applications/Pegboard.app/Contents/Helpers/pegboard ~/.local/bin/pegboard
```

설치를 확인하세요.

```bash
pegboard --version
```

```text
pegboard <version>
```

## 빠른 시작

1. Pegboard를 열고, MCP 클라이언트의 설정에 이 서버를 넣으세요.

   ```json
   {
     "mcpServers": {
       "pegboard": {
         "command": "/Applications/Pegboard.app/Contents/Helpers/pegboard",
         "args": ["mcp", "--allow-domain", "example.com"]
       }
     }
   }
   ```

2. 에이전트에게 부탁하세요. 「Pegboard로 https://example.com 을 열고 페이지 제목을 알려 줘.」
   제목이 「Pegboard 에이전트」인 창이 열리고 에이전트의 탭그룹이 생깁니다.

3. 세션의 녹화를 목록에서 찾고, 첫 칸의 ID로 여세요.

   ```bash
   pegboard recording list
   pegboard recording open <recording-id>
   ```

앱의 메뉴와 창은 지금 한국어입니다. CLI와 MCP 도구는 영어입니다.

## 문서

- [시작하기](docs/manual/ko/getting-started.md): 설치, 첫 세션, 업데이트와 제거.
- [MCP 클라이언트 연결하기](docs/manual/ko/how-to/connect-an-mcp-client.md)
- [세션이 할 수 있는 일 제한하기](docs/manual/ko/how-to/limit-a-session.md)
- [에이전트의 요청에 답하기](docs/manual/ko/how-to/answer-requests.md)
- [녹화 살펴보기](docs/manual/ko/how-to/review-recordings.md)
- [프로필로 로그인 나누기](docs/manual/ko/how-to/separate-logins.md)
- [다른 맥의 브라우저 쓰기](docs/manual/ko/how-to/control-another-mac.md)
- [설정](docs/manual/ko/configuration.md), [명령과 도구](docs/manual/ko/reference.md), [문제 해결](docs/manual/ko/troubleshooting.md)

## 기여하기

이슈와 풀 리퀘스트를 환영합니다. 빌드와 시험 방법은 [CONTRIBUTING.md](CONTRIBUTING.md)(영어)에 있습니다.

## 라이선스

MIT License. 자세한 내용은 [LICENSE](LICENSE)에 있습니다.

앱에는 agent-browser(Apache-2.0), Sparkle, Chromium도 들어 있습니다. 고지는 `Pegboard.app/Contents/Resources/Notices`와 `chrome://credits`에 있습니다. 목록은 [THIRD_PARTY.md](THIRD_PARTY.md)에 있습니다.
