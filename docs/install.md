# 다른 기기에 설치

[← 설계 문서](design.md) · [구현 계획](design/implementation.md)

subline은 Y705 태블릿에서 만들지만 사람의 다른 리눅스 기기에서도 돈다. 패널·터치·경로를
박지 않고, 배포판에 따라 설치하는 길이 둘이다. 어느 쪽이든 짓는 것은 컴포지터(`subline`)와
설정 앱(`subline-settings`)뿐이다. 실기기 검사 도구(`crates/check`)는 깔지 않는다.

설치와 업데이트는 어디서나 `tools/session/install.sh`다. 스크립트가 `/etc/os-release`의 `ID`·`ID_LIKE`로
배포판을 알아보고 그 배포판의 파일(`install-debian.sh`, `install-nixos.sh`)을 따른다. 둘 다 끝에 살아 있는
세션을 새 바이너리로 [제자리에서 다시 시작](testing.md#제자리-다시-시작)한다. 다른 배포판이면 아무것도 하지 않고 멈춘다.
`install.sh --help`가 그 기기의 명령을 보여 준다. 끝 상태 3은 깔았지만 다 들지 않았다는 뜻이다(세션이 아직 옛 빌드,
NixOS면 일부 유닛이 뜨지 않았다).

| | 소스를 가져오기 | 설치·업데이트 | 되돌리기 |
| --- | --- | --- | --- |
| Debian | 클론에서 `git pull` | 클론의 `install.sh`(짓고 깐다) | `install.sh rollback`(바꾸기 전의 빌드) |
| NixOS | 시스템 flake에서 `nix flake update subline` | 그 lock이 고정한 소스의 `install.sh --flake <dir>`(`nixos-rebuild switch`) | `install.sh rollback`(지난 시스템 세대 전체. lock은 그대로라 다음 전환이 다시 올린다) |

## Debian·Ubuntu — `install-debian.sh`

```sh
tools/session/install.sh            # 짓고 깔거나 바꾸고, 살아 있는 세션을 제자리에서 다시 시작(잠긴 세션은 잠긴 채)
tools/session/install.sh enable     # 다음 부팅부터 지금의 로그인 관리자 대신 greetd (disable로 되돌림)
```

처음 설치와 업데이트가 같은 명령이다. 자기 사용자로 돌리면 `cargo build --release -p subline -p subline-settings`를
하고 필요한 것만 sudo로 깐다(root로 돌리면 거절한다). `--no-build`는 마지막 release 빌드를 그대로, `--no-restart`는
다음 로그인부터. 바뀐 파일만 바꾸고, 세션은 그것이 도는 바이너리가 바뀌었을 때만 다시 시작한다. 끝에 지은 커밋과 빌드 시각을 찍는다.

`/usr/local/bin`에 바이너리와 `subline-session`, `/usr/share/wayland-sessions/subline.desktop`,
`/etc/xdg/xdg-desktop-portal/subline-portals.conf`, `/etc/pam.d/subline`,
`/etc/udev/rules.d/71-subline-touchpad.rules`([터치패드를 읽을 권한](#터치패드를-읽을-권한)) 등을 둔다. `/etc/greetd/config.toml`은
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
xdg-desktop-portal-gtk, 있으면 xwayland-satellite(X11 앱), wf-recorder(화면 녹화, `sudo apt install wf-recorder`), iio-sensor-proxy(자동 회전),
xdg-desktop-portal-wlr 0.8 이상(스크린샷·화면 공유 포털, [포털](design/portal.md)): Debian 13의 것은 0.7.1이라
`tools/session/xdpw.sh`가 소스에서 지어 `/usr/local`에 둔다. 고르기 설정(`/etc/xdg/xdg-desktop-portal-wlr/subline`)은 `install.sh`가 둔다.
greetd나 cargo가 없으면 설치는 시작하지 않고, 나머지는 빠진 것을 한 줄로 알린다.

## NixOS — flake

레포의 `flake.nix`가 패키지(`packages.<system>.subline`), 오버레이, NixOS 모듈, 개발 셸을 낸다.
x86_64-linux와 aarch64-linux. nixos-unstable을 따른다(rust 1.95, edition 2024).

```nix
# flake.nix의 inputs (비공개 레포라 git이 받는다: gh auth git-credential, 또는 git+ssh://git@github.com/…)
subline = { url = "git+https://github.com/joonhoekim/subline"; inputs.nixpkgs.follows = "nixpkgs"; };

# 시스템 설정
imports = [ inputs.subline.nixosModules.default ];
programs.subline = {
  enable = true;     # 세션 엔트리, 포털(gtk + gnome-keyring + wlr과 subline의 고르기), polkit 에이전트 유닛, xwayland-satellite, wf-recorder
  greeter = true;    # greetd의 로그인 화면을 subline으로 (tuigreet 등을 쓰면 끈다)
  uwsm = false;      # uwsm으로 띄우는 둘째 세션 엔트리(subline-uwsm)
};
```

태블릿(aarch64)에서 지어 보고(`sudo nix build`, 사용자가 `nix-users`에 없다) headless로 띄워
보았고, 모듈은 최소 시스템으로 평가해 보았다(2026-10-13). 2026-10-20부터 NixOS 데스크톱(x86_64,
모니터 둘)에서 날마다 쓰는 세션이다.

- 처음: 위의 입력과 모듈을 시스템 flake에 넣고 `nix flake lock`한 뒤, 아래 업데이트와 같은 명령으로 깐다.
- 업데이트: 시스템 flake에서 `nix flake update subline`을 하고, 그 lock이 고정한 소스의 스크립트를 부른다.
  스크립트와 깔리는 빌드가 같은 커밋이 된다.
  ```sh
  src=$(nix eval --impure --raw --expr '(builtins.getFlake "/path/to/flake").inputs.subline.outPath')
  sh "$src/tools/session/install.sh" --flake /path/to/flake   # nixos-rebuild switch --sudo, 세션을 제자리에서 다시 시작
  ```
  빌드는 사용자로, 활성화만 sudo로 한다(비공개 입력을 사용자의 자격 증명으로 받는다). `--` 뒤는 `nixos-rebuild`로 간다.
- 작업 트리로 짓기: lock은 두고 그 트리의 스크립트를 부른다(스크립트와 빌드가 같은 트리).
  `sh ~/git/subline/tools/session/install.sh --flake DIR -- --override-input subline git+file://$HOME/git/subline`.
  `git+file`은 git이 추적하는 파일만(고친 것은 커밋하지 않아도) 가져간다. 새 파일은 `git add -N`해야 들어간다.
  `path:`는 `target/`까지 store로 복사하므로 쓰지 않는다. 클론에서 `--override-input` 없이 부르면 lock의 커밋을 깐다고 알린다.
- `rollback`은 `nixos-rebuild switch --rollback`이라 subline만이 아니라 시스템 세대 전체가 돌아간다. lock은 그대로라
  다음 전환이 새 subline을 다시 깐다. 머무르려면 시스템 flake에서 lock 변경을 되돌린다. 로그인 화면, 로그인 관리자,
  지우기는 모듈의 옵션이다(`greeter`, `enable`, `uninstall`은 바꿀 옵션을 알려 주고 멈춘다).
- 전환은 greetd를 다시 시작하지 않아 greetd는 시작할 때의 명령을 쥔다. 그래서 `greeter`의 명령은 이 빌드가 아니라 지금
  시스템의 경로(`/run/current-system/sw/bin/subline`, 세션 목록은 `/etc/subline/greeter`)를 쓴다. 로그아웃하면 다음
  로그인 화면과 세션이 새 빌드다. 이 경로로 바뀌기 전의 greetd는 한 번은 세션을 끝내고 `systemctl restart greetd`하거나 재부팅해야 한다.
- `greeter`는 greetd의 텍스트 greeter 설정(`useTextGreeter`)을 끄고, greeter 사용자의 홈을 `/var/lib/greeter`로
  둔다(마지막 사용자와 세션, 디스플레이 배치를 거기 남긴다. nixpkgs의 기본 `/var/empty`에서는 조용히 실패한다).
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
- 원격 접속은 [wayvnc](https://github.com/any1/wayvnc)(VNC)를 세션 안에서 띄운다: subline이 그에 필요한 화면 복사, 가상 포인터, 가상 키보드, 클립보드를 내놓는다. subline은 wayvnc를 깔지도 띄우지도 않는다. 인증과 암호화는 wayvnc의 설정이다([원격 접속](design/remote.md)).
- 바깥 도구는 PATH에서 찾고 없으면 그 기능만 빠진다: xwayland-satellite(X11 앱), wf-recorder(화면 녹화, 없으면 캡처 모드에 사진만),
  iio-sensor-proxy(자동 회전, D-Bus로 화면이 켜져 있고 잠금이 아닐 때만 가속도계를 잡는다), pw-play(소리), wpctl(음량), gsettings(앱 강조색).
- 화상 키보드의 키 소리는 실행할 때 `libpulse-simple.so.0`(Debian `libpulse0`)을 열어 소리 서버(PipeWire면 pipewire-pulse)의 소켓에 붙는다. 없으면 키 소리만 빠진다.

## 터치패드를 읽을 권한

`touchpad.edge_continue`(가장자리에서 스크롤 잇기)는 터치패드의 이벤트 노드를 직접 읽는다([입력](design/input.md)). 권한은 udev의 `uaccess`로 준다(사람 결정): `71-subline-touchpad.rules`가 자리에 앉은 사용자에게 터치패드만(키보드는 아니다) 읽게 한다. NixOS 모듈이 그 규칙을 깔고(`nixos-rebuild switch` 뒤 커버를 다시 붙이거나 다시 시작해야 이미 붙어 있던 터치패드에 걸린다), Debian에서는 `tools/session/install.sh`가 `/etc/udev/rules.d/`에 깔고 규칙이 새로 놓이거나 바뀌었을 때 udev에 규칙을 다시 읽히고 터치패드만 다시 훑게 한다(`udevadm trigger`, `ID_INPUT_TOUCHPAD=1`). `uninstall`은 규칙을 지우고 같은 것을 해 권한을 거둔다. 읽을 수 있는지는 설정을 켠 뒤 `subline msg inputs`의 `contacts`로 본다. `tools/dev/swap.sh`는 바이너리만 바꾸므로 규칙이 아직 없으면 `contacts`가 false다.
