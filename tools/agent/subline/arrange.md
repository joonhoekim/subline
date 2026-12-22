# 창 열기와 배치

## 새 창 열기

`state`와 `layout`에서 사용자가 보고 있지 않은 빈 칸을 찾는다. 아래는 2번 격자 가운데 칸을 확인한 뒤 결과 파일을 여는 예다.
파일 경로는 실제 경로로 바꾼다. 창이 파일을 읽기 전에 파일을 지우지 않는다.

열기 전에 `subline msg events`를 구독하고 확인이 끝나면 구독을 종료한다. 이벤트를 놓쳤으면 `open`이 준 ID로 배치를 다시 본다. `coming: true`면 아직 창이 오지 않았다.

```sh
id=$(subline msg open "terminal:less /path/to/report.md" --grid 2 --cell 0,0)
subline msg layout --grid 2 | jq -c --argjson id "$id" '
  .grids[].cells[]? | .at as $at | .windows[]? | select(.id == $id) |
  {at: $at, id, app_id, title, coming}'
```

- `open`은 창이 받을 id를 바로 낸다. 칸에는 기다리는 타일이 먼저 깔리고 10초 동안 창을 기다린다. 여는 것은 `terminal[:명령]`, `files`, `browser`, `spawn:<명령>`이다.
- 창이 오면 `{"window-opened":{"window":{"id":<id>,"app_id":...},"place":{"cell":{"grid":2,"cell":[0,0]}}}}`가 온다. 기다리는 동안 다른 앱의 창이 먼저 오면 그 창이 자리를 차지할 수 있으니 `app_id`를 본다.
- 오지 않으면 `{"launch-ended":{"id":<id>,"outcome":...}}`가 온다. `failed`는 명령이 실패한 것, `timed-out`은 시간이 지난 것, `closed`는 사용자가 기다리는 타일을 닫은 것, `raised`는 앱이 새 창 대신 이미 있던 창을 앞으로 불러온 것이다.
- 창이 옮겨지거나 제목이 바뀌면 `window-changed`, 닫히면 `window-closed`가 온다.

원하는 창이 맞는지 확인한 다음에만 `subline msg attention <id>`로 알린다. `raised`이거나 이벤트가 불분명하면 현재 창과 위치를 다시 확인한다. 확인 없이 같은 명령을 재실행하면 창이 중복될 수 있다.

## 배치 문서 적용

배치 계획을 짧게 설명한다. 대상이나 위치가 모호하면 먼저 묻는다.
`layout`이 내는 JSON이 배치 문서이고, `arrange`가 그것을 받는다(JSON이나 TOML, `-`는 표준 입력). 항목마다의 뜻과 예는 `subline msg schema`가 출처다.

아래에서 `<고칠 것>`을 필요한 jq 식으로 바꾼다. `revision`은 유지한다. 임시 폴더나 파일을 만들지 못하면 중단한다.

```sh
dir=$(mktemp -d) &&
  subline msg layout > "$dir/before.json" &&
  jq '<고칠 것>' "$dir/before.json" > "$dir/after.json" &&
  subline msg arrange "$dir/after.json"
```

응답으로 온 배치를 확인해 알려 준다. 임시 파일은 확인이 끝난 후 정리한다.

- 성공하면 답은 새 배치 문서다. 새 창의 id도 그 안에 있다.
- 거절되면 종료 코드가 1이고, 까닭이 `subline: ...` 한 줄로 온다. 아무것도 바뀌지 않는다.
- 문서에 없는 격자는 그대로 둔다. 바꿀 격자만 `--grid N`으로 받아 보내도 된다.

## 문서를 고치는 규칙

- **문서에 든 격자의 창은 하나도 빠뜨리지 않는다.** 다른 격자로 옮길 창은 새 격자에 적고 옛 격자에서 지운다. 그러려면 두 격자가 한 문서에 들어 있어야 한다.
- **칸의 창을 더하거나 빼면 그 칸의 `tiles`를 지운다.** `tiles`는 창 수만큼의 잎을 가진다. 지우면 창이 새 창처럼 차례로 들어가 나뉜다. 나눔을 정할 때만 `tiles`를 적고, 그 모양은 `schema`의 예나 사용자가 나눠 둔 칸의 것을 따른다.
- **새 창은 `id` 없이 `app_id`와 `command`로 적는다**(필요하면 `cwd`도). 기다리는 타일이 바로 깔리고, 창이 오기를 30초 기다린다.
- **새 격자는 없는 `number`로 적는다.** `size`는 `[행, 열]`이고 1부터 9까지의 홀수다. 만든 격자는 보이지 않는다.
- `current`와 `pid`는 `layout`만 알리는 것이고 `arrange`는 읽지 않는다. `active`(칸에서 보이는 창, 1부터)는 새 창으로만 이뤄진 칸에서만 읽는다.

## 거절될 때

| 답 | 까닭 | 할 일 |
| --- | --- | --- |
| `the arrangement changed since that revision; ask for it again` | 그 사이에 사용자(또는 다른 무엇)가 배치를 바꿨다 | `layout`을 다시 읽고, 사용자가 바꾼 것을 살려 고친 것을 다시 얹는다. `revision`을 지우지 않는다 |
| `window <id> is in grid <N> and not in the document` | 그 격자의 창을 빠뜨렸다 | 그 창을 어느 칸이든 적거나, 옮길 격자에 적는다 |
| `grid <N> cell <x,y>: its tiles hold <a> windows, and it has <b>` | `tiles`의 잎 수와 창 수가 다르다 | 그 칸의 `tiles`를 지우거나 창 수에 맞춘다 |

그 밖의 까닭도 그 한 줄에 있다. 읽고 고친 뒤 다시 보낸다.

## 프리셋

프리셋은 이름 붙인 배치 문서다(`$XDG_CONFIG_HOME/subline/presets/<이름>.toml`).

- `subline msg preset list`: 이름들.
- `preset save [이름] [--grid N]`: 그 격자(빼면 지금 격자)의 배치를 남긴다. 다시 열 수 있는 창(`command`나 데스크톱 항목이 있는 창)만 남고, 남길 창이 없으면 저장하지 않는다.
- `preset load <이름> [--grid N]`: `arrange`처럼 펼친다. 격자 하나인 프리셋은 정한 격자에, 빼면 지금 격자가 비었으면 거기에, 아니면 새 격자에 펼치고 **디스플레이를 그 격자로 옮긴다.** 그래서 사용자가 시킬 때만 부른다. 창이 있는 격자에는 펼치지 않는다.
- `preset rm <이름>`, `preset mv <이름> <새 이름>`.
