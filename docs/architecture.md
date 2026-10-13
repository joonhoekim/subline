# 코드 구조

[← 설계 문서](design.md)

설계 문서가 "무엇을 하는가"라면 이 문서는 "코드가 어떻게 나뉘어 있는가"다. 처음 읽는 사람과 에이전트가 어디를 열어야 하는지 알게 하는 지도이고, 2026-10-13의 코드 점검에서 찾은 구조 문제와 고칠 순서를 함께 적는다. 고칠 순서는 \[잠정\]이다.

## 크레이트

```mermaid
graph LR
  compositor["subline<br/>(compositor, 20k줄)"]
  settings["subline-settings<br/>(GTK4 설정 앱, 9.1k줄)"]
  config["subline-config<br/>설정 표·displays.toml·배치 계산<br/>경로·원자적 쓰기·감시(file)"]
  ipc["subline-ipc<br/>요청·응답·이벤트, 클라이언트"]
  gesture["subline-gesture<br/>터치 인식기, 스프링"]
  osk["subline-osk-layout<br/>OSK 배열·히트"]
  hangul["subline-hangul<br/>두벌식 오토마타"]
  voice["subline-voice<br/>TTS (따로 진행 중)"]
  sysinfo["subline-sysinfo<br/>/proc·sysfs 읽기: CPU·메모리·디스크·네트워크<br/>온도·배터리·밝기·GPU"]
  compositor --> config & ipc & gesture & osk & hangul & sysinfo
  settings --> config & ipc & sysinfo
```

Smithay에 기대지 않는 크레이트(config, ipc, gesture, osk-layout, hangul, sysinfo)는 백엔드 없이 시험한다. sysinfo는 읽을 뿌리(기본 "/")를 받아 시험에서는 가짜 파일 나무를 읽는다. 컴포지터 안에도 순수한 코드가 꽤 있다(EDID 읽기, `Rotation`, `.desktop` 읽기, 디스플레이 목표 계산). 이것들은 순수 크레이트로 옮길 후보다(아래 1단계).

## 컴포지터의 층

컴포지터의 거의 모든 코드는 하나의 상태 `Subline`(`state.rs`)에 `impl Subline`을 파일마다 나눠 붙인 모양이다. 파일은 모듈이지만 상태는 하나라서, 실제 경계는 "어느 필드를 읽고 쓰는가"다. 아래 층은 그 기준으로 그렸다. 이벤트 루프가 들고 있는 것은 그 바깥의 `State { backend, sub }`다(3·4단계, 2026-10-13). 루프의 콜백은 `&mut State`를 받아 `state.backend.render(&mut state.sub, output)`처럼 둘을 나눠 쓰고, `State`가 `Subline`으로 deref되어 나머지 코드는 그대로 `&mut Subline`을 받는다 \[잠정\]. Wayland 디스패치는 `Subline`만 받으므로 백엔드가 필요한 요청(dmabuf 가져오기, wlr-output-management 적용)은 `insert_idle`로 디스패치가 끝난 뒤에 한다.

```mermaid
graph TB
  subgraph 백엔드
    backend["backend.rs<br/>enum Backend { Udev, Winit, Headless }·BackendCaps·make_output"]
    udev["udev/<br/>mod: 세션·libinput·이벤트<br/>connectors: 훑기·핫플러그·EDID<br/>render: 출력마다 그리기·pageflip"]
    headless[headless.rs<br/>pixman 그림·흉내 vblank]
    winit[winit.rs]
  end
  subgraph 입력
    input[input.rs<br/>키·포인터·터치 정규화]
    kfocus[keyboard_focus.rs<br/>키보드 주인·포인터 다시 계산]
    gesture[gesture.rs<br/>인식기 출력 → 셸 동작]
    action[action.rs<br/>바인딩 → 동작]
  end
  subgraph 모델
    ribbon["layout.rs·bsp.rs<br/>배치 모델(순수)"]
    displays[displays.rs<br/>디스플레이·Desk·격자 정리·손에 든 디스플레이]
    grids[grids.rs<br/>번호마다 격자: Layout·속한 곳·원래 곳]
    outputs[outputs.rs<br/>머리·목표·displays.toml]
    transform[transform.rs<br/>회전·뒤집기 이름 바꾸기]
    session[session.rs<br/>배치 저장·복원]
    settingsrs[settings.rs<br/>config.toml 감시·적용]
    devices[input.rs<br/>libinput 장치 설정]
    invariants[invariants.rs<br/>드러나지 않은 규칙 확인(디버그)]
  end
  subgraph 배치
    state[state.rs<br/>relayout·layout_here·insets·work_area]
  end
  subgraph 셸 화면
    surfaces["surfaces.rs<br/>표면 표: 그리기·차지·틱 순서<br/>Here·Cx·Draw·Fx·Parts<br/>Memo(프레임마다 레이아웃)"]
    shell["shell.rs<br/>보기 상태(홈·리본·오버뷰)"]
    home[home.rs] & overview["overview.rs<br/>Scene: 카메라로 본 격자"] & dock[dock.rs] & strip[strip.rs]
    panel["panel.rs<br/>패널 그릇·페이지·탭<br/>panel/monitor·media"]
    notify["notify/<br/>server·model·view·touch·image"] & cc["control_center/<br/>model·view·touch"] & osk[osk.rs] & tiles[tiles.rs] & empty[empty.rs] & greeter[greeter.rs] & lock["lock.rs<br/>잠금(모달)"] & layers["layers.rs<br/>layer 표면"]
  end
  subgraph 그리기
    render[render.rs<br/>장면 조립·Camera]
    frame[frame.rs<br/>출력마다 다시 그리기 상태·단계·콜백·presentation]
    text[text.rs<br/>Paint 캐시]
    icons[icons.rs]
    turn[turn.rs]
    shaderrs["shader.rs<br/>화면 셰이더: 오프스크린 → 사용자 셰이더"]
    bake[bake.rs<br/>한 번 굽고 텍스처로]
    draw[draw.rs<br/>자르기·채우기·가운데 글자·알약·닫기 단추·앱 표시]
    capture[capture.rs<br/>클라이언트의 화면 복사]
  end
  subgraph 공통
    theme[theme.rs<br/>색·글꼴·반지름·시간·고무줄]
    time[time.rs<br/>시계·날짜]
    kit["motion.rs·touch.rs<br/>셸 키트: Slide·Scroller·Reveal<br/>TouchTrack·LongPress"]
  end
  subgraph 프로토콜
    protocols["protocols/<br/>mod: 전역 만들기·Protocols·GLOBALS<br/>compositor·xdg_shell·seat·dmabuf·activation<br/>fractional_scale·idle_inhibit·idle_notify·text_input<br/>xdg_decoration·xdg_foreign·cursor_shape·data_control<br/>foreign_toplevel·screencopy·image_copy_capture<br/>layer_shell·session_lock"]
    om[protocols/output_management.rs]
  end
  subgraph 바깥
    ipcrs[ipc.rs·msg.rs]
    providers["providers/<br/>영역마다 스냅숏, 보는 쪽 수로 주기<br/>control·sampler·media 스레드"]
    picture[picture.rs<br/>그림 읽기·줄이기]
    accent[accent.rs<br/>강조색 → gsettings]
    shot[screenshot.rs]
    sessionenv["session_env.rs·xwayland.rs·terminal.rs<br/>세션 환경(직접·uwsm·끔)·X11·터미널 고르기"]
  end
  udev & headless & winit --> input --> gesture --> shell
  input --> action --> shell
  input & state --> kfocus
  udev & headless --> outputs --> displays
  gesture --> surfaces
  input -->|휠·키| panel
  panel -->|PanelPage| notify & cc
  shell --> state
  displays --> grids --> ribbon
  displays --> state
  state --> grids
  render --> surfaces
  surfaces --> home & overview & dock & strip & panel & notify & osk & tiles & empty & greeter & lock & layers
  frame -->|render·capture_turn·screenshot·capture| backend
  frame --> capture
  backend --> udev & headless & winit
  udev & headless & winit --> render
  home & overview & dock & strip & notify & cc & osk & tiles & empty -.-> theme
  home & overview & dock & panel & notify & cc & osk & tiles & empty & greeter -.-> kit
  ipcrs --> action & outputs
  om --> outputs
  protocols -->|새 창·커밋| state
  protocols -.->|text_input| osk
  providers --> cc & strip & panel
  notify -.-> picture
  providers -.-> picture
```

### 상태 모델

```mermaid
classDiagram
  class Subline {
    grids : Grids
    home, osk, notes, cc, icons, paint ... : 전역 셸
    recognizer, drag, edge, shell_touch, top_zone ... : 전역 입력
    greeter, lock : 모달 (modal()이 하나로 본다)
    window_focus, layer_focus : 키보드 주인을 정할 재료
    protocols : Protocols
    settings, session, outputs
  }
  class Protocols {
    compositor, xdg_shell, shm, seat, data_device
    activation, dmabuf, output_management ...
  }
  class Grids {
    slots : Vec~GridSlot~ — 번호마다
    remembered : 디스플레이(EDID)마다 마지막에 보이던 격자 번호
  }
  class GridSlot {
    layout : Layout~Window~
    owner : Option~Output~ — 지금 속한 디스플레이
    home : Option~String~ — 원래 디스플레이 EDID, 없으면 격자가 없는 번호
  }
  class Displays {
    list : Vec~Display~
    at : Option~Output~ — 손에 든 디스플레이
    spare : Box~Desk~ — 디스플레이가 하나도 없을 때의 셸
    unplugged_grid : 디스플레이가 하나도 없을 때 보이는 격자 번호
    mirrors : Vec~Mirror~
  }
  class Display {
    output — 디스플레이는 이것으로 찾는다
    grid : 보이는 격자 번호
    desk : Box~Desk~ — 제 셸, 늘 여기에
  }
  class Desk {
    shell : Shell — 보기·whole·독·패널
    camera, overview, motion, last_rest, cells, grid_cells
    highlight, tiles, dock, strip, empty, wallpaper, home_baked
  }
  Subline --> Protocols
  Subline --> Grids
  Grids --> GridSlot
  Subline --> Displays
  Displays --> Display
  Display --> Desk
  Display ..> GridSlot : 번호로
```

- **디스플레이의 셸**: 디스플레이 하나의 셸 상태는 모두 `Desk` 한 구조체이고(3단계) 늘 제 `Display.desk`에 있다(5단계, 2026-10-13. 전에는 다룰 디스플레이의 것을 `Subline.desk`에 바꿔 끼웠다). 디스플레이가 하나도 없는 동안의 셸은 `Displays.spare`이고 처음 꽂히는 디스플레이가 가져가며, 마지막 디스플레이가 빠지면 그것의 셸이 다시 `spare`가 된다. 디스플레이는 출력으로 찾는다(`Displays::index`·`get`, 차례로 돌 때는 `outputs()`, 모든 셸은 `desks()`·`desks_mut()`).
- **화면에 디스플레이 알리기** \[잠정\]: 셸 화면은 자기가 그려지는(손가락을 받는) 디스플레이를 인자로 받는다(5단계, 2026-10-13). `Here`는 그 디스플레이의 이번 프레임이나 이벤트의 값이다: 출력, 번호, 보기 사각형, `insets`, mm, 프레임 시각, 주·키보드·터치·OSK 디스플레이인지, 보이는 격자 번호(`Subline::here(i)`가 프레임마다 디스플레이마다 한 번 만든다). `Cx`는 Here에 화면이 읽기만 하는 것(그 격자의 `Layout`, 설정, 인식기 설정, 이벤트 루프)과 레이아웃 도장, 효과 목록을 더한다. `Draw`는 렌더러, 글자 캐시(`Paint`), 아이콘, 배율이다. `Subline::parts(here, f)`가 `Subline`을 디스플레이의 `Desk`, `Cx`, 화면들이 같이 쓰는 상태(글자 캐시, 아이콘, 시스템 값, 홈, 알림, OSD, 표시기, 그리터)로 갈라 `f`에 준다. 화면은 제 상태만 바꾸고 나머지는 `Cx::fx`에 적는다(`Fx`: 다시 그리기, 진동, 독 보이기, 앱 실행, 자리에 앱 열기, 창으로 가기, 독 고정, 깨우기, 알림 동작·지우기, 스크린샷, 설정 앱, 설정 쓰기, 키보드 타일, 회전 잠금, 음량 소리, 화상 키보드 올리기). `parts`가 끝나면 Subline이 적힌 차례로 한다: 손가락의 디스플레이는 이미 손에 들려 있어 그대로 하고(창으로 가기처럼 키보드를 다른 디스플레이로 옮기는 효과가 있다), 틱이나 길게 누르기처럼 다른 디스플레이에서 온 것만 그 디스플레이를 잠깐 손에 들고 한다. 화면 안에서 다시 그리기를 적으면 `Cx.stamp`가 바로 올라가 같은 호출 안의 프레임마다 레이아웃이 새로 계산된다(전과 같다). 디스플레이의 격자를 카메라로 본 모습(창이 그려지는 자리, 오버뷰의 벌림, 전체 격자의 줌과 밀기, 워크스페이스 목록과 격자 단추, 타일과 빈 칸의 자리, 끌어 놓을 곳)은 `Scene`(`overview.rs`)이고 Here와 그 디스플레이 `Desk`의 카메라·움직임·칸·오버뷰로 만든다. 그리기(`output_elements` → `render_elements(here)` → `surfaces_elements(here)`)와 셸 시계(`displays_tick` → `display_tick(here)`, `display_animating(i)`)는 디스플레이를 차례로 돌며 Here를 넘기고 손에 든 디스플레이를 바꾸지 않는다. 그래서 디스플레이마다 움직이는 중인지를 감춰 두던 것(`Desk.animating`)도 없어졌다.
- **손에 든 디스플레이** \[잠정\]: 디스플레이를 말하지 않는 코드는 `Displays.at`이 가리키는 디스플레이의 것을 `desk()`·`desk_mut()`·`layout()`·`viewport()`·`insets()`·`mm()`로 읽는다: 보기 상태 바꾸기(`shell.rs`), 제스처(`gesture.rs`), 배치(`relayout`·`layout_here`), 격자 정리, 동작과 IPC, 오버뷰·타일·홈·OSK·layer·잠금의 손가락. 입력은 먼저 `focus_display`로 손가락이 닿은 디스플레이를 키보드 디스플레이로 만들고, 그 밖에서 손에 든 디스플레이는 늘 키보드 디스플레이다. 손가락이 하나라도 닿아 있는 동안(`touching()`)은 포인터도 다른 손가락도 손에 든 디스플레이를 옮기지 않는다: 손가락의 좌표가 손에 든 디스플레이의 점이기 때문이다. 표면 표의 차지는 손에 든 디스플레이의 Here를 화면에 넘기고, 취소(`Cancel`)는 첫 화면에서 멈추지 않고 손가락을 쥔 모든 화면에 간다. 모달(잠금)이 오기 전에 `touch_cancel_all`이 그 취소를 흘려 보낸다. `with_display(출력, f)`·`with_display_at(i, f)`는 바꿔 끼우기 없이 이 이름만 잠깐 옮기고, 쓰는 곳은 배치(`relayout`·`reposition`이 디스플레이마다 `layout_here`, 새 격자에 `home_gives_way`), 격자 정리(`take_grid`), 설정 적용과 디스플레이 추가 때의 `shell_changed`, 효과 하기뿐이다.
- **프로토콜**: Smithay의 핸들러는 `protocols/`에 프로토콜마다 파일 하나다. `Protocols::new`가 시작할 때 전역을 모두 만들고(dmabuf 전역만 가져올 수 있는 백엔드, 곧 udev가 만든다) Smithay가 두는 상태를 `Subline.protocols`에 둔다. 핸들러의 `*_state()`는 그 필드를 돌려준다. 시트(`Subline.seat`)와 text-input의 모델(`Subline.text_inputs`)은 셸과 입력이 늘 쓰므로 바깥에 있다. 6단계에서 데스크톱 도구가 찾는 전역을 더했다(목록과 메모는 [프로토콜](design/protocols.md)). Smithay에 없는 wlr-screencopy·wlr-foreign-toplevel-management, Smithay의 것이 Smithay의 text-input에 묶인 input-method-v2와, Smithay의 것이 루프 상태를 디스패치 상태로 요구하는 ext-idle-notify(`State`가 아니라 `Subline`이 디스패치 상태다)는 여기서 쓴 디스패치(`Dispatch2`)다. 내놓는 전역의 이름은 `GLOBALS`에 적고 IPC `version`이 돌려주며, 시험이 레지스트리와 맞춰 본다. layer-shell, session-lock은 여기에 파일을 더한다(6단계).
- **layer 표면** \[잠정\]: 디스플레이마다의 저장은 Smithay의 `layer_map_for_output`(출력의 user data)이고 subline은 따로 들고 있지 않다. 공간에서의 자리는 그 디스플레이 보기의 구석 + 지도의 자리이고, 스트립이 보이는 동안 위 변에 매달린 표면(위에 붙고 아래에 붙지 않은 것)은 스트립 높이만큼 내린다(`layers_on`). `insets()`는 스트립 높이에 지도의 남은 영역(`non_exclusive_zone`)을 네 변으로 더한다(`layer_insets`). `relayout`이 처음에 모든 디스플레이의 지도를 다시 놓고(크기·배율·회전이 바뀌었을 수 있다), 커밋은 그 디스플레이의 지도만 다시 놓고 남은 영역이 바뀌면 `relayout`을 부른다. 히트 테스트는 `surface_under` 하나다: 잠긴 동안은 잠금 표면만, 아니면 overlay·top → 창(팝업 먼저) → bottom·background. 포인터는 `pointer_under`가 그 위에 보기를 얹는다(리본이면 `surface_under`, 홈·오버뷰는 overlay·top만, 그리터 위는 없음).
- **모달** \[잠정\]: 그리터와 잠금은 한 모달 상태다(`Subline::modal() -> Option<ModalKind>`, 잠금이 먼저). 전에 흩어져 있던 `greeter.is_some()` 검사(입력·홈·제스처·표면 표)는 모두 이것을 본다. 상태는 각자 갖는다: 그리터는 `Subline.greeter`, 잠금은 `Subline.lock`(`lock.rs`: 잠갔는지, 잠근 클라이언트, 확인을 기다리는 `SessionLocker`와 이미 그린 디스플레이, 디스플레이마다 잠금 표면). 잠금 확인은 모든 디스플레이가 잠긴 프레임을 그린 뒤(`frame_rendered` → `lock_drawn`)다.
- **키보드 포커스** \[잠정\]: 누가 키보드를 갖는지는 `keyboard_focus.rs`의 `keyboard_owner()` 하나가 정한다(`KeyboardOwner`: 잠금 > 배타 layer > 셸 입력란 > 눌러 고른 요청형 layer > 창). `relayout`은 포커스된 창을 `Subline.window_focus`에 적기만 하고, wl_keyboard 포커스는 `keyboard_focus_update()`가 준다(layer 커밋·사라짐, 잠금·풀기, 누르기도 부른다). 포커스가 바뀌면 `pointer_refocus()`가 커서 자리의 히트 테스트로 포인터 포커스를 다시 보낸다(옮기지 않는다). 클릭도 버튼 전에 같은 것을 부른다. 키 경로는 주인만 묻는다: 잠금이면 그대로 앱으로(바인딩 없이), layer면 바인딩 다음 바로 앱으로.
- **격자**: 모든 격자는 `Grids`에 번호마다 있고 꺼내지 않는다(3단계, 2026-10-13). 디스플레이는 보이는 격자의 번호(`Display.grid`)만 적어 두고, 셸 코드는 `self.layout()`·`self.layout_mut()`로 지금 디스플레이가 보이는 격자의 배치 모델(`layout.rs`의 `Layout<Window>`)을 쓴다. 번호를 아는 코드는 `self.grids.get(g)`·`get_mut(g)`. 격자가 없는 번호(`home`이 없는 자리)도 빈 `Layout`을 갖고 있어서, 격자를 정리하는 동안 디스플레이가 잠깐 그 번호에 서 있을 수 있다(`grids_settle`이 먼저 모두 비켜 세운다). 창 찾기(`window_for_surface`, `grid_of_window`)는 색인 없이 저장소를 훑는다 \[잠정\]: 디버그 빌드에서 창 1~40개에 한 번 0.5~1.7 µs라 커밋마다 한 번이면 색인과 그것을 맞출 규칙이 값을 못 한다.

### 드러나지 않은 규칙

코드 어디에도 적혀 있지 않지만 깨지면 안 되는 것들이다. 리팩터링에서 타입으로 옮기는 것이 목표다. 그때까지 1~5는 디버그 빌드에서 `verify_invariants()`(`invariants.rs`)가 `relayout`, `grids_settle`, `add_display`, `remove_display`, `session_start`가 끝날 때마다 확인하고, 깨지면 깨진 규칙을 모두 적고 패닉한다. 릴리스 빌드에서는 아무것도 하지 않는다. 함께 확인하는 것: 각 격자의 모델(`Layout::check`: 방식마다 워크스페이스 수, 동적 방식의 맨 아래 빈 워크스페이스, 칸과 `tiles`의 짝, 분할 비율과 타일이 칸을 겹침 없이 채우는지), 디스플레이마다 있는 번호의 자기 격자를 보이는지, 창마다 한 격자에만 있고 대화상자와 겹치지 않는지, 격자가 없는 번호에 창이 없는지, 공간에 놓인 창이 모두 어느 격자에 있는지, 창이 있는 격자마다 꽂힌 디스플레이가 있는지, 미러의 원본이 자리를 가진 디스플레이인지, 디스플레이마다 기억한 격자가 하나인지. 6은 맞는 값을 따로 알 길이 없어 확인하지 않는다. 7~8은 타입(`Desk`의 필드)이 지킨다. (3단계 전에는 꺼낸 격자의 자리가 비었는지도 확인했다. 꺼내기가 없어져 그 규칙도 없다.)

1. 디스플레이가 있으면 `Displays.at`은 그 가운데 하나를 가리킨다(손에 든 디스플레이).
2. `with_display_at` 밖에서는 손에 든 디스플레이가 키보드 디스플레이다. 새 창은 `self.layout_mut()`, 곧 손에 든 디스플레이가 보이는 격자로 간다.
3. 두 디스플레이가 한 격자를 보이지 않는다(`grids_settle`이 먼저 모두 비켜 세운다).
4. 모든 격자가 같은 방식(`workspaces.mode`)이라 세션 코드는 지금 격자의 `self.layout().kept()`·`grid()`를 모든 격자의 것으로 쓴다.
5. 격자 방식에서 `Workspace.columns`는 `tiles`에서 나온다. `tiles`를 바꾸면 `sync()`를 불러야 한다.
6. `Layout.cell`, `Desk.cells`·`grid_cells`·`last_rest`는 같은 디스플레이를 다시 배치한 뒤에만 맞다. 오버뷰와 타일 코드가 이것을 읽는다.
7. 디스플레이마다인 상태는 `Desk`의 필드뿐이고 나머지는 모두 전역이다. 타입이 곧 목록이라 `Desk`의 정의를 보면 확인된다. 입력 상태 가운데 디스플레이마다인 것은 `Desk` 안의 손가락(`tiles`·`dock`의 터치, `shell.panel`의 손가락과 밀기)이고, 인식기, `drag`·`edge`·`zoom_swipe`·`action_swipe`·`shell_touch`·`shell_pointer`·`top_zone`(3단계에서 `Shell` 밖으로 뺐다), 홈의 스크롤은 전역이다. 전역 입력이 맞는 것은 입력이 먼저 `focus_display`를 불러 손가락이 닿은 디스플레이를 손에 든 디스플레이로 만들기 때문이다.
8. `Shell`(보기, `whole`, 독, 패널)은 통째로 디스플레이마다(`Desk.shell`)이고 `Home`은 통째로 전역이다(디스플레이 크기로 구운 텍스처만 `Desk.home_baked`). GTK 앱에 알린 강조색은 전역 `Accent`, 포커스 선은 디스플레이마다 `Desk.highlight`다.
9. 모델(격자, 창 크기, 포커스, 보기)을 바꾸는 코드는 `relayout`을 부른다. 움직임만 바뀔 때는 `reposition`이 창 자리만 옮기고, 디스플레이의 쉬는 자리(`last_rest`)가 `relayout`이 남긴 것과 다르면 `relayout`으로 넘어간다.
10. 창이 놓이는 곳은 `work_area()`, 곧 손에 든 디스플레이의 보기에서 `insets()`(네 변)를 뺀 사각형이다. 위쪽은 스트립 높이와 layer 표면의 배타 영역, 나머지 세 변은 layer 표면의 배타 영역이다(6단계). `Layout::arrange`는 이 사각형을 받고, 열 너비·스크롤 끝(`rest`)·스와이프 한 칸(`neighbor_step`)·스트립의 열 표시는 모두 이 사각형의 너비를 쓴다. 옆 바가 있어도 첫 열은 바의 가장자리에서, 마지막 열은 오른쪽 끝에서 쉰다. 격자의 칸과 리본의 위아래 작업 공간은 보기 하나씩 떨어져 있으므로 그 간격과 손가락을 픽셀로 바꾸는 `extent`는 보기 크기다. 쉬는 자리에서 화면 밖으로 반쯤 나간 이웃 열은 바 밑으로 이어진다(bottom 층 바면 보인다).
11. 프레임마다 레이아웃(`surfaces::Memo`: 독, 오버뷰의 워크스페이스 줄과 격자 단추, 알림 목록)은 그 프레임(`self.frame`)과 "다시 그리기 요청 수"(`layout_stamp`, 화면 안에서는 `Cx.stamp`)가 같은 동안만 쓴다. 다시 그리기 요청(입력·커밋·모델 변화가 모두 한다), `relayout`·`reposition`의 끝, 틱의 끝이 그 수를 올린다. 다시 그리기를 부르지 않고 배치되는 것을 바꾸는 코드는 `layouts_changed()`를 부른다(알림 카드가 오고 갈 때, 틈이 닫힐 때).

### 흐름

```mermaid
sequenceDiagram
  participant B as 백엔드
  participant I as input.rs
  participant R as Recognizer
  participant G as gesture.rs handle_outputs
  participant S as 셸 화면
  participant L as relayout
  B->>I: InputEvent
  I->>I: 키: 시스템·바인딩·패널·Esc, 그다음 text_owner(필드·검색·입력기·한글·앱)
  I->>R: 터치 (0..1로 정규화, 회전 적용)
  R->>G: Output(Forward / SwipeBegin / Edge…)
  G->>S: Forward는 표면 표의 차지 순서: 배너→패널→overlay 층→OSK→(모달)→독→top 층→타일→셸→앱
  S->>L: 상태가 바뀌면 relayout
```

```mermaid
sequenceDiagram
  participant C as 바뀐 곳 (커밋·입력·IPC·vblank)
  participant F as frame.rs
  participant M as tick_motion
  participant B as Backend
  C->>F: queue_redraw(출력) / request_redraw (모두)
  Note over F: 루프가 한 바퀴 돌면 redraw_queued
  F->>M: frame_begin: 루프 한 바퀴에 한 번만
  F->>B: 단계: capture_turn (내장 패널), screenshot (요청한 출력)
  F->>B: render(출력) → Skipped / Empty / Submitted
  F->>F: frame_rendered: 계측, 글자 캐시, 콜백, presentation 피드백 모으기
  B->>F: frame_shown (vblank, headless는 주사 한 번 뒤, winit은 내보낸 뒤)
  F->>F: 피드백 presented, 다시 Queued
```

- **프레임**: 언제 그릴지는 `frame.rs`가 출력마다 정하고 백엔드(`Backend::render`)는 그리기만 한다(4단계, 2026-10-13). 출력마다 상태가 있다(`Redraw`): `Idle`, `Queued`(루프가 한 바퀴 돌면 그린다), `WaitingForVblank`(내보낸 프레임이 보이기를 기다린다. 그 사이 요청은 표시만 해 둔다), `WaitingForEstimatedVblank`(내보낼 것이 없던 프레임. 콜백은 주사 한 번 뒤 타이머로, 그 사이 요청은 바로 그린다). 무엇이 바뀌면 `queue_redraw(출력)`(거울도 함께) 또는 `request_redraw()`(모두)를 부르고, 핑이 루프를 깨워 루프의 끝(`redraw_queued`)에서 줄 선 출력을 그린다. 지금 출력을 아는 곳은 창의 커밋뿐이다(그 창이 놓인 디스플레이, `display_showing`). vblank가 오면 바뀐 것이 없어도 한 번 더 그려 본다 \[잠정\]: 전의 udev와 같은 박자이고, niri처럼 "바뀌었거나 움직일 때만"으로 줄이는 것은 기기에서 perf로 본 뒤다. 한 프레임은 `frame_begin`(시계 `self.frame`·`tick_motion`은 루프 한 바퀴에 한 번, 먼저 그리는 출력에서) → 단계(회전 캡처는 내장 패널, 스크린샷은 요청한 출력, 클라이언트의 화면 복사(`capture.rs`, `Captures`)는 그 출력과 어느 창이든. 백엔드가 제 렌더러로 한다) → `Backend::render` → `frame_rendered`(디버그 로그와 `perf`의 `Presented`를 한 곳에서, 글자 캐시의 프레임 끝, 프레임 콜백, presentation 피드백 모으기) 차례다. 프레임 콜백은 그 디스플레이의 보기 자리(`VIEW_STRIDE`)에 놓인 창과 팝업, 그 디스플레이의 layer 표면과 잠금 표면에만 가고, 어느 디스플레이에도 없는 창은 995 ms마다다. presentation 피드백(`wp_presentation`, 시계는 CLOCK_MONOTONIC)은 같은 보기 자리의 창과 그 디스플레이의 layer 표면 가운데 그 프레임에 든 표면의 것을 모아 `frame_shown`에서 보낸다: udev는 vblank의 커널 시각과 순번, headless는 주사 한 번 뒤 타이머, winit은 내보낸 바로 뒤의 시각이다. 무엇이든 움직이는 동안 내보내지 못한 출력은 주사 간격의 절반 뒤에 다시 그려 본다. 세션이 다른 VT에 있거나 화면이 꺼진 동안(`Backend::live`)은 셸 시계도 서고 그리지 않는다. 글자·모양 캐시(`Paint`)는 출력마다 마지막 프레임에 쓴 것을 남긴다.
- **백엔드**: `enum Backend { Udev, Winit, Headless }`(`backend.rs`)가 켜기·끄기·모드(`enable`·`disable`·`set_mode`, 안 되는 백엔드는 같은 길에서 오류로 답한다: winit의 끄기와 모드), 그리기, 단계(`capture_turn`, `screenshot`), dmabuf 가져오기를 한다. 출력 만들기는 `make_output(head, target)` 하나다. 백엔드가 무엇인지와 할 수 있는 것은 시작할 때 한 번 `Subline.caps`(`BackendCaps`: `simulated`·`nested`·`drm`·`libinput`·`cursor`·`turn`·`haptics`)에 둔다. 스크린샷 동작은 어느 백엔드든 그 디스플레이의 프레임 단계로 간다(udev·winit은 GPU로 읽고 headless는 CPU로 다시 그린다). IPC `screenshot`은 시험을 위해 그대로 CPU로 바로 그린다.

- **설정**: `config.toml`을 1초마다 봐서(`subline_config::file::Watch`: 링크를 따라간 경로·inode·mtime·길이) `Settings::parse` → `settings_apply`가 인식기·키·장치·배율·격자 크기·셸을 한꺼번에 고친다. 쓰기는 `settings_set` → `file::write_atomic`(임시 파일 → 이름 바꾸기).
- **디스플레이**: udev 변경 → `scan`(커넥터 차이) → `head_added/removed/modes_changed` → `outputs_plugged` → 목표 계산 → `outputs_apply`(끄기 → 켜기 → 모드 → 배율·회전·자리) → `add_display`/`add_mirror` → `relayout`. IPC `output-set`과 wlr-output-management도 같은 길이다.
- **패널** \[잠정\]: 스트립 밑에서 나오는 패널(알림, control center)의 그릇은 `panel.rs`다. 쉬는 자리, 나오는 정도(`reveal`), 패널을 움직이는 손가락, 배경을 맡고, 그리기 순서에서 스트립 바로 밑에 제 자리가 있다. 패널이 보이는 것은 페이지(`PageId`)다. 화면이 아직 `impl Subline`이라 페이지는 trait 객체가 아니라 enum이고, `page_size`·`page_input`·`page_elements`·`pages_tick`·`pages_animating`이 페이지마다 notify와 control center의 메서드로 나눈다. `PageInput`은 손가락(버튼을 누른 포인터도 손가락으로 온다), 휠(`Scroll`), 키를 담고, 페이지는 그 입력을 자기가 가졌는지 돌려준다. 페이지가 갖지 않은 세로 끌기는 그릇이 패널을 움직인다. 페이지의 보기 상태(`NotesView`, `CcView`, `MediaView`)는 디스플레이마다의 `Panel`에 있다. 알림 패널은 탭 그릇이다: `panel_tabs`가 설정을 따라 알림·시스템(`PageId::Monitor`, `panel/monitor.rs`)·미디어(`PageId::Media`, `panel/media.rs`)를 늘어놓는다. 디스플레이마다 고른 탭(`Panel.tab`, 입력이 가는 페이지)과 탭이 선 자리(`Panel.slide`, 탭 단위의 실수, 그리기와 패널 높이)를 갖는다. 탭 머리는 탭이 둘 이상일 때만 높이를 갖는다. 머리를 누르면 그 탭으로, 옆으로 밀면 `slide`가 손가락을 따르고 놓으면 `snap_tab`(놓은 자리 + 속도, 한 탭까지)으로 스프링으로 간다. 미는 동안 보이는 두 페이지를 옆으로 밀어 그리고 내용 사각형으로 자른다(`Panel.clip`: 알림 목록처럼 스스로 자른 요소도 그 안으로). 패널 높이는 두 페이지 높이 사이를 오간다. 내용에서 옆으로 끄는 것(카드 지우기, 위치 막대)은 페이지의 것이다. 휠은 포인터 밑의 열린 패널이 먼저 갖고(앱에 가지 않는다), 키는 바인딩 다음, 앱 앞에 탭(Ctrl+Tab, ←·→)과 보이는 페이지에 간다(아직 키를 갖는 페이지는 없다). `pages_tick`이 꺼진 탭에서 물러나고, 시스템·미디어 탭이 어느 디스플레이에서든 보이는 수를 `Consumer::Monitor`·`Consumer::Media`로 알린다. 시스템 탭은 순수 함수 둘(`readings`: 스냅숏·기록 → 보일 값, `layout`: 값 → 그릴 것)과 그리기로, 미디어 탭은 순수한 `layout`·`seek_fraction`과 입력·그리기로 나뉜다. 스파크라인은 `draw::spark_bars`(순수 기하)다.
- **표면 표** \[잠정\]: 셸이 디스플레이에 쌓는 것은 `surfaces.rs`의 표 하나(`SURFACES`)다(5단계, 2026-10-13). 줄마다 자리(`SurfaceId`)가 있고 앞(위)에서 뒤 순서다: 커서, OSD, overlay 층, 스트립, 패널, 배너, 실행 카드, 표시기, OSK, 모달(그리터 또는 잠금), 독, 힌트, top 층, 홈, 빈 칸, 타일, 오버뷰, 창, bottom 층, background 층, 배경(background 층이 있으면 그리지 않는다). layer 네 층은 6단계에서 채웠다: layer 표면은 카메라 밖에서 그리고, overlay는 패널 다음, top은 독 다음에 손가락을 차지해 홈·오버뷰에서도 받는다(overlay 줄은 OSD 아래로 옮겼다). 줄마다 perf 부분 이름, 차지 순위, 디스플레이마다의 틱 순위, 함께 쓰는 틱 순위를 적는다. 그리기(`surfaces_elements(here)`), 손가락(`surfaces_touch`), 틱(`surfaces_display_tick(here)`·`surfaces_tick`), 움직이는 중인지(`surfaces_display_animating(i)`·`surfaces_animating`)가 이 표를 돌고, 자리마다 하는 일은 `match`로 각 화면의 구조체 메서드(디스플레이마다의 것은 그 `Desk`의 필드, 같이 쓰는 것은 `Subline`의 필드)를 부른다(trait 객체가 아니다). 화면마다의 모양 \[잠정\]: OSD·표시기·스트립·빈 칸·그리터·독·패널과 페이지(알림·시스템·미디어·control center)·홈·타일·오버뷰·포커스 선·배경은 제 구조체의 `render`(`Cx`나 `Scene`과 `Draw`), `tick`, `animating`을 갖고, 스트립·그리터·독·패널과 페이지·배너는 손가락도 제 메서드(`Cx`와 효과)로 받는다. 스트립의 클릭은 할 일(`StripClick`)을 돌려준다. layer·잠금·실행 카드는 받은 디스플레이에 그린다. 커서와 OSK는 디스플레이를 하나만 갖는 전역 화면이다(OSK는 제 디스플레이 `osk_view`에 그린다). 차지 순서는 그리기 순서와 조금 다르다: 배너는 패널 밑에 그리지만 손가락은 먼저 받는다. 틱 순서도 오늘 차례 그대로다(앞 틱이 옮긴 것을 뒤 틱이 읽는다). 시험(`the_orders_are_todays`)이 세 순서를 지킨다. 모달이 떠 있으면 모달, OSK, 커서만 참여하고(그리터는 주 디스플레이에 그리고 다른 디스플레이는 커서만, 잠금은 디스플레이마다 제 잠금 표면이나 검정), 아니면 모달을 뺀 모두다. 카메라와 리본의 움직임은 표 밖에서 디스플레이마다 처음과 끝에 틱한다.
- **셸 키트** \[잠정\]: 화면들이 같이 쓰는 손가락과 움직임이다(5단계, 2026-10-13). `motion.rs`: `Slide`(목표 + 움직임, `aim`은 속도를 이어 목표를 바꾼다), `Scroller { slide, min, max, give }`(`grab`이 미끄러짐을 멈추고 미끄러지던 중이었는지 알린다, `drag`가 끝 너머에서 고무줄, `release`가 투사한 자리로 던지고 끝 안에서만 속도를 잇는다, `fling`은 속도를 이을지 직접 정한다, `settle`), `Reveal`(0 숨음 ~ 1 다 나옴, `pull`은 다 나온 너머만, `pull_within`은 양끝 너머 고무줄, `opens`는 투사한 자리가 문턱을 넘는지), `banded`. `touch.rs`: `TouchTrack { slot, start, last, axis, velocity }`(`lock_axis(문턱, 같을 때의 축)`), `LongPress::arm(루프, 시간, 토큰, 함수)`와 `fraction`. 손맛 값(고무줄 한계, 정착 문턱, 스프링 ω, 길게 누르기 시간, 열림 문턱)은 모두 부르는 쪽이 그대로 넘긴다: 키트는 코드만 하나로 했고 값은 하나로 하지 않았다. 문턱마다 규칙이 다른 것(패널 0.67, 상단 엣지 0.33, 배너 0.75와 속도, 빈 칸은 투사와 방향)도 그대로다.
- **IPC**: 유닉스 소켓의 JSON 줄. `handle_request`가 `perform`·`outputs_set`·`screenshot`·시험 훅으로 나눈다. 이벤트는 모든 구독자에게 동기로 쓴다.
- **시스템 값**: `providers/`가 영역마다(배터리, 밝기, 네트워크, 블루투스, 오디오, 전원, 미디어, 모니터) 스냅숏 하나를 `Subline.providers`에 둔다. 보는 쪽(`Consumer`: 스트립, control center, 배터리 경고, 모니터)이 보이는 수를 `providers_watch`로 알리면 `Interest`가 영역마다 주기를 정하고, 제어 스레드(`control.rs`: D-Bus·`wpctl`·명령)와 샘플러 스레드(`sampler.rs`: sysfs·/proc을 `subline-sysinfo`로)가 그 주기의 `Schedule`로 깨어 읽어 calloop 채널로 `Update`를 보낸다. 미디어 스레드(`media.rs`)는 MPRIS 신호로 움직인다. 바뀐 영역을 보는 쪽이 있을 때만 다시 그린다. 명령은 `providers.send(SystemCommand)`, 미디어는 `media_command`로 활성 플레이어(`active_player`: 미디어 탭에서 고른 것이 먼저)에 미디어 명령 스레드를 거쳐 간다. 미디어 쪽(신호와 명령)은 제어 스레드와 따로 서서 headless `--notifications`에서도 돈다(시험이 자기 세션 버스에 가짜 플레이어를 띄운다).

## 설정 앱

```mermaid
graph TB
  main[main.rs] --> window[window.rs<br/>사이드바·검색·페이지 스택]
  window --> pages[pages.rs<br/>페이지 표 PAGES: 페이지마다 build 함수와 PageCtx]
  pages -->|knobs::page| knobs[knobs.rs<br/>설정 하나 → 줄, Control]
  knobs --> rules[rules.rs<br/>다른 설정을 따르는 줄]
  pages -->|build| custom[페이지 모듈<br/>display_page·workspaces·keys·gestures·about·apps·displays·sound]
  pages -->|build| system[system.rs SystemPage<br/>wifi·bluetooth·power·datetime·locale·users]
  custom & system --> widgets[widgets.rs<br/>버튼·줄·콤보·앱 아이콘·낱말 거르기]
  custom --> installed[installed.rs<br/>설치된 앱 고르기]
  knobs & custom --> file[file.rs<br/>config.toml 큐·감시]
  system --> bus[bus.rs<br/>zbus 동적 프록시·watch]
  custom --> ipcs[ipc.rs → subline-ipc<br/>Version·Bindings·Outputs]
  file --> config[subline-config<br/>설정 표·동작 표 ACTIONS]
```

- **페이지**: `PAGES`의 항목마다 `build: fn(&mut PageCtx) -> PreferencesPage`가 있다. `PageCtx { ui, file, page, rows }`의 `page`가 그 항목이라 페이지가 자기를 다시 찾지 않고, `ctx.group()`·`add_groups()`가 설정 줄 묶음을 만든다. 설정 줄만 있는 페이지는 `knobs::page`다.
- **설정 줄**: `knobs::row`가 종류(수·켜고 끄기·고르기·색)마다 `Control` 하나를 만들고 쓰기·기본값으로·파일 따르기는 한 번만 한다. 다른 설정에 따라 줄이 흐려지거나 숨거나 제목이 바뀌는 규칙은 모두 `rules.rs`의 `look()`·`steps()`에 있다.
- **시스템 페이지**: 시스템 버스를 읽는 여섯 페이지는 `system::page(ui, build)`로 만든다. `System`(ui, bus, page, kick, `fill()` 보호)과 `SystemPage`(보낼 서비스들, 늦춤, 보이는 동안의 주기, `refresh()`)가 "버스 없음" 자리, 한 번에 하나만 도는 watch, Weak로 멈추는 주기 타이머를 맡는다. `refresh`는 읽고 보이며, 사람이 바꾸는 위젯을 채울 때는 읽기를 다 한 뒤 `fill()` 안에서 한 번에 `render`한다.
- **모델과 뷰**: GTK 없이 계산하는 부분은 페이지 옆 하위 모듈에 시험과 함께 있다: `displays/model.rs`, `sound/graph.rs`, `wifi/nm.rs`, `power/battery.rs`, `autostart/entries.rs`.
- **이름**: 핸들러에 넘기는 페이지는 `this`, 위젯을 채우는 동안의 표시는 `filling`, 읽고 보이기는 `refresh`, 보이기만은 `render`다. 실패는 `Ui::report(what, err)`가 stderr와 토스트로 알린다.
- **동작 표**: 키와 제스처가 부르는 셸 동작은 `subline_config::ACTIONS`(이름, 한국어 이름, 제스처에 쓸 수 있는지) 하나이고 `GESTURE_ACTIONS`는 거기서 만든다. 설정 앱 시험이 이 표와 `ipc::Action`을 양쪽으로 맞춰 본다.

## 용어 \[잠정\]

같은 낱말이 둘 이상의 뜻으로 쓰이는 것이 코드를 읽기 어렵게 하는 가장 큰 이유다. 리팩터링에서 이름을 이 표로 맞췄고(개념을 뽑아낼 때마다, 남은 것은 이름 맞추기에서 2026-10-13), 새 이름도 이 표를 따른다. 셋째 칸은 바꾼 것과 일부러 남긴 것이다.

| 뜻 | 쓸 이름 | 바꾼 것, 남긴 것 |
| --- | --- | --- |
| 화면 하나(모니터, 패널) | **Display** (`displays.rs`의 `Display`·`Displays`) | 타입과 파일은 3단계에서 `Screen`·`screens.rs`를 바꿨다. 함수도 `display`다: `grid_of_display`, `display_of_grid`, `grids_of_display`, `view_of_display`, `panel_of_display`, `add_display`·`remove_display`, `arrange_displays`, `display_key`(EDID), `touch_displays`·`touch_display_of`, `osk_display`, `display_towards`. 남긴 것: 영어 주석의 screen, 회전의 좌표 변환 `to_screen`, 인식기 크레이트의 `screen_mm`·`set_screen`(손가락이 닿는 면), `screen_shader`(설정 키) |
| 백엔드가 아는 커넥터 설명 | **Head** | (그대로) |
| Smithay의 출력 | `Output` (smithay 타입에만) | |
| 디스플레이 하나의 셸 상태 | **Desk** (`Display.desk`, 디스플레이가 없을 때 `Displays.spare`) | 3단계에서 한 구조체로, 5단계에서 바꿔 끼우기 없이. 디스플레이마다 도는 것은 `displays_tick`·`displays_animating`·`display_animating(i)`. 스트립의 워크스페이스 상자는 `DESK_*`였다가 `BOX_*`다 |
| 화면에 알리는 디스플레이 하나의 값 | **Here** (`surfaces.rs`) | 지금 디스플레이를 읽던 `viewport()`·`insets()`·`mm()`·`on_*()` |
| 화면이 읽는 문맥과 바라는 일 | **Cx**·**Fx** (`surfaces.rs`) | (5단계) |
| 디스플레이의 격자를 카메라로 본 모습 | **Scene** (`overview.rs`) | 오버뷰의 `zoomed`·`spread_offset`·`whole_*` |
| 디스플레이를 말하지 않는 코드가 읽는 디스플레이 | **손에 든 디스플레이** (`Displays.at`) | 잠깐 옮기기는 `with_display(출력, f)`와 번호로 세는 코드의 `with_display_at(i, f)`(전에 `with_screen`) |
| 번호 붙은 격자(1~9) | **Grid** (`grids.rs`의 `Grids`) | 격자의 크기는 `Layout::grid()`(행과 열, 격자 방식일 때) |
| 격자 안의 배치 모델 | **Layout** (`layout.rs`의 `Layout<W>`, 창으로는 `Layout<Window>`) | `ribbon.rs`의 `Ribbon<W>`와 그 별명 `grids::Layout`을 바꿨다. 셸 화면의 자리 계산은 `DockLayout`·`StripLayout`·`CardLayout`·`PanelLayout`·`GreeterLayout`·`CcLayout`·`MediaLayout`(뒤의 셋은 전에 저마다 `Layout`), 창을 다시 놓기는 `relayout`·`layout_here` |
| 격자 방식의 칸 / 리본 방식의 워크스페이스 | **Cell** / **Workspace** | 모델은 칸도 `Workspace`로 둔다(격자는 칸을 줄마다 워크스페이스 목록에 두어 두 방식의 코드가 같은 목록을 돈다) \[잠정\]. 격자 방식에서만 뜻이 있는 것은 `cell`(`cell_of`, `cell_beside`, `restore_cell`, `tile_rects(cell)`). IPC의 `workspaces`·`active_workspace`·`workspace`·`Request::Workspace`는 클라이언트를 위해 그대로 두고 격자 방식에서는 칸이라고 주석에 적었다 |
| 셸의 보기 상태(홈·리본·오버뷰) | **View** (`View::Ribbon`·`Home`·`Overview`) | `View::Ribbon`은 설계의 "리본"(작업 보기)이라 격자 방식에서도 이 이름이다 \[잠정\]: IPC에 `ribbon`으로 나가고 배치 모델이 `Layout`이 된 뒤로는 겹치지 않는다. 제스처의 `Level::Ribbon`도 같은 뜻 |
| 디스플레이의 보이는 사각형 | **Viewport** | `viewport()`(3단계에서 `view()`를 바꿈), `main_viewport()`(전에 `main_view`). 지역 변수 `view`는 남았다 |
| 주 디스플레이 | **main** | `main_output`·`is_main`(전에 `primary_output`·`is_primary`), `on_main`, `main_viewport`. IPC `OutputInfo.primary`는 클라이언트(설정 앱)를 위해 그대로 두고 주석에 주 디스플레이라고 적었다 |
| 보기가 쉬는 자리 | **rest** (`Layout::rest`, `Desk.last_rest`) | `Desk.settled`를 바꿨다. `settled`는 움직임이 멎었는지(`Slide::settled`, `motion::SETTLED`)만 뜻한다 |
| 목표 위에 얹힌 움직임 | **motion** (`Motion`: `Slide.motion`, `Camera.motion`, `Desk.motion`은 보기가 쉬는 자리에서 벗어난 만큼) | `tick_motion`은 이것들을 프레임마다 한 번 민다 |
| 키·제스처에 묶인 것 | **Bound** (`action.rs`) | 제스처가 시작한 곳에서 할 일은 `GestureBound`, 클라이언트가 묶은 전역은 `BoundMethod`(input-method)·`BoundManager`(output-management) |
| 셸 단축키가 가져가지 않은 키의 주인 | **TextOwner** (`text_owner`: Field·External·Builtin·App) | (6단계에서 키 경로의 조건 사슬을 하나로) |

## 찾은 문제

### 바로 고칠 것 (기능 결함)

- ~~`power.rs`: 페이지가 보일 때 `bus::watch` 셋이 동시에 `refresh()`를 돌리고 `filling` 표시를 `.await` 너머로 들고 있어, 채우는 중에 전원 모드 스위치가 신호를 내 암호가 필요한 `ActiveProfile` 설정을 보낼 수 있다.~~ 고쳤다: watch 하나가 세 서비스를 보고, 다 읽은 뒤 한 번에 채운다.
- ~~설정 앱 단축키 페이지의 동작 목록(`keys::ACTIONS`)에 `screenshot`이 없다. 그 바인딩이 "모르는 동작"으로 보이고 고를 수 없다. 동작 목록이 세 곳(`keys::ACTIONS`, `GESTURE_ACTIONS`, `ipc::Action`)에 따로 있다.~~ 고쳤다: `subline_config::ACTIONS` 하나로.
- `window.toplevel().unwrap()`(`dock.rs:1018`, `overview.rs:298, 410`): X11 창(xwayland-satellite)은 Wayland 창이라 괜찮을 가능성이 크지만 확인이 필요하다.
- ~~**여러 기기**: 주 디스플레이의 물리 크기를 Y705 패널로 고정해 쓴다.~~ 0단계에서 고침: `mm()`과 인식기가 디스플레이의 실제 크기를 쓴다(모르면 Y705 패널, 틀리게 알리는 패널은 `displays::SIZE_QUIRKS`).
- ~~IPC 이벤트 쓰기가 느린 구독자마다 최대 100 ms 컴포지터를 멈출 수 있다.~~ 0단계에서 고침: 연결마다 큐, 64줄 넘게 밀리면 끊는다.

리뷰에서 더 찾은 실행 중 결함(프레임 콜백이 주 디스플레이에만 매임, 매 프레임 전체 relayout, NixOS에서 설정 감시 실패, 그리기 경로의 sysfs 읽기, 전역 패널 보기 상태)은 [리뷰](architecture-review.md#새로-찾은-결함)에 있고, 모두 0단계에서 고쳤다(창 찾기는 커밋마다 한 번으로 줄였다).

### 구조 문제 요약

- **컴포지터 핵심**: `displays.rs`(옛 `screens.rs`, 약 1000줄)가 여러 가지 일(디스플레이 목록, 손에 든 디스플레이, 격자 정리와 수명, 창 옮기기, 좌표 변환, 출력별 그리기, IPC 스냅숏)을 한다. 격자의 저장은 3단계에서 `grids.rs`로 뺐다. `layout_here`(112줄)가 인식기 설정, 스크롤, OSK 밀기, 칸 계산, configure, 대화상자, 강조를 한꺼번에 한다. 옛 `self.ribbon` 약 140곳은 `self.layout()`·`layout_mut()`이 되었고, 배치·제스처·보기 코드에서는 여전히 손에 든 디스플레이를 숨은 인자로 쓴다(셸 화면은 5단계에서 디스플레이를 인자로 받는다).
- ~~**백엔드**: 공통 추상화는 켜기·끄기·모드의 3메서드 trait 하나이고, 능력은 `Subline`의 플래그 아홉 개(`headless`, `libinput`, `cursor.drawn`, `rotation.can_animate`…)로 흩어져 있다. 스크린샷 경로를 `rotation.can_animate`로 고른다. 출력 만들기와 그리기 계측이 세 백엔드에 따로 있다.~~ 3·4단계에서 고쳤다: `State { backend, sub }`와 `enum Backend`, `BackendCaps`, 출력마다의 프레임 파이프라인([흐름](#흐름)).
- **셸 화면**: ~~같은 것을 화면마다 다시 짰다. 고무줄 끝(6곳, 한계값이 제각각), 던지기 놓기(5곳), 축 잠그기(7곳, notify는 자기 `Axis`), 길게 누르기 타이머(5곳), 아이콘이 없을 때 첫 글자(5가지), 배지·알약(5곳), `.element(...).map(ShellElement::Memory)` 약 80번, 레이아웃을 캐시 없이 그리기·히트·틱·터치마다 다시 계산(`dock_layout` 호출 14곳).~~ 5단계에서 셸 키트(`Scroller`·`Reveal`·`TouchTrack`·`LongPress`), `draw.rs`의 도우미(`shell`, `centered`, `pill`, `close_disc`, `app_mark`), 프레임마다 레이아웃(`Memo`)으로 했다. 남은 것: 시계·날짜 머리(3곳), 리본 자체의 고무줄(`gesture.rs`, 이웃이 없을 때와 줌)과 칸 선의 던지기(1/6로 붙기)는 모양이 달라 그대로다. 홈의 첫 글자는 구운 글자들과 함께 윗변 가운데로 놓여 `app_mark`를 쓰지 않는다(가운데로 맞추면 홀수 폭 글자가 1픽셀 옮겨진다). 셸의 강조 파랑은 아직 `appearance.accent`를 따르지 않는다(포커스 선만 따른다). ~~화면은 아직 `impl Subline`이라 바꿔 끼우기(`with_display`)가 남아 있다.~~ 5단계에서 화면을 구조체로 하고 바꿔 끼우기를 없앴다. 남은 것: 오버뷰·타일·홈 끌기·OSK·layer·잠금의 손가락은 아직 손에 든 디스플레이의 `impl Subline`이다(모델 자체를 옮긴다: 격자의 포커스와 분할, 보기, 칸의 움직임, 전체 격자 밀기).
- **파일이 섞음**: `control_center`(효과음), `gesture.rs`(틱 묶기, 진동). `notify.rs`(D-Bus 서버, 모델, 레이아웃, 그리기, 터치)와 `control_center.rs`는 2단계에서 하위 모듈로 나눴고, `strip.rs`의 패널 그릇은 `panel.rs`로 옮겼다(sysfs 읽기는 0단계에서 5초 타이머로, 2단계에서 데이터 제공 층으로 뺐다). 그림 디코딩은 `picture.rs`로 뺐다. 스크린샷·설정 앱 열기, 굽기, `Rotation`, 홈과 빈 칸의 탭은 1단계에서 제자리로 옮겼다. `overview::shell_touch`에는 홈 끌기의 움직임과 놓기가 아직 남아 있다(`ShellTouch`의 속도 추적과 엮여 있다).
- **설정과 파일**: 설정 파일 경로, 임시 파일 쓰기, 감시는 0단계에서 `subline_config::file` 하나로 모았다(컴포지터의 설정·디스플레이·세션 파일, 설정 앱의 설정·상태 파일. 설정 앱은 GIO 디렉터리 감시를 그대로 쓴다). (`settings.rs`의 libinput 장치 설정은 1단계에서 `input.rs`로 옮겼다.)
- ~~**설정 앱**: 페이지 함수의 모양이 네 가지이고 페이지가 `pages::find("…").expect`로 자기를 다시 찾는다. `knobs::row`(197줄)가 네 종류마다 같은 쓰기·되돌리기·듣기 코드를 되풀이한다. 시스템 페이지 여섯이 같은 뼈대("버스 없음" 자리, watch 클로저, 주기 새로 읽기)를 복사했다. 설치된 앱 고르기가 pinned와 autostart에 거의 그대로 두 번 있다.~~ 7단계에서 고쳤다([설정 앱](#설정-앱)).

## 목표 구조 \[잠정\]

[리뷰](architecture-review.md)를 반영했다. 핵심은 세 가지다. 디스플레이는 "지금"이라는 숨은 인자 대신 인자로 넘긴다. 셸 화면은 저마다 자기 상태를 가진 구조체가 되고 좁은 문맥으로만 바깥과 말한다. 다시 그리기는 백엔드가 아니라 공통 코드가 출력마다 정한다.

```mermaid
graph TB
  subgraph state["State"]
    backend["Backend (enum: Udev·Winit·Headless)<br/>그리기 실행만"]
    subgraph sub["Subline"]
      displays["displays: Display { output, desk, work_area, frame }<br/>출력으로 찾는다"]
      grids["grids: Grids { 번호마다 Layout, 속한 곳, 원래 곳 }<br/>꺼내지 않는다"]
      windex["windows: 표면→창→격자 찾기<br/>(지금은 색인 없이 Grids를 훑는다)"]
      protocols["protocols: Protocols (protocols/*.rs)"]
      providers["providers: 전원·네트워크·오디오·미디어·모니터 스냅숏"]
      modal["modal: 그리터 | 잠금"]
    end
  end
  subgraph frame["프레임 파이프라인 (출력마다)"]
    f1["만들기 → 단계(회전·셰이더·캡처) → 내보내기 → 그 출력의 콜백·presentation"]
  end
  subgraph kit["셸 키트"]
    theme["theme.rs"] & motion["Scroller·Reveal·LongPress·TouchTrack"] & order["차지·그리기 순서 표 (layer·모달 포함)"]
  end
  subgraph surfaces["셸 화면 (구조체: layout·render·input·tick)"]
    panel["panel.rs 그릇 + PanelPage: 알림·모니터·미디어·control center"]
    others["strip·dock·home·empty·overview·tiles·osk·osd"]
  end
  pure["순수 크레이트: 설정 경로·원자적 쓰기·감시(정규 경로), 디스플레이 목표 계산, 시스템 정보 읽기"]
  backend --> frame --> displays
  surfaces --> kit
  surfaces -->|문맥과 효과 큐| sub
  providers --> pure
```

## 순서 \[잠정\]

단계마다 단위 시험과 headless 통합 시험(`crates/compositor/tests`)이 그대로 지나가야 한다. 0단계 말고는 동작을 바꾸지 않는다. 격자, 디스플레이, 프레임처럼 큰 단계는 기기에서 `subline msg perf`로 전후를 본다. 이름은 개념을 뽑아낼 때 [용어](#용어-잠정)대로 함께 바꾼다.

| 단계 | 내용 | 위험 |
| --- | --- | --- |
| 0 결함 | 프레임 콜백과 시계를 출력마다(빈 프레임은 vblank 추정 타이머, 그 출력의 창에만). 매 프레임에는 위치만 계산하고 configure·IPC·세션은 모델이 바뀔 때만. 설정·디스플레이 감시를 정규 경로+mtime으로(하나의 도우미). IPC 이벤트를 막히지 않게(구독자마다 큐, 넘치면 끊기). 스트립의 sysfs 읽기를 그리기 밖으로. `mm()`을 실제 크기로(EDID, 터치 없는 디스플레이 포함), 내장 디스플레이 배율도 밀도로. 알림·control center 보기 상태를 디스플레이마다. power 새로 읽기 겹침, `screenshot` 동작과 동작 표 하나로. 설정 키 문자열이 표에 있는지 시험. **한 것**(2026-10-13): 프레임 콜백과 시계를 출력마다(`frame.rs`, 빈 프레임은 주사 한 번 뒤), 움직이는 프레임엔 `reposition`만, 커밋마다 창 찾기 한 번, 감시 도우미(`subline_config::file`: XDG 경로, `write_atomic`, `Watch`), IPC 연결마다 큐(64줄 넘게 밀리면 끊기), 스트립의 `Status`를 5초 타이머로, `mm()`·인식기를 디스플레이의 실제 크기로(`displays::size_mm`, 틀린 패널은 `SIZE_QUIRKS`), 내장 패널 배율을 밀도로(`Settings::is_set`, `displays::panel_scale`), `NotesView`·`CcView`를 `shell::Panel`에(디스플레이마다), 설정 키 시험(config의 `every_key_the_code_reads_is_a_knob`) | 중간 (mm·배율·프레임 박자는 기기에서 느낌을 본다) |
| 1 안전망과 정리 | `verify_invariants()`(디버그만)와 격자·핫플러그·배치 연산을 섞는 시험 **(했음: `invariants.rs`, `Layout::check`·`Node::check`를 도는 무작위 연산 단위 시험, IPC로 창·격자·디스플레이를 무작위로 바꾸는 `tests/random.rs`)**. headless도 늘 그리기 **(했음: 다시 그리기를 부르거나 움직이는 동안 pixman으로)**. `theme.rs`(색, 글꼴, 시간 상수). ~~경로·원자적 쓰기·감시를 config로~~(0단계에서 함). `work_area`(네 변 여백)로 `STRIP_H` 직접 사용을 바꾸고 `Layout::arrange`가 사각형을 받게. 작은 중복(`heads_info`, 변환 함수, `parent_of`, `session::Width`) **정리는 했다**: `theme.rs`(색은 값마다 이름 하나, 글꼴, 반지름, 길게 누르기, 고무줄 한계; 0..1 정착 문턱은 `motion::SETTLED`), 제자리로 옮긴 도우미(`time.rs`, `bake.rs`, `draw.rs`, `accent.rs`, `transform.rs`, `icons::app_color`, 스크린샷·설정 앱 열기, 입력 장치, 배율), `insets()`·`work_area()`로 `STRIP_H` 직접 사용을 바꾸고 `Layout::arrange`가 사각형을 받게, 작은 중복(`heads_info`, 변환 함수, `parent_of`, `session::Width`, 홈이 리본에 비키기, 격자 만들기, 디스플레이의 격자 기억, `data_dirs`, 부모가 죽으면 같이 끝나기) | 낮음 |
| 2 패널과 데이터 | `panel.rs`(그릇)와 `PanelPage`(터치·포인터·휠·키, 자기 보기 상태). notify를 server·model·view로. 데이터 제공 층(시스템 스레드를 제어와 모니터로, 보는 쪽 수로 주기)과 시스템 정보 순수 크레이트(설정 앱도 씀). 그림 읽기를 notify 밖으로. 이 단계 뒤에 **탭 패널** 기능을 얹는다. **한 것(패널 쪽)**(2026-10-13): 패널 그릇을 `strip.rs`·`shell.rs`에서 `panel.rs`로(그리기 순서에 제 자리, z 순서는 그대로), `PanelPage`는 `PageId` enum 나누기(`PageInput`: 손가락·휠·키), 알림 패널을 탭 하나의 탭 그릇으로(`Panel.tab` 디스플레이마다, 머리/내용 나누기와 머리의 옆 밀기), 열린 패널 위의 휠(알림 목록 스크롤, IPC `pointer-axis` 시험 훅), `notify/`를 server·model·view·touch·image로, `control_center/`를 model·view·touch로 **데이터 쪽은 했다**(2026-10-13): 순수 크레이트 `subline-sysinfo`(CPU·코어 클록, 메모리, 디스크 속도와 statvfs, 네트워크 속도, hwmon·thermal 온도, 배터리, 밝기, amdgpu·devfreq·Intel GPU. 뿌리를 받아 가짜 나무로 시험, 설정 앱의 이 기기 페이지도 씀), `providers/`(영역마다 스냅숏, 사실마다 출처 하나: 배터리·밝기는 sysfs, Wi-Fi는 NM, 남은 시간은 UPower. 보는 쪽 수로 주기, 제어·샘플러·미디어 스레드, 모니터 기록 120개), MPRIS를 신호로(플레이어 여럿, 최근 재생, 위치 흘리기, 길이·그림, 명령), 그림 읽기를 `picture.rs`로. 숨은 모니터를 느리게 읽을지는 미결이다. **탭 패널도 얹었다**(2026-10-13): 알림 · 시스템 · 미디어 탭(`panel/monitor.rs`, `panel/media.rs`), 머리 누르기·옆으로 밀기·키, 탭마다 보는 쪽(`Consumer::Monitor`·`Media`), MPRIS 명령을 미디어 스레드 옆으로, IPC 시험 훅(`key`, 상태의 `panel_tab`·`monitor_watchers`·`media_player`) | 중간 |
| 3 핵심 | `Grids`(꺼내기 없애기, `self.ribbon` 약 140곳)와 창 색인. `State { backend, sub }`로 나누기. `Display { output, desk }`를 출력으로 찾기(전역 조각은 먼저 빼고), 바꿔 끼우기는 다리로만. `protocols/`. **한 것(첫 부분)**(2026-10-13): `Grids`(`grids.rs`: 번호마다 `Layout`·지금 속한 디스플레이·원래 디스플레이 EDID, 디스플레이마다 마지막에 보이던 격자). 디스플레이는 번호만 적고(`Display.grid`, 디스플레이가 없을 때 `Displays.unplugged_grid`) 바꿔 끼우기는 격자를 옮기지 않는다. `self.ribbon` 자리는 `self.layout()`·`layout_mut()`. 창 색인은 만들지 않고 저장소를 훑는다 \[잠정\](재 보니 커밋마다 한 번 1~2 µs, 디버그). 이름: `Screen`→`Display`, `Screens`→`Displays`(`displays.rs`), `view()`→`viewport()`. 불변식에서 꺼낸 자리 규칙이 빠졌다. **한 것(상태 나누기)**(2026-10-13): `State { backend, sub }`(루프와 콜백은 `State`, `Subline`으로 deref, Wayland 디스패치는 `Subline`), 백엔드를 상태에서 꺼내던 `outputs.backend.take()`와 클로저에 잡힌 `Rc<RefCell<udev::Backend>>`가 없어졌다. 출력 켜기·끄기·모드와 시험용 꽂기·뽑기는 `impl State`. **한 것(Desk·출력·프로토콜)**(2026-10-13): 전역 조각을 먼저 뺐다(`shell.top_zone` → `Subline.top_zone`, 홈의 텍스처만 디스플레이마다로 남기고 `Home`은 전역). `Desk` 한 구조체(`Shell`과 필드 13개, 전에는 `Subline`·`Desk`·`Desk::new`·`swap_desk`에 17개씩)를 지금 디스플레이는 `Subline.desk`, 나머지는 `Display.desk`에 두고, `swap_desk`는 상자 둘의 `mem::swap` 하나. 디스플레이를 출력으로 찾기(`Displays::index`·`get`·`outputs`, `with_display`), 그리기·배치·셸 시계는 출력을 돈다. `with_display_at(i, f)`는 번호로 세는 코드(격자 정리 등)를 위한 다리로 남았다. `protocols/`(프로토콜마다 파일, `Protocols::new`가 전역을 만들고 상태를 `Subline.protocols`에), wlr-output-management의 클라이언트 상태도 `Protocols`로. 바꿔 끼우는 것과 아닌 것은 그대로다 | 중간~높음 |
| 4 프레임 파이프라인 | 출력마다 다시 그리기 상태를 공통 코드로, `Backend` enum, 캡처·후처리 단계, presentation 피드백. `BackendCaps`는 여기서 저절로 정리된다. **한 것**(2026-10-13): `backend.rs`(`enum Backend { Udev, Winit, Headless }`, `BackendCaps`, `make_output`), `frame.rs`의 `Redraw`(Idle·Queued·WaitingForVblank·WaitingForEstimatedVblank)와 `queue_redraw(출력)`, 단계(회전 캡처, 어느 출력이든 스크린샷)를 공통 코드에서 부르고 백엔드가 실행, wp_presentation 피드백(udev는 vblank 하드웨어 시각, headless·winit은 흉내), 계측 보고 한 길(`frame_rendered`), `udev.rs`를 `udev/{mod, connectors, render}`로, `tick_motion`·회전·스크린샷을 udev 밖으로, winit도 디스플레이 설정의 한 길로. 고친 결함: 덜 그리는 디스플레이의 글자 캐시가 주 디스플레이의 프레임마다 비워져 통째로 다시 그려지던 것(`Paint`가 출력마다 마지막 프레임을 기억), headless 그림이 버퍼 나이 0으로 매번 통째로 그려지던 것, 회전 캡처와 GPU 스크린샷이 키보드 디스플레이의 셸을 쓰던 것. 화면 셰이더 단계(2026-10-13): `shader.rs`의 `Stage`가 백엔드(udev, winit)의 프레임에서 요소를 오프스크린에 그리고 그 텍스처를 사용자 셰이더로 그리는 요소 하나(`ShaderElement`, 프레임이나 유니폼이 바뀔 때만 커밋이 오른다)로 바꾼다. 셰이더 읽기·감시·유니폼 값은 공통 코드(`Subline::shader_pass`), 컴파일과 그리기는 백엔드의 렌더러. presentation 피드백은 오프스크린 프레임의 상태로. 남은 것: 다시 그리기를 "바뀌었거나 움직일 때만"으로 줄이기(screencopy는 6단계에서 했다) | 중간~높음 |
| 5 셸 키트와 화면 | `Scroller`·`Reveal`·`LongPress`·`TouchTrack`(손맛 값은 매개변수로 그대로), 차지·그리기 순서 표, 화면을 하나씩 구조체로, 화면별 레이아웃 캐시. 다 바뀌면 바꿔 끼우기를 지운다. `Painter`는 그 뒤에 필요하면. **한 것(화면을 구조체로)**(2026-10-13): `Desk`가 늘 제 `Display`에 있고(`Subline.desk`·`swap_desk`·`Desk.animating`이 없어졌다) 손에 든 디스플레이는 이름(`Displays.at`)이다. 화면에 디스플레이를 알리는 `Here`·`Cx`·`Draw`·`Fx`·`Parts`(`surfaces.rs`)와 격자를 카메라로 본 `Scene`(`overview.rs`). OSD, 표시기, 스트립, 빈 칸, 그리터, 창과 포커스 선, 배경, 오버뷰, 독, 패널과 페이지, 배너, 홈, 타일, layer, 잠금, 실행 카드가 받은 디스플레이에 그리고, 디스플레이마다의 틱과 움직임이 그 디스플레이에서 돈다. 그리기와 셸 시계는 디스플레이를 차례로 돌 뿐 손에 든 디스플레이를 바꾸지 않는다. 손가락은 스트립·그리터·독·패널과 페이지·배너가 제 메서드와 효과로 받는다. 독과 control center의 길게 누르기는 누른 디스플레이를 들고 다닌다. headless(1520x952, 창 여섯, 독과 오버뷰를 48번, 디버그 빌드)에서 프레임 만들기 p50 2.6 → 1.9 ms, p90 3.9 → 2.8 ms, 오버뷰 부분 1.33 → 0.98 s, 창 부분 0.36 → 0.18 s(창마다 보기 사각형·insets·전체 격자 줌을 다시 찾던 것을 디스플레이마다 한 번의 `Scene`으로), 독·스트립 부분과 그리기는 그대로(같은 부하에서 번갈아 세 번씩). 남은 것 \[잠정\]: 오버뷰·타일·홈 끌기·OSK·layer·잠금의 손가락과 보기·제스처·배치는 손에 든 디스플레이의 `impl Subline`이다(`with_display`는 배치·격자 정리·설정 적용·효과 하기에만). **한 것(키트·표)**(2026-10-13): [셸 키트](#흐름)(`motion.rs`의 `Scroller`·`Reveal`·`banded`·`Slide::aim`, `touch.rs`의 `TouchTrack`·`LongPress`)를 독 줄, 알림 목록, 홈 앱, 전체 격자 밀기, 빈 칸 올리기, 그리터 고르기, 패널·배너 나오기, control center 키보드 메뉴, 독 숨기기, 길게 누르기 여섯 곳(독, 전원 항목, 오버뷰 타일과 닫기 단추, OSK 420 ms, 칸 선)에 썼다. notify의 `Axis`가 없어지고 OSK·홈의 손으로 짠 슬라이드가 `Slide`가 됐다. 홈 끌기를 `overview::shell_touch`에서 `home.rs`의 `HomePan`으로 옮겼다. [표면 표](#흐름)(`surfaces.rs`: `SurfaceId`와 `SURFACES`, 그리기·차지·틱·움직임이 이 표를 돈다, layer 네 층과 모달 자리). `draw.rs` 도우미. 프레임마다 레이아웃(`Memo`: 독, 워크스페이스 줄, 격자 단추, 알림 목록)과 히트 테스트를 `self.frame`으로(독, 타일, 빈 칸). headless(1520x952, 창 여섯, 독과 오버뷰를 48번, 디버그 빌드)에서 프레임 만들기 p50 6.9 → 4.2 ms, p90 약 9.7 → 5.6 ms, 오버뷰 부분 1.33 → 0.88 s, 창 부분 0.41 → 0.20 s(독 부분은 그리기라 그대로). 바뀐 동작: 그리터의 사용자·세션 목록이 던지면 미끄러진다. 홈을 옆으로 밀거나 터치가 취소되면 홈 스크롤을 놓는다(전에는 잡힌 채 남아 계속 다시 그렸다). 남은 것: 시계·날짜 머리 | 중간 |
| 6 데스크톱 관문 | 포커스 중재와 포인터 다시 계산, 셸 프로필, layer-shell, 모달로 session-lock, screencopy, 작은 프로토콜들. input-method-v2는 따로(키 경로 하나로, 한글과 IM 배타, Smithay 포크). 패키징과 배포판 전제 빼기([desktop-nixos.md](proposals/desktop-nixos.md)). **한 것(패키징)**(2026-10-13): `/usr`·Debian 가정을 XDG·PATH·NSS로(세션 목록은 `$XDG_DATA_DIRS`의 `wayland-sessions`(`desktop::files_in`), 사용자는 `getpwent`, `pixmaps`, `$TZDIR`), 터미널은 `terminal` 동작과 `terminal.rs`(`$TERMINAL` → `xdg-terminal-exec` → 알려진 목록), 세션의 systemd·D-Bus 일은 `session_env.rs`(직접·uwsm이면 `uwsm finalize`·`--no-session-env`), `flake.nix`·`nix/package.nix`(subline·subline-settings만, Smithay `outputHashes`)·`nix/module.nix`(세션 엔트리, 포털, polkit 에이전트 유닛, greetd 로그인 화면, uwsm 엔트리), [설치 문서](install.md). **한 것(프로토콜)**(2026-10-13): 화면 캡처(wlr-screencopy v3, ext-image-copy-capture의 디스플레이·창 소스)를 프레임 단계(`capture.rs`: `Captures`에 기다렸다가 그 출력의 프레임에서 백엔드 렌더러로 다시 그려 shm 버퍼에 읽어 넣기, 클라이언트마다 손상 추적)로, foreign-toplevel(ext 목록, wlr 관리: 활성화·닫기, 루프마다 맞추기), xdg-decoration(언제나 서버 쪽, 그리지 않음), ext-idle-notify(직접, 알림마다 타이머 하나), pointer-constraints·relative-pointer(`pointer_by`가 잠금·가둠을 지킨다), cursor-shape, ext·wlr data-control, xdg-foreign, xdg-dialog, single-pixel-buffer, content-type. IPC `version`의 `protocols`, [프로토콜](design/protocols.md), 포털 설정의 스크린샷·화면 공유를 xdg-desktop-portal-wlr로. 남은 것: layer-shell, session-lock, dmabuf 캡처, security-context(뒤에 모두 했다, dmabuf 캡처 빼고). **한 것(입력기)**(2026-10-13): 키 경로를 하나로(`key_input`의 순서: 시스템 키, 바인딩, 패널, Esc, 그다음 `text_owner()` 한 번: 셸 입력칸·외부 입력기·내장 한글·앱. 떼는 키는 누른 곳으로: `Keys.suppressed`·`grabbed`), input-method-v2를 `protocols/input_method.rs`에 직접(Smithay의 것은 Smithay의 text-input에 묶여 우리 text-input 서버와 못 쓴다): 활성은 `input_method_sync`가 text-input의 활성·포커스와 `keyboard.input_method`(auto·builtin·external)로 정하고, 잡기에는 키맵·반복·modifier, 팝업은 커서 사각형 밑에 놓아 창 바로 앞에 그린다(그리기 순서의 훅은 창 고리 안 한 줄, 프레임 콜백은 `send_frames` 한 줄, 커밋은 `commit` 한 줄). virtual-keyboard는 포크의 것에 `input_forward`로 앱에 바로(`protocols/virtual_keyboard.rs`). OSK는 외부 입력기가 키를 받는 동안 글자를 키로 보낸다 **한 것(관문)**(2026-10-13): wlr-layer-shell(`layers.rs`, `protocols/layer_shell.rs`: Smithay의 디스플레이마다 지도, 네 층을 표면 표의 줄에, 배타 영역을 `insets()` 네 변에, 위 변의 바를 스트립 밑에 매달기 \[잠정\], 손가락은 overlay가 패널 다음·top이 독 다음, 히트는 `surface_under` 하나, 팝업, 프레임 콜백·presentation), ext-session-lock을 모달로(`lock.rs`, `ModalKind { Greeter, Lock }`, 흩어진 `greeter.is_some()`을 `modal()`로, 디스플레이마다 잠금 표면이나 검정, 모든 디스플레이가 그린 뒤 확인, 클라이언트가 죽어도 잠긴 채, IPC 셸 동작 거절), 키보드 포커스 중재(`keyboard_focus.rs`의 `keyboard_owner`)와 포인터 다시 계산(포커스가 바뀔 때와 클릭 전, 옮기지 않음), 셸 프로필(`shell.strip`·`dock`·`osk`·`edges`, `notifications.server`, 인식기의 `edges`), IPC 상태의 `work_area`·`locked`, 시험 `tests/desktop.rs`(최소 클라이언트 `tests/common/shell.rs`). 남은 것: dmabuf 캡처, ~~security-context~~(했음: 제한된 클라이언트에 특권 전역을 숨긴다, `protocols/security_context.rs`·`unrestricted`), ~~옆 배타 영역에서 리본의 스크롤 끝~~(했음), 거울 디스플레이의 layer 표면, 자체 잠금 화면(미결) | 중간 |
| 7 설정 앱 (했다) | `widgets.rs`·IPC 도우미(`ipc.rs`)·앱 고르기(`installed.rs`) 하나로, `SystemPage`(`system.rs`), 페이지 표에 빌더 함수와 `PageCtx`, `knobs`를 `Control`과 `rules.rs`로 나누기, 모델/뷰 하위 모듈, `Window::build`와 `BindingDialog` 나누기, 이름 맞추기. 0단계의 power 겹침과 동작 표 하나도 여기서 했다 | 낮음~중간 |
| 이름 맞추기 (했다) | 개념을 뽑아낼 때 바꾸지 못한 이름을 [용어](#용어-잠정)대로. **한 것**(2026-10-13): 배치 모델 `Ribbon<W>`(`ribbon.rs`) → `Layout<W>`(`layout.rs`, 별명 `grids::Layout`을 없애고 `Layout<Window>`), 셸 화면의 `Layout` 셋 → `GreeterLayout`·`CcLayout`·`MediaLayout`, 함수의 `screen` → `display`(`grid_of_display`, `with_display_at`, `add_display`, `display_key`, `touch_displays`, `osk_display` …), `primary_output`·`is_primary`·`main_view` → `main_output`·`is_main`·`main_viewport`, `desks_animating`·`desks_tick` → `displays_*`, 스트립의 `DESK_*` → `BOX_*`, 제스처의 `Bound` → `GestureBound`(프로토콜의 둘은 `BoundMethod`·`BoundManager`), `Desk.settled` → `last_rest`. IPC 이름(`View::Ribbon`, `primary`, `workspace`·`active_workspace`)과 설정 키는 그대로 두고 뜻을 주석에 적었다. 동작은 그대로다 | 낮음 |
