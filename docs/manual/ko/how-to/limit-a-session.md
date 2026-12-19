<!-- source: docs/manual/en/how-to/limit-a-session.md @ v156.0.8078.157-pb.5 -->
# 세션이 할 수 있는 일 제한하기

세션을 만들 때 정책을 정합니다. 에이전트가 어디까지 닿을지 정하는 사람을 위한 문서입니다.

정책은 세션을 만들 때 정해지고 바뀌지 않습니다. 옵션은 `pegboard session create`와 `pegboard mcp`가 같습니다.

## 일부 사이트만 허용하기

```bash
pegboard session create --name "Docs" --allow-domain docs.example.com,example.org
```

세션은 이 도메인과 하위 도메인만 열 수 있습니다. 이 옵션이 없으면 모든 공개 사이트가 열립니다.

- 사설망 주소는 닫혀 있습니다. `--allow-private-network`로 엽니다.
- `localhost`는 열려 있습니다. `--no-localhost`로 닫습니다. `--allow-domain`을 쓸 때 계속 열어 두려면 목록에 `localhost`를 넣으세요.

## 명령의 종류로 막기

```bash
pegboard session create --name "Read only" --deny eval,download,upload,state
```

| 분류 | 기본 | 예 |
| --- | --- | --- |
| `navigate`, `click`, `fill`, `snapshot`, `scroll`, `wait`, `read`, `get`, `interact` | 허용 | `open`, `click`, `fill`, `snapshot`, `tab` |
| `eval` | 허용 | `eval`, `wait --fn` |
| `download` | 허용, 세션 자신의 폴더로만 | 페이지가 시작한 다운로드 |
| `upload` | 묻기 | `upload <selector> <file>` |
| `state` | 묻기 | `cookies set`, `storage local set` |
| `clipboard` | 거부 | 페이지의 복사, 잘라내기, 붙여넣기 |

> [!WARNING]
> `eval`을 실행할 수 있는 세션은 스크립트로 쿠키와 저장소를 쓰거나 다른 페이지로 갈 수도 있습니다. `state`나 `navigate`를 거부한다면 `eval`도 거부하세요.

## 묻지 않게 하기

`--allow`는 그 분류를 묻지 않고 실행합니다.

```bash
pegboard session create --name "Upload reports" --allow upload --upload-dir ~/Reports
```

- `--allow upload`에는 `--upload-dir`이 있어야 합니다. 에이전트는 그 폴더 바로 안의 파일만 고를 수 있습니다.
- `--allow state`는 묻지 않고 쿠키와 저장소를 씁니다.
- `--allow clipboard`는 시스템 클립보드를 엽니다.

## 같은 프로필의 세션

주소 규칙과 클립보드 규칙은 프로필 전체에 걸립니다. 세션이 열려 있는 동안 같은 프로필의 다른 세션은 같은 규칙을 써야 합니다. 다르면 `profile_policy_conflict`로 실패합니다. 다른 규칙이 필요하면 [다른 프로필](separate-logins.md)을 쓰세요.

## 쉬는 세션

세션은 마지막 명령 뒤 한 시간이 지나면 닫힙니다. `--no-expire`를 주면 닫히지 않습니다.

## 이 맥의 모든 세션에 거는 규칙

카나리 `156.0.8078.157-pb.5`부터 `config.toml`의 `[policy]` 표로 어떤 세션도 넘을 수 없는 규칙을 정합니다. [설정](../configuration.md#policy)을 보세요.

다음: [에이전트의 요청에 답하기](answer-requests.md)
