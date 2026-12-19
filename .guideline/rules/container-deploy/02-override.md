---
load: reference
when: "서버용으로 compose 의 네트워크·볼륨·포트 등을 덮어쓰는 override 파일을 쓰거나 고칠 때"
---

# 서버용 override 파일

서버에서만 달라지는 것(네트워크, 호스트 경로 볼륨, 포트 개방 여부 등)은 서버용 덮어쓰기 파일(`compose.override.yaml`)에 쓴다. `compose.yaml` 은 로컬에서도 돌게 쓰고, 이 파일에는 **달라지는 키만** 쓴다(서비스 전체를 복사하지 않는다). 파일은 서버에서 직접 쓰고 커밋하지 않는다.

- **Why:** 서버 설정을 기본 파일에 섞으면 로컬 실행이 깨지거나 서버 값이 로컬에 새고, 둘을 같이 고치다 한쪽을 빠뜨린다.
- **How to apply:** 아래 절을 따른다. 서버마다 값이 같고 커밋해도 되면 파일을 저장소에 커밋하는 방법도 있다. 그때는 ignore 절이 필요 없다. Komodo 로 올리면 파일을 둘 자리와 `File Paths` 를 `03-komodo.md` 로 정한다.

## 서버에서 덮어쓰기 파일을 어떻게 읽는지 정해 둔다 — `-f` 를 주면 자동으로 읽지 않는다

Docker Compose 는 `-f` 를 주지 않을 때만 `compose.override.yaml` 을 자동으로 읽는다. `-f compose.yaml` 처럼 파일을 지정해 부르는 순간 덮어쓰기 파일은 빠진다. 서버에서는 늘 두 파일을 순서대로 준다.

```bash
docker compose -f compose.yaml -f compose.override.yaml up -d
```

뒤 파일이 앞 파일을 덮어쓰고 새 항목을 더한다.

- **Why:** 로컬에서는 `docker compose up` 이 이 파일을 자동으로 읽어 되던 구성이, 파일을 지정해 부르는 배포(스크립트, Komodo 의 `File Paths`)에서는 조용히 빠진다. 순서가 뒤바뀌면 기본 파일이 override 를 덮어쓴다.
- **How to apply:** 파일을 쓴 뒤 서버에서 `docker compose -f compose.yaml -f compose.override.yaml config --quiet` 로 검사하고 올린다. 파일 이름과 순서를 배포 문서에 적는다. 파일 내용도 저장소의 배포 문서에 적어 둔다 — 서버를 다시 만들거나 디렉터리가 지워지면 이 파일만 사라진다. 서버별 값은 모두 변수로 받으므로(아래 「override 파일에 서버 값을 직접 쓰지 않는다」) 파일을 그대로 옮겨도 된다.

## override 파일은 저장소에서 ignore 한다

저장소의 `.gitignore` 에 그 파일 이름을 올린다. 파일은 서버에만 있고 커밋되지 않는다.

```gitignore
# 서버에서 직접 쓰는 override. 서버마다 다르며 커밋하지 않는다
/compose.override.yaml
```

- **Why:** 서버의 저장소를 `git pull` 로 갱신하면(Komodo 의 Periphery 도 `git checkout -f` 와 `git pull --rebase --force` 를 부른다) untracked 파일은 남지만, **같은 이름의 파일이 저장소에 추적되기 시작하면** 갱신이 그 파일에서 충돌한다. ignore 하지 않으면 누군가 서버 파일을 `git add` 해 커밋하거나, 개발자가 같은 이름을 커밋해 충돌을 만든다.
- **How to apply:**
  - `.gitignore` 에 추가한 뒤 그 파일이 이미 추적 중이 아닌지 본다(`git ls-files compose.override.yaml` 이 비어야 한다). 추적 중이면 `git rm --cached` 로 뺀다.
  - **저장소가 이미 커밋된 `compose.override.yaml`(개발용 공용 설정 등)을 갖고 있으면 이 이름을 쓰지 않는다.** 서버용 파일 이름을 다르게 정해(예: `compose.server.yaml`) 이 절과 위 절의 이름을 바꾼다.
  - `.gitignore` 자체는 저장소에 커밋되므로, 서버에 clone 한 저장소에도 같은 ignore 가 적용된다.

## 리스트 항목(`ports`·`volumes`·`networks`)은 합쳐진다 — 바꾸려면 `!override`, 없애려면 `!reset`

덮어쓰기 파일에 `ports` 를 쓰면 기본 파일의 포트가 **사라지지 않고 더해진다.** `volumes` 는 마운트 대상(target)이 같은 것만 바뀌고 나머지는 남는다. `networks` 도 합쳐진다(`default` 가 남는다).

| 하고 싶은 것 | 덮어쓰기 파일 |
| --- | --- |
| 포트를 다른 값으로 **바꾼다** | `ports: !override` 다음에 새 목록 |
| 포트를 **모두 닫는다** | `ports: !reset []` |
| 볼륨을 서버 경로로 **통째로 바꾼다** | `volumes: !override` 다음에 새 목록 |
| 네트워크를 지정한 것으로 **바꾼다** | `networks: !override` 다음에 새 목록 |
| 마운트 하나만 바꾼다 | 같은 target 으로 다시 쓴다(`!override` 불필요) |

```yaml
# compose.override.yaml
services:
  app:
    ports: !reset []              # 기본 파일의 "8080:80" 을 닫는다. 외부 접근은 프록시를 통해서만
    volumes: !override
      - ${DATA_HOST_DIR:?DATA_HOST_DIR is required}:/data
    networks: !override
      - proxy                       # default 를 빼고 외부 네트워크만 쓴다

networks:
  proxy:
    external: true
    name: ${PROXY_NETWORK:?PROXY_NETWORK is required}
```

- **Why:** 로컬에서 `-f` 두 개로 `docker compose config` 를 돌려 확인한 동작이다. `!override`·`!reset` 없이 `ports: ["9090:80"]` 만 쓰면 `8080` 과 `9090` 이 모두 열린다. 서버에서 닫으려던 포트가 열린 채 배포된다.
- **How to apply:**
  - `!reset`·`!override` 는 오래된 Compose 에서는 읽히지 않는다. 서버 Compose 에서 같은 `config` 명령이 되는지 확인한다(`docker compose version`).
  - 덮어쓴 결과를 로컬에서 확인한다: `docker compose -f compose.yaml -f compose.override.yaml config` 에서 `ports`·`volumes`·`networks` 를 본다.
  - `networks` 를 `!override` 하면 `default` 도 빠진다. 같은 Stack 안의 서비스끼리 통신해야 하는 서비스는 `default` 도 목록에 쓴다.

## 외부 네트워크는 `external: true` 로 선언하고, 서버에 먼저 있어야 한다

이미 서버에 있는 네트워크(프록시와 공유하는 것 등)에 붙으려면 최상위 `networks` 에 `external: true` 로 선언한다.

```yaml
networks:
  proxy:
    external: true
    name: ${PROXY_NETWORK:?PROXY_NETWORK is required}   # 서버에 있는 실제 네트워크 이름
```

- **Why:** `external` 이 아니면 compose 가 `<project>_proxy` 라는 새 네트워크를 만들어 프록시와 같은 네트워크에 있지 않다. `external: true` 인데 서버에 그 네트워크가 없으면 `up` 이 실패한다.
- **How to apply:** 서버에 그 네트워크가 미리 있어야 한다는 점과 변수 이름(`PROXY_NETWORK`)을 배포 문서에 적는다. 실제 네트워크 이름은 서버의 `.env`(Stack Environment)에만 둔다.

## 프록시 뒤에 두는 서비스는 서버용 파일에서 `ports` 를 `!reset` 한다

프록시가 같은 네트워크에서 컨테이너 이름으로 접근하면 호스트 포트가 필요 없다.

- **Why:** 호스트 포트를 열어 두면 프록시를 거치지 않는 접근 경로가 생기고, 같은 서버의 다른 Stack 과 호스트 포트가 겹치면 `up` 이 실패한다.
- **How to apply:** 기본 파일은 로컬 확인용으로 `ports` 를 둘 수 있고, 서버용 덮어쓰기 파일에서 `ports: !reset []` 한다. 서버에서만 열어야 하면 기본 파일에는 두지 않고 덮어쓰기 파일에 쓴다.

## override 파일에 서버 값을 직접 쓰지 않는다 — `${VAR:?}` 로 받는다

네트워크 이름·호스트 경로·비밀번호처럼 서버가 정하는 값은 `${DATA_HOST_DIR:?DATA_HOST_DIR is required}` 처럼 필수 변수로 받고, 값은 서버의 `.env`(Stack Environment)에 둔다. 변수를 다루는 규칙은 `01-environment.md` 를 따른다.

- **Why:** 이 파일은 커밋하지 않으므로 내용을 배포 문서에 적어 둬야 되살릴 수 있다. 값이 파일에 박혀 있으면 문서에 옮길 때 서버별 값이 저장소에 들어간다(`00-compose.md` 「서버별 값은 저장소 문서에 적지 않는다」). 변수로 받으면 파일을 그대로 문서에 옮길 수 있다.
- **How to apply:** 파일에 남는 것은 구조(`!reset`·`!override`, 어떤 네트워크에 붙는지)와 변수 이름뿐인지 본다. 변수 이름과 의미는 환경 변수 표에 더한다.
