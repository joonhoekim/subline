# 코드 구조

[← 설계](design.md)

설계 문서가 "무엇을 하는가"라면 이 문서는 "코드가 어떻게 나뉘어 있는가"다. 어디를 열어야 하는지 알게 하는 지도이고, 지금의 코드와 맞아야 한다. 구조를 바꾸면 이 지도도 고친다.

## 크레이트

```mermaid
graph LR
  compositor["subline"]
  settings["subline-settings"]
  check["subline-check"]
  config["subline-config"]
  ipc["subline-ipc"]
  gesture["subline-gesture"]
  osk["subline-osk-layout"]
  hangul["subline-hangul"]
  symbols["subline-symbols"]
  hanja["subline-hanja"]
  languages["subline-languages"]
  ime["subline-ime"]
  sysinfo["subline-sysinfo"]
  i18n["subline-i18n"]
  layoutc["subline-layout"]
  geom["subline-geom"]
  grid["subline-grid"]
  motion["subline-motion"]
  desktop["subline-desktop"]
  look["subline-look"]
  cursor["subline-cursor"]
  calendar["subline-calendar"]
  countdown["subline-countdown"]
  power["subline-power"]
  color["subline-color"]
  services["subline-services"]
  tutorial["subline-tutorial"]
  compositor --> config & ipc & gesture & osk & hangul & symbols & hanja & languages & ime & sysinfo & i18n & layoutc & geom & motion & desktop & look & cursor & calendar & countdown & power & color & services & tutorial
  settings --> config & ipc & languages & ime & sysinfo & i18n & desktop & look & cursor & services & tutorial
  check --> config & ipc & gesture
  config --> ipc & i18n & geom & gesture & osk & look
  tutorial --> config & i18n
  symbols --> hangul
  languages --> desktop & hangul
  cursor --> config & desktop
  layoutc --> grid & geom
  grid --> geom
  motion --> gesture
  desktop --> i18n
```

| 크레이트 | 역할 |
| --- | --- |
| `subline` (`crates/compositor`) | 컴포지터: 백엔드, 프로토콜, 셸 화면, 그리기, IPC 서버 |
| `subline-settings` | GTK4 설정 앱 |
| `subline-check` | 살아 있는 세션을 밖에서 조작하고 확인하는 실기기 검사 |
| `subline-config` | 설정 표와 동작의 글, 바인딩 문법, 디스플레이 배치, 파일 경로·쓰기·감시, 사용자 파일(잠금 모양, 키보드 모양, 모양 묶음, 스킨, 사운드팩), 화면 속 화면 규칙 |
| `subline-ipc` | 요청·응답·이벤트와 클라이언트, 동작 표 `Action`, 소켓 이름 |
| `subline-gesture` | 터치 인식기, 엣지 구역과 사다리, 터치패드 제스처, 가장자리에서 스크롤 이어 가기 |
| `subline-osk-layout` | 화상 키보드 배열과 히트, 모양 파일, 내장 배열, 언어마다의 판 |
| `subline-hangul` | 두벌식 오토마타 |
| `subline-symbols` | 특수문자와 이모지의 표, 이름으로 찾기 |
| `subline-hanja` | 한자 사전: 커서 앞의 한글로 찾기, 글자의 뜻과 음, 자음의 특수문자 |
| `subline-languages` | 입력 언어: 언어의 표(`data/languages.toml`), `keyboard.languages`와 시스템에서 목록 만들기(`sources`), 조합 방식(`Method`: 두벌식, 규칙 표, 베트남어) |
| `subline-ime` | 일본어(mozc)와 중국어(librime)의 변환 엔진을 다루는 도우미 프로그램과, 셸이 그것을 띄우고 묻는 쪽(`Link`), 둘 사이의 프로토콜 |
| `subline-sysinfo` | /proc·sysfs와 로그인 기록(wtmp) 읽기 |
| `subline-i18n` | 언어 고르기, Fluent 카탈로그, `tr!` |
| `subline-layout` | 배치 모델 `Layout<W>`(격자의 칸과 그 칸의 타일 나눔 `Tiling<W>`: 이분할 `bsp`, 주 타일 `main_tiles`), 설정이 주는 나눔 정책 `Policy`, 세션 저장 형식과 복원 규칙, 배치 문서 |
| `subline-geom` | 점·크기·사각형·여백·`Rotation` |
| `subline-grid` | 격자의 위상: 칸의 이웃, 모양이 바뀔 때 가운데 맞추기, 방향으로 타일 고르기 |
| `subline-motion` | 움직임(`Motion`, `Slide`, `Scroller`, `Reveal`, `Camera`), 시간 곡선, 움직임 줄이기 |
| `subline-desktop` | `.desktop`과 XDG 디렉터리, 터미널 고르기, 그림 읽기, 시계 글, `theme`, xkb 배열 목록 |
| `subline-look` | 모양 묶음: 팔레트, 부품, 지금 묶음, 내장 묶음 |
| `subline-cursor` | 커서 테마: 파일 형식, 내장 테마, 깔린 Xcursor 테마 읽기, 어느 때 어느 프레임인지(`Play`), 다른 형식으로 내보내기 |
| `subline-calendar` | vdir·iCalendar 읽기와 반복 펼치기 |
| `subline-countdown` | 타이머와 스톱워치 |
| `subline-power` | 화면·잠금·잠의 상태 기계 `Policy`, 자동 밝기의 곡선 |
| `subline-color` | 색온도와 행렬, CTM·LUT, 야간 조명의 일정 |
| `subline-services` | NetworkManager·BlueZ·pw-dump가 말하는 목록과 묻고 기다리는 호출 |
| `subline-tutorial` | 둘러보기의 단계(`steps.toml`), 판정, 걸음, 진행 파일. 카드는 컴포지터의 `tour.rs`, 페이지는 설정 앱의 `tour.rs` |

### Smithay 없는 크레이트

컴포지터, 설정 앱, 검사 도구를 뺀 크레이트는 Smithay에 기대지 않고 백엔드 없이 `cargo test`로 시험한다. 백엔드에 기대지 않는 로직을 크레이트로 빼는 이유:

- 백엔드 없이 단위 시험이 되고, Smithay 버전이 바뀌어도 흔들리지 않는다.
- 설정 앱과 나눈다: 설정 표, 동작 표, 바인딩 문법, 디스플레이 배치, 서비스의 목록, 둘러보기를 두 프로그램이 같은 타입으로 읽는다.
- 다른 플랫폼에서 다시 쓴다: 기하, 격자의 위상, 움직임, 배치 모델은 수 타입을 인자로 받거나 설정에 기대지 않는다.

경계는 이렇다.

- 셸 화면의 모델(손가락, 알림, 패널, control center, 격자와 디스플레이의 짝 `Grids`), 프로토콜, udev, 그리기는 컴포지터에 남는다.
- 컴포지터는 경계에서만 `geom.rs`의 `to_smithay()`·`to_geom()`으로 바꾸고(둘 다 남의 타입이라 `From`을 둘 수 없다) 안에서는 Smithay의 기하 타입을 쓴다.
- 크레이트는 시계를 읽지 않는다: `Policy`와 달력은 시각과 시간대를 받고, `subline-sysinfo`는 읽을 루트 경로를 받아 시험에서 가짜 파일 트리를 읽는다.
- `subline-services`는 목록과 규칙만 갖는다. 설정 앱은 비동기 zbus로, 컴포지터는 제공 층의 스레드로 읽는다.
- config가 gesture에 기대는 것은 엣지 구역과 세·네 손가락의 설정 키, 인식기 기본값이 그 타입에서 오기 때문이다.

- `subline-ime`은 엔진의 라이브러리에 빌드할 때 기대지 않는다: librime은 실행할 때 열고, mozc_server는 자식 프로세스다. 도우미는 컴포지터의 바이너리 옆에 있는 것이고, 거기 없으면 PATH의 것이다(`program()`).

패키지(`-p subline -p subline-settings -p subline-ime`)에는 컴포지터, 설정 앱, 변환 도우미만 든다.

### 글과 언어

- 사용자에게 보이는 글은 크레이트마다 `i18n/en.ftl`·`i18n/ko.ftl`(Fluent)에 두고 `tr!("키")`, `tr!("키", n = 3)`로 부른다.
- 크레이트의 `i18n.rs`는 `subline_i18n::catalog!()` 한 줄이다. 두 파일을 바이너리에 넣고, 두 언어의 키가 같은지, 부르는 키가 다 있는지, 아무도 안 부르는 키가 없는지 보는 시험을 만든다. 그래서 키는 늘 글자 그대로 쓰고 고를 것이 있으면 `match`로 쓴다.
- 언어는 gettext처럼 `LANGUAGE` → `LC_ALL` → `LC_MESSAGES` → `LANG`에서 고르고, 없는 언어나 `C`면 영어다. `appearance.language`가 auto가 아니면 그것이 앞선다. 한국어에 없는 키는 영어로 보인다.
- 언어가 바뀌면 컴포지터는 홈의 앱 목록과 프레임마다의 레이아웃을 버리고, 설정 앱은 창을 다시 만든다.
- 설정 파일의 키와 값, 로그, IPC는 번역하지 않는다.

## 컴포지터의 층

이벤트 루프가 들고 있는 것은 `State { backend, sub }`(`state.rs`)다. 콜백은 `state.backend.render(&mut state.sub, output)`처럼 둘을 나눠 빌리고, `State`가 `Subline`으로 deref되어 나머지 코드는 `&mut Subline`을 받는다. 백엔드를 따로 두어야 빌림 검사가 통한다.

Wayland 디스패치는 `Subline`만 받는다. 그래서 백엔드가 필요한 요청(dmabuf 가져오기, wlr-output-management 적용)은 `insert_idle`로 디스패치가 끝난 뒤에 한다. Smithay가 포인터·터치의 잠금 안에서 부르는 콜백(끌어 놓기의 끝)도 상태만 바꾸고 포인터 다시 계산은 idle로 미룬다.

`impl Subline`은 파일마다 나뉘어 붙는다. 상태는 하나라서 실제 경계는 "어느 필드를 읽고 쓰는가"다. 아래 그림은 그 기준이다. 셸 화면은 예외로, 제 구조체와 좁은 문맥으로 그리고 틱한다([셸 화면](#셸-화면)).

```mermaid
graph TB
  subgraph entry["진입"]
    main["main.rs·log.rs"]
    msg["msg.rs subline msg"]
    restart["restart.rs 제자리 다시 시작"]
    priority["priority.rs 메인 스레드의 우선순위"]
  end
  subgraph be["백엔드와 기기"]
    backend["backend.rs enum Backend"]
    udev["udev/ 자리·세션·커넥터·그리기"]
    headless["headless.rs pixman 또는 --gpu"]
    device["rotation·power·brightness·feedback·haptics"]
  end
  subgraph inp["입력"]
    input["input/ 장치 종류마다"]
    kfocus["keyboard_focus.rs"]
    gesture["gesture.rs 인식기 출력 → 셸 동작"]
    action["action.rs 바인딩·동작"]
    dnd["dnd.rs"]
    pad["input_pad/"]
  end
  subgraph model["모델"]
    layout["subline-layout"]
    tile["tile.rs"]
    grids["grids.rs"]
    displays["displays.rs Display·Desk"]
    outputs["outputs.rs 머리·목표"]
    session["session.rs"]
    settingsrs["settings.rs"]
  end
  subgraph place["배치"]
    state["state.rs relayout·layout_here·work_area"]
    floating["fullscreen.rs·pip/·drawer/"]
    moves["moves.rs·window_fades.rs"]
  end
  subgraph shellsg["셸 화면"]
    surfaces["surfaces.rs 표면 표·Here·Cx·Fx"]
    shell["shell.rs 보기 상태"]
    screens1["home/·overview/·scene.rs·tiles.rs·empty.rs<br/>dock/·top_bar.rs·status.rs"]
    panel["panel.rs·panel/·notify/·control_center/"]
    screens2["osk/·osd·switcher·launch·chooser<br/>capture_mode·picker·tour·clipboard·symbols·candidates/"]
    modal["greeter.rs·lock/"]
    layers["layers.rs"]
  end
  subgraph drawsg["그리기"]
    render["render.rs"]
    frame["frame.rs·pacing.rs"]
    paint["text/·bake.rs·draw.rs·parts/·glass/"]
    stages["gpu.rs·turn.rs·shader.rs·capture.rs·screenshot.rs"]
    color["color/"]
  end
  subgraph outside["바깥"]
    protocols["protocols/"]
    ipcrs["ipc/"]
    providers["providers/"]
    portal["portal/"]
  end
  main --> backend --> udev & headless
  udev & headless --> input
  input --> gesture & action --> shell
  input --> kfocus & dnd & pad & surfaces
  shell --> state --> grids --> tile --> layout
  state --> displays & floating & moves
  outputs --> displays
  frame --> backend & stages
  udev & headless --> render --> surfaces
  surfaces --> screens1 & panel & screens2 & modal & layers
  protocols --> state & layers & modal & dnd
  ipcrs --> action & outputs & state
  providers --> panel & screens1
  settingsrs --> state
  device --> input
  stages --> color
```

`protocols/`는 Smithay 핸들러를 프로토콜마다 파일 하나로 둔다. 전역의 목록과 이유는 [Wayland 프로토콜](design/protocols.md)에 있다.

## 상태 모델

```mermaid
classDiagram
  class State {
    backend : Backend
    sub : Subline
  }
  class Subline {
    displays : Displays
    grids : Grids
    protocols, providers, input, gestures
    home, osk, notes, paint : 전역 셸
    pip, drawers, fullscreen, dialogs
    greeter, lock, power, color ...
  }
  class Displays {
    list : Vec~Display~
    at : 손에 든 디스플레이
    keyboard, osk, spare, mirrors
  }
  class Display {
    output, builtin, place
    grid : 보이는 격자 번호
    desk : Box~Desk~
  }
  class Desk {
    shell, scene, last_rest
    tiles, dock, top_bar, empty, moves
    highlight, wallpaper, home_baked
  }
  class Grids {
    slots : 번호마다 GridSlot
    remembered : EDID마다 마지막 격자
  }
  class GridSlot {
    layout : TileLayout
    owner : 지금 속한 디스플레이
    home : 원래 디스플레이의 EDID
  }
  State --> Subline
  Subline --> Displays
  Subline --> Grids
  Displays --> Display
  Display --> Desk
  Grids --> GridSlot
  Display ..> GridSlot : 번호로
```

한 모듈 무리가 쓰는 필드는 그 모듈의 구조체로 묶는다(`protocols`, `providers`, `input`, `gestures`, `key_focus`, `launched`, `feedback`). 맨 위에 남는 것은 여러 곳이 읽는 것(`displays`, `grids`, `settings`, `space`, `recognizer`, `frame`)과 기능마다 제 구조체 하나인 것이다.

### 디스플레이와 격자

- **Desk**: 디스플레이 하나의 셸 상태는 모두 `Desk`이고 늘 제 `Display`에 있다. 디스플레이마다인 상태는 `Desk`의 필드뿐이다. 디스플레이가 하나도 없는 동안의 셸은 `Displays.spare`이고, 처음 꽂히는 디스플레이가 가져간다. 디스플레이는 출력으로 찾는다. 열 곳: `displays.rs`.
- **격자**: 모든 격자는 `Grids`에 번호마다 있고 꺼내지 않는다. 디스플레이는 보이는 격자의 번호만 적는다. 원래 디스플레이(EDID)가 적힌 번호만 "있는" 격자이고, 다시 꽂힌 디스플레이는 기억한 격자를 돌려받는다. 없는 번호도 빈 `Layout`을 갖고 있어 정리하는 동안 디스플레이가 잠깐 머물 수 있다. 번호 바꾸기는 `Grids::swap`이 두 번호의 것을 맞바꾸고 `renumber_grid`(`displays.rs`)가 디스플레이가 적은 번호를 함께 바꾼다: 격자 번호를 적어 두는 곳을 더하면 거기서도 바꾼다. 열 곳: `grids.rs`.
- **격자 정리**는 한 경로(`grids_settle`)이다: 속할 디스플레이 정하기 → 제 것이 아닌 격자를 보이는 디스플레이를 마지막 제 격자, 첫 격자, 새 격자 차례로 바꾸기 → 창이 없고 보이지 않는 격자 지우기. 디스플레이가 오고 갈 때, 오버뷰에서 넘길 때, 세션을 되살릴 때 거친다. 세션이 창을 기다리는 격자는 건너뛴다.
- **공간**: 한 Smithay `Space`에 디스플레이마다 보기 자리가 2^20 px씩 떨어져 있어 한 디스플레이의 칸들이 다른 디스플레이에 닿지 않는다.
- **손에 든 디스플레이**: 디스플레이를 말하지 않는 코드(보기 바꾸기, 제스처, 배치, 동작과 IPC, 몇 화면의 손가락)는 `Displays.at`의 것을 `desk()`·`layout()`·`viewport()`·`insets()`·`mm()`로 읽는다. 입력은 먼저 `focus_display`로 손가락이 닿은 디스플레이를 키보드 디스플레이로 만들고, `with_display_at` 밖에서 손에 든 디스플레이는 늘 키보드 디스플레이다. 손가락이 닿아 있는 동안은 아무것도 그것을 옮기지 않는다: 손가락의 좌표가 그 디스플레이의 점이다. 포인터가 넘어가기만 해서는 바뀌지 않고, 포인터 밑을 보는 것은 포인터가 있는 디스플레이를 읽는다. `with_display`·`with_display_at`은 배치, 격자 정리, 설정 적용, 효과 실행에서만 쓴다.
- **거울**은 디스플레이 목록 밖의 따로인 목록이라 격자·셸·포인터·배치 코드는 거울을 모른다. 그릴 때 원본의 셸 요소를 키우고 옮기며, 그동안 거울의 출력 배율을 원본의 것으로 맞춰 damage가 맞게 한다.
- **디스플레이 설정**: 백엔드는 커넥터를 머리(`Head`)로 알리고 켜기·끄기·모드만 한다. 배율, 회전, 자리, 기억은 `outputs.rs` 한 곳이고, 배치 계산은 설정 앱과 나누려고 subline-config에 있다. 모드 시험은 프레임이 쓸 버퍼(gbm이 고른 형식·모디파이어)로 하고 실패하면 X-tiled, 선형 차례로 내려간다: Smithay의 `use_mode`는 선형 dumb 버퍼로만 시험한다.

### 창

- **타일과 올 창의 자리**: 배치 모델은 타일에 주는 것을 그대로 든다. 컴포지터는 `tile::Tile`(창이거나, 실행한 앱의 창이 올 자리 `Coming`)을 준다. `Coming`은 홈에서 연 앱, 프리셋, 상태 복원이 깔고, 기다리는 시간과 기다리는 앱은 깐 쪽이 준다. `TileLayout`은 창을 묻는 곳에 창으로, 타일을 묻는 곳에 타일로 답한다. 타일의 id는 창이 와도 그대로다. 창에만 있는 것(configure, 전체 화면, 대화상자, 텍스트 입력, 복원)은 올 창의 자리를 건너뛰고, "여기 아무것도 없다"는 타일로 본다. 열 곳: `tile.rs`, `launch.rs`.
- **[칸에 띄운 창](design/grid.md#칸에-창-띄우기)**도 칸의 타일로 남는다. `floating.rs`의 `Floating`은 기다리는 타일부터 같은 id로 겹치는 순서와 사각형을 관리한다. `Layout::tile_rects_with`는 띄운 창을 뺀 나눔으로 나머지 타일의 자리를 계산해 원래 나눔을 보존한다. 타일로 돌아가면 창의 `FloatState`에 마지막 사각형을 남긴다.
- **새 창이 가는 곳**: 새 toplevel은 첫 커밋까지 `Subline.unplaced`에 있고, 첫 커밋에 `window_first_commit`(`protocols/xdg_shell.rs`) 한 곳이 대화상자, 화면 속 화면, 서랍, 기다리는 타일, 지금 격자 가운데 갈 곳을 정한다. 앱 ID와 제목이 그때 알려지기 때문이다. 창의 id도 그때 정해진다: 타일에 들어가는 창은 그 타일의 id를 받는다.
- **창의 자리**: 공간에 적는 자리는 어떤 창이든 geometry의 원점이다(Smithay의 관례). 표면은 앱이 그린 그림자만큼 앞에서 시작하고, 그 자리는 `surface_origin` 하나가 준다. 그리는 쪽과 히트 테스트하는 쪽이 저마다 원점을 빼면 한쪽이 두 번 빼기 쉽다.
- **자르기와 축소**에 쓰는 크기는 타일 창마다 user data(`TileCut`)에 둔다(전체 화면은 없다). 앱 최소가 타일보다 크면 창을 그 크기로 configure한다. `render.rs`의 `tile_view`는 타일보다 크게 그린 창을 타일에 맞춰 자르고, 띄운 창이면 비율을 유지해 축소한다. 그리기와 입력은 같은 위치와 배율을 쓴다. 쉬는 동안 geometry 밖으로 나가는 표면(그림자)도 자른다. 그 안에 다 드는 창은 자르지 않아 스캔아웃 후보 그대로다.
- **직접 스캔아웃**: 창 자신의 표면만 스캔아웃 후보다. 격자의 창의 팝업은 그 디스플레이의 모든 창 위에 그린다: 누름이 팝업을 먼저 찾는 것과 같다. 디스플레이마다 dmabuf 피드백 둘(렌더 쪽, 스캔아웃 쪽)을 두고 창마다 맞는 쪽을 보낸다.
- **전체 화면, 화면 속 화면, 서랍**은 배치 모델이 모른다. 컴포지터가 창을 격자에서 빼서 제 구조체(`Subline.fullscreen`, `pip`, `drawers`)에 든다. 쉬는 자리와 크기의 계산은 순수한 `pip/place.rs`, `drawer/place.rs`다. 화면 속 화면과 서랍의 창은 공간의 맨 앞에 놓아 프레임 콜백과 출력 enter가 다른 창처럼 가고, `window_at`과 `Windows`는 그것을 건너뛴다. 키는 `KeyboardOwner::Window` 앞에서 가로채고(화면 속 화면이 먼저), 다른 곳을 누르면 돌려준다.
- **서랍**의 열기·닫기는 `Reveal`의 목표를 바꾸는 것뿐이고, 넣기·꺼내기가 창을 격자에서 빼고 더한다. 줄은 셸의 것, 몸은 앱의 것이라 표면 표에 두 줄이다.
- **창이 오고 갈 때**: `Subline.window_fades`가 나타나는 창, 닫힌 창의 유령, morph를 든다. 유령은 표면의 렌더러 상태를 통째로 가져와 텍스처가 남는다. 클라이언트가 한꺼번에 끊기면 wl_surface가 toplevel보다 먼저 없어지므로 표면에 먼저 단 훅이 그 앞에서 가져다 둔다. CPU로 그리는 headless는 텍스처가 클라이언트의 메모리를 읽으므로 그때 픽셀을 복사한다. 유령은 공간에 없어 입력과 프레임 콜백을 받지 않는다.
- **이동 보이기**: 칸 이동의 지도, 격자 바꾸기의 흐림, 끝의 빛은 디스플레이마다 `Desk.moves`다. 지도의 밝은 칸은 지금 칸에서 보기의 움직임을 뺀 곳이라 따로 움직이지 않는다. 물러남은 남은 거리로 `subline_motion::dip`을 카메라에 주고, 물러나지 않을 것(오버뷰 목록, 화면 속 화면)은 `Camera::view_zoom`을 읽는다. 더 갈 칸이 없는 이동은 키든 손가락이든 `move_blocked` 하나로 간다.
- **배치 문서**: 형식과 격자 하나를 문서로 적는 `describe`, 판은 `subline-layout`의 `arrangement`다. `arrange.rs`가 `layout`과 `arrange`를 한다: 문서 전체를 `Plan`으로 확인한 뒤에만 바꾸고, 바꾸는 동안 타일은 `tiles_change_everywhere`로 모든 디스플레이에서 스프링으로 간다.
- **자리**: `open.rs`가 `open`과 `move-window`를 한다. 칸으로 가는 타일은 모두 `tile_place` 한 곳을 지나 격자마다 보던 칸과 창을 지키고, `open`의 실행은 `launch.rs`의 `launch_into`가 기다리는 타일(칸)이나 서랍의 `drawer_await`(서랍)로 기다린다. 처음 커밋에서 창을 맞추는 차례는 `xdg_shell.rs`의 `window_first_commit` 한 곳이다.
- **창의 이벤트**: 창의 자리는 `window_place` 한 곳에서 묻는다. `window-changed`는 `relayout`과 제목이 바뀔 때 부르는 `windows_told`가 지난번에 알린 제목과 자리(`told`)와 견주어 낸다. 기다리는 타일은 모두 `coming_remove`로 끝나고, 거기서 `launch-ended`를 까닭과 함께 낸다.
- **격자 프리셋**의 앱마다 규칙(터미널의 세션과 디렉터리, 편집기의 폴더)은 `preset.rs`의 `app_rule` 한 곳이고, `fill_records`가 부른다. 다른 프로그램에 물으므로 이벤트 루프에서 부르지 않는다: 저장은 스레드에서 파일을 쓰고 `Saves`의 채널로 답하며, `subline msg layout`은 CLI 프로세스에서 부른다.

### 포커스와 표면

- **키보드 포커스**: 누가 키보드를 갖는지는 `keyboard_owner()` 하나가 정한다(잠금 > 배타 layer > 셸 입력칸 > 눌러 고른 요청형 layer > 화면 속 화면·서랍의 창 > 창). `relayout`은 포커스된 창을 적기만 하고 wl_keyboard 포커스는 `keyboard_focus_update()`가 준다. 포커스가 바뀌면 `pointer_refocus()`가 커서 자리의 히트 테스트로 포인터 포커스를 다시 보낸다. 열 곳: `keyboard_focus.rs`.
- **히트 테스트**는 `surface_under` 하나다: 잠긴 동안은 잠금 표면만, 아니면 overlay → 화면 속 화면 → top → 창(팝업 먼저) → bottom·background. 전체 화면 창 위에서는 top이 빠진다.
- **layer 표면**의 저장은 Smithay의 `layer_map_for_output`이고 subline은 따로 들지 않는다. 상단 바가 보이는 동안 위 변의 표면은 그 높이만큼 내리고, `insets()`는 상단 바 높이에 지도의 남은 영역을 네 변으로 더한다.
- **프로토콜**: `Protocols::new`가 시작할 때 전역을 모두 만들고 Smithay의 상태를 `Subline.protocols`에 둔다. dmabuf 전역은 가져올 수 있는 백엔드만 만든다. Smithay에 없거나 맞지 않는 것(wlr-screencopy, wlr-foreign-toplevel-management, input-method-v2, ext-idle-notify)은 직접 쓴 디스패치다. 전역의 이름은 `GLOBALS`에 적고 시험이 레지스트리와 맞춰 본다. security-context의 클라이언트에는 특권 전역을 숨긴다(`unrestricted`).
- **끌어 놓기**: 앱의 끌기는 Smithay의 `DnDGrab`이 하고, subline이 더하는 것은 `Subline.dnd` 하나다. 놓을 곳은 overlay → 셸이 덮으면 없음 → `pointer_under`다. 취소는 `dnd_cancel` 하나로 모인다.
- **모달**: 그리터와 잠금은 한 모달 상태(`modal()`, 잠금이 먼저)이고 입력·홈·제스처·표면 표가 모두 이것을 본다. 그리터와 자체 잠금은 `lock::auth`의 `Layout`으로 비밀번호 화면을 그리고 터치 위치를 판정한다. `Form`에는 비밀번호 길이만 넘긴다.
- **잠금**의 단계는 enum 하나(`lock::Phase`: 풀림, 풀려 흐려짐, 잠김)다. 잠김은 자리를 채운 것(`Holder`: 자체, 클라이언트, 기다림, 대신 걸림, 깨짐)과 모든 디스플레이에 보였는지를 든다. 모든 디스플레이가 잠긴 프레임을 보인 뒤에야 "잠김"이고, 그때 클라이언트가 `locked`를, 정책이 `LockShown`을 듣는다. 잠근 클라이언트가 죽으면 자체 잠금이 대신 걸리고, 자체 잠금이 패닉하면 검게 잠긴 채다. 열 곳: `lock/`.

### 기능마다의 상태

- **전원**: `Subline.power`가 정책 `subline_power::Policy`, 다음 유휴 단계의 타이머 하나, logind 스레드로 가는 명령 줄을 갖는다. 이벤트는 모두 `power_event`로 정책에 들어가고 효과는 `power_do` 한 곳에서 한다. 열 곳: `power.rs`.
- **화면 색**: `Subline.color`가 목표로 가는 `Fade`, 디스플레이마다 하드웨어가 할 수 있는 것, 클라이언트의 감마 램프를 갖는다. 행렬을 무엇으로 보일지(`Path`)와 곡선을 어디에 걸지(`Curve`)는 `Hardware`의 메서드 하나씩이 정한다. 열 곳: `color/`.
- **진동과 소리**: 셸의 부분은 일어난 일만 `feedback::Cue`로 말하고, `Cue::outs`가 설정을 보고 진동, 소리, 이벤트를 정한다. 그래서 스위치와 IPC 이벤트가 저절로 따른다.
- **키 소리**: 제공 층의 스레드 하나가 소리 서버에 스트림 하나를 열어 두고 섞어 쓴다. libpulse의 simple API로 붙고, 빌드에 필요한 것이 늘지 않도록 `libpulse-simple.so.0`을 실행할 때 연다(libpam처럼). `pipewire` 크레이트는 libpipewire와 bindgen이 빌드에 필요해 쓰지 않는다.
- **타이머**: `Subline.countdowns`가 부팅 이후 시각으로 재고 파일에는 벽시계로 남긴다. 이벤트 루프의 시계는 잠자는 동안 멈추므로 `PrepareForSleep(false)` 뒤 다시 건다. 읽지 못한 파일은 비켜 두고 덮어쓰지 않는다.
- **진행 중**: `ongoing.rs`가 녹화, 타이머, 진행률 알림을 한 목록으로 만든다. 시간이 보이는 곳이 있을 때만 보이는 글이 다음에 바뀌는 때에 다시 그리기를 건다.
- **입력 언어**: `Subline.languages`(`languages/`)가 목록, 지금 언어, 조합하던 것을 갖는다. 키를 글자로 바꾸는 길은 `Subline::compose`(`languages/compose.rs`) 하나이고, 하드웨어 키보드와 그 반복, 화상 키보드, 셸의 입력칸, 잠금 화면이 함께 쓴다. 액센트는 `accent.rs`, 변환 엔진과의 연결과 그 엔진이 조합하는 것은 `engine.rs`, 배열을 그룹으로 담은 키맵은 `keymap.rs`에 있다. 셸의 입력칸은 `field_to`로만 바꾸고, 그때 조합하던 것을 먼저 확정한다.
- **후보**: `Subline.candidates`가 보이는 후보 하나를 갖고, 한자(`hanja.rs`)와 변환 엔진(`Provider`)이 거기에 넣는다. 커서 옆의 목록(`list.rs`)으로 보일지 화상 키보드 위의 한 줄(`strip.rs`)로 보일지는 `candidates_view` 한 곳이 정한다. 엔진의 후보는 셸이 고르지 않는다: 누른 것과 더 필요한 수를 `Asked`로 묻고, 답이 오면 통째로 바꾼다. 셸의 입력칸이 받는 동안의 목록은 패널 위에 있어야 하므로 표면이 따로다(`FieldCandidates`). 열 곳: `candidates/`.
- **모양 묶음**: `subline-look`이 팔레트, 부품, 지금 묶음(`pal()`, `generation()`), 파일 형식을 갖는다. `builtin.rs`의 `looks!` 표에서 내장 묶음의 분류와 표시 순서, 파일 목록을 만든다. 내장 묶음은 사용자 파일과 같은 TOML이고 모든 색과 부품을 적어야 한다(빠지면 시험이 깨진다). 컴포지터의 `looks.rs`가 고르고 지켜보며, 화면 코드는 `parts/`의 부품을 부르기만 하고 묶음의 값을 직접 보지 않는다.

## 규칙

타입이 아직 지키지 못하는 규칙이다. 디버그 빌드에서 `verify_invariants()`(`invariants.rs`)가 `reposition`, `grids_settle`, `add_display`, `remove_display`, `session_start`, `relayout`의 끝에서 확인하고, 깨지면 깨진 규칙을 모두 적고 패닉한다. 릴리스 빌드에서는 아무것도 하지 않는다. 규칙을 바꾸면 `invariants.rs`와 이 표를 함께 고친다. 목표는 규칙을 타입으로 옮기는 것이다.

| | 규칙 | 지키는 것 |
| --- | --- | --- |
| 1 | 디스플레이가 있으면 `Displays.at`은 그 가운데 하나를 가리킨다. | 확인 |
| 2 | `with_display_at` 밖에서는 손에 든 디스플레이가 키보드 디스플레이다. 새 창은 손에 든 디스플레이가 보이는 격자로 간다. | 확인(앞의 반) |
| 3 | 두 디스플레이가 한 격자를 보이지 않고, 디스플레이마다 제 것인 격자를 보인다. | 확인 |
| 4 | 각 격자의 모델이 온전하다(`Layout::check`). `tiles`를 바꾸면 `sync()`를 부른다. | 확인 |
| 5 | 창은 한 곳에만 있다: 한 격자, 대화상자, 화면 속 화면, 한 서랍 가운데 하나. 공간에 놓인 창은 모두 그 가운데 어딘가에 있다. 한 디스플레이에 나와 있는 서랍은 하나다. 창이 있는 격자마다 꽂힌 디스플레이가 있다. | 확인 |
| 6 | 디스플레이는 목록에 한 번, 자리를 가진 디스플레이와 거울이 겹치지 않고, 거울의 원본은 자리를 가진 디스플레이다. 디스플레이마다 기억한 격자는 하나다. | 확인 |
| 7 | `Layout.cell`, `Desk.scene`의 칸 자리, `Desk.last_rest`는 같은 디스플레이를 다시 배치한 뒤에만 맞다. | 확인 못 함 |
| 8 | 디스플레이마다인 상태는 `Desk`의 필드뿐이다. 인식기, `gestures`, `shell_touch`, 셸 포인터, 홈의 스크롤은 전역이고, 입력이 먼저 `focus_display`를 부르기 때문에 맞다. | 타입 |
| 9 | `Shell`(보기, 독, 패널)은 통째로 디스플레이마다이고 `Home`은 통째로 전역이다(구운 텍스처만 `Desk.home_baked`). | 타입 |
| 10 | 모델(격자, 창 크기, 포커스, 보기)을 바꾸는 코드는 `relayout`을 부른다. 움직임만 바뀔 때는 `reposition`이 창 자리만 옮긴다. configure, IPC 포커스 알림, 세션 저장은 `relayout`에서만 한다. | 약속 |
| 11 | 타일이 나눠 갖는 곳은 `work_area()`, 곧 보기에서 `insets()`를 뺀 사각형이고, 타일은 그 안에서 틈(`Gaps`)만큼 들어가 놓인다. 틈을 아는 것은 배치 모델뿐이다: 컴포지터는 mm를 픽셀로 바꿔 `set_gaps`로 주고 `arrange`가 준 자리를 쓴다. 칸 사이 간격과 손가락을 픽셀로 바꾸는 크기는 보기 크기다. | 약속, 시험(`Layout::check`) |
| 12 | 프레임마다의 레이아웃(`surfaces::Memo`)은 그 프레임과 다시 그리기 요청 수가 같은 동안만 쓴다. 다시 그리기 없이 배치되는 것을 바꾸는 코드는 `layouts_changed()`를 부른다. | 약속 |
| 13 | 표면 표의 그리기·차지·틱 순서는 표에 적힌 그대로다(앞 틱이 옮긴 것을 뒤 틱이 읽는다). | 시험(`the_orders_are_todays`) |
| 14 | 컴포지터가 읽는 설정 키는 모두 설정 표에 있다. 동작은 표 하나(`subline_ipc::Action`)에만 있다. | 시험(`every_key_the_code_reads_is_a_knob`), 타입 |
| 15 | 셸은 바뀐 것만 래스터하거나 굽는다([굽기](#굽기)). | 시험(`home_is_drawn_once_and_moved_until_it_changes` 등), `tools/bench.sh` |

## 흐름

### 입력

```mermaid
sequenceDiagram
  participant B as 백엔드
  participant I as input/
  participant R as Recognizer
  participant G as gesture.rs
  participant S as 표면 표
  B->>I: InputEvent
  I->>I: 키는 key_input
  I->>R: 터치: 0..1로 정규화, 회전 적용
  R->>G: Forward, SwipeBegin, Edge ...
  G->>S: Forward는 차지 순서대로 surfaces_touch
```

**장치 종류**: `process_input_event`(`input/mod.rs`)는 화면이 꺼졌을 때 키만 받는 것 말고는 나눠 보내기만 한다. 키보드, 기기의 버튼과 기능 키(`device_keys.rs`), 포인터, 터치스크린, 장치 설정(`devices.rs`), 터치패드 제스처, 가장자리에서 스크롤 이어 가기, 덮개·태블릿 모드(`switch.rs`), 펜(`tablet.rs`), IPC의 가짜 펜(`synthetic.rs`)이 제 파일이다.

**키 경로**: `key_input`은 누르는 키를 `key_pressed`로, 떼는 키를 `key_released`로 보낸다. 누름이 어디로 갔는지(`Press`)에 따라 뗌이 갈 곳과 되풀이를 한 곳에서 정해, 떼는 키는 늘 누른 곳으로 간다. `key_pressed`의 차례:

1. 시스템 키(`system_key`: VT 바꾸기, 세션 나가기, 셰이더 끄기, 끌기 중 Esc)
2. 잠금: 바인딩 없이 잠금 클라이언트로
3. 엣지 모드(`edge_mode_key`): 방향 키와 그 밖의 키를 갖고, 다른 바인딩이면 닫히고 넘긴다
4. 단축키를 막은 표면(keyboard-shortcuts-inhibit): 그대로 앱으로
5. 셸 위에 열린 판(`sheet_key`): 창 바꾸기는 바인딩보다 먼저, 다른 판은 바인딩이 없는 키만
6. 열린 한자 목록(`hanja_key`): 바인딩이 없는 키 가운데 고르고 넘기는 키. 다른 키는 목록을 닫고 넘어간다
7. 앱 단축키(`portal/shortcuts.rs`)
8. 바인딩(`action.rs`). 키보드 소유자가 layer면 이 다음 바로 앱으로
9. 셸의 키(`shell_key`: 열린 패널, 홈(빈 서랍 안의 홈도)과 오버뷰)
10. 글(`text_key`): 소유자(`text_owner()`)는 셸 입력칸(늘 내장 한글), 외부 입력기, 내장 한글, 앱 가운데 하나다.

잡기가 키를 쥔 채 사라지면 그 키를 떼는 것은 앱으로 간다: 입력기가 돌려준 modifier를 앱이 놓아야 한다.

**터치**: 인식기는 하나이고 디스플레이의 실제 크기(mm)를 쓴다. 엣지와 스와이프는 `gesture.rs`가 셸 동작으로 바꾸고, `Forward`는 표면 표의 차지 순서로 가서 처음 차지한 것이 손가락을 갖는다. 취소(백엔드의 것도, 인식기가 앱의 손가락을 거두는 `CancelApp`도)는 `surfaces_touch(Cancel)` 하나를 거치므로, 새 표면은 제 `claims`의 `Cancel`만 답하면 된다.

**포인터**: 포인터 아래가 누구의 것인지는 터치와 같은 차지 순서로 묻는다(`shell_surface_at`, 상태를 바꾸지 않는 `covers`). 셸의 것이면 왼쪽 버튼은 손가락으로 흉내 내고, 휠과 오른쪽 버튼은 그 표면이 갖거나 아무도 갖지 않는다(아래 창으로 가지 않는다).

**가운데 버튼 스크롤**은 해당 마우스에 가운데 버튼 매핑이 없고 `mouse.middle_pan`이 켜져 있을 때만 처리한다. 끌지 않고 떼면 가운데 클릭을 보내고, 끌면 포인터 좌표를 유지한 채 마우스 이동량을 스크롤로 바꾼다.

**터치패드**: libinput의 쓸기·핀치를 `subline-gesture`의 `Touchpad`가 인식기의 출력으로 바꿔 화면의 세·네 손가락과 같은 경로로 보낸다. 나머지는 pointer-gestures로 앱에 간다.

**가장자리에서 스크롤 이어 가기**는 포인터의 스크롤 경로 안에서 한다. 손가락의 자리는 설정이 켜진 동안만 터치패드의 이벤트 노드를 libinput 옆에서 읽기 전용으로 읽는다. logind는 한 세션에 같은 장치를 두 번 내주지 않으므로 노드를 직접 열고, 권한은 터치패드에만 `uaccess`를 주는 udev 규칙(`tools/session/71-subline-touchpad.rules`)이다.

**리매퍼**(kanata, keyd)는 `devices.rs`가 장치 이름으로 구분한다. sysfs의 `/devices/virtual`로는 구분할 수 없다: 패널의 터치스크린과 블루투스 키보드(uhid)도 그 아래에 있다.

**입력판**이 떠 있으면 그 디스플레이에 닿은 손가락은 인식기와 디스플레이 포커스를 거치지 않는다. 키보드 칸은 OSK로, 터치패드 칸은 순수 상태 기계 `input_pad/trackpad.rs`를 거쳐 포인터로 간다.

### 프레임

```mermaid
sequenceDiagram
  participant C as 커밋·입력·IPC·vblank
  participant F as frame.rs
  participant B as Backend
  C->>F: queue_redraw 또는 request_redraw
  Note over F: frame_schedule: 다음 vblank의 (걸린 시간 + 여유) 앞
  F->>F: frame_begin: 시계와 tick_motion
  F->>B: 단계: 회전 캡처, 스크린샷, 클라이언트 캡처
  F->>B: render
  F->>F: frame_rendered: 계측, 글자 캐시
  B->>F: frame_shown: vblank
  F->>F: presentation과 프레임 콜백
```

- **언제 그릴지**는 `frame.rs`가 출력마다 정하고 백엔드는 그리기만 한다. 출력마다의 단계는 enum 하나(`Stage`: 쉼, vblank 앞의 때를 기다림, 다음 회차에 그림, 화면으로 가는 중)다.
- **우선순위**: 기기의 세션은 메인 스레드의 nice를 RealtimeKit에 부탁해 -15로 올린다(`priority.rs`). 터미널에서 돌리는 빌드는 세션과 같은 cgroup이라 CPU를 똑같이 나눠 입력과 프레임이 밀리기 때문이다. 앱과 다른 스레드는 0이다. 실시간 스케줄링은 CPU 시간 한도를 넘으면 커널이 세션을 죽이므로 쓰지 않는다. RealtimeKit이 없으면 그대로 돈다.
- **박자**: `pacing.rs`가 디스플레이마다 최근 걸린 시간과 여유로 vblank 얼마 앞에 그릴지 정한다. 셸이 스스로 움직이는 동안은 늘 바로다. 값과 이유는 [프레임](design/frames.md)에 있다.
- **한 프레임**: `frame_begin`(시계 `self.frame`과 `tick_motion`, 루프 한 바퀴에 한 번) → 단계(회전 캡처 `turn.rs`, 셸의 사진 `screenshot.rs`, 화면 복사 `capture.rs`. 같은 `ReadBack`으로 읽는다) → `Backend::render`(GLES는 `GpuStages::frame` 하나로 회전과 화면 셰이더를 입힌다) → `frame_rendered`.
- **udev의 그리기**: CRTC 색 속성(바뀔 때만) → 셸 요소 → 회전 → 화면 셰이더와 색 단계. 픽셀마다 제 자리만 읽는 셰이더는 아래 프레임의 damage를 그대로 넘기고(`Prepared.local`), 아니면 프레임 전체를 다시 그린다.
- **프레임 콜백**은 프레임이 보인 때 그 디스플레이의 보기 자리에 놓인 창, layer 표면, 잠금 표면에만 간다. 어느 디스플레이에도 없는 창은 받지 않는다(공유되는 창은 주 디스플레이의 것을 받는다). 창 커밋은 그 창이 놓인 디스플레이와 그 거울만 다시 그린다.
- **udev의 자리**는 세션의 시트와 그 시트의 첫 GPU(렌더 노드가 있는 카드가 먼저)다. Smithay의 udev 감시는 시작한 뒤 생긴 카드를 시트로 거르지 않으므로 핫플러그는 제 카드의 것만 따른다.

### 설정, 디스플레이, IPC, 세션

- **설정**: `config.toml`을 1초마다 보고(`file::Watch`), 바뀌면 `Settings::parse` → `settings_apply`가 한꺼번에 고친다. 이름을 바꾸거나 없앤 키는 읽지 않는다: 옛 파일의 그 키는 모르는 키라는 경고가 난다.
- **감시가 보는 것**은 링크를 따라간 경로, inode, mtime, 길이다. NixOS home-manager는 설정 파일을 `/nix/store`로 가는 링크로 바꾸고 그 안의 파일은 mtime이 모두 1이라, mtime만으로는 놓친다.
- **쓰기**는 `file::write_atomic`(링크를 따라간 대상 옆의 임시 파일에 옛 권한으로 쓰고 sync → 이름 바꾸기)이고, 키 하나 고치기는 `subline_config::edit`(toml_edit)라 손으로 쓴 서식이 남는다.
- **사용자가 이름으로 고르는 파일**(모양 묶음, 잠금 스타일, 키보드 모양)은 종류마다 `file::Folder` 하나이고 형식만 종류마다 읽는다. 고른 것은 `file::Chosen`이 지켜보고, 깨진 파일의 경고는 한 번만 한다.
- **바인딩**의 오른쪽(동작 이름, `spawn:`, `cell:`, `grid:` …)은 `bind::Bound`가 읽고 쓰고, 컴포지터·설정 앱·둘러보기가 같이 쓴다.
- **디스플레이**: udev 변경 → `scan` → `outputs_plugged` → 목표 계산 → `outputs_apply`(끄기 → 켜기 → 모드 → 배율·회전·자리) → `add_display` → `grids_settle` → `relayout`. 파일, IPC, wlr-output-management도 같은 경로다.
- **IPC**: 유닉스 소켓의 JSON 줄. 소켓은 숨은 이름으로 묶어 듣기 시작한 뒤 제 이름으로 옮기므로, 이름이 보이면 붙을 수 있다. `State::handle_request`가 백엔드가 필요한 요청을 하고 나머지는 `Subline::handle_request`가 나눈다. 질의(`kind()`)는 다시 그리게 하지 않는다. 이벤트는 연결마다 큐에 쌓고 많이 밀린 구독자는 끊는다: 읽지 않는 구독자가 컴포지터를 기다리게 하지 않는다.
- **세션**: `session.rs`가 모든 격자의 배치를 바뀔 때마다 `~/.local/state/subline/session.json`에 적고, 시작할 때 그 배치 문서를 `arrange.rs`의 `arrange_tiles`로 놓는다(격자를 디스플레이에 놓기 전이라 정리와 확인은 `session_start`의 끝에서 한다). 형식과 규칙(되살릴 창을 고르는 `reopened`, 제목으로 자리 바꾸기, 같은 프로그램을 한 번씩 띄우기)은 `subline-layout`의 `session`이고, 컴포지터에는 파일, 타이머, 앱 띄우기(`launch.rs`의 `comings_keep`, 제목으로 바꾸는 시간도 연다)가 있다. systemd·D-Bus 환경은 `session_env.rs`, X11 앱은 `xwayland.rs`(xwayland-satellite)다.
- **다시 시작**: `Subline::restart`가 배치를 바로 쓰고 루프를 멈춘다(답은 그 앞에 나간다). 루프가 끝나면 `main`이 Wayland와 IPC의 듣는 소켓(`listening.rs`의 `Listening`)을 떼어 `restart::run`에 주고, `restart::run`이 도우미 프로세스를 끝내고, 시트를 닫고, 그 소켓들 밖의 디스크립터를 close-on-exec로 해서 처음의 명령줄·환경으로 설치된 파일을 exec한다. 새 이미지는 `restart::restarted()`로 알고 넘겨받은 소켓(`restart::passed_display`, `passed_ipc`)에서 듣는다. 메모리로 넘기는 상태는 `restart::Carried` 하나다: 넘길 것이 있는 모듈이 제 몫을 거기에 둔다(`clipboard.rs`의 기록, `launch.rs`가 쓰는 창의 프로세스).

## 데이터 제공 층

셸이 보이는 시스템 값은 `providers/`가 영역마다 스냅숏 하나로 `Subline.providers`에 둔다. 바깥 서비스는 이 층의 스레드로만 만나고, 컴포지터 스레드는 D-Bus를 기다리지 않는다.

- **사실 하나는 출처 하나**에서 읽는다: 배터리와 밝기는 sysfs, Wi-Fi는 NetworkManager, 블루투스는 BlueZ의 신호, 비행기 모드는 rfkill, 남은 시간은 UPower, 오디오는 `wpctl`·`pw-dump`, 다른 기계에서 들어온 로그인과 유휴 막기는 logind의 신호. 그래서 상단 바와 control center가 다른 값을 보이지 않는다.
- **보는 쪽이 주기를 정한다**: 보는 쪽(`Consumer`)이 몇 개가 보이는지를 `providers_watch`로 알리면 `Interest`가 영역마다 가장 잦은 주기를 고른다. 아무도 보지 않으면 읽지 않고, 화면이 꺼지거나 잠긴 동안은 열린 판도 보는 것으로 여기지 않는다.
- **명령**은 `providers.send(SystemCommand)`이고 제어 스레드가 한 번에 온 것을 줄인다(같은 종류의 밝기·볼륨은 마지막 것만). 명령이 바꾼 영역만 다시 읽고, 바뀐 영역을 보는 쪽이 있을 때만 다시 그린다.
- **스레드**: 제어, BlueZ(신호, 폴링하지 않는다), 원격 로그인(logind의 신호), logind의 유휴 막기(신호), 샘플러(sysfs·/proc), 미디어와 미디어 명령, 달력, 트레이, logind, 조도, 키 소리. 느린 서비스가 샘플링을, 늦은 플레이어가 다른 명령을 붙잡지 않게 나눴다. 기기가 답할 때까지 걸리는 명령(연결, 페어링)은 저마다의 스레드에 맡긴다.
- **미디어**의 신호를 받는 연결과 플레이어에 묻는 연결은 따로다: 거르지 않은 신호 큐에 답도 쌓여, 차면 묻는 답을 못 받는다.
- **버스가 사라지면** 그 스레드는 끝나고 마지막 값이 남는다. 다시 연결하지 않는다: 버스 데몬이 다시 뜨는 것은 세션이 끝나는 것과 같다.

**포털**: `portal/`의 스레드 하나가 세션 버스에 백엔드를 내놓고 인터페이스마다 파일 하나다. 받은 것은 calloop 채널로 컴포지터에 가고, 답이 필요한 것은 요청에 실린 답 채널로 돌아온다. 화면 공유 고르기는 포털이 아니라 IPC(`choose-share`)로 온다.

## 셸 화면

### 표면 표

셸이 디스플레이에 쌓는 것은 `surfaces.rs`의 표 하나(`SURFACES`)다. 줄마다 자리(`SurfaceId`), perf 부분 이름, 차지 순위, 틱 순위가 있다. 그리기, 손가락, 틱, 움직이는 중인지가 이 표를 돌고, 자리마다 `match`로 각 화면의 메서드를 부른다. trait 객체가 아닌 것은 화면이 정해진 수이기 때문이다. 모달이 떠 있으면 모달, OSK, 커서만 참여한다.

| 자리 (앞에서 뒤) | 파일 |
| --- | --- |
| `Cursor`, `DragIcon`, `Osd`, `Switcher` | `cursor.rs`, `dnd.rs`, `osd.rs`, `switcher.rs` |
| `EdgeMode`, `Chooser`, `Capture`, `Picker` | `edge_mode.rs`, `chooser.rs`, `capture_mode.rs`, `picker.rs` |
| `FieldCandidates` | `candidates/` |
| `Join` | `control_center/join.rs` |
| `Overlay` | `layers.rs` |
| `TopBar` | `top_bar.rs`, `ssh_menu.rs` |
| `Panel` | `panel.rs`, `panel/`, `notify/`, `control_center/` |
| `Banner` | `notify/view.rs` |
| `Launch` | `launch.rs` |
| `Tour` | `tour.rs` |
| `MoveMap` | `moves.rs` |
| `Candidates` | `candidates/` |
| `Osk` | `osk/` |
| `InputPad` | `input_pad/` |
| `Modal` | `greeter.rs`, `lock/` |
| `Dock` | `dock/` |
| `Pip` | `pip/` |
| `DrawerHome` | `drawer/launcher.rs`, `home/at.rs` |
| `DrawerBar`, `Drawer` | `drawer/` |
| `Fullscreen` | `fullscreen.rs` |
| `Hints` | `dock/hints.rs` |
| `Top` | `layers.rs` |
| `Home` | `home/` |
| `Cover` | `empty.rs` |
| `Tiles` | `tiles.rs` |
| `Overview` | `overview/` |
| `Windows` | `render.rs`, `focus.rs`, `window_fades.rs` |
| `Bottom`, `Background`, `Wallpaper` | `layers.rs`, `wallpaper.rs` |

손가락을 먼저 받는 차례(차지 순위)는 `SURFACES`에 있고 그리기 순서와 조금 다르다: 배너는 패널 밑에 그리지만 손가락은 먼저 받는다. 입력판(`InputPad`)은 차지 순위가 없고 인식기 앞에서 손가락을 받는다.

### 화면에 디스플레이 알리기

- `Here`는 그 디스플레이의 이번 프레임이나 이벤트의 값이다(출력, 보기 사각형, `insets`, mm, 프레임 시각, 주·키보드·터치 디스플레이인지, 보이는 격자).
- `Cx`는 `Here`에 화면이 읽기만 하는 것(그 격자의 `Layout`, 설정, 루프)과 효과 목록을 더하고, `Draw`는 렌더러, 글자 캐시(`Paint`), 아이콘, 배율이다.
- `Subline::parts(here, f)`가 `Subline`을 그 디스플레이의 `Desk`, `Cx`, 화면들이 같이 쓰는 상태로 나눠 준다. 화면은 제 상태만 바꾸고 나머지는 `Fx`로 적으며, `parts`가 끝나면 `Subline`이 적힌 차례로 한다.
- `Scene`(`scene.rs`)은 디스플레이의 격자를 카메라로 본 모습(창의 자리, 오버뷰의 벌림, 칸 목록, 놓을 곳)이고 한 프레임에 `Desk.scene`(`Scenery`)으로 만든다.
- 화면들은 제 구조체의 `render`, `tick`, `animating`을 갖는다. 오버뷰·타일·홈·OSK·layer·잠금의 손가락은 손에 든 디스플레이의 `impl Subline`이다: 홈의 손가락은 셸의 입력란, 빈 칸 표지, 독, 앱 실행, 설정 쓰기에 닿아 `Cx`로 떼려면 효과가 여럿 든다.

### 패널

상단 바 밑에서 나오는 패널의 그릇은 `panel.rs`, 자리 계산은 `panel/place.rs`, 셸이 디스플레이마다의 패널에 닿는 곳(페이지가 읽는 것을 모으는 `with_panel`, 틱과 지켜보기, 키·휠)은 `panel/shell.rs`다.

- **페이지**(`PageId`)가 enum이라 `page_size`·`page_input`·`page_elements`가 페이지마다 나눈다. 그리기가 렌더러 제네릭이라 표에 함수로 두지 못한다. 페이지가 갖지 않은 세로 끌기는 그릇이 패널을 움직이고, 쓰지 않은 Esc는 패널을 닫는다.
- **보기 상태**(`NotesView`, `CcView` …)는 디스플레이마다의 `Panel`에 있어 두 디스플레이에 연 패널이 스크롤과 손가락을 따로 갖는다.
- **알림 센터의 탭**은 `panel/tabs.rs`의 표 `TABS`에 한 줄씩(페이지, IPC 이름, 제목, 끄는 설정) 있다. 탭을 더하는 것은 표의 한 줄, `PageId` 하나, 나눠 보내기의 분기 하나다. 페이지 모듈은 순수한 `layout`과 입력·그리기로 나뉜다.
- **진행 중 띠**(`panel/ongoing.rs`)의 손가락은 닿은 줄을 무엇인지(`Spot`)로 쥐어, 그 사이 줄이 끝나거나 차례가 바뀌어도 다른 줄을 누르지 않는다. 키보드로 고른 알림도 자리가 아니라 무엇인지(`Chosen`)로 둔다.
- **알림**의 규칙은 `Notes`·`NotesView`의 메서드다. 진행률 알림은 목록과 따로 `Notes.ongoing`에 들어 제자리에서 바뀐다.
- **control center**의 타일은 `control_center/tiles.rs`의 표 `TILES`, 머리줄 단추·슬라이더·전원 메뉴는 `items.rs`의 표다. 타일의 이름과 차례는 `subline_config::ControlTile`이라 설정 앱도 그것을 `match`한다. 핫스팟 비밀번호는 `Passphrase` 형이라 로그에 나오지 않는다.
- **클립보드 기록**은 `Subline.clipboard`(메모리에만)가 들고, `new_selection` 다음 idle에서 제 스레드로 글을 읽는다. 셸이 쥔 선택(`field::ShellSelection`)은 기록에 들지 않는다.
- **특수문자와 이모지**(`symbols.rs`, `panel/symbols.rs`)는 패널이 열릴 때 표를 읽고, 한 프레임에 새로 그리는 글자 수를 `Paint::faced`로 제한한다. 다 닫히면 글리프 캐시를 버린다.

### 셸 키트

- **움직임**(`subline-motion`): `Motion`, `Slide`(`aim`은 속도를 이어 목표를 바꾼다), `Scroller`(1:1 끌기, 고무줄, 던지기, 휠), `Reveal`(0 숨음 ~ 1 다 나옴), `Camera`. 화면들의 스크롤되는 목록은 모두 `Scroller`다. 공통 상호작용의 규칙은 [공통 상호작용](design/interaction.md)에 있다.
- **손가락**(`touch.rs`): `TouchTrack`, 잡은 손가락과 그것이 무엇 위인지 `Claim<T>`, `LongPress`. 손맛 값은 부르는 쪽이 넘긴다: 키트는 코드만 하나로 했고 값은 하나로 하지 않았다.
- **치수**: 간격(`SPACE_*`), 줄 높이(`ROW`, `ROW_TALL`), 끝을 넘는 몫(`GIVE` …), 길게 누르는 시간은 `subline-desktop`의 `theme.rs`다. 화면 파일은 제 `PAD`를 두지 않는다. 부품 안의 치수와 mm로 정한 크기는 그대로다.
- **색과 부품**: 색은 `look::pal()`, 묶음이 정하는 부품은 `parts/`(부품마다 파일 하나), 유리 판은 `glass/`(GPU에서 뒤를 흐리게 다시 그리고, pixman은 칠을 그대로 둔다)다.
- **그리기 도우미**는 `draw.rs`, 구워 텍스처로 보이는 것은 `bake.rs`, 글자는 `text/`다.
- **프로세스 전역**: 움직임 줄이기의 빠르기(`set_pace`)와 감쇠(`set_damping`)는 모든 스프링이 같은 값을 읽는다. 정해 두고 쓰는 값이라 인자로 넘기면 부르는 곳만 길어진다. 그 값을 바꾸는 시험은 제 시험 파일이라 다른 시험과 한 프로세스에서 돌지 않는다.

### 굽기

- **글자와 모양**은 `Paint`가 내용으로 들고 있다. 크기가 계속 바뀌는 큰 둥근 판은 작은 모양에서 자른 두 끝과 단색 가운데라 크기마다 래스터하지 않는다. 상단 바와 시스템 탭의 그림은 SVG로 만들어 상태와 배율마다 한 번 래스터한다.
- **홈**은 디스플레이마다 텍스처 둘이다. 띠 텍스처에 층을 가리는 차례대로 한 번씩 굽고, 스크롤과 키보드는 옮기고 자르기만 한다. 흐려지는 자리는 화면 크기의 텍스처 하나를 흐리게 그린다: 층을 따로 흐리면 겹친 곳이 달라진다. 다시 굽는 것은 보이는 내용이 바뀔 때뿐이다.
- **화상 키보드**는 판 크기의 텍스처 둘(몸통, 글자)이다. 눌린 키는 그 사이에 그려져서 하나로 구울 수 없다. 내려가 있는 동안 모든 층의 글자를 조금씩 미리 래스터한다.
- **빈 칸 표지와 배경**은 텍스처 하나씩이다. 배경 그림은 렌더 밖의 스레드에서 읽고 화면 크기에 한 번 맞춘다.
- `Baked`는 만들어질 때 종류로 `mem::Counted`를 쥐어, `subline msg mem`이 캐시를 돌지 않고 종류마다 수와 바이트를 안다.

## 설정 앱

```mermaid
graph TB
  main["main.rs"] --> window["window.rs 사이드바·검색·페이지 스택"]
  window --> search["search.rs"]
  window --> pages["pages.rs 페이지 표 PAGES"]
  pages -->|knobs::page| knobs["knobs.rs 설정 하나 → 줄"]
  knobs --> rules["rules.rs 다른 설정을 따르는 줄"]
  pages -->|build| custom["페이지 모듈"]
  pages -->|build| system["system.rs 시스템 버스 페이지"]
  custom & system --> widgets["widgets.rs·ui.rs"]
  knobs & custom --> file["file.rs config.toml 큐·감시"]
  system --> bus["bus.rs zbus"]
  custom --> ipcs["ipc.rs → subline-ipc"]
  file --> config["subline-config"]
```

- **페이지**: `PAGES`는 사이드바 차례이고 항목마다 묶음(`Section`)과 `build` 함수가 있다. 한 묶음의 페이지는 이어져 있다(시험). 설정 줄만 있는 페이지는 `knobs::page`다. 위젯 없이 계산할 수 있는 부분(엣지 구역의 히트, 디스플레이 배치)은 함수로 두어 시험이 부른다.
- **설정 줄**: `knobs::row`가 종류마다 `Control` 하나를 만들고 쓰기·기본값으로·파일 따르기를 한 번만 한다. 손맛 값은 `pages::FOLDED`의 접힌 줄에 들고, 줄이 흐려지거나 숨는 규칙은 모두 `rules.rs`에 있다.
- **시스템 페이지**는 `system::page`로 만든다: "버스 없음" 자리, 한 번에 하나만 도는 watch, 보이는 동안의 주기 타이머를 거기서 맡는다. 사용자가 바꾸는 위젯은 읽기를 다 한 뒤 `fill()` 안에서 한 번에 채운다.
- **모델**: GTK 없이 계산하는 부분은 페이지 옆 하위 모듈에 시험과 함께 있다(`displays/model.rs`, `wifi/nm.rs` …).
- **이름**: 핸들러에 넘기는 페이지는 `this`, 채우는 동안의 표시는 `filling`, 읽고 보이기는 `refresh`, 보이기만은 `render`다. 실패는 `Ui::report`가 알린다.
- **쓰기**는 `file.rs`이고 쓴 뒤 IPC `SettingsWritten`으로 알린다.

## 시험

시험의 층과 도구는 [시험과 검증](testing.md)에 있다.

## 용어

같은 낱말이 둘 이상의 뜻으로 쓰이는 것이 코드를 읽기 어렵게 하는 가장 큰 이유다. 새 이름도 이 표를 따른다. 창의 위계는 **격자(Grid) > 칸(Cell) > 타일(Tile)**이고, 따로 **홈**이 있다.

| 뜻 | 쓸 이름 |
| --- | --- |
| 번호 붙은 격자 | **Grid** (`Grids`) |
| 격자의 칸 | **Cell** (IPC `cells`, 바인딩 `cell:x,y`, 설정 `[grid]`). 워크스페이스라고 부르지 않는다 |
| 칸의 자리 | **CellAt**: 가운데 칸에서의 열(x, 오른쪽이 +)과 줄(y, 위가 +). `subline_layout::cell_at`, 칸의 차례(index)와 오가는 것은 `CellAt::of`와 `index` |
| 지금 보고 있는 칸 | **current cell**, 지금 칸 (`current_cell`, `go_to_cell`) |
| 칸을 나눠 가진 자리 하나 | **Tile** (`Window`나 `Coming`). 창을 말할 때만 window. 배치 모델의 `windows()`는 타일을 뜻한다 |
| 열린 앱의 창이 올 타일 | **Coming**, 그 위의 그림은 card |
| 칸의 타일 위에 띄운 창 | **띄운 창**, floating window (`toggle-floating`, `floating-terminal`) |
| 격자 안의 배치 모델 | **Layout** (`Layout<W>`, `TileLayout`). 창을 다시 놓기는 `relayout` |
| 격자들의 배치를 적은 문서 | **Arrangement**, 배치 문서 (`ArrangedGrid`, `ArrangedCell`, `ArrangedWindow`; 요청 `layout`, `arrange`). 배치 모델이 칸에 사각형을 주는 `Layout::arrange`와 다른 것이다 |
| 칸 하나의 타일을 나눈 것 | **Tiling** (`Tiling<W>`). 나누는 방식에 따라 다른 것(사각형, 경계, 더하고 빼기, 몫, 변에 놓을 자리)은 이것이 답한다 |
| 칸이 타일을 나누는 방식 | **나눔 방식**, tile mode (`TileMode`: `bsp`, `main`; 설정 `tiles.mode`, 동작 `cycle-tile-mode`). 격자 전체의 배치(Layout)와 다른 것이다 |
| 제 몫을 지키는 타일, 남은 곳을 고르게 나누는 타일들 | **주 타일**(main tile), **나머지**(rest) |
| 타일 사이의 선 | **경계**, seam (`Seam`). 끌어서 몫을 바꾸는 것(`Split`)과 들기만 하는 것(`Fixed`) |
| 타일 사이와 가장자리에 비워 두는 곳 | **틈**, gap (`Gaps`: `tile`, `edge`; 설정 `tiles.gap_mm`, `tiles.edge_gap_mm`). 오버뷰의 칸 사이 간격(`overview.gap`)과 다른 것이다 |
| 타일이 칸에서 차지한 몫, 틈을 들이기 전 | **part** (`tile_parts`, `part_at`). 화면에 놓인 자리는 `tile_rects` |
| 들린 타일이 놓일 자리 | **Landing**. 손가락 아래의 타일과 구역(`Zone`)에서 `Layout::landing`이 만든다 |
| 셸의 보기 상태 | **View** (`Cell`, `Overview`, `Home`). 평소의 보기는 "칸 화면"(cell view) |
| 오버뷰에서 격자 전체를 보는 단계 | **whole**, 한눈에 보기 |
| 화면 하나(모니터, 패널) | **Display**, 백엔드가 아는 커넥터는 **Head**, Smithay의 것은 `Output` |
| 디스플레이 하나의 셸 상태 | **Desk** |
| 디스플레이를 말하지 않는 코드가 읽는 디스플레이 | **손에 든 디스플레이** (`Displays.at`) |
| 주 디스플레이 | **main**. 가속도계를 따라 도는 것은 내장 패널(`builtin`)뿐이다 |
| 보이는 사각형, 창이 놓이는 사각형 | **Viewport**, **work area** (`insets()`를 뺀 것) |
| 보기가 쉬는 자리 | **rest**. `settled`는 움직임이 멎었는지만 뜻한다 |
| 셸 화면이 가져간 손가락 | **claim** |
| 디스플레이 위의 셸 띠 | **TopBar**, 상단 바. 맨 `bar`는 그림 속 막대다 |
| 홈의 스크롤되는 부분과 앱 하나의 자리 | **Sheet**, **Slot**. 앱 말고 찾은 것은 **Found** |
| 패널이 보이는 것, 알림 센터의 탭 | **page**, **tab**. 탭이 보이는 것은 page다 |
| 상단 바 밑에서 내려오는 판(알림 센터, control center, 클립보드 기록) | **Panel**, 그 안의 화면은 **Page** (`PageId`). 알림 센터는 페이지를 탭으로 든 Panel이다 |
| control center의 타일 | **Tile** (`ControlTile`). 격자의 타일과 다른 것이다 |
| 타일을 길게 눌러 여는 것, 그 안의 `−` 값 `+` 줄 | **Detail**, **걸음 줄** |
| 인식기의 제스처가 셸에서 움직이는 것 | **Gestures**. 앱의 끌어 놓기는 **dnd** |
| 네 엣지를 셋씩 나눈 열두 칸 | **edge zone**, 엣지 구역 (이름은 `top.left`처럼 엣지 다음에 자리) |
| 엣지 구역이 하는 일 | **edge action**. 단계가 있어 `Action`과 다르다 |
| 엣지에서 끄는 거리의 단과 판정 | **ladder**, 사다리. 그림이 따르는 값은 **depth** |
| 키·제스처에 묶인 것 | **Bound** |
| 키의 소유자, 키보드 포커스의 소유자 | **TextOwner**, **KeyboardOwner** |
| 물리 터치패드의 제스처 | **PadGestures**, 인식은 **Touchpad** |
| 터치패드 가장자리에서 스크롤이 이어지는 것 | **edge continue**. libinput의 가장자리 스크롤과 다르다 |
| 터치 디스플레이를 키보드와 터치패드로 | **input pad**, 입력판, 그 터치패드는 **Trackpad** |
| 화상 키보드의 배열 묶음, 파일 형식, 페이지, 보이는 키 | **style**, **shape**, **page**, **layer** |
| 한 언어의 화상 키보드 글자 자리 | **board**, 판 (`crates/osk-layout/languages/`) |
| `keyboard.languages`의 한 항목, 키를 글자로 바꾸는 방식 | **source**, 입력 언어. **method**, 조합 방식 |
| 고를 글을 늘어놓은 것 | **candidates**, 후보. 커서 옆의 것은 **list**, 화상 키보드 위의 한 줄은 **strip** |
| 그리터와 잠금 | **modal** |
| 잠금 자리를 채운 것, 풀기, 모양, 그리는 조각 | **Holder**, **Unlock**, **style**, **Item** |
| 화면·잠금·잠을 정하는 것 | **policy**, 컴포지터 쪽은 **Power** |
| 셸 전체의 색과 부품 모양 | **Look**, 모양 묶음 |
| 화면에 보이는 색 | **grade**, 가는 것은 **fade**, 행렬의 자리는 **path**, 곡선은 **curve**. 셸의 강조색은 accent |
| 앞으로 나올 권리 없이 창을 부른 것 | **attention**, 주의 요청 |
| 닫힌 창의 마지막 모습, 나타나는 창 | **ghost**, **appearing** |
| 그려진 사각형에서 놓인 사각형으로 옮겨 감 | **morph**. 회전은 **turn** |
| 창 하나가 디스플레이 전체를 덮음 | **fullscreen** |
| 격자 밖 구석에 떠 있는 창 | **pip**, 화면 속 화면 |
| 창 하나를 격자 밖에 담아 두는 자리 | **drawer**, 서랍. 열기·닫기와 넣기·꺼내기는 다른 말이다 |
| 셸 위에서 해 보는 안내 | **tour**(셸 안), **tutorial**(단계와 진행, 밖에서 보이는 이름) |
| 바이너리를 같은 프로세스에서 다시 exec함 | **restart**, 딸린 프로세스는 **helper**. 넘기는 소켓은 **kept**, 받은 쪽에서는 **passed** |
| 시스템 값의 영역과 보는 쪽 | **provider**, **Consumer** |
| 셸이 찍는 사진, 클라이언트가 청하는 복사 | **shot**, **capture**. 찍은 것이 무엇을 담는지는 **Rendition** |
| 화면 공유를 고르는 판, 색을 고르는 판, 찍을 것을 고르는 덮개 | **chooser**, **picker**, **capture mode** |

## 참고 컴포지터와 견줌

참고한 컴포지터(niri, cosmic-comp, pinnacle, Smithay의 anvil)와 견준 요지다([참고한 프로젝트](../NOTICE.md)).

- **상태 나누기**: niri와 pinnacle도 `State { backend, 상태 }`다.
- **디스플레이별 상태**: 참고 컴포지터는 모두 "어느 디스플레이"를 인자로 받는다(niri의 `Layout → Monitor → Workspace` 트리, cosmic의 출력마다 `WorkspaceSet`, pinnacle의 출력 user data). subline은 `Desk`를 제 `Display`에 두고, 손에 든 디스플레이만 숨은 인자로 남았다.
- **격자의 소유**: 뽑을 때 옮기고 다시 꽂으면 돌려주는 것은 niri도 같지만, niri는 소유 트리로, subline은 번호마다의 저장소와 EDID로 한다. 한 `Space`에 디스플레이마다 떨어진 보기 자리를 두는 것은 참고 컴포지터에 없다.
- **셸 위젯**: niri의 UI 조각처럼 화면마다 제 구조체가 `render`와 진행을 메서드로 갖는다. 공통 trait은 두지 않는다.
- **다시 그리기**: niri처럼 "이 출력을 지금 다시 그린다"는 판단은 백엔드가 아니라 공통 코드가 한다.
- **시험**: niri와 pinnacle은 서버와 클라이언트를 한 프로세스에서 돌리고 시계를 손으로 움직인다. subline은 진짜 프로세스를 IPC로 조작해 IPC까지 시험하고, 모델의 규칙은 디버그 빌드의 확인과 무작위 시험으로 본다.

## 하지 않는 것

다시 제안하기 전에 이유를 본다.

- **키 경로를 단계 배열로**: 순서를 데이터로 바꾸면 해석기를 읽어야 한다. 이름 붙은 함수를 차례로 부르는 것이 더 읽힌다.
- **포인터의 셸 누름(`press_on_shell`)을 `claims`로 판정하기**: `claims`는 터치를 잡는 부수 효과와 섞여 있어 판정과 잡기를 먼저 분리해야 한다. 둘이 어긋난 사례는 없다.
- **렌더러의 갈래(GLES, pixman) 합치기**: 렌더러 타입이 달라 매크로나 trait 객체가 든다.
- **칸 화면의 `drag`를 `Swipe`에 넣기**: `drag`를 읽는 곳이 많아 짧은 판정이 길어진다.
- **OSK의 `manual`·`dismissed`를 enum으로**: 네 조합이 다 뜻이 있다. 손으로 부른 동안에도 쓸어 내린 기억이 남아, 잠금이 손으로 부른 것을 풀 때 쓰인다.
- **선택지 라벨을 설정 표로**: 사용자에게 보이는 글이 설정 크레이트로 간다. 빠짐은 시험이 잡는다.
- **`same_combo` 둘을 하나로**: 컴포지터는 keysym으로, config는 글로 견준다. config에는 xkb가 없다.
- **패널 쪽 누름(미디어, 달력, 클립보드)을 공용 타입으로**: 셋이 움직임을 다르게 판단한다. 묶어도 두 필드뿐이다.
- **크레이트의 `pub` 표면 좁히기**: 넓은 표면이 개발을 늦추지 않고, 다른 플랫폼이 쓸 grid·geom·motion은 일부러 넓다.
- **`scene()` 위의 대리 메서드 걷기**: 저마다 디스플레이가 없을 때의 기본값을 쥐고 있어, 걷으면 그 기본값이 퍼진다.
- **셸 화면의 모델을 크레이트로**: 다른 플랫폼은 제 셸 화면을 갖고, 빼면 Smithay 타입과 오가는 변환만 는다.
- **창 색인**: 커밋마다 한 번 훑는 비용이 작아 색인과 그것을 맞출 규칙이 값을 못 한다.
- **움직임의 전역을 인자로**: [셸 키트](#셸-키트)의 프로세스 전역을 본다.
- **그리기 도구(`Painter`)**: 프레임 비용은 그리기 호출보다 배치를 다시 계산하는 데 있었다.

## 늘릴 때의 규칙

`impl Subline`이 파일마다 붙어, 새 기능이 그 위에 필드와 메서드를 얹기만 하면 만능 구조체가 된다. 새 기능은 다음을 지킨다.

1. **제 모듈, 제 상태**: 기능 하나는 제 파일이나 디렉터리에 제 구조체(`power::Power`, `lock::Lock`, `dnd::AppDrag`, `color::Color`)를 두고, `Subline`에는 그 필드 하나만 더한다. 다른 기능의 필드를 직접 고치지 않는다.
2. **결정과 효과를 나눈다**: 상태 기계는 시각과 이벤트를 받아 다음 상태와 효과 목록을 돌려주는 순수 코드로 두고, 효과는 한 곳에서 한다. Smithay에 기대지 않는 것은 크레이트로 뺀다.
3. **입력은 장치 종류마다**: `process_input_event`는 나눠 보내기만 한다.
4. **바깥 서비스는 제공 층으로**: 스레드와 스냅숏·명령으로만 만나고, 컴포지터 스레드에서 D-Bus를 기다리지 않는다.
5. **포털은 인터페이스마다**: `portal/` 아래 따로 두고 채널로 주고받는다.
6. **목록은 표로**: 타일, 탭, 표면, 동작은 번호 `match`가 아니라 표로 둔다. 하나를 더하는 것이 표에 한 줄 더하는 일이 되게 한다.
7. **스타일은 데이터로**: 모양을 고르는 것은 같은 모델을 여러 그리기가 읽게 하고, 사용자 정의는 데이터(TOML)나 바깥 클라이언트로 받는다.
8. **크기를 본다**: 파일이 1200줄, 함수가 150줄을 넘으면 나눌 자리를 먼저 찾는다. `Subline`에 필드를 더하면 이 문서의 상태 모델을 본다.
