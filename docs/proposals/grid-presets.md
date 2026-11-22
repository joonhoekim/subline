# 제안: 격자 프리셋 저장과 불러오기

[← 뒤로 미룬 일](backlog.md)

오버뷰에서 격자를 길게 누르거나 오른쪽 클릭해 지금 배치를 프리셋으로 남기고, 남긴 프리셋을 다시 펼친다.
앱 id만이 아니라 다시 띄우는 데 필요한 간단한 상태(VS Code가 연 폴더, 터미널의 작업 디렉터리나 세션 이름)도 남기고, 되살리기는 평범한 명령줄 실행으로만 한다.
앱 안의 상태(열린 탭, 스크롤, 문서)는 다루지 않는다. 코드 자리는 `a49b036e`의 것이다.

## 지금 있는 것 (읽음)

- **배치 복원**(`crates/compositor/src/session.rs`, 모델 `crates/layout/src/session.rs`)이 거의 모든 부품을 갖고 있다.
  - `session.json`(`$XDG_STATE_HOME/subline/session.json`): 격자마다 워크스페이스(칸)마다 컬럼의 `app_id`·`title`, 칸의 타일 모양 `tiles`(`leaf` / `split {ratio, first, second}`), 격자 크기, 디스플레이 EDID.
    창마다 명령줄·작업 디렉터리·PID는 남기지 않는다.
  - 다시 띄우기: `command_for(app_id)`(`session.rs:39`)가 desktop 항목의 `Exec`을 찾는다. 없으면 그 창은 건너뛴다. 같은 프로그램의 둘째부터는 `session.reopen_wait`(3초)씩 미뤄 띄운다.
  - 맞추기: 새 최상위 창의 첫 커밋에서 같은 `app_id`의 비어 있는 첫 자리(`Slot`, `layout/session.rs:106-118`)를 차지한다(`window_ready`). 제목이 바뀌면 제목이 가까운 쪽으로 자리를 바꾼다(`retitled`).
  - 오지 않는 창: `RESTORE_WAIT`(30초, `layout/session.rs:36`) 뒤 포기하고 빈 격자를 치운다. 알림은 없다.
- 창의 클라이언트 PID는 이미 얻는다(`protocols/xdg_shell.rs:34`, `attention.rs:53`).
- 오버뷰의 길게 누르기는 타일(들어 옮기기)과 칸 닫기 단추에만 있다(`overview.rs:169-174`). 격자 칩(`Target::Grid`, `:277`)과 빈 곳은 탭만 받는다. 오른쪽 클릭은 홈에서만 쓴다(`input/pointer.rs:180`).
- 메뉴 부품은 있다: `draw::Menu`, `menu_place`, `MenuFade`(`draw.rs:97-160`), 홈의 앱 메뉴(`home/mod.rs:1195`).
- 프리셋이라는 개념은 화면 셰이더에만 있다.

## 제안

### 들어가는 길

- 오버뷰에서 **격자 칩을 길게 누르거나(0.5초, `LONG_PRESS`) 칸 사이의 빈 곳을 길게 누르거나, 그 자리를 오른쪽 클릭**하면 격자 메뉴:
  - "이 배치를 프리셋으로 저장"
  - 프리셋 목록(최근 것부터 다섯, 누르면 불러오기)
  - "프리셋 관리…"(설정 앱의 프리셋 페이지)
- 길게 누르는 동안 칩이 차오르고 다 차면 햅틱 틱(control center 타일의 길게 누르기와 같다).
- `subline msg preset save <이름> [--grid N]`, `preset load <이름> [--grid N]`, `preset list`, `preset rm <이름>`. 같은 것을 동작으로도 둔다(`preset-save`는 이름 없이 자동 이름).
- 이름: 저장할 때 자동으로 짓는다(첫 창의 앱 이름 + 창 수, 예: "code 외 3"). 셸에 글 칸을 새로 띄우지 않는다. 고치기는 설정 앱이나 파일에서 한다 \[잠정\].

### 남기는 것

`$XDG_CONFIG_HOME/subline/presets/<이름>.toml`, 파일 하나에 프리셋 하나. 설정 디렉터리인 까닭은 사람이 손으로 고치고 다른 기기로 옮기는 파일이기 때문이다(`session.json`은 상태라 state 디렉터리).

```toml
version = 1
size = [5, 3]            # 저장한 격자의 행·열, 다르면 칸 번호만 쓴다

[[cell]]
at = 7                   # 격자 안의 칸 번호(session.json의 워크스페이스 차례)
tiles = { split = { ratio = 0.5, first = "leaf", second = "leaf" } }   # session.json의 Shape 그대로

[[cell.window]]
app_id = "code"
title = "subline — Visual Studio Code"
command = "code /home/jh/git/subline"    # 없으면 desktop 항목의 Exec
cwd = "/home/jh/git/subline"             # 없으면 홈

[[cell.window]]
app_id = "io.github.joonhoekim.SublineTerminal"
title = "sp9-ir-kernel-build"
command = "subline-terminal attach --create sp9-ir-kernel-build"
cwd = "/home/jh/git/surface-pro-9-lab"
```

창의 차례가 칸 안의 컬럼 차례이고, 타일 모양의 잎 차례와 같다(`session.json`과 같은 규칙).

### 상태를 얻는 법: 앱마다 한 줄

캡처는 앱마다의 규칙 표 하나로 한다. 표는 데이터(TOML, 기본은 바이너리에 넣고 `$XDG_CONFIG_HOME/subline/presets/apps.toml`로 더하거나 덮는다)이고 코드에 앱 이름을 흩지 않는다.

| 규칙 | 얻는 것 | 되살리는 명령 |
|---|---|---|
| 기본 | 클라이언트 PID의 `/proc/<pid>/cwd` | desktop `Exec`, 작업 디렉터리 = cwd |
| `code`(VS Code) | 창 제목의 폴더 이름을 `~/.config/Code/User/globalStorage/storage.json`의 열린 창 목록(`windowsState`)의 폴더 URI와 맞춘다 | `code <폴더>` |
| subline-terminal | 창 제목이 세션 이름이다(추정, 확인할 것). 셸의 cwd는 데몬 아래 그 세션의 셸 PID에서 | `subline-terminal attach --create <세션>`, cwd |
| 다른 터미널(foot, ghostty) | 창 하나가 프로세스 하나면 그 자식 셸의 `/proc/<pid>/cwd`. 서버 하나가 창 여럿을 가지면 알 수 없다: cwd 없이 남긴다 | `<터미널> --working-directory=<cwd>` |

- 한 프로세스가 창 여럿을 가진 앱(브라우저, VS Code, 터미널 서버)은 PID로 창을 가를 수 없다. 그때는 제목만 남기고 위처럼 앱이 아는 목록과 제목으로 맞춘다. 맞출 수 없으면 명령은 기본 `Exec`이다.
- 저장한 뒤 알림 한 줄: "프리셋 '<이름>' 저장: 창 6개, 상태를 모르는 창 2개". 모르는 창은 앱만 띄운다.
- 저장 파일은 사람이 고치라고 있는 것이다: `command`와 `cwd`를 손으로 고치면 그대로 쓴다.

### 되살리기

- 배치 복원의 기계를 그대로 쓴다: 프리셋을 `Slot` 목록으로 바꾸고 `Session::start`의 띄우기·미루기·`window_ready`의 맞추기·`retitled`·`RESTORE_WAIT`를 같이 쓴다.
  바꿀 것은 둘이다: `Slot`이 `command`와 `cwd`를 가질 수 있게 하고(없으면 지금처럼 `command_for`), `launch`(`launch.rs:161`)에 작업 디렉터리를 넘긴다.
- 어디에: 길게 누른 격자가 비어 있으면 그 격자, 아니면 **새 격자**(최대 9, `grids.rs`)를 만들어 거기 펼친다. 있는 창을 옮기거나 닫지 않는다 \[잠정\]. 격자가 9개 다 찼으면 거절하고 알린다.
- 격자 크기가 다르면 칸 번호만 쓰고(넘치는 칸은 마지막 칸에 컬럼으로 붙인다), 타일 모양은 크기가 같을 때만 되살린다(`keep_shapes`와 같은 규칙).
- 되살리는 동안 칸마다 오는 창의 자리에 띄우기 카드(`Tile::Coming`, `launch.rs`)를 보인다. 지금의 배치 복원은 카드를 만들지 않는데, 프리셋은 사람이 누른 직후라 보이는 편이 낫다 \[잠정\].
- 맞추기는 `app_id`가 같은 첫 빈 자리다. 같은 앱 창이 여럿이면 제목이 가까운 자리로(`retitled`). 이미 떠 있던 같은 앱의 창은 가져오지 않는다: 프리셋이 띄운 프로세스의 창만 받는다(활성 토큰으로 띄운 것과 잇는다, `launch.rs`).

### 실패

| 경우 | 동작 |
|---|---|
| desktop 항목도 `command`도 없음 | 그 창은 건너뛰고 끝에 알린다 |
| 명령이 실패로 끝남(종료 코드) | 띄우기 카드를 치우고 알린다(지금의 `launch.rs:212-229`와 같다) |
| 30초 안에 창이 오지 않음 | 그 자리를 포기한다. 칸의 타일 모양은 온 창만으로 다시 짠다. 알림: "창 2개가 열리지 않았어요: code, foot" |
| 앱 하나가 창을 다른 앱 id로 연다 | 맞추지 못하고 그 창은 보통 새 창처럼 놓인다. 프리셋 파일의 `app_id`를 고쳐 맞춘다 |
| 프리셋 파일이 망가짐 | 목록에 흐리게 "읽을 수 없음", 경고 한 번 |

### 하지 않는 것

- 앱 안의 상태, 창 크기의 픽셀 값, 떠 있는 창(floating)의 위치, 여러 디스플레이를 한 번에. 프리셋은 격자 하나다.
- 저장할 때 셸에서 이름을 치는 것.
- 주기적으로 저장하는 것. 프리셋은 사람이 누를 때만 생긴다.

## 순서

1. **했다**: 파일 형식과 `subline msg preset save/load/list/rm`(기본 규칙만: desktop `Exec` + cwd), 명령은 `cd '<cwd>' && <명령>`으로 띄운다(`Session::start_preset`). 통합 시험: headless에서 창 셋을 띄우고 저장, 닫고, 불러와 같은 칸·모양에 서는지.
2. **했다**: 오버뷰의 격자 단추 길게 누르기·오른쪽 클릭과 격자 메뉴(`grid_menu.rs`), 둘러보기에 한 단계. 칸 사이 빈 곳의 길게 누르기와 "프리셋 관리…"는 하지 않았다(빈 곳은 이미 칸을 누르는 자리이고, 관리 페이지는 4단계).
3. **했다**: 앱 규칙(VS Code, subline-terminal). 표를 데이터 파일로 빼지 않고 `preset.rs`의 `app_rule` 한 곳에 두었다. 다른 터미널(foot, ghostty)의 자식 셸 cwd는 하지 않았다. 4. **이름 바꾸기와 지우기는 했다**: 설정 앱 "워크스페이스" 페이지의 "격자 프리셋" 묶음. 기본 이름은 숫자(가장 큰 수 + 1, 사람 결정). 명령 고치기는 파일을 손으로 고친다.

## 정할 것

- [ ] 되살리는 곳: 늘 새 격자인지, 비어 있으면 그 격자인지
- [ ] 저장 위치(설정 디렉터리)와 자동 이름
- [ ] 되살릴 때 띄우기 카드를 보일지
