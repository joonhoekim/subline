# 코드 구조

[← 설계 문서](design.md)

설계 문서가 "무엇을 하는가"라면 이 문서는 "코드가 어떻게 나뉘어 있는가"다. 처음 읽는 사람과 에이전트가 어디를 열어야 하는지 알게 하는 지도이고, 지금의 코드와 맞아야 한다. 2026-10-13의 점검과 그 뒤의 리팩터링(0~7단계, 이름 맞추기)이 왜 이렇게 했는지는 [기록](architecture-log.md)에, 두 리뷰의 결론은 [리뷰](architecture-review.md)에 있다. 이 문서의 구조 결정은 따로 적지 않으면 \[잠정\]이다.

## 크레이트

```mermaid
graph LR
  compositor["subline<br/>컴포지터"]
  settings["subline-settings<br/>GTK4 설정 앱"]
  config["subline-config<br/>설정 표·동작의 글 Label<br/>bind: 키에 묶인 것의 글 Bound·키 조합 Combo<br/>displays.toml·배치 계산<br/>file: 경로·원자적 쓰기·감시, Folder·Chosen: 사용자 파일 폴더와 고른 파일<br/>pip: 화면 속 화면 규칙<br/>lock_style·osk_shape·look_file·osk_skin·sound_pack: 잠금 모양·키보드 모양·모양 묶음·키보드 스킨·사운드팩 파일"]
  ipc["subline-ipc<br/>요청·응답·이벤트, 클라이언트<br/>동작 표 Action<br/>소켓 이름 SocketName·newest_socket<br/>모듈: request·response·state·perf·action·event·socket, 이름은 모두 크레이트 뿌리에서 다시 내보냄"]
  gesture["subline-gesture<br/>터치 인식기·엣지·속도·스프링<br/>터치패드 Touchpad"]
  osk["subline-osk-layout<br/>OSK 배열·히트<br/>Arrangement: xkb keymap 따르기·모양 Shape<br/>shape: 모양 파일 읽기, layouts/: 내장 배열 TOML<br/>모듈: board·keymap·layout·alternates·shape, 이름은 모두 크레이트 뿌리에서 다시 내보냄"]
  hangul["subline-hangul<br/>두벌식 오토마타"]
  sysinfo["subline-sysinfo<br/>/proc·sysfs 읽기: CPU·메모리·디스크·네트워크<br/>블루투스·rfkill·온도·배터리·밝기·GPU"]
  check["subline-check<br/>uinput 주입·잠금 클라이언트<br/>실기기 검사<br/>live/: 시험의 틀·보고서·조용한 단계·운전 단계(drive/ 주제별)·주입기 서버·화면 그림"]
  i18n["subline-i18n<br/>언어 고르기·Fluent 카탈로그·tr!"]
  layoutc["subline-layout<br/>배치 모델 Layout&lt;W&gt;: 격자의 칸과 bsp 타일<br/>세션 저장 형식·복원 규칙"]
  geom["subline-geom<br/>점·크기·사각형·여백·Rotation"]
  grid["subline-grid<br/>격자 칸의 이웃·가운데 맞추기<br/>방향으로 타일 고르기"]
  motion["subline-motion<br/>Motion·Slide·Scroller·Reveal·Camera"]
  desktop["subline-desktop<br/>.desktop·XDG 디렉터리·PATH·터미널<br/>그림 읽기·시계 글·theme·xkb 배열 목록"]
  look["subline-look<br/>모양 묶음: 팔레트·부품·지금 묶음<br/>내장 묶음과 사용자 묶음 파일"]
  calendar["subline-calendar<br/>vdir·iCalendar 읽기·반복 펼치기<br/>달의 6주"]
  countdown["subline-countdown<br/>타이머·스톱워치 Countdowns: 부팅 이후 시각 Boot<br/>벽시계로 저장·읽기"]
  power["subline-power<br/>화면·잠금·잠의 상태 기계 Policy<br/>사건 → 다음 상태와 효과<br/>light: 자동 밝기의 곡선과 사람의 조정"]
  color["subline-color<br/>색온도 → 이득·행렬 곱·CTM S31.32·LUT<br/>야간 조명의 시간·바뀌는 동안 Fade"]
  services["subline-services<br/>NetworkManager·BlueZ·pw-dump가 말하는 것<br/>Wi-Fi 망·블루투스 기기·소리 장치의 목록<br/>nm·bluez: 묻고 기다리는 호출(읽기·연결·페어링)"]
  compositor --> config & ipc & gesture & osk & hangul & sysinfo & i18n & layoutc & geom & motion & desktop & calendar & countdown & power & color & services & look
  settings --> config & ipc & sysinfo & i18n & desktop & services & look
  config --> ipc & i18n & geom & osk & gesture
  layoutc --> grid & geom
  grid --> geom
  motion --> gesture
  desktop --> i18n
  check --> ipc & gesture
```

Smithay에 기대지 않는 크레이트(config, ipc, gesture, osk-layout, hangul, sysinfo, i18n, layout, geom, grid, motion, desktop, calendar, countdown, power, color, services, look, tutorial)는 백엔드 없이 시험한다. config는 gesture에 기댄다: 설정 표의 엣지 구역 키(`EdgeKnobs`)와 세·네 손가락 키는 `subline_gesture`의 `Edge`·`Zone`·`EdgeZone`·`Gesture`에서, 인식기 값의 기본은 `Config::DEFAULT`·`PadConfig::DEFAULT`에서 온다. sysinfo는 읽을 뿌리(기본 "/")를 받아 시험에서는 가짜 파일 나무를 읽는다. 백엔드에 기대지 않는 로직은 크레이트로 뺀다: 설정 앱과 나누는 것, 그리고 Smithay가 없는 곳(macOS 같은 다른 플랫폼)에서도 다시 쓸 모델이다. 배치 모델(`subline-layout`, 세션이 저장하는 그 형식도: `session`의 `Saved*`와 복원·저장 규칙 `Session<W>`, 격자에서 읽는 것은 트레이트 `session::Grids`), 기하(`subline-geom`: `Point`·`Size`·`Rect`, 수 타입을 인자로 받고 기본은 `i32`, `Insets`, `Rotation`), 격자의 위상(`subline-grid`: 칸 번호와 `Grid`의 `cell_of`·`beside`·`towards`, 격자 모양이 바뀔 때 칸을 옮기는 `centred`·`cell_from`, 타일 사각형 위의 `neighbor`·`entered`, `Dir`. 수 타입은 `i32`나 `f64`라 macOS의 `CGRect`로도 부른다. `Layout`과 세션 복원이 이것을 부른다), 움직임(`subline-motion`: `Motion`·`Slide`·`Scroller`·`Reveal`·`banded`·`Camera`, 시간 곡선 `Ease`(베지어나 이름 붙은 함수 `Curve`)와 이름으로 고르는 `named_curve`, 물러남 `dip`, 설정에 기대지 않아 `Camera::new(줌)`), 데스크톱의 바깥 것(`subline-desktop`: `.desktop` 읽기와 XDG 디렉터리, `on_path`, 터미널 고르기, 그림 읽기, 시계와 날짜의 글, `theme`), 달력(`subline-calendar`: vdir의 달력과 그 일정을 기기의 시각으로 펼친 `Occurrence`, 달의 6주 `grid_start`. 시간대는 인자라 시험이 기계의 것에 기대지 않는다), 전원 정책(`subline-power`: `Policy`가 지금 상태와 시각과 사건(`Event`)을 받아 다음 상태와 효과(`Effect`) 목록을 돌려준다. 시계를 읽지 않아 시험이 시각을 넣는다. 자동 밝기의 곡선과 사람의 조정 `light::Auto`도 여기다), 화면의 색(`subline-color`: 색온도의 이득, `Matrix`, 반전까지 하나로 `Look`, 야간 조명의 `Schedule`과 `Clock`, 바뀌는 동안의 `Fade`, 커널이 받는 CTM과 LUT, 컬러 피커의 형식 `picked`), 둘러보기(`subline-tutorial`: `steps.toml`의 장과 단계, 판정 `Cond`와 셸의 사실 `Facts`, 걸음 `Walk`, 진행 파일 `Progress`(격자 방식이냐에 따라 맞는 단계만 센다), 동작의 키·가장자리·제스처 `how`와 단계가 말하는 길 `ways`, 그림의 배치 `keys`·`space`. 모듈은 model·walk·progress·ways·figures·words이고 이름은 모두 크레이트 뿌리에서 다시 내보낸다. 컴포지터의 카드와 설정 앱의 페이지가 같은 것을 쓴다), 시스템 서비스가 말하는 목록(`subline-services`: 접속점을 이름마다 하나로 묶은 Wi-Fi 망과 보안·비밀번호 규칙·새 연결의 설정 `wifi`, `GetManagedObjects`에서 읽은 어댑터와 기기와 그 차례 `bluetooth`, pw-dump의 싱크·소스·기본값 `audio`, 무선을 켜고 끈 뒤 거기 닿기까지 따라가는 `radio`(`Phase`, 읽은 것을 받아 기다림·끝·실패를 정하는 `Follow`, 장치 상태로 Wi-Fi의 단계를 정하는 `wifi::phase`). 설정 앱과 control center가 같은 것을 쓴다. 서비스를 읽는 일은 각자의 것이다: 설정 앱은 비동기 zbus, 컴포지터는 제공 층의 스레드)이 나갔다. 셸 화면의 모델(손가락, 알림, 패널, control center, 격자)은 컴포지터에 남는다: macOS 쪽(rift-grid)은 제 것을 갖는다. 컴포지터는 `main.rs`의 한 묶음에서 옛 모듈 이름으로 부른다(`use subline_desktop::{self as desktop, picture, terminal, theme, time}`, `use subline_layout::{self as layout, bsp}`, `use subline_motion as motion`). 컴포지터는 경계에서 `geom.rs`의 `to_smithay()`·`to_geom()`으로 Smithay의 타입과 바꾸고(둘 다 남의 타입이라 `From`을 둘 수 없다), 여백을 뺀 Smithay 사각형은 `geom::inside`가 만든다. `Rotation`의 Smithay 변환은 `transform.rs`의 `rotation_transform`으로, 설정 `Transform`의 표 하나를 지난다. 컴포지터 전체를 새 타입으로 바꾸지는 않는다. voice는 태블릿 전용이고 패키지(`-p subline -p subline-settings`)에 들지 않는다. check는 살아 있는 세션을 밖에서 몰고 확인하는 도구이고 역시 패키지에 들지 않는다([시험과 검증](testing.md)).

**글과 언어** \[잠정\]: 사람에게 보이는 글은 크레이트마다 `i18n/en.ftl`·`i18n/ko.ftl`(Fluent)에 두고 코드에서는 `tr!("키")`, `tr!("키", n = 3)`로 부른다. 크레이트의 `i18n.rs`는 `subline_i18n::catalog!()` 한 줄이고, 두 파일을 바이너리에 넣으며 시험 하나를 만든다: 두 언어의 키가 같은지, `tr!`이 부르는 키가 다 있는지, 아무도 안 부르는 키가 없는지. 그래서 키는 늘 글자 그대로 쓰고(`format!`으로 만들지 않는다) 고를 것이 있으면 `match`로 쓴다. 언어는 기본으로 시스템 로케일을 따른다: gettext처럼 `LANGUAGE`(목록의 첫 지원 언어) → `LC_ALL` → `LC_MESSAGES` → `LANG`에서 고르고, 없는 언어나 `C`면 영어다. 설정 `appearance.language`(auto·en·ko)가 auto가 아니면 그 언어가 앞선다(`subline_i18n::choose`). 컴포지터는 설정을 읽을 때마다 고르고, 언어가 바뀌면 홈의 앱 목록(`.desktop`의 `Name[..]`도 그 언어로)과 프레임마다의 레이아웃을 버려 다음 프레임부터 새 언어로 그린다. 설정 앱은 창을 그 언어로 다시 만든다. 한국어에 없는 키는 영어로 보인다. 글을 보는 단위 시험은 `with_lang`으로 언어를 정하고, headless 시험(`tests/common`)은 `LANGUAGE=ko`로 띄운다. 설정 파일의 키와 값, 로그, IPC는 번역하지 않는다.

## 컴포지터의 층

이벤트 루프가 들고 있는 것은 `State { backend, sub }`(`state.rs`)다. 루프의 콜백은 `&mut State`를 받아 `state.backend.render(&mut state.sub, output)`처럼 둘을 나눠 쓰고, `State`가 `Subline`으로 deref되어 나머지 코드는 `&mut Subline`을 받는다. Wayland 디스패치는 `Subline`만 받으므로 백엔드가 필요한 요청(dmabuf 가져오기, wlr-output-management 적용)은 `insert_idle`로 디스패치가 끝난 뒤에 한다.

`Subline`에는 `impl Subline`이 파일마다 나뉘어 붙는다. 파일은 모듈이지만 상태는 하나라서 실제 경계는 "어느 필드를 읽고 쓰는가"다. 아래 층은 그 기준으로 그렸다. 셸 화면은 예외로, 제 구조체와 좁은 문맥(`Here`·`Cx`·`Draw`, 아래 [셸 화면](#셸-화면))으로 그리고 틱한다.

```mermaid
graph TB
  subgraph entry["진입"]
    main["main.rs<br/>인자·루프·하위 명령<br/>log.rs: 로그를 제 스레드에서 쓴다"]
    msg["msg.rs<br/>subline msg: IPC 클라이언트"]
    record["record.rs<br/>subline record: 터치 기록"]
    restart["restart.rs<br/>제자리 다시 시작: 같은 PID로 exec<br/>도우미 프로세스"]
  end
  subgraph be["백엔드와 기기"]
    backend["backend.rs<br/>enum Backend: Udev·Headless<br/>BackendCaps·make_output"]
    udev["udev/<br/>mod: 자리(카드·시트)·세션·libinput·이벤트<br/>connectors: 훑기·핫플러그·EDID<br/>render: 출력마다 그리기·pageflip"]
    headless["headless.rs<br/>pixman 또는 --gpu: 렌더 노드의 GLES<br/>흉내 vblank"]
    device["rotation.rs 자동 회전<br/>power.rs 전원 정책의 사건 모으기·효과 하기<br/>brightness.rs 자동 밝기<br/>feedback.rs Cue → 진동·소리·이벤트<br/>haptics.rs 모터"]
  end
  subgraph inp["입력"]
    input["input/<br/>mod: 장치 종류마다 나눠 보내기<br/>keyboard 키 경로·keymap·pointer·touch 정규화<br/>devices 장치와 종류마다 설정·device_keys 시스템 키<br/>touchpad 제스처·switch 덮개·태블릿 모드<br/>tablet 펜: 앱의 tablet-v2나 포인터 흉내·도구 커서·태블릿이 사라질 때<br/>synthetic IPC의 가짜 펜"]
    kfocus["keyboard_focus.rs<br/>키보드 주인·포인터 다시 계산"]
    gesture["gesture.rs<br/>인식기 출력 → 셸 동작"]
    action["action.rs<br/>바인딩·동작"]
    field["field.rs<br/>셸 입력칸"]
    dnd["dnd.rs<br/>끌어 놓기: 잡기·아이콘·놓을 곳<br/>취소·가장자리 머물기"]
  end
  subgraph model["모델"]
    layout["subline-layout<br/>배치 모델, 순수"]
    grids["grids.rs<br/>번호마다 격자: Layout·속한 곳·원래 곳"]
    displays["displays.rs<br/>Display·Desk·손에 든 디스플레이·격자 정리"]
    outputs["outputs.rs·transform.rs<br/>머리·목표·displays.toml"]
    session["session.rs: 파일·타이머·앱 띄우기<br/>subline-layout의 session: 저장 형식·복원 규칙"]
    settingsrs["settings.rs<br/>config.toml 감시·적용"]
    invariants["invariants.rs<br/>규칙 확인, 디버그"]
  end
  subgraph place["배치"]
    state["state.rs<br/>State·Subline<br/>relayout·reposition·layout_here<br/>insets·work_area"]
    fullscreen["fullscreen.rs<br/>전체 화면 창: 자리 덮어쓰기<br/>앞에 그리기·히트"]
    pip["pip/<br/>화면 속 화면: mod 규칙·구석·놓기<br/>place 쉬는 자리·크기, 순수<br/>touch 손가락·두 손가락·탭<br/>grab 앱의 move·resize, 포인터 잡기<br/>draw 그리기·손잡이"]
    drawer["drawer/<br/>서랍: mod 상태·열기·넣기·꺼내기·엣지 끌기·복원<br/>place 엣지와 크기, 순수<br/>touch 줄의 단추·앱의 손가락<br/>draw 줄·창·바탕"]
  end
  subgraph shellsg["셸 화면"]
    surfaces["surfaces.rs<br/>표면 표 SURFACES<br/>Here·Cx·Draw·Fx·Parts·Memo"]
    shell["shell.rs<br/>보기 상태: 홈·칸 화면·오버뷰"]
    screens1["home/ 앱 목록·배치·그리기·키와 검색·앱 메뉴·손가락<br/>overview/ 칸 목록·격자 단추·손가락·그리기·tiles.rs·empty.rs<br/>scene.rs 격자를 카메라로 본 모습<br/>dock/ 배치·손가락·그리기·핸들과 힌트·top bar.rs·status.rs 상단 바의 상태 그림<br/>focus.rs·wallpaper.rs"]
    panel["panel.rs + panel/<br/>그릇·tabs 탭 표 TABS·머리<br/>탭: calendar·monitor(네 모양)·media<br/>tray/: 격자·메뉴·touch·view·ipc<br/>clipboard: 클립보드 기록 패널"]
    notify["notify/<br/>server·model·view·touch·image<br/>attention.rs 주의 요청"]
    cc["control_center/<br/>tiles 타일 표 TILES·items 머리 단추·슬라이더·전원 항목·메뉴의 표<br/>detail 자세히 표 DETAILS·join Wi-Fi 비밀번호<br/>model·view·touch·ipc"]
    screens2["osk/ 화상 키보드: show 자리·보이기, keys 누르기·조합, draw 굽기·그리기, skin 키맵·스킨·모양, menu 메뉴<br/>osd.rs·switcher.rs·launch.rs·cursor.rs<br/>chooser.rs 화면 공유 고르기<br/>capture_mode.rs 캡처 모드<br/>picker.rs 컬러 피커<br/>tour.rs 둘러보기 카드<br/>clipboard.rs 클립보드 기록"]
    modal["greeter.rs·greetd.rs<br/>lock/: mod 자리·client·own·unlock·model·style·draw·clock·notes·thumb·glance·dots·user·pam<br/>모달"]
    layers["layers.rs<br/>layer 표면"]
  end
  subgraph drawsg["그리기"]
    render["render.rs<br/>장면 조립·창"]
    frame["frame.rs<br/>출력마다 다시 그리기·단계·콜백·presentation<br/>pacing.rs 프레임을 vblank 얼마 앞에서 그릴지"]
    paint["text/ 글꼴 고르기·글 Label·모양 래스터·Paint 캐시<br/>icons.rs·bake.rs·draw.rs"]
    stages["gpu.rs GPU 프레임 만들기: 셸·회전·셰이더<br/>turn.rs 회전 캡처<br/>shader.rs 화면 셰이더와 색 단계<br/>user_shader.rs 사용자 셰이더 하나: 변환, 시간<br/>osk/shader.rs 키보드 셰이더 요소<br/>capture.rs 클라이언트 캡처<br/>screenshot.rs 셸의 사진: 디스플레이·모두·창·영역"]
    color["color/<br/>mod: 모양 Look·바뀌는 동안·디스플레이마다 길 Path<br/>drm: CRTC의 CTM·GAMMA_LUT"]
    perf["perf.rs<br/>프레임 계측<br/>latency.rs 펜 표본을 화면까지 따라가기<br/>mem.rs 메모리가 어디 있는지"]
  end
  subgraph common["공통"]
    theme["subline-desktop의 theme·time<br/>색·글꼴·간격·시간 상수·시계"]
    kit["subline-motion·touch.rs<br/>셸 키트"]
    glue["geom.rs Smithay 타입과 바꾸기·사각형의 가운데와 둘레<br/>i18n.rs 글 카탈로그"]
  end
  subgraph proto["protocols/"]
    protocols["mod.rs: Protocols·GLOBALS<br/>프로토콜마다 파일 하나"]
  end
  subgraph outside["바깥"]
    ipcrs["ipc/<br/>mod: 소켓·백프레셔·이벤트<br/>requests: 요청마다 할 일·분류 kind<br/>shell_state: 상태 답"]
    providers["providers/<br/>mod·control·sampler·bluez·trends·media·calendar·files·logind·light<br/>tray/: watcher·menu(dbusmenu)"]
    misc["accent.rs·access.rs·fonts.rs·session_env.rs·xwayland.rs<br/>screencast.rs 화면 녹화(wf-recorder)<br/>subline-desktop: .desktop·picture·terminal"]
    portal["portal/<br/>mod: 스레드·채널·Request·Session<br/>wallpaper·settings·inhibit·shortcuts"]
  end
  main --> backend
  backend --> udev & headless
  udev & headless --> input
  input --> gesture --> shell
  input --> action --> shell
  input --> kfocus
  input --> dnd
  protocols --> dnd
  input --> surfaces
  gesture --> surfaces
  shell --> state
  state --> grids --> layout
  state --> displays
  state --> fullscreen
  state --> pip & drawer
  protocols --> pip & drawer
  gesture --> drawer
  outputs --> displays
  udev & headless --> outputs
  frame --> backend
  frame --> stages
  udev --> color
  stages --> color
  udev & headless --> render --> surfaces
  surfaces --> screens1 & panel & screens2 & modal & layers
  panel --> notify & cc
  screens1 & panel & notify & cc & screens2 & modal -.-> kit & theme & paint
  ipcrs --> action & outputs & state
  msg -.->|소켓| ipcrs
  protocols -->|새 창·커밋| state
  protocols --> layers & modal
  providers --> panel & cc & screens1
  misc --> portal
  settingsrs --> state
  device --> input
```

`protocols/`의 파일: `compositor`, `xdg_shell`, `seat`(끌어 놓기의 Smithay 쪽, 나머지는 `dnd.rs`), `primary_selection`, `shortcuts_inhibit`, `dmabuf`, `activation`, `fractional_scale`, `idle_inhibit`, `idle_notify`, `text_input`, `input_method`, `virtual_keyboard`, `virtual_pointer`, `xdg_decoration`, `xdg_foreign`, `cursor_shape`, `data_control`, `foreign_toplevel`, `screencopy`, `gamma_control`, `image_copy_capture`, `layer_shell`, `session_lock`, `security_context`, `output_management`. 전역 목록과 메모는 [프로토콜](design/protocols.md)에 있다.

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
    protocols : Protocols
    providers : Providers
    input : Input
    gestures : Gestures
    home, osk, notes, osd, cursor, paint, icons : 전역 셸
    recognizer, shell_touch : 전역 입력
    dnd : 앱의 끌어 놓기
    switcher, chooser : Alt+Tab, 화면 공유 고르기
    portal : 포털 백엔드의 채널, 막기, 앱 단축키
    greeter, lock : 모달
    key_focus : 키보드 주인의 재료(창, 누른 layer)
    launched : 실행해 창을 기다리는 것
    feedback : 진동 모터, 키 소리
    dialogs, fullscreen, pip, drawers : 대화상자, 전체 화면 창, 화면 속 화면, 서랍
    settings, session, outputs, frames, captures, shader
    color, brightness, access : 화면 색, 자동 밝기, 글자·커서·움직임
    countdowns : 타이머와 스톱워치
    ongoing_wake : 진행 중의 시간이 다음에 바뀔 때 건 다시 그리기
  }
  class Displays {
    list : Vec~Display~
    at : 손에 든 디스플레이
    keyboard, osk : 키보드와 OSK의 디스플레이
    spare : Box~Desk~ 디스플레이가 없을 때의 셸
    unplugged_grid : 디스플레이가 없을 때의 격자 번호
    mirrors : Vec~Mirror~
  }
  class Display {
    output : 이것으로 찾는다
    builtin, place, slot
    grid : 보이는 격자 번호
    desk : Box~Desk~
  }
  class Desk {
    shell : Shell 보기·whole·독·패널
    scene : Scenery
    last_rest
    tiles, dock, top bar, empty
    highlight, wallpaper, home_baked, moves
  }
  class Scenery {
    camera, motion : 카메라, 칸의 움직임
    cells, comings, grid_cells : 공간에 놓인 칸, 카드, 모든 칸
    overview
  }
  class Grids {
    slots : Vec~GridSlot~ 번호마다
    remembered : EDID마다 마지막 격자
  }
  class GridSlot {
    layout : Layout~Window~
    owner : 지금 속한 디스플레이
    home : 원래 디스플레이 EDID
  }
  class Protocols {
    Smithay 상태와 직접 쓴 디스패치
    popups, remote_pointers
  }
  class Input {
    keys, touches, pen, synthetic_pen, shell_pointer
    devices, touchscreens, touch_device
    keyboard_plugged, keyboard_attached
    switches, touchpad, edge_continue, lag
  }
  class Gestures {
    drag, swipe, edge : 칸 화면 끌기, 셸의 스와이프, 엣지 당김
    top_zone, top_unseen : 위에서 당긴 자리
  }
  class Providers {
    battery, network, bluetooth, audio, power, media, monitor, tray
  }
  State --> Subline
  Subline --> Displays
  Subline --> Grids
  Subline --> Protocols
  Subline --> Providers
  Subline --> Input
  Subline --> Gestures
  Displays --> Display
  Display --> Desk
  Desk --> Scenery
  Grids --> GridSlot
  Display ..> GridSlot : 번호로
```

`Subline`의 필드는 79개다(묶기 전 102개). 한 모듈 무리가 쓰는 필드는 그 모듈의 구조체로 묶었다: `protocols`(`protocols/`), `providers`, `input`(`input/`), `gestures`(`gesture.rs`), `key_focus`(`keyboard_focus.rs`), `launched`(`launch.rs`), `feedback`(`feedback.rs`), 알림의 버스는 `notes.bus`. 맨 위에 남은 것은 여러 곳이 읽는 것(`displays`, `grids`, `settings`, `space`, `loop_handle`, `recognizer`, `frame`)과 화면·기능마다 제 구조체 하나인 것이다.

- **디스플레이와 그 셸**: 디스플레이 하나의 셸 상태는 모두 `Desk`이고 늘 제 `Display.desk`에 있다. 디스플레이가 하나도 없는 동안의 셸은 `Displays.spare`이고 처음 꽂히는 디스플레이가 가져가며, 마지막 디스플레이가 빠지면 그것의 셸이 다시 `spare`가 된다. 디스플레이는 출력으로 찾는다(`Displays::index`·`get`, 차례로 돌 때는 `outputs()`, 모든 셸은 `desks()`·`desks_mut()`). 디스플레이마다인 상태는 `Desk`의 필드뿐이고 나머지는 전역이다.
- **격자**: 모든 격자는 `Grids`에 번호마다 있고 꺼내지 않는다. 디스플레이는 보이는 격자의 번호(`Display.grid`)만 적는다. 셸 코드는 `self.layout()`·`layout_mut()`로 손에 든 디스플레이가 보이는 격자의 `Layout<Window>`(`subline-layout`)를 쓰고, 번호를 아는 코드는 `self.grids.get(g)`·`get_mut(g)`. 격자가 없는 번호(`home`이 없는 자리)도 빈 `Layout`을 갖고 있어 격자를 정리하는 동안 디스플레이가 잠깐 그 번호에 설 수 있다(`grids_settle`이 먼저 모두 비켜 세운다). 창 찾기(`window_for_surface`, `grid_of_window`)는 색인 없이 저장소를 훑는다: 디버그 빌드에서 창 1~40개에 한 번 0.5~1.7 µs라 커밋마다 한 번이면 색인과 그것을 맞출 규칙이 값을 못 한다.
- **손에 든 디스플레이**: 디스플레이를 말하지 않는 코드는 `Displays.at`의 것을 `desk()`·`desk_mut()`·`layout()`·`viewport()`·`insets()`·`mm()`로 읽는다: 보기 상태 바꾸기(`shell.rs`), 제스처(`gesture.rs`), 배치(`relayout`·`layout_here`), 격자 정리, 동작과 IPC, 오버뷰·타일·홈·OSK·layer·잠금의 손가락. 손가락이 하나라도 닿아 있는 동안(`touching()`)은 포인터의 누르기도 다른 손가락도 손에 든 디스플레이를 옮기지 않는다: 손가락의 좌표가 손에 든 디스플레이의 점이기 때문이다. 포인터가 디스플레이를 넘어가기만 해서는 손에 든 디스플레이가 바뀌지 않고(포커스는 전체에 하나), 포인터 밑을 보는 것(`pointer_under`의 `desk_at`, 휠의 `panel_scroll`, 끌어 놓기의 `shell_covers`)은 포인터가 있는 디스플레이의 것을 읽는다. 포커스 표시(`Desk.highlight`)는 키보드 디스플레이가 아니면 `focus.away`만큼만 그린다. 입력은 먼저 `focus_display`로 손가락이 닿은 디스플레이를 키보드 디스플레이로 만들고, 그 밖에서 손에 든 디스플레이는 늘 키보드 디스플레이다. `with_display(출력, f)`·`with_display_at(i, f)`는 이 이름만 잠깐 옮기고, 쓰는 곳은 배치(`relayout`·`reposition`이 디스플레이마다 `layout_here`, 새 격자에 `home_gives_way`), 격자 정리(`take_grid`), 설정 적용과 디스플레이 추가 때의 `shell_changed`, 효과 하기뿐이다.
- **프로토콜**: Smithay의 핸들러는 `protocols/`에 프로토콜마다 파일 하나다. `Protocols::new`가 시작할 때 전역을 모두 만들고(dmabuf 전역만 가져올 수 있는 백엔드, 곧 udev가 렌더 노드가 있을 때 만든다. vkms처럼 없으면 클라이언트는 공유 메모리로 그린다) Smithay가 두는 상태를 `Subline.protocols`에 둔다(팝업의 `PopupManager`와 원격 데스크톱의 가상 포인터 `remote_pointers`도). 핸들러의 `*_state()`는 그 필드를 돌려준다. 시트(`Subline.seat`)와 text-input·input-method의 모델(`Subline.text_inputs`·`input_method`)은 셸과 입력이 늘 쓰므로 바깥에 있다. Smithay에 없는 wlr-screencopy·wlr-foreign-toplevel-management, Smithay의 것이 Smithay의 text-input에 묶인 input-method-v2, Smithay의 것이 루프 상태를 디스패치 상태로 요구하는 ext-idle-notify는 여기서 쓴 디스패치(`Dispatch2`)다. 내놓는 전역의 이름은 `GLOBALS`에 적고 IPC `version`이 돌려주며, 시험이 레지스트리와 맞춰 본다. security-context로 들어온 제한된 클라이언트에는 특권 전역을 숨긴다(`unrestricted`).
- **layer 표면**: 디스플레이마다의 저장은 Smithay의 `layer_map_for_output`(출력의 user data)이고 subline은 따로 들고 있지 않다. 공간에서의 자리는 그 디스플레이 보기의 구석 + 지도의 자리이고, 상단 바가 보이는 동안 위 변에 매달린 표면은 상단 바 높이만큼 내린다(`layers_on`). `insets()`는 상단 바 높이에 지도의 남은 영역(`non_exclusive_zone`)을 네 변으로 더한다(`layer_insets`). `relayout`이 처음에 모든 디스플레이의 지도를 다시 놓고, 커밋은 그 디스플레이의 지도만 다시 놓고 남은 영역이 바뀌면 `relayout`을 부른다. 히트 테스트는 `surface_under` 하나다: 잠긴 동안은 잠금 표면만, 아니면 overlay → 화면 속 화면 → top → 창(팝업 먼저) → bottom·background. 전체 화면 창 위에서는 top이 빠진다(`layers_over`). 포인터는 `pointer_under`가 그 위에 보기를 얹는다(칸 화면이면 `surface_under`, 홈·오버뷰는 overlay·화면 속 화면·top만, 그리터 위는 없음).
- **모달**: 그리터와 잠금은 한 모달 상태다(`Subline::modal() -> Option<ModalKind>`, 잠금이 먼저). 입력·홈·제스처·표면 표가 모두 이것을 본다. 상태는 각자 갖는다: 그리터는 `Subline.greeter`(greetd와는 `greetd.rs`. 비밀번호는 셸 입력란 `field::Purpose::Password`에 치지만 그 글은 처음부터 잠금과 같은 `Secret`이다. 모든 디스플레이가 같은 그리터를 제 크기로 그리고, 잠금 화면 E의 문법대로 `lock::draw`의 `Item`(묶음의 큰 숫자는 `Item::Figures`)을 쌓아 같은 `lock::draw::elements`로 그린다. 고른 사용자의 묶음 `Greeter.look`을 `looks.rs`의 `look_follow`가 그리터 자신의 것보다 앞세운다. 세션 쪽은 `look_share`가 공유 디렉터리에 남긴다), 잠금은 `Subline.lock`(`lock::Lock`: 단계 `Phase`(풀림, 풀려 흐려지는 `Leaving`, 잠김 `Held`: 자리를 채운 것 `Holder`(자체·클라이언트·기다림·대신 섬·깨짐), 모든 디스플레이에 보였는지 `Showing`(잠긴 프레임을 보낸·보인 디스플레이를 든 `Pending`, `Shown`), 검정 위에 비치는 정도 `shown`). 다른 모듈은 `locked()`·`holder()`·`own()`으로 묻는다. 클라이언트의 것 `lock::Client`(잠근 클라이언트, 확인을 기다리는 `SessionLocker`, 디스플레이마다 잠금 표면), 자체 잠금의 풀기 `lock::Unlock`(단계 `Stage`: 검사하는 동안과 틀린 동안은 검사에 간 글자 수를 든다, 지우는 비밀번호 버퍼 `Secret`, 칸의 당김 `Reveal`, 틀린 횟수), 검사기 `Authenticator`). 잠금은 모든 디스플레이가 잠긴 프레임을 보인 뒤(`frame_shown` → `lock_shown` → `lock_confirm`) "잠김"이고, 그때 클라이언트가 `locked`를, 정책이 `LockShown`을 듣는다. 잠근 클라이언트가 죽으면 자체 잠금이 대신 서고, 자체 잠금이 패닉하면 검게 잠긴 채다. 잠긴 동안 IPC의 셸 동작은 거절한다(`lock`·`suspend` 동작만 받는다). 검정 바탕은 첫 잠긴 프레임부터 불투명하고 그 위를 채우는 것만 `Held.shown`(`Reveal`)만큼 흐리게 그린다. 자체 잠금의 구석에는 전원 메뉴가 선다(`lock/power.rs`의 `PowerMenu`: 열렸는지, 쥔 손가락과 그 손가락이 길게 누르는 줄. 모양이 낸 `Item` 앞에 제 것을 얹고, `lock_own_touch`가 풀기 칸보다 먼저 손가락을 묻는다). 풀면 `lock_release`가 자체 잠금의 풀기 칸 모습(`Panel`, 비밀번호 버퍼는 가져가지 않는다)이나 검정을 `Phase::Leaving`에 남기고, 모달이 아닌 동안 `Modal` 자리가 `lock_leaving_elements`로 세션 위에 흐려 그린다(입력은 이미 세션의 것이다).
- **전원**: `Subline.power`(`power::Power`)가 정책 `subline_power::Policy`와 그 knob, 다음 유휴 단계의 타이머 하나, 시험이 앞당긴 시각, 막는 표면, logind 스레드로 가는 명령 줄을 갖는다. 입력(`power_input`), 전원 키, 덮개(`switches_displays` 뒤), logind 신호, 동작, 잠금의 보이기·풀림이 `power_event`로 정책에 들어가고 효과는 `power_do` 한 곳에서 한다(밝기, `set_display`, `lock_start`, logind 명령). logind 스레드는 덮개의 막기를 늘, 전원 키의 막기를 `power.key_logind`대로(`KeyLogind::takes`에 logind의 `HandlePowerKey`를 넣어) 쥐고, 듣는 세션의 id를 알린다(상태의 `power.session`, 기기 검사가 그것으로 `loginctl unlock-session`을 한다).
- **화면 색**: `Subline.color`(`color::Color`)가 knob(`subline_color::Knobs`), 지금 모양에서 목표 모양으로 가는 `Fade`, 디스플레이마다 백엔드가 찾은 것(`Hardware`: CTM이 있는지, 감마 LUT와 디감마 LUT의 크기)과 클라이언트의 감마 램프를 갖는다. 설정이 바뀔 때와 30초마다 `color_aim`이 기기의 시계로 목표를 다시 정한다. 디스플레이가 행렬을 무엇으로 보일지(`Path`: CTM, LUT, 셰이더, 없음)는 `Hardware::path` 하나가, 화이트 포인트의 곡선을 어디에 걸지(`Curve`: 디감마 LUT, 감마 LUT, 셰이더, 없음)는 `Hardware::curve` 하나가 정하고(곡선은 늘 행렬 앞이다), udev의 그리기(`udev/render.rs`)가 프레임마다 `color::drm::Crtc::apply`로 CRTC 속성을 맞추며(바뀐 것만, 바뀌는 동안 50 ms 간격), 셰이더 쪽은 `shader_pass`가 색 단계(`shader::Tint`)를 붙인다. 바뀌는 동안은 `is_animating`이 참이라 프레임이 이어진다. wlr-gamma-control의 제어는 `protocols.gamma_control`(디스플레이마다 하나)이 들고 램프는 `Color`에 둔다.
- **진동과 소리**: 셸의 부분은 일어난 일만 `feedback::Cue`(Tick, Tap, Done, Refused, Key, VolumeChange)로 말한다(`Subline::cue` 또는 `Fx::Cue`). `Cue::outs`가 설정을 보고 진동(`haptics::Pattern`)과 소리, 그리고 각각의 `Event::Feedback`(켜져 있는지와 함께)을 정하고, `cue`가 한다: 진동은 `haptics.rs`의 모터, 효과음은 제공 층(`providers/sound.rs`, 제공 층이 없으면 바로), 키 소리(`Cue::Key(Class)`)는 고른 소리(`feedback::KeySounds`가 팩에서 고른 `Samples`)와 크기만 제공 층의 키 소리 스레드(`providers/keysound.rs`)에 보낸다. 그 스레드는 libpulse-simple을 실행할 때 열어 스트림 하나에 섞어 쓰고, 키보드가 올라와 있는 동안과 내려간 뒤 3초 열어 둔다. 키 소리 팩은 `subline_config::sound_pack`(분류 `Class`, 합성한 내장 팩).
- **타이머**: `Subline.countdowns`(`countdowns::Countdowns`)가 `subline_countdown::Countdowns`(부팅 이후 시각 `Boot`로 잰 타이머와 스톱워치)와 다음 끝의 calloop 타이머 하나를 갖는다. 바뀔 때마다 `$XDG_STATE_HOME/subline/countdowns.json`에 벽시계로 남기고 시작할 때 읽는다. 시계는 들어오는 자리에서 한 번 읽어(`countdowns_now`: 부팅 이후·벽시계·루프, 시험이 전원 정책의 시계를 앞당긴 만큼 더해) 넘긴다. 끝나면 `countdowns_due`가 먼저 정책을 깨우고(`Screen(true)`: 타이머가 아직 잠자기를 막는 동안 유휴 시간을 되돌린다) 타이머마다 긴급 알림(단추 "다시", 다 찼으면 거절 신호와 경고, 알림은 남는다)을, 함께 끝난 것에 한 번 `Cue::TimeUp`(진동 두 번, `alarm-clock-elapsed` 없으면 `complete`)을 낸다. 이벤트 루프의 시계는 잠자는 동안 멈추므로 `PrepareForSleep(false)`와 시험의 `Advance` 뒤 `countdowns_again`이 다시 건다. 도는 타이머는 `power_sync`의 잠자기 막기에 들고(유휴 잠자기만), IPC로 바꾸는 것은 사람의 입력으로 센다. 읽지 못한 파일은 `countdowns.json.bad`로 비켜 두고 덮어쓰지 않는다. IPC는 `Request::Countdown`, 상태의 `ongoing`.
- **진행 중**: `ongoing.rs`가 녹화, 타이머, 스톱워치, 진행률 알림을 한 목록(`OngoingRow`, 프레임 시각의 `ongoing_rows(at)`)으로 만들고, 상태의 `ongoing`도 이것이다. 시간이 보이는 곳(나온 패널의 띠, 타이머 탭. 탭의 스톱워치는 10분의 1초마다, 상단 바의 칩)이 있고 화면이 켜져 잠기지 않았으면 `ongoing_tick`(페이지 틱)이 보이는 글이 다음에 바뀌는 때(`next_change`)에 다시 그리기를 한 번 건다(`Subline.ongoing_wake`). 보이는 곳이 없으면 걸지 않는다. 상단 바의 칩은 `TopBarFacts.chip`(`ongoing::chip`: 녹화를 뺀 맨 위 줄의 짧은 글과 나머지 수)이고, `TopBar::layout`이 가운데 묶음의 알림 개수 앞에 가장 넓은 글(`chip_widest`)에 맞춘 고정 폭으로 두며 숫자는 `draw::tabular`로 같은 폭이다. 누르기는 `chip_at`으로 `top_tap`과 `click`(`TopBarClick::Ongoing`)이 받는다.
- **자동 밝기·보기 쉽게**: `Subline.brightness`(`brightness::AutoBrightness`)가 `subline_power::light::Auto`와 제공 층의 조도 스레드(`providers/light.rs`, 켜져 있고 화면이 켜진 동안 `ClaimLight`)를 갖고, 빛이 오면 0.1초마다 한 걸음씩 `providers.set_brightness`로 간다. 전원 정책이 어둡게 하거나 끈 동안(`Power::screen_on`이 거짓)은 서 있다. `Subline.access`(`access::Access`)는 글자 크기(`Paint::set_text_scale`, 바뀌면 글 캐시를 비우고 화상 키보드를 다시 굽는다), 커서 크기, 움직임 줄이기(`subline_motion::set_pace`: 모든 스프링의 각진동수에 곱한다)를 셸에 적용하고 gsettings로 앱에 알린다(`accent.rs`의 `gsettings_set`).
- **끌어 놓기**: 앱이 시작한 끌기는 Smithay의 `DnDGrab`이 포인터나 손가락을 잡고 하고, subline이 더하는 것은 `Subline.dnd`(`dnd::AppDrag`: 무엇을 따르는지 `By`, 손가락의 점, 아이콘과 그 어긋남, 소스가 살아 있는지, 마지막으로 놓을 곳, `dnd.edge_dwell`일 때의 가장자리 머물기 `Dwell`) 하나에 있다. 놓을 곳은 `dnd_under`가 고른다(overlay 층 → 셸이 덮으면 없음(`shell_covers`: 상단 바, 열린 패널, 화상 키보드, 배너, `dock_covers`) → `pointer_under`). 포인터와 손가락의 움직임은 `dnd_moved`를 지나고, 창이 움직이면 `frame_begin`의 `dnd_follow`가 멈춘 끌기에 새 표면을 알린다. 끝은 Smithay의 `DndGrabHandler`(`dropped`·`cancelled`)가 알리는데 이것은 포인터·터치의 잠금 안에서 불리므로 `dnd_ended`는 상태만 지우고 포인터 다시 계산은 idle로 미룬다. 취소는 `dnd_cancel` 하나다(Esc, `dnd_check`가 본 소스의 사라짐, 잠금, 화면 끄기, 세션 멈춤, 디스플레이 빠짐). 가장자리 머물기의 순수한 부분(`edge_of`, `Dwell`)은 단위 시험이 있다.
- **키보드 포커스**: 누가 키보드를 갖는지는 `keyboard_focus.rs`의 `keyboard_owner()` 하나가 정한다(`KeyboardOwner`: 잠금 > 배타 layer > 셸 입력칸 > 눌러 고른 요청형 layer > 키를 받는 화면 속 화면·서랍의 창(서랍은 그 위 대화상자가 먼저) > 창). `relayout`은 포커스된 창을 `Subline.key_focus.window`에 적기만 하고, wl_keyboard 포커스는 `keyboard_focus_update()`가 준다(layer 커밋·사라짐, 잠금·풀기, 누르기도 부른다). 포커스가 바뀌면 `pointer_refocus()`가 커서 자리의 히트 테스트로 포인터 포커스를 다시 보낸다(커서는 옮기지 않는다). 클릭도 버튼 전에 같은 것을 부른다.
- **전체 화면**: 배치 모델은 모른다. `Subline.fullscreen`(창 목록)에 든 창은 `layout_here`가 보기가 칸 화면일 때 제 칸의 보기 전체로 자리를 덮어쓰고 `fullscreen` 상태로 configure한다. `relayout`이 처음에 `fullscreen_settle`로 제 칸의 포커스가 아닌 창(과 격자를 떠난 창)을 목록에서 뺀다. 그리기는 표면 표의 `Fullscreen` 자리가 디스플레이가 칸 화면에 쉬는 동안만 하고(`fullscreen_in_front`), 그동안 `Windows`는 그 창을 건너뛰며 상단 바는 패널이 없으면 숨는다(`top_bar_covered`). 보기가 칸 화면과 오버뷰·홈 사이로 바뀌면 `shell_changed`가 다음 루프에 `relayout`을 건다(`fullscreen_view_changed`, `Desk.fullscreen_laid`).
- **자르기**: 배치 모델은 모른다. `layout_here`는 창을 타일과 앱 최소(`pip::limits`) 가운데 큰 크기로 configure하고, 그것이 타일보다 크면 창의 user data(`TileCut`)에 타일 크기를 둔다. `state::tile_geometry`가 공간의 자리를 그 크기로 자른 것이고, 누름(`window_at`), 오버뷰 타일(`tile_rect`), 포커스 강조, 그리기(`render::window_elements`: 본체만 `CropRenderElement`로 자르고 팝업은 그대로)가 그것을 쓴다. 그리기는 쉬는 동안(카메라 줌 1) 표면이 제 칸(`Desk.scene.cells`, `Scene::cell`) 밖으로 나가는 창도 그 칸으로 자른다(`render::cut`): 옆 칸 창의 CSD 그림자가 지금 보기에 비치지 않게. 칸 안에 다 드는 창은 자르지 않아 스캔아웃 후보 그대로다. 커밋에서 앱의 최소 크기가 바뀌면(`min_size_changed`) `relayout_soon`이다.
- **직접 스캔아웃**: 창의 요소는 `render::window_elements`(격자의 창, 팝업과 창 자신의 표면을 나눠 준다)와 `render::surface_elements`(전체 화면의 창)가 만든다: 창 자신의 표면은 `Kind::ScanoutCandidate`(Smithay `DrmCompositor`가 오버레이·기본 평면에 그대로 올릴 수 있다), 팝업은 `Unspecified`. 격자의 창의 팝업은 그 디스플레이의 모든 창 위에 그린다: 누름이 팝업을 먼저 찾는 것(`window_surface_under`)과 같고, 타일 밖으로 나간 메뉴가 옆 타일의 창에 가리지 않는다. 기기의 프레임마다 `perf::Scanout`이 커서를 뺀 요소의 결과(평면, 형식이 맞지 않음, 실패)를 세어 `perf status`에 낸다. 디스플레이마다 `gpu::Feedback`(렌더 노드의 형식, 그리고 그 CRTC의 기본·오버레이 평면이 스캔하는 형식을 앞세운 스캔아웃 tranche)을 두고, 프레임을 낸 뒤 `frame.rs`가 그 보기의 창마다 평면에 올라갔거나 올리다 실패한 표면에는 스캔아웃 쪽, 아니면 렌더 쪽 피드백을 보낸다(`select_dmabuf_feedback`, 바뀔 때만 간다). 기본 평면에는 swapchain과 다른 형식도 올린다(`ALLOW_PRIMARY_PLANE_SCANOUT_ANY`). 화면 셰이더나 회전 애니메이션이 오프스크린으로 그리는 동안은 평면을 쓰지 않는다. 회전은 요청(`rotation.request`)부터 화면에서 끝날 때(`rotation.turning`)까지 `is_animating`이다: 그것을 시작할 프레임 전에도 IPC의 `animating`이 참이라, 시험이 시간을 기다리지 않는다.
- **이동 곡선과 물러남**: `layout_here`가 쉬는 자리가 뛴 만큼을 `cell_settle()`(`moves.easing`)로 `Desk.scene.motion`에 `shift_by`한다. `display_tick`의 `move_dip`이 틱마다 그 디스플레이의 움직임에서 남은 거리(칸 단위)를 재어 `subline_motion::dip(moves.zoom, 남은 거리)`를 카메라의 물러남 목표로 준다(손가락이 잡고 있으면 곧바로, 아니면 스프링). 칸 화면에서만, 움직임 줄이기가 꺼져 있을 때다. 창·데려가는 창·떠난 격자·빈 칸 표지(`cover_elements`가 `Scene::zoomed`로 놓는다)는 `camera.zoom()`으로 그려져 함께 물러난다. 빈 칸에 내려앉으면 `shell_changed`가 움직임이 멈춘 뒤에 보기를 홈으로 바꾸고(`displays_tick`이 멈춘 디스플레이마다 다시 부른다), 그래서 떠나는 창이 미끄러져 나간다.
- **이동 보이기**: 디스플레이마다 `Desk.moves`(`moves::Moves`)다. 이동 지도 `MoveMap`은 틱마다 그 디스플레이의 (격자, 지금 칸, 모양)을 지난번과 견줘 바뀌었거나 손가락이 화면을 잡고 있으면(`Desk.scene.motion`이 `Drag`) 나타나고, 화면이 멈춘 뒤 `moves.map_ms`가 지나면 사라진다(그때를 `wake_at`으로 깬다. 기다리는 동안은 움직이는 중이 아니라 프레임을 부르지 않는다). 밝은 칸의 자리는 지금 칸에서 `Desk.scene.motion`을 디스플레이 크기로 나눈 만큼 뺀 곳이라 따로 움직이지 않는다. 그리기와 IPC 상태의 `move_map`은 같은 `MoveMap::view`를 쓴다. 오버뷰에 있는 동안과 거기서 나오는 카메라가 움직이는 동안(`Moves.overview`)은 바뀜을 보기만 한다. 격자 바꾸기 `GridFade`는 `show_grid`가 격자를 바꾸기 전에 `moves_leaving`으로 그 디스플레이에 보이던 창과 공간의 자리를 받아 두고, `windows_elements`가 그것을 (1 − 진행)으로 흐리게 공간의 창 뒤에 그리며, 공간의 창은 진행만큼의 알파와 `lean`의 배율로 그린다. 떠난 창은 공간에 없으니 입력과 프레임 콜백은 받지 않는다. 데려가는 창은 `tiles_carry`(동작의 `move-column-*`)가 칸이 바뀐 뒤 `tiles_spring_from`으로 그 창 하나를 그려져 있던 자리에서 스프링으로 보내고 `Tiles.carried`로 적는다. 그동안 `Windows`는 그 창을 건너뛰고 `MoveMap` 자리의 `carried_elements`가 빈 칸의 표지 위에 그린다. 더 갈 칸이 없는 이동은 `move_blocked`(키는 `focus_towards`가 `Layout::focus`의 false로, 손가락은 `swipe_update`가 이웃 없이 러버밴드가 이동 임계를 넘을 때 끌기마다 한 번) 하나로 간다: 틱, `Moves.blocked`(`Blocked`, 막힌 방향과 사라지는 빛, 지도 뒤에 그린다), 키에서는 그 축의 `Desk.scene.motion`을 던져 밀렸다 돌아오게 한다. IPC 상태의 `blocks`(횟수)와 `edge_lit`(빛이 남은 방향)이 그것을 보인다.
- **화면 속 화면**: 배치 모델도 격자도 모른다. `Subline.pip`(`pip::Pip`: 창마다 `Entry`(디스플레이, 구석, 붙지 않을 때의 자리 `free`(움직일 수 있는 폭에 대한 비), 치워 둔 쪽, 그리기를 멈췄는지 `paused`, 앱에 청한 크기, 그려지는 크기의 `Slide` 둘과 쉬는 자리에서 떨어진 `Motion` 둘, 규칙으로 됐는지, 잡혔는지), 키를 가진 창, 손가락, 두 손가락)가 창을 갖는다. 규칙은 `subline_config::pip`(내장 규칙과 `[pip] rules`의 glob)이고 첫 커밋(`pip_rules_check`)과 그 뒤의 제목·app_id 바뀜(`pip_named`)에 한 번 본다(창의 user data `Picked`). 쉬는 자리와 크기의 계산은 순수한 `pip/place.rs`의 `Bounds`(구석이나 `free` 자리, 치워 두기, 던진 곳 `landing`, 붙지 않는 자리 `free_at`, 앱의 최소·최대와 작업 영역 안의 너비)다. 여백(`pip.margin`)과 탭(`pip.tab_mm`)은 `pip_bounds`가 설정에서 읽는다. 그려지는 사각형은 늘 쉬는 자리(지금 크기의 구석) + 움직임이라 크기가 바뀌어도 구석이 붙어 있고, 잡는 동안은 움직임이 손가락까지의 `Drag`, 놓으면 속도를 이은 스프링이다. 공간에는 `pip_place`가 그려지는 자리에 맨 앞으로 놓아 프레임 콜백·출력 enter가 다른 창처럼 가고, `window_at`과 `Windows`는 그 창을 건너뛴다. 히트는 그려지는 크기로 나눠 표면 좌표를 낸다(`pip_surface_under`). 앱의 `move`는 손가락이면 그 손가락(앱은 `cancel`을 듣는다. Smithay의 cancel은 터치 프레임 중에만 나가므로 그 손가락의 제자리 motion을 먼저 보낸다), 포인터면 `PipGrab`(Smithay `PointerGrab`, 놓을 때 `unset`)이 잡는다. 키는 `KeyboardOwner::Window`의 앞에서 `pip_keys_surface`가 가로채고, 다른 곳의 누르기(`focus_at`)나 칸 화면 포커스의 바뀜(`relayout`)이 돌려준다. 치워 둔 창은 `pip_pause_follow`가 `suspended` 상태를 보내고 `send_frames`가 `pip_paused`인 창을 건너뛴다. 닫힌 화면 속 화면은 `pip_owner`(창 바꾸기의 MRU `switcher.recent()`에서 같은 클라이언트, 없으면 같은 app_id)에게 `go_to_window`로 키보드를 넘긴다. 인식기가 앱의 손가락을 거둘 때(`CancelApp`)는 다른 표면처럼 화면 속 화면의 손가락도 놓는다.
- **창의 자리**: 공간(`Space`)에 적는 창의 자리는 어떤 창이든(타일, 대화상자, 서랍의 창, 화면 속 화면) 내용의 모서리, 곧 geometry의 원점이다(Smithay의 관례). 표면은 앱이 둘레에 그린 그림자만큼 그 앞에서 시작하고, 그 자리는 `surface_origin(window)` 하나가 준다. 그리는 쪽과 히트 테스트하는 쪽이 저마다 원점을 빼면 한쪽이 두 번 빼기 쉽다: 서랍의 창과 대화상자, 화면 속 화면이 자리를 적을 때 원점을 미리 빼서, 그림자를 그리는 앱에서 서랍의 입력이 그만큼 어긋났고 대화상자는 그만큼 가운데에서 벗어났다.
- **서랍**: 배치 모델도 격자도 모른다. `Subline.drawers`(`drawer::Drawers`: 서랍마다 `Slot`(누구의 것인지 `Key`: 엣지 구역, 키의 묶음, 없음. 구역과 묶음의 서랍은 처음 쓸 때 생긴다(`drawer_of`), 여는 것은 그 묶음에서 읽는다(`drawer_opens`, 명령은 `opens_command`: 기본 터미널·`subline_desktop::default_app`), 창, 나와 있는 디스플레이, 엣지, 나온 만큼의 `Reveal`, 최대화와 그 `Slide`, 멈췄는지, 청한 크기), 요즘 서랍, 키를 가진 창, 손가락, 엣지가 끄는 서랍, 지난 세션에서 기다리는 창)가 창을 갖는다. 자리와 크기는 순수한 `drawer/place.rs`의 `Bounds`(엣지에 붙거나 가운데, 몫과 최소, 최대화의 틈, 엣지 밖으로 물러난 자리 `drawn`, 손가락이 갈 거리 `travel`)이고 `drawer_bounds`가 설정(`drawer.*`)에서 읽는다. 열고 닫기는 `shown`을 겨누는 것뿐이고(`drawer_open`·`drawer_close`·`drawer_toggle`), 엣지 구역의 끌기(`EdgeAction::Drawer`, `gesture.rs`)는 `drawer_pull_begin`·`drawer_pull`·`drawer_pull_end`가 그 `Reveal`을 손가락에 붙든다. 넣기(`drawer_put_window`)는 창을 격자에서 빼고(`remove_window_anywhere`) 꺼내기(`drawer_take_out`)는 손에 든 격자에 더한다. 열린 빈 서랍은 `new_toplevel`이 격자에 넣기 전에 새 창을 받는다(`drawer_waiting`·`drawer_fill`). `relayout`이 부르는 `drawers_place`가 보이는 서랍의 창을 그려지는 자리에 공간의 맨 앞으로 놓고(그 창의 대화상자는 가운데에), 오버뷰에 든 디스플레이의 서랍을 닫고, 다 들어간 서랍의 창을 공간에서 빼며 `suspended`를 알린다(`drawers_pause_follow`). `window_at`과 `Windows`는 서랍의 창을 건너뛰고, 히트는 `drawer_at`(줄의 단추, 몸, 팝업)과 `drawer_surface_under`가 한다. 줄은 셸의 것(`SurfaceId::DrawerBar`), 몸은 앱의 것(`SurfaceId::Drawer`)이라 표면 표에 두 줄이다. 키는 `KeyboardOwner::Window`의 앞에서 `drawer_keys_surface`가 가로채고(화면 속 화면 다음), 다른 곳의 누르기(`focus_at`)나 칸 화면 포커스의 바뀜(`relayout`)이 돌려준다. 저장은 `session_changed`가 `Saved.drawers`에 싣고, 복원은 `drawers_restore`가 앱을 띄워 `session_window_ready`의 `drawer_back`이 돌아온 창을 넣는다. 독은 `drawers_listed`(창이 들고 엣지 구역에 묶이지 않은 서랍)를 `DockKit.drawers`로 받아 앱들 뒤에 둘째 구분선과 함께 `Item.drawer`가 있는 항목으로 놓는다(키는 앱이 아니라 서랍의 번호라 실행 중인 앱과 합쳐지지 않고, 들어 옮기지 못한다). 탭과 메뉴는 `Fx::Drawer`(`drawer_toggle`)와 `Fx::DrawerTakeOut`으로 나간다. 오버뷰에서 창의 타일을 든 동안(`Tiles::lifted_window_at`, `DockKit.lifted`) 독의 배치에 놓을 자리(`DockLayout.drop`)가 더해지고, 독 위에서 놓으면 `tiles.rs`의 `lift_to_drawer`가 `drawer_free`의 서랍에 넣는다. IPC의 `dock`·`drawer_drop`은 상태 요청이 독의 배치를 물어(`dock_drawers_state`) 채운다.
- **타일과 올 창의 자리**: 배치 모델(`subline-layout`)은 타일에 주는 것을 그대로 든다. 컴포지터는 `tile::Tile`을 준다: 창(`Window`)이거나 올 창의 자리(`Coming(id)`, `launch.rs`가 아이콘으로 연 앱에 만든다). `tile::TileLayout`이 모델의 배치를 감싸 셸이 창을 묻는 곳(`windows`, `active_window`, `add_window`, `remove_window`, `focus_window`, `locate`)에는 창으로 답하고, 타일을 묻는 곳(`tiles`, `active_tile`, `focus_tile`, `locate_tile`, `drop_tile`, `arrange`)에는 타일로 답한다. 타일의 id(`Tile::id`)는 창이 와도 그대로다: 자리를 채우는 창이 그 id를 받는다(`window_id_take`, `coming_fill`). 타일마다의 표현은 타일로 든다: 자리는 `Desk.scene.cells`(창)와 `Desk.scene.comings`(`launch::Carded`: 카드가 있는 타일과 그 칸, 앱), `Scene`의 `tiles`·`rect_of`·`coming_tiles`, 끌기는 `tiles.rs`의 `Lift { tile }`와 `Landing<Tile>`, 놓인 뒤의 스프링과 들린 크기는 id로(`Tiles.shifts`), 포커스 선과 흐림도 타일로(`Highlight`, 오버뷰에서 포커스가 빈 칸이면 선은 그 칸으로: `focus::Mark`, 칸의 자리는 `Desk.scene.grid_cells`, 그리기는 `overview_elements`의 `cell_elements`). 창에만 있는 것(configure, 공간에 놓기, 전체 화면, 화면 속 화면, 대화상자, 텍스트 입력, 배치 복원)은 창을 돌고 올 창의 자리를 건너뛴다. "여기 아무것도 없다"는 타일로 센다(`has_windows`, `grids_prune`, 불변식).
- **창이 오고 갈 때**: `Subline.window_fades`(`window_fades::WindowFades`). 실행 카드 없이 온 창은 `new_toplevel`이 `appear`로 적고(세션 복원 중이 아니면) 첫 버퍼를 그린 커밋에서 `drew`가 `Reveal`을 연다(그때 격자에도 대화상자에도 없으면, 곧 화면 속 화면이면 뺀다). `windows_elements`가 `shown`만큼 흐리고 `grown`만큼 가운데를 축으로 줄여 그린다. 닫힌 창은 `toplevel_destroyed`가 지우기 전에 `window_ghost`로 그 디스플레이의 그려진 자리(`tile_rect`와 `tile_shift`), 카메라 줌과 표면들의 그림을 받는다. 그림은 표면의 `RendererSurfaceState`를 통째로 가져온 것(`Kept`)이라 렌더러가 이미 들여온 텍스처와 버퍼가 남는다. CPU로 그리는 headless는 텍스처가 클라이언트의 메모리를 읽으므로 공유 메모리 버퍼의 픽셀을 그때 복사한다(`Bake::kept_texture`가 렌더러마다 고른다). 클라이언트가 한꺼번에 끊기면 wl_surface가 toplevel보다 먼저 없어지고 그때 렌더러의 훅이 그림을 버리므로, `new_toplevel`이 그 표면에 먼저 단 훅(`window_surface_gone`)이 그 앞에서 가져다 둔다. 지운 뒤 `window_ghost_placed`가 `Desk.scene.motion`의 지금 값을 기준으로 적어, 그 뒤로 칸 화면이 움직이는 만큼 함께 간다. 유령은 공간에 없어 손가락과 프레임 콜백을 받지 않고, 창들 앞, 포커스 선 뒤에 `ShellElement::Kept`로 그린다. 남은 창의 자리는 `tiles_change`(`new_toplevel`, `remove_window_anywhere`)가 바꾸기 전의 `drawn_tiles`로 `tiles_spring_from`한다. 대화상자는 부모의 격자와 디스플레이(`drawn_grid`)로 다루고, 그릴 때와 유령을 받을 때 부모의 `tile_shift`를 쓴다(`dialog_parent`). 대화상자가 다른 크기로 그리면(`dialog_resized`, 창의 user data `DialogSize`) 커밋이 `relayout`해 다시 놓고 화면 크기를 알린다. 전체 화면을 켜고 끌 때(`set_fullscreen`, 칸 화면을 오가는 `fullscreen_view_changed`)는 바꾸기 전에 `window_morph`가 그려진 사각형을 `Morph`로 적고, 그리는 쪽(`windows_elements`, `fullscreen_elements`)이 `morphed`로 그 사각형과 지금 놓인 사각형(크기는 앱에 청한 `laid_size`) 사이를 구하여 `morphed_elements`(버퍼가 덮도록 배율, 잘라 내기 `ShellElement::Morphed`)로 그린다. IPC의 디스플레이 상태 `turning`이 그 진행이다. 앞에 그리던 창(전체 화면)의 유령은 `Ghost.front`로 `fullscreen_elements`가 그린다. 새 크기를 늦게 그리는 창도 그렇게 옮겨 간다(morph): `layout_here`가 보이는 창에 다른 크기를 청하면 `window_resized`가 `Resize`로 적고(움직임 줄이기, 전체 화면, 아직 그리지 않은 창은 빼고) 50 ms(`LATE`) 뒤에 다시 그리게 한다. 그때까지 앱이 그 크기로 커밋하지 않았으면(`drew_asked`: 청한 크기와 앱이 받고 커밋한 크기) 그리는 쪽(`windows_elements`, `carried_elements`)의 `late_elements`가 그려진 사각형에서 놓인 사각형으로 스프링하고, 그 순간의 모습을 텍스처로 구워(`Resize.picture`, `bake_into`) 사각형을 덮고 잘라 그린다. 크기를 받은 커밋 뒤에도 창의 많은 부분을 맡은 표면(넓이의 4분의 1 이상, 브라우저의 내용 하위 표면)의 크기가 바뀔 때까지(최대 1 s, `FOLLOW`) 옛 모습이 덮고 있다가 80 ms(`FADE`)에 걸쳐 살아 있는 버퍼 위에서 사라진다. IPC의 디스플레이 상태 `late`가 그 진행이다. 빨리 그리는 앱(이 태블릿에서는 브라우저도 40 ms 안)에는 아무 일도 없다.

## 규칙

타입이 아직 지키지 못하는 규칙이다. 디버그 빌드에서 `verify_invariants()`(`invariants.rs`)가 `reposition`, `grids_settle`, `add_display`, `remove_display`, `session_start`의 끝과 `relayout`의 끝(디스플레이가 없어 일찍 돌아올 때도)에서 확인하고, 깨지면 깨진 규칙을 모두 적고 패닉한다. 릴리스 빌드에서는 아무것도 하지 않는다. 오른쪽 칸이 누가 지키는지다.

| | 규칙 | 지키는 것 |
| --- | --- | --- |
| 1 | 디스플레이가 있으면 `Displays.at`은 그 가운데 하나를 가리킨다(손에 든 디스플레이). | 확인 |
| 2 | `with_display_at` 밖에서는 손에 든 디스플레이가 키보드 디스플레이다. 새 창은 `self.layout_mut()`, 곧 손에 든 디스플레이가 보이는 격자로 간다. | 확인(앞의 반) |
| 3 | 두 디스플레이가 한 격자를 보이지 않고, 디스플레이마다 제 것인 격자를 보인다. | 확인 |
| 4 | 없다(2026-11-06): 격자 아닌 워크스페이스 방식이 없어져, 모든 격자가 같은 방식이라는 규칙도 없다. 번호는 다른 문서가 가리키는 대로 둔다. | |
| 5 | 각 격자의 모델이 온전하다(`Layout::check`: 칸 수가 줄 × 칸, 칸의 창과 `tiles`의 짝, 분할 비율과 타일이 칸을 겹침 없이 채우는지). `Cell.windows`는 `tiles`에서 나오므로 `tiles`를 바꾸면 `sync()`를 부른다. | 확인 |
| 6 | 창은 한 격자에만 있고 대화상자와 겹치지 않는다. 공간에 놓인 창은 모두 어느 격자에 있거나 대화상자나 화면 속 화면이나 서랍의 창이다. 화면 속 화면 창은 한 번만 있고 격자·대화상자·전체 화면에 없으며, 키를 받는 화면 속 화면 창은 화면 속 화면이다. 서랍의 창도 한 서랍에만 있고 격자·대화상자·전체 화면·화면 속 화면에 없으며, 키를 받는 서랍의 창은 서랍에 있고, 한 디스플레이에 나와 있는 서랍은 하나다. 격자가 없는 번호에는 창이 없고, 창이 있는 격자마다 꽂힌 디스플레이가 있다. | 확인 |
| 7 | 디스플레이는 목록에 한 번, 자리를 가진 디스플레이와 미러가 겹치지 않고, 미러의 원본은 자리를 가진 디스플레이다. 디스플레이마다 기억한 격자는 하나다. | 확인 |
| 8 | `Layout.cell`, `Desk.scene`의 `cells`·`grid_cells`, `Desk.last_rest`는 같은 디스플레이를 다시 배치한 뒤에만 맞다. 오버뷰와 타일 코드가 이것을 읽는다. | 확인 못 함(맞는 값을 따로 알 길이 없다) |
| 9 | 디스플레이마다인 상태는 `Desk`의 필드뿐이다. 입력 상태 가운데 디스플레이마다인 것은 `Desk` 안의 손가락(`tiles`·`dock`의 터치, `shell.panel`의 손가락과 밀기)이고, 인식기, `gestures`(`drag`·`edge`·`swipe`·`top_zone`), `shell_touch`, `input.shell_pointer`, 홈의 스크롤은 전역이다. 전역 입력이 맞는 것은 입력이 먼저 `focus_display`를 부르기 때문이다. | 타입 |
| 10 | `Shell`(보기, `whole`, 독, 패널)은 통째로 디스플레이마다(`Desk.shell`)이고 `Home`은 통째로 전역이다(디스플레이 크기로 구운 텍스처만 `Desk.home_baked`). GTK 앱에 알린 강조색은 전역 `Accent`, 포커스 선은 디스플레이마다 `Desk.highlight`다. | 타입 |
| 11 | 모델(격자, 창 크기, 포커스, 보기)을 바꾸는 코드는 `relayout`을 부른다. 움직임만 바뀔 때는 `reposition`이 창 자리만 옮기고, 디스플레이의 쉬는 자리(`last_rest`)가 `relayout`이 남긴 것과 다르면 `relayout`으로 넘어간다. configure·IPC 포커스 알림·세션 저장은 `relayout`에서만 한다. | 약속 |
| 12 | 창이 놓이는 곳은 `work_area()`, 곧 손에 든 디스플레이의 보기에서 `insets()`(네 변)를 뺀 사각형이다. `Layout::arrange`는 이 사각형을 받아 칸 안의 타일을 나눈다. 격자의 칸은 보기 하나씩 떨어져 있으므로 그 간격(쉬는 자리 `Rest`, 스와이프 한 칸)과 손가락을 픽셀로 바꾸는 `extent`는 보기 크기다. | 약속, 시험 |
| 13 | 프레임마다 레이아웃(`surfaces::Memo`: 독, 오버뷰의 칸 줄과 격자 단추, 알림 목록)은 그 프레임(`self.frame`)과 다시 그리기 요청 수(`layout_stamp`, 화면 안에서는 `Cx.stamp`)가 같은 동안만 쓴다. 다시 그리기를 부르지 않고 배치되는 것을 바꾸는 코드는 `layouts_changed()`를 부른다(알림 카드가 오고 갈 때, 틈이 닫힐 때). | 약속 |
| 14 | 표면 표의 그리기·차지·틱 순서는 오늘 차례 그대로다(앞 틱이 옮긴 것을 뒤 틱이 읽는다). | 시험(`the_orders_are_todays`) |
| 15 | 컴포지터가 읽는 설정 키는 모두 설정 표에 있다. 동작은 표 하나(`subline_ipc::Action`)에만 있다. | 시험(`every_key_the_code_reads_is_a_knob`), 동작은 타입(표가 enum이고 글은 빠짐없는 `match`) |
| 16 | 셸이 프레임마다 하는 그리기는 바뀐 것만 래스터하거나 굽는다 \[잠정\]: 글자와 모양은 `Paint`가 내용으로 들고 있고(홈 글의 그림자도 글과 함께 한 번 래스터한다, `Paint::haloed`), 크기가 계속 바뀌는 큰 둥근 판(패널 배경)은 `draw::rounded_slab`(작은 모양에서 자른 두 끝과 단색 가운데)이라 크기마다 새로 래스터하지 않는다. 홈은 층을 한 번 굽고(`home::Bands`) 스크롤과 키보드는 그 띠를 옮기고 자르기만 한다. 화상 키보드는 판과 키, 글자를 두 텍스처로 굽고 눌린 키·미리보기·팝업만 요소로 그 위에 둔다(`osk::OskBaked`). 상단 바의 상태 그림(`status::Glyph`)은 SVG로 만들어 resvg로 래스터하고 `Paint`가 상태와 배율로 들고 있다. 굽기(`bake.rs`)는 damage 추적 없이 요소를 그대로 그리고, 구운 쪽이 쓴 글자는 `Paint`에서 그 주인(`text::PaintHold`)이 붙든다. | 시험(`the_panel_grows_with_its_page_without_rasterizing_it`, `home_is_drawn_once_and_moved_until_it_changes`, `the_keyboard_is_drawn_once_and_pressed_keys_go_over_it`, `glyphs_follow_the_machine_and_are_drawn_once`), `tools/bench.sh` |

## 흐름

### 입력

```mermaid
sequenceDiagram
  participant B as 백엔드
  participant I as input/
  participant R as Recognizer
  participant G as gesture.rs
  participant S as 표면 표
  participant L as relayout
  B->>I: InputEvent
  I->>I: 키는 key_input, 아래 키 경로
  I->>R: 터치: 0..1로 정규화, 회전 적용
  R->>G: Forward, SwipeBegin, Edge ...
  G->>S: Forward는 차지 순서대로 surfaces_touch
  S->>L: 모델이 바뀌면 relayout
```

- **키 경로**: `key_input`은 떼는 키를 `key_released`로, 누르는 키를 `key_pressed`로 보내고, 누름이 어디로 갔는지(`Press`: 앱, 셸, 셸이 치고 되풀이, 바인딩, 입력기의 잡기, 세션 끝)에 따라 뗌이 갈 곳(`Keys.suppressed`·`grabbed`)과 되풀이를 한 곳에서 정한다. `key_pressed`의 순서는 시스템 키(`system_key`: VT 바꾸기, 세션 나가기, 셰이더 끄기, 끌기 중 Esc) → 잠금 → 단축키를 막은 표면(keyboard-shortcuts-inhibit, 칸 화면에서)이면 그대로 앱으로 → 셸 위에 열린 판(`sheet_key`: 창 바꾸기 줄은 바인딩보다 먼저, 둘러보기 카드의 Alt+Enter·컬러 피커·캡처 모드·화면 공유 고르기는 바인딩이 없는 키만) → 앱 단축키(`portal/shortcuts.rs`, 그 앱의 세션이 살아 있을 때. 떼면 `Deactivated`) → 바인딩(`action.rs`, 기본 단축키 위에 `[keys.bind]`) → 셸의 키(`shell_key`: 열린 패널의 키(Ctrl+Tab, ←·→, 클립보드 패널의 ↑·↓·Enter·Esc), 홈과 오버뷰의 Esc, 홈의 방향키와 Enter) → 글(`text_key`: `text_owner()`)이다. `TextOwner`는 셸 입력칸(`Field`, 늘 내장 한글) · 외부 입력기(`External`, input-method-v2가 잡기를 가진 동안) · 내장 한글(`Builtin`, 앱의 text-input으로) · 앱(`App`) 가운데 하나다. 떼는 키는 누른 곳으로 간다(`Keys.suppressed`·`grabbed`). 잡기가 키를 쥔 채 사라지면 그 키를 떼는 것은 앱으로 간다: 입력기가 돌려준 modifier를 앱이 놓아야 한다(fcitx5는 비활성될 때 반복하지 않는 키를 돌려 떼지 않는다). 키보드 주인이 잠금이면 바인딩 없이 그대로 앱으로, layer면 바인딩 다음 바로 앱으로 간다. input-method의 활성은 `input_method_sync`가 text-input의 활성·포커스와 `keyboard.input_method`(auto·builtin·external)로 정한다. OSK는 외부 입력기가 키를 받는 동안 글자를 키로 보낸다.
- **터치**: 인식기(`subline-gesture`)는 하나이고 디스플레이의 실제 크기(mm)를 쓴다. 엣지·스와이프는 `gesture.rs`가 셸 동작으로, `Forward`는 표면 표의 차지 순서(화면 공유 고르기·캡처·컬러 피커·Wi-Fi 연결 카드 → 배너 → 패널 → overlay 층 → OSK → 모달 → 독 → 화면 속 화면 → top 층 → 타일 → 오버뷰 → 창)로 간다. 처음 차지한 것이 손가락을 갖고 창이 나머지를 받는다. 취소는 손가락을 쥔 모든 표면에 간다: 백엔드의 취소도, 인식기가 앱의 손가락을 거두는 `CancelApp`(키보드 엣지, 세 손가락)도 `surfaces_touch(Cancel)` 하나를 지나므로 새 표면이 손가락을 쥐면 그 `claims`의 `Cancel`만 답하면 된다.
- **장치 종류**: `input/mod.rs`의 `process_input_event`는 화면이 꺼졌을 때 키만 받는 것 말고는 나눠 보내기만 한다: 키보드(`keyboard.rs`: 키 경로와 `keyboard.xkb_*`의 keymap), 시스템 키(`device_keys.rs`: 기기의 버튼과 기능 키, `DeviceKey::of`가 evdev 코드를 가르고 음량·밝기·마이크는 `osd.rs`, 미디어는 제공 층의 활성 플레이어로), 포인터(`pointer.rs`, 스크롤 속도를 곱한다), 터치스크린(`touch.rs`), 장치 목록과 종류마다 설정(`devices.rs`: `PointerConfig::of`가 설정에서 마우스·터치패드의 설정을 고르고 장치에 건다), 터치패드 제스처(`touchpad.rs`: `PadGestures`, 세 손가락 이상은 `subline-gesture`의 `Touchpad`가 인식기 출력으로 바꿔 `handle_outputs`로, 나머지는 pointer-gestures로 앱에), 가장자리에서 스크롤 잇기(`edge_continue.rs`: `EdgeContinues`가 설정이 켜진 동안 터치패드의 이벤트 노드를 libinput 옆에서 읽어 `subline-gesture`의 `EdgeContinue`에 손가락의 자리를 주고, 손가락 스크롤은 `finger_axis`를 지나며 그것이 낸 스크롤이 같은 `pointer_axis`로 나간다. 이어지던 스크롤 뒤의 끝은 앱이 던지지 않게 미뤄 보낸다. `subline msg pad-log`가 켜져 있으면 손가락의 보고, 판정, 보낸 스크롤을 적는다, [입력](design/input.md)), 스위치(`switch.rs`: `Switches`가 덮개·태블릿 모드를 적고 할 일(`SwitchEffect`)을 돌려준다. 덮개는 다음 루프에 `outputs_plugged`가 내장 패널을 끄고 켠다). 펜(`tablet.rs`: tablet-v2를 받은 앱 위에서는 그 앱으로, 셸과 그 밖의 앱 위에서는 포인터로, 펜 끝은 왼쪽 버튼. 위치와 기울기는 내장 디스플레이에 터치스크린처럼 돌려 맞춘다. `Pen`이 이벤트 사이의 것을 든다: 도구가 가까이 있는지(`Range`: 온 적 없음, 안(끝이 닿았는지와 함께, 범위 밖의 끝은 버린다), 그때 떠남. 회전이 기다리는 펜 끝도 이것을 읽는다), 쥔 마우스 버튼, 셸이 다시 그릴 것이 생겼는지(`redraw`: 펜 이벤트는 그때만 그린다), 펜이 보이게 한 커서, 앱 위에 있는 도구와 앱이 정한 도구 커서, 본 도구와 그 태블릿, 사라져 앱에서 치우기를 기다리는 태블릿. `synthetic.rs`는 IPC `pen`이 만든 이벤트를 같은 길로 넣는 가짜 백엔드다).
- **끌어 놓기**: 앱의 끌기 동안 포인터와 그 손가락의 움직임은 `dnd_moved`가 놓을 곳을 정하고, 마우스 버튼은 상단 바와 셸 화면에 가지 않으며, 다른 손가락은 키보드를 옮기지 않는다. Esc는 키 경로의 시스템 키 다음에 끌기를 취소한다.
- **입력판**: 입력판이 떠 있으면(`input_pad_display`) 그 디스플레이에 닿은 손가락은 인식기와 디스플레이 포커스를 거치지 않고 `input_pad_touch`로 간다. 키보드 칸은 그 디스플레이를 손에 든 채(`with_display_at`) OSK에, 터치패드 칸은 `input_pad/trackpad.rs`(손가락 → 포인터 이동·버튼·스크롤·세 손가락 이상의 터치패드 몸짓, 순수 상태 기계)를 거쳐 `pointer_by`·`pointer_button`·`pointer_axis`·`pad_gesture`로 간다. 포인터는 그 디스플레이에 들어가지 않고(`scene_of`), 키보드도 가지 않는다(`focus_display`가 그 디스플레이를 고르지 않는다). 그 디스플레이의 상단 바 가운데·오른쪽과 열린 패널에 닿은 손가락은 `input_pad_shell`이 골라 손가락의 사건마다 그 디스플레이를 손에 든 채(`with_display_at`) 보통 길(인식기)로 보낸다.
- **포인터**: 포인터 아래가 누구의 것인지는 터치와 같은 표면 표의 차지 순서로 묻는다(`shell_surface_at`: 표면마다 상태를 바꾸지 않는 `surface_covers`, 처음 덮는 표면. [입력의 일관성](proposals/input-parity.md)). 클라이언트의 것(overlay·top 층, 화면 속 화면, 창, 잠금 클라이언트, `surface_is_clients`)이 아니면 셸의 것이다: 왼쪽 버튼은 손가락으로 흉내 내고(`input.shell_pointer`), 휠(`surface_wheel`)과 오른쪽 버튼(`surface_secondary`)은 그 표면이 갖거나 아무도 갖지 않는다(아래 창으로 가지 않는다). 칸 화면 위로 올린 독은 다른 곳을 누르면 내려가고 누르기는 그 아래로 간다(`dock_away_over_cell_view`). pointer-constraints는 `pointer_by`가 지킨다.

### 프레임

```mermaid
sequenceDiagram
  participant C as 바뀐 곳 커밋·입력·IPC·vblank
  participant F as frame.rs
  participant M as tick_motion
  participant B as Backend
  C->>F: queue_redraw 출력 하나 또는 request_redraw 모두
  Note over F: frame_schedule: 다음 vblank의 (걸린 시간 + 여유) 앞, 모르면 루프 한 바퀴 뒤
  F->>M: frame_begin, 루프 한 바퀴에 한 번
  F->>B: 단계: 회전 캡처, 스크린샷, 클라이언트 캡처
  F->>B: render 출력 → Skipped, Empty, Submitted
  F->>F: frame_rendered: 계측, 글자 캐시, presentation 모으기
  B->>F: frame_shown: vblank, headless는 고정 박자의 다음 vblank
  F->>F: presentation과 프레임 콜백 보내기, 청이 있으면 다시 frame_schedule
```

- 언제 그릴지는 `frame.rs`가 출력마다 정하고 백엔드(`Backend::render`)는 그리기만 한다. 출력마다 든 것(`OutputFrame`)은 단계 `Stage`(청받은 것 없음 `Idle`, vblank 앞의 때를 기다리는 타이머를 든 `Latched`, 다음 루프 회차에 그릴 `Due`, 화면으로 가는 프레임이 있는 `Flipping`: 그 사이 요청은 `again`만, 보이면 창에 알릴 presentation feedback)와, 단계와 따로 도는 내보낼 것이 없던 프레임의 vblank 자리 타이머(`idle_vblank`: 콜백을 그때 보낸다)와 다시 해 보기(`retry`)다. `queue_redraw`는 `frame_schedule`을 부르고, 그것이 `pacing.rs`의 `Pace`(디스플레이마다: 쉬는 프레임과 보기가 손가락 아래에서 움직이는 프레임의 최근 걸린 시간과 여유)에 물어 바로(`Begin::Now`) 또는 다음 vblank에서 그만큼 앞선 때(`Begin::At`)로 정한다. 셸이 스스로 움직이는 동안(`frame_animating`)은 늘 바로다. 다음 vblank는 마지막으로 보인 때에서 헤아린다(`next_vblank`: 250 ms 넘게 쉬었거나 가변 주사율이면 모른다). 그리기 시작할 때 겨눈 vblank를 적고(`frame_aim`), `frame_shown`이 그보다 늦었으면 놓친 프레임으로 세고 여유를 넓힌다. 입력을 읽은 루프 회차는 그리기 전에 클라이언트 소켓을 비운다(`input_flush`). 지금 출력을 아는 곳은 창의 커밋뿐이다(그 창이 놓인 디스플레이, `display_showing`). vblank가 오면 청이 있었거나 셸이 움직일 때만 다시 그린다. [디스플레이·성능](design/display.md)의 프레임 페이싱이 값과 까닭이다.
- 한 프레임은 `frame_begin`(시계 `self.frame`·`tick_motion`은 루프 한 바퀴에 한 번) → 단계(회전 캡처 `turn.rs`는 내장 패널, 셸의 사진(`screenshot.rs`의 `Shot`: 디스플레이, 모든 디스플레이, 창, 영역)은 그것이 보이는 출력, 같은 `ReadBack`으로 그려 위 줄부터의 RGBA로 읽는다, 클라이언트의 화면 복사 `capture.rs`는 그 출력과 어느 창이든. 백엔드가 제 렌더러로 한다. 복사는 클라이언트의 dmabuf에 바로 그리고 펜스를 기다리거나, shm이면 텍스처에 그려 읽어 넣는다(`ReadBack`). dmabuf를 받는 형식은 `gpu::dmabuf_global`이 렌더러를 만들 때 `Captures.dma`에 둔다) → `Backend::render`(GLES로 그리는 udev와 headless `--gpu`는 `gpu.rs`의 `GpuStages::frame` 하나로 셸 요소에 회전 애니메이션과 화면 셰이더를 입힌다) → `frame_rendered`(디버그 로그와 `perf`, 글자 캐시의 프레임 끝, 프레임 콜백, presentation 피드백 모으기) 차례다.
- 프레임 콜백은 프레임이 보인 때(`frame_shown`) 그 디스플레이의 보기 자리에 놓인 창과 팝업, 그 디스플레이의 layer 표면과 잠금 표면에만 가고, 어느 디스플레이에도 없는 창은 995 ms마다다. presentation 피드백은 udev가 vblank의 커널 시각과 순번, headless는 단조 시계의 주기 배수(고정 박자)의 다음 vblank다. 세션이 다른 VT에 있거나(`Backend::live`) 화면이 꺼진 동안은 어느 백엔드든 셸 시계도 서고 그리지 않는다: `frame.rs`의 `redraw`가 정하고, 화면을 끌 때 udev는 CRTC를 비운다(`Backend::blank`).
- udev의 `render`는 그리기 전에 그 디스플레이의 CRTC 색 속성을 맞춘다(`color::drm`, 막는 속성 커밋이라 바뀔 때만). 그다음 셸 요소, 회전, 화면 셰이더(사용자 셰이더들 뒤에 색 단계, 또는 색 단계만) 차례다. 셰이더 목록(`Subline.shader`의 `stages`, 이름과 손잡이 값은 `subline_config::shaders`가 읽고 소스에 넣는다)은 오프스크린 프레임에서 시작해 마지막을 뺀 셰이더마다 디스플레이 크기의 텍스처(`Frame.between`, 오프스크린 프레임처럼 뒤집힌 채)에 차례로 그리고, 마지막 셰이더가 `ShaderElement`로 화면에 그린다. 컴파일하지 못한 셰이더는 백엔드가 `ShaderStage.compiled.failed`로 돌려주고 `shader_compiled`가 IPC `Shaders`에 싣는다. 화면 셰이더가 픽셀마다 제 자리만 읽으면(`texture2D(tex, v_texcoord)`뿐, 미분 없음, 시간을 쓰지 않음) 아래 프레임의 damage를 그대로 넘기고(`shader.rs`의 `Prepared.local`, 커밋 4개의 내력), 아니면 프레임 전체를 다시 그린다.
- udev 백엔드의 자리(`udev::Place`)는 세션의 시트와 그 시트의 첫 GPU(렌더 노드가 있는 카드가 먼저라 vkms는 뽑히지 않는다)이고, `--drm-device`·`--seat`가 바꾼다. Smithay의 udev 감시는 시작한 뒤 생긴 카드를 시트로 거르지 않으므로 핫플러그는 제 카드의 것만 따른다. 진동 모터도 제 시트의 것만 연다.
- 백엔드가 무엇인지와 할 수 있는 것은 시작할 때 한 번 `Subline.caps`(`BackendCaps`: `simulated`·`drm`·`libinput`·`turn`·`shader`·`dmabuf`·`haptics`)에 둔다. 켜기·끄기·모드(`enable`·`disable`·`set_mode`)가 안 되는 백엔드는 같은 길에서 오류로 답한다. 출력 만들기는 `make_output(head, target)` 하나다.

### 설정, 디스플레이, IPC, 시스템 값

- **설정**: knob의 종류는 수·켜고 끄기·고르기·색·글(`Kind::Text`, 값은 `intern`한 `&'static str`이라 `Value`가 `Copy`로 남는다)이다. 이름을 바꾸거나 없앤 키는 따로 읽지 않는다: 옛 파일의 그 키는 모르는 키라는 경고가 난다(2026-11-18 사람: 옛 형식은 지원하지 않는다). `[keys.bind]`의 오른쪽(동작 이름, `spawn:`, `cell:`, `grid:`, `send-to-grid:`, `none`)은 `bind::Bound`가 읽고 쓰고, 컴포지터·설정 앱·둘러보기가 같이 쓴다. `config.toml`을 1초마다 봐서(`subline_config::file::Watch`: 링크를 따라간 경로·inode·mtime·길이) `Settings::parse` → `settings_apply`가 인식기·키·장치·배율·격자 크기·셸·셰이더를 한꺼번에 고친다. 쓰기는 `settings_set` → `file::write_atomic`(링크를 따라간 대상 옆의 임시 파일에 옛 파일의 권한으로 쓰고 sync → 이름 바꾸기, 아직 없는 링크 대상도 만든다). 인라인 표로 적은 묶음도 `edit*`가 그대로 고친다. 경로는 XDG 변수로 찾는다. 사용자가 이름으로 고르는 파일(모양 묶음, 잠금 스타일, 키보드 모양)은 종류마다 `file::Folder` 하나(`<설정>/<하위>/<이름>.toml`, 이름 검사, 내장 이름 빼기, 크기 제한 읽기)이고 형식만 종류마다 읽는다. 컴포지터는 고른 이름을 `file::Chosen`에 두어 이름이 바뀌거나 파일이 바뀔 때 다시 읽고, 깨진 파일의 경고는 한 번만 한다. 설정 앱은 그런 knob을 `knobs.rs`의 `NAMED` 표(키, 이름 목록, 라벨)로 고른다.
- **디스플레이**: udev 변경 → `scan`(커넥터 차이, `udev/connectors.rs`) → `head_added`·`head_removed`·`modes_changed` → `outputs_plugged` → 목표 계산(`subline-config`의 displays) → `outputs_apply`(끄기 → 켜기 → 모드 → 배율·회전·자리) → `add_display`·`add_mirror` → `grids_settle` → `relayout`. IPC `output-set`과 wlr-output-management도 같은 길이다. 디스플레이를 다시 꽂으면 EDID(`display_key`)로 기억한 격자를 돌려준다.
- **IPC**: 유닉스 소켓의 JSON 줄(`subline-ipc`). 소켓은 숨은 이름으로 묶어 듣기 시작한 뒤 제 이름으로 옮기므로, 이름이 보이면 붙을 수 있다. `State::handle_request`가 백엔드가 필요한 요청(출력 더하기·빼기·설정)을 하고 나머지는 `Subline::handle_request`가 `perform`·`screenshot`·상태·시험 훅으로 나눈다. 물음(version, state, bindings, outputs, inputs, home-apps, home-menu, event-stream, perf status·dump, pad-log, mem)은 아무것도 다시 그리게 하지 않고, 나머지 요청은 모든 디스플레이를 다시 그리게 한다. 이벤트는 연결마다 큐에 쌓고, 64줄 넘게 밀린 구독자는 끊는다. `subline msg`(`msg.rs`)가 같은 소켓의 클라이언트다.
- **시스템 값**: `providers/`가 영역마다(배터리, 밝기, 네트워크, 블루투스, 오디오, 전원, 미디어, 모니터, 달력, Wi-Fi 망 목록, 소리 장치) 스냅숏 하나를 `Subline.providers`에 둔다. 보는 쪽(`Consumer`: 상단 바, 상단 바의 자원 모니터, control center, 시스템 탭, 미디어 탭, 달력 탭, 배터리 경고, 잠금, control center의 자세히 셋)이 보이는 수를 `providers_watch`로 알리면 `Interest`가 영역마다 주기를 정하고, 제어 스레드(`control.rs`: D-Bus·`wpctl`)와 샘플러 스레드(`sampler.rs`: `subline-sysinfo`로 sysfs·/proc)가 그 주기로 깨어 calloop 채널로 `Update`를 보낸다. 미디어 스레드(`media.rs`)는 MPRIS 신호로 움직이고 headless `--notifications`에서도 돈다. 신호를 받는 연결과 플레이어에 묻는 연결은 따로다(거르지 않은 신호 큐에 답도 쌓여, 차면 묻는 답을 못 받는다). 제어 스레드는 한 번에 온 명령을 줄이고(`coalesce`: 같은 종류의 밝기·볼륨은 마지막 것만) 명령이 바꾼 영역만 바로 다시 읽는다. 바뀐 영역을 보는 쪽이 있을 때만 다시 그린다. 명령은 `providers.send(SystemCommand)`, 미디어는 `media_command`로 활성 플레이어(`active_player`: 미디어 탭에서 고른 것이 먼저)에 간다. 미디어 탭은 손가락이 닿을 때 보이던 플레이어에 보낸다(`media_command_to`). 블루투스는 폴링하지 않는다: `bluez.rs`의 스레드가 BlueZ의 `InterfacesAdded`·`InterfacesRemoved`·`PropertiesChanged`와 버스의 `NameOwnerChanged`를 듣고, 한 무리의 신호가 잦아들면(50 ms) `GetManagedObjects`를 한 번 읽어 어댑터·기기 목록을 보낸다(제어 스레드가 없는 headless에서는 전처럼 샘플러가 sysfs로). 기기에 잇기·짝짓기, Wi-Fi 활성화처럼 기기가 답할 때까지 걸리는 명령은 제어 스레드가 저마다의 스레드에 맡기고, 그 스레드가 `Update::Busy`(이 망·기기에 일하는 중)와 `Update::Failed`(알림으로 알릴 실패)를 보낸다. 무선 타일의 켜고 끄기는 `providers.turn(Radio, on)`이 명령을 보내고 `turning`에 갈 곳을 적는다. Wi-Fi는 따라가는 스레드가, 블루투스는 전원을 설정하는 스레드가 `Update::Turn(Radio, Step)`으로 단계와 끝을 알린다. 그 사이 스냅숏은 갈 곳을 보이고, control center는 고리를 그리는 동안 움직이는 중이다(`cc_animating`). 자세히가 열리면 `watch`가 그 변화를 보고 명령을 보낸다(Wi-Fi는 `RequestScan`, 블루투스는 보이는 동안만 `StartDiscovery`). `wpctl`·`pw-dump`·`/dev/rfkill`은 `SUBLINE_WPCTL`·`SUBLINE_PW_DUMP`·`SUBLINE_RFKILL`로 바꿀 수 있다(시험). 달력 스레드(`calendar.rs`)는 달력 탭이 보이는 동안 보이는 날들(`providers.calendar_want`, 디스플레이마다의 6주와 앞으로 14일을 합친 것)을 받아 `subline-calendar`의 `Vdir`로 펼치고 `Agenda`를 보낸다. 보이는 동안만 notify(inotify)로 뿌리를 지키고, 다시 보일 때 파일의 도장(크기·시각·inode)만 견준다. 파일 스레드(`files.rs`)는 파일 탭이 보이는 동안(`providers.files_want`) 스크린샷·화면 녹화·다운로드 디렉터리(`files::Source`의 `dir`: `screenshot::screenshot_dir`, `screencast::screencast_dir`, XDG `DOWNLOAD`)를 notify로 지키며 지난 7일의 것을 새것부터 스물넷까지 읽어 `Recent`를 보낸다. 파일마다 미리보기(`Thumb`)를 그 스레드에서 만든다: freedesktop 캐시의 것(`subline_desktop::picture::cached_thumbnail`, `Thumb::MTime`이 파일의 시각과 같을 때만), 없으면 작은 PNG·JPEG·WebP를 줄인다. 같은 파일의 미리보기는 다시 만들지 않는다. "목록에서 빼기"(`files_hide`)는 세션 동안 그 경로와 시각을 빼고 스레드에도 알린다.
- **세션**: `session.rs`가 모든 격자의 배치를 바뀔 때마다 `~/.local/state/subline/session.json`에 적고(1초 뒤, 다시 시작할 때는 바로 `session_save_now`), 시작할 때(`session_start`) 앱을 띄워 제자리에 놓는다. 저장 형식(`Saved*`. 격자 전의 옛 형식은 읽지 않는다)과 규칙(배치 담기 `capture`, 시작 `start`, 돌아온 창 놓기 `window_ready`, 제목으로 같은 앱의 창끼리 자리 바꾸기 `retitled`, 저장할지 `changed`)은 `subline-layout`의 `session`(`Session<W>`)이고, 컴포지터에는 파일 읽고 쓰기, 타이머, 앱 찾기·띄우기, 디스플레이로 격자 보내기가 있다. `--drm` 세션의 systemd·D-Bus 환경은 `session_env.rs`(직접, uwsm, 끔), X11 앱은 `xwayland.rs`(xwayland-satellite), 터미널 고르기는 `subline-desktop`의 `terminal.rs`다.

## 셸 화면

### 표면 표

셸이 디스플레이에 쌓는 것은 `surfaces.rs`의 표 하나(`SURFACES`)다. 줄마다 자리(`SurfaceId`), perf 부분 이름, 차지 순위, 디스플레이마다의 틱 순위, 함께 쓰는 틱 순위가 있다. 그리기(`surfaces_elements(here)`), 손가락(`surfaces_touch`), 틱(`surfaces_display_tick(here)`·`surfaces_tick`), 움직이는 중인지(`surfaces_display_animating(i)`·`surfaces_animating`)가 이 표를 돌고, 자리마다 `match`로 각 화면의 메서드를 부른다(trait 객체가 아니다: 화면은 스물 남짓으로 정해져 있다). 모달이 떠 있으면 모달, OSK, 커서만 참여하고 아니면 모달을 뺀 모두다. 입력판이 떠 있는 디스플레이(`Here.pad`)에는 OSK와 입력판만 그린다. 카메라와 칸 화면의 움직임은 표 밖에서 디스플레이마다 처음과 끝에 틱한다.

| 자리 (앞에서 뒤) | 파일 | 상태 | 차지 |
| --- | --- | --- | --- |
| `Cursor` | `cursor.rs` | 전역 `cursor` | |
| `DragIcon` | `dnd.rs` | 전역 `dnd` | |
| `Osd` | `osd.rs` | 전역 `osd` | |
| `Switcher` | `switcher.rs` | 전역 `switcher` | |
| `Chooser` | `chooser.rs` | 전역 `chooser`(제 디스플레이를 든다. `Stage`: 답할 곳과 손가락을 든 `Asking`, 답하고 내려가는 `Going`) | 1 (떠 있는 디스플레이의 모든 손가락) |
| `Capture` | `capture_mode.rs` | 전역 `capture_mode`(제 디스플레이를 든다) | 2 (그 디스플레이의 모든 손가락) |
| `Picker` | `picker.rs` | 전역 `picker`(제 디스플레이를 든다, 찍어 둔 그림) | 3 (그 디스플레이의 모든 손가락) |
| `Join` | `control_center/join.rs` | 전역 `join`(제 디스플레이를 든다: 무엇을 묻는지(`What`: 고른 망이나 숨은 망, 또는 핫스팟의 `HotspotAsk`), 보안, 두 칸의 글과 어느 칸인지, `Stage`: 손가락을 든 `Up`이나 나가는 `Going`) | 4 (그 디스플레이의 손가락, 화상 키보드 위의 것은 빼고) |
| `Overlay` | `layers.rs` | 출력의 layer 지도 | 8 |
| `TopBar` | `top_bar.rs` | `Desk.top_bar` | (클릭은 `TopBarClick`. 왼쪽 묶음(홈 동그라미, 디스플레이의 격자들, 번호 상자)은 `left()`가 `TopBarFacts.maps`에서 계산하고, 그리기·누르기·IPC의 `top_bar_grids`가 같은 것을 쓴다) |
| `Panel` | `panel.rs`, `panel/`, `notify/`, `control_center/` | `Desk.shell.panel`, 전역 `notes` | 7 (화상 키보드 위에 `Join` 카드가 떠 있는 디스플레이의 새 손가락은 받지 않는다: 키를 누르는 손가락이 패널을 닫지 않게) |
| `Banner` | `notify/view.rs` | 전역 `notes` | 5 |
| `Launch` | `launch.rs` | 전역 `launched`(`launch::Launched`: 카드 없는 실행의 기다림 `cardless`(`Wait`: 창을, 창이 그리기를, 끝남), `comings`(올 창의 타일과 카드, `Arrival`: 기다림, 채워짐, 끝남, 사라짐. 그리기는 `Windows`와 `Tiles` 자리에서) | |
| `Tour` | `tour.rs`, `subline-tutorial` | 전역 `tour`(시작한 디스플레이, 걸음, 카드의 글) | 6 (카드 위의 손가락. 카드는 패널 아래에 그려지므로 열린 패널이 덮은 곳은 패널의 것: `panel_covers`) |
| `MoveMap` | `moves.rs`, `render.rs`의 `carried_elements` | `Desk.moves`(이동 지도 `MoveMap`, 격자 바꾸기 `GridFade`, 끝의 빛 `Blocked`), `Desk.tiles`의 데려가는 창 | |
| `Osk` | `osk/` | 전역 `osk`(손으로 불렀는지 `manual`과 치웠는지 `dismissed`는 `osk/`만 쓰고, 다른 모듈은 `unpin`·`recall`·`keep`으로 바꾼다. 오르내림은 `Slide` 하나: 값, 갈 곳, 손가락이 쥐었는지), 제 디스플레이 `Displays.osk` | 9 |
| `InputPad` | `input_pad/` | 전역 `input_pad` | (표 밖: `on_touch`가 인식기 앞에서 입력판 디스플레이의 손가락을 모두 받는다) |
| `Modal` | `greeter.rs`, `lock/` | 전역 `greeter`·`lock` | 10 |
| `Dock` | `dock/` | `Desk.dock` | 11 |
| `Pip` | `pip/` | 전역 `pip` | 12 |
| `DrawerBar` | `drawer/touch.rs` | 전역 `drawers` | 13 (나와 있는 서랍의 줄과 빈 서랍. 그리기는 `Drawer`가 함께 한다) |
| `Drawer` | `drawer/` | 전역 `drawers` | 14 (서랍의 창 위의 손가락: 앱에 넘긴다) |
| `Fullscreen` | `fullscreen.rs` | 전역 `fullscreen`(창 목록) | (창의 차지로) |
| `Hints` | `dock/hints.rs` | (터치 디스플레이의 핸들·힌트) | |
| `Top` | `layers.rs` | 출력의 layer 지도 | 15 |
| `Home` | `home/` | 전역 `home`, `Desk.home_baked` | `home/touch.rs`의 `HomeTouch`(전역 `home.touch`) |
| `Cover` | `empty.rs` | `Desk.empty` | |
| `Tiles` | `tiles.rs`, `subline-layout`의 `bsp.rs` | `Desk.tiles`(손가락이 쥔 것 `Grip`: 타일 사이의 줄 `SeamDrag`(`Pull`: 문턱 전의 `Held`, 끄는 `Dragging`), 든 타일 `Lift`, 앱의 것 `App`. 독에 놓여 서랍으로 떠나는 타일의 모습은 `Stowed`이고 `Leaving`(줄어들기, 흐려지기)이 `drawer.drop_effect`를 따른다. 놓은 줄이 가까운 여섯째로 가는 동안은 `Snap`이고, 그동안 다른 손가락이 타일을 들 수 있다) | 16 |
| `Overview` | `overview/` | `Desk.scene.overview` | 17 |
| `Windows` | `render.rs`, `focus.rs`, `window_fades.rs` | 공간, `Desk.highlight`, 전역 `window_fades` | 18 |
| `Bottom`, `Background` | `layers.rs` | 출력의 layer 지도 | |
| `Wallpaper` | `wallpaper.rs` | `Desk.wallpaper` | |

차지 칸은 손가락을 먼저 받는 차례(1이 먼저)다. 차지 순서는 그리기 순서와 조금 다르다: 배너는 패널 밑에 그리지만 손가락은 먼저 받는다. 그리터는 주 디스플레이에 그리고 다른 디스플레이는 커서만, 잠금은 디스플레이마다 제 잠금 표면이나 검정이다.

### 화면에 디스플레이 알리기

- `Here`는 그 디스플레이의 이번 프레임이나 이벤트의 값이다: 출력, 번호, 보기 사각형, `insets`, mm, 하단 엣지 띠의 높이(`band`, 독과 그 위에 놓이는 것이 띠 위에 선다), 프레임 시각, 주·키보드·터치·OSK 디스플레이인지, 보이는 격자 번호. `Subline::here(i)`가 프레임마다 디스플레이마다 한 번 만든다.
- `Cx`는 Here에 화면이 읽기만 하는 것(그 격자의 `Layout`, 설정, 인식기 설정, 이벤트 루프)과 레이아웃 도장(`stamp`), 효과 목록(`fx`)을 더한다. `Draw`는 렌더러, 글자 캐시(`Paint`), 아이콘, 배율이다.
- `Subline::parts(here, f)`가 `Subline`을 디스플레이의 `Desk`, `Cx`, 화면들이 같이 쓰는 상태(글자 캐시, 아이콘, 시스템 값, 홈, 알림, OSD, 그리터)로 갈라 `f`에 준다. 화면은 제 상태만 바꾸고 나머지는 `Fx`로 적는다(다시 그리기, 독 보이기, 앱 실행, 자리에 앱 열기, 창으로 가기, 서랍 열고 닫기·꺼내기, 독 고정, 깨우기, 알림 동작·지우기, 스크린샷, 설정 앱, 설정 쓰기, 셸이 하는 타일의 탭(`Fx::Tile`), `Fx::Cue`로 진동과 소리, 화상 키보드 올리기). `parts`가 끝나면 Subline이 적힌 차례로 한다. 다른 디스플레이에서 온 것(틱, 길게 누르기)만 그 디스플레이를 잠깐 손에 들고 한다.
- 디스플레이의 격자를 카메라로 본 모습(창이 그려지는 자리, 오버뷰의 벌림, 오버뷰의 보기가 지금 칸에서 떨어진 만큼(`Overview.follow`, 화면 픽셀, 배치가 뛸 때 `layout_here`가 `overview_follow`로 그 뜀을 받아 두고 지금 칸을 보이게 한다. 손이 판을 잡으면 `motion`으로 옮겨진다), 전체 격자의 줌과 밀기(`overview.fit`이면 격자의 오버뷰 자체, 따라가면 지금 칸을 보이게 민다), 칸 목록과 격자 단추, 타일과 빈 칸의 자리, 끌어 놓을 곳)은 `Scene`(`scene.rs`, 칸 목록과 격자 단추의 자리는 `overview/rows.rs`의 `impl Scene`)이고 Here와 그 `Desk`로 만든다.
- 상단 바 오른쪽의 상태 묶음은 `status.rs`다: `Status::new`가 제공 층의 스냅숏에서 그림(`Glyph`: 배터리의 양과 전원, Wi-Fi의 칸·연결 없음·연결 중, 블루투스와 연결)을 고르고, `place`가 그림·퍼센트·시계의 자리를 정해 상단 바의 그리기와 히트 계산이 같은 폭을 쓴다. IPC 상태의 `status`가 그 그림의 이름이다.
- 화면마다의 모양: OSD·표시기·상단 바·빈 칸·그리터·독·패널과 페이지·홈·타일·오버뷰·포커스 선·배경은 제 구조체의 `render`(`Cx`나 `Scene`과 `Draw`), `tick`, `animating`을 갖고, 상단 바·그리터·독·패널과 페이지·배너는 손가락도 제 메서드로 받는다. layer·잠금·실행 카드는 받은 디스플레이에 그린다. 커서와 OSK는 디스플레이를 하나만 갖는 전역 화면이다. 오버뷰·타일·홈·OSK·layer·잠금의 손가락은 아직 손에 든 디스플레이의 `impl Subline`이다([남은 것](#남은-것)). 홈은 표면 표에 제 차지 순위(타일 다음, 오버뷰 앞)와 손가락(`home/touch.rs`의 `home_claims`·`home_touch`, 상태는 `Home.touch`)을 갖고, `shell_touch`에는 오버뷰만 남았다. 홈의 손가락이 하는 일은 셸의 입력란, 빈 칸 표지, 독으로 넘기기, 앱 실행, 설정 쓰기에 닿으므로 처리는 `impl Subline`이다: Dock처럼 `Cx`와 kit로 떼려면 kit와 효과가 여럿 든다(2026-11-07).

### 패널

상단 바 밑에서 나오는 패널의 그릇은 `panel.rs`다. 쉬는 자리, 나오는 정도(`reveal`), 패널을 움직이는 손가락(`touch`가 닿을 때, `touch_motion`, `touch_up`), 배경을 맡는다. 패널이 놓이는 자리는 `panel/expand.rs`다: `rects`가 세 사각형(`Rects`: 패널 판 `panel_rect`(둘레, 배경, 손가락이 닿는 곳), 진행 중 띠·탭 머리·페이지의 탭 열 `column_rect`, 펼친 알림 패널의 오늘 열 `today`, 판 아래의 손잡이 줄 `handle`)을 돌려준다. 탭 머리의 칸과 히트, 탭 밀기의 거리, 페이지의 내용 사각형(`content_rect`, `page_rect`)은 탭 열의 것이고, 접힌 패널에서는 판과 탭 열이 같다. 알림 패널의 펼침(`Expand.wide`, 0 접힘 ~ 1 펼침의 `Reveal`)도 거기 있다: 펼친 폭은 탭 열, `SPACE_M`, 같은 폭의 오늘 열이고 탭 열은 접힌 자리에 있으며 오른쪽 여백이 모자란 만큼만 판이 왼쪽으로 간다. 작업 영역이 두 열보다 좁거나 `panel.expand`가 꺼지면 펼치지 않는다(`offered`). 손잡이의 손가락(`Region::Handle`, `handle_input`), Ctrl+↓·↑(`expand_key`), 동작 `toggle-panel-expand`(`toggle_expand`), 상단 엣지에서 끌어내리는 손가락의 둘째 단계(`edge_drag`·`edge_release`, `EdgePull`: 끌기를 시작할 때의 접힌 패널 끝과 문턱)가 그 `Reveal`을 움직인다. 패널이 들어가면 잊는다(`expand_forget`). 오늘 열은 `panel/today.rs`다: 순수한 `layout`(날짜, 날 머리 `Line::Head`와 일정 줄, 세계 시계 줄)·`upcoming`과 손가락(제 `Scroller`, 일정을 누르면 달력 탭의 그날 `CalendarView::show`)·그리기. 일정 줄은 달력 탭과 같은 `calendar::event_row`이고, 세계 시계는 `subline_calendar::zones::zone_clock`이 설정의 `panel_clocks`(`[panel] clocks`)로 만든다. 오늘 열이 보이는 동안 `pages_watch`가 달력을 보는 쪽으로 세고 그 날들(`today_days`)을 더한다. 셸이 디스플레이마다의 패널에 닿는 `impl Subline`(페이지가 읽는 것을 모으는 `with_panel`, 페이지의 틱과 지켜보기 `pages_tick`·`pages_watch`, 열기와 키·휠, IPC 상태)은 `panel/shell.rs`다. 패널이 보이는 것은 페이지(`PageId`: 알림, 달력, 타이머, control center, 시스템, 미디어, 파일, 트레이)이고, 화면이 enum이라 `page_size`·`page_input`·`page_elements`·`pages_tick`·`pages_animating`이 페이지마다 나눈다. `PageInput`은 손가락(누른 포인터도 손가락으로 온다), 휠, 키와 그 떼기(`KeyUp`, 누름을 가진 페이지가 길게 누르기를 끝낸다)를 담고, 페이지는 그 입력을 가졌는지 돌려준다. 페이지가 갖지 않은 세로 끌기는 그릇이 패널을 움직인다. 페이지의 보기 상태(`NotesView`, `CcView`, `MediaView`, `CalendarView`, `TimerView`, `FilesView`, `TrayView`, 진행 중 띠의 `StripView`)는 디스플레이마다의 `Panel`에 있다. 알림의 규칙(들어온 알림 넣기, 배너 올리고 내리기, 만료, 밀어 보낸 것, 묶음 열기)은 `Notes`·`NotesView`의 메서드이고, 진행률 알림(`value` 힌트)은 목록과 따로 `Notes.ongoing`에 들어 제자리에서 바뀐다(`Notes::add`의 `Added`, 두 목록에서 찾는 것은 `Notes::find`), control center의 것(안 보일 때 메뉴 잊기 `tick`, 길게 누른 항목 `held`, 키보드로 연 전원 메뉴 `power_menu_by_keys`)은 `CcView`의 메서드다. 전원 메뉴의 글자(`power_key`, `power_letter`)는 `control_center/model.rs`에 있고 `cc_key`·`cc_key_up`이 받는다: 잠금·잠자기는 바로, 나머지는 터치와 같은 `LongPress`로 `hold`를 채운다. control center의 타일은 `control_center/tiles.rs`의 표 `TILES`에 한 줄씩(`Tile`, 이름, 상태와 그 밑의 글, 탭, 오른쪽 끝이 그 줄 밑에 여는 메뉴 `Menu`, 길게 눌러 여는 자세히 `Detail`) 있고, 줄에서의 차례가 그 번호다. 두 개씩(아이콘 배치는 네 개씩) 한 줄이고, `control_center.pages`를 켜면 `control_center.page_rows`줄을 넘을 때 타일 자리만 가로 페이지가 된다(`CcView.page`). 탭은 페이지가 가진 것(시스템 값, 알림)에 바로 하거나(`Tap::Page`) 페이지가 끝난 뒤 셸에 한다(`Tap::Shell`, `Fx::Tile`). 켜고 끄기보다 고를 것이 많은 타일은 탭이 제 자세히를 연다(`Tap::Detail`, 전원 모드). 메뉴는 지금 키보드 타일의 것(물리 키보드 따라가기) 하나이고 자세히는 아직 없다. `Tile`은 `subline_config::ControlTile`(설정 `[control_center]`의 이름과 차례, 설정 앱의 타일 목록도 이것을 `match`한다)이다. 타일을 더하는 것은 `ControlTile`의 한 줄과 표의 한 줄이다. D-Bus 쪽(연결, 이름을 청하는 중, 이 세션이 알림을 맡는지)은 `Notes.bus`(`notify::Bus`)다.

알림 패널은 탭 그릇이다: 탭은 `panel/tabs.rs`의 표 `TABS`에 차례대로 한 줄씩(페이지, IPC 이름, 제목, 끄는 설정 `panel.*_tab`, 보일 것이 있는지 `present`) 있고, `tabs(설정, 제공 층, 종류)`가 설정이 켜고 보일 것이 있는 것을 늘어놓는다: 알림·달력(`panel/calendar.rs`)·타이머(`panel/timer.rs`: 맞출 시간은 `TimerView.set`, 없으면 마지막으로 시작한 시간 `PageKit.timers.last_set`. 줄은 띠의 `row_elements`·`buttons`·`press`를 쓴다)·시스템(`panel/monitor.rs`)·미디어(`panel/media.rs`)·파일(`panel/files.rs`: 제공 층의 `recent_files`를 줄로. 누르면 `Fx::File(FileChoice::Open)`이 `xdg-open`에 경로를 인자 하나로 넘기고(`launch_program`, 셸을 거치지 않는다), 길게 누르기·오른쪽 클릭·메뉴 키가 `draw::PlacedMenu`·`MenuFade`의 메뉴(`FileChoice`: 열기, 폴더 열기, 복사, 목록에서 빼기)를 연다. 메뉴가 열린 동안 페이지는 메뉴가 들 만큼 자란다. 고른 줄과 메뉴는 경로로 쥔다)·트레이(`panel/tray/`, 보이는 항목이 있을 때만). 탭 머리의 칸·히트·밀기·키와 그리기도 그 파일이다: 이름이 탭 열 폭에 다 들지 않으면(`Header.max`) 칸은 이름의 폭이고 머리가 옆으로 스크롤된다(`Panel.header`의 `Scroller`, `header_tick`이 고른 탭을 `show`로 가장 조금 옮겨 보이고, 끝에서 `FADE`만큼 떨어지게 해 옆 탭이 보이게 한다). 이름은 머리의 안쪽에서 잘리고 더 있는 쪽 끝에서 단계로 흐려진다(`fade_bands`). IPC의 `panel_tabs`는 보이는 부분만 준다. 알림 탭의 맨 위는 주의 요청 줄이다: `with_panel`이 `attention_rows()`를 `PageKit.attention`에 담고, `PanelLayout.rows`·`top`이 그 자리와 알림이 시작하는 높이다. 화살표는 `Pick`(띠의 칸, 줄, 카드) 목록에서 고르고, 고른 것은 자리가 아니라 무엇인지(`Chosen`: 띠의 `Spot`, 창, 알림 id)로 `NotesView.chosen`에 둔다(`notes_key`): 목록이 바뀌어도 같은 것을 가리키고, 그것이 저절로 사라졌으면 Enter와 Delete는 아무것도 하지 않는다. Delete로 지우면 그 자리에 오는 것(없으면 앞의 것)이 골라진다. 알림 패널의 탭 머리 위에는 어느 탭에서나 진행 중 띠가 있다(`panel/ongoing.rs`): `with_panel`이 `ongoing_rows`를 `PageKit.ongoing`에 담고, 띠의 칸(`strip_layout`: 넷까지, 넘치면 넷째가 "+N개 더", 펼치면 패널 최대 높이의 절반까지 `Scroller`), 줄의 단추(`buttons`, 누르면 `press`가 `Fx::Countdown`·`Fx::RecordingStop`·알림 동작), 손가락(`Region::Strip`, 진행률 알림의 옆 밀기는 알림 카드처럼 `Note.x`. 손가락은 닿은 줄과 단추를 `Spot`(종류와 id)으로 쥐어, 그 사이 줄이 끝나거나 차례가 바뀌어도 다른 줄을 누르지 않는다)이 거기 있다. 고른 탭(`Panel.tab`)이 타이머 탭이면 타이머와 스톱워치 줄을 띠에서 뺀다(밀며 지나가는 동안은 그대로). 타이머 탭은 패널이 줄 수 있는 높이를 넘으면 그 안에서 스크롤된다(`TimerView.scroll`). 띠의 높이(`StripView.height`)는 칸이 바뀌면 스프링으로 따라가고(`strip_tick`), 패널의 높이와 탭 머리의 자리가 그것을 더한다. 패널이 들어가면 접힌다. 탭을 더하는 것은 표의 한 줄, `PageId` 하나, 그 페이지 모듈을 부르는 `page_size`·`page_input`·`page_elements`의 갈래다. 디스플레이마다 고른 탭(`Panel.tab`)과 탭이 선 자리(`Panel.slide`)를 갖는다. 머리를 누르면 그 탭으로, 옆으로 밀면 `slide`가 손가락을 따르고 놓으면 `snap_tab`으로 스프링으로 간다. 미는 동안 두 페이지를 내용 사각형으로 자른다(`Panel.clip`). 시스템 탭은 순수 함수 둘(`readings`, `layout`)과 그리기로 나뉘고, `layout`은 모양(`Style`: 목록, `monitor/cards.rs`, `monitor/graphs.rs`, `monitor/dots.rs`)마다 그릴 것(`Item`) 목록을 만든다. 그래프는 제공 층의 `Trends`(계열마다 크기가 정해진 고리 `Trend`)를 `Series`로 읽고, 고리·그래프·점 줄·점 글자는 `monitor/figure.rs`가 SVG로 그려 `Paint::figure`가 보이는 값의 해시로 붙든다(다른 그림처럼 쓰이지 않은 프레임 끝에 버린다). 미디어 탭은 순수한 `layout`·`seek_fraction`과 입력·그리기로 나뉜다. 스파크라인은 `draw::spark_bars`다. 달력 탭은 순수한 `layout`·`snap_month`·`list`·`time_of`와 입력·그리기로 나뉜다. 달은 `CalendarView.slide`(달 단위)가 탭 머리처럼 손가락을 따르고 스프링으로 가며, 멈추면 `tick`이 그 달을 0으로 다시 잡는다. 미는 동안 이웃 달의 날짜 칸은 칸 사각형(과 탭이 밀리는 중이면 `Panel.clip`)으로 자른다. 트레이 탭(`panel/tray/`)은 순수한 `cells`·`rows`·`grid_h`·`menu_h`(mod), 손가락·휠·키(`touch.rs`), 그리기(`view.rs`), IPC 상태(`ipc.rs`)로 나뉜다. `TrayView.depth`(0 격자, 1 항목의 메뉴, 2 그 하위 메뉴, 단계 단위의 `Slide`)가 control center의 자세히처럼 손가락을 따르고 스프링으로 가며, 열린 메뉴(`TrayView.menu`: 항목의 열쇠와 들어간 하위 메뉴의 id들)는 한 단계 돌아가는 동안에도 남았다가 `tick`이 멈춘 뒤 잘라낸다. 패널이 들어갔다 다시 열리면(`away`) 격자로 돌아온다. 메뉴의 배치는 제공 층의 스냅숏(`Tray.menu`)에서 그릴 때마다 다시 만든다. 클립보드 기록 패널(`PanelKind::Clipboard`, `panel/clipboard.rs`)은 탭 없는 셋째 종류로 control center 자리에 나온다. 기록은 `clipboard.rs`의 `Subline.clipboard`(최신이 앞, 메모리에만)가 들고, `SelectionHandler::new_selection`이 부르면 그다음 idle에서(Smithay가 선택을 seat에 놓은 뒤) 파이프로 글을 읽는다(제 스레드, 2초와 `clipboard.max_kb`). 패널은 `with_panel`이 만드는 `PageKit.clip`(필터에 맞는 줄, `ClipFacts`)만 읽고, 고르기·지우기·닫기는 `Fx`로 돌려준다. 필터는 셸 입력란(`field::Purpose::Filter`)이며, `clipboard_follow`(페이지 틱)가 패널이 나와 있거나 나오는 중인 동안에만 그것을 둔다. 앱이 끊기면 `ClientState::disconnected`가 표시하고 `clipboard_check`(클라이언트를 다 들은 뒤)가 클립보드가 비었으면 맨 위 글을 다시 넣는다. 셸이 클립보드를 쥘 때는 `field::ShellSelection`(글, PNG, 파일)이고 `send_selection`이 앱이 청한 형식마다 제 스레드에서 답한다: 파일(`clipboard_set_files`)은 `text/uri-list`, `x-special/gnome-copied-files`, 그림 하나면 그 형식(`image/png` 등)으로 파일의 바이트를 그 스레드에서 읽어. 셸이 쥔 선택은 `new_selection`을 거치지 않아 기록에 들지 않는다(글은 `clipboard_remember`로만).

### 셸 키트

화면들이 같이 쓰는 손가락과 움직임이다. `subline-motion`(`crates/motion`, 컴포지터에서는 `motion`): `Motion`(`Still`, 손가락의 `Drag`, `Spring`(손가락이 던졌으면 `thrown`), 시간 곡선 `Ease`. `shift_by(거리, 시각, Settle)`은 손가락 없는 이동을 `Settle::Spring(ω)`이나 `Settle::Ease`로 보내고, 던진 스프링은 스프링으로 잇는다), `Slide`(목표 + 움직임, `aim`은 속도를 이어 목표를 바꾼다. 잡힌 것은 잡힌 채 둔다), `Scroller { slide, min, max, give }`(`grab`, `drag`는 끝 너머 고무줄, `release`는 투사한 자리로 던지기, `fling`, `settle`, 주는 만큼은 둔 채 끝만 다시 정하는 `within`, 끝 안에서 속도를 이어 휠 한 번만큼 가는 `wheel`, 보여야 할 범위로 가장 조금 옮기는 `show`. 화면들의 스크롤되는 목록은 모두 이것이고, 패널의 페이지와 독은 `draw::cropped`로 자른다), `Reveal`(0 숨음 ~ 1 다 나옴, `pull`, `pull_within`, `opens`. `grab`은 그려진 자리에 잡고 그 자리와 가던 목표를 돌려줘 움직이지 않은 탭이 다시 보낼 수 있다. `release(속도, 시각, 감속, 비율, ω)`는 투사한 자리가 가던 목표에서 `비율`을 넘었는지로 열지 정하고(되돌아가는 데도 같은 만큼이 든다) 0..1 안에서만 속도를 잇는다. `aim(열지, 시각, ω)`는 속도를 이어 돌리고 잡힌 것은 먼저 놓는다), `banded`, 시간으로 움직이는 코드가 쓰는 `Ease::at(지난 초)`(위치 0..1과 초당 속도, 페이스만큼 빨리), 움직임을 줄였는지 `reduced()`(페이스 > 1), 오버뷰의 줌과 홈의 있음을 `Slide` 둘로 미는 `Camera`(셋째 `Slide`는 칸 사이 이동의 물러남이고 `zoom()`에 곱해진다. 보기가 정한 줌만은 `view_zoom()`: 오버뷰의 알파·따라가기·한눈에 보기 진행, 홈의 슬롯, 화면 속 화면, 핀치·줌 제스처의 시작이 읽는다. `tick(시각, Landing)`의 `Landing`은 줌과 물러남이 내려앉는 법이다: 그 안이면 멈추는 오차와, 그 안에서 스프링이 몇 배 단단해지는 오차. 컴포지터의 `camera_landing`이 `gesture.zoom_*` 픽셀을 디스플레이 긴 변의 절반으로 나눠 준다). `touch.rs`: `TouchTrack { slot, start, last, axis, velocity }`(`lock_axis`, 문턱을 넘었는지 `past`. 화면 속 화면, 패널의 머리, 잠금의 당기기, 서랍, 입력 패드의 손가락은 제 것이다), 화면이 잡은 손가락과 그것이 무엇 위인지 `Claim<T> { track, on }`(칸의 선과 들린 타일, 색 고르개, 캡처), `LongPress::arm(루프, 시간, 토큰, 함수)`와 `fraction`. 손맛 값(고무줄 한계, 정착 문턱, 스프링 ω, 길게 누르기 시간, 열림 문턱)은 부르는 쪽이 그대로 넘긴다: 키트는 코드만 하나로 했고 값은 하나로 하지 않았다. 손가락이 놓을 때만 그 속도로 `go`·`release`하고, 손가락 없이 목표를 바꾸는 곳(초점 선과 흐림, 배너, 알림 묶음과 틈 메우기, 독의 숨김, control center의 깊이·펼침·비밀번호·휠, 트레이의 단계·휠, 화면 공유 고르개, 잠금 패널, 창 바꾸기의 나타남과 고른 판, OSD의 나타남과 막대, 창의 나타남과 닫힌 창의 유령)은 `aim`(또는 `Motion::shift`)으로 지금 속도를 잇는다. 글꼴·반지름·시간 상수와 간격(`SPACE_XS`·`SPACE_S`·`SPACE_M`·`SPACE_L`·`SPACE_XL`, 4·8·12·16·24)과 손가락이 누르는 줄의 높이(`ROW` 44, `ROW_TALL` 52)는 `subline-desktop`의 `theme.rs`이고 화면 파일은 제 `PAD`·`MARGIN`·`GAP`을 두지 않고 그것을 쓴다(다른 모듈이 읽거나 이름이 뜻을 말하는 것만 이름을 두고 값은 토큰이다. 점·칸·글자 사이의 2·3·5·7, 읽기만 하는 줄의 높이, 화상 키보드의 제 기하, mm로 정한 크기는 부품 안의 치수라 그대로다), 색은 지금 모양 묶음의 팔레트(`look::pal()`, [모양 묶음](design/looks.md))이고 묶음이 정하는 부품(점이나 세그먼트의 큰 숫자, 점 줄, 테두리 카드, 테두리 굵기, 모서리 `parts::radius`)은 `parts/`(부품마다 파일 하나), 유리 판(`parts::glassed`가 판의 보통 칠 앞에 `glass::GlassSlot`을 두고, `render_elements`가 `Bake::glass`로 GPU에서 그 자리를 뒤의 요소를 다시 그려 흐리고 휜 그림으로 바꾼다. pixman은 칠을 그대로 둔다, `glass/`), 제 크기와 다르게 그리는 창(줌이 1이 아닐 때)은 `Bake::sharpens`인 렌더러에서 `sharp::Sharp`로 감싸 Catmull-Rom 셰이더로 그린다(`display.sharp_scaling`, `sharp.rs`. 이름공간을 바꾼 id라 들어오고 나갈 때 다시 그려진다), 0..1 정착 문턱은 `motion::SETTLED`, 그리기 도우미(`shell`, `centered`, `pill`, `close_disc`, 독·홈·오버뷰의 격자·화상 키보드의 메뉴 `PlacedMenu`(놓은 판과 줄 `MenuRow`, 무엇을 고르는지, 누른 줄, 그려지는 `DrawnMenu`)·`menu_place`·`menu`, 앱의 아이콘이나 머리글자 `app_mark`(앱 색의 판 위 머리글자 `Initial::tiled`, 창 바꾸기·화면 공유 고르개가 창의 앱을 찾는 `WindowApp`, 독과 그 둘이 아이콘을 타일 모서리로 깎는 `icons.rs`의 `Icons::tile`), `spark_bars`, 크기가 바뀌는 큰 둥근 판 `rounded_slab`, 버퍼를 프레임마다 이어 쓰는 단색 사각형 `solid`와 수가 바뀌는 단색들의 버퍼 `Solids`(`nth`: 프레임의 몇째 단색인지로 버퍼를 고른다))는 `draw.rs`, 한 번 굽고 텍스처로 보이는 것은 `bake.rs`다(`Baked::element_part`는 텍스처의 일부를 보인다. `Baked`는 만들어질 때 열쇠의 `Picture::KIND`로 `mem::Counted`를 쥐어, `subline msg mem`이 캐시를 돌지 않고 종류마다 수와 바이트를 안다). `subline-motion`의 움직임 줄이기 빠르기(`set_pace`, `access.rs`가 정한다)와 놓은 것의 감쇠(`set_damping`, `gesture.spring_damping`을 `settings.rs`가 정한다)는 프로세스 전역이다: 모든 스프링이 같은 값을 읽고, 바뀌면 다음 틱부터 모두가 따른다. 인자로 넘기지 않는 것은 정해 두고 쓰는 값이라 부르는 곳만 길어지기 때문이다(2026-11-07 사람 "68 권고대로"). 그 값을 바꾸는 크레이트 시험은 제 시험 파일(`tests/pace.rs`·`tests/damping.rs`)이라 다른 시험과 한 프로세스에서 돌지 않는다.

홈(`home/`, 굽기는 `draw.rs`, 배치는 `layout.rs`)은 디스플레이마다 텍스처 둘을 갖는다(`Desk.home_baked`, `HomeBaked`). 띠 텍스처(`Bands`)에는 홈의 층이 가리는 차례대로 위에서 아래로 한 번씩 구워진다: 격자의 아이콘, 격자 위의 글자(시계, 날짜, 검색 글자), 격자의 나머지(이름, 머리글자, 판), 검색 칸. 격자의 띠는 스크롤되는 부분(`Sheet`: 찾은 줄, 자주 쓰는 앱 줄과 구분선, 모든 앱, 머리글)이고 검색하지 않을 때의 높이보다 줄지 않아 검색해도 텍스처 크기가 그대로다. 다 보이는 자리(불투명)는 띠를 그 차례로 그리되 격자는 지금 스크롤에서 보이는 것의 위아래 끝(`Sheet::showing`)만 잘라 옮긴다. 방향키로 고른 것의 판과 앱 메뉴는 굽지 않고 그 위에 요소로 얹는다. 찾은 줄(`found.rs`)과 자주 쓰는 앱(`launches.rs`, 바뀔 때만 다시 센다)은 `HomeFacts`로 들어와 굽기 열쇠에 든다. 흐려지는 자리는 띠로 맞춘 화면 크기의 텍스처 하나를 흐리게 그린다(층을 따로 흐리면 겹친 곳이 달라진다). 띠가 8192 px보다 길면 예전처럼 홈 전체를 스크롤마다 굽는다.

화상 키보드(`osk/draw.rs`)는 판 크기의 텍스처 둘을 갖는다(`Osk.baked`, `OskBaked`): 판과 키의 몸통(`keys`), 그 위의 글자와 잠금 표시(`labels`). 눌린 키는 몸통과 글자 사이에 그려져서 하나로 구울 수 없다. 프레임은 앞에서부터 팝업·미리보기, 글자 텍스처, 눌린 키, 몸통 텍스처, 판 위의 그림자(단색 8줄)다. 그림자는 투명 위에 구우면 반올림이 달라져 요소로 남긴다. 텍스처의 열쇠는 그 안에 그릴 표시(`Mark`) 목록 자체와 크기·배율이라, 층·래치·한/영·크기가 바뀔 때만 다시 굽는다. 키보드가 내려가 있는 동안(또는 제 디스플레이에 떠 있는 동안) `osk_prepare`가 그 디스플레이의 모든 층(한글·영문, Shift, Shift 잠금, 기호, Fn)의 글자와 키 모양을 꼽아 두고, 타이머가 1 ms쯤 걸리는 여덟 개씩 래스터해 붙든다(`Hold::Osk`). 다 되면 `osk_bake_ahead`가 그 디스플레이의 다음 프레임에 지금 상태의 텍스처를 미리 굽는다. 크기나 배율이 바뀌면 붙든 것을 놓고 다시 한다 \[잠정\].

스킨에 셰이더가 있으면(`Osk.shaders`, `Shading`) `osk_elements`가 두 텍스처를 `osk_shader::Shaded`로 감싸 키 셰이더를 지나 그리고, 몸통 텍스처 뒤에 `ShadedFill`(판을 칠하는 픽셀 셰이더)을 둔다. 그때 판은 굽지 않는다(굽기 열쇠에 든다). 셰이더 요소는 제 커밋 수를 갖고 시간이 흐르는 동안만 올린다(`Shading.awake`가 `is_moving`에 든다). 그리기는 `Bake`의 `through`·`shade`라 GLES만 셰이더를 쓰고 pixman은 그냥 그린다. 프로그램은 EGL 문맥의 user_data에 열쇠(소스의 해시)로 둔다. 셰이더 소스의 변환(`prepare`)과 시간 판단은 화면 셰이더와 같은 `user_shader.rs`다.

## 설정 앱

```mermaid
graph TB
  main["main.rs"] --> window["window.rs<br/>묶음 머리글이 있는 사이드바·검색·페이지 스택"]
  window --> search["search.rs<br/>낱말로 설정 찾기"]
  window --> pages["pages.rs<br/>페이지 표 PAGES: 묶음 Section, build 함수와 PageCtx"]
  pages -->|knobs::page| knobs["knobs.rs<br/>설정 하나 → 줄, Control"]
  knobs --> rules["rules.rs<br/>다른 설정을 따르는 줄"]
  pages -->|build| custom["페이지 모듈<br/>display_page·displays·shaders·grid_page·home_page·pip·keys·keyboard·osk·gestures·edges<br/>sound·apps·pinned·hidden·autostart·tour·about·about_device"]
  pages -->|build| system["system.rs SystemPage<br/>wifi·bluetooth·printers·power·datetime·locale·users"]
  custom & system --> widgets["widgets.rs·ui.rs<br/>버튼·줄·콤보·앱 아이콘·토스트"]
  custom --> installed["installed.rs<br/>설치된 앱 고르기"]
  knobs & custom --> file["file.rs<br/>config.toml 큐·감시"]
  system --> bus["bus.rs<br/>zbus 동적 프록시·watch"]
  custom --> ipcs["ipc.rs → subline-ipc<br/>Version·Bindings·Outputs"]
  file --> config["subline-config<br/>설정 표·동작의 글"]
  window --> appstate["state.rs<br/>앱이 기억하는 것"]
```

- **페이지**: `PAGES`는 사이드바 차례이고 항목마다 묶음(`Section`: 머리글 없는 맨 위의 둘러보기, 연결·화면과 소리·입력·작업 공간·셸·시스템)이 있다. 한 묶음의 페이지는 이어져 있고(시험), 사이드바는 GTK 목록의 머리글 함수(`section_header`)로 묶음의 첫 줄 위에 머리글을 단다. 머리글은 줄이 아니라 줄의 차례가 곧 `PAGES`의 차례다. 페이지를 나눌 때는 옛 id를 첫 부분에 남긴다(`--page`와 기억한 페이지). 없앤 페이지의 id는 남기지 않는다. 항목마다 `build: fn(&mut PageCtx) -> PreferencesPage`가 있다. `PageCtx { ui, file, page, rows }`의 `page`가 그 항목이라 페이지가 자기를 다시 찾지 않고, `ctx.group()`·`add_groups()`가 설정 줄 묶음을 만든다. 설정 줄만 있는 페이지는 `knobs::page`다. `edges::page`는 구역의 동작을 화면 그림(`Map`)으로 보인다: 구역의 자리 `zone`, 누른 것 `hit`, 끈 경계 `dragged`가 위젯 없는 함수라 시험이 그것을 부른다. `gestures::page`는 세·네 손가락의 knob 열둘을 표 하나로 놓는다. `display_page::page`는 모양 묶음 뒤에 고른 묶음의 조절값을, 배경 묶음 앞에 배경 그림 줄을, control center 배치 뒤에 타일 목록을 끼우므로 모양 페이지와 control center 페이지가 함께 쓴다. 디스플레이 페이지(`displays::page`)는 밝기와 야간 조명 묶음을 맨 위에, 회전과 접힌 세부 설정을 디스플레이들의 묶음 뒤에 둔다. 독 페이지는 `pinned::page`(고정한 앱 목록과 독의 knob)다.
- **설정 줄**: `knobs::row`가 종류(수·켜고 끄기·고르기·색·글)마다 `Control` 하나를 만들고 쓰기·기본값으로·파일 따르기는 한 번만 한다. 부제는 설명의 첫 문장이거나 고를 것을 늘어놓는 쌍점 앞의 말이고(`knobs::brief`) 나머지는 줄의 (i) 단추가 펼친다. `knobs::group`은 `pages::FOLDED`의 knob을 묶음 끝의 접힌 줄에 넣고, 그런 knob뿐인 묶음은 묶음 이름의 접힌 줄 하나로 만든다(한 묶음이 접는 것은 없거나 둘 이상이다, 시험). 다른 설정에 따라 줄이 흐려지거나 숨거나 제목이 바뀌는 규칙은 모두 `rules.rs`의 `look()`·`steps()`에 있다.
- **시스템 페이지**: 시스템 버스를 읽는 일곱 페이지는 `system::page(ui, build)`로 만든다. `System`(ui, bus, page, kick, `fill()` 보호)과 `SystemPage`(보낼 서비스들, 늦춤, 보이는 동안의 주기, `refresh()`)가 "버스 없음" 자리, 한 번에 하나만 도는 watch, Weak로 멈추는 주기 타이머를 맡는다. 사람이 바꾸는 위젯을 채울 때는 읽기를 다 한 뒤 `fill()` 안에서 한 번에 `render`한다.
- **모델과 뷰**: GTK 없이 계산하는 부분은 페이지 옆 하위 모듈에 시험과 함께 있다: `displays/model.rs`, `sound/graph.rs`, `wifi/nm.rs`, `power/battery.rs`, `autostart/entries.rs`.
- **이름**: 핸들러에 넘기는 페이지는 `this`, 위젯을 채우는 동안의 표시는 `filling`, 읽고 보이기는 `refresh`, 보이기만은 `render`다. 실패는 `Ui::report(what, err)`가 stderr와 토스트로 알린다.
- **동작 표**: 키와 제스처와 IPC가 부르는 셸 동작은 `subline_ipc::Action` 하나다(`actions!`의 줄마다 이름, 묶음, 제스처에 쓸 수 있는지. `Action::ALL`이 설정 화면의 차례). 글은 `subline_config::Label`이 붙이고 `GESTURE_ACTIONS`는 표에서 만든다. 키·엣지에 적는 말(`bind::Bound`)도 컴포지터와 설정 앱이 같은 타입을 쓴다.

- **다시 시작**: IPC `restart`나 동작 `restart` → `Subline::restart`(배치를 바로 쓰고 `restart_requested`, 루프를 멈춘다. 답은 그 앞에 나간다) → `main`이 루프가 끝난 뒤 `restart::run`: 도우미(`restart::helper`로 띄운 xwayland-satellite)를 끝내고, 상태를 버리고, 시트의 소스(`Backend::seat_source`)를 루프에서 빼 시트를 닫고, 디스크립터를 close-on-exec로 해서 처음의 명령줄·환경으로 설치된 파일을 exec한다. 새 이미지는 `restart::restarted()`로 알고 같은 Wayland 이름을 잡으며, udev는 시트를 다시 해 보고 첫 pageflip을 지켜본다. 자세한 것은 [시험과 검증](testing.md#제자리-다시-시작).

## 시험

- **순수 크레이트와 모듈 단위 시험**: `cargo test -p subline-config -p subline-ipc -p subline-gesture -p subline-osk-layout -p subline-hangul -p subline-sysinfo -p subline-i18n -p subline-layout -p subline-geom -p subline-grid -p subline-motion -p subline-desktop -p subline-calendar -p subline-power -p subline-color -p subline-services -p subline-tutorial -p subline-settings -p subline-check`(모두 함께 도는 명령은 [AGENTS.md](../AGENTS.md)). 배치 모델은 연산을 무작위로 섞어 모델이 온전한지 본다(`crates/layout`의 `lib.rs`의 `operations_at_random_keep_the_model_whole`, `bsp.rs`의 `operations_at_random_keep_the_tree_whole`). 인식기는 실제 터치 기록을 재생한다(`crates/gesture/tests/recorded.rs`).
- **headless 통합 시험**(`crates/compositor/tests/*.rs`, `cargo test -p subline`): 진짜 `subline --headless` 프로세스를 제 `XDG_RUNTIME_DIR`로 띄우고 IPC와 Wayland 클라이언트로 몬다. 도우미는 `tests/common/`(`Compositor`, 최소 클라이언트 `client.rs`·`shell.rs`, 키, 입력기, 캡처, 세션 버스 `bus.rs`, 그리고 `control.rs`만 끌어 쓰는 가짜 시스템 `services.rs`: 제 버스의 NetworkManager·BlueZ와 `wpctl`·`pw-dump` 대본, rfkill 파일. 그것을 `--system-services`로 띄운 headless가 제어 스레드로 부른다). 컴포지터는 `Compositor::start(크기)`, 다른 것이 있으면 `Compositor::new(크기)`에 `rotation`·`args`·`envs`·`config`를 붙여 `start()`(렌더 노드면 `gpu()`)로 띄우고, 기계와 떼는 환경은 `common::isolated` 하나다. 창은 `Compositor::open`(포커스와 첫 버퍼까지 기다린다), 다른 창은 `TestWindow::open_spec`과 `Spec`, 키는 `key`(KeyTap)와 단축키 `keys`, 사람이 볼 그림은 `keep`·`keep_still`이다. control center의 부분은 화소 자리가 아니라 IPC 상태의 `control`(타일, 누를 곳의 사각형, 자세히의 줄)로 찾고(`Compositor::cc_tap`·`cc_hold`), 알림 패널의 탭은 `panel_tabs`로 찾는다(`tap_tab`). headless는 다시 그리기를 부르거나 움직이는 동안 늘 pixman으로 그려서 그리기 경로도 시험된다. 디버그 빌드라 매번 `verify_invariants`가 돈다.
- **GPU headless**(`subline --headless --gpu`, `tests/gpu.rs`): 렌더 노드의 GLES로 그려 기기의 그리기 경로(`gpu.rs`), dmabuf 가져오기, 화면 셰이더까지 시험한다. 렌더 노드가 없으면 건너뛴다. `SUBLINE_TEST_GPU=1`이면 모든 headless 시험이 GPU로 돈다. 자세한 것은 [시험](testing.md#gpu-headless와-성능-기준선).
- **성능 기준선**(`tools/bench.sh`, `benches/shell.rs`): release 빌드의 GPU headless에서 시나리오마다 `perf`와 CPU 시간·메모리를 재어 `perf/baseline/<호스트>.json`과 비교한다. `--against <리비전>`은 그 리비전을 따로 지어 옛것과 새것을 번갈아 재고 옛것과 견주며(`Compositor::new(..).bin`, `common::binary`), `--profile`은 `profiling` 프로필로 지은 컴포지터에 `perf record`를 붙인다. `perf`는 build마다 `Paint`의 캐시가 새로 래스터한 것을 종류마다 센다(`Paint::rasters`, `text::RASTER_KINDS`). 자세한 것은 [시험](testing.md#성능-기준선).
- **장면 비교**(`tools/scenes.sh`, `tests/scenes.rs`): 정한 장면들을 옛 리비전의 컴포지터(`tools/against.sh`가 bench와 같은 곳에 따로 짓는다)와 이 트리의 것으로 같은 기계에서 찍어 화소마다 비교한다. 기준 그림은 두지 않는다. 그리기 리팩터는 차이가 0이어야 한다. 자세한 것은 [시험](testing.md#장면-비교).
- **무작위 시험**: `tests/random.rs`가 창(타일, 화면 속 화면, 대화상자가 딸린 것, 전체 화면, 서랍)·격자·디스플레이를 씨앗 있는 무작위 차례로 바꾸고, 컴포지터는 바뀔 때마다 규칙을 확인하며 시험은 IPC로 본 상태를 맞춰 본다. `tests/replay.rs`는 기록한 터치(`traces/`)를 재생한다.
- **실기기 검사**(`tools/device-check.sh`, `crates/check`): 살아 있는 세션을 밖에서 읽고(조용한 단계), 주인이 손을 뗐을 때 uinput 터치·키와 검사 훅(`sensor`, `screen-power`, `feedback` 이벤트, `inputs`, `home-apps`, `close-window`)으로 몬다(운전 단계). 층마다 무엇을 확인하는지와 아직 못 하는 것은 [시험과 검증](testing.md)에 있다.
- **다시 시작**(`tests/restart.rs`): 바이너리 사본으로 띄운 headless를 그 파일을 바꾼 뒤 다시 시작해, PID·소켓이 같고 바꾼 파일이 돌며 배치가 바로 저장되고 디스크립터가 새지 않으며 앱의 창이 제자리로 오는지 본다. DRM 검사의 `a_restart_takes_the_card_again`이 vkms에서 카드와 vblank를 다시 얻는지 본다.
- **설치 스크립트 시험**(`tools/session/install-selftest.sh`): `install.sh`의 Debian 쪽(`install-debian.sh`)가 하는 설치·업데이트·`greeter`·`rollback`·`uninstall`을 namespace의 overlay에서 새 기기부터 돌린다([설치](install.md), [시험과 검증](testing.md#설치한-뒤)).
- **DRM 검사**(`tools/drm-check.sh`, `tests/drm.rs`): vkms의 configfs로 만든 가상 카드와 따로 둔 시트(`seat-subline-check`)에 두 번째 `subline --drm`을 띄운다(`--drm-device`·`--seat`, libseat의 noop 백엔드, `SUBLINE_BUILTIN_CONNECTOR=Virtual-1`이 내장 패널 자리). 진짜 udev 백엔드의 KMS·pageflip·핫플러그·libinput을 지나고, 커넥터를 꽂고 빼며 커널의 원자 상태(debugfs)로 맞춰 본다. 변수가 없으면 시험은 그냥 지나간다.
- **같은 결과**: headless 시험에는 기계의 것이 그려지지 않는다. 시계는 `SUBLINE_CLOCK`에 서 있고(`TZ=UTC`), `/sys`·`/proc`는 `SUBLINE_SYSINFO_ROOT`의 작은 가짜 기계를 읽고, 홈에는 아이콘 없는 앱 34개만 있다(아이콘 테마만 기기의 것). 시험은 시간이 아니라 일어난 일을 기다린다: 시험 클라이언트는 커밋 뒤에 보낸 `wl_display.sync`가 돌아와야 그렸다고 하고(`Synced`, `TestWindow::caught_up`), 긴 누름은 `long_presses_waiting`이 0이 될 때까지(`Compositor::wait_held`), 설정은 `settings_reads`가 늘 때까지(`Compositor::configure`) 기다리며, 프레임 시험은 정한 시간 동안의 개수가 아니라 정한 개수가 걸린 시간을 잰다. 부하 속에서도 실패하지 않아야 하고, 실패하면 다시 돌리기 전에 원인을 찾는다. 자세한 것은 [시험과 검증](testing.md#headless-시험이-같은-결과를-내는-법).

## 용어 \[잠정\]

같은 낱말이 둘 이상의 뜻으로 쓰이는 것이 코드를 읽기 어렵게 하는 가장 큰 이유다. 리팩터링에서 이름을 이 표로 맞췄고, 새 이름도 이 표를 따른다. 셋째 칸은 일부러 남긴 것과 옛 이름이다.

| 뜻 | 쓸 이름 | 남긴 것, 옛 이름 |
| --- | --- | --- |
| 격자의 칸을 나눠 가진 자리 하나 | **Tile** (`tile.rs`의 `Tile`: `Window`나 `Coming`). 창을 말할 때만 window | 배치 모델의 메서드 이름(`add_window`, `windows()`)은 타일을 뜻한다: 모델은 든 것이 무엇인지 모른다 |
| 열린 앱의 창이 올 타일 | **Coming** (`Tile::Coming`, `launch::Coming`, `launched.comings`, 공간에 놓인 것은 `Desk.scene.comings`). 그 위의 그림은 card(`launch::Card`·`Carded`) | 옛 실행 카드(`Launch.card`), `tiles.pending` |
| 화면 하나(모니터, 패널) | **Display** (`displays.rs`의 `Display`·`Displays`). 함수도 `display`: `grid_of_display`, `display_of_grid`, `add_display`·`remove_display`, `arrange_displays`, `display_key`(EDID), `touch_displays`, `osk_display`, `display_towards` | 옛 `Screen`·`screens.rs`·`with_screen`. 남긴 것: 영어 주석의 screen, 회전의 좌표 변환 `to_screen`, 인식기의 `screen_mm`·`set_screen`(손가락이 닿는 면), 설정 키 `screen_shader` |
| 백엔드가 아는 커넥터 설명 | **Head** | |
| Smithay의 출력 | `Output` (smithay 타입에만) | |
| 디스플레이 하나의 셸 상태 | **Desk** (`Display.desk`, 디스플레이가 없을 때 `Displays.spare`) | 디스플레이마다 도는 것은 `displays_tick`·`display_animating(i)`. 상단 바의 격자 번호 상자는 `BOX`(옛 `DESK_*`) |
| 디스플레이 위 가장자리의 셸 띠(홈 단추, 작은 격자, 창 아이콘, 상태) | **TopBar**, 한국어로 상단 바 (`top_bar.rs`의 `TopBar`·`TopBarLayout`·`TopBarClick`·`TopBarTarget`, 높이 `TOP_BAR_H`, 자리 `top_bar_reserve`, 표면 `SurfaceId::TopBar`, 설정 `[top_bar]`·`shell.top_bar`, IPC `top_bar_monitor`·`top_bar_grids`·`TopBarGrid`, 모양 파일 `[colors.top_bar]`) | 옛 이름은 스트립(strip, `strip.rs`, `[strip]`, `shell.strip`). 맨 `bar`는 그림 속 막대(OSD, 모니터 그래프, 진행)이고, 다른 셸이 layer-shell로 띄우는 바는 layer의 바다. Alt+Tab의 창 줄(`switcher.rs`)은 상단 바가 아니다 |
| 화면에 알리는 디스플레이 하나의 값 | **Here** (`surfaces.rs`) | |
| 화면이 읽는 문맥과 바라는 일 | **Cx**·**Fx** (`surfaces.rs`) | |
| 디스플레이의 격자를 카메라로 본 모습 | **Scene** (`scene.rs`) | |
| 디스플레이를 말하지 않는 코드가 읽는 디스플레이 | **손에 든 디스플레이** (`Displays.at`) | 잠깐 옮기기는 `with_display(출력, f)`, 번호로 세는 코드의 `with_display_at(i, f)` |
| 번호 붙은 격자(1~9) | **Grid** (`grids.rs`의 `Grids`) | 격자의 크기는 `Layout::grid()`(행과 열) |
| 격자 안의 배치 모델 | **Layout** (`subline-layout`의 `Layout<W>`, 창으로는 `Layout<Window>`. 셸의 격자 하나는 그것을 감싼 `tile::TileLayout`(`Layout<Tile>`)) | 옛 `Ribbon<W>`(`ribbon.rs`). 셸 화면의 자리 계산은 `DockLayout`·`TopBarLayout`·`CardLayout`·`PanelLayout`·`GreeterLayout`·`CcLayout`·`MediaLayout`, 창을 다시 놓기는 `relayout`·`layout_here` |
| 격자의 칸 | **Cell** (`subline_layout::Cell`: `windows`, `active_tile`, `tiles`, `maximized`. `Layout`의 `cells`·`current_cell`·`go_to_cell`, 칸의 자리 `cell_of`·`cell_beside`·`restore_cell`·`tile_rects(cell)`, 방향은 `Dir` 하나로 `focus`·`move_tile`·`go`·`has_cell`. 세션 파일의 `SavedCell`·`SavedWindow`, 설정의 `cell_names`, 오버뷰의 칸 목록 `CellRow`) | 옛 이름은 워크스페이스(workspace). 리본처럼 위아래로 쌓던 워크스페이스(`workspaces.mode`의 fixed·dynamic, 열 너비 `ColumnWidth`)는 2026-11-06에 없앴고 그 뒤 모델의 이름도 칸으로 바꿨다(옛 `Workspace`·`focus_workspace_at`·`focus_column`·`move_column_to_workspace`, 그 뒤 `active_cell`·`focus_cell`). 밖에서 보이는 이름도 칸과 타일로 바꿨다([용어](proposals/terms.md)): IPC의 `cells`·`current_cell`·`CellState`(`tiles`·`active_tile`)·`TileState`, 요청 `cell`, `FocusChanged`의 `cell`, 동작 이름(`focus-left`, `move-tile-up`, `cycle-split`, `grow-tile`, 바인딩 `cell:N`), 설정 키 `[grid]`(옛 `[workspaces]`), 세션 파일의 키 `cells`·`windows`(옛 `workspaces`·`columns`). |
| 셸 전체의 색과 부품 모양 | **Look**, 한국어로 모양 묶음 (`subline-look`의 `Look`, 고르기는 `looks.rs`) | 화면 색의 변환(`subline-color`의 `Grade`: 색온도·반전)과는 다른 것이다 |
| 홈의 스크롤되는 부분과 그 배치 | **Sheet** (`home/layout.rs`: 앱 하나의 자리 `Slot`(옛 `Cell`, 격자의 칸과 겹쳐 바꿨다), 찾은 줄 `Line`, 방향키가 고르는 차례 `Pick`) | 홈 검색이 앱 말고 찾은 것은 **Found**(`found.rs`의 `Found`·`FoundKind`, 읽어 둔 것 `FoundSources`). 앱을 연 기록은 **launches**(`launches.rs`) |
| 셸의 보기 상태(칸 화면·오버뷰·홈) | **View** (`View::Cell`·`Overview`·`Home`). 칸 화면은 지금 칸 하나를 제 크기로 보는 평소의 보기 | 옛 `View::Ribbon`(설계의 "리본", 2026-11-23 바꿨다, [용어](proposals/terms.md)). 제스처의 단계 `Level::Cell`도 같은 뜻. 문서와 주석은 "칸 화면"(영어 "cell view"), 배치 모델의 칸(`Cell`)과 헷갈리지 않게 |
| 줌아웃해 격자 전체를 보는 오버뷰의 다음 단계 | **whole** (`overview-whole` 동작, `set_whole`·`whole_stage`, 설정 `overview.whole_*`, IPC `whole`), UI로는 한눈에 보기 | |
| 디스플레이의 보이는 사각형 | **Viewport** (`viewport()`, `main_viewport()`) | 옛 `view()`·`main_view`. 지역 변수 `view`는 남았다 |
| 창이 놓이는 사각형 | **work area** (`work_area()`, 네 변의 `insets()`) | 옛 `TOP_BAR_H` 직접 사용 |
| 주 디스플레이 | **main** (`main_output`, `is_main`. 가속도계를 따라 도는 것은 내장 패널(`builtin`)뿐이라 `turns(i)`, 터치는 `turned_touch`. 패널이 꺼져 모니터가 첫 디스플레이가 되어도 모니터는 돌지 않는다) | 옛 `primary_output`·`is_primary`. IPC `OutputInfo.primary`는 클라이언트를 위해 그대로 |
| 보기가 쉬는 자리 | **rest** (`displays::Rest`, `Desk.last_rest`) | 옛 `Desk.settled`. `settled`는 움직임이 멎었는지(`Slide::settled`, `motion::SETTLED`)만 뜻한다 |
| 목표 위에 얹힌 움직임 | **motion** (`Slide.motion`, `Desk.scene.motion`) | `tick_motion`이 프레임마다 한 번 민다 |
| 디스플레이의 셸에서 `Scene`을 만드는 재료 | **Scenery** (`scene.rs`, `Desk.scene`: 카메라, 칸의 움직임, 공간에 놓인 칸·카드·모든 칸, 오버뷰). `Scene::of(cx, shell, scenery, …)`, `Cx`가 없는 곳은 `Scene::new` | `Scene`은 그것을 한 프레임에 읽는 것이고 들고 있지 않는다 |
| 인식기의 제스처가 셸에서 움직이는 것 | **Gestures** (`gesture.rs`, `Subline.gestures`: 칸 화면의 `Drag`, 셸의 `Swipe`, `EdgePull`, 위에서 당긴 `TopZone`) | 인식기(`recognizer`)와 그 설정은 맨 위에 둔다 |
| 키·제스처에 묶인 것 | **Bound** (`action.rs`) | 제스처가 시작한 곳에서 할 일은 `GestureBound`, 클라이언트가 묶은 전역은 `BoundMethod`(input-method)·`BoundManager`(output-management) |
| 셸 단축키가 가져가지 않은 키의 주인 | **TextOwner** (`Field`·`External`·`Builtin`·`App`) | |
| 키보드 포커스의 주인 | **KeyboardOwner** (`keyboard_focus.rs`) | |
| 그리터와 잠금 | **modal** (`modal()`, `ModalKind`) | 옛 `greeter.is_some()` 검사 |
| 앞으로 나올 권리 없이 창을 부른 것 | **attention** (`Subline.attention`, `attention.rs`, UI "주의 요청") | 다른 OS의 urgent, 깜빡임. 트레이의 `NeedsAttention`과는 따로 |
| 화면·잠금·잠을 정하는 것 | **policy** (`subline_power::Policy`, 사건 `Event`, 할 일 `Effect`), 컴포지터 쪽은 **Power**(`power.rs`) | 제공 층의 전원 프로필은 `providers::Power` |
| 잠금 자리를 채운 것 | **Holder** (`lock/mod.rs`: `Own`·`Client`·`Waiting`·`StandingIn`·`Broken`) | 클라이언트의 것은 `lock::Client`(옛 `lock.rs`의 `Lock`) |
| 자체 잠금의 풀기 칸과 비밀번호 | **Unlock**(`lock/unlock.rs`, 단계 `Stage`, 버퍼 `Secret`), 잠금 화면이 보이는 것은 **model**(`lock/model.rs`), 모양은 **style**(`lock.style`, `lock/style.rs`의 `Styles`가 고른다: 내장 A `clock.rs`·B `notes.rs`·C `thumb.rs`·D `glance.rs`·E `dots.rs`, 사용자 스타일 `user.rs`), 그리는 조각은 **Item**(`lock/draw.rs`) | 사용자 스타일 파일은 `subline_config::lock_style` |
| 덮개·태블릿 모드 스위치의 상태 | **Switches** (`input/switch.rs`), 덮개가 내장 패널을 끈 것은 `panel_held` | |
| 터치패드 제스처를 누가 갖는지와 그 인식 | **PadGestures** (`input/touchpad.rs`), 인식은 `subline-gesture`의 **Touchpad** | |
| 네 엣지를 셋씩 나눈 열두 칸, 엣지 제스처의 단위 | **edge zone**, 한국어로 엣지 구역 (`subline_gesture::EdgeZone`: 엣지 `Edge`와 자리 `Zone`. 이름은 `top.left`·`right.bottom`처럼 엣지 다음에 자리: 가로 엣지는 `left`·`center`·`right`, 세로 엣지는 `top`·`center`·`bottom`. 코드의 `Zone::First`는 왼쪽이나 위, `Zone::Last`는 오른쪽이나 아래. 경계는 `Splits`, 설정 `edges.*`: 엣지마다의 키는 `subline_config::EdgeKnobs`가 구역의 이름에서 만든다, [엣지 구역](design/edge-zones.md)) | 상단 바의 `TopZone`(`shell.rs`)은 상단 바가 보이는 묶음이고 탭에만 쓴다. 옛 "우측 엣지 아래쪽 구간"(`keyboard_edge_from`)은 `right.bottom` |
| 엣지 구역이 하는 일 | **edge action** (`subline_gesture::EdgeAction`: `Zoom`·`Notifications`·`ControlCenter`·`DockHome`·`Keyboard`, 구역마다는 `Config.zone_actions`). 끄는 중인 것은 **EdgePull**(`gesture.rs`, `Subline.gestures.edge`) | 단축키와 세·네 손가락의 `Action`과 다르다: 단계가 있다. 옛 `TopStages` |
| 엣지에서 끄는 것이 거리에 따라 지나는 단들과 놓을 때의 판정 | **ladder**, 한국어로 사다리 (`subline_gesture::Ladder`: 단 `Stop`의 경계 `at_mm`·다 온 자리 `settle_mm`·`tick`, 판정 `Judge`: `Distance`·`Projected`). 그림이 따르는 값은 **depth**(`Ladder::depth`), 놓인 단은 `EdgeOutcome::Stage(n)`, 그 뜻은 컴포지터의 `landed`가 IPC의 `EdgeOutcome`으로 옮긴다 | 옛 `stage_at`·`release`의 엣지마다의 가지, 컴포지터의 `LEFT_OVERVIEW_MM`·`HOME_REVEAL_MM` |
| 터치패드 가장자리에서 멈춘 두 손가락 스크롤이 이어지는 것 | **edge continue**, 한국어로 가장자리에서 스크롤 잇기 (`input/edge_continue.rs`의 `EdgeContinues`, 판정은 `subline-gesture`의 **EdgeContinue**, 설정 `touchpad.edge_continue*`) | libinput의 가장자리 스크롤(`touchpad.scroll_method = "edge"`, 한 손가락)과 다른 것이다 |
| 터치 디스플레이를 다른 디스플레이의 키보드와 터치패드로 쓰는 것 | **input pad**, 한국어로 입력판 (`input_pad/`, `Subline.input_pad`, `input_pad_*`), 그 터치패드의 손가락 해석은 **Trackpad**(`input_pad/trackpad.rs`) | 기존의 `pad`(`PadGestures`, `pad_gesture`)는 물리 터치패드의 것이다 |
| 화상 키보드의 내장 배열, 그 키 묶음, 지금 보이는 것 | **style**(`subline_osk_layout::Style`: mobile, full, 세로·가로마다 `Arrangement.style`·`split_style`), **shape**(배열 파일의 형식 `Shape`, 내장 배열도 사용자 파일도), **page**(`subline_osk_layout::Page`: hangul, latin, symbols, symbols2, function. 한글·영문 페이지는 Shift 쪽과 함께 레이어 둘), **layer**(`Layer`: 지금 보이는 키, `Board.shown_layer`) | 패널의 page(`PageId`)와는 다른 크레이트의 것. 페이지를 고정하는 것은 `Board.locked`(옛 `symbols_locked`) |
| Alt+Tab의 최근 창과 줄 | **Switcher** (`switcher.rs`) | 셸 단축키를 막는 앱의 것은 inhibitor(Smithay) |
| 셸 위에서 해 보는 안내 | **tour**(컴포지터의 카드 `tour.rs`의 `Tour`, `tour_*`, 설정 앱의 `tour.rs`, UI "둘러보기"), 단계와 판정과 진행은 **tutorial**(`subline-tutorial`, 동작 `tutorial`, IPC `Request::Tutorial`·`TutorialState`, 진행 파일 `tutorial.json`) | 밖에서 보이는 이름(동작, IPC, 파일)이 tutorial이고 셸 안의 것이 tour다 |
| 셸 화면이 가져간 손가락 | **claim** (`*_claims`·`claims`가 가져가는지 답한다. 가져간 손가락과 그것이 무엇 위인지는 `touch::Claim<T>`, 손가락 자체는 `TouchTrack`) | 제 필드가 더 있는 화면은 제 구조체에 `track`을 둔다(`DockTouch`, `HomeTouch`, `ShellTouch` 등) |
| 셸 화면의 단추 하나와 그 자리, IPC로 | **ButtonRect** (`subline_ipc`: 캡처 모드, 컬러 피커, 둘러보기 카드) | 옛 `CaptureButton` |
| 닫힌 창이 그려진 자리에 남긴 마지막 모습 | **ghost** (`window_fades.rs`의 `Ghost`, 표면에서 가져온 그림 `Kept`), 나타나는 창은 **appearing** | 격자를 바꿀 때 떠난 창은 `GridFade`(`moves.rs`) |
| 창이 그려진 사각형에서 새로 놓인 사각형으로 옮겨 가는 것(전체 화면을 오갈 때, 새 크기를 늦게 그릴 때) | **morph** (`window_fades.rs`의 `Morph`·`window_morph`·`morphed`, 늦은 것은 `Resize.morph`) | 회전은 turn(`turn.rs`, `turns(i)`)이다. IPC의 디스플레이 상태 `turning`은 그대로 |
| 앱이 시작한 끌어 놓기(wl_data_device) | **dnd** (`dnd.rs`의 `AppDrag`, `Subline.dnd`, `dnd_*`) | 셸 제스처가 손가락을 끄는 것은 `gesture::Drag`(`Subline.gestures.drag`) |
| 같은 프로세스에서 바이너리를 다시 exec함 | **restart** (`restart.rs`, `Subline::restart`, 새 이미지는 `restarted()`) | 컴포지터에 딸린 프로세스는 **helper**(`restart::helper`) |
| 시스템 값의 한 영역과 그것을 보는 쪽 | **provider**, **Consumer** (`providers/`) | |
| 패널이 보이는 것 | **page** (`PageId`, `PageInput`) | |
| 알림 패널의 탭 | **tab** (`panel/tabs.rs`의 `Tab`·`TABS`, 디스플레이마다 고른 것은 `Panel.tab`) | 탭이 보이는 것은 page다 |
| control center의 타일 | **Tile** (`subline_config::ControlTile`, `control_center/tiles.rs`의 `TILES`·`TileRow`) | 옛 toggle(`TOGGLES`, `Hit::Toggle(i)`). 셸 화면의 타일(`tiles.rs`, bsp)과는 다른 것이다 |
| control center의 타일을 여럿으로 나눈 것 | **page** (`CcView.page`·`pages`, 한 페이지의 타일 수 `view::per_page`, 점 `Hit::Page`, IPC 상태의 `page`) | 패널의 페이지(`PageId`), 설정 앱의 페이지와 다르다 |
| 타일을 길게 눌러 판 안에 여는 것 | **Detail** (`control_center/detail.rs`의 `Detail`·`DETAILS`, 그 줄 `Row`), 깊이 `CcView.depth` | 설정 앱의 페이지와 다르다 |
| 자세히의 줄 가운데 `−` 값 `+`인 것 | **걸음 줄** (`detail::Kind::Step`, `Row::step`·`ladder`·`scale`, 단추 `Hit::Step`) | 슬라이더(`Slider`)와 다르다: 한 번에 한 걸음 |
| 화면에 보이는 색 | **grade** (`subline_color::Grade`: 행렬과 반전과 흰색의 밝기 `white`, 옛 `Look`. 셸의 모양 묶음 `Look`과 겹쳐 바꿨다), 그것이 가는 것은 **fade**(`Fade`), 디스플레이마다 행렬을 어디서 하는지는 **path**(`color::Path`: ctm·lut·shader·none), 화이트 포인트의 곡선을 어디서 하는지는 **curve**(`color::Curve`: degamma·lut·shader·none), 셰이더가 받는 것은 **tint**(`shader::Tint`) | 셸의 강조색은 accent, 포커스 선의 색은 border |
| 격자 밖에서 디스플레이의 구석에 떠 있는 창 | **pip** (`pip/`, `Subline.pip`, `pip_*`, 규칙 `subline_config::pip`) | 사람에게 보이는 이름은 "화면 속 화면" |
| 창 하나를 격자 밖에 담아 두는 번호 있는 자리 | **drawer**, 한국어로 서랍 (`drawer/`, `Subline.drawers`, `drawer_*`·`drawers_*`, 자리 하나는 `Slot`, 줄의 단추 `DrawerButton`, 놓이는 엣지 `DrawerEdge`, 닿은 곳 `Part`, 누구의 것인지 `Key`, 묶음 `Bound::Drawer`·`Bound::DrawerAt`과 여는 것 `Opens`, 엣지 동작 `EdgeAction::Drawer`) | 열기·닫기(창을 보이고 감춘다: open, close, 코드에서는 out·away)와 넣기·꺼내기(타일이 드나든다: put, take out)는 다른 말이다 |
| 앱의 상태 아이콘(StatusNotifierItem)과 그 메뉴 | **tray** (제공 층의 `providers::tray`: `Tray`·`Item`·`Menu`·`TrayCommand`, 패널 탭의 `panel/tray/`: `TrayView`) | 항목의 상태는 `providers::tray::Status`(상단 바의 `status.rs`와 다르다) |
| 셸이 찍는 사진의 대상(디스플레이, 모든 디스플레이, 창, 영역) | **shot** (`screenshot.rs`의 `Shot`, `Subline.shots`, IPC `shot`) | 클라이언트가 청하는 복사는 capture(`capture.rs`) |
| 화면을 찍은 그림이 무엇을 담는지 | **Rendition** (`subline_ipc::Rendition`: 화면에 나간 그대로 `AsShown`(셰이더, 성능 그래프, 커서), 깨끗한 `Clean { cursor }`). 찍기를 청한 곳에서 정해 `output_elements`·`render_elements`·`surfaces_elements`로 내려 준다, IPC `screenshot`의 `rendition` | 옛 `screenshot`의 `shown`, 색 고르기의 `picker.snapping`, `Backend::shot_shaded`. `capture::Capture`는 클라이언트가 청한 복사 하나다 |
| Wi-Fi 망에 이을 때 묻는 카드(비밀번호, 숨은 망의 이름과 보안), 핫스팟을 켜기 전과 그 이름·비밀번호를 묻는 같은 카드 | **join** (`control_center/join.rs`의 `Join`, `Subline.join`, IPC 상태의 `join`) | 패널 위, 화상 키보드 위쪽 자리에 선다. 셸 입력란(`Field`)의 `WifiName`·`WifiPassword` |
| 화면 공유로 무엇을 보낼지 고르는 판 | **chooser** (`chooser.rs`의 `Chooser`, `Subline.chooser`, IPC `choose-share`) | 포털의 것이 아니라 xdpw가 `subline msg`로 부른다 |
| 화면의 픽셀 하나의 색을 고르는 판 | **picker** (`picker.rs`의 `Picker`, `Subline.picker`, 동작 `pick-color`, 상태 `picker`, IPC `pick-color`) | 화면 공유의 고르기는 chooser |
| 무엇을 찍을지 화면 위에서 고르는 덮개 | **capture mode** (`capture_mode.rs`의 `CaptureMode`, `Subline.capture_mode`, 동작 `screenshot`, 상태 `capture`) | 끌면 영역, 누르면 창, 아래 막대 |
| 창 하나가 제 디스플레이 전체를 덮음 | **fullscreen** (`Subline.fullscreen`, `fullscreen_in_front`, `top_bar_covered`) | 칸을 채우는 타일은 **maximize**(`maximize-tile`, `Cell.maximized`) |

## 진행

리팩터링의 단계와 지금 상태다. 단계마다 한 일의 자세한 기록은 [기록](architecture-log.md#단계마다-한-일)에 있다.

| 단계 | 상태 | 남은 것 |
| --- | --- | --- |
| 0 결함 | 했다: 프레임 콜백·시계를 출력마다, 움직이는 프레임엔 `reposition`만, 설정 감시 도우미, IPC 큐, 실제 mm·배율, 패널 보기 상태를 디스플레이마다 | 기기에서 mm·배율·프레임 박자의 느낌 보기 |
| 1 안전망과 정리 | 했다: `verify_invariants`, 무작위 시험, headless 그리기, `theme.rs`, `work_area` | 규칙 8과 약속(11~13)은 확인하지 않는다 |
| 2 패널과 데이터 | 했다: `panel.rs`와 페이지, `notify/`·`control_center/` 나누기, `providers/`, `subline-sysinfo`, 탭 패널 | 숨은 모니터는 읽지 않는다(2026-10-15 사람 결정) |
| 3 핵심 | 했다: `Grids`, `State { backend, sub }`, `Desk`, 출력으로 찾기, `protocols/` | 창 색인은 만들지 않았다(재 보니 필요 없음) |
| 4 프레임 파이프라인 | 했다: `Backend` enum, `frame.rs`, 단계, presentation, 화면 셰이더 | "바뀌었거나 움직일 때만" 그리기(기기 perf 뒤) |
| 5 셸 키트와 화면 | 했다: 키트, 표면 표, 화면을 구조체로, `Here`·`Cx`·`Fx`·`Scene`, 바꿔 끼우기 없애기 | 손에 든 디스플레이에 남은 손가락과 모델, 시계·날짜 머리 |
| 6 데스크톱 관문 | 했다: 키보드 포커스 중재, 셸 프로필, layer-shell, session-lock, 캡처, 작은 프로토콜, input-method-v2, security-context, 패키징 | 미러의 layer 표면 |
| 7 설정 앱 | 했다 | |
| 이름 맞추기 | 했다 | 겹치는 타입 이름(아래) |
| 입력 장치([다음 할 일](design/roadmap.md#다음-할-일) 1) | 했다(2026-10-14): 기능 키, 덮개·태블릿 모드, 마우스·터치패드 설정, xkb 배열, 터치패드 제스처와 pointer-gestures, Alt+Tab, primary selection, keyboard-shortcuts-inhibit | 화상 키보드가 QWERTY 아닌 배열의 글자를 그리기와 사용자 배열 파일(2026-10-15 사람 결정, [입력](design/input.md)) |
| 전원 상태와 자체 잠금([다음 할 일](design/roadmap.md#다음-할-일) 3·4) | 했다(2026-10-14): `subline-power`, `power.rs`, `providers/logind.rs`, `lock/`(자리·클라이언트·자체 잠금·풀기·모델·모양 A–E와 사용자 스타일(2026-10-15)·PAM). portal Inhibit은 7에서 | 잠금 화면의 흐림(지금은 어둡게), B의 "알림을 누르면 그 앱으로" |
| 끌어 놓기([다음 할 일](design/roadmap.md#다음-할-일) 2) | 했다(2026-10-15): `dnd.rs`, 표면 표의 `DragIcon`, `tests/dnd.rs`와 시험 클라이언트 `common/dnd.rs` | X11 앱과의 끌기, 셸 화면을 놓을 곳으로. 다른 칸·격자로는 넘기지 않는다(2026-10-15 사람 결정, `dnd.edge_dwell`은 꺼진 채) |
| 화면 색([다음 할 일](design/roadmap.md#다음-할-일) 5) | 했다(2026-10-15): `subline-color`, `color/`(CTM·LUT·셰이더 색 단계), `protocols/gamma_control.rs`, `brightness.rs`와 `providers/light.rs`, `access.rs`, `subline_motion::set_pace`, control center의 야간 조명 타일, `tests/color.rs`·`gpu.rs`·`drm.rs`의 시험 | CRTC 속성을 따로 막는 커밋으로 보낸다(아래 남은 것). 해 질 녘 일정은 하지 않는다(2026-10-15 사람 결정) |
| control center 2.0([다음 할 일](design/roadmap.md#다음-할-일) 6) | 했다(2026-10-15): `subline-services`, `control_center/`의 `items`·`detail`·`join`·`ipc`, `providers/bluez.rs`, `screencast.rs`, `subline_sysinfo::rfkill`, 설정 앱 `tiles.rs`, `tests/control.rs`와 가짜 시스템 `common/services.rs` | NetworkManager 비밀 에이전트 \[미결\](비밀번호는 연결을 만들 때 한 번), PIN을 묻는 블루투스 기기, 화면 녹화의 소리 \[잠정\] |
| 포털([다음 할 일](design/roadmap.md#다음-할-일) 7) | 했다(2026-10-15): `portal/`의 채널·`inhibit`·`shortcuts`, `chooser.rs`, IPC `choose-share`·`app-shortcuts`, `tools/session/xdpw.sh`, 설정 앱의 앱 단축키, `tests/portal.rs`(xdpw 끝까지는 `SUBLINE_TEST_XDPW`) | 묶을 때 묻는 판과 키 바꾸기, 공유 중 표시, 로그아웃 막기의 쓰임 \[미결\](2026-10-15 미뤘다) |
| 화면 속 화면([다음 할 일](design/roadmap.md#다음-할-일) 8) | 했다(2026-10-15): `subline_config::pip`, `pip/`(규칙·구석·손가락·포인터 잡기·그리기), 표면 표의 `Pip`, IPC 상태의 `pip`, 설정 앱 `pip.rs`, `tests/pip.rs`와 시험 클라이언트의 `client::Pip` | 이번 작업에서 닫았다(2026-10-15 사람 결정). 오버뷰에서 작게 보이기는 제안으로만 |
| 트레이([다음 할 일](design/roadmap.md#다음-할-일) 8) | 했다(2026-10-15): 제공 층의 `providers/tray/`(watcher·dbusmenu `menu`), 패널의 `panel/tray/`(격자·메뉴·touch·view·ipc), 상단 바의 주의 점, `tests/tray.rs` | XEmbed, 툴팁 본문, 겹친 아이콘, 메뉴의 그림, 메뉴 여럿을 한 번에 \[미결\](2026-10-15 미뤘다) |
| 바탕 고르기([다음 할 일](design/roadmap.md#다음-할-일) 0) | 했다(2026-10-14): control center 타일 표 `TILES`, 알림 패널 탭 표 `TABS`(`panel/tabs.rs`), `input/` 장치 종류마다, `portal/` 인터페이스마다 | 페이지의 나눠 보내기(`page_size`·`page_input`·`page_elements`)는 아직 `PageId`의 `match`다(그리기가 렌더러 제네릭이라 표에 함수로 두지 못한다) |

## 늘릴 때의 규칙 \[잠정\]

(2026-10-14, 다음 할 일([로드맵](design/roadmap.md#다음-할-일))을 앞두고.) `Subline`은 이미 필드가 102개이고 `impl Subline`이 파일마다 붙어, 새 기능이 그 위에 필드와 메서드를 얹기만 하면 신 구조체가 된다. 새 기능은 다음을 지킨다.

1. **제 모듈, 제 상태**: 기능 하나는 제 디렉터리나 파일에 제 구조체(예: `power::Policy`, `lock::Lock`, `dnd::AppDrag`, `color::Night`)를 두고, `Subline`에는 그 필드 하나만 더한다. 다른 기능의 필드를 직접 고치지 않는다.
2. **결정과 효과를 나눈다**: 상태 기계(유휴→어둡게→끄기→잠금→절전, 덮개, 끌어 놓기의 단계)는 시각과 사건을 받아 다음 상태와 할 일(효과 목록)을 돌려주는 순수 코드로 두고, 효과는 셸 화면의 `Fx`처럼 한 곳에서 실행한다. Smithay에 기대지 않는 것은 크레이트로 빼서 백엔드 없이 시험한다.
3. **입력은 장치 종류마다**: `process_input_event`는 나누어 보내기만 하고, 키보드·포인터·터치·터치패드 제스처·스위치·펜은 `input/` 아래 제 파일에서 다룬다.
4. **바깥 서비스는 제공 층으로**: logind, iio-sensor-proxy(조도), NetworkManager, BlueZ, PipeWire, StatusNotifier는 `providers/`의 스레드와 스냅숏·명령으로만 만난다. 컴포지터 스레드에서 D-Bus를 기다리지 않는다. 버스 자체에 닿지 못하거나 버스가 사라지면 그 스레드는 끝나고 마지막 값이 남는다: 다시 잇지 않는다(버스 데몬이 다시 뜨는 것은 세션이 끝나는 것과 같다).
5. **portal은 인터페이스마다**: `portal/` 아래 Wallpaper, Settings, Inhibit, GlobalShortcuts, 화면 고르기를 따로 두고, 컴포지터와는 채널로 주고받는다.
6. **목록은 표로**: control center의 타일과 패널의 탭은 번호 `match`가 아니라 표(이름, 상태, 탭, 길게 눌러 여는 자세히)로 둔다. 타일이나 탭을 더하는 것이 표에 한 줄 더하는 일이 되게 한다.
7. **스타일은 데이터로**: 모양을 고르는 것(시스템 탭, 잠금 화면)은 같은 모델을 여러 그리기가 읽게 하고, 사용자 정의는 그리기 코드가 아니라 데이터(TOML)나 바깥 클라이언트로 받는다.
8. **크기를 본다**: 파일이 1200줄, 함수가 150줄을 넘으면 나눌 자리를 먼저 찾는다. `Subline`의 필드가 늘면 이 문서의 상태 모델에 적는다.

## 남은 것

- **다른 플랫폼에서 다시 쓰기**: Smithay가 없는 곳(macOS의 rift 갈래)에서 다시 쓰는 것은 설정·배치 쪽과 나누는 순수 크레이트다: `subline-geom`(점·크기·사각형·여백·`Rotation`, 겹치던 `bsp::Rect`와 `arrange::Rect`는 그 `Rect`의 다른 이름이 됐다. 디스플레이 변환은 `subline-config`의 `Transform`), `subline-motion`(움직임과 `Camera`, 설정에 기대지 않는다. 포커스 강조의 스프링은 창과 그리기 조각에 엮여 남았다), `subline-desktop`(`.desktop`·그림·시계 글·`theme`·터미널, 시계와 날짜의 글은 그 크레이트의 카탈로그), `subline-layout`(배치 모델과 세션의 저장 형식). 나누기는 여기서 멈춘다: 셸 화면의 모델(손가락 `TouchTrack`·`LongPress`, 알림, 패널, control center, 격자 `Grids`)을 `subline-shell`로 뺐다가 되돌렸다. macOS 쪽(rift-grid)은 제 셸 화면을 갖고, Smithay 타입과 오가는 변환만 늘었기 때문이다. 컴포지터는 경계에서만 `geom.rs`의 `to_smithay()`·`to_geom()`으로 바꾸고 `smithay::utils` 기하 타입을 계속 쓴다. 감지기 감시(iio-sensor-proxy의 가속도계를 D-Bus로, `providers/accel.rs`)와 터치 이벤트 돌리기(`rotation::to_screen`)는 `rotation.rs`에 남았다. 격자의 위상(칸의 이웃, 모양이 바뀔 때 가운데 맞추기, 방향으로 타일 고르기와 옆 칸에 같은 높이로 들어가기)은 `subline-grid`로 뺐다(했다): rift-grid의 `grid_neighbor_index`와 칸 사이 `window_in_direction`이 같은 규칙을 쓸 수 있다. 격자의 번호와 디스플레이의 짝(`Grids`)은 컴포지터에 남는다. 프로토콜·udev·그리기는 플랫폼의 것이라 남는다.
- **셸 화면 다음 할 일**(주인의 목록): (1) 위 가운데에서 나오는 알림 패널에 달력 탭을 더한다(했다: vdir에서 읽기만, [상단 엣지](design/top-edge.md)). (2) 시스템 탭(리소스 모니터)의 디자인을 고친다. (3) 왼쪽 위 영역의 제스처를 아래 가운데처럼 깊이로 나눈다: 탭은 홈, 짧은 스와이프는 오버뷰, 긴 스와이프는 오버뷰에서 더 줌아웃해 격자 전체. (4) CPU·RAM 효율: 재고 두 가지를 고쳤다(아래 **CPU·RAM**).
- **손에 든 디스플레이**: 오버뷰·타일·홈·OSK·layer·잠금의 손가락과 보기 바꾸기·제스처·배치는 아직 손에 든 디스플레이(`Displays.at`)를 숨은 인자로 쓰는 `impl Subline`이다. 옮기려면 모델 자체를 옮겨야 한다(격자의 포커스와 분할, 보기, 칸의 움직임, 전체 격자 밀기). `with_display`는 배치·격자 정리·설정 적용·효과 하기에 남았다.
- **맨 위에 남은 필드**: 셸 화면의 전역 상태(`osd`, `switcher`, `chooser`, `capture_mode`, `picker`, `tour`, `greeter`, `join`)는 `parts`가 하나씩 꺼내 빌려 주지만, 화면마다 제 모듈이 쓰므로 한 구조체로 묶지 않았다. 텍스트 커서를 위한 들어 올리기(`text_lift`는 배치가, `pressed_in`은 누르기가 쓴다), 프로세스의 것(`socket_name`, `vt_request`, `restart_requested`, `loop_signal`), 화면을 찍는 셋(`captures`, `shots`, `screencast`)도 쓰는 모듈이 갈려 그대로다.
- **큰 파일과 함수**: `displays.rs`가 디스플레이 목록, 손에 든 디스플레이, 격자 정리와 수명, 창 옮기기, 좌표 변환, IPC 스냅숏을 한다. `layout_here`가 인식기 설정, 스크롤, OSK 밀기, 칸 계산, configure, 대화상자, 강조를 한꺼번에 한다. `layout.rs`는 순수하고 시험이 많아 급하지 않다.
- **바탕 고르기 뒤에 남은 것**: control center의 머리 단추, 슬라이더, 전원 메뉴의 항목, 자세히는 표가 됐다(`control_center/items.rs`, `detail.rs`, 2026-10-15. 타일의 메뉴는 화상 키보드의 것 하나뿐이라 2026-11-04 그 자세히로 바꾸며 없앴다). 탭이 보일 때 지켜보는 제공 층(`pages_watch`의 `Consumer::Monitor`·`Media`·`Calendar`)과 달력의 틱(`pages_tick`)은 탭 표 밖에서 이름으로 부른다. portal은 채널로 컴포지터와 주고받는다(2026-10-15, 아래 **포털**).
- **포털**: `portal/`의 스레드 하나가 세션 버스에 백엔드를 내놓는다. 받은 것은 calloop 채널(`portal::Message`)로 컴포지터에, 답이 필요한 것(`BindShortcuts`·`ListShortcuts`)은 요청에 실린 oneshot으로 돌아간다. 컴포지터가 알리는 것(설정의 바뀜, 앱 단축키, 잠금, 객체 놓기)은 포털 스레드에 연결로 할 일(`portal_do`)을 보내고, 그 스레드가 차례로 한다. Inhibit의 요청 객체와 세션 객체는 포털이 닫거나 포털의 연결이 버스를 떠나면(`portal-gone` 스레드가 `NameOwnerChanged`를 듣는다) 끝난다. 막기는 `power_sync`가 idle-inhibit 표면과 함께 읽는다. 화면 공유 고르기는 포털이 아니라 IPC(`choose-share`)로 오고, 답은 사람이 고를 때 그 연결에 나간다(`ipc/requests.rs`가 답하는 함수를 `chooser_open`에 넘긴다). 축소판은 그 디스플레이의 프레임 단계 하나(`chooser_thumb_due`, 판을 숨기고 `output_elements`를 줄여 `ReadBack`)다. 앱 단축키는 컴포지터가 처음 쓸 때 `shortcuts.json`을 읽는다.
- **트레이**: 제공 층의 트레이 스레드는 메뉴를 하나만 읽는다(`TrayCommand::OpenMenu`가 앞의 것을 바꾼다): 두 디스플레이에서 다른 항목의 메뉴를 열면 앞의 것은 머리줄만 남는다. 항목을 읽는 것(GetAll, GetLayout)은 그 스레드에서 차례로 하므로, 답하지 않는 앱 하나가 다른 항목의 읽기를 2초까지 붙잡는다. 이름 아이콘은 hicolor·Adwaita와 항목의 `IconThemePath`에서만 찾는다(사람의 아이콘 테마는 보지 않는다). XEmbed 트레이는 없다 \[미결\].
- **control center**: 레이아웃(`cc_layout`)은 손가락이 움직일 때마다, 그릴 때마다 처음부터 다시 만든다(자세히의 줄도 스냅숏에서 다시). 줄이 수십 개를 넘으면 기억해 둘 자리를 본다. 자세히의 줄은 누를 때의 열쇠(`CcTouch.row`)로 맞춰 보므로, 목록이 손가락 밑에서 바뀌면 그 탭은 아무것도 하지 않는다.
- **파일이 섞음**: `gesture.rs`가 틱 묶기를 한다.
- **겹치는 타입 이름**: 여러 모듈이 같이 읽던 것은 이름을 바꿨다(`DropTarget`·`HeadTarget`·`Grip`, `ShellSelection`·`HeldMods`·`PaintHold`, `TileLayout`, `Morph`·`RadioTurn`·`ShaderStage`, `HeaderButton`·`PowerItem`·`PowerAct`·`RowAct`, `DrawerButton`·`DrawerEdge`, `DrawnMenu`·`AppDrag`·`AttentionRow`). 남은 것은 제 모듈 안에서만 `X::Y`로 읽히는 것이다: 손가락이 닿은 것 `Target`(`dock/mod.rs`, `home/touch.rs`, `overview/touch.rs`), 화면마다의 `Hit`·`Open`·`Card`·`Stage`·`Pick`·`Kind`, 잠금의 `Held`와 오버뷰의 `Held`, 제공 층마다의 `Message`, 그리고 다른 크레이트의 것(`subline_tutorial::Stage`, `subline_look::Card`, 설정 앱 페이지마다의 `Page`·`Shown`). `Power`(`power.rs`, `providers`)와 `Status`(`status.rs`, `providers/tray`)도 한 파일에서 만나지 않는다.
- **규칙 확인**: `relayout`은 디스플레이가 없어 일찍 돌아올 때도, 끝까지 갈 때도 `verify_invariants`를 부른다. 규칙을 타입으로 옮기는 것이 목표다.
- **그리기**: vblank마다 바뀐 것이 없어도 한 번 더 그린다(niri처럼 "바뀌었거나 움직일 때만"으로 줄이는 것은 기기에서 perf로 본 뒤). bench에서 그 빈 프레임은 dock·home·panel-tabs 프레임의 30~45%이고 하나에 build 0.2~0.3 ms라, 셸 CPU의 5~8%쯤이다. `Painter` 같은 그리기 도구는 만들지 않았다.
- **CPU·RAM**(2026-10-14 잼, [시험과 검증](testing.md#cpu와-ram)): 쉴 때는 0에 가깝고, 시스템 탭의 온도 읽기와 닫은 화면이 남긴 힙은 고쳤다. 남은 것, 기대 효과 순: (1) Mesa 26.1.6 freedreno가 GPU 제출마다 약 100바이트를 잃던 것(autotune 펜스가 a7xx 이후에 쓰이지 않음)은 y705의 프로젝트 Mesa(`mr/0039`)가 고쳤고, 포크는 펜스를 프레임에 하나로 줄였다([Smithay 포크](smithay-fork.md) `08d7bdc0`). 이 태블릿은 그 Mesa로 돈다([시험과 검증](testing.md#cpu와-ram)). Debian의 Mesa를 쓰는 기기에서는 누수가 제출 수만큼 남는다. (2) 시스템 탭이 열린 동안 샘플러가 초마다 9.7 ms를 쓴다: 온도 79개를 펌웨어로 읽는다. 온도는 몇 초에 한 번이면 된다. (3) 위의 빈 vblank 프레임. (4) 글자·그림(`Label`, `MemoryRenderBuffer`)과 아이콘이 GPU 텍스처 옆에 CPU 픽셀을 계속 갖는다: 올린 뒤 버리려면 Smithay가 필요하다. (5) 설정 앱의 GL 렌더러가 cairo보다 57 MB 더 쓴다(대신 GPU로 그린다). (6) GPU 메모리: 창 없이 74~88 MB(렌더버퍼, 배경, 미리 구운 키보드), shm 창마다 약 35 MB. 무엇이 얼마인지는 아직 나누어 보지 않았다.
- **셸의 남은 중복과 모양**: 시계·날짜 머리(3곳). 칸 화면 자체의 고무줄(`gesture.rs`, 이웃이 없을 때와 줌)과 칸 선의 던지기(1/6로 붙기)는 키트와 모양이 달라 그대로다. 셸의 강조 파랑은 아직 `appearance.accent`를 따르지 않는다(포커스 선만 따른다).
- **끌어 놓기**: 셸 화면은 놓을 곳이 아니다(독의 앱 아이콘에 파일을 놓아 열기 같은 것은 없다). 놓을 곳을 찾을 때마다(움직임, 끌기 중의 프레임) 독과 배너의 배치를 문맥(`parts`)으로 다시 묻는다. 다른 칸·격자로는 넘기지 않는다(2026-10-15 사람 결정, [끌어 놓기](design/dnd.md#다른-칸으로-넘기기)). 설정으로 켜는 가장자리 머물기만 있고 기본 꺼짐이다. 손가락 끌기 중 다른 손가락은 Smithay의 잡기가 버려서 앱이 보지 못한다.
- **화면 색**: CTM·GAMMA_LUT는 niri처럼 속성 하나만의 막는 커밋(`set_property`)으로 보낸다. 커밋이 끝날 때까지(약 한 주사, vkms에서 0.02–16 ms) 컴포지터 스레드가 기다리므로 바뀌는 동안은 50 ms 간격으로만 보낸다. 페이지 플립과 같은 원자 커밋에 넣으려면 Smithay의 `DrmSurface`가 CRTC 속성을 함께 실을 길(VRR_ENABLED처럼)이 필요하다: 포크를 고치는 일이다. 거울 디스플레이는 셰이더를 걸지 않으므로 하드웨어가 없으면 색이 보이지 않는다. 스크린샷과 화면 캡처는 색 전의 프레임이다.
- **입력**: 인식기가 하나라 터치스크린 둘을 동시에 못 쓴다. 셸 위의 포인터는 손가락으로 흉내 내고(`input.shell_pointer`), 휠과 키를 받는 셸 화면은 패널뿐이다.
- **프로토콜**: 거울 디스플레이의 layer 표면.
- **확인할 것**: `window.toplevel().unwrap()`: X11 창(xwayland-satellite)도 Wayland 창이라 괜찮을 가능성이 크지만 확인이 필요하다.
- **\[미결\]과 TODO(미결)**: 코드에 남았던 셋과 끌어 놓기의 오버뷰 길은 2026-10-15 사람이 정했다: 숨은 모니터 탭은 읽지 않는다(`providers/mod.rs`), GNOME 전용 항목도 홈에 보이고 숨기기는 설정으로(`home/`), 분리형 키보드의 두벌식 배열은 지금 것으로 두고 나중에 다시 본다(`osk-layout`), 끌어 놓기는 다른 칸으로 넘기지 않는다(`dnd.rs`). 나머지는 [미결 질문](design/open-questions.md).
