# 코드 구조 기록

[← 코드 구조](architecture.md)

2026-10-13의 코드 점검에서 찾은 문제, 그때 세운 목표 구조와 단계마다 한 일의 자세한 기록이다. 지금의 지도와 남은 일은 [코드 구조](architecture.md)가 기준이고, 여기는 왜 그렇게 되었는지를 찾을 때 본다. 파일과 타입 이름은 그 단계 때의 것이라 지금은 없는 것(`screens.rs`, `ribbon.rs`, `udev.rs`, `Screen`, `Subline.desk`, `swap_desk` …)도 나온다.

## 단계마다 한 일

단계마다 단위 시험과 headless 통합 시험(`crates/compositor/tests`)이 그대로 지나가야 한다. 0단계 말고는 동작을 바꾸지 않는다. 격자, 디스플레이, 프레임처럼 큰 단계는 기기에서 `subline msg perf`로 전후를 본다. 이름은 개념을 뽑아낼 때 [용어](architecture.md#용어-잠정)대로 함께 바꾼다.

### 0 결함

계획: 프레임 콜백과 시계를 출력마다(빈 프레임은 vblank 추정 타이머, 그 출력의 창에만). 매 프레임에는 위치만 계산하고 configure·IPC·세션은 모델이 바뀔 때만. 설정·디스플레이 감시를 정규 경로+mtime으로(하나의 도우미). IPC 이벤트를 막히지 않게(구독자마다 큐, 넘치면 끊기). 스트립의 sysfs 읽기를 그리기 밖으로. `mm()`을 실제 크기로(EDID, 터치 없는 디스플레이 포함), 내장 디스플레이 배율도 밀도로. 알림·control center 보기 상태를 디스플레이마다. power 새로 읽기 겹침, `screenshot` 동작과 동작 표 하나로. 설정 키 문자열이 표에 있는지 시험.

**한 것**(2026-10-13): 프레임 콜백과 시계를 출력마다(`frame.rs`, 빈 프레임은 주사 한 번 뒤), 움직이는 프레임엔 `reposition`만, 커밋마다 창 찾기 한 번, 감시 도우미(`subline_config::file`: XDG 경로, `write_atomic`, `Watch`), IPC 연결마다 큐(64줄 넘게 밀리면 끊기), 스트립의 `Status`를 5초 타이머로, `mm()`·인식기를 디스플레이의 실제 크기로(`displays::size_mm`, 틀린 패널은 `SIZE_QUIRKS`), 내장 패널 배율을 밀도로(`Settings::is_set`, `displays::panel_scale`), `NotesView`·`CcView`를 `shell::Panel`에(디스플레이마다), 설정 키 시험(config의 `every_key_the_code_reads_is_a_knob`)

위험: 중간 (mm·배율·프레임 박자는 기기에서 느낌을 본다)

### 1 안전망과 정리

계획: `verify_invariants()`(디버그만)와 격자·핫플러그·배치 연산을 섞는 시험 **(했음: `invariants.rs`, `Layout::check`·`Node::check`를 도는 무작위 연산 단위 시험, IPC로 창·격자·디스플레이를 무작위로 바꾸는 `tests/random.rs`)**. headless도 늘 그리기 **(했음: 다시 그리기를 부르거나 움직이는 동안 pixman으로)**. `theme.rs`(색, 글꼴, 시간 상수). ~~경로·원자적 쓰기·감시를 config로~~(0단계에서 함). `work_area`(네 변 여백)로 `STRIP_H` 직접 사용을 바꾸고 `Layout::arrange`가 사각형을 받게. 작은 중복(`heads_info`, 변환 함수, `parent_of`, `session::Width`) **정리는 했다**: `theme.rs`(색은 값마다 이름 하나, 글꼴, 반지름, 길게 누르기, 고무줄 한계; 0..1 정착 문턱은 `motion::SETTLED`), 제자리로 옮긴 도우미(`time.rs`, `bake.rs`, `draw.rs`, `accent.rs`, `transform.rs`, `icons::app_color`, 스크린샷·설정 앱 열기, 입력 장치, 배율), `insets()`·`work_area()`로 `STRIP_H` 직접 사용을 바꾸고 `Layout::arrange`가 사각형을 받게, 작은 중복(`heads_info`, 변환 함수, `parent_of`, `session::Width`, 홈이 리본에 비키기, 격자 만들기, 디스플레이의 격자 기억, `data_dirs`, 부모가 죽으면 같이 끝나기)

위험: 낮음

### 2 패널과 데이터

계획: `panel.rs`(그릇)와 `PanelPage`(터치·포인터·휠·키, 자기 보기 상태). notify를 server·model·view로. 데이터 제공 층(시스템 스레드를 제어와 모니터로, 보는 쪽 수로 주기)과 시스템 정보 순수 크레이트(설정 앱도 씀). 그림 읽기를 notify 밖으로. 이 단계 뒤에 **탭 패널** 기능을 얹는다.

**한 것(패널 쪽)**(2026-10-13): 패널 그릇을 `strip.rs`·`shell.rs`에서 `panel.rs`로(그리기 순서에 제 자리, z 순서는 그대로), `PanelPage`는 `PageId` enum 나누기(`PageInput`: 손가락·휠·키), 알림 패널을 탭 하나의 탭 그릇으로(`Panel.tab` 디스플레이마다, 머리/내용 나누기와 머리의 옆 밀기), 열린 패널 위의 휠(알림 목록 스크롤, IPC `pointer-axis` 시험 훅), `notify/`를 server·model·view·touch·image로, `control_center/`를 model·view·touch로

**데이터 쪽은 했다**(2026-10-13): 순수 크레이트 `subline-sysinfo`(CPU·코어 클록, 메모리, 디스크 속도와 statvfs, 네트워크 속도, hwmon·thermal 온도, 배터리, 밝기, amdgpu·devfreq·Intel GPU. 뿌리를 받아 가짜 나무로 시험, 설정 앱의 이 기기 페이지도 씀), `providers/`(영역마다 스냅숏, 사실마다 출처 하나: 배터리·밝기는 sysfs, Wi-Fi는 NM, 남은 시간은 UPower. 보는 쪽 수로 주기, 제어·샘플러·미디어 스레드, 모니터 기록 120개), MPRIS를 신호로(플레이어 여럿, 최근 재생, 위치 흘리기, 길이·그림, 명령), 그림 읽기를 `picture.rs`로. 숨은 모니터를 느리게 읽을지는 미결이다.

**탭 패널도 얹었다**(2026-10-13): 알림 · 시스템 · 미디어 탭(`panel/monitor.rs`, `panel/media.rs`), 머리 누르기·옆으로 밀기·키, 탭마다 보는 쪽(`Consumer::Monitor`·`Media`), MPRIS 명령을 미디어 스레드 옆으로, IPC 시험 훅(`key`, 상태의 `panel_tab`·`monitor_watchers`·`media_player`)

위험: 중간

### 3 핵심

계획: `Grids`(꺼내기 없애기, `self.ribbon` 약 140곳)와 창 색인. `State { backend, sub }`로 나누기. `Display { output, desk }`를 출력으로 찾기(전역 조각은 먼저 빼고), 바꿔 끼우기는 다리로만. `protocols/`.

**한 것(첫 부분)**(2026-10-13): `Grids`(`grids.rs`: 번호마다 `Layout`·지금 속한 디스플레이·원래 디스플레이 EDID, 디스플레이마다 마지막에 보이던 격자). 디스플레이는 번호만 적고(`Display.grid`, 디스플레이가 없을 때 `Displays.unplugged_grid`) 바꿔 끼우기는 격자를 옮기지 않는다. `self.ribbon` 자리는 `self.layout()`·`layout_mut()`. 창 색인은 만들지 않고 저장소를 훑는다 \[잠정\](재 보니 커밋마다 한 번 1~2 µs, 디버그). 이름: `Screen`→`Display`, `Screens`→`Displays`(`displays.rs`), `view()`→`viewport()`. 불변식에서 꺼낸 자리 규칙이 빠졌다.

**한 것(상태 나누기)**(2026-10-13): `State { backend, sub }`(루프와 콜백은 `State`, `Subline`으로 deref, Wayland 디스패치는 `Subline`), 백엔드를 상태에서 꺼내던 `outputs.backend.take()`와 클로저에 잡힌 `Rc<RefCell<udev::Backend>>`가 없어졌다. 출력 켜기·끄기·모드와 시험용 꽂기·뽑기는 `impl State`.

**한 것(Desk·출력·프로토콜)**(2026-10-13): 전역 조각을 먼저 뺐다(`shell.top_zone` → `Subline.top_zone`, 홈의 텍스처만 디스플레이마다로 남기고 `Home`은 전역). `Desk` 한 구조체(`Shell`과 필드 13개, 전에는 `Subline`·`Desk`·`Desk::new`·`swap_desk`에 17개씩)를 지금 디스플레이는 `Subline.desk`, 나머지는 `Display.desk`에 두고, `swap_desk`는 상자 둘의 `mem::swap` 하나. 디스플레이를 출력으로 찾기(`Displays::index`·`get`·`outputs`, `with_display`), 그리기·배치·셸 시계는 출력을 돈다. `with_display_at(i, f)`는 번호로 세는 코드(격자 정리 등)를 위한 다리로 남았다. `protocols/`(프로토콜마다 파일, `Protocols::new`가 전역을 만들고 상태를 `Subline.protocols`에), wlr-output-management의 클라이언트 상태도 `Protocols`로. 바꿔 끼우는 것과 아닌 것은 그대로다

위험: 중간~높음

### 4 프레임 파이프라인

계획: 출력마다 다시 그리기 상태를 공통 코드로, `Backend` enum, 캡처·후처리 단계, presentation 피드백. `BackendCaps`는 여기서 저절로 정리된다.

**한 것**(2026-10-13): `backend.rs`(`enum Backend { Udev, Winit, Headless }`, `BackendCaps`, `make_output`), `frame.rs`의 `Redraw`(Idle·Queued·WaitingForVblank·WaitingForEstimatedVblank)와 `queue_redraw(출력)`, 단계(회전 캡처, 어느 출력이든 스크린샷)를 공통 코드에서 부르고 백엔드가 실행, wp_presentation 피드백(udev는 vblank 하드웨어 시각, headless·winit은 흉내), 계측 보고 한 길(`frame_rendered`), `udev.rs`를 `udev/{mod, connectors, render}`로, `tick_motion`·회전·스크린샷을 udev 밖으로, winit도 디스플레이 설정의 한 길로. 고친 결함: 덜 그리는 디스플레이의 글자 캐시가 주 디스플레이의 프레임마다 비워져 통째로 다시 그려지던 것(`Paint`가 출력마다 마지막 프레임을 기억), headless 그림이 버퍼 나이 0으로 매번 통째로 그려지던 것, 회전 캡처와 GPU 스크린샷이 키보드 디스플레이의 셸을 쓰던 것. 화면 셰이더 단계(2026-10-13): `shader.rs`의 `Stage`가 백엔드(udev, winit)의 프레임에서 요소를 오프스크린에 그리고 그 텍스처를 사용자 셰이더로 그리는 요소 하나(`ShaderElement`, 프레임이나 유니폼이 바뀔 때만 커밋이 오른다)로 바꾼다. 셰이더 읽기·감시·유니폼 값은 공통 코드(`Subline::shader_pass`), 컴파일과 그리기는 백엔드의 렌더러. presentation 피드백은 오프스크린 프레임의 상태로. 남은 것: 다시 그리기를 "바뀌었거나 움직일 때만"으로 줄이기(screencopy는 6단계에서 했다)

위험: 중간~높음

### 5 셸 키트와 화면

계획: `Scroller`·`Reveal`·`LongPress`·`TouchTrack`(손맛 값은 매개변수로 그대로), 차지·그리기 순서 표, 화면을 하나씩 구조체로, 화면별 레이아웃 캐시. 다 바뀌면 바꿔 끼우기를 지운다. `Painter`는 그 뒤에 필요하면.

**한 것(화면을 구조체로)**(2026-10-13): `Desk`가 늘 제 `Display`에 있고(`Subline.desk`·`swap_desk`·`Desk.animating`이 없어졌다) 손에 든 디스플레이는 이름(`Displays.at`)이다. 화면에 디스플레이를 알리는 `Here`·`Cx`·`Draw`·`Fx`·`Parts`(`surfaces.rs`)와 격자를 카메라로 본 `Scene`(`overview.rs`). OSD, 표시기, 스트립, 빈 칸, 그리터, 창과 포커스 선, 배경, 오버뷰, 독, 패널과 페이지, 배너, 홈, 타일, layer, 잠금, 실행 카드가 받은 디스플레이에 그리고, 디스플레이마다의 틱과 움직임이 그 디스플레이에서 돈다. 그리기와 셸 시계는 디스플레이를 차례로 돌 뿐 손에 든 디스플레이를 바꾸지 않는다. 손가락은 스트립·그리터·독·패널과 페이지·배너가 제 메서드와 효과로 받는다. 독과 control center의 길게 누르기는 누른 디스플레이를 들고 다닌다. headless(1520x952, 창 여섯, 독과 오버뷰를 48번, 디버그 빌드)에서 프레임 만들기 p50 2.6 → 1.9 ms, p90 3.9 → 2.8 ms, 오버뷰 부분 1.33 → 0.98 s, 창 부분 0.36 → 0.18 s(창마다 보기 사각형·insets·전체 격자 줌을 다시 찾던 것을 디스플레이마다 한 번의 `Scene`으로), 독·스트립 부분과 그리기는 그대로(같은 부하에서 번갈아 세 번씩). 남은 것 \[잠정\]: 오버뷰·타일·홈 끌기·OSK·layer·잠금의 손가락과 보기·제스처·배치는 손에 든 디스플레이의 `impl Subline`이다(`with_display`는 배치·격자 정리·설정 적용·효과 하기에만).

**한 것(키트·표)**(2026-10-13): [셸 키트](architecture.md#흐름)(`motion.rs`의 `Scroller`·`Reveal`·`banded`·`Slide::aim`, `touch.rs`의 `TouchTrack`·`LongPress`)를 독 줄, 알림 목록, 홈 앱, 전체 격자 밀기, 빈 칸 올리기, 그리터 고르기, 패널·배너 나오기, control center 키보드 메뉴, 독 숨기기, 길게 누르기 여섯 곳(독, 전원 항목, 오버뷰 타일과 닫기 단추, OSK 420 ms, 칸 선)에 썼다. notify의 `Axis`가 없어지고 OSK·홈의 손으로 짠 슬라이드가 `Slide`가 됐다. 홈 끌기를 `overview::shell_touch`에서 `home.rs`의 `HomePan`으로 옮겼다. [표면 표](architecture.md#흐름)(`surfaces.rs`: `SurfaceId`와 `SURFACES`, 그리기·차지·틱·움직임이 이 표를 돈다, layer 네 층과 모달 자리). `draw.rs` 도우미. 프레임마다 레이아웃(`Memo`: 독, 워크스페이스 줄, 격자 단추, 알림 목록)과 히트 테스트를 `self.frame`으로(독, 타일, 빈 칸). headless(1520x952, 창 여섯, 독과 오버뷰를 48번, 디버그 빌드)에서 프레임 만들기 p50 6.9 → 4.2 ms, p90 약 9.7 → 5.6 ms, 오버뷰 부분 1.33 → 0.88 s, 창 부분 0.41 → 0.20 s(독 부분은 그리기라 그대로). 바뀐 동작: 그리터의 사용자·세션 목록이 던지면 미끄러진다. 홈을 옆으로 밀거나 터치가 취소되면 홈 스크롤을 놓는다(전에는 잡힌 채 남아 계속 다시 그렸다). 남은 것: 시계·날짜 머리

위험: 중간

### 6 데스크톱 관문

계획: 포커스 중재와 포인터 다시 계산, 셸 프로필, layer-shell, 모달로 session-lock, screencopy, 작은 프로토콜들. input-method-v2는 따로(키 경로 하나로, 한글과 IM 배타, Smithay 포크). 패키징과 배포판 전제 빼기([desktop-nixos.md](proposals/desktop-nixos.md)).

**한 것(패키징)**(2026-10-13): `/usr`·Debian 가정을 XDG·PATH·NSS로(세션 목록은 `$XDG_DATA_DIRS`의 `wayland-sessions`(`desktop::files_in`), 사용자는 `getpwent`, `pixmaps`, `$TZDIR`), 터미널은 `terminal` 동작과 `terminal.rs`(`$TERMINAL` → `xdg-terminal-exec` → 알려진 목록), 세션의 systemd·D-Bus 일은 `session_env.rs`(직접·uwsm이면 `uwsm finalize`·`--no-session-env`), `flake.nix`·`nix/package.nix`(subline·subline-settings만, Smithay `outputHashes`)·`nix/module.nix`(세션 엔트리, 포털, polkit 에이전트 유닛, greetd 로그인 화면, uwsm 엔트리), [설치 문서](install.md).

**한 것(프로토콜)**(2026-10-13): 화면 캡처(wlr-screencopy v3, ext-image-copy-capture의 디스플레이·창 소스)를 프레임 단계(`capture.rs`: `Captures`에 기다렸다가 그 출력의 프레임에서 백엔드 렌더러로 다시 그려 shm 버퍼에 읽어 넣기, 클라이언트마다 손상 추적)로, foreign-toplevel(ext 목록, wlr 관리: 활성화·닫기, 루프마다 맞추기), xdg-decoration(언제나 서버 쪽, 그리지 않음), ext-idle-notify(직접, 알림마다 타이머 하나), pointer-constraints·relative-pointer(`pointer_by`가 잠금·가둠을 지킨다), cursor-shape, ext·wlr data-control, xdg-foreign, xdg-dialog, single-pixel-buffer, content-type. IPC `version`의 `protocols`, [프로토콜](design/protocols.md), 포털 설정의 스크린샷·화면 공유를 xdg-desktop-portal-wlr로. 남은 것: layer-shell, session-lock, dmabuf 캡처, security-context(뒤에 모두 했다, dmabuf 캡처 빼고).

**한 것(입력기)**(2026-10-13): 키 경로를 하나로(`key_input`의 순서: 시스템 키, 바인딩, 패널, Esc, 그다음 `text_owner()` 한 번: 셸 입력칸·외부 입력기·내장 한글·앱. 떼는 키는 누른 곳으로: `Keys.suppressed`·`grabbed`), input-method-v2를 `protocols/input_method.rs`에 직접(Smithay의 것은 Smithay의 text-input에 묶여 우리 text-input 서버와 못 쓴다): 활성은 `input_method_sync`가 text-input의 활성·포커스와 `keyboard.input_method`(auto·builtin·external)로 정하고, 잡기에는 키맵·반복·modifier, 팝업은 커서 사각형 밑에 놓아 창 바로 앞에 그린다(그리기 순서의 훅은 창 고리 안 한 줄, 프레임 콜백은 `send_frames` 한 줄, 커밋은 `commit` 한 줄). virtual-keyboard는 포크의 것에 `input_forward`로 앱에 바로(`protocols/virtual_keyboard.rs`). OSK는 외부 입력기가 키를 받는 동안 글자를 키로 보낸다

**한 것(관문)**(2026-10-13): wlr-layer-shell(`layers.rs`, `protocols/layer_shell.rs`: Smithay의 디스플레이마다 지도, 네 층을 표면 표의 줄에, 배타 영역을 `insets()` 네 변에, 위 변의 바를 스트립 밑에 매달기 \[잠정\], 손가락은 overlay가 패널 다음·top이 독 다음, 히트는 `surface_under` 하나, 팝업, 프레임 콜백·presentation), ext-session-lock을 모달로(`lock.rs`, `ModalKind { Greeter, Lock }`, 흩어진 `greeter.is_some()`을 `modal()`로, 디스플레이마다 잠금 표면이나 검정, 모든 디스플레이가 그린 뒤 확인, 클라이언트가 죽어도 잠긴 채, IPC 셸 동작 거절), 키보드 포커스 중재(`keyboard_focus.rs`의 `keyboard_owner`)와 포인터 다시 계산(포커스가 바뀔 때와 클릭 전, 옮기지 않음), 셸 프로필(`shell.strip`·`dock`·`osk`·`edges`, `notifications.server`, 인식기의 `edges`), IPC 상태의 `work_area`·`locked`, 시험 `tests/desktop.rs`(최소 클라이언트 `tests/common/shell.rs`). 남은 것: dmabuf 캡처, ~~security-context~~(했음: 제한된 클라이언트에 특권 전역을 숨긴다, `protocols/security_context.rs`·`unrestricted`), ~~옆 배타 영역에서 리본의 스크롤 끝~~(했음), 거울 디스플레이의 layer 표면, 자체 잠금 화면(미결)

위험: 중간

### 7 설정 앱 (했다)

계획: `widgets.rs`·IPC 도우미(`ipc.rs`)·앱 고르기(`installed.rs`) 하나로, `SystemPage`(`system.rs`), 페이지 표에 빌더 함수와 `PageCtx`, `knobs`를 `Control`과 `rules.rs`로 나누기, 모델/뷰 하위 모듈, `Window::build`와 `BindingDialog` 나누기, 이름 맞추기. 0단계의 power 겹침과 동작 표 하나도 여기서 했다

위험: 낮음~중간

### 이름 맞추기 (했다)

계획: 개념을 뽑아낼 때 바꾸지 못한 이름을 [용어](architecture.md#용어-잠정)대로.

**한 것**(2026-10-13): 배치 모델 `Ribbon<W>`(`ribbon.rs`) → `Layout<W>`(`layout.rs`, 별명 `grids::Layout`을 없애고 `Layout<Window>`), 셸 화면의 `Layout` 셋 → `GreeterLayout`·`CcLayout`·`MediaLayout`, 함수의 `screen` → `display`(`grid_of_display`, `with_display_at`, `add_display`, `display_key`, `touch_displays`, `osk_display` …), `primary_output`·`is_primary`·`main_view` → `main_output`·`is_main`·`main_viewport`, `desks_animating`·`desks_tick` → `displays_*`, 스트립의 `DESK_*` → `BOX_*`, 제스처의 `Bound` → `GestureBound`(프로토콜의 둘은 `BoundMethod`·`BoundManager`), `Desk.settled` → `last_rest`. IPC 이름(`View::Ribbon`, `primary`, `workspace`·`active_workspace`)과 설정 키는 그대로 두고 뜻을 주석에 적었다. 동작은 그대로다

위험: 낮음

## 점검에서 찾은 문제 (2026-10-13)

### 바로 고칠 것 (기능 결함)

- ~~`power.rs`: 페이지가 보일 때 `bus::watch` 셋이 동시에 `refresh()`를 돌리고 `filling` 표시를 `.await` 너머로 들고 있어, 채우는 중에 전원 모드 스위치가 신호를 내 암호가 필요한 `ActiveProfile` 설정을 보낼 수 있다.~~ 고쳤다: watch 하나가 세 서비스를 보고, 다 읽은 뒤 한 번에 채운다.
- ~~설정 앱 단축키 페이지의 동작 목록(`keys::ACTIONS`)에 `screenshot`이 없다. 그 바인딩이 "모르는 동작"으로 보이고 고를 수 없다. 동작 목록이 세 곳(`keys::ACTIONS`, `GESTURE_ACTIONS`, `ipc::Action`)에 따로 있다.~~ 고쳤다: `subline_config::ACTIONS` 하나로.
- `window.toplevel().unwrap()`(`dock.rs:1018`, `overview.rs:298, 410`): X11 창(xwayland-satellite)은 Wayland 창이라 괜찮을 가능성이 크지만 확인이 필요하다.
- ~~**여러 기기**: 주 디스플레이의 물리 크기를 Y705 패널로 고정해 쓴다.~~ 0단계에서 고침: `mm()`과 인식기가 디스플레이의 실제 크기를 쓴다(모르면 Y705 패널, 틀리게 알리는 패널은 `displays::SIZE_QUIRKS`).
- ~~IPC 이벤트 쓰기가 느린 구독자마다 최대 100 ms 컴포지터를 멈출 수 있다.~~ 0단계에서 고침: 연결마다 큐, 64줄 넘게 밀리면 끊는다.

리뷰에서 더 찾은 실행 중 결함(프레임 콜백이 주 디스플레이에만 매임, 매 프레임 전체 relayout, NixOS에서 설정 감시 실패, 그리기 경로의 sysfs 읽기, 전역 패널 보기 상태)은 [리뷰](architecture-review.md#새로-찾은-결함)에 있고, 모두 0단계에서 고쳤다(창 찾기는 커밋마다 한 번으로 줄였다).

### 구조 문제 요약

- **컴포지터 핵심**: `displays.rs`(옛 `screens.rs`, 약 1000줄)가 여러 가지 일(디스플레이 목록, 손에 든 디스플레이, 격자 정리와 수명, 창 옮기기, 좌표 변환, 출력별 그리기, IPC 스냅숏)을 한다. 격자의 저장은 3단계에서 `grids.rs`로 뺐다. `layout_here`(112줄)가 인식기 설정, 스크롤, OSK 밀기, 칸 계산, configure, 대화상자, 강조를 한꺼번에 한다. 옛 `self.ribbon` 약 140곳은 `self.layout()`·`layout_mut()`이 되었고, 배치·제스처·보기 코드에서는 여전히 손에 든 디스플레이를 숨은 인자로 쓴다(셸 화면은 5단계에서 디스플레이를 인자로 받는다).
- ~~**백엔드**: 공통 추상화는 켜기·끄기·모드의 3메서드 trait 하나이고, 능력은 `Subline`의 플래그 아홉 개(`headless`, `libinput`, `cursor.drawn`, `rotation.can_animate`…)로 흩어져 있다. 스크린샷 경로를 `rotation.can_animate`로 고른다. 출력 만들기와 그리기 계측이 세 백엔드에 따로 있다.~~ 3·4단계에서 고쳤다: `State { backend, sub }`와 `enum Backend`, `BackendCaps`, 출력마다의 프레임 파이프라인([흐름](architecture.md#흐름)).
- **셰이더 uniform**: 컴파일할 이름과 타입의 목록(`uniform_names`)을 값을 채우는 `Inputs::uniforms`에서 끌어낸다. 전에는 두 벌이라 이름은 시험이 맞춰 봤지만 타입은 아무도 보지 않았다.
- **셸 화면**: ~~같은 것을 화면마다 다시 짰다. 고무줄 끝(6곳, 한계값이 제각각), 던지기 놓기(5곳), 축 잠그기(7곳, notify는 자기 `Axis`), 길게 누르기 타이머(5곳), 아이콘이 없을 때 첫 글자(5가지), 배지·알약(5곳), `.element(...).map(ShellElement::Memory)` 약 80번, 레이아웃을 캐시 없이 그리기·히트·틱·터치마다 다시 계산(`dock_layout` 호출 14곳).~~ 5단계에서 셸 키트(`Scroller`·`Reveal`·`TouchTrack`·`LongPress`), `draw.rs`의 도우미(`shell`, `centered`, `pill`, `close_disc`, `app_mark`), 프레임마다 레이아웃(`Memo`)으로 했다. 남은 것: 시계·날짜 머리(3곳), 리본 자체의 고무줄(`gesture.rs`, 이웃이 없을 때와 줌)과 칸 선의 던지기(1/6로 붙기)는 모양이 달라 그대로다. 홈의 첫 글자는 구운 글자들과 함께 윗변 가운데로 놓여 `app_mark`를 쓰지 않는다(가운데로 맞추면 홀수 폭 글자가 1픽셀 옮겨진다). 셸의 강조 파랑은 아직 `appearance.accent`를 따르지 않는다(포커스 선만 따른다). ~~화면은 아직 `impl Subline`이라 바꿔 끼우기(`with_display`)가 남아 있다.~~ 5단계에서 화면을 구조체로 하고 바꿔 끼우기를 없앴다. 남은 것: 오버뷰·타일·홈 끌기·OSK·layer·잠금의 손가락은 아직 손에 든 디스플레이의 `impl Subline`이다(모델 자체를 옮긴다: 격자의 포커스와 분할, 보기, 칸의 움직임, 전체 격자 밀기).
- **파일이 섞음**: `control_center`(효과음), `gesture.rs`(틱 묶기, 진동). `notify.rs`(D-Bus 서버, 모델, 레이아웃, 그리기, 터치)와 `control_center.rs`는 2단계에서 하위 모듈로 나눴고, `strip.rs`의 패널 그릇은 `panel.rs`로 옮겼다(sysfs 읽기는 0단계에서 5초 타이머로, 2단계에서 데이터 제공 층으로 뺐다). 그림 디코딩은 `picture.rs`로 뺐다. 스크린샷·설정 앱 열기, 굽기, `Rotation`, 홈과 빈 칸의 탭은 1단계에서 제자리로 옮겼다. `overview::shell_touch`에는 홈 끌기의 움직임과 놓기가 아직 남아 있다(`ShellTouch`의 속도 추적과 엮여 있다).
- **설정과 파일**: 설정 파일 경로, 임시 파일 쓰기, 감시는 0단계에서 `subline_config::file` 하나로 모았다(컴포지터의 설정·디스플레이·세션 파일, 설정 앱의 설정·상태 파일. 설정 앱은 GIO 디렉터리 감시를 그대로 쓴다). (`settings.rs`의 libinput 장치 설정은 1단계에서 `input.rs`로 옮겼다.)
- ~~**설정 앱**: 페이지 함수의 모양이 네 가지이고 페이지가 `pages::find("…").expect`로 자기를 다시 찾는다. `knobs::row`(197줄)가 네 종류마다 같은 쓰기·되돌리기·듣기 코드를 되풀이한다. 시스템 페이지 여섯이 같은 뼈대("버스 없음" 자리, watch 클로저, 주기 새로 읽기)를 복사했다. 설치된 앱 고르기가 pinned와 autostart에 거의 그대로 두 번 있다.~~ 7단계에서 고쳤다([설정 앱](architecture.md#설정-앱)).


## 그때 세운 목표 구조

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

## 두 번째 점검과 리팩터링 (2026-11-06)

영역 일곱 곳(코어·그리기, 입력·모델, 셸 화면, 프로토콜·바깥, 설정 앱, 순수 크레이트, 시험·도구)을 따로 점검하고 한 번 더 확인해 주제로 묶었다. 주인이 정한 기준(2026-11-06 사람: "개발 지속을 위한 코드 품질이 가장 중요하다", "git blame 이력을 잃는다거나 하는건 감수할 수 있다"): 나누고 옮기고 지우는 것은 과감하게, 새 추상은 아낀다. 하나로 모으는 것은 셋 넘게 복사됐거나 이미 어긋난 것만, 그것도 함수나 타입 하나로. 해석기·단계 표·매크로·`Deref` 트릭·구현이 하나뿐인 trait은 들이지 않는다. bool 플래그를 enum으로 바꾸는 것은 컴파일러가 지켜 주므로 좋다.

### 한 것

- **결함**: 설정 앱이 언어를 바꿀 때 옛 창의 파일을 잡고 남던 것, IPC `Shaders`가 다시 그리게 하던 것, 컴포지터가 `wpctl`·`xdg-user-dir`을 기다리던 것(녹화는 `@DEFAULT_MONITOR@`, 폴더는 `user-dirs.dirs`), 받지 못한 클라이언트로 패닉하던 것, 같은 명령이 두 줄을 남기던 것.
- **격자만 남은 뒤의 이름**: 모델의 `Workspace`가 `Cell`, 방향 API가 `Dir` 하나(`focus`·`move_tile`·`go`·`has_cell`), dnd의 `Side`(`Dir`의 복사본) 없앰, `Desk.last_rest`가 `Rest`. 밖에서 보이는 이름(IPC, 동작, 설정 키, 세션 파일 키)은 그대로다.
- **시험 하네스**: 생성자 여덟 가지가 `Compositor::new(크기)` 빌더 하나(기본 회전 0, 트레이스를 재생하는 다섯만 90), 기계와 떼는 환경 `common::isolated`, `Compositor::open`·`key`·`keys`·`keep`·`window_id`, `TestWindow::open_spec`과 `Spec`, 패널 탭은 IPC의 `panel_tabs`로. nix는 크레이트 목록 대신 빼는 목록으로 시험한다.
- **같은 규칙은 한 곳에**: `bind::Bound`(바인딩 문법), `SocketName`, `msg` 도움말의 동작 목록을 `ACTIONS`에서, `RETIRED`(옛 키), `window_app_id`·`window_title`, 모든 선택지에 라벨이 있는지 보는 시험.
- **경계 코드**: IPC 요청 분류 `kind()`(`_` 팔 없이), `state::to_loop`, `Update::domain`이 명령의 진행을 영역으로 치지 않음.
- **큰 파일 나누기(옮기기만)**: `osk/`(show·keys·draw·skin·menu·shader), config의 knobs·actions·settings·schema·edit·tests, 컴포지터의 `ipc/`(mod·requests·shell_state).
- **긴 함수**: `layout_here`가 이름 붙은 단계와 `Laid`, 키 경로가 `key_pressed`와 `Press`, `main`이 `Args`와 `start_shell`.
- **경계 좁히기**: `touch_dropped`가 udev의 libinput 소스 안으로, 도는 디스플레이는 `rotation::turns`, 거울의 프레임은 `Here.mirror`, 터치 모듈만 읽던 두 필드가 그 모듈의 `Touches`(비공개 필드), 함께 돌 수 없는 줌·동작 스와이프가 `Swipe` 하나.
- **셸 화면**: 140줄짜리 `shell_touch`가 내림·움직임·팬·뗌의 이름 붙은 함수로, 손가락 아래 카메라를 붙드는 세 벌이 `pan_drag`, 장면을 손으로 짜던 두 곳(`Subline::scene`, `dock_fade_tick`)이 `Here`에서 `Scene::new`로. 홈의 facts는 프레임마다 한 번(메뉴가 열렸을 때 둘, 그때 질의는 비어 있다)이라 memo를 두지 않았다.

### 일부러 하지 않은 것

다시 제안하기 전에 이유를 본다.

- 키 경로를 단계 배열로 두기: 순서를 데이터로 바꾸면 해석기를 읽어야 한다. 이름 붙은 함수를 차례로 부르는 것이 더 읽힌다.
- `press_on_shell`을 표면 표(`SURFACES`)로 판정하기: 표의 `claims`는 터치를 잡는 부수 효과(`&mut`)와 섞여 있어 판정과 잡기를 먼저 갈라야 한다. 지금 둘이 어긋난 사례는 없다.
- 렌더러의 갈래(`Udev`·`Winit`·`Headless` GPU·pixman) 합치기: 렌더러 타입이 달라 매크로나 trait 객체가 든다.
- `drag`까지 `Swipe`에 넣기: `drag`를 읽는 곳이 많아 짧은 판정이 길어진다.
- OSK의 `manual`·`dismissed`를 enum으로: 네 조합이 다 뜻이 있다(손으로 부른 동안에도 쓸어 내린 기억이 남아, 잠금이 손으로 부른 것을 풀 때 쓰인다).
- 선택지 라벨을 config의 표로 옮기기: 사람에게 보이는 글이 설정 크레이트로 간다. 빠짐은 시험이 잡는다.
- `same_combo` 두 벌: 컴포지터는 keysym으로, config는 글로 견준다. config에는 xkb가 없다.
- 패널 쪽 누름(미디어·달력·클립보드)을 `TouchTrack`이나 공용 `Press<B>`로: 셋이 움직임을 다르게 친다(움직이면 취소, 밀기와 움직임을 가름, 세로가 앞설 때만 스크롤). 묶어도 `start`와 `moved` 두 필드뿐이다.
- 크레이트의 `pub` 표면 좁히기: 밖에서 쓰지 않는다는 목록은 확인하지 않은 grep이었고, 넓은 표면이 지금 개발을 늦추지 않는다. rift가 쓸 grid·geom·motion은 일부러 넓다.
- `scene()` 위의 한 줄짜리 대리 메서드 걷기: 저마다 디스플레이가 없을 때의 기본값을 쥐고 있어, 걷으면 부르는 곳마다 그 기본값이 퍼진다.
- 설정 앱이 셰이더 상태를 1.5초 뒤에 묻는 것: 컴포지터가 읽었다는 알림이 생기면 그때 바꾼다.

### 주인이 정한 것

2026-11-07 사람: 잠금 중 IPC는 "지금은 그냥 두자. 문제가 생기는 경우 막는다." 나머지는 "68 권고대로": 설정 키 `workspaces.rows`·`strip.window_icons`(옛 키는 `RETIRED`로 읽는다), 회전은 요청부터 `is_animating`, 둘러보기 카드의 단추는 뗄 때 단추 위인지로, 홈의 손가락은 제 표면(`home/touch.rs`)이 받는다. OSK의 손가락, `probe` 묶기, 셸 공용 그리기 목록, motion 전역을 인자로 바꾸기는 하지 않는다.
