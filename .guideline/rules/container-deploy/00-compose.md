---
load: reference
when: "배포용 compose 파일을 새로 만들거나 서비스·볼륨·이미지 빌드·컨테이너 이름을 고칠 때, 또는 배포 가이드를 쓸 때"
---

# 배포용 compose 구성

## 서버별 값은 저장소 문서에 적지 않는다 — 서버 이름·호스트 경로·프록시 네트워크 이름·레지스트리 계정

저장소의 compose 파일과 문서는 누가 어느 서버에 올려도 그대로 쓰이게 쓴다. 서버(또는 Komodo 서버) 이름, 서버의 배포 디렉터리 경로, 프록시 네트워크 이름, 레지스트리 계정은 문서에 쓰지 않고, 모른다고 `<…>` 빈칸으로 남기지도 않는다. 이 값은 배포하는 사람이 서버(또는 Komodo)에서 정한다.

- **Why:** 이 값은 서버마다 다르고 저장소에서 알 수 없다. 문서에 적으면 다른 서버에서 틀리고, 빈칸으로 두면 채워지지 않은 채 남는다.
- **How to apply:**
  - 서버마다 달라지는 값은 환경 변수(`${VAR:?}`)나 서버용 override 파일이 갖게 하고, 문서에는 변수 이름과 의미만 적는다(→ `01-environment.md`).
  - 에이전트는 이 값들을 사용자에게 묻거나 보고에서 「채울 값」으로 세지 않는다.

## 배포 가이드는 Docker 기준으로 쓴다 — 배포 도구에 한정하지 않는다

저장소에 배포 가이드가 필요하면 `docker compose` 로 올리는 방법(필요한 파일, 환경 변수, 실행·확인 명령)을 쓴다. Komodo 는 그 compose 를 올리는 여러 방법 중 하나다. Komodo 를 전제로 한 단계(Stack 만들기, UI 조작)로 가이드를 채우지 않는다.

- **Why:** 도구에 한정한 가이드는 그 도구를 쓰지 않는 환경(로컬, 다른 서버)에서 쓸 수 없다.
- **How to apply:** 가이드 본문은 Docker 기준으로 쓴다. Komodo Stack 설정 표(`03-komodo.md`)는 가이드 본문에 섞지 않고 따로(부록이나 별도 파일) 둔다.

## 호스트 경로를 compose 에 박지 않는다 — 환경 변수로 받는다

compose 의 상대 경로 바인드 마운트(`./data`)는 compose 파일이 있는 디렉터리, 곧 서버에 올린 저장소 안을 가리킨다. 그 디렉터리는 배포할 때 바뀌는 자리지 데이터를 두는 자리가 아니다. 영속 데이터·설정의 **호스트 경로는 환경 변수로 받는다.**

```yaml
volumes:
  - ${DATA_HOST_DIR:?DATA_HOST_DIR is required}:/data
```

- **Why:** 호스트 경로를 파일에 박으면 서버마다 다른 값을 쓰지 못한다. 상대 경로로 두면 데이터가 저장소 디렉터리 안에 쌓이고, Komodo 처럼 저장소를 다시 clone 하는 도구에서는 함께 지워진다(→ `03-komodo.md`).
- **How to apply:** 호스트 경로는 서버의 `.env`(Komodo 면 Stack Environment)로 넣는다. 서버 전용 고정 경로는 덮어쓰기 파일에 둘 수도 있다(→ `02-override.md`).

## 이미지를 저장소 코드로 빌드하면 `pull_policy: build` 를 쓴다

레지스트리에 없는 이미지(`build:` 로 만드는 것)는 `pull_policy: build` 를 둔다.

```yaml
services:
  app:
    build: .
    image: app:local
    pull_policy: build   # 레지스트리 이미지가 아니다: pull 은 건너뛰고 up 할 때마다 저장소 코드로 빌드
```

- **Why:** `docker compose pull && docker compose up -d` 처럼 `--build` 없이 올리면, 서버에 같은 이름의 옛 이미지가 남아 있을 때 `up` 이 그것을 그대로 띄운다 — push 한 코드가 배포되지 않는데 배포는 성공으로 끝난다. Komodo 의 Deploy 가 바로 이렇게 부른다(Auto Pull 다음 `up -d`, `--build` 없음. `build` 는 Stack 의 Run Build 를 켰을 때만). 이 줄이 있으면 `pull` 은 그 서비스를 건너뛰고(「No image to be pulled」) `up` 이 매번 저장소 코드로 빌드한다.
- **How to apply:**
  - 레지스트리 이미지를 쓰는 서비스는 이 줄을 두지 않는다.
  - 이 줄을 둔 Komodo Stack 은 Run Build 를 꺼 둔다. 켜면 빌드를 한 번 더 부를 뿐이다.

## 컨테이너 이름은 서버 전체에서 하나뿐이다

`container_name` 을 쓰면 같은 서버의 다른 compose 프로젝트(Komodo Stack)·수동 컨테이너와 겹치지 않아야 한다. 겹치면 컨테이너를 만들지 못해 배포가 실패한다.

- **Why:** Docker 의 컨테이너 이름은 compose project 와 상관없이 서버 안에서 유일하다.
- **How to apply:** 이름을 정하지 않아도 되면 `container_name` 을 쓰지 않는다. 쓰면 앞에 서비스·프로젝트 이름을 붙인다.
