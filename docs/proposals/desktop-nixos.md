# 데스크톱으로 가져오기 — NixOS에서 하이프랜드 자리를 맡으려면

[← 뒤로 미룬 일](backlog.md) · [로드맵](../design/roadmap.md)

subline은 Y700 태블릿을 위해 만들었고 데스크톱은 v1 범위 밖이다. 그래도 끝에 가서는
사람의 데스크톱(NixOS, `nixos-config` 레포)에서 하이프랜드를 대체하는 것이 목표라서,
그 자리가 요구하는 것과 지금 빠진 것의 거리를 한 번 재 둔다. 2026-10-13 기준이고
코드를 읽어서 적었다 — 빌드하거나 돌려 보지 않았다.

결정 표기는 design.md와 같다. 여기 적힌 순서와 방식은 전부 \[잠정\]이고, 데스크톱을
언제 시작할지는 \[미결\]이다.

## 그 자리가 기대는 것

`nixos-config`의 하이프랜드 세션(`modules/nixos/hyprland/`)이 실제로 쓰는 것들이다.
niri 세션과 같은 셸을 공유하므로 subline도 같은 것을 받쳐야 "셋째 세션"으로 나란히
설 수 있다.

| 기대 | 무엇으로 | 필요한 프로토콜·기능 |
| --- | --- | --- |
| 바·런처·알림·잠금 | DankMaterialShell (quickshell) | **layer-shell**, foreign-toplevel, idle-notify, session-lock(DMS의 잠금은 ext-session-lock), screencopy(벽지 블러·미리보기) |
| 화면 전체 셰이더 | `decoration:screen_shader` (CRT·물·네온) — 하이프랜드 세션이 존재하는 유일한 이유 | 렌더 끝에 프래그먼트 셰이더 한 장을 거는 후처리 패스 |
| 한글 | fcitx5 | input-method-v2 (했다, 2026-10-13) + text-input-v3 |
| 스크린샷·화면 공유 | hyprshot(grim/slurp), 포털 | **screencopy** 또는 image-copy-capture, dmabuf export |
| 키보드로 마우스 | keyd + `pointerd`(uinput 포인터) | libinput 경로라 그대로 됨. 다만 virtual-pointer를 쓰는 도구(wlrctl 류)는 없음 |
| 두 모니터 | DP-1 + HDMI-A-1, 배율·회전 다름 | 있음(P-A~P-D). 데스크톱 GPU에서는 시험 안 됨 |
| 세션 | greetd(tuigreet) → uwsm → systemd user 유닛 | 세션 엔트리와 환경 전달 방식이 다름(아래) |
| 라이싱 | `apps/rice/*` 가 설정 파일을 라이브로 고침 | `config.toml` 핫리로드가 있어 맞음. 배치 전환은 리본 하나라 해당 없음 |

## 격차 — 큰 순서대로

| 빠진 것 | 깨지는 것 | 메모 |
| --- | --- | --- |
| ~~layer-shell~~ | DMS 전부. 바가 안 뜨면 세션 자체가 성립 안 함 | **했다**(2026-10-13): wlr-layer-shell v5, 네 층을 표면 표의 제 자리에, 배타 영역은 네 변 모두 `work_area`에서 뺀다, 키보드 `exclusive`·`on_demand`, 팝업, 디스플레이마다 프레임 콜백. 스트립을 켠 채면 위 변의 바는 스트립 밑에 매달린다 \[잠정\]. DMS와 함께 쓸 때 끌 셸 조각은 셸 구성(`shell.strip`·`dock`·`osk`·`edges`, `notifications.server`). 2026-10-22 mn56의 세션에서 DMS를 띄워 봤다([DMS를 띄워 본 것](#dms를-띄워-본-것-2026-10-22)) |
| ~~화면 셰이더 훅~~ | 하이프랜드를 두는 이유 | **넣었다, 켜는 사람만 쓰는 선택으로**(2026-10-13, 소유자가 맡긴 결정) \[잠정\]: `display.shader`(기본 끔). 디스플레이마다 프레임을 오프스크린에 그리고 사용자 셰이더로 화면에 다시 그리는 프레임 단계(`shader.rs`). 유니폼은 하이프랜드와 같다(`tex` `v_texcoord` `time` `screen_size` `wl_output` `pointer_position` `pointer_pressed_*`). 3.00 소스는 1.00으로 옮겨 쓴다. `nixos-config`의 셰이더 일곱 장이 기기 GPU에서 컴파일된다. 대가는 직접 스캔아웃과 손상 추적(시간을 읽으면 매 주사 통째로 다시 그리기). 자세한 것은 [디스플레이·성능](../design/display.md) |
| ~~input-method-v2~~ | fcitx5. 로드맵 "외부 입력기"가 이것 | **했다**(2026-10-13): input-method-v2(키보드 잡기, 팝업), virtual-keyboard, `keyboard.input_method`(auto·builtin·external). Smithay의 것은 쓰지 않고 subline의 text-input 위에 직접 썼다([Smithay 포크](../smithay-fork.md)). 남은 것: 자기 키맵을 가진 가상 키보드(wtype 류), 팝업의 포인터 입력. fcitx5로 기기에서 시험 전 |
| ~~screencopy~~ / dmabuf export | 스크린샷, 화면 공유, DMS 벽지 블러 | **했다**(2026-10-13): wlr-screencopy v3와 ext-image-copy-capture(디스플레이, 창 하나), shm 버퍼, 손상 추적. 포털 설정이 스크린샷·화면 공유를 xdg-desktop-portal-wlr로 고른다. dmabuf 복사는 아직 없다 |
| ~~session-lock~~ | 잠금 | **했다**(2026-10-13): ext-session-lock을 그리터와 같은 모달로. 디스플레이마다 잠금 표면만(없으면 검정), 입력은 모두 잠금 표면에, 클라이언트가 죽어도 잠긴 채. swaylock·DMS 잠금이 쓸 수 있다. subline 자체의 잠금 화면은 여전히 `open-questions.md`의 미결이다 |
| ~~xdg-decoration~~ | 모든 창이 CSD. GTK·Qt·Chromium은 제목줄을 스스로 그린다 | **했다**(2026-10-13): 언제나 서버 쪽 장식이라고 답하고 아무것도 그리지 않는다(창은 테두리 없이) |
| ~~cursor-shape, idle-notify, data-control, presentation-time, relative-pointer, pointer-constraints 전역~~ | 커서 모양 불일치, 유휴 감지, 클립보드 관리자, 게임·원격 데스크톱 | **했다**(2026-10-13, presentation-time은 4단계): ext-idle-notify, ext·wlr data-control, 포인터 잠그기·가두기와 상대 움직임, 그리고 foreign-toplevel(ext 목록, wlr 관리), xdg-foreign, xdg-dialog, single-pixel-buffer, content-type. 목록과 메모는 [프로토콜](../design/protocols.md) |

있는 것: xdg-shell, xdg-activation, fractional-scale, viewporter, idle-inhibit,
wlr-output-management, linux-dmabuf(import), text-input-v3, XWayland(xwayland-satellite가
PATH에 있을 때), 그리고 위에서 했다고 적은 것들. 전체 목록은 [프로토콜](../design/protocols.md)이고
돌고 있는 subline에서는 `subline msg version`의 `protocols`로 본다.

## 포커스 모델 — 하이프랜드에서 배운 것 (했다, 2026-10-13)

아래 세 가지를 모두 했다. 키보드 포커스는 한 함수가 잠금 > 배타 layer > 셸 입력란 > 요청형 layer > 리본 창 순으로 정하고(`keyboard_focus.rs`), 바뀌면 포인터 포커스를 커서 자리에서 다시 계산한다. 클릭은 버튼 전에 히트 테스트로 다시 정한다. 시험은 `tests/desktop.rs`의 `a_click_after_the_keyboard_moved_focus_goes_to_the_window_under_the_cursor`(고치기 전 코드에서는 실패한다). 규칙은 [입력](../design/input.md)에 있다.

하이프랜드 0.56.2에서 "키보드로 포커스를 옮긴 뒤 마우스를 안 움직이고 클릭하면 이전
창으로 돌아간다"를 잡았다(`nixos-config` `docs/postmortems/2026-10-13-hyprland-click-after-keyboard-focus.md`).
원인은 **키보드 포커스가 바뀌어도 포인터 포커스(마지막 `wl_pointer.enter` 표면)를
다시 계산하지 않는 것**이었고, 버튼은 포인터 포커스로 배달되므로 클릭이 옛 창에 갔다.
Chromium 계열은 창을 서브서피스로 그려서 보정 경로에서까지 빠졌다.

subline도 같은 자리가 있다. 키보드 포커스는 `relayout()`에서 정해지고(`state.rs`),
포인터 밑 표면은 `pointer_moved`에서만 갱신된다(`input.rs`). 키보드로 리본을 넘긴 뒤
안 움직이고 클릭하면 같은 어긋남이 날 수 있다. 데스크톱 전에 정할 것 \[잠정\]:

- 키보드로 포커스가 바뀌면 포인터 포커스를 **현재 커서 위치에서 다시 계산**한다.
  커서를 옮기지 않는다(워프는 하이프랜드에서도 혼란의 원인이었다). 서브서피스는 부모
  창으로 풀어서 본다.
- 클릭 포커스는 포인터 포커스 표면이 아니라 **히트 테스트 결과**로 정한다. 둘이 다르면
  히트 테스트가 이긴다.
- 통합 테스트로 못 박는다: headless에서 키보드 포커스 이동 → 무이동 클릭 → 버튼이 새
  창에 간다.

## NixOS 패키징 — 했다(2026-10-13)

`flake.nix`, `nix/package.nix`, `nix/module.nix`를 두었다. 쓰는 법은 [다른 기기에 설치](../install.md).

- `rustPlatform.buildRustPackage`, 소스는 `lib.fileset`으로 `Cargo.*`·`crates`·`tools/session`만.
  Smithay git 의존은 `cargoLock.outputHashes."smithay-0.7.0"`에 해시를 둔다 \[잠정\].
  `cargo vendor`보다 파일이 적고, 포크를 올릴 때 한 줄(`nix flake prefetch`의 값)만 바꾸면 된다.
- `cargoBuildFlags = -p subline -p subline-settings`. voice는 소스에 있지만 짓지 않는다.
  nix 빌드의 시험은 순수 크레이트만 돈다(headless 시험은 D-Bus 데몬이 필요하다).
- 시스템 라이브러리: libinput, libgbm, libGL(EGL·GLES), libseat(seatd), udev, libxkbcommon, wayland,
  libdrm, pixman. libdisplay-info는 쓰지 않는다(Smithay 기능을 켜지 않았다). 설정 앱은 GTK4·libadwaita와
  `wrapGAppsHook4`인데, 감싸는 것은 설정 앱 하나다(컴포지터가 띄우는 앱이 GTK 경로를 물려받지
  않게). 실행 중에 여는 EGL·libwayland-client·xkbcommon은 rpath로 넣었다.
- 패키지가 `subline-session`(절대 경로로 고친 것), `share/wayland-sessions/subline.desktop`
  (`passthru.providedSessions`), 설정 앱의 `.desktop`, `share/xdg-desktop-portal/subline-portals.conf`를 낸다.
- nixos-unstable을 따른다. 러스트가 1.95보다 늦으면 그때 rust-overlay를 넣는다.
- `checks`에 패키지를 두어 `nix flake check`가 첫 CI가 될 수 있다(CI는 아직 없다).
- 태블릿(aarch64, Debian)에서 `sudo nix build`로 지어 보았다. 데스크톱(x86_64)에서는 아직이다.

## 배포판 전제 — 파일별

NixOS에는 `/usr`가 없고 서비스는 systemd 유닛으로 선언한다. 코드가 Debian을 가정하던
자리와 고친 것(2026-10-13, 전부 했다):

| 자리 | 전 | 지금 |
| --- | --- | --- |
| 로그인 화면의 세션 목록(`greeter.rs`) | `/usr/share/wayland-sessions` | `$XDG_DATA_DIRS`의 각 `wayland-sessions`, 앞 디렉터리의 같은 이름 파일이 이긴다(`desktop::files_in`). NixOS의 greetd는 변수가 없어 모듈이 `sessionData.desktops`를 넘긴다 |
| 로그인 화면의 사용자(`greeter.rs`) | `/etc/passwd` 직접 읽기 | libc `getpwent`(NSS). 새 크레이트는 넣지 않았다 |
| 아이콘의 마지막 자리(`icons.rs`) | `/usr/share/pixmaps` | `$XDG_DATA_DIRS`의 `pixmaps` |
| 시간대 이름(`settings/src/datetime.rs`) | `/usr/share/zoneinfo` | `$TZDIR` → `/usr/share/zoneinfo` → `/etc/zoneinfo`, `zone.tab`이 있는 첫째 |
| `XDG_DATA_DIRS`가 없을 때(`subline-desktop`의 `lib.rs`) | `/usr/local/share:/usr/share` | 규격의 기본값이라 그대로. 상대 경로와 겹침만 뺀다 |
| 세션의 systemd·D-Bus 일(`main.rs`) | 늘 `dbus-update-activation-environment --systemd`, 포털 멈추기, `xdg-desktop-autostart.target` | `session_env.rs`. uwsm이 띄웠으면(cgroup `wayland-wm@`, `UWSM_*`) `uwsm finalize`만, `--no-session-env`이면 아무것도 \[잠정\] |
| 터미널(`action.rs`, `home.rs`) | `x-terminal-emulator` | `terminal` 동작: `$TERMINAL` → `xdg-terminal-exec` → PATH의 알려진 터미널(첫째가 `x-terminal-emulator`라 Debian은 그대로) \[잠정\] |
| `tools/session/install.sh` | `/usr/local/bin`, `/etc/greetd`, GDM 전환 | Debian용으로 그대로 두고 NixOS는 `nix/module.nix` |
| 세션 의존 | mate-polkit 자동 시작, `/etc/xdg/xdg-desktop-portal/subline-portals.conf`, `/usr/local/bin/xwayland-satellite` | 모듈이 셋을 갖춘다(polkit 에이전트는 사용자 유닛, 포털은 `xdg.portal.config.subline`, xwayland-satellite는 시스템 패키지). 코드는 PATH에서 찾는다 |
| 바깥 도구 | — | 다시 확인했다: xwayland-satellite, monitor-sensor(`stdbuf`로), pw-play, wpctl, gsettings, xdg-user-dir 모두 PATH로 찾고 없으면 그 기능만 빠진다 |

## 세션 통합 — nixos-config 쪽

레포의 `nixosModules.default`(`nix/module.nix`)가 공통 부분을 맡는다(2026-10-13, 기기에서
켜 본 적은 없다): `programs.subline.enable`이 패키지와 xwayland-satellite, 세션 엔트리
(`services.displayManager.sessionPackages`), 포털(`xdg.portal.config.subline`: gtk + gnome-keyring),
polkit 에이전트(mate-polkit 사용자 유닛, `XDG_CURRENT_DESKTOP=subline`일 때만), dconf를,
`greeter`가 greetd 로그인 화면을, `uwsm`이 uwsm 세션 엔트리(`programs.uwsm.waylandCompositors.subline`)를
켠다. `nixos-config`의 `modules/nixos/subline/`은 이 모듈을 가져오고 하이프랜드 모듈과 같은
틀로 나머지를 둔다 \[잠정\]:

- uwsm을 쓰면 하이프랜드와 같은 `wayland-wm@subline….service` 이름이 생기고, DMS 유닛의
  `wantedBy`에 그 이름을 더하면 셸이 같이 뜬다 — 왜 target이 아니라 service에 거는지는
  하이프랜드 모듈 주석에 있다(ordering cycle).
- 환경 변수는 하나만 남겼다: uwsm이 띄우면 subline이 알아보고 `uwsm finalize`만 부른다.
  그 밖의 세션 매니저면 `--no-session-env`.
- 설정은 니리·하이프랜드처럼 `$HOME`에 시드하고(`rice_sync`), 레포로 되받는 것은
  `apps/rice/save`에 한 줄 더한다. `config.toml` 핫리로드라 이 모양이 맞다.

## DMS를 띄워 본 것 (2026-10-22)

사람이 "다른 그래픽 셸들로 꾸며볼 수 있을지" 궁금해서 mn56의 살아 있는 subline 세션(6da83ed)에
DMS 1.6.1(quickshell 0.3.1)을 `dms run`으로 띄우고, `shell.strip = false`(핫리로드)로 스트립을 잠깐 껐다.
사람의 감상: "dock의 위치 계산이 타일링에 안들어간 것 정도만 빼면 (이건 auto hide를 켜면 되고) 그냥 지금 바로 실사용해도 문제가 없어보여",
"subline의 graphic shell의 경쟁력이 생각보다 매우 높다.. DMS도 더 꾸밀 수 있는 물건이지만, subline의 디자인이 더 좋은데".

| 무엇 | 본 것 |
| --- | --- |
| 바 | 스트립을 켠 채면 스트립 밑에 매달리고, 끄면 맨 위로 올라가며 창이 그만큼 비켜 선다 |
| 독 | 늘 떠 있고 창 자리에서 빠지지 않는다. DMS 독이 배타 영역을 청하지 않는 것으로 보이나 확인하지 않았다. DMS의 자동 숨기기로 피한다 |
| 컴포지터 알아보기 | `Unrecognized Wayland socket owner: subline-6da83ed` → `No compositor detected`. Hyprland·i3/sway IPC가 없어 워크스페이스 위젯이 숨는다 |
| 블러 | DMS의 블러는 screencopy가 아니라 `ext-background-effect-v1`을 찾는다. 없어서 꺼진다 |
| 알림 | subline이 이름을 갖고 있어 DMS는 등록하지 못하고, 놓이면 다시 시도한다(`notifications.server = false`) |
| 감마 | gamma-control을 잡는다. mn56의 모니터는 LUT가 있어 subline의 야간 조명과 둘 다 켜면 겹친다 |
| 디스플레이, 클립보드, 트레이 | output-management, data-control, subline의 SNI watcher로 붙는다 |
| polkit | mate-polkit이 이미 있어 DMS의 에이전트는 물러난다 |
| 오버뷰의 배경 | 빈 칸의 `frosted`는 subline의 배경 그림(`background.image`)을 흐린 것인데, 칸 사이로는 DMS의 background 층(다른 그림, 카메라를 따르지 않음)이 보인다. 사람: "타일들 사이로 다른 이미지를 보는 형상이 재밌었어". layer 배경이 있으면 subline의 그림을 쓰지 않는다는 규칙([프로토콜](../design/protocols.md))이 빈 칸의 모양에는 닿지 않는다 |

둘이 같은 것을 맡는 곳은 하나만 켠다: 야간 조명, 유휴와 잠금(DMS의 idle-notify와 subline의 전원 정책, 이을 때는 `lock.command`), 알림.
워크스페이스를 보이려면 ext-workspace(디스플레이·격자·칸을 group·workspace 두 층에 어떻게 놓을지가 먼저다, \[미결\]의 작은 프로토콜)나,
셸 설정이 `subline msg events`를 읽는 길이 있다.

셸을 컴포지터 밖으로 빼는 것도 함께 따져 봤다. 창 픽셀을 다루는 것(홈, 오버뷰, 리본, PiP, 회전)과 손가락을 1:1로 따르는 것은
프로세스 경계를 넘으면 한 프레임 늦고 창 텍스처를 볼 수 없어 컴포지터에 남아야 하고, 설정 앱도 컴포지터·셸과 함께 묶여 있다.
사람: "DMS 붙여보는 건 좋은데, 이걸 위해 다른 걸 포기할 생각까지는 없어". 그래서 셸은 안에 두고, 바깥 셸은 지금의 layer-shell과 셸 구성으로 열어 둔 문이면 충분하다 \[잠정\].
바깥 셸에서 가져올 만한 것: 벽지에서 뽑은 색으로 GTK·Qt·터미널을 함께 맞추기(matugen), 플러그인, 날씨.

## 순서 \[잠정\]

1. ~~**layer-shell.**~~ 이게 들어와야 DMS가 뜨고, 그때부터 하이프랜드 옆 셋째 세션으로
   놓고 매일 비교할 수 있다. 패키징은 그 뒤에 — 그 전까지는 GNOME 안 winit 중첩이
   더 빠르다. (했다, 2026-10-13)
2. ~~screencopy.~~ 스크린샷과 DMS 벽지 블러. (했다)
3. ~~input-method-v2(fcitx5)~~. 했다(2026-10-13).
4. ~~session-lock, xdg-decoration, 나머지 작은 것들.~~ (했다, 2026-10-13)
5. ~~화면 셰이더 패스~~ — 켜는 사람만 쓰는 선택으로 넣었다(2026-10-13) \[잠정\].
   `nixos-config`의 `apps/rice/chain`이 만드는 합성 셰이더가 쓰는 유니폼(`tex` ·
   `screen_size` · `time` · `pointer_*`)을 모두 준다.

포커스 모델 결정은 1번과 같이 한다 — layer-shell이 들어오면 바 위에서도 포인터
포커스가 갈리기 시작한다.
