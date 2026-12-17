---
name: subline
description: subline 컴포지터의 창을 `subline msg` CLI로 다룬다. 앱이나 명령을 정한 격자·칸·서랍에 열고, 열린 창을 업무별로 격자와 칸에 정리하고, 한 일을 창으로 띄워 사용자에게 보여 주고, 화면을 찍어 확인한다. subline 세션 안(`SUBLINE_SOCKET`이 있거나 `subline msg version`이 답할 때)에서 창, 격자, 칸, 서랍, 레이아웃, 프리셋, 스크린샷을 말하면 이 스킬이다.
---

# subline 다루기

subline은 창을 격자의 칸에 타일로 놓는 Wayland 컴포지터다. 너는 사용자의 손으로 일한다. 네가 부르는 `subline msg` 명령은 사용자가 터미널에서 부르는 것과 같고, 네가 한 일은 사용자가 한 일로 본다.

## 먼저 알아볼 것

- `subline msg version`: 세션에 붙는지 본다. 답이 없으면 subline 세션 밖이다.
- `subline msg help --json`: 요청마다 명령과 설명(`.requests`), `perform`이 받는 동작(`.actions`). 명령의 형식은 여기서 읽고 외워 쓰지 않는다.
- `subline msg layout [--grid N]`: 격자와 칸의 창, 나눔, 판(`revision`). 창마다 `id`, `app_id`, `title`, `cwd`, `command`, `pid`가 있다.
- 창을 자리와 함께 한 줄씩 본다:

  ```sh
  subline msg layout | jq -c '.grids[] | .number as $g | .cells[] | .at as $at | .windows[] | {grid: $g, at: $at, id, app_id, title}'
  ```

- 사용자가 지금 보는 격자와 칸, 키보드를 가진 창, 서랍에 든 창을 본다. `state`는 크니 이것만 뽑는다:

  ```sh
  subline msg state | jq -c '{focused_window, displays: [.displays[] | {output, grid, cell, view}], drawers: [.drawers[] | {edge, window: .window.id}]}'
  ```

## 셈

- 격자의 번호와 칸 안의 창의 차례는 1부터 센다.
- 칸은 자리로 부른다. 가운데 칸이 `0,0`이고 x는 오른쪽, y는 위로 커진다. 3x3의 왼쪽 위는 `-1,1`, 오른쪽 아래는 `1,-1`이다. 격자의 행과 열은 1부터 9까지의 홀수라 가운데가 늘 있다.
- CLI와 바인딩에서는 `x,y`, 배치 문서(JSON, TOML)에서는 `[x, y]`로 쓴다.
- 자리는 `--grid N [--cell x,y]` 또는 `--drawer <구역>`이다. 칸을 빼면 그 격자가 있는 칸이고, 없는 격자는 만들어지되 보이지 않는다.

## 지켜야 할 것

- **사용자의 보기와 키보드를 뺏지 않는다.** `open`, `move-window`, `arrange`는 보기를 옮기지 않는다. 사용자가 그렇게 하라고 했을 때만 `focus-window`나 `perform grid:N`으로 보기를 옮긴다. 보여 줄 것이 있으면 `attention <id>`로 알린다.
- **사용자가 보고 있는 칸에 창을 넣지 않는다.** 그 칸이 나뉘어 화면이 바뀐다. 시키지 않았으면 빈 칸이나 보이지 않는 격자에 둔다(`displays[].grid`와 `cell`이 지금 보이는 칸이다).
- **사용자가 손댄 것을 덮어쓰지 않는다.** `arrange`에는 `layout`이 준 `revision`을 그대로 보낸다. 거절되면 다시 읽어서 사용자의 변경을 살려 다시 짠다. `revision`을 지워 억지로 넣지 않는다.
- **창을 닫는 것은 사용자에게 묻고 한다.** `close-window`는 앱이 저장을 묻지 않으면 바로 닫는다.
- **서랍은 사용자가 말한 구역에만 쓴다.** 서랍은 사용자가 그 구역의 엣지나 키(`drawer:<구역>`)에 묶어 두었을 때만 꺼낼 수 있고, 묶음은 CLI로 알 수 없다. 구역 이름은 엣지 다음에 자리다(`left.bottom`, `top.right`). 서랍에는 창이 하나만 들고, 닫힌 채로 들어간다.

## 업무별로 창 정리하기

1. `subline msg layout > /tmp/before.json`으로 지금 배치와 판을 받는다.
2. 창을 업무별로 나눌 계획을 사용자에게 한두 줄로 말한다. 창이 많거나 무엇을 어디 둘지 애매하면 먼저 묻는다.
3. 문서를 고쳐 `subline msg arrange /tmp/after.json`(또는 `-`로 표준 입력)으로 보낸다. 한 번에 다 되거나 아무것도 바뀌지 않는다.
4. 답으로 온 새 배치를 사용자에게 짧게 알린다. 다시 쓸 배치면 `preset save <이름>`을 권한다.

문서를 고치는 규칙, 거절된 까닭과 할 일, 새 창과 새 격자, 타일 모양, 프리셋은 [arrange.md](arrange.md)에 있다. 문서를 고치기 전에 읽는다.

## 한 일을 창으로 보여 주기

이벤트는 일이 일어나기 전에 구독한다. 늦게 붙으면 `window-opened`를 놓친다.

```sh
subline msg events > /tmp/subline-events.jsonl & events=$!
id=$(subline msg open "terminal:less /tmp/report.md" --grid 2 --cell 0,0)
for _ in $(seq 30); do
  jq -ce --argjson id "$id" 'select(.["window-opened"].window.id == $id or .["launch-ended"].id == $id)' /tmp/subline-events.jsonl && break
  sleep 0.5
done
kill $events
```

- `open`은 창이 받을 id를 바로 낸다. 칸에는 기다리는 타일이 먼저 깔리고 10초 동안 창을 기다린다. 여는 것은 `terminal[:명령]`, `files`, `browser`, `spawn:<명령>`이다.
- 창이 오면 `{"window-opened":{"window":{"id":<id>,"app_id":...},"place":{"cell":{"grid":2,"cell":[0,0]}}}}`가 온다. 기다리는 동안 다른 앱의 창이 먼저 오면 그 창이 자리를 차지할 수 있으니 `app_id`를 본다.
- 오지 않으면 `{"launch-ended":{"id":<id>,"outcome":...}}`가 온다. `failed`는 명령이 실패한 것, `timed-out`은 시간이 지난 것, `closed`는 사용자가 기다리는 타일을 닫은 것, `raised`는 앱이 새 창 대신 이미 있던 창을 앞으로 불러온 것이다.
- 창이 옮겨지거나 제목이 바뀌면 `window-changed`, 닫히면 `window-closed`가 온다.
- 다 띄웠으면 `subline msg attention <id>`로 사용자에게 알린다.
- 이미 있는 창은 `subline msg move-window <id> --grid N --cell x,y`로 옮긴다.

## 보이는 것 확인하기

찍은 그림은 읽어서 본다. 확인용이면 늘 파일을 준다. 주지 않으면 사용자의 사진 폴더에 남는다.

- `subline msg shot window <id> /tmp/w.png`: 창이 마지막으로 그린 모습. 보이지 않는 격자나 닫힌 서랍의 창은 오래된 모습일 수 있다.
- `subline msg shot display /tmp/d.png`: 손에 든 디스플레이. 다른 디스플레이는 이름(`subline msg outputs`의 첫 낱말)을 준다.
- `subline msg shot region <디스플레이> X,Y,W,H /tmp/r.png`: 디스플레이의 한 부분.
- `subline msg shot all /tmp/a.png`: 모든 디스플레이를 한 장에.

## 하지 말 것

- `state`의 큰 JSON을 통째로 읽지 않는다. 위의 jq처럼 필요한 것만 뽑는다.
- `key`, `pen`, `switch`, `screen`, `restart`, `output-set`처럼 기기나 입력을 흉내 내는 명령은 사용자가 시킬 때만 쓴다.
- `subline msg bindings`처럼 줄을 많이 내는 명령은 파일로 받아서 읽는다. `| head`로 자르면 broken pipe로 끝난다.
