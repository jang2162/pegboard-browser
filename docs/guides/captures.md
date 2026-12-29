# 화면을 찍어 올리기

`chrome://pegboard` 와 재생 화면은 Capturebound(`.capturebound.json`)에 올려 피드백을 받는다. 로그인은 컴퓨터마다 한 번 사람이 터미널에서 `pnpm -C browser/webui exec capturebound login` 으로 한다. 받은 피드백은 `capturebound` 스킬의 순서로 처리한다.

```bash
cd browser/webui                                      # capturebound 의 경로 인자는 이 폴더가 기준이다
pnpm install && pnpm exec playwright install chromium # 처음 한 번
pnpm captures                                         # temp/captures/ 에 그림과 웹 캡처(.html)를 만든다
pnpm exec capturebound push temp/captures --dry-run   # 화면 키를 확인한다
pnpm exec capturebound push temp/captures
```

- Pegboard 도 데몬도 띄우지 않는다. 시험용 서버(`test/server.mjs`)와 지어낸 자료(`test/fixtures.js`, `test/model.js`)로 화면 없는 Chromium 이 커밋된 React 화면을 찍는다. `src/` 를 고쳤으면 `pnpm build` 부터 한다. C++ 로 그리는 확인 창, 북마크 세트의 창, 메뉴는 나오지 않는다.
- 찍는 화면은 `test/captures.mjs` 의 `SHOTS` 에 더하고, 보이는 이름은 `capturebound.yaml` 에 적는다. 화면을 여는 법은 `test/scenes.mjs` 의 것을 쓴다. **키는 한 번 올리면 바꾸지 않는다.** 바꾸면 새 화면이 되고 지난 버전과 피드백은 옛 키에 남는다.
- **올린 캡처는 지울 수 없다.** 지어낸 자료로만 찍는다. 설치된 Pegboard 나 사람의 프로필을 찍은 그림을 올리지 않는다.
- 그림마다 같은 이름의 웹 캡처(`.html`)가 함께 생긴다. 같은 화면을 스크립트 없는 HTML 한 장으로 담은 것이라 그림에 보이지 않는 글(낭독기 이름, 가려진 글)도 들어 있다. **`--dry-run` 이 내는 그 글의 목록을 사람에게 보이고, 괜찮다는 답을 받은 뒤에 올린다.**
- 웹 캡처의 너비를 800px 을 넘나들게 바꾸면 앱과 다르다. 앱은 메뉴의 자리를 스크립트로 바꾼다(`src/shell.tsx` 의 `matchMedia`). 좁은 화면의 피드백은 `narrow-390` 의 것에 받는다.
- **해시만 보지 말고 그림을 열어 본다.** 투명한 채 찍힌 창도, 5초 뒤 풀린 「한 번 더 눌러 폐기」 도 두 번 찍으면 같았다. 창을 여는 화면에는 `dialog`, 잠깐만 있는 상태에는 `shows` 를 준다. 시계는 `page.clock` 대신 `scenes.mjs` 처럼 `Date` 만 세운다.
- **코드가 같으면 그림도 같아야 한다.** 화면이나 자료를 더했으면 두 번 찍어 `.png` 가 같은지 본다(`.html` 은 난수가 든 id 때문에 찍을 때마다 다르다). 자리가 바뀐 버튼은 1초 동안 잠기므로 그 뒤에 찍는다. 글꼴이 운영체제마다 달라 macOS 에서만 찍는다.
- 몇 장만 다시 찍으려면 `pnpm captures '^sessions'` 처럼 부른다. 앞에 찍은 그림은 남아 있으므로, 전체를 올리기 전에는 `temp/captures/` 를 비우고 모두 다시 찍는다.
- 빌드, 시험, 릴리스는 이 서버를 부르지 않는다. `capturebound` 와 `capturebound-mcp` 는 개발 의존성이고 앱에 들어가지 않는다.
- `capturebound-mcp` 의 버전을 올리면 `pnpm build` 로 `SOURCES` 를 다시 쓰고(잠금 파일의 해시가 들어 있다) 스킬을 다시 복사한다: `cp browser/webui/node_modules/capturebound-mcp/skill/SKILL.md .ruler/skills/capturebound/`
