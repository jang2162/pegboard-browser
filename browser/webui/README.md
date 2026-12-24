# `chrome://pegboard` 와 재생 화면의 React (기본 꺼짐)

설계는 `docs/plans/2026-12-24-react-ui-design.md` 다. 내장 화면은 GN 인자 `pegboard_react_ui`, 루프백 재생 화면은 cargo feature `react-replay` 가 켠다. 둘 다 기본은 꺼짐이다.

```bash
pnpm install                                  # Node 24, pnpm 10
pnpm build                                    # src/ → ../pegboard/webui/resources/react/ (결과도 커밋한다)
pnpm check                                    # 타입, 그리고 커밋된 결과가 지금 소스의 것인지
pnpm exec playwright install chromium webkit firefox   # 처음 한 번
pnpm test                                     # 지금 화면(off)과 React 화면(on)에 같은 시험. 화면 없는 브라우저
node test/server.mjs on 4172                  # 가짜 데이터로 http://127.0.0.1:4172 에 띄운다. 재생 화면은 /replay/ok/
node test/scenes.mjs shoot on <폴더>          # 상태마다 그림
python3 ../scripts/test_webui_react.py        # 빌드에 들어가는 것(Node 없이)
```

- `test/` 는 데몬과 C++ 을 흉내 낸다. 사람의 입력과 캡처를 보는 C++ 검사는 `e2e_webui`, `e2e_remote_ui` 가 시험한다.
- `src/vendor.ts` 에 적은 이름만 `ui_vendor.js` 에 실린다. 부품을 새로 쓰면 거기 더한다.
- `react-dom` 을 올리면 `build.mjs` 의 `HTML_SINKS` 가 맞지 않아 멈출 수 있다. 새 소스를 읽고 고친다. 수만 맞추지 않는다.
- 색은 손으로 고치지 않는다: `pnpm exec develma-ui theme --accent '#3e63dd' --accent-dark '#6b8bff' > src/brand.css`
