# 서버를 직접 띄우기 (자체 호스팅)

Pegboard의 원격 제어(4단계)는 사용자가 직접 띄운 `pegboard-server` 하나로 클라이언트 기기와 원격 머신(릴레이)을 잇는다. 이 문서는 그 서버를 컨테이너로 띄우고 지키는 법이다. 설계는 [4단계 설계](./plans/2026-12-04-phase4-relay-design.md) 6.5, 6.12절.

공개 호스팅 서비스는 없고 이미지도 게시하지 않는다(설계 9절 4, 5). 이미지는 이 저장소에서 직접 빌드한다. 아래 예시의 이름은 모두 자리표시다(`pegboard.example.invalid`). 실제 도메인과 주소는 저장소에 적지 않고 git이 무시하는 `deploy/.env.local`에만 둔다.

## 1. 필요한 것

- **바깥에서 닿는 주소**: 서버 머신의 443(TCP, 가능하면 UDP도)이 인터넷에서 닿아야 한다. Caddy가 인증서를 받으려면 80도 열어 둔다(HTTP-01). 공유기 뒤의 집 머신이면 포트 포워딩, 그게 안 되면 8절의 터널 서비스.
- **도메인 하나**: 가진 도메인의 하위 이름(예: `pegboard.example.invalid`)의 DNS A/AAAA 레코드가 그 머신을 가리킨다. 도메인이 없으면 사설 CA로 인증서를 만들고 기기마다 `--ca-file`로 넘긴다(9절).
- **컨테이너 도구**: Docker Engine과 compose 플러그인(또는 Podman과 podman-compose). 서버는 `linux/amd64`와 `linux/arm64`에서 빌드된다.
- **이 저장소의 체크아웃** (이미지를 거기서 빌드한다).
- 서버는 리눅스여도 되지만, 클라이언트 기기와 릴레이는 4단계에서 macOS만 된다(키 저장소가 macOS 키체인).

## 2. Caddy와 함께 띄우기 (권장)

Caddy가 인증서를 받고 갱신하며 TLS를 끝내고, `pegboard-server`는 compose 내부망에서 평문 HTTP로만 듣는다. 서버의 8443은 바깥에 열지 않는다.

```sh
git clone <이 저장소> pegboard && cd pegboard
cp deploy/env.example deploy/.env.local
$EDITOR deploy/.env.local          # PEGBOARD_DOMAIN=pegboard.example.invalid 를 실제 이름으로
docker compose --env-file deploy/.env.local -f server/compose.example.yaml up -d --build
docker compose --env-file deploy/.env.local -f server/compose.example.yaml logs -f caddy   # 인증서 발급 확인
curl https://pegboard.example.invalid/v1/health                                             # {"ok":true,...}
```

- 빌드 시간: 개발 기기(Apple Silicon)의 arm64 빌드가 약 5분, amd64 에뮬레이션 빌드는 그보다 몇 배(측정값은 [spike-findings](./spike-findings.md) "4단계 작업 14"). 서버 머신에서 직접 빌드하면 그 아키텍처로 바로 된다.
- `server/Caddyfile.example`은 웹소켓을 그대로 넘기고(터널은 오래 사는 연결이다), 클라이언트 주소를 `X-Forwarded-For`에 붙인다. 서버는 `--trust-proxy`로 그 마지막 값을 쓴다(속도 제한과 감사의 IP).
- 이미 다른 리버스 프록시(nginx 등)가 있으면 Caddy 대신 그것을 쓴다: 웹소켓 업그레이드(`Upgrade`, `Connection` 헤더)를 넘기고, 유휴 끊기를 120초 이상으로, 응답 버퍼링을 끈다. 서버는 `--plain-http --trust-proxy`로 내부 주소에서만 듣게 한다. 프록시는 클라이언트 주소를 `X-Forwarded-For`의 **끝에 덧붙여야** 한다(nginx: `proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;`). 서버는 마지막 값을 믿으므로, 클라이언트가 보낸 값을 그대로 넘기는 설정이면 누구나 주소를 고를 수 있다.
- 이미지의 기본 명령은 `--trust-proxy` 없이 평문 HTTP다. 프록시 뒤에서만 `--trust-proxy`를 붙인다(compose 예시는 붙인다).
- compose 예시의 서버는 읽기 전용 파일 시스템, 모든 권한 뺌(`cap_drop: ALL`), `no-new-privileges`로 돈다. Caddy는 443·80을 열 권한(`NET_BIND_SERVICE`)만 받는다. 기본 이미지는 다이제스트로 고정했다.

## 3. 인증서 파일로 직접 띄우기

프록시 없이 서버가 TLS를 직접 한다. 인증서와 키(PEM)는 서버가 읽을 수 있는 곳에 두고, 갱신한 뒤 `SIGHUP`을 보내면 끊김 없이 다시 읽는다.

```sh
docker build -f server/Dockerfile -t pegboard-server:local .
docker run -d --name pegboard --restart unless-stopped -p 443:8443 \
  -v pegboard-data:/data -v /etc/pegboard/tls:/tls:ro \
  pegboard-server:local serve --listen 0.0.0.0:8443 \
  --public-url https://pegboard.example.invalid --tls-cert /tls/fullchain.pem --tls-key /tls/privkey.pem
docker kill -s HUP pegboard        # 인증서를 바꾼 뒤
```

`--public-url`은 서명과 짝짓기가 묶는 주소다. 기기가 `pegboard login --server`에 쓰는 주소와 글자까지 같아야 한다(뒤의 `/`와 `:443`은 없어도 같다).

## 4. 첫 계정과 첫 기기

신뢰는 서버 셸에서 시작한다(설계 K6). 계정 이름은 서버 안에서만 쓰는 이름이다.

```sh
docker compose --env-file deploy/.env.local -f server/compose.example.yaml exec server pegboard-server account add me
# → 부트스트랩 코드 한 줄 (24시간, 한 번. 서버에는 해시만 남는다)
```

첫 기기(노트북)에서:

```sh
pegboard login --server https://pegboard.example.invalid --bootstrap <코드> --name laptop
pegboard whoami
```

그 뒤의 기기와 원격 머신은 짝짓기로 들어온다. 원격 맥에서 `pegboard relay enroll --server https://pegboard.example.invalid`, 화면의 코드를 노트북의 `pegboard approve <코드>`에 넣고 이름·OS·지문이 원격 맥 화면과 같은지 본 뒤 y. 원격 맥에서 Pegboard를 한 번 켜 키체인 질문에 답하고 `pegboard relay install`. 노트북에서 `pegboard browser list`.

## 5. 백업과 되살리기

```sh
C="docker compose --env-file deploy/.env.local -f server/compose.example.yaml"
$C exec server pegboard-server backup /data/backup.sqlite3      # SQLite 온라인 백업, 서버를 멈추지 않는다
docker cp "$($C ps -q server)":/data/backup.sqlite3 ./pegboard-backup-$(date +%F).sqlite3
```

되살리기: 서버를 멈추고(`$C stop server`), 볼륨의 `pegboard.sqlite3`를 백업 파일로 바꾸고(`-wal`, `-shm` 파일은 지운다), 시작한 뒤 `$C exec server pegboard-server check`로 모든 계정 기록이 검증되는지 본다. 백업에는 비밀이 없다(키는 기기에, 토큰과 코드는 해시만). 그래도 구성원 이름과 IP 같은 메타데이터가 있으니 남이 볼 수 있는 곳에 두지 않는다.

## 6. 판 올리기

```sh
git pull && $C up -d --build
```

저장소의 판(`user_version`)이 이미지보다 새것이면 서버는 시작하지 않는다(되돌린 이미지가 새 저장소를 망치지 않게). 클라이언트와 릴레이는 주·부 판이 같아야 서로 말한다(`relay_version` 오류). 서버는 기록과 터널을 해석하지 않으므로 판이 조금 달라도 된다.

## 7. 방화벽

- 바깥으로 여는 것: 443(TCP, UDP), Caddy의 인증서 발급에 80.
- 열지 않는 것: 8443(서버의 내부 포트). compose 예시는 Caddy만 포트를 낸다.
- 주의: Docker가 낸 포트(`-p`, compose의 `ports`)는 Docker가 iptables에 직접 넣어 **ufw 규칙을 지나친다**. ufw로 막았다고 믿지 말고 내지 않을 포트는 아예 내지 않는다(3절처럼 직접 띄울 때 `-p 127.0.0.1:…`로 루프백에만 묶는 방법도 있다).
- 원격 맥(릴레이)은 어떤 포트도 열지 않는다. 바깥 방향 연결 하나뿐이다.

## 8. 집 머신과 터널 서비스

공유기의 포트 포워딩을 쓸 수 없으면 터널 서비스(예: Cloudflare Tunnel)를 앞단으로 둘 수 있다. 그때는 Caddy 없이 터널이 TLS를 끝내고 서버는 `--plain-http --trust-proxy`로 듣는다. 웹소켓의 유휴 한도(흔히 100초 안팎 [미확인])보다 서버의 핑(20초)이 짧아 연결은 유지될 것으로 본다. 터널 서비스는 TLS를 끝내므로 토큰과 메타데이터를 본다. 명령과 결과는 종단 간 채널 안이라 보지 못한다.

## 9. 사설 CA

도메인 없이 IP나 내부 이름으로 띄우면 공인 인증서를 받을 수 없다. 사설 CA로 서버 인증서를 만들고(3절처럼 파일로 띄운다), 기기와 릴레이는 그 CA를 넘긴다: `pegboard login --server … --ca-file ca.pem`, `pegboard relay enroll --server … --ca-file ca.pem`. CA 파일은 pegboard 홈에 복사돼 계속 쓰인다.

## 10. 서버가 볼 수 있는 것과 없는 것

| 본다 | 보지 못한다 |
|---|---|
| 계정 이름, 구성원의 ID·이름·종류·OS·판, 공개 키 | 개인 키(기기와 릴레이의 키체인에만) |
| 계정 기록(누가 누구를 더하고 뺐나, 권한) | 기록을 지어내거나 바꾸는 법(모든 항목이 기기 서명이고 모든 구성원이 뿌리부터 검증한다) |
| 접속 IP, 언제 어느 기기가 어느 릴레이에 스트림을 열었나, 바이트 수와 시간 | 스트림 안의 명령과 결과(Noise IK 종단 간 암호화), 스크린샷, 입력값 |
| 짝짓기 채널 번호 | 짝짓기 코드의 비밀(SPAKE2: 서버는 한 번 맞혀 볼 수만 있고, 틀리면 짝짓기가 깨진다) |
| 토큰과 부트스트랩 코드의 해시 | 토큰과 코드 자체(TLS 앞단이 있다면 그쪽은 본다) |

서버가 통째로 뚫려도 공격자가 얻는 것은 서비스 거부와 위의 메타데이터다. 남는 위험(첫 기기를 만드는 순간의 서버, 새 기록 항목을 일부 구성원에게 숨기기)은 설계 11절.

## 11. 로그와 감사

- 서버 로그는 표준 출력(`docker logs`). 비밀은 없다. Docker의 로그 회전(`json-file`의 `max-size`)을 켜 둔다.
- 감사 기록은 저장소의 표(90일 보존): `$C exec server pegboard-server audit [--account me] [--since 2026-12-01T00:00:00Z]`. 인증 성공·실패, 부트스트랩, 기록 더하기·거절, 짝짓기, 릴레이 접속, 스트림 열기·거절·닫기(바이트와 시간), 폐기에 따른 끊기.
- 같은 릴레이 키로 두 번째 연결이 오면 `relay.duplicate`가 남는다. 키가 두 곳에 있다는 신호다.

## 12. 서버가 장악됐다고 의심될 때

1. 서버를 멈추고 감사와 로그를 보관한다.
2. 새 머신(또는 깨끗하게 다시 설치한 머신)에 서버를 띄운다.
3. `pegboard-server account add`로 새 부트스트랩 코드를 받아 믿을 수 있는 기기에서 `pegboard login --bootstrap`으로 새 계정의 뿌리를 만든다(기존 기기는 `pegboard logout`, 연결이 안 되면 홈의 `remote.json`과 키체인의 "Pegboard Device Key" 항목을 지운다).
4. 원격 맥마다 `pegboard relay forget` 뒤 `relay enroll`, `relay install`로 다시 들인다.

같은 서버를 계속 쓰며 계정만 다시 시작하려면 `pegboard-server account reset <이름>`(이름을 다시 쳐서 확인) 뒤 서버를 다시 시작하고 `account bootstrap <이름>`으로 새 코드를 받는다.
