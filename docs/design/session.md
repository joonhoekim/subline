# 세션

[← 설계](../design.md)

subline 세션이 D-Bus, systemd, 포털, 자동 시작과 어떻게 맞물리는지, 배포판에 기대지 않으려고 무엇을 어디서 찾는지 다룬다. 설치는 [설치](../install.md)에 있다.

## 세션 환경

subline 세션은 `XDG_CURRENT_DESKTOP=subline`이다. `--drm` 세션에서 바깥 환경을 누가 맞추는지는 셋 중 하나다.

| 띄운 쪽 | subline이 하는 일 |
| --- | --- |
| 보통(greetd, 로그인 관리자) | subline이 세션 매니저 역할을 한다: `WAYLAND_DISPLAY`·`DISPLAY`·`XDG_CURRENT_DESKTOP`을 D-Bus·systemd 활성화 환경에 넘기고, 전 데스크톱의 포털을 멈추고, `subline-session.target`(이것이 `xdg-desktop-autostart.target`을 끌어온다)을 띄운다 |
| uwsm (cgroup이 `wayland-wm@….service`이거나 `UWSM_` 변수가 있다) | `uwsm finalize`만 부른다. 자동 시작, 포털, 끝낼 때의 정리는 uwsm의 graphical-session에 맡긴다 |
| `--no-session-env` | 프로세스 밖은 건드리지 않는다. 띄운 쪽이 다 한다 |

프로세스 안의 `XDG_CURRENT_DESKTOP`·`DISPLAY`와 xwayland-satellite는 세 경우가 같다.

`--drm` 세션은 `QT_WAYLAND_RECONNECT=1`도 내보낸다. Qt 앱은 컴포지터와의 연결이 끊기면 끝나는 대신 같은 소켓에 다시 연결한다. [제자리 다시 시작](../testing.md#제자리-다시-시작)이 소켓을 듣는 채로 넘기므로 그 앱은 살아남아 창을 다시 내고, [배치 복원](grid.md)은 그 앱을 다시 실행하지 않는다.

### 디스플레이에 딸린 서비스

디스플레이가 있어야 도는 사용자 서비스는 `graphical-session.target`에 건다(`PartOf=`). subline은 그 타깃을 로그아웃할 때 멈추고, [제자리 다시 시작](../testing.md#제자리-다시-시작) 때는 멈췄다가 새 이미지에서 다시 시작한다.

- 다시 시작은 로그인 세션을 남기고 클라이언트의 연결만 끊는다. 연결이 끊겨도 프로세스가 남는 서비스(컨테이너, 데몬)는 타깃에 걸려 있어야 함께 내렸다 올라온다.
- 창을 가진 앱은 걸 필요가 없다. 연결이 끊기면 끝나고 배치 복원이 다시 띄운다.
- subline은 서비스마다 따로 하는 일이 없다. 필요한 정리는 그 서비스의 유닛에 둔다(`ExecStop=`).

## 셸은 컴포지터 안에 있다

창의 픽셀을 다루는 것(홈, 오버뷰, 화면 속 화면, 회전)과 손가락을 1:1로 따르는 것은 프로세스 경계를 넘으면 한 프레임 늦고 창 텍스처를 볼 수 없다. 그래서 셸은 컴포지터 안에 두고, 바깥 셸(quickshell, Waybar 같은 것)에는 layer-shell과 셸 구성으로 문을 열어 둔다.

### 셸 구성

바깥 셸과 함께 쓸 때 subline의 셸 조각을 따로 끈다. 모두 기본으로 켜져 있다.

| 설정 | 끄면 |
| --- | --- |
| `shell.top_bar` | 상단 바를 그리지 않고 그 높이를 창 자리에서 빼지 않는다. 패널은 위 변(layer의 배타 영역 아래)에서 나온다 |
| `shell.dock` | 독이 나오지 않는다(하단 끌기, 홈, 단축키) |
| `shell.osk` | 화상 키보드가 뜨지 않는다 |
| `shell.edges` | 위·아래·오른쪽 끝의 터치를 셸이 가져가지 않고 앱과 layer 표면에 보낸다 |
| `notifications.server` | 알림 서버의 버스 이름을 놓아 다른 알림 데몬이 가질 수 있게 한다 |

### 하나만 켤 것

바깥 셸과 subline이 같은 것을 맡는 곳은 하나만 켠다.

- **야간 조명**: subline의 야간 조명과 바깥 셸의 gamma-control을 둘 다 켜면 LUT가 있는 디스플레이에서 겹친다.
- **유휴와 잠금**: 바깥 잠금을 쓰려면 `lock.command`로 연결한다([잠금과 로그인 화면](lock.md)).
- **알림**: subline이 이름을 갖고 있으면 바깥 셸은 등록하지 못한다.
- **배경**: 바깥 셸의 background 층이 있으면 배경 그림 대신 그것이 보인다. 빈 칸의 흐림은 subline의 배경 그림을 흐린 것이라 서로 다른 그림이 보일 수 있다.

## 기대는 것

- **포털**: 파일 고르기 등은 GTK 백엔드, 비밀은 gnome-keyring이다(`subline-portals.conf`). subline이 직접 맡는 포털은 [포털](portal.md)에 있다.
- **polkit 인증 에이전트**: GNOME의 것은 GNOME Shell 안에 있어 쓸 수 없으므로, 자동 시작되는 다른 에이전트(mate-polkit 같은 것)를 쓴다.
- **키링**: greetd의 PAM이 연다.
- **X11 앱**: xwayland-satellite가 PATH에 있으면 그것이 Xwayland를 띄워 일반 창으로 넘겨 준다. subline 자체는 X11 창 관리자를 두지 않는다.

## 배포판을 가정하지 않는다

경로나 배포판 전용 명령을 박지 않고 XDG 변수, PATH, NSS로 찾는다. 한 배포판에서만 실행되는 세션은 다른 기기로 옮겨 갈 수 없기 때문이다.

| 무엇 | 찾는 곳 |
| --- | --- |
| 세션 목록(로그인 화면) | `$XDG_DATA_DIRS`의 각 `wayland-sessions`. 앞 디렉터리의 같은 이름 파일이 이긴다 |
| 사용자 | NSS(`getpwent`) |
| 아이콘의 마지막 자리 | `$XDG_DATA_DIRS`의 `pixmaps` |
| 시간대 이름 | `$TZDIR` → `/usr/share/zoneinfo` → `/etc/zoneinfo` |
| 바깥 도구(xwayland-satellite, pw-play, gsettings, wpctl) | PATH. 없으면 그 기능만 빠진다 |
| 센서(가속도계, 조도) | iio-sensor-proxy를 시스템 버스로 |
