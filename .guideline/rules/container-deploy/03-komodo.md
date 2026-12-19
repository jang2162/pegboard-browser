---
load: reference
when: "이 compose 를 Komodo 의 Git Repo Stack 으로 올리려고 Stack 을 만들거나, Stack 의 Source·Environment·File Paths·Webhook 을 고치거나, 서버에 override 파일을 둘 때"
---

# Komodo Stack 으로 올릴 때

Komodo 는 저장소를 Periphery 가 서버에 clone 하고, 그 디렉터리에서 `docker compose` 를 부른다. 앞 파일들의 규칙을 지킨 compose 는 그대로 올라간다. 이 파일은 **저장소 쪽 구성과 Komodo 쪽 설정(Stack 의 Source·Environment·File Paths)이 맞물리는 곳**만 다룬다.

## Stack 설정은 저장소 문서에 표로 남긴다

Komodo Stack 의 설정은 Komodo 안에만 있고 저장소에서는 보이지 않는다. 저장소의 배포 문서(가이드 본문과 따로, 부록이나 별도 파일)에 아래 항목을 표로 적어 둔다.

| 항목 | 적을 것 |
| --- | --- |
| Name | Stack 이름. compose project 이름이 된다(`project_name` 을 따로 주지 않으면) |
| Source | Git Repo — `git_provider` / `repo`(`<소유자>/<저장소>`) / `branch`. 비공개 저장소면 「계정 필요」 라고만 적고 `git_account` 의 값은 적지 않는다 |
| File Paths | compose 파일 목록과 **순서**(아래 절) |
| Environment | 키 목록과 설명(→ `01-environment.md` 의 표) |
| Webhook | 켬/끔과 그 이유 |
| override 파일 | 서버에서 직접 쓰는 파일이면 이름과 내용. 서버별 값은 변수로 둔다(→ `02-override.md`) |

- **Why:** Stack 을 지우거나 다른 서버에 다시 만들 때 설정을 기억에서 복원해야 한다. 순서가 중요한 `File Paths` 를 빠뜨리면 덮어쓰기 파일이 빠진 채 올라간다.
- **How to apply:** Stack 을 바꾸면 같은 커밋에서 이 표도 고친다. Komodo 서버 이름·호스트 경로는 적지 않는다(→ `00-compose.md` 「서버별 값은 저장소 문서에 적지 않는다」).

## override 파일은 `File Paths` 에 기본 파일 뒤로 직접 적는다 — Komodo 는 자동으로 읽지 않는다

```
File Paths:
  compose.yaml
  compose.override.yaml
```

Komodo 는 이를 `docker compose -f compose.yaml -f compose.override.yaml` 로 실행한다. `-f` 를 주므로 `File Paths` 에 없는 덮어쓰기 파일은 무시된다(→ `02-override.md`).

- **Why:** 로컬에서 자동으로 읽히던 파일이 Komodo 에서는 조용히 빠진다. 순서가 뒤바뀌면 기본 파일이 override 를 덮어쓴다.
- **How to apply:** 파일 이름과 순서를 Stack 설정 표에 적는다. Komodo 에는 override 파일을 UI 에서 쓰는 기능이 없으니, 파일은 아래 절대로 서버에서 직접 쓴다.

## 서버에 override 파일을 쓰기 전에 Periphery 의 clone 디렉터리 호스트 경로를 확인한다

Periphery 는 저장소를 `{stack_dir}/{Stack 이름}/{clone_path}` 에 clone 한다. `stack_dir` 의 기본값은 `{root_directory}/stacks` 이고 `root_directory` 의 기본값은 `/etc/komodo` 다. 이 경로가 호스트의 어디인지는 Periphery 컨테이너 정의에서 읽는다.

- Periphery 컨테이너 정의에서 `root_directory`·`stack_dir` 을 바꾸는 값(환경 변수 `PERIPHERY_ROOT_DIRECTORY` 등)이 있는지 본다. 없으면 기본값이다.
- `volumes` — `root_directory`(또는 `stack_dir`)가 호스트의 어느 디렉터리에 바인드돼 있는지 본다. 바인드돼 있지 않으면 호스트에서 파일을 쓸 수 없다.

- **Why:** 컨테이너 안의 경로와 호스트 경로는 다르다. 바인드된 곳을 모르고 호스트에 파일을 쓰면 Periphery 가 보지 못하고, `File Paths` 에 적어도 `docker compose` 가 파일을 찾지 못해 배포가 실패한다.
- **How to apply:**
  - 파일은 `<바인드된 호스트 경로>/<Stack 이름>/compose.override.yaml` 에 쓴다. 확인한 호스트 경로는 저장소 문서에 적지 않는다. 서버에서 파일을 쓰는 사람이 이 절로 확인한다.
  - 바인드가 없거나 `root_directory` 를 알 수 없으면 쓰기 전에 서버 관리자에게 묻는다.
  - 상대 경로 바인드 마운트(`./data`)도 이 clone 디렉터리 안을 가리킨다. 영속 데이터를 두지 않는다(→ `00-compose.md`).

## clone 을 다시 하면 서버에서 쓴 파일이 지워진다

Periphery 는 clone(재 clone 포함) 때 대상 디렉터리를 통째로 지우고 다시 clone 한다. untracked·ignored 파일도 함께 사라진다. 갱신(pull)은 지우지 않는다.

- **Why:** Stack 을 지웠다 다시 만들거나, Stack 이름·저장소·브랜치를 바꿔 다시 clone 되면 override 파일이 조용히 사라진다. 그 상태로 Deploy 하면 `File Paths` 의 파일이 없어 실패하거나, 파일이 없어도 되는 구성이면 기본 설정(닫으려던 포트가 열린 상태 등)으로 올라간다.
- **How to apply:**
  - override 파일의 내용을 저장소의 배포 문서에 그대로 적어 둔다. 서버별 값과 비밀값은 파일에 없고 변수로만 있어야 한다(→ `02-override.md`).
  - Stack 을 다시 만들거나 clone 이 다시 일어나는 변경 뒤에는 override 파일이 있는지 먼저 본다.

## 비밀값은 Komodo Variables(Secret)에 두고 Environment 에서 `[[KEY]]` 로 참조한다

Stack Environment 에서 `[[KEY]]` 는 Komodo 의 Variable 값으로 치환된다. Secret 으로 등록하면 값이 API 로 노출되지 않는다.

```
DB_PASSWORD=[[APP_DB_PASSWORD]]
API_TOKEN=[[APP_API_TOKEN]]
```

- **Why:** Environment 에 평문을 쓰면 그 Stack 을 볼 수 있는 사람에게 값이 보인다. 배포 기록도 같다 — Komodo 는 배포마다 `docker compose config` 결과(합친 설정 — 서비스의 `env_file` 로 읽은 값까지)를 기록에 남기고, 그 안에서 가리는 것은 Secret Variable 로 치환한 값뿐이다. 평문으로 넣은 비밀은 배포 기록에 그대로 남는다.
- **How to apply:** Variable 이름에 앱 이름을 앞에 붙인다(`<앱>_DB_PASSWORD`). Variable 은 Komodo 전체가 공유한다.

## 여러 곳에서 나눠 받을 값은 `additional_env_files` 를 쓴다

저장소에 커밋해도 되는 기본 값(비밀 아님)은 파일로 두고, Stack 설정의 `additional_env_files`(run directory 기준 상대 경로)에 걸 수 있다. Komodo 가 쓰는 `.env` 는 마지막에 걸려 **가장 우선한다.**

- **Why:** 서버마다 다른 값만 Stack Environment 에 두면 Environment 가 짧아지고, 공통 기본값은 저장소에서 리뷰된다.
- **How to apply:** 파일 이름을 Stack 설정 표에 적는다. 같은 키가 둘 다 있으면 Stack Environment 가 이긴다는 점을 문서에 남긴다.

## 이 Stack 의 재배포가 서비스를 끊는지 보고 Webhook 을 정한다

Komodo 의 Stack Webhook 은 push 때 `/deploy` 로 재배포한다. 재배포는 컨테이너를 다시 만든다.

- **Why:** 다른 작업(진행 중인 배포, 긴 처리)을 하는 서비스는 push 마다 재배포되면 그 작업이 끊긴다.
- **How to apply:**
  - 끊겨도 되는 서비스는 Webhook 을 켠다. 끊기면 안 되는 서비스는 끄고 사람이 Komodo 에서 Deploy 한다.
  - 정한 값과 이유를 Stack 설정 표(위)에 적는다.
