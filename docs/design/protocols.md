# Wayland 프로토콜

[← 설계](../design.md)

subline이 내놓는 Wayland 전역과, 앱과 데스크톱 도구가 그것으로 무엇을 할 수 있는지다. 돌고 있는 subline이 내놓는 전역은 `subline msg version`의 `protocols`가 보인다.

## 앱이 쓰는 것

| 전역 | 쓰는 것 | 동작 |
| --- | --- | --- |
| `wl_compositor`, `wl_subcompositor`, `wl_shm`, `wl_seat`, `wl_output`, `zxdg_output_manager_v1` | 모든 앱 | |
| `wl_data_device_manager` | 모든 앱 | 클립보드와 [끌어 놓기](dnd.md) |
| `zwp_primary_selection_device_manager_v1` | 터미널, 편집기, 브라우저 | 고른 글을 가운데 버튼으로 붙인다. 클립보드처럼 키보드를 가진 앱만 지금 것을 듣는다 |
| `xdg_wm_base` | 모든 앱 | 창은 격자에, 부모가 있는 창은 부모 위의 대화상자로 놓인다. 전체 화면 요청은 받고([전체 화면](fullscreen.md)), 최대화·최소화 요청은 받지 않는다. 보이지 않는 창에는 `suspended`를 알린다(버전 6부터, [프레임](frames.md)) |
| `xdg_wm_dialog_v1` | GTK4 | 모달 표시는 받기만 한다. 대화상자는 원래 부모 위에 놓인다 |
| `zxdg_decoration_manager_v1` | GTK, Qt, Chromium, Firefox | 무엇을 청하든 서버 쪽 장식이라고 답한다. 앱은 제목줄을 그리지 않고 subline도 장식을 그리지 않으므로, 창은 타일 안에서 테두리 없이 보인다. 대화상자도 같다 |
| `zxdg_exporter_v2`, `zxdg_importer_v2` | 포털의 대화상자 | 다른 프로세스의 창을 부모로 삼아 그 위의 대화상자가 된다 |
| `xdg_activation_v1` | 링크 열기, 알림 동작 | 아래 **활성화** |
| `zwp_text_input_manager_v3` | GTK·Qt 입력란 | 화상 키보드, 한글 조합, 외부 입력기가 쓴다([화상 키보드](osk.md)) |
| `wp_viewporter`, `wp_fractional_scale_manager_v1`, `wp_single_pixel_buffer_manager_v1` | 동영상, HiDPI 앱, xwayland-satellite | |
| `wp_content_type_manager_v1` | 동영상, 게임 | 받기만 하고 쓰지 않는다 |
| `wp_presentation` | 동영상, 게임 | 기기에서는 vblank의 하드웨어 시각이다. VRR 디스플레이에서는 주사율이 가변이라고 알린다([프레임](frames.md)) |
| `zwp_linux_dmabuf_v1` | GPU로 그리는 앱 | 렌더 노드가 있는 백엔드에서만. 가져오기만 한다 |
| `wp_cursor_shape_manager_v1` | GTK4, Qt 6, Chromium | 앱이 이름으로 고른 커서를 커서 테마(`XCURSOR_THEME`, 없으면 Adwaita)에서 그린다 |
| `zwp_idle_inhibit_manager_v1` | 동영상 재생기 | 화면 꺼짐을 막는다([전원](power.md)) |
| `zwp_pointer_constraints_v1`, `zwp_relative_pointer_manager_v1` | 게임, 원격 데스크톱, 3D 도구 | 잠긴 포인터는 움직이지 않고 창은 상대 움직임만 듣는다. 가둔 포인터는 창(과 지정한 영역) 밖으로 나가지 않는다. 포인터가 영역 안에 있을 때 걸리고 창을 떠나면 풀린다. 마우스가 셸을 손가락처럼 쓰는 동안(셸 포인터)은 걸지 않는다 |
| `zwp_pointer_gestures_v1` | 브라우저·이미지 보기의 핀치 줌 | 터치패드의 두 손가락 핀치와 누르고 있기는 포인터 밑의 앱이 듣는다. 세 손가락 이상은 셸의 것이라 앱에 가지 않는다([제스처](gestures.md)) |
| `zwp_tablet_manager_v2` | 그리기 앱 | 펜의 필압, 기울기, 버튼. 이 프로토콜이 없는 앱 위에서 펜은 포인터다([입력 소유권](input.md)) |
| `zwp_keyboard_shortcuts_inhibit_manager_v1` | 원격 데스크톱, 가상 머신 창, 게임, 설정 앱의 단축키 기록 | 청하면 늘 들어준다. 그 표면이 키보드를 갖고 칸 화면이 보이는 동안 셸 단축키가 그 앱에 간다. 시스템 키(VT 바꾸기, Ctrl+Alt+Backspace, 기기의 버튼과 기능 키)는 막지 못한다([키보드와 단축키](keys.md)) |

### 활성화

- 토큰은 10초 동안 쓸 수 있다.
- 앱이 청한 토큰은 키보드를 가진 앱이 그 뒤의 입력 이벤트 serial을 붙여 청했을 때만 창을 앞으로 부른다. 뒤에 있는 앱이 스스로 앞으로 나오지 못하게 하기 위해서다. 샌드박스 앱도 같다.
- subline이 만든 토큰(알림 동작, 앱을 띄울 때 넘긴 것)은 늘 쓴다.
- 쓸 수 없는 토큰으로 창을 부르면 그 창으로 가지 않고 **주의 요청** 표시를 단다([상단 바](top-bar.md)). 그 창에 이미 키보드가 있으면 달지 않는다. `attention.raise`를 켜면 그런 토큰으로도 앞으로 나온다.

## 데스크톱 도구가 쓰는 것

이것들은 특권 전역이다: 샌드박스 앱에는 보이지 않는다(아래 **샌드박스**).

| 전역 | 쓰는 것 | 동작 |
| --- | --- | --- |
| `zwlr_layer_shell_v1` | Waybar, swaybg, fuzzel, mako, quickshell 셸 | 아래 **layer-shell** |
| `ext_session_lock_manager_v1` | swaylock, 바깥 셸의 잠금 | 아래 **잠금** |
| `zwlr_output_manager_v1` | kanshi, wlr-randr | [여러 디스플레이](multi-display.md) |
| `ext_idle_notifier_v1` | swayidle | 모든 입력(터치, 키, 포인터)이 활동이다. 유휴를 막는 창이 있으면 일반 알림은 미뤄져 막기가 풀린 때부터 다시 재고, 입력 유휴 알림은 막지 않는다 |
| `ext_foreign_toplevel_list_v1` | 작업 표시줄, 창 캡처의 창 고르기 | 모든 창(대화상자 포함)의 제목과 app id |
| `zwlr_foreign_toplevel_manager_v1` | Waybar, 바깥 셸 | 활성은 키보드를 가진 창 하나다. 활성화는 그 창의 격자를 보이고 포커스한다(대화상자면 부모). 닫기는 창에 닫기를 청한다. 전체 화면 켜기·끄기는 앱의 요청과 같은 경로다. 최소화·최대화 요청은 타일링 셸이라 버린다 |
| `ext_data_control_manager_v1`, `zwlr_data_control_manager_v1` | cliphist, `wl-paste --watch` | 창 없이 클립보드와 기본 선택을 읽고 쓴다 |
| `zwlr_gamma_control_manager_v1` | wlsunset, gammastep | 감마 LUT가 있는 디스플레이만 받고, 디스플레이마다 한 클라이언트다. 야간 조명이 LUT로 하는 디스플레이에서는 그 이득과 곱한다([화면 색과 보기 쉽게](color.md)) |
| `zwlr_screencopy_manager_v1` | grim, wf-recorder, xdg-desktop-portal-wlr | 아래 **화면 복사** |
| `ext_image_copy_capture_manager_v1`, `ext_output_image_capture_source_manager_v1`, `ext_foreign_toplevel_image_capture_source_manager_v1` | 새 grim, xdg-desktop-portal-wlr 0.8, wayvnc | 아래 **화면 복사** |
| `zwp_input_method_manager_v2` | fcitx5 | 아래 **입력기** |
| `zwp_virtual_keyboard_manager_v1` | fcitx5, wayvnc, wtype | 입력기의 키는 앱에 바로, 다른 클라이언트의 키는 물리 키보드와 같은 경로다([원격 접속](remote.md)). 키는 좌석의 키맵으로 읽으므로, 자기 키맵을 올리는 클라이언트(wtype)의 글자는 틀릴 수 있다 |
| `zwlr_virtual_pointer_manager_v1` | wayvnc | [원격 접속](remote.md) |
| `wp_security_context_manager_v1` | Flatpak | 아래 **샌드박스** |

포털(스크린샷, 화면 공유, 잠 막기, 전역 단축키)은 [포털](portal.md)에 있다.

## layer-shell

**자리**

- 표면은 청한 디스플레이에, 청하지 않았으면 키보드가 있는 디스플레이에 놓인다.
- overlay는 셸 위(커서와 OSD 아래), top은 창·홈·오버뷰 위이고 상단 바·패널·독·화상 키보드 아래, bottom과 background는 창 아래에 그린다. background가 있으면 배경 그림 대신이다.
- layer 표면은 오버뷰의 카메라를 따르지 않는다.
- 팝업은 그 디스플레이 안에 놓인다.
- 거울 디스플레이에 청한 표면은 그려지지 않는다.
- 디스플레이가 사라지면 그 표면들은 닫힌다(`closed`).

**배타 영역**

- 네 변 모두 창 자리에서 빠진다.
- 상단 바가 보이는 동안 위 변에 매달린 표면(위에 붙고 아래에 붙지 않은 것)은 상단 바 밑에 매달리고, 그 배타 영역은 상단 바 높이에 더해진다.
- 위아래로 꽉 찬 표면은 그대로 두어 상단 바가 그 윗부분을 덮는다.
- 다른 셸의 바를 쓸 때는 상단 바를 끈다([세션](session.md)).

**입력**

- 손가락과 포인터는 overlay·top 표면을 창보다 먼저, bottom·background 표면을 창 다음에 받는다. overlay와 top은 홈과 오버뷰에서도 받는다.
- 손가락은 배너·패널 다음에 overlay, 독 다음에 top이 차지한다.
- 키보드는 `exclusive`인 overlay·top 표면이 모두 가져가고(단축키는 그대로 돈다), `on_demand` 표면은 누르면 가져가며 창을 누르면 돌려준다.

## 잠금

잠금 클라이언트(swaylock 같은)가 세션을 잠그는 동안의 규칙이다. subline 자신의 잠금 화면은 [잠금과 로그인 화면](lock.md)에 있다.

**보이는 것과 입력**

- 디스플레이마다 그 디스플레이의 잠금 표면만(아직 없으면 검정) 커서와 함께 보인다.
- 손가락·포인터·키는 모두 잠금 표면에 간다. 잠글 때 누르고 있던 손가락과 포인터는 취소된다: 셸 제스처는 취소로 끝나고, 앱은 터치 취소를 듣고 포인터를 놓친다.
- 단축키와 셸 제스처는 듣지 않는다. 전원 키, 유휴 화면 꺼짐, VT 바꾸기는 그대로다.
- Ctrl+Alt+Backspace(세션 끝내기)는 살아 있는 클라이언트가 잠근 동안 듣지 않고 잠금 표면에 간다. 기기 앞을 지나던 누군가가 세션을 끝내 작업을 잃게 하지 않기 위해서다. 잠근 클라이언트가 죽어 화면이 검게 남았을 때만 세션을 끝낸다.
- IPC의 셸 동작(동작, 칸과 격자 옮기기)은 거절한다. 다른 IPC 요청은 막지 않는다: 소켓은 그 사용자의 것이다.

**화면 복사**

- 디스플레이 캡처는 화면에 보이는 대로 잠금을 담는다.
- 창 하나의 캡처는 잠긴 동안 빈 프레임을 받는다.

**잠기고 풀리기**

- 클라이언트는 모든 디스플레이(거울 포함)가 잠긴 프레임을 화면에 한 번 보인 뒤 `locked`를 듣는다. 실패했거나 보내지 못한 프레임(다른 VT가 화면을 가진 동안)은 세지 않는다. 화면이 꺼져 있거나 꺼지면 바로 듣는다.
- 잠글 때 돌던 회전 애니메이션은 잠금 전의 그림을 들고 있으므로 버린다.
- 잠근 클라이언트가 풀지 않고 죽으면 화면은 잠긴 채 검게 남고(프로토콜대로), 다른 잠금 클라이언트가 이어받을 수 있다.
- 살아 있는 클라이언트가 잠근 동안의 다른 잠금 요청은 거절한다(`finished`).

## 샌드박스

- Flatpak은 앱마다 제 소켓을 열어 security-context에 맡긴다. 그 소켓으로 들어온 클라이언트는 제한된 클라이언트다.
- 제한된 클라이언트는 특권 전역을 레지스트리에서 보지 못한다: 화면 캡처, 감마, 창 목록과 관리, 클립보드 관리, 디스플레이 설정, 입력 넣기(입력기, 가상 키보드, 가상 포인터), 다른 셸의 표면(layer-shell, session-lock), security-context 자신. 고른 목록은 niri와 같다.
- 유휴 알림은 막지 않는다. 샌드박스 앱이 사용자가 자리에 있는지 알 수 있게 되지만, Flatpak으로 깐 채팅 앱이 "자리 비움" 표시에 쓰기 때문이다.
- 샌드박스 밖의 클라이언트(포털, 셸 도구)는 모두 본다.

## 화면 복사

**무엇을**

- wlr-screencopy는 디스플레이 전체나 그 일부(논리 좌표 영역), ext-image-copy-capture는 디스플레이와 창 하나(ext-foreign-toplevel-list의 창)다.
- 손상과 함께 청하면(wlr의 `copy_with_damage`, ext의 세션) 그 클라이언트가 마지막으로 받은 뒤 바뀐 것이 있을 때 보내고, 바뀐 곳을 알린다. ext 세션의 첫 프레임은 바로 보낸다.
- 창 크기가 바뀌면 새 버퍼 크기를 알리고 그 프레임은 실패한다.
- 커서는 클라이언트가 청한 대로 화면에 그려진 모습으로 들어가고, 따로 주지는 않는다.
- 회전한 디스플레이의 복사는 스캔아웃 방향(모드 크기)이고, 클라이언트가 `wl_output`의 회전을 적용한다.
- 화면 셰이더는 들지 않는다([화면 캡처와 컬러 피커](capture.md)).

**언제**

- 복사는 디스플레이의 프레임 단계 하나다: 그 디스플레이가 다음에 그릴 때(창이면 어느 디스플레이든 먼저 그릴 때) 한 번 더 그린다.
- 화면이 꺼져 있으면 그리는 프레임이 없으므로 wlr-screencopy는 바로 실패하고, 기다리던 복사도 화면이 꺼질 때 실패한다. 그렇지 않으면 grim 같은 도구가 끝나지 않는다.
- 세션이 다른 VT에 있는 동안은 기다린다.

**버퍼**

- 버퍼는 영역과 같은 크기여야 한다.
- dmabuf 버퍼면 그 버퍼에 바로 그리고 GPU가 다 그릴 때까지 기다린 뒤 알린다. 읽기와 픽셀 바꾸기가 없다. dmabuf는 렌더 노드가 있는 백엔드에서만 알린다.
- shm 버퍼(`xrgb8888`, `argb8888`)면 그려서 CPU로 읽어 넣는다. 어느 백엔드에서나 된다.

## 글 입력

- 앱에는 text-input-v3의 버전 1을 준다.
- 앱이 `enable`을 보낼 때마다, 그리고 입력칸이 닫히거나 포커스가 떠날 때 새 입력칸으로 본다. 앞의 입력칸에서 조합하던 것과 나중에 넣으려던 글은 버린다.
- `content_purpose`의 비밀번호와 PIN, `content_hint`의 민감한 글과 가린 글이면 조합하지 않고 preedit도 보내지 않는다([비밀번호](languages.md#비밀번호)).

## 입력기

- 좌석마다 하나다. 나중에 붙는 것과 `keyboard.input_method = "builtin"`일 때 붙는 것은 `unavailable`을 받는다.
- 포커스된 앱의 text-input이 켜져 있으면 활성이다. 비밀번호 칸에서는 활성이 아니다.
- 키보드 잡기는 셸 단축키 다음의 키를 받는다.
- 팝업은 커서 사각형 밑에 놓고 창 바로 앞에 그린다([화상 키보드](osk.md)의 외부 입력기).

## 없는 것

- xdg-system-bell, xdg-toplevel-icon: 받을 곳이 없다.
- ext-workspace: 디스플레이·격자·칸을 group·workspace 두 층에 어떻게 놓을지가 먼저다.
- ext-background-effect-v1: 바깥 셸이 판 뒤의 블러에 쓴다. 없으면 블러 없이 그린다.
- wlr-output-power-management: wayvnc가 꺼진 화면을 켜는 데 쓴다([원격 접속](remote.md)).
