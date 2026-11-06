# Debian에서 subline의 의존 패키지를 적어 두기

[← 뒤로 미룬 일](backlog.md) · [다른 기기에 설치](../install.md)

NixOS에서는 `nix/module.nix`가 subline이 기대는 것(포털, xwayland-satellite, polkit 에이전트,
PAM, greetd)을 선언하므로 모듈을 켜면 같이 들어온다. Debian에는 그런 자리가 없다.
`tools/session/install.sh`는 파일을 `/usr/local`과 `/etc`에 복사할 뿐이고, 무엇이 더 있어야
하는지는 [설치 문서](../install.md)의 "따로 설치할 것" 문장에만 있다. 그래서 subline이 쓰는
서비스 상당수를 apt는 다른 패키지가 끌고 온 것으로 알고 있다. 2026-10-18 태블릿(Debian 13.7)에서
apt 기록과 `apt-get -s`로 쟀고, 2026-10-19에 `apt-mark showauto`와 코드가 부르는 D-Bus 이름·명령으로
다시 맞춰 봤다. 그사이 바뀐 것은 로그인 화면(이제 subline 자신)과 iio-sensor-proxy의 드롭인뿐이다.

결정 표기는 design.md와 같다. 방법과 목록은 \[잠정\]이고, 실제로 만들지는 \[미결\]이다.

## 지금 상태: GNOME이 붙잡고 있다

태블릿은 처음에 `apt-get install gnome-core`로 GNOME을 깔았고, 그때 825개 패키지가 들어왔다.
subline이 기대는 서비스 중 아래 것들이 그 825개에 들어 있고 자동 설치(auto)로 표시돼 있다.
다른 수동 설치 패키지가 붙잡지 않으므로 GNOME을 지우고 `autopurge`하면 같이 지워진다.

| 패키지 | subline에서 쓰는 곳 |
| --- | --- |
| `network-manager` | 제어 센터의 Wi-Fi (`org.freedesktop.NetworkManager`). **SSH가 Wi-Fi로 붙어 있으면 지우는 순간 끊긴다** |
| `pipewire`, `pipewire-pulse`, `wireplumber`, `pipewire-bin` | 소리. 설정 앱의 `wpctl`·`pw-dump` (`crates/settings/src/sound.rs`) |
| `upower` | 배터리 (`org.freedesktop.UPower`) |
| `power-profiles-daemon` | 전원 프로필 (`net.hadess.PowerProfiles`, `org.freedesktop.UPower.PowerProfiles`) |
| `iio-sensor-proxy` | 자동 회전 (`net.hadess.SensorProxy`) |
| `accountsservice` | 사용자 이름·사진 (`org.freedesktop.Accounts`) |
| `xdg-desktop-portal`, `xdg-desktop-portal-gtk` | 앱의 포털. subline 자신의 백엔드는 `install.sh`가 둔다 |
| `gnome-keyring` | 비밀 저장소 (NixOS 모듈도 켠다) |
| `xdg-user-dirs` | 스크린샷 저장 위치 (`xdg-user-dirs-update`가 쓰는 `user-dirs.dirs`, `subline_desktop::user_dir`) |
| `xdg-utils` | 설정 앱의 링크 열기 (`xdg-open`, `crates/settings/src/about.rs`) |
| `dbus-user-session`, `xwayland`, `libglib2.0-bin`, `gsettings-desktop-schemas` | 세션 버스, X11 앱, `gsettings`·`gdbus`, `org.gnome.desktop.interface`(`crates/compositor/src/accent.rs`). 이것들도 auto다 |

GNOME이 아닌 다른 경로로 들어와 이미 안전한 것: `greetd`·`tuigreet`·`mate-polkit`·`polkitd`·`bluez`·`fonts-noto-cjk`(수동),
`xkb-data`(키 배열 목록 `rules/evdev.xml`, `crates/desktop/src/xkb.rs`. subline이 링크하는 `libxkbcommon0`이 붙잡음),
`systemd`(`localectl`, `timedate1`, `locale1`, logind).
2026-10-18 판은 `dbus-user-session` 등 넷을 다른 기본 패키지가 붙잡는다고 적었는데, 다시 보니 auto여서 위 표로 옮겼다.

없어도 되는 것: `xkbcli`(`libxkbcommon-tools`)는 `evdev.xml`이 없을 때만 부르고 태블릿에는 깔려 있지 않다.
`uwsm`은 있으면 `uwsm finalize`로 환경을 넘기고(`crates/compositor/src/session_env.rs`) 없으면 넘어간다(NixOS 모듈만 켠다).

참고로 평범하게 지우면(`apt purge gnome-core && apt autopurge`) 91개만 지워진다. 앱과 CUPS는
가지만 gnome-shell, gdm3, nautilus, gnome-control-center는 서로를 Recommends로 붙잡아 남는다.
GNOME을 깨끗이 지우려면 이름으로 지정해야 하고, 그 전에 위 표의 것이 지켜져 있어야 한다.

## 방법

| | 방법 | 좋은 점 | 걸리는 점 |
| --- | --- | --- | --- |
| **A** | **메타패키지** `subline-deps`: 파일 없이 `Depends:`만 있는 .deb | 20줄 남짓. `install.sh`는 그대로 두고 `apt install ./subline-deps.deb` 한 줄을 더한다. 깔아 두면 위 표의 것이 이 패키지에 매여 GNOME을 지워도 남는다 | subline 바이너리 자체는 apt가 모른다 |
| B | **진짜 .deb** (`cargo-deb`, `dpkg-deb`)에 바이너리까지 | 설치·삭제·업그레이드가 apt 하나로 | `install.sh`가 덮어쓰는 `/etc/greetd/config.toml`은 greetd 패키지의 것이라 .deb에 그대로 못 넣는다(`dpkg-divert`와 postinst가 필요). 릴리스마다 빌드 |
| C | B + 로컬 apt 저장소(reprepro 등) | `apt upgrade`로 subline도 오른다 | Debian 기기가 여럿일 때나 값을 한다 |

**A로 한다** \[잠정\]. Debian 기기는 태블릿 하나이고 subline은 매일 바뀌어서 B의 패키징
부담이 아직 이르다. 남에게 나눠 줄 때가 오면 A의 목록이 B의 `Depends`로 그대로 옮겨 간다.

### 어디에 두나

이 레포의 `tools/session/debian/` (nixos-config가 아니다). NixOS 쪽 선언(`nix/module.nix`)과
같은 레포에 있어야 런타임 의존이 하나 늘 때 두 목록을 한 커밋에서 고친다.

```
tools/session/debian/
└── subline-deps/DEBIAN/control
```

```
Package: subline-deps
Version: 0.1
Architecture: all
Maintainer: Joonhoe Kim <26rote@gmail.com>
Depends: greetd, polkitd, dbus-user-session, network-manager, pipewire, pipewire-pulse,
 wireplumber, upower, power-profiles-daemon, iio-sensor-proxy, accountsservice,
 xdg-desktop-portal, xdg-desktop-portal-gtk, xwayland, libglib2.0-bin,
 gsettings-desktop-schemas, xkb-data, xdg-user-dirs, xdg-utils
Recommends: mate-polkit, gnome-keyring, fonts-noto-cjk, bluez, tuigreet
Description: runtime dependencies of the subline session
```

`install.sh`에서 `dpkg-deb --build`로 묶고 `sudo apt install ./subline-deps.deb`로 깐다
(`equivs`를 쓰면 control 한 장으로 같은 것이 된다). 버전은 목록을 바꿀 때만 올린다.
`tuigreet`는 Recommends다: 로그인 화면은 `greetd.toml`대로 `subline --greeter`이고, tuigreet는 그것이 뜨지 않을 때
`install.sh greeter tuigreet`로 되돌리는 자리다.

### 목록에 넣지 않는 것

- `xdg-desktop-portal-wlr`: Debian 13의 것은 0.7.1이고 subline은 0.8 이상이 필요해
  `tools/session/xdpw.sh`가 소스에서 지어 `/usr/local`에 둔다. apt의 것을 같이 깔면 둘이 생긴다.
- `xwayland-satellite`: Debian 13에 없어 소스에서 지어 `/usr/local/bin`에 둔다. 위 목록에는
  그것이 띄우는 `xwayland`만 넣는다.
- 검사 도구(`crates/check`)의 `grim`, `wl-clipboard`, `swayidle`, `mpv`: 세션이 아니라 개발용.
- 음성(`crates/voice`, `subline-tts`): 태블릿 전용이고 세션이 기대지 않는다. NPU판은 QNN SDK, CPU판은 ONNX Runtime이 필요하다([tools/voice](../../tools/voice/README.md)).

## 태블릿만의 함정: iio-sensor-proxy

태블릿의 `iio-sensor-proxy`는 apt 패키지(trixie 3.7, SSC 백엔드 없음)가 깔려 있되 실제로 도는 것은
직접 지은 `/usr/local/libexec/iio-sensor-proxy`(3.9, libssc)다. 실행 파일은 이제
`/etc/systemd/system/iio-sensor-proxy.service.d/baldur.conf` 드롭인이 `ExecStart`로 정하므로
패키지가 다시 깔려도 유지된다(2026-10-19 확인). 다만 `dpkg -V iio-sensor-proxy`는 여전히 패키지의 유닛
(`/usr/lib/systemd/system/iio-sensor-proxy.service`)과 udev 규칙(`/usr/lib/udev/rules.d/80-iio-sensor-proxy.rules`)이
제자리에서 고쳐져 있다고 한다. 업그레이드되면 이 둘은 원래대로 돌아간다. 유닛은 드롭인이 덮지만 udev 규칙의 고친 부분은
사라질 수 있으니, 그것을 `/etc/udev/rules.d`로 옮기는 일이 남았다. 메타패키지에 넣는 것 자체는 문제없다(이미 깔려 있다).
기기 쪽 일이라 y705 레포에서 다룬다.

## 메타패키지 다음: GNOME 지우기

1. `subline-deps`를 깔고, 남길 GNOME 앱(예: `firefox-esr`)은 `apt-mark manual`로 표시한다.
2. 이름으로 지운다: `gnome-core gnome-shell gdm3 gnome-session mutter nautilus
   gnome-control-center gnome-settings-daemon`과 원하지 않는 앱들.
3. `apt-get -s autopurge`로 목록을 먼저 본다. 위 표의 것이 하나라도 있으면 멈춘다.
   GNOME이 끌고 온 `evolution-data-server`·`geoclue-2.0`·`cups`는 subline이 쓰지 않으니(달력은 vdir의 .ics)
   같이 지워져도 된다. 지금 세션의 XDG 자동 시작에 보이는 Evolution 알림, geoclue 데모 에이전트, print-applet도 그것들이다.
4. 그다음 실제로 지운다. greetd가 이미 디스플레이 매니저이므로(`install.sh enable`)
   gdm3가 없어도 부팅은 그대로다.
