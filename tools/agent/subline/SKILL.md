---
name: subline
description: Subline 데스크톱에서 앱 창을 격자·칸·서랍에 배치하거나 작업 결과를 사용자에게 보여 줄 때 쓴다. `subline msg`로 창 배치와 프리셋을 관리하고 화면을 찍어 확인한다. 터미널 안의 pane이나 워크벤치 탭은 각 앱에서 다룬다.
---

# subline 다루기

작업을 나눠 맡겼다면 리드가 사용자에게 보여 줄 창을 정리한다. 기존 위임 방식은 유지한다.
터미널 세션·pane·워크벤치 탭 여러 개가 같은 창을 쓸 수 있다. 창 ID는 반드시 `layout`에서 확인한다.

| 할 일 | 읽을 곳 |
|---|---|
| 현재 화면과 창 확인, 전용 창 이동, 스크린샷 | 이 문서 |
| 결과를 새 창으로 보여 주기 | [창 열기와 실행 결과 확인](arrange.md#새-창-열기) |
| 여러 창을 한 번에 정리하거나 배치를 저장·복원하기 | [배치 문서](arrange.md#배치-문서-적용) · [프리셋](arrange.md#프리셋) |

## 먼저 알아볼 것

- `subline msg version`: 세션에 붙는지 본다. 답이 없으면 subline 세션 밖이다.
- `subline msg help --json`: 요청마다 명령과 설명(`.requests`), `perform`이 받는 동작(`.actions`). 명령의 형식은 여기서 읽고 외워 쓰지 않는다.
- `subline msg layout [--grid N]`: 격자와 칸의 창, 나눔, 판(`revision`). 창은 `id`로 구분한다. `app_id`, `title`, `pid` 등은 없을 수 있다.
- 창을 자리와 함께 한 줄씩 본다:

  ```sh
  subline msg layout | jq -c '.grids[] | .number as $g | .cells[]? | .at as $at | .windows[]? | {grid: $g, at: $at, id, app_id, title}'
  ```

- 사용자가 지금 보는 격자와 칸, 키보드를 가진 창, 서랍에 든 창을 본다. `state`는 크니 이것만 뽑는다:

  ```sh
  subline msg state | jq -c '{locked, focused_window, displays: [.displays[] | {output, grid, cell, view}], drawers: [.drawers[]? | {edge, window: .window.id}]}'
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

## 기존 창으로 결과 보여 주기

- 작업 전용 창을 확인했을 때만 `subline msg move-window <id> --grid N --cell x,y`로 요청한 칸에 옮긴다.
- 공유 창을 옮기거나 탭을 바꾸면 다른 작업까지 보일 수 있다. 이때는 보여 줄 결과만 별도 파일로 준비해 [새 창으로 연다](arrange.md#새-창-열기).
- 작업한 창과 자리를 확인한 뒤 `subline msg attention <id>`로 알리고 격자와 칸을 알려 준다. 사용자가 전환을 요청했을 때만 `subline msg focus-window <id>`를 쓴다.
- 잠금 때문에 요청이 거절되면 잠금을 그대로 두고 남은 일을 대화에 알린다.

## 보이는 것 확인하기

요청에 필요한 범위만 찍고 그림을 열어 확인한다. 확인용 파일은 `dir=$(mktemp -d)`로 만든 폴더에 둔다. 경로를 생략하면 사용자의 사진 폴더에 남는다.

- `subline msg shot window <id> "$dir/w.png"`: 창이 마지막으로 그린 모습. 보이지 않는 격자나 닫힌 서랍의 창은 오래된 모습일 수 있다.
- `subline msg shot display "$dir/d.png"`: 손에 든 디스플레이. 다른 디스플레이는 이름(`subline msg outputs`의 첫 낱말)을 준다.
- `subline msg shot region <디스플레이> X,Y,W,H "$dir/r.png"`: 디스플레이의 한 부분.
- `subline msg shot all "$dir/a.png"`: 모든 디스플레이를 한 장에.

## 하지 말 것

- `state`의 큰 JSON을 통째로 읽지 않는다. 위의 jq처럼 필요한 것만 뽑는다.
- `key`, `pen`, `switch`, `screen`, `restart`, `output-set`처럼 기기나 입력을 흉내 내는 명령은 사용자가 시킬 때만 쓴다.
- `subline msg bindings`처럼 줄을 많이 내는 명령은 파일로 받아서 읽는다. `| head`로 자르면 broken pipe로 끝난다.
