<!-- source: docs/manual/en/how-to/separate-logins.md @ v156.0.8078.157-pb.5 -->
# 프로필로 로그인 나누기

한 에이전트의 계정을 다른 에이전트에게서 떼어 놓습니다. 서로 다른 로그인으로 에이전트를 돌리는 사람을 위한 문서입니다.

같은 에이전트 프로필의 세션은 쿠키와 저장소를 함께 씁니다. 프로필이 다르면 함께 쓰지 않습니다. 내 프로필은 에이전트와 공유되지 않습니다.

## 프로필을 만들고 로그인하기

```bash
pegboard profile create work
pegboard profile open work
```

`open`은 그 프로필의 창을 보여 줍니다. 거기서 직접 로그인할 수 있습니다.

> [!WARNING]
> 세션 탭의 화면은 녹화됩니다. 로그인은 실행 중인 세션의 탭이 아니라 `pegboard profile open`으로 연 창에서 하세요.

MCP 서버를 쓰는 에이전트는 이미 있는 에이전트 프로필을 이름으로 고를 수 있습니다. 거기에 로그인한 계정은 에이전트가 쓸 수 있는 것으로 보세요.

## 프로필 쓰기

```bash
pegboard session create --name "Work" --profile work
```

`--profile`이 없으면 세션은 `default` 프로필을 씁니다.

## 목록 보기와 지우기

```bash
pegboard profile list
pegboard profile delete work
```

열린 세션이 있는 프로필은 지울 수 없습니다.

다음: [다른 맥의 브라우저 쓰기](control-another-mac.md)
