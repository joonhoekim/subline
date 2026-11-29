# 세션

[← 설계](../design.md)

subline 세션이 D-Bus, systemd, 포털, 자동 시작과 어떻게 맞물리는지, 배포판에 기대지 않으려고 무엇을 어디서 찾는지 다룬다. 설치는 [설치](../install.md)에 있다.

## 세션 환경

subline 세션은 `XDG_CURRENT_DESKTOP=subline`이다. `--drm` 세션에서 바깥 환경을 누가 맞추는지는 셋 중 하나다.

| 띄운 쪽 | subline이 하는 일 |
| --- | --- |
| 보통(greetd, 로그인 관리자) | subline이 세션 매니저 노릇을 한다: `WAYLAND_DISPLAY`·`DISPLAY`·`XDG_CURRENT_DESKTOP`을 D-Bus·systemd 활성화 환경에 넘기고, 전 데스크톱의 포털을 멈추고, `subline-session.target`(이것이 `xdg-desktop-autostart.target`을 끌어온다)을 띄운다 |
| uwsm (cgroup이 `wayland-wm@….service`이거나 `UWSM_` 변수가 있다) | `uwsm finalize`만 부른다. 자동 시작, 포털, 끝낼 때의 정리는 uwsm의 graphical-session에 맡긴다 |
| `--no-session-env` | 프로세스 밖은 건드리지 않는다. 띄운 쪽이 다 한다 |

프로세스 안의 `XDG_CURRENT_DESKTOP`·`DISPLAY`와 xwayland-satellite는 세 경우가 같다.

## 기대는 것

- **포털**: 파일 고르기 등은 GTK 백엔드, 비밀은 gnome-keyring이다(`subline-portals.conf`). subline이 직접 맡는 포털은 [포털](portal.md)에 있다.
- **polkit 인증 에이전트**: GNOME의 것은 GNOME Shell 안에 있어 쓸 수 없으므로, 자동 시작되는 다른 에이전트(mate-polkit 같은 것)를 쓴다.
- **키링**: greetd의 PAM이 연다.
- **X11 앱**: xwayland-satellite가 PATH에 있으면 그것이 Xwayland를 띄워 일반 창으로 넘겨 준다. subline 자체는 X11 창 관리자를 두지 않는다.

## 배포판을 가정하지 않는다

경로나 배포판 전용 명령을 박지 않고 XDG 변수, PATH, NSS로 찾는다. 한 배포판에서만 도는 세션은 다른 기기로 옮겨 갈 수 없기 때문이다.

| 무엇 | 찾는 곳 |
| --- | --- |
| 세션 목록(로그인 화면) | `$XDG_DATA_DIRS`의 각 `wayland-sessions`. 앞 디렉터리의 같은 이름 파일이 이긴다 |
| 사용자 | NSS(`getpwent`) |
| 아이콘의 마지막 자리 | `$XDG_DATA_DIRS`의 `pixmaps` |
| 시간대 이름 | `$TZDIR` → `/usr/share/zoneinfo` → `/etc/zoneinfo` |
| 바깥 도구(xwayland-satellite, pw-play, gsettings, wpctl) | PATH. 없으면 그 기능만 빠진다 |
| 센서(가속도계, 조도) | iio-sensor-proxy를 시스템 버스로 |
