# 서버를 직접 띄우기 (자체 호스팅)

Pegboard의 원격 제어는 사용자가 직접 띄운 `pegboard-server` 하나로 클라이언트 기기와 원격 머신(릴레이)을 잇는다. 이 문서는 그 서버를 Ubuntu 머신에 컨테이너로 띄우고 지키는 법이다. 이 방식을 고른 이유는 [4단계 설계](./plans/2026-12-04-phase4-relay-design.md)의 K24, K25.

지원하는 길은 하나다: 서버 머신에서 이 저장소를 클론하고 `docker compose up -d --build`. 이미지는 그 머신에서 소스로 빌드한다(amd64와 arm64. 미리 만든 이미지도, 공개 호스팅 서비스도 없다). 이 문서의 이름과 주소는 모두 자리표시다(`pegboard.example.invalid`). 실제 값은 저장소에 적지 않고 서버 머신의 `.env`(git이 무시한다)에만 둔다.

## 1. 필요한 것

- **Ubuntu 머신 하나** (22.04 또는 24.04, amd64나 arm64). 이미지 빌드에 메모리 2 GB쯤과 빈 디스크 3 GB쯤이 든다(추정. 1 GB 머신이면 스왑을 켠다). 빌드가 끝나면 이미지는 70 MB 안팎이다.
- **Docker Engine과 compose 플러그인.** Docker의 apt 저장소에서 설치한다([docs.docker.com/engine/install/ubuntu](https://docs.docker.com/engine/install/ubuntu/)): `docker-ce`, `docker-ce-cli`, `containerd.io`, `docker-buildx-plugin`, `docker-compose-plugin`. Ubuntu의 `docker.io` 꾸러미는 compose 판이 낮을 수 있다. `docker compose version`이 v2 이상이면 된다.
- **git.**
- **도메인의 하위 이름 하나.** DNS의 A(그리고 IPv6가 있으면 AAAA) 레코드가 그 머신의 공인 주소를 가리킨다.
- **바깥에서 닿는 포트**: 443/tcp(가능하면 443/udp도), 그리고 Caddy가 인증서를 받는 80/tcp. 공유기 뒤의 집 머신이면 두 포트를 그 머신으로 포워딩한다. 그게 안 되면 「포트 포워딩을 쓸 수 없을 때」 절.
- 클라이언트 기기와 릴레이는 macOS만 된다(키 저장소가 macOS 키체인). 서버만 리눅스다.

## 2. 처음 띄우기 (Caddy와 함께)

Caddy가 인증서를 받고 갱신하며 TLS를 끝낸다. `pegboard-server`는 compose 내부망에서 평문 HTTP로 듣고, 바깥에는 Caddy의 80과 443만 열린다.

```sh
git clone <이 저장소의 주소> pegboard
cd pegboard
cp .env.example .env
nano .env
```

`.env`에서 바꾸는 값:

| 이름 | 뜻 |
|---|---|
| `PEGBOARD_DOMAIN` | 서버의 이름(`pegboard.example.invalid` 자리). 기기가 `--server https://<이 이름>`으로 쓴다 |
| `PEGBOARD_TLS` | Let's Encrypt 계정의 이메일. 비워 두면 Caddy가 시작하지 않는다(로그에 이유가 나온다) |
| `COMPOSE_PROFILES` | `caddy` 그대로(Caddy를 쓰지 않는 길은 「이미 리버스 프록시가 있을 때」 절) |
| `PEGBOARD_DATA` | 비워 두면 Docker 볼륨(`pegboard_pegboard-data`). 호스트 디렉터리를 쓰려면 그 경로(「데이터를 호스트 디렉터리에 둘 때」 절) |

필요할 때만 바꾸는 값:

| 이름 | 기본값 | 뜻 |
|---|---|---|
| `PEGBOARD_PUBLIC_URL` | `https://<PEGBOARD_DOMAIN>` | 기기가 쓰는 주소. 다른 포트로 닿을 때 적는다 |
| `PEGBOARD_HTTPS_PORT`, `PEGBOARD_HTTP_PORT` | `443`, `80` | Caddy가 여는 호스트 포트 |
| `PEGBOARD_PROXY_LISTEN` | `127.0.0.1:8080` | 호스트의 리버스 프록시가 닿는 평문 포트. 루프백에만 둔다 |
| `COMPOSE_PROJECT_NAME` | `pegboard` | 컨테이너, 네트워크, 볼륨 이름의 앞부분. 바꾸면 볼륨 이름도 `<이 값>_pegboard-data`가 된다 |

띄우고 확인한다:

```sh
docker compose up -d --build          # 첫 빌드는 몇 분 걸린다
docker compose ps                     # server가 healthy, caddy가 running
docker compose logs caddy | grep -i certificate   # 인증서 발급
curl https://pegboard.example.invalid/v1/health   # {"ok":true,...}
```

compose의 두 서비스는 읽기 전용 파일 시스템, 모든 권한 뺌(`cap_drop: ALL`), `no-new-privileges`로 돈다. Caddy만 80·443을 열 권한(`NET_BIND_SERVICE`)을 받는다. 기본 이미지(Rust, distroless, Caddy)는 다이제스트로 고정했다. 서버는 `--trust-proxy`로 Caddy가 붙인 `X-Forwarded-For`의 마지막 값을 클라이언트 주소로 쓴다(속도 제한과 감사). 이 옵션은 compose에만 있고 이미지의 기본 명령에는 없다.

## 3. 첫 계정의 부트스트랩 코드

신뢰는 서버 셸에서 시작한다. 서버 머신에서:

```sh
docker compose exec server pegboard-server account add me
```

코드 한 줄이 그 터미널에만 나온다(표준 출력. 설명은 표준 오류). 서버 로그(`docker compose logs`)에는 남지 않고, 서버에는 해시만 남는다. 코드는 24시간, 한 번만 쓰인다.

- 코드를 채팅이나 이슈, 공유 문서에 붙이지 않는다. 첫 기기까지 직접 옮긴다(같은 사람이 ssh로 서버에 들어가 있으면 그 화면에서 읽어 노트북에 친다).
- 잃어버렸거나 24시간이 지났으면 `docker compose exec server pegboard-server account bootstrap me`로 새 코드를 받는다(첫 기기가 아직 없을 때만).
- `me`는 서버 안에서만 쓰는 계정 이름이다.

첫 기기(노트북)에서:

```sh
pegboard login --server https://pegboard.example.invalid --bootstrap <코드> --name laptop
pegboard whoami
```

그 뒤의 기기와 원격 머신은 짝짓기로 들어온다.
1. 원격 맥에서 `pegboard relay enroll --server https://pegboard.example.invalid`를 실행한다.
2. 그 화면의 코드를 노트북의 `pegboard approve <코드>`에 넣는다.
3. 이름·OS·지문이 원격 맥 화면과 같은지 보고 y를 누른다.
4. 원격 맥에서 Pegboard를 한 번 켜 키체인 질문에 답하고 `pegboard relay install`을 실행한다.
5. 노트북에서 `pegboard browser list`로 확인한다.

## 4. 방화벽

- 바깥으로 여는 것: 80/tcp, 443/tcp, 443/udp. ufw를 쓰면 `sudo ufw allow 80/tcp`, `sudo ufw allow 443`.
- **Docker가 낸 포트는 ufw를 지나친다.** compose의 `ports`(그리고 `docker run -p`)는 Docker가 iptables에 직접 넣으므로, ufw로 막아도 열린다. 그래서 compose는 낼 포트만 낸다.
  - Caddy의 80과 443
  - 서버의 평문 포트: 루프백에만(`PEGBOARD_PROXY_LISTEN=127.0.0.1:8080`)
- `PEGBOARD_PROXY_LISTEN`을 바깥 주소(`0.0.0.0:…`)로 바꾸지 않는다. 그 포트는 평문이고 `X-Forwarded-For`를 믿는다.
- 서버 머신에 SSH를 열어 둔다면 ufw의 `OpenSSH` 허용을 먼저 넣고 ufw를 켠다.
- 원격 맥(릴레이)은 어떤 포트도 열지 않는다. 바깥 방향 연결 하나뿐이다.

## 5. 다른 설정

### 이미 리버스 프록시가 있을 때 (Caddy 없이)

`.env`에서 `COMPOSE_PROFILES=`(빈 값)으로 두면 Caddy가 뜨지 않는다. 서버는 `127.0.0.1:8080`(`PEGBOARD_PROXY_LISTEN`)에서 평문으로 듣는다. 그 머신의 프록시가 TLS를 끝내고 그리로 넘긴다. `PEGBOARD_TLS`는 쓰이지 않는다. `PEGBOARD_DOMAIN`은 그대로 공개 이름이다. 그 이름이 아닌 주소(다른 포트)로 닿으면 `PEGBOARD_PUBLIC_URL`을 적는다.

nginx라면:

```nginx
server {
    listen 443 ssl;
    http2 on;
    server_name pegboard.example.invalid;
    # ssl_certificate ... (그 머신의 인증서)

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_read_timeout 1h;
        proxy_send_timeout 1h;
        proxy_buffering off;
    }
}
```

- 웹소켓 업그레이드를 넘긴다. 터널은 오래 사는 연결이고 20초마다 핑이 오간다.
- 유휴 끊기는 120초보다 길게 둔다.
- 클라이언트 주소는 `X-Forwarded-For`의 **끝에 덧붙여야** 한다(`$proxy_add_x_forwarded_for`). 서버는 마지막 값을 믿으므로, 클라이언트가 보낸 헤더를 그대로 넘기면 누구나 자기 주소를 고를 수 있다.
- 같은 이유로, 그 머신에서 `127.0.0.1:8080`에 직접 닿을 수 있는 다른 프로세스는 주소를 꾸밀 수 있다. 이것이 흔드는 것은 속도 제한과 감사의 IP뿐이다. 인증과 기록은 흔들지 못한다.

### 데이터를 호스트 디렉터리에 둘 때

기본은 Docker 볼륨이다. 호스트 경로를 쓰려면 그 디렉터리를 컨테이너의 사용자(uid 65532)가 쓰게 만든 뒤 `.env`에 적는다:

```sh
sudo install -d -o 65532 -g 65532 -m 0700 /srv/pegboard
echo 'PEGBOARD_DATA=/srv/pegboard' >> .env
```

### 인증서 파일로 직접 (프록시 없이)

서버가 TLS를 직접 할 수도 있다(`--tls-cert`, `--tls-key`. `SIGHUP`이면 인증서를 다시 읽는다). 이 길은 compose 밖이다. compose는 프록시 뒤의 평문만 쓴다.

```sh
docker build -f server/Dockerfile -t pegboard-server:local .
docker run -d --name pegboard --restart unless-stopped -p 443:8443 \
  --read-only --cap-drop ALL --security-opt no-new-privileges \
  -v pegboard-data:/data -v /etc/pegboard/tls:/tls:ro \
  pegboard-server:local serve --listen 0.0.0.0:8443 \
  --public-url https://pegboard.example.invalid --tls-cert /tls/fullchain.pem --tls-key /tls/privkey.pem
docker kill -s HUP pegboard        # 인증서를 바꾼 뒤
```

`--public-url`은 서명과 짝짓기가 묶는 주소다. 기기가 `pegboard login --server`에 쓰는 주소와 글자까지 같아야 한다(끝의 `/`와 `:443`은 없어도 같다).

### 사설 CA

도메인 없이 IP나 내부 이름으로 띄우면 공인 인증서를 받을 수 없다. 이때는 둘 중 하나를 쓴다.
- Caddy의 자체 CA를 쓴다(`PEGBOARD_TLS=internal`). 그 루트 인증서는 `docker compose exec caddy cat /data/caddy/pki/authorities/local/root.crt`로 꺼낸다.
- 사설 CA로 만든 인증서를 쓴다(앞 절).

기기와 릴레이는 그 CA를 넘긴다: `pegboard login --server … --ca-file ca.pem`, `pegboard relay enroll --server … --ca-file ca.pem`. CA 파일은 pegboard 홈에 복사돼 계속 쓰인다.

## 6. 백업과 되살리기

데이터는 SQLite 하나(`/data/pegboard.sqlite3`)다. 서버를 멈추지 않고 백업한다:

```sh
docker compose exec server pegboard-server backup /data/backup.sqlite3
docker compose cp server:/data/backup.sqlite3 ./pegboard-backup-$(date +%F).sqlite3
docker compose exec server pegboard-server check     # 모든 계정 기록이 뿌리부터 검증되는지
```

cron으로 매일 돌리고 파일을 머신 밖으로 옮겨 둔다. 백업에는 비밀이 없다(키는 기기에, 토큰과 코드는 해시만). 그래도 구성원 이름, 공개 키, 접속 IP 같은 메타데이터가 있으니 남이 볼 수 있는 곳에 두지 않는다.

되살리기:

```sh
docker compose stop server
docker run --rm -v pegboard_pegboard-data:/data -v "$PWD:/restore:ro" alpine \
  sh -c 'rm -f /data/pegboard.sqlite3-wal /data/pegboard.sqlite3-shm && cp /restore/pegboard-backup-YYYY-MM-DD.sqlite3 /data/pegboard.sqlite3 && chown 65532:65532 /data/pegboard.sqlite3'
docker compose start server
docker compose exec server pegboard-server check
```

(서버 이미지(distroless)에는 셸이 없어 다른 이미지로 파일을 바꾼다. 볼륨 이름은 `COMPOSE_PROJECT_NAME`을 바꿨으면 다르다. `docker volume ls`로 확인한다. 호스트 디렉터리를 쓰면 그 디렉터리에서 같은 일을 한다.)

`docker compose down -v`는 데이터 볼륨까지 지운다. 서버를 내릴 때는 `-v` 없이 `docker compose down`.

## 7. 판 올리기

```sh
cd pegboard
git pull
docker compose up -d --build
docker image prune -f        # 바뀐 이미지가 남긴 이름 없는 이미지
```

- `compose.yaml`의 `pull_policy: build` 때문에 `up`은 `--build` 없이도 매번 이 체크아웃으로 이미지를 만든다(바뀐 것이 없으면 캐시로 금방 끝난다).
- `.env`는 git이 건드리지 않는다. `.env.example`에 새 값이 생겼는지 `git diff`로 본다.
- 저장소의 판(`user_version`)이 이미지보다 새것이면 서버는 시작하지 않는다. 되돌린 이미지가 새 저장소를 망치지 않게 하려는 것이다. 되돌리려면 백업도 그 판의 것으로 되돌린다.
- 서버는 시작할 때 낡은 저장소를 자기 판으로 한 트랜잭션에 올린다. 그 뒤에는 낮은 판만 아는 이미지로 되돌려도 시작하지 않으므로, 판을 올리기 전에 백업한다.
- 클라이언트와 릴레이는 주·부 판이 같아야 서로 말한다(`relay_version` 오류). 서버는 기록과 터널을 해석하지 않으므로 판이 조금 달라도 된다.

## 8. 로그와 감사

- 서버 로그는 표준 출력이다(`docker compose logs server`). 비밀은 없다. compose가 로그 회전(10 MB × 5)을 켜 둔다.
- 감사 기록은 저장소의 표에 있다(90일 보존): `docker compose exec server pegboard-server audit [--account me] [--since 2026-12-01T00:00:00Z]`.
  - 인증 성공과 실패, 부트스트랩
  - 기록 더하기와 거절
  - 짝짓기와 그 실패
  - 릴레이 접속
  - 스트림 열기·거절·닫기(바이트와 시간)
  - 폐기에 따른 끊기
- 같은 릴레이 키로 두 번째 연결이 오면 `relay.duplicate`가 남는다. 키가 두 곳에 있다는 신호다.

## 9. 포트 포워딩을 쓸 수 없을 때

터널 서비스(예: Cloudflare Tunnel)를 앞단으로 둘 수 있다. 「이미 리버스 프록시가 있을 때」 절처럼 서버는 루프백 포트에서 듣고, 터널 서비스의 에이전트가 그리로 넘긴다.
- 웹소켓 유휴 한도(흔히 100초 안팎 [미확인])보다 서버의 핑(20초)이 짧아 연결은 유지될 것으로 본다.
- 터널 서비스는 TLS를 끝내므로 토큰과 메타데이터를 본다. 명령과 결과는 종단 간 채널 안이라 보지 못한다.

## 10. 서버가 볼 수 있는 것과 없는 것

| 본다 | 보지 못한다 |
|---|---|
| 계정 이름, 구성원의 ID·이름·종류·OS·판, 공개 키 | 개인 키(기기와 릴레이의 키체인에만) |
| 계정 기록(누가 누구를 더하고 뺐나, 권한) | 기록을 지어내거나 바꾸는 법(모든 항목이 기기 서명이고 모든 구성원이 뿌리부터 검증한다) |
| 접속 IP, 언제 어느 기기가 어느 릴레이에 스트림을 열었나, 바이트 수와 시간 | 스트림 안의 명령과 결과(Noise IK 종단 간 암호화), 스크린샷, 입력값 |
| 짝짓기 채널 번호 | 짝짓기 코드의 비밀(SPAKE2: 서버는 한 번 맞혀 볼 수만 있고, 틀리면 짝짓기가 깨진다) |
| 토큰과 부트스트랩 코드의 해시 | 토큰과 코드 자체(TLS 앞단은 본다) |

서버가 통째로 뚫려도 공격자가 얻는 것은 서비스 거부와 위의 메타데이터다. 남는 위험은 둘이다. 첫 기기를 만드는 순간의 서버, 그리고 새 기록 항목을 일부 구성원에게 숨기는 것이다. 숨기는 동안 릴레이는 닫힌 쪽으로 멈춘다.

## 11. 서버가 장악됐다고 의심될 때

1. 서버를 멈추고 감사와 로그를 보관한다(`docker compose stop`, 「백업과 되살리기」 절의 백업).
2. 새 머신(또는 깨끗하게 다시 설치한 머신)에 「필요한 것」부터 「첫 계정의 부트스트랩 코드」 절까지를 따라 서버를 띄운다.
3. 믿을 수 있는 기기에서 새 부트스트랩 코드로 `pegboard login --bootstrap`을 실행해 새 계정의 뿌리를 만든다.
   - 기존 기기는 `pegboard logout`을 먼저 실행한다.
   - 연결이 안 되면 홈의 `remote.json`과 키체인의 "Pegboard Device Key" 항목을 직접 지운다.
4. 원격 맥마다 `pegboard relay forget`, `relay enroll`, `relay install` 순서로 다시 들인다.

같은 서버를 계속 쓰며 계정만 다시 시작할 수도 있다.
1. `docker compose exec server pegboard-server account reset <이름>`을 실행한다(이름을 다시 쳐서 확인한다).
2. `docker compose restart server`로 서버를 다시 시작한다.
3. `account bootstrap <이름>`으로 새 코드를 받는다.

## 12. 이 길을 개발 기기에서 시험하기

`scripts/compose-e2e.sh`는 지금 커밋을 임시 디렉터리에 새로 클론하고 시험한다.
- `.env`: 로컬 값으로 만든다. `localhost`, Caddy 자체 CA, 포트 18443·18081·18080을 쓴다.
- 띄우기: `docker compose up -d --build`.
- 점검:
  - 컨테이너의 하드닝(읽기 전용, 권한 뺌)
  - 서버 포트가 루프백에만 묶였는지
  - 부트스트랩 코드가 로그에 없는지
- 끝까지 시험(`crates/pegboard-cli/tests/compose_e2e.rs`):
  1. CLI로 로그인
  2. 릴레이 등록과 승인(가짜 터미널에서 y)
  3. 터널로 원격 세션
  4. 감사에 남은 스트림 확인
- Caddy 없는 설정: 서버만 뜨는지 본다.
- 마지막에 `docker compose down -v --rmi local`로 모두 지운다. 실패해도 지운다.
