<!-- source: docs/manual/en/how-to/review-recordings.md @ v156.0.8078.159-pb.9 -->
# 녹화 살펴보기

에이전트가 세션에서 무엇을 했는지 알아봅니다. 에이전트 세션을 쓰는 모든 사람을 위한 문서입니다.

Pegboard는 모든 세션을 기록합니다. 따로 켤 필요가 없습니다. 녹화는 이 맥에만 남습니다.

## 녹화에 남는 것

| 부분 | 기본 | 내용 |
| --- | --- | --- |
| 동작 기록 | 켜짐 | 명령, 가린 인자, 결과, 시각, 페이지 주소 |
| 화면 | 켜짐 | 세션 탭의 그림. 초당 최대 두 장, 명령이 끝날 때마다 한 장 |
| 방문한 페이지 | 켜짐 | 탭이 열리고 닫힌 것, 주소가 바뀐 것 |
| 네트워크 | 꺼짐 | 요청의 방법, 주소, 상태, 크기, 시간. 헤더와 본문은 남기지 않습니다 |
| 콘솔 | 꺼짐 | 콘솔 메시지와 페이지 오류 |

마지막 둘은 세션에 `--record network,console`을 줘서 켭니다.

> [!WARNING]
> 그림은 가리지 않습니다. 카드 번호, 일회용 코드, 글자로 보이는 비밀번호가 화면에 있던 그대로 남습니다. 콘솔 메시지에도 비밀이 들어갈 수 있습니다.

그림을 남기고 싶지 않은 사이트는 [`screen_off_domains`](../configuration.md#recording)에 넣으세요.

## 녹화를 찾아 열기

```bash
pegboard recording list
pegboard recording list --failed
pegboard recording show <recording-id>
pegboard recording open <recording-id>
```

`show`는 동작 기록을 출력합니다. `open`은 `chrome://pegboard`에서 재생 화면을 엽니다.

재생은 첫 실패나 거부, 사람이 개입했을 수 있는 동작의 직전에서 시작합니다. 타임라인의 표시나 좌우 화살표 키로 동작 사이를 옮기세요.

시험 채널의 `156.0.8078.159-pb.9`부터는 `chrome://pegboard`의 열린 세션에서 **녹화 보기**를 누르면 녹화가 마지막 동작에서 열립니다. 다른 동작을 고르거나 「마지막 동작 따라가기」를 끌 때까지 새 동작이 오는 대로 보입니다.

## 남기고, 지우고, 정리하기

Pegboard는 녹화가 끝난 지 14일이 지나면 지웁니다. 전체 녹화가 5 GB를 넘으면 오래된 그림부터 지웁니다. 한도는 [설정](../configuration.md#recording)에서 바꾸세요.

```bash
pegboard recording keep <recording-id>
pegboard recording unkeep <recording-id>
pegboard recording delete <recording-id>
pegboard recording prune --dry-run
```

보관한 녹화는 이 규칙으로 지워지지 않고, 크기도 세지 않습니다. `chrome://pegboard`에서는 녹화의 **보관**과 **보관 해제**가 `keep`과 `unkeep`입니다.

## 세션이 만든 파일 저장하기

받은 파일, 스크린샷, PDF는 녹화가 아니라 세션의 것입니다. 세션을 닫으면 지워집니다. 먼저 목록을 보고 필요한 것을 복사하세요.

```bash
pegboard files list
```

파일은 `~/Library/Application Support/Pegboard Agent/sessions/<session-id>/files`에 있습니다.

시험 채널의 `156.0.8078.159-pb.9`부터는 `chrome://pegboard`의 **세션 닫기**가 파일이 삭제된다고 알리고, 한 번 더 눌러야 세션을 닫습니다.

다음: [프로필로 로그인 나누기](separate-logins.md)
