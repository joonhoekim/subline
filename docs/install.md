# 다른 기기에 설치

[← 설계 문서](design.md) · [구현 계획](design/implementation.md)

subline은 Y705 태블릿에서 만들지만 사람의 다른 리눅스 기기에서도 돈다. 패널·터치·경로를
박지 않고, 배포판에 따라 설치하는 길이 둘이다. 어느 쪽이든 짓는 것은 컴포지터(`subline`)와
설정 앱(`subline-settings`)뿐이다. `crates/voice`는 libclang과 Qualcomm SDK를 끌고 오고
태블릿의 NPU에서만 쓰므로 워크스페이스 전체를 짓지 않는다.

## Debian·Ubuntu — `tools/session/install.sh`

```sh
tools/session/install.sh            # 짓고 깔거나 바꾸고, 살아 있는 세션을 제자리에서 다시 시작(잠긴 세션은 잠긴 채)
tools/session/install.sh enable     # 다음 부팅부터 지금의 로그인 관리자 대신 greetd (disable로 되돌림)
```

처음 설치와 업데이트가 같은 명령이다. 자기 사용자로 돌리면 `cargo build --release -p subline -p subline-settings`를
하고 필요한 것만 sudo로 깐다(root로 돌리면 거절한다). `--no-build`는 마지막 release 빌드를 그대로, `--no-restart`는
다음 로그인부터. 바뀐 파일만 바꾸고, 세션은 그것이 도는 바이너리가 바뀌었을 때만 다시 시작한다. 끝에 지은 커밋과 빌드 시각을 찍는다.

`/usr/local/bin`에 바이너리와 `subline-session`, `/usr/share/wayland-sessions/subline.desktop`,
`/etc/xdg/xdg-desktop-portal/subline-portals.conf`, `/etc/pam.d/subline` 등을 둔다. `/etc/greetd/config.toml`은
처음 설치할 때만 쓴다(subline이 로그인 화면, greetd의 원래 것은 `config.toml.dist`). 그 뒤로는 손으로 고쳐도(`[initial_session]` 등)
업데이트가 건드리지 않는다. 레포의 `greetd.toml`이 바뀌었으면 `install.sh greeter subline`으로 받는다.

| 할 일 | 명령 |
| --- | --- |
| 방금 업데이트 전으로 | `install.sh rollback`(업데이트가 바뀐 빌드를 `*.prev`로 남긴다. 세션도 다시 시작한다. 앞으로 가려면 `install.sh --no-build`) |
| 로그인 화면 바꾸기 | `install.sh greeter tuigreet`, `install.sh greeter subline`(손으로 고친 설정은 `config.toml.bak.<시각>`) |
| 지우기 | `install.sh uninstall`: 깐 파일, greeter의 PipeWire mask, `/var/lib/subline`을 지우고, greetd 설정을 되돌리고(고친 것은 `.bak.<시각>`), `enable` 전의 로그인 관리자(기록이 없으면 GDM)로 부팅하게 한다. greetd 패키지와 `~/.config/subline`, `~/.local/state/subline`은 남긴다 |
| 스크립트 시험 | `tools/session/install-selftest.sh`: mount·PID namespace의 overlay 위에서 새 기기부터 위 흐름을 모두 돌린다. 기기의 파일과 세션은 그대로다 |

짓는 데 필요한 것: Rust 1.95 이상(rustup)과 `sudo apt install pkg-config libinput-dev libgbm-dev libegl-dev libdrm-dev libxkbcommon-dev libpixman-1-dev libseat-dev libudev-dev libwayland-dev libgtk-4-dev libadwaita-1-dev`(`nix/package.nix`의 `buildInputs`와 같은 목록).

따로 설치할 것: greetd, mate-polkit(XDG 자동 시작으로 뜬다. subline이 시작하는 `subline-session.target`이 그것을 끌어온다),
xdg-desktop-portal-gtk, 있으면 xwayland-satellite(X11 앱), iio-sensor-proxy(자동 회전),
xdg-desktop-portal-wlr 0.8 이상(스크린샷·화면 공유 포털, [포털](design/portal.md)): Debian 13의 것은 0.7.1이라
`tools/session/xdpw.sh`가 소스에서 지어 `/usr/local`에 둔다. 고르기 설정(`/etc/xdg/xdg-desktop-portal-wlr/subline`)은 `install.sh`가 둔다.
greetd나 cargo가 없으면 설치는 시작하지 않고, 나머지는 빠진 것을 한 줄로 알린다.

## NixOS — flake

레포의 `flake.nix`가 패키지(`packages.<system>.subline`), 오버레이, NixOS 모듈, 개발 셸을 낸다.
x86_64-linux와 aarch64-linux. nixos-unstable을 따른다(rust 1.95, edition 2024).

```nix
# flake.nix의 inputs
subline.url = "github:joonhoekim/subline";   # 비공개 레포: git+ssh://git@github.com/joonhoekim/subline

# 시스템 설정
imports = [ inputs.subline.nixosModules.default ];
programs.subline = {
  enable = true;     # 세션 엔트리, 포털(gtk + gnome-keyring + wlr과 subline의 고르기), polkit 에이전트 유닛, xwayland-satellite
  greeter = true;    # greetd의 로그인 화면을 subline으로 (tuigreet 등을 쓰면 끈다)
  uwsm = false;      # uwsm으로 띄우는 둘째 세션 엔트리(subline-uwsm)
};
```

태블릿(aarch64)에서 지어 보고(`sudo nix build`, 사용자가 `nix-users`에 없다) headless로 띄워
보았고, 모듈은 최소 시스템으로 평가해 보았다(2026-10-13). 2026-10-20부터 NixOS 데스크톱(x86_64,
모니터 둘)에서 날마다 쓰는 세션이다.

- 시스템을 다시 지어 전환해도 도는 greetd는 다시 시작되지 않는다(옛 설정과 옛 로그인 화면을 쥔다). 새 subline으로 들어가려면 세션을 끝내고 `systemctl restart greetd`하거나 재부팅한다. 다시 로그인만 하면 옛 store 경로가 뜬다.
- 세션 엔트리는 패키지의 `share/wayland-sessions/subline.desktop`이다. tuigreet 같은 다른 로그인
  화면도 그것을 읽는다.
- uwsm으로 띄우면 subline이 알아보고 환경 넘기기를 `uwsm finalize`에 맡긴다. 다른 세션
  매니저가 이미 다 했다면 `subline --drm --no-session-env`([디스플레이](design/display.md)의 세션 통합).
- Smithay가 git 의존(포크의 `subline` 브랜치)이라 `nix/package.nix`의 `outputHashes`에 그
  리비전의 해시가 있다. `Cargo.lock`의 Smithay 리비전을 올리면 해시도 바꿔야 한다:
  `nix flake prefetch "git+https://github.com/joonhoekim/smithay.git?rev=<리비전>"`의 `hash`를
  넣거나, `lib.fakeHash`로 바꿔 지어 보고 nix가 알려 주는 값을 넣는다.
- `nix flake check`가 패키지를 짓고 순수 크레이트(config, ipc, gesture, osk-layout, hangul,
  sysinfo)의 시험을 돈다. 컴포지터의 headless 시험은 D-Bus 데몬과 소켓이 필요해 nix
  빌드에서는 돌리지 않는다.
- `nix develop`은 같은 라이브러리와 `LD_LIBRARY_PATH`(EGL, wayland, xkbcommon)를 갖춘 셸이다.
  그 안에서 `cargo build -p subline -p subline-settings`.

## 어디서든 같은 것

- 데이터는 XDG 규칙으로 찾는다: 앱·아이콘·소리·세션 목록은 `$XDG_DATA_DIRS`, 사용자 목록은
  NSS, 시간대는 `$TZDIR`.
- 터미널은 `$TERMINAL` → `xdg-terminal-exec` → 설치된 알려진 터미널([키](design/keys.md)).
- 달력 탭의 일정은 `$XDG_DATA_HOME/calendars`(없으면 `~/.local/share/calendars`)의 vdir에서 읽기만 한다: 디렉터리 하나가 달력 하나, `*.ics`가 일정이다. Google·CalDAV 달력은 [vdirsyncer](https://github.com/pimutils/vdirsyncer)로 그리로 동기화한다(`[storage]`의 `type = "filesystem"`, `path = "~/.local/share/calendars/"`, `fileext = ".ics"`, 이름과 색은 `metasync = ["color", "displayname"]`). khal도 같은 배치를 쓴다. subline은 vdirsyncer에 기대지 않고, 디렉터리가 없으면 일정 없는 달력이다.
- 바깥 도구는 PATH에서 찾고 없으면 그 기능만 빠진다: xwayland-satellite(X11 앱),
  iio-sensor-proxy(자동 회전, D-Bus로 화면이 켜져 있고 잠금이 아닐 때만 가속도계를 잡는다), pw-play(소리), wpctl(음량), gsettings(앱 강조색).
