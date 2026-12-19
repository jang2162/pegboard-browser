---
load: reference
when: "배포하는 compose 에 환경 변수를 추가·변경하거나, 서버의 .env(Komodo 면 Stack Environment)를 채울 때"
---

# 배포 환경 변수

## 서버의 `.env` 는 compose 의 보간용이다 — 컨테이너로 넘기려면 `environment:` 에 쓴다

`docker compose` 는 프로젝트 디렉터리의 `.env`(또는 `--env-file`)를 **compose 파일 안의 `${VAR}` 를 채우는 데** 쓴다. 컨테이너 환경 변수로는 자동으로 들어가지 않는다. Komodo 도 같다: Stack 의 Environment 를 `.env` 파일(기본 `env_file_path: .env`)로 써서 `--env-file` 로 준다.

```yaml
services:
  app:
    environment:
      DB_HOST: ${DB_HOST:?DB_HOST is required}   # 이렇게 써야 컨테이너가 받는다
```

- **Why:** `.env` 에 키를 넣고 compose 의 `environment:` 에 안 쓰면 값은 서버에 있는데 앱은 못 받는다. 오류도 없다. (로컬에서 `.env` 에 `FOO=1` 만 두고 `docker compose config` 를 해 봐도 컨테이너 환경에 `FOO` 가 없다.)
- **How to apply:** 새 변수는 compose 의 `environment:`(또는 서비스의 `env_file`)에 쓴 뒤 서버의 `.env`(Stack Environment)에 넣는다.

## 필수값은 `${VAR:?메시지}`, 선택값은 `${VAR:-기본값}` 으로 쓴다

```yaml
API_URL: ${API_URL:?API_URL is required}   # 없으면 up 단계에서 바로 실패
LOG_LEVEL: ${LOG_LEVEL:-info}              # 없으면 info
```

- **Why:** 아무 표기 없는 `${VAR}` 는 값이 없으면 빈 문자열이 되어, 앱이 떠도 잘못 설정된 채 돈다. `:?` 는 배포를 compose 단계에서 멈춘다.
- **How to apply:** 기본값이 있어도 안전한지(운영에서 틀리면 곤란한 값이 아닌지) 보고 `:-` 를 쓴다. 비밀값·접속 주소에는 기본값을 두지 않는다.

## 비밀값은 저장소에 두지 않는다 — compose 에는 참조만 둔다

`.env` 파일·`environment:` 에 비밀값을 커밋하지 않는다. compose 에는 `${DB_PASSWORD:?...}` 참조만 두고, 값은 서버에만 둔다. Komodo 로 올리면 값은 Komodo Variables(Secret)에 두고 Environment 에서 `[[KEY]]` 로 참조한다(→ `03-komodo.md`).

- **Why:** compose 와 저장소 문서는 커밋되어 이력에 남는다.
- **How to apply:** 서버에서 `docker compose … config` 를 부르면 `.env` 의 값을 비밀까지 그대로 찍는다. 그 출력을 로그·대화·이슈에 붙이지 않는다. 파일이 맞는지만 보려면 값을 찍지 않는 `config --quiet`(검사만)나 `config --services` 를 쓴다.

## 환경 변수 목록을 저장소에 문서로 남긴다

서버의 `.env`(Stack Environment)에 넣을 키 전부를 저장소의 `.env.example` 이나 배포 문서의 표로 적는다.

| 키 | 필수 | 설명 | 예시 |
| --- | --- | --- | --- |
| `DATA_HOST_DIR` | 필수 | 영속 데이터를 둘 호스트 경로 | `/data/app` |
| `LOG_LEVEL` | 선택(`info`) | 로그 수준 | `debug` |
| `DB_PASSWORD` | 필수(비밀) | DB 비밀번호. Komodo 면 `[[<앱>_DB_PASSWORD]]` 로 참조 | |

- **Why:** compose 의 `${…}` 를 읽어야만 필요한 키를 알 수 있으면, 새 서버에 올릴 때 빠뜨린다. 필수값 누락은 `up` 에서야 드러난다.
- **How to apply:**
  - 필수/선택, 기본값, 의미, 비밀 여부를 적는다. 비밀값은 예시에 실제 값을 쓰지 않는다.
  - compose 에 변수를 추가·삭제하면 같은 커밋에서 이 목록도 고친다.
  - `.env.example` 은 compose 의 로컬 실행용으로도 쓸 수 있게 두되, 실제 `.env` 는 커밋하지 않는다(`.gitignore`).

## 환경 변수를 바꾼 뒤에는 다시 올린다

- **Why:** 떠 있는 컨테이너의 환경은 `up` 때 정해진다. `.env`(Stack Environment)만 바꾸고 다시 올리지 않으면 컨테이너는 옛 값으로 돈다.
- **How to apply:** 값을 바꾼 뒤 `docker compose up -d`(Komodo 면 Stack Deploy)를 다시 한다.
