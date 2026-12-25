# 설치

[← 설계](design.md)

subline은 패널, 터치, 경로를 박지 않으므로 다른 리눅스 기기에서도 돈다. 배포판에 따라 설치하는 방법이 둘이고, 어느 쪽이든 빌드하는 것은 컴포지터(`subline`), 설정 앱(`subline-settings`), 일본어와 중국어의 변환을 맡는 프로그램(`subline-ime`)이다. 변환 엔진(mozc, librime)은 배포판의 패키지를 쓴다.

설치와 업데이트는 어디서나 `tools/session/install.sh`다. 스크립트가 `/etc/os-release`로 배포판을 알아보고 그 배포판의 파일(`install-debian.sh`, `install-nixos.sh`)을 따른다. 다른 배포판이면 아무것도 하지 않고 멈춘다.

- 둘 다 끝에 살아 있는 세션을 새 바이너리로 [제자리에서 다시 시작](design/ipc.md)한다.
- `install.sh --help`가 그 기기의 명령을 보인다.
- 끝 상태 3은 깔았지만 다 적용되지 않았다는 뜻이다(세션이 아직 옛 빌드, NixOS면 일부 유닛이 뜨지 않았다).

| | 소스를 가져오기 | 설치·업데이트 | 되돌리기 |
| --- | --- | --- | --- |
| Debian | 클론에서 `git pull` | 클론의 `install.sh`(빌드하고 설치한다) | `install.sh rollback`(바꾸기 전의 빌드) |
| NixOS | 시스템 flake에서 `nix flake update subline` | 그 lock이 고정한 소스의 `install.sh --flake <dir>`(`nixos-rebuild switch`) | `install.sh rollback`(지난 시스템 세대 전체) |

## Debian·Ubuntu

```sh
tools/session/install.sh            # 빌드하고 설치하거나 바꾸고, 살아 있는 세션을 제자리에서 다시 시작
tools/session/install.sh enable     # 다음 부팅부터 지금의 로그인 관리자 대신 greetd (disable로 되돌림)
```

**설치와 업데이트**

- 처음 설치와 업데이트가 같은 명령이다. 자기 사용자로 돌리면 `cargo build --release -p subline -p subline-settings -p subline-ime`를 하고 필요한 것만 sudo로 깐다. root로 돌리면 거절한다.
- `--no-build`는 마지막 release 빌드를 그대로, `--no-restart`는 다음 로그인부터 쓴다.
- 바뀐 파일만 바꾸고, 세션은 그것이 도는 바이너리가 바뀌었을 때만 다시 시작한다. 잠긴 세션은 잠긴 채 뜬다.
- `/usr/local/bin`에 바이너리와 `subline-session`, 그 밖에 세션 엔트리, 포털 설정, PAM, udev 규칙([터치패드를 읽을 권한](#터치패드를-읽을-권한))을 둔다. `/usr/local/share/subline/ime`에는 [변환 엔진](#일본어와-중국어)을 가리키는 심볼릭 링크를 둔다.
- `/etc/greetd/config.toml`은 처음 설치할 때만 쓴다(subline이 로그인 화면, greetd의 원래 것은 `config.toml.dist`). 그 뒤로는 손으로 고쳐도 업데이트가 건드리지 않는다. 레포의 `greetd.toml`이 바뀌었으면 `install.sh greeter subline`으로 받는다.

| 할 일 | 명령 |
| --- | --- |
| 방금 업데이트 전으로 | `install.sh rollback`: 업데이트가 남긴 `*.prev` 빌드로 바꾸고 세션도 다시 시작한다. 앞으로 가려면 `install.sh --no-build` |
| 로그인 화면 바꾸기 | `install.sh greeter tuigreet`, `install.sh greeter subline`. 손으로 고친 설정은 `config.toml.bak.<시각>`으로 남는다 |
| 지우기 | `install.sh uninstall`: 깐 파일과 `/var/lib/subline`을 지우고, greetd 설정을 되돌리고, `enable` 전의 로그인 관리자(기록이 없으면 GDM)로 부팅하게 한다. greetd 패키지와 `~/.config/subline`, `~/.local/state/subline`은 남긴다 |
| 스크립트 시험 | `tools/session/install-selftest.sh`: 격리한 overlay 위에서 새 기기부터 위 흐름을 모두 돌린다. 기기의 파일과 세션은 그대로다 |

**빌드에 필요한 것**

Rust 1.95 이상(rustup)과:

```sh
sudo apt install pkg-config libinput-dev libgbm-dev libegl-dev libdrm-dev libxkbcommon-dev \
    libpixman-1-dev libseat-dev libudev-dev libwayland-dev libgtk-4-dev libadwaita-1-dev
```

`nix/package.nix`의 `buildInputs`와 같은 목록이다.

**세션이 기대는 것**

NixOS 모듈은 아래 것을 선언하지만 Debian에는 그런 자리가 없어 따로 깐다. 다른 패키지(GNOME 같은)가 끌고 온 것으로 깔려 있으면, 그 패키지를 지울 때 함께 지워지지 않게 직접 설치로 표시해 둔다(`apt-mark manual`).

| 패키지 | 쓰는 곳 |
| --- | --- |
| `greetd` | 로그인 화면(subline 자신이 greeter다). 없으면 설치를 시작하지 않는다 |
| `tuigreet` | subline 로그인 화면이 뜨지 않을 때 되돌릴 greeter |
| `polkitd`, `mate-polkit` | 권한 묻기. mate-polkit은 XDG 자동 시작으로 뜬다(subline이 시작하는 `subline-session.target`이 끌어온다) |
| `dbus-user-session` | 세션 버스 |
| `network-manager` | Wi-Fi |
| `bluez` | 블루투스 |
| `pipewire`, `pipewire-pulse`, `wireplumber` | 소리. 설정 앱이 `pw-dump`와 `wpctl`을 부른다 |
| `upower`, `power-profiles-daemon` | 배터리, 전원 모드 |
| `rtkit` | 부하 아래에서도 입력과 프레임을 앞세우기. 없으면 보통 우선순위로 돈다 |
| `iio-sensor-proxy` | 자동 회전 |
| `accountsservice` | 사용자 이름과 사진 |
| `cups`, `cups-pk-helper` | 프린터([프린터](design/printers.md)) |
| `xdg-desktop-portal`, `xdg-desktop-portal-gtk` | 앱의 포털. subline의 백엔드와 고르기 설정은 `install.sh`가 둔다 |
| `gnome-keyring` | 비밀 저장소 |
| `xdg-user-dirs` | 스크린샷과 녹화를 저장할 자리 |
| `xdg-utils` | 설정 앱의 링크 열기(`xdg-open`) |
| `xwayland` | X11 앱(xwayland-satellite가 띄운다) |
| `libglib2.0-bin`, `gsettings-desktop-schemas` | GTK 앱에 강조색과 어두운 모양 알리기(`gsettings`) |
| `xkb-data` | 키 배열 목록 |
| `fonts-noto-cjk` | 셸의 한글 |
| `wf-recorder` | 화면 녹화. 없으면 캡처 모드에 사진만 있다 |
| `libpulse0` | 화상 키보드의 키 소리 |

**소스에서 빌드하는 것**

- `xdg-desktop-portal-wlr` 0.8 이상(스크린샷과 화면 공유, [포털](design/portal.md)): Debian 13의 것은 0.7.1이라 창 공유가 없다. `tools/session/xdpw.sh`가 소스에서 빌드해 `/usr/local`에 둔다. apt의 것을 같이 깔면 둘이 생긴다.
- `xwayland-satellite`(X11 앱): Debian 13에 없어 소스에서 빌드해 `/usr/local/bin`에 둔다.

cargo가 없으면 설치를 시작하지 않고, 나머지 빠진 것은 한 줄로 알린다.

### 일본어와 중국어

`subline-ime`가 아래 패키지의 엔진을 실행할 때 연다. 언어마다 따로 깔 수 있고, 엔진이 없는 언어는 고를 수 없다. 패키지를 나중에 깔아도 `install.sh`를 다시 돌릴 필요는 없다.

```sh
sudo apt install mozc-server                                         # 일본어
sudo apt install librime1t64 libopencc-data rime-data-luna-pinyin    # 병음(간체, 번체)
sudo apt install rime-data-bopomofo rime-data-cangjie5               # 주음, 창힐(위의 것에 더해)
```

- 광둥어(jyutping)는 Debian 13과 Ubuntu 24.04에 스키마 패키지가 없어 쓸 수 없다.
- `ibus-mozc`나 `ibus-rime` 같은 입력기는 필요 없다.
- `subline-ime --probe`가 엔진마다 실제로 변환해 보고, 되지 않으면 이유를 JSON으로 보인다.

## NixOS

레포의 `flake.nix`가 패키지(`packages.<system>.subline`), 오버레이, NixOS 모듈, 개발 셸을 낸다. x86_64-linux와 aarch64-linux이고 nixos-unstable을 따른다(rust 1.95, edition 2024).

```nix
# flake.nix의 inputs
subline = { url = "github:joonhoekim/subline"; inputs.nixpkgs.follows = "nixpkgs"; };

# 시스템 설정
imports = [ inputs.subline.nixosModules.default ];
programs.subline = {
  enable = true;     # 세션 엔트리, 포털(gtk + gnome-keyring + wlr과 subline의 고르기), polkit 에이전트, xwayland-satellite, wf-recorder, cups-pk-helper
  greeter = true;    # greetd의 로그인 화면을 subline으로 (tuigreet 등을 쓰면 끈다)
  uwsm = false;      # uwsm으로 띄우는 둘째 세션 엔트리(subline-uwsm)
};
```

패키지에는 일본어와 중국어의 변환 엔진과 사전이 든다. 쓰지 않으면 `programs.subline.package = inputs.subline.packages.<system>.subline.override { withEngines = false; };`로 뺀다. 그러면 그 언어들은 고를 수 없다.

**처음과 업데이트**

- 처음: 위의 입력과 모듈을 시스템 flake에 넣고 `nix flake lock`한 뒤, 업데이트와 같은 명령으로 깐다.
- 업데이트: 시스템 flake에서 `nix flake update subline`을 하고, 그 lock이 고정한 소스의 스크립트를 부른다. 스크립트와 깔리는 빌드가 같은 커밋이 된다.
  ```sh
  src=$(nix eval --impure --raw --expr '(builtins.getFlake "/path/to/flake").inputs.subline.outPath')
  sh "$src/tools/session/install.sh" --flake /path/to/flake   # nixos-rebuild switch --sudo, 세션을 제자리에서 다시 시작
  ```
- 빌드는 사용자로, 활성화만 sudo로 한다. 입력을 받는 git 자격 증명이 사용자의 것이기 때문이다. `--` 뒤는 `nixos-rebuild`로 간다.
- 작업 트리로 빌드하기: lock은 두고 그 트리의 스크립트를 부른다.
  `sh ~/git/subline/tools/session/install.sh --flake DIR -- --override-input subline git+file://$HOME/git/subline`.
  `git+file`은 git이 추적하는 파일만(고친 것은 커밋하지 않아도) 가져간다. 새 파일은 `git add -N`해야 들어간다. `path:`는 `target/`까지 store로 복사하므로 쓰지 않는다.

**되돌리기와 옵션**

- `rollback`은 `nixos-rebuild switch --rollback`이라 시스템 세대 전체가 돌아간다. lock은 그대로라 다음 전환이 새 subline을 다시 깐다. 머무르려면 시스템 flake에서 lock 변경을 되돌린다.
- 로그인 화면, 로그인 관리자, 지우기는 모듈의 옵션이다. `greeter`, `enable`, `uninstall` 명령은 바꿀 옵션을 알려 주고 멈춘다.

**로그인 화면**

- 전환은 greetd를 다시 시작하지 않아 greetd는 시작할 때의 명령을 그대로 쓴다. 그래서 `greeter`의 명령은 이 빌드가 아니라 지금 시스템의 경로(`/run/current-system/sw/bin/subline`)를 쓴다. 로그아웃하면 다음 로그인 화면과 세션이 새 빌드다.
- `greeter`는 greetd의 텍스트 greeter 설정을 끄고, greeter 사용자의 홈을 `/var/lib/greeter`로 둔다. 마지막 사용자와 세션, 디스플레이 배치를 거기 남기는데, nixpkgs의 기본 `/var/empty`에서는 조용히 실패하기 때문이다.
- 세션 엔트리는 패키지의 `share/wayland-sessions/subline.desktop`이다. 다른 로그인 화면도 그것을 읽는다.
- uwsm으로 띄우면 subline이 알아보고 환경 넘기기를 `uwsm finalize`에 맡긴다. 다른 세션 매니저가 이미 다 했다면 `subline --drm --no-session-env`([세션](design/session.md)).

**빌드와 시험**

- Smithay가 git 의존(포크의 `subline` 브랜치, [Smithay 포크](smithay-fork.md))이라 `nix/package.nix`의 `outputHashes`에 그 리비전의 해시가 있다. `Cargo.lock`의 Smithay 리비전을 올리면 해시도 바꿔야 한다: `lib.fakeHash`로 바꿔 빌드해 보고 nix가 알려 주는 값을 넣는다.
- `nix flake check`는 패키지를 빌드하고, 컴포지터·설정 앱·검사 도구를 뺀 모든 크레이트의 시험을 돌린다. 컴포지터의 headless 시험은 D-Bus 데몬과 소켓이 필요하고, 설정 앱은 GTK가 필요해 nix 빌드에서는 돌리지 않는다. `subline-ime`의 시험은 함께 드는 진짜 엔진으로 돈다.
- `nix develop`은 같은 라이브러리와 `LD_LIBRARY_PATH`(EGL, wayland, xkbcommon)를 갖춘 셸이다. 그 안에서 `cargo build -p subline -p subline-settings -p subline-ime`. 이렇게 빌드한 `subline-ime`에는 `SUBLINE_IME_DATA`로 엔진이 있는 디렉터리를 알린다: `tools/dev/ime-data.sh`가 만들어 출력한다.

## 어디서든 같은 것

- `sl`은 `subline`의 짧은 이름이다. `sl msg help`로 IPC 명령을 본다. Debian 설치 스크립트는 이미 있는 `/usr/local/bin/sl`을 덮어쓰지 않는다.
- 데이터는 XDG 규칙으로 찾는다: 앱·아이콘·소리·세션 목록은 `$XDG_DATA_DIRS`, 사용자 목록은 NSS, 시간대는 `$TZDIR`.
- 터미널은 `$TERMINAL` → `xdg-terminal-exec` → 설치된 알려진 터미널([키보드와 단축키](design/keys.md)).
- 바깥 도구는 PATH에서 찾고 없으면 그 기능만 빠진다: xwayland-satellite(X11 앱), wf-recorder(화면 녹화), iio-sensor-proxy(자동 회전), pw-play(소리), wpctl(음량), gsettings(앱 강조색).
- iio-sensor-proxy의 가속도계는 화면이 켜져 있고 잠금이 아닐 때만 잡는다.
- 화상 키보드의 키 소리는 실행할 때 `libpulse-simple.so.0`을 열어 소리 서버(PipeWire면 pipewire-pulse)에 붙는다. 없으면 키 소리만 빠진다.
- 달력 탭의 일정은 `$XDG_DATA_HOME/calendars`의 vdir에서 읽기만 한다: 디렉터리 하나가 달력 하나, `*.ics`가 일정이다. Google·CalDAV 달력은 [vdirsyncer](https://github.com/pimutils/vdirsyncer)로 그리로 동기화한다(`type = "filesystem"`, `path = "~/.local/share/calendars/"`, `fileext = ".ics"`, 이름과 색은 `metasync = ["color", "displayname"]`). khal도 같은 배치를 쓴다. 디렉터리가 없으면 일정 없는 달력이다.
- 원격 접속은 [wayvnc](https://github.com/any1/wayvnc)를 세션 안에서 띄운다. subline은 wayvnc를 깔지도 띄우지도 않고, 인증과 암호화는 wayvnc의 설정이다([원격 접속](design/remote.md)).

## 터치패드를 읽을 권한

`touchpad.edge_continue`(가장자리에서 스크롤 이어 가기)는 터치패드의 이벤트 노드를 직접 읽는다([입력 소유권](design/input.md)). 권한은 udev의 `uaccess`로 준다: `71-subline-touchpad.rules`가 자리에 앉은 사용자에게 터치패드만(키보드는 아니다) 읽게 한다.

- NixOS 모듈이 그 규칙을 깐다. 전환한 뒤 이미 붙어 있던 터치패드에는 다시 붙이거나 다시 시작해야 걸린다.
- Debian에서는 `install.sh`가 `/etc/udev/rules.d/`에 깔고, 규칙이 바뀌었을 때 udev에 다시 읽혀 터치패드만 다시 훑는다. `uninstall`은 규칙을 지우고 같은 것을 해 권한을 거둔다.
- 읽을 수 있는지는 설정을 켠 뒤 `subline msg inputs`의 `contacts`로 본다.
