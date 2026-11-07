# Wayland 프로토콜

[← 설계 문서](../design.md)

subline이 내놓는 Wayland 전역과, 데스크톱 도구가 그것으로 무엇을 할 수 있는지다. 돌고 있는 subline이 내놓는 전역은 `subline msg version`의 `protocols`(인터페이스 이름 목록)로 확인한다. 코드는 `crates/compositor/src/protocols/`에 프로토콜마다 파일 하나다([구조](../architecture.md)).

## 기본

| 전역 | 쓰는 것 | 메모 |
| --- | --- | --- |
| `wl_compositor`, `wl_subcompositor`, `wl_shm`, `wl_seat`, `wl_output`, `zxdg_output_manager_v1`, `wl_data_device_manager` | 모든 앱 | 끌어 놓기는 포인터와 손가락으로 앱 사이·한 앱 안에서 받는다. 셸 화면 위에는 놓을 곳이 없다. X11 앱과는 되지 않는다([끌어 놓기](dnd.md)) |
| `xdg_wm_base` | 모든 앱 | 창은 격자에, 부모가 있는 창은 부모 위의 대화상자로. 전체 화면 요청을 받는다(청한 디스플레이는 그 창이 손에 든 디스플레이의 격자에 있을 때만 따른다, [전체 화면](fullscreen.md)). 최대화·최소화 요청은 받지 않는다 |
| `xdg_activation_v1` | 링크 열기, 알림 동작 | 10초 안의 토큰만 창을 앞으로 부른다. 앱이 청한 토큰은 키보드를 가진 앱이 그 뒤의 입력 이벤트 serial을 붙여 청했을 때만 쓸 수 있다(뒤에 있는 앱이 스스로 앞으로 나오지 못한다). subline이 만든 토큰(알림 동작, 앱 실행 때 넘긴 것([홈 화면](home.md)의 이미 떠 있는 앱))은 늘 쓴다. 샌드박스 앱도 같은 규칙이다. 쓸 수 없거나 10초가 지난 토큰으로 창을 부르면 그 창으로 가지 않고 **주의 요청**(Attention) 표시를 단다(작업 표시줄의 깜빡임, 2026-10-23 사람 결정, [상단 엣지](top-edge.md)). 그 창에 이미 키보드가 있으면 달지 않는다. `attention.raise`를 켜면 그런 토큰으로도 앞으로 나온다(기본 끔) |
| `zwp_text_input_manager_v3` | GTK·Qt 입력란 | 화상 키보드와 한글 조합, 외부 입력기가 쓴다([OSK](osk.md)) |
| `wp_viewporter`, `wp_fractional_scale_manager_v1`, `wp_single_pixel_buffer_manager_v1`, `wp_content_type_manager_v1` | 동영상, HiDPI 앱 | content-type은 받기만 하고 아직 쓰지 않는다 |
| `wp_presentation` | 동영상, 게임 | 기기에서는 vblank의 하드웨어 시각([디스플레이·성능](display.md)) |
| `zwp_linux_dmabuf_v1` | GPU로 그리는 앱 | 기기(udev)에서만. 가져오기만 한다 |
| `zwlr_output_manager_v1` | kanshi, wlr-randr, DankMaterialShell | [여러 디스플레이](multi-display.md) |
| `zwp_idle_inhibit_manager_v1` | 동영상 재생기 | 화면 꺼짐을 막는다 |

## 데스크톱 관문(구조 계획 6단계, 2026-10-13)

| 전역 | 쓰는 것 | 메모 |
| --- | --- | --- |
| `zxdg_decoration_manager_v1` | GTK, Qt, Chromium, Firefox | 무엇을 청하든 언제나 서버 쪽 장식이라고 답한다. 앱은 제목줄을 그리지 않고, subline도 장식을 그리지 않으므로 창은 타일 안에서 테두리 없이 보인다. 대화상자도 같다 \[잠정\] |
| `xdg_wm_dialog_v1` | GTK4 | 모달 표시는 받기만 한다. 대화상자는 원래 부모 위에 놓인다 |
| `zxdg_exporter_v2`, `zxdg_importer_v2` | 포털의 대화상자(파일 고르기, 화면 공유 고르기) | 다른 프로세스의 창을 부모로 삼아 그 위의 대화상자가 된다 |
| `wp_cursor_shape_manager_v1` | GTK4, Qt 6, Chromium | 앱이 이름으로 고른 커서를 커서 테마(`XCURSOR_THEME`, 없으면 Adwaita)에서 그린다 |
| `ext_idle_notifier_v1` (v2) | swayidle, 셸의 유휴 감지 | 모든 입력(터치, 키, 포인터)이 활동이다. 유휴를 막는 창(idle-inhibit)이 있으면 일반 알림은 미뤄지고, 입력 유휴 알림(`get_input_idle_notification`)은 막지 않는다 |
| `zwp_pointer_constraints_v1`, `zwp_relative_pointer_manager_v1` | 게임, 원격 데스크톱, 3D 도구 | 잠긴 포인터는 움직이지 않고 창은 상대 움직임만 듣는다. 가둔 포인터는 창(과 지정한 영역) 밖으로 나가지 않는다. 포인터가 영역 안에 있을 때 걸리고, 창을 떠나면 풀린다. 마우스가 셸을 손가락처럼 쓰는 동안(셸 포인터)은 걸지 않는다 |
| `zwp_pointer_gestures_v1` (v3) | 브라우저·이미지 보기의 핀치 줌, 문서의 두 손가락 끌기 | 터치패드의 두 손가락 핀치와 누르고 있기(hold)는 포인터 밑의 앱이 듣는다. 세 손가락 이상의 쓸기와 핀치는 셸의 것이라 앱에 가지 않는다([제스처](gestures.md)의 터치패드). 2026-10-14 \[잠정\] |
| `ext_data_control_manager_v1`, `zwlr_data_control_manager_v1` | cliphist, `wl-paste --watch`, 셸의 클립보드 기록 | 창 없이 클립보드와 기본 선택(primary selection, 2026-10-14부터)을 읽고 쓴다 |
| `zwp_primary_selection_device_manager_v1` | 터미널, 편집기, 브라우저 | 고른 글을 가운데 버튼으로 붙인다(X11의 PRIMARY). 클립보드처럼 키보드를 가진 앱만 지금 것을 듣는다. 2026-10-14 \[잠정\] |
| `zwp_keyboard_shortcuts_inhibit_manager_v1` | 원격 데스크톱, 가상 머신 창(virt-manager, GNOME Boxes), 게임 | 청하면 늘 들어준다 \[잠정\]. 그 표면이 키보드를 갖고 리본이 보이는 동안 셸 단축키(바인딩, 창 바꾸기)가 그 앱에 간다. 시스템 키(VT 바꾸기, Ctrl+Alt+Backspace, 기기의 버튼과 기능 키)는 막지 못한다([단축키](keys.md)). 2026-10-14 |
| `ext_foreign_toplevel_list_v1` | 작업 표시줄, 창 캡처의 창 고르기 | 모든 창(대화상자 포함)의 제목과 app id |
| `zwlr_foreign_toplevel_manager_v1` (v3) | DankMaterialShell, Waybar | 활성은 키보드 포커스를 가진 창 하나다. 활성화는 그 창의 격자를 보이고 포커스한다(대화상자면 부모). 닫기는 창에 닫기를 청한다. 전체 화면 켜기·끄기는 앱의 요청과 같은 길이고 상태(`fullscreen`)도 알린다([전체 화면](fullscreen.md), 2026-10-13). 최소화·최대화 요청은 타일링 셸에서 받지 않고 버린다 \[잠정\] |
| `zwlr_gamma_control_manager_v1` | wlsunset, gammastep, redshift | 감마 LUT가 있는 디스플레이만 받는다(이 기기의 패널, headless, winit은 곧바로 `failed`). 디스플레이마다 한 클라이언트. 램프는 LUT가 되고, 야간 조명이 LUT로 하는 디스플레이에서는 그 이득과 곱한다([화면 색](color.md)). 2026-10-15 \[잠정\] |
| `zwlr_screencopy_manager_v1` (v3) | grim, wf-recorder, xdg-desktop-portal-wlr, 셸의 배경 흐림 | 디스플레이 전체나 그 일부(논리 좌표 영역). 손상과 함께(`copy_with_damage`) 청하면 그 클라이언트가 마지막으로 받은 뒤 바뀐 것이 있을 때 보내고 바뀐 곳을 알린다. 화면이 꺼져 있으면 그리는 프레임이 없으므로 바로 실패하고(`failed`), 기다리던 복사도 화면이 꺼질 때 실패한다(2026-10-15, 전에는 grim이 끝나지 않았다) |
| `zwp_input_method_manager_v2` | fcitx5 (ibus는 Wayland 프론트엔드가 v2를 말할 때) | 좌석마다 하나. 나중에 붙는 것과 `keyboard.input_method = "builtin"`일 때 붙는 것은 `unavailable`을 받는다. 포커스된 앱의 text-input이 enable이면 활성, 키보드 잡기는 셸 단축키 다음의 키를 받는다(키맵·반복·modifier를 보낸다). 팝업은 커서 사각형 밑에 놓고 창 바로 앞에 그린다([OSK](osk.md)의 외부 입력기) |
| `zwp_virtual_keyboard_manager_v1` | fcitx5(조합하지 않는 키 돌려주기), wayvnc, wtype | 입력기를 가진 클라이언트의 키는 단축키와 입력기를 지나지 않고 포커스된 앱에 바로 간다. 다른 클라이언트의 키는 물리 키보드와 같은 길(단축키, 셸의 키, 입력기)을 간다(2026-11-05, [원격 접속](remote.md)). 좌석의 키맵으로 읽는다: 자기 키맵을 올리는 클라이언트(wtype)의 글자는 틀릴 수 있다 |
| `zwlr_virtual_pointer_manager_v1` (v2) | wayvnc | 움직임, 버튼, 스크롤이 마우스와 같은 길을 간다. 절대 움직임은 클라이언트가 고른 디스플레이에, 고르지 않았으면 배치된 디스플레이 전체에 맞춘다. 있는 동안 스트립에 원격 표시(2026-11-05, [원격 접속](remote.md)) |
| `ext_image_copy_capture_manager_v1`, `ext_output_image_capture_source_manager_v1`, `ext_foreign_toplevel_image_capture_source_manager_v1` | 새 grim, xdg-desktop-portal-wlr 0.8 | 디스플레이와 창 하나(ext-foreign-toplevel-list의 창). 세션의 첫 프레임은 바로, 다음부터는 바뀐 것이 있을 때 보낸다. 창 크기가 바뀌면 새 버퍼 크기를 알리고 그 프레임은 실패한다 |
| `zwlr_layer_shell_v1` (v5) | DankMaterialShell(quickshell), Waybar, swaybg, fuzzel, mako | 아래 **layer-shell** |
| `ext_session_lock_manager_v1` | swaylock, DankMaterialShell의 잠금 | 아래 **잠금** |
| `wp_security_context_manager_v1` | Flatpak | 아래 **샌드박스** |

**layer-shell**: 표면은 청한 디스플레이에, 청하지 않았으면 키보드가 있는 디스플레이에 놓인다. 네 층은 [표면 표](../architecture.md#표면-표)의 제 자리에 그린다: overlay는 셸 위(커서와 OSD 아래), top은 창·홈·오버뷰 위이고 스트립·패널·독·OSK 아래, bottom과 background는 창 아래, background가 있으면 배경 그림 대신이다. layer 표면은 오버뷰의 카메라를 따르지 않는다. 배타 영역(exclusive zone)은 네 변 모두 창 자리에서 빠진다(`work_area`). 스트립이 보이는 동안 위 변에 매달린 표면(위에 붙고 아래에 붙지 않은 것)은 스트립 밑에 매달리고 그 배타 영역은 스트립 높이에 더해진다. 위아래로 꽉 찬 표면은 그대로 두어 스트립이 그 윗부분을 덮는다 \[잠정\]. 다른 셸의 바를 쓸 때는 스트립을 끈다(아래 셸 구성). 손가락과 포인터는 overlay·top 표면을 창보다 먼저, bottom·background 표면을 창 다음에 받는다. overlay와 top은 홈과 오버뷰에서도 받는다. 손가락은 배너·패널 다음에 overlay, 독 다음에 top이 차지한다. 키보드는 `exclusive`인 overlay·top 표면이 모두 가져가고(바인딩은 그대로 돈다), `on_demand` 표면은 누르면 가져가며 창을 누르면 돌려준다. layer 표면의 팝업은 그 디스플레이 안에 놓인다. 프레임 콜백은 디스플레이마다 그 디스플레이의 layer 표면에 간다. 디스플레이가 사라지면 그 표면들은 닫힌다(`closed`). 거울 디스플레이에 청한 표면은 그려지지 않는다 \[잠정\].

**잠금**: 잠금 클라이언트가 세션을 잠그면 디스플레이마다 그 디스플레이의 잠금 표면만(아직 없으면 검정) 커서와 함께 보이고, 손가락·포인터·키는 모두 잠금 표면에 간다. 잠글 때 누르고 있던 손가락과 포인터는 취소된다: 셸 제스처와 셸 표면의 끌기는 취소로 끝나고, 앱은 터치 취소를 듣고 포인터를 놓친다. 화면 캡처는 화면에 보이는 대로 잠금을 담고, 창 하나의 캡처(ext-image-copy-capture의 창 소스)는 잠긴 동안 빈(거의 검은) 프레임을 받는다. 단축키와 셸 제스처는 듣지 않고, IPC의 셸 동작(`action`, `workspace`, `grid`, `send-to-grid`)은 거절한다. 창 포커스·닫기, 클립보드, 둘러보기, 입력 패드 같은 다른 IPC 요청은 막지 않는다: IPC 소켓은 그 사용자의 것이고, 문제가 생기는 요청이 보이면 그때 막는다(2026-11-07 사람 "지금은 그냥 두자. 문제가 생기는 경우 막는다."). 전원 키, 유휴 화면 꺼짐, VT 바꾸기는 그대로다. Ctrl+Alt+Backspace(세션 끝내기)는 살아 있는 클라이언트가 잠근 동안 듣지 않고(지나가던 사람이 세션을 끝내 일을 잃게 하지 않는다) 잠금 표면에 가며, 잠근 클라이언트가 죽어 화면이 검게 남았을 때만 세션을 끝낸다 \[잠정\]. 클라이언트는 모든 디스플레이(미러 포함)가 잠긴 프레임을 화면에 한 번 보인 뒤 `locked`를 듣는다. 실패했거나 보내지 못한 프레임(다른 VT가 화면을 가진 동안)은 세지 않고, 화면이 꺼져 있거나 꺼지면 바로 듣는다. 잠그는 동안 돌던 회전 애니메이션은 잠금 전의 그림을 들고 있으므로 버린다. 잠근 클라이언트가 풀지 않고 죽으면 화면은 잠긴 채 검게 남고(프로토콜대로), 다른 잠금 클라이언트가 잠금을 이어받을 수 있다. 살아 있는 클라이언트가 잠근 동안의 다른 잠금 요청은 거절한다(`finished`). 잠금은 그리터와 같은 [모달](../architecture.md) 자리다. subline 자체의 잠금 화면은 \[미결\]이다([열린 질문](open-questions.md)).

**샌드박스**: 샌드박스(Flatpak)는 앱마다 제 소켓을 열어 security-context에 맡긴다. 그 소켓으로 들어온 클라이언트는 제한된 클라이언트이고, 특권 전역을 레지스트리에서 보지 못한다: 화면 캡처(wlr-screencopy, ext-image-copy-capture와 두 소스), 감마(wlr-gamma-control), 창 목록과 관리(ext-foreign-toplevel-list, wlr-foreign-toplevel-management), 클립보드 관리(ext·wlr data-control), 디스플레이 설정(wlr-output-management), 입력 넣기(input-method-v2, virtual-keyboard, virtual-pointer), 다른 셸의 표면(layer-shell, session-lock), security-context 자신. 나머지(창, 입력란, 클립보드 붙여넣기, 동영상 쪽 전역)는 보통 앱과 같다. 고른 목록은 niri와 같다 \[잠정\]. 유휴 알림(ext-idle-notify)은 막지 않는다 \[잠정\]: 샌드박스 앱이 사용자가 자리에 있는지 알 수 있지만, 채팅 앱(Flatpak으로 깐 Electron·Chromium 앱)이 "자리 비움" 표시에 쓰고 niri도 막지 않는다. 막으면 그 앱들은 유휴를 모른다. 샌드박스 밖의 클라이언트(포털, 셸)는 그대로 모두 본다.

**셸 구성**: 다른 셸(DankMaterialShell)과 함께 쓸 때 subline의 셸 조각을 따로 끈다. 모두 기본 켜짐이고 설정 앱 화면 페이지의 "셸 구성"에 있다.

| 설정 | 끄면 |
| --- | --- |
| `shell.strip` | 스트립을 그리지 않고 그 높이를 창 자리에서 빼지 않는다. 패널은 위 변(layer 배타 영역 아래)에서 나온다 |
| `shell.dock` | 독이 나오지 않는다(하단 끌기, 홈, 단축키) |
| `shell.osk` | 화상 키보드가 뜨지 않는다 |
| `shell.edges` | 위·아래·오른쪽 끝의 터치를 셸이 가져가지 않고 앱(과 layer 표면)에 보낸다 |
| `notifications.server` | `org.freedesktop.Notifications` 이름을 곧바로 놓아 다른 알림 데몬이 가질 수 있다. 다시 켜면 다시 잡는다(다른 데몬이 잡고 있으면 못 잡는다) |

**화면 캡처**: 복사는 디스플레이의 프레임 단계 하나다(`capture.rs`, [구조](../architecture.md#프레임)의 프레임). 복사를 청하면 그 디스플레이가 다음에 그릴 때(창이면 어느 디스플레이든 먼저 그릴 때) 백엔드의 렌더러(기기는 GLES, headless는 pixman)로 한 번 더 그린다. 클라이언트의 버퍼가 dmabuf면 그 버퍼에 바로 그리고 GPU가 다 그릴 때까지(펜스) 기다린 뒤 다 됐다고 알린다: 읽기와 픽셀 바꾸기가 없다. shm 버퍼(`xrgb8888`, `argb8888`)면 렌더러의 텍스처에 그려 CPU로 읽어 넣는다. shm은 어느 백엔드에서나 되고, dmabuf는 GLES로 그리며 dmabuf 전역이 있는 백엔드(렌더 노드가 있는 udev, headless `--gpu`)만 알린다(2026-10-29): wlr-screencopy는 v3의 `linux_dmabuf`로 형식 하나(렌더러가 그릴 수 있으면 `XR24`), ext-image-copy-capture는 렌더 노드와 렌더러가 그릴 수 있는 형식(`XR24`, `AR24`, `XB24`, `AB24`)과 그 modifier를 알린다. 버퍼는 영역과 같은 크기여야 한다. winit은 dmabuf 전역이 없어 shm뿐이다. 포인터는 화면에 그려진 대로 복사에 들어가고, 커서만 따로 주지는 않는다. 회전한 디스플레이의 복사는 스캔아웃 방향(모드 크기)이고 클라이언트가 `wl_output`의 회전을 적용한다. 화면이 꺼졌거나 세션이 다른 VT에 있는 동안은 복사가 기다린다.

**포털**: 스크린샷과 화면 공유는 xdg-desktop-portal-wlr(0.8 이상, ext-image-copy-capture와 ext-foreign-toplevel-list로 창 하나도)가 하고, 무엇을 공유할지는 subline이 그리는 고르기 판이 정한다. Inhibit과 GlobalShortcuts는 subline의 포털 백엔드가 한다. `tools/session/subline-portals.conf`가 고른다([포털](portal.md)).

## 없는 것

- xdg-system-bell, xdg-toplevel-icon, keyboard-shortcuts-inhibit, tablet: 받을 곳이 아직 없다.
- ext-workspace.
- ext-background-effect-v1: DMS가 판 뒤의 블러에 쓴다(없으면 블러 없이 그린다, [DMS를 띄워 본 것](../proposals/desktop-nixos.md#dms를-띄워-본-것-2026-10-22)).
