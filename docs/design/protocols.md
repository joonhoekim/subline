# Wayland 프로토콜

[← 설계 문서](../design.md)

subline이 내놓는 Wayland 전역과, 데스크톱 도구가 그것으로 무엇을 할 수 있는지다. 돌고 있는 subline이 내놓는 전역은 `subline msg version`의 `protocols`(인터페이스 이름 목록)로 확인한다. 코드는 `crates/compositor/src/protocols/`에 프로토콜마다 파일 하나다([구조](../architecture.md)).

## 기본

| 전역 | 쓰는 것 | 메모 |
| --- | --- | --- |
| `wl_compositor`, `wl_subcompositor`, `wl_shm`, `wl_seat`, `wl_output`, `zxdg_output_manager_v1`, `wl_data_device_manager` | 모든 앱 | 끌어 놓기는 받지 않는다(시작하면 바로 취소) |
| `xdg_wm_base` | 모든 앱 | 창은 격자에, 부모가 있는 창은 부모 위의 대화상자로 |
| `xdg_activation_v1` | 링크 열기, 알림 동작 | 10초 안의 토큰만 창을 앞으로 부른다 |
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
| `ext_data_control_manager_v1`, `zwlr_data_control_manager_v1` | cliphist, `wl-paste --watch`, 셸의 클립보드 기록 | 창 없이 클립보드를 읽고 쓴다. 기본 선택(primary selection)은 없다 |
| `ext_foreign_toplevel_list_v1` | 작업 표시줄, 창 캡처의 창 고르기 | 모든 창(대화상자 포함)의 제목과 app id |
| `zwlr_foreign_toplevel_manager_v1` (v3) | DankMaterialShell, Waybar | 활성은 키보드 포커스를 가진 창 하나다. 활성화는 그 창의 격자를 보이고 포커스한다(대화상자면 부모). 닫기는 창에 닫기를 청한다. 최소화·최대화·전체 화면 요청은 타일링 셸에서 받지 않고 버린다 \[잠정\] |
| `zwlr_screencopy_manager_v1` (v3) | grim, wf-recorder, xdg-desktop-portal-wlr, 셸의 배경 흐림 | 디스플레이 전체나 그 일부(논리 좌표 영역). 손상과 함께(`copy_with_damage`) 청하면 그 클라이언트가 마지막으로 받은 뒤 바뀐 것이 있을 때 보내고 바뀐 곳을 알린다 |
| `zwp_input_method_manager_v2` | fcitx5 (ibus는 Wayland 프론트엔드가 v2를 말할 때) | 좌석마다 하나. 나중에 붙는 것과 `keyboard.input_method = "builtin"`일 때 붙는 것은 `unavailable`을 받는다. 포커스된 앱의 text-input이 enable이면 활성, 키보드 잡기는 셸 단축키 다음의 키를 받는다(키맵·반복·modifier를 보낸다). 팝업은 커서 사각형 밑에 놓고 창 바로 앞에 그린다([OSK](osk.md)의 외부 입력기) |
| `zwp_virtual_keyboard_manager_v1` | fcitx5(조합하지 않는 키 돌려주기), wtype | 키는 단축키와 입력기를 지나지 않고 포커스된 앱에 바로 간다. 좌석의 키맵으로 읽는다: 자기 키맵을 올리는 클라이언트(wtype)의 글자는 틀릴 수 있다 |
| `ext_image_copy_capture_manager_v1`, `ext_output_image_capture_source_manager_v1`, `ext_foreign_toplevel_image_capture_source_manager_v1` | 새 grim, xdg-desktop-portal-wlr 0.8 | 디스플레이와 창 하나(ext-foreign-toplevel-list의 창). 세션의 첫 프레임은 바로, 다음부터는 바뀐 것이 있을 때 보낸다. 창 크기가 바뀌면 새 버퍼 크기를 알리고 그 프레임은 실패한다 |

**화면 캡처**: 복사는 디스플레이의 프레임 단계 하나다(`capture.rs`, [구조](../architecture.md)의 프레임). 복사를 청하면 그 디스플레이가 다음에 그릴 때(창이면 어느 디스플레이든 먼저 그릴 때) 백엔드의 렌더러(기기는 GLES, headless는 pixman)로 한 번 더 그려 클라이언트의 shm 버퍼에 읽어 넣는다. 그래서 어느 백엔드와 디스플레이에서나 같게 된다. 버퍼는 shm(`xrgb8888`, `argb8888`)뿐이고 dmabuf 복사는 아직 없다 \[잠정\]: GPU 읽기가 프레임마다 들어서 화면 녹화는 기기에서 무거울 수 있다. 포인터는 화면에 그려진 대로 복사에 들어가고, 커서만 따로 주지는 않는다. 회전한 디스플레이의 복사는 스캔아웃 방향(모드 크기)이고 클라이언트가 `wl_output`의 회전을 적용한다. 화면이 꺼졌거나 세션이 다른 VT에 있는 동안은 복사가 기다린다.

**포털**: wlr-screencopy가 있으므로 xdg-desktop-portal-wlr로 스크린샷과 화면 공유 포털을 쓸 수 있다. `tools/session/subline-portals.conf`가 두 인터페이스를 `wlr`로 고른다. xdg-desktop-portal-wlr은 따로 설치해야 하고(Debian `xdg-desktop-portal-wlr`), 없으면 두 포털만 없다.

## 없는 것

- layer-shell, session-lock: 6단계의 남은 일이다(셸 프로필과 모달).
- security-context: Flatpak 앱도 보통 앱처럼 모든 전역을 본다. 캡처와 클립보드 관리를 샌드박스에서 막으려면 이것이 먼저다.
- xdg-system-bell, xdg-toplevel-icon, keyboard-shortcuts-inhibit, tablet: 받을 곳이 아직 없다.
- dmabuf 캡처, wlr-gamma-control, ext-workspace.
