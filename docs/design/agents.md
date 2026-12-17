# 에이전트

[← 설계](../design.md)

AI 에이전트가 subline을 다루는 방법이다. 에이전트는 사용자가 쓰는 CLI(`subline msg`)로 상태를 읽고 셸을 움직인다. 명령의 형식은 [IPC](ipc.md)에, 창을 격자와 칸에 놓는 문서와 자리는 [배치 문서](arrangement.md)에 있다.

## 원칙

- **에이전트는 사용자의 손이다.** 에이전트가 부르는 것은 사용자도 터미널에서 부를 수 있는 `subline msg` 명령이고, 에이전트가 한 일은 사용자가 한 일로 본다. [공간 안정성](../design.md#원칙)에서 "사용자가 건드린 것"에는 사용자가 시킨 에이전트가 건드린 것도 든다.
- **에이전트만의 길은 두지 않는다.** 에이전트에게 필요한 요청은 사용자에게도 같은 CLI로 열린다. 에이전트만 받는 요청이나 에이전트를 알아보는 표시는 없다.
- **권한을 나누지 않는다.** IPC는 같은 사용자 세션의 소켓으로만 붙고, 그 사용자의 프로그램은 이미 그 사용자의 것이다([IPC](ipc.md#원칙)). 클라이언트마다 쓰기, 구독, 읽기 권한을 나누지 않는다.
- **안내는 코드에서 나온다.** 에이전트가 읽는 사용법은 `subline msg help --json`이다. 동작 표에서 만들므로 코드와 어긋나지 않는다([프로그램이 읽는 도움말](ipc.md#프로그램이-읽는-도움말)).
- **MCP는 CLI를 감싸기만 한다.** MCP 서버를 두더라도 CLI에 없는 일을 하지 않는다.

## 에이전트가 읽는 것

| 알고 싶은 것 | 명령 |
| --- | --- |
| 쓸 수 있는 요청과 동작 | `subline msg help --json` |
| 배치 문서의 항목 | `subline msg schema` |
| 셸과 창의 상태 | `subline msg state` |
| 격자와 칸의 창, 나눔 | `subline msg layout [--grid N]` |
| 화면에 보이는 것 | `subline msg shot display [이름] <파일>`, `shot window [id] <파일>` |
| 창이 열리고, 옮겨지고, 닫히는 것, 연 앱이 오지 않은 것 | `subline msg events` ([이벤트](ipc.md#이벤트)) |

- `shot`에는 파일을 준다. 주지 않으면 사용자의 사진 폴더에 남는다.
- `shot window`는 창이 마지막으로 그린 모습을 찍는다. 보이지 않는 창(보이지 않는 격자, 닫힌 서랍)은 그 뒤로 그리지 않았을 수 있다.

## 에이전트가 바꾸는 것

| 하고 싶은 것 | 명령 |
| --- | --- |
| 창을 격자와 칸에 놓기, 앱을 열어 놓기 | `subline msg arrange <파일 또는 ->` |
| 앱 하나를 정한 자리에 열기, 창 하나를 옮기기 | `subline msg open <여는 것> [자리]`, `move-window <id> <자리>` ([자리](arrangement.md#자리)) |
| 사용자에게 창을 봐 달라고 하기 | `subline msg attention <id>` |
| 창 하나로 가기, 닫기 | `subline msg focus-window <id>`, `close-window <id>` |
| 키로 하는 일 | `subline msg perform <바인딩>` |

`arrange`에는 `layout`이 낸 판을 함께 보낸다. 그 사이에 사용자가 배치를 바꿨으면 거절되므로, 사용자가 손댄 것을 덮어쓰지 않는다.

## 스킬

[`tools/agent/subline/SKILL.md`](../../tools/agent/subline/SKILL.md)는 에이전트(Claude Code 같은)가 읽는 스킬이다. 위의 원칙을 일하는 순서로 옮긴 것이다: 창을 업무별로 정리하기, 한 일을 창으로 보여 주기, 보이는 것 확인하기.

- 명령의 형식은 적지 않고 `help --json`과 `schema`를 읽게 한다. 스킬의 파일들이 부르는 명령은 시험이 사용법 표와 맞춰 본다.
- 늘 읽는 `SKILL.md`에는 자주 하는 일만 두고, 배치 문서를 고치는 규칙과 거절된 까닭, 프리셋은 필요할 때 읽는 [`arrange.md`](../../tools/agent/subline/arrange.md)에 둔다.
- Claude Code에는 `ln -s "$PWD/tools/agent/subline" ~/.claude/skills/subline`으로 넣는다. 어느 디렉터리에서 일하든 쓰인다.

