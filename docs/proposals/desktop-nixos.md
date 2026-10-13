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
| 한글 | fcitx5 | **input-method-v2** (+ text-input-v3는 있음) |
| 스크린샷·화면 공유 | hyprshot(grim/slurp), 포털 | **screencopy** 또는 image-copy-capture, dmabuf export |
| 키보드로 마우스 | keyd + `pointerd`(uinput 포인터) | libinput 경로라 그대로 됨. 다만 virtual-pointer를 쓰는 도구(wlrctl 류)는 없음 |
| 두 모니터 | DP-1 + HDMI-A-1, 배율·회전 다름 | 있음(P-A~P-D). 데스크톱 GPU에서는 시험 안 됨 |
| 세션 | greetd(tuigreet) → uwsm → systemd user 유닛 | 세션 엔트리와 환경 전달 방식이 다름(아래) |
| 라이싱 | `apps/rice/*` 가 설정 파일을 라이브로 고침 | `config.toml` 핫리로드가 있어 맞음. 배치 전환은 리본 하나라 해당 없음 |

## 격차 — 큰 순서대로

| 빠진 것 | 깨지는 것 | 메모 |
| --- | --- | --- |
| layer-shell | DMS 전부. 바가 안 뜨면 세션 자체가 성립 안 함 | Smithay에 `wlr_layer_shell` 핸들러가 있어 구현 비용은 프로토콜 중 가장 낮다. 리본 레이아웃이 exclusive zone을 빼고 계산해야 한다 |
| 화면 셰이더 훅 | 하이프랜드를 두는 이유 | 지금 커스텀 셰이더는 회전 애니메이션용 하나(`turn.rs`). GLES 렌더러 끝에 오프스크린 → 전체 화면 패스를 끼우면 된다. 유니폼 규약(`tex` `time` `screen_size` `pointer_position`)을 하이프랜드와 맞추면 `nixos-config`의 셰이더 열 몇 장이 그대로 돈다. **subline에 넣을지, 그 기능을 버릴지는 \[미결\]** |
| input-method-v2 | fcitx5. 로드맵 "외부 입력기"가 이것 | 데스크톱에서는 OSK가 없으니 필수. Smithay 보강이 필요하다고 로드맵에 적혀 있다 |
| screencopy / dmabuf export | 스크린샷, 화면 공유, DMS 벽지 블러 | 내부 `subline msg screenshot`은 있음(`screenshot.rs`). 포털 설정에 "아직 없다"고 적어 둔 상태(`tools/session/subline-portals.conf`) |
| session-lock | 잠금 | `open-questions.md`에 미결. greetd 그리터는 자체 구현이라 잠금만 비어 있다 |
| xdg-decoration | 모든 창이 CSD. GTK·Qt·Chromium은 제목줄을 스스로 그린다 | 타일링에서는 SSD 선호를 내려 줘야 틀이 사라진다 |
| cursor-shape, idle-notify, data-control, presentation-time, relative-pointer, pointer-constraints 전역 | 커서 모양 불일치, 유휴 감지, 클립보드 관리자, 게임·원격 데스크톱 | 각각 작다. pointer-constraints는 핸들러만 있고 전역이 없다(`protocols/seat.rs`) |

있는 것: xdg-shell, xdg-activation, fractional-scale, viewporter, idle-inhibit,
wlr-output-management, linux-dmabuf(import), text-input-v3, XWayland(xwayland-satellite가
PATH에 있을 때).

## 포커스 모델 — 하이프랜드에서 배운 것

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

## NixOS 패키징

`flake.nix`·`default.nix`·`shell.nix`가 없다. 추가할 것 \[잠정\]:

- `rustPlatform.buildRustPackage`. Smithay가 git 의존(개인 포크 `subline` 브랜치)이라
  `cargoLock.outputHashes`에 그 리비전의 해시가 들어가야 하고, 포크를 올릴 때마다 같이
  바뀐다. `cargo vendor`를 쓰는 쪽이 갱신이 덜 아프다.
- 컴포지터만 따로 빌드한다(`cargo build -p subline`). 워크스페이스 통째로 빌드하면
  `voice`가 bindgen(libclang)과 `QNN_SDK_ROOT`를 끌고 온다 — 데스크톱에는 NPU가 없다.
- 시스템 라이브러리: libinput, mesa(gbm·EGL·GLES), libseat, udev, libxkbcommon, wayland,
  libdrm, pixman, libdisplay-info. 설정 앱은 GTK4·libadwaita. `pkg-config`와 `wrapGAppsHook4`.
- 러스트 1.95 edition 2024라 nixpkgs의 안정 러스트가 따라와 있어야 한다. 아니면
  rust-overlay/fenix.
- CI가 없다. nix 빌드를 flake check로 두면 그게 첫 CI가 된다.

## 배포판 전제 — 파일별

NixOS에는 `/usr`가 없고 서비스는 systemd 유닛으로 선언한다. 지금 코드가 Debian을
가정한 자리와 고칠 방향:

| 자리 | 지금 | 방향 |
| --- | --- | --- |
| `greeter.rs:124` | `/usr/share/wayland-sessions` | `$XDG_DATA_DIRS`의 각 항목 + `wayland-sessions`. NixOS는 `/run/current-system/sw/share/wayland-sessions` |
| `greeter.rs:110` | `/etc/passwd` 직접 읽기 | NixOS에도 있지만 `getpwent`(nix `users` 크레이트)가 맞다 |
| `icons.rs:210` | `/usr/share/pixmaps` | `$XDG_DATA_DIRS/pixmaps` |
| `settings/src/datetime.rs:271` | `/usr/share/zoneinfo` | `$TZDIR` 우선, 없으면 `/etc/zoneinfo`(NixOS)·`/usr/share/zoneinfo` 순 |
| `desktop.rs:54`, `sound.rs:13` | `XDG_DATA_DIRS` 없을 때 `/usr/local/share:/usr/share` | 그대로 둬도 된다. NixOS 세션은 변수가 있다 |
| `main.rs:152-162` | `dbus-update-activation-environment --systemd`, `systemctl --user stop xdg-desktop-portal*`, `start xdg-desktop-autostart.target` | 세션 매니저(uwsm)가 하는 일과 겹친다. 플래그로 끌 수 있게 하거나, 세션 스크립트로 옮긴다 |
| `action.rs:146` | 기본 터미널 `x-terminal-emulator` | Debian alternatives 전용. `$TERMINAL` → `xdg-terminal-exec` → 후보 목록 순 |
| `tools/session/install.sh` | `/usr/local/bin`, `/etc/greetd`, GDM 전환 | NixOS에서는 모듈이 한다. 스크립트는 Debian용으로 남기고 모듈을 따로 둔다 |
| `AGENTS.md`의 세션 의존 | mate-polkit 자동 시작, `/etc/xdg/xdg-desktop-portal/subline-portals.conf`, `/usr/local/bin/xwayland-satellite` | nixpkgs에 셋 다 있다(`mate.mate-polkit`, `xdg-desktop-portal` 모듈의 `config`, `xwayland-satellite`). 경로를 박지 않고 PATH와 XDG 규칙으로 찾는다 |

## 세션 통합 — nixos-config 쪽

하이프랜드 모듈(`modules/nixos/hyprland/default.nix`)과 같은 틀로 `modules/nixos/subline/`을
둔다 \[잠정\]:

- 세션 엔트리는 패키지가 `share/wayland-sessions/subline.desktop`을 들고 나오게 한다.
  greetd(tuigreet)가 그걸 읽는다. uwsm을 쓰면 하이프랜드와 같은 `wayland-wm@subline.desktop.service`
  이름이 생기고, DMS 유닛의 `wantedBy`에 그 이름을 더하면 셸이 같이 뜬다 — 왜 target이
  아니라 service에 거는지는 하이프랜드 모듈 주석에 있다(ordering cycle).
- 환경 변수는 하이프랜드와 같은 사정이다: 컴포지터가 띄우는 자식과 systemd 유닛(DMS)이
  보는 환경이 다르다. `main.rs`가 직접 `dbus-update-activation-environment`를 부르는
  것과 uwsm이 하는 것 중 하나만 남긴다.
- 설정은 니리·하이프랜드처럼 `$HOME`에 시드하고(`rice_sync`), 레포로 되받는 것은
  `apps/rice/save`에 한 줄 더한다. `config.toml` 핫리로드라 이 모양이 맞다.
- 포털: `xdg.portal` 모듈의 `config.subline`에 지금 `subline-portals.conf` 내용을 옮긴다.

## 순서 \[잠정\]

1. **layer-shell.** 이게 들어와야 DMS가 뜨고, 그때부터 하이프랜드 옆 셋째 세션으로
   놓고 매일 비교할 수 있다. 패키징은 그 뒤에 — 그 전까지는 GNOME 안 winit 중첩이
   더 빠르다.
2. screencopy. 스크린샷과 DMS 벽지 블러.
3. input-method-v2(fcitx5). 로드맵 항목을 앞당긴다.
4. session-lock, xdg-decoration, 나머지 작은 것들.
5. 화면 셰이더 패스 — 별도 트랙. 넣기로 하면 `nixos-config`의 `apps/rice/chain`이 만드는
   합성 셰이더를 그대로 받을 수 있게 유니폼 규약을 맞춘다.

포커스 모델 결정은 1번과 같이 한다 — layer-shell이 들어오면 바 위에서도 포인터
포커스가 갈리기 시작한다.
