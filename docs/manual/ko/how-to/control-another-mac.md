<!-- source: docs/manual/en/how-to/control-another-mac.md @ v156.0.8078.157-pb.5 -->
# 다른 맥의 브라우저 쓰기

한 맥(릴레이)의 Pegboard 브라우저를 다른 맥(내 기기)에서 씁니다. 두 맥을 모두 가진 사람을 위한 문서입니다.

원격 제어에는 두 맥 모두 카나리 `156.0.8078.157-pb.5` 이상이 필요합니다.

방법은 둘입니다.

- **직접 띄운 서버를 거칩니다.** 릴레이는 포트를 열지 않습니다. 두 맥이 닿을 수 있는 작은 서버 하나를 띄웁니다.
- **SSH로 합니다.** 서버가 없어도 되지만, 내 기기가 `ssh`로 다른 맥에 닿아야 합니다.

명령과 결과는 두 맥 사이에서 종단 간 암호화됩니다. 서버는 누가 언제 연결했는지는 보지만 내용은 보지 못합니다.

## 서버를 거쳐서

1. 리눅스 머신에 서버를 띄우세요. [자체 호스팅 안내](../../../self-hosting.md)를 따르면 마지막에 부트스트랩 코드가 나옵니다.

2. 내 기기에서 그 코드로 계정을 만드세요.

   ```bash
   pegboard login --server https://pegboard.example.invalid --bootstrap <code>
   ```

3. 다른 맥을 릴레이로 등록하세요. 짝짓기 코드가 출력됩니다.

   ```bash
   pegboard relay enroll --server https://pegboard.example.invalid
   ```

4. 내 기기의 터미널에서 그 코드를 승인하세요. 이름, OS, 지문이 다른 맥의 화면과 같은지 확인하세요.

   ```bash
   pegboard approve <pairing-code>
   ```

5. 다른 맥에서 Pegboard를 한 번 열고 키체인 질문에 답하세요. 그다음 로그인할 때 릴레이가 돌게 하세요.

   ```bash
   pegboard relay install
   ```

6. 내 기기에서 연결을 확인하세요.

   ```bash
   pegboard browser list
   ```

다른 맥은 쓰는 동안 잠들지 않게 두세요.

## SSH로

Pegboard는 비밀번호 질문에 답할 수 없으므로, 먼저 키로 다른 맥에 `ssh` 할 수 있게 하세요. 그다음 릴레이 이름 자리에 주소를 쓰세요.

```bash
pegboard session create --browser ssh://<user>@<host>
```

## 원격 세션 만들기

```bash
export PEGBOARD_SESSION=$(pegboard session create --browser <relay-name>)
pegboard snapshot -i
pegboard session close "$PEGBOARD_SESSION"
```

세션 핸들에 브라우저가 들어 있으므로, 그 뒤의 명령에는 `--browser`가 필요 없습니다.

MCP 클라이언트에는 에이전트가 쓸 수 있는 브라우저를 사람이 정합니다. 첫 번째가 기본입니다.

```json
"args": ["mcp", "--browser", "local,<relay-name>"]
```

## 원격 세션이 할 수 있는 일

한도는 다른 맥의 `relay.toml`이 정합니다. 기본으로 원격 세션은 `default` 프로필만 쓰고, 업로드와 클립보드, `localhost`와 사설망을 쓸 수 없습니다. [설정](../configuration.md#relaytoml)을 보세요.

녹화는 다른 맥에 남습니다. 내 기기에 볼 권한이 있으면 `chrome://pegboard`의 **녹화**에 나옵니다. 원격 세션의 요청도 거기에 나와서 내 기기에서 답할 수 있습니다.

## 원격 세션을 보고 조작하기

두 맥 모두 카나리 `156.0.8078.157-pb.6`부터 `chrome://pegboard`에서 원격 세션의 화면을 실시간으로 볼 수 있습니다. 먼저 릴레이를 관리하는 기기에서 내 기기에 권한을 추가하세요.

```bash
pegboard relay grant <relay> <device> --level screen-view
pegboard relay grant <relay> <device> --level screen-input
```

**세션**에서 그 세션의 **화면 보기**를 누르세요. **조작**을 누르면 내 마우스와 키보드로 조작합니다. **조작 종료**를 누르거나 화면을 떠날 때까지 에이전트의 명령은 거부됩니다.

> [!WARNING]
> 입력한 내용은 원격 페이지와 에이전트가 볼 수 있습니다. 비밀번호는 입력하지 마세요.

## 기기와 릴레이 관리하기

```bash
pegboard device list
pegboard device remove <device>
pegboard relay grant <relay> <device> --level recording-read
pegboard relay ungrant <relay> <device> --level recording-read
pegboard relay remove <relay>
```

기기나 릴레이를 빼면 그 연결이 바로 끊깁니다. `chrome://pegboard`의 **기기**에서도 같은 일을 할 수 있습니다.

다음: [설정](../configuration.md)
