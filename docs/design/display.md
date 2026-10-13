# 디스플레이·성능

[← 설계 문서](../design.md)

**화면 전원과 기기 버튼**(2026-10-09)

- 전원 키를 짧게 누르면 화면을 끄고(DPMS) 다시 누르면 켠다. 길게 누르기는 logind의 끄기로 남긴다. 꺼진 동안 터치는 버린다. 물리 키보드의 아무 키로도 켠다. 잠금 화면이 생기면 켤 때 그것을 지난다.
- 입력이 없으면 `display.idle_off_min`(기본 5분, 0은 끄지 않음) 뒤에 화면을 끈다. 앱이 idle-inhibit을 걸면(동영상 재생 등) 끄지 않는다. 기기의 절전(suspend)은 쓰지 않는다.
- **강조색** (2026-10-12 사람 결정): subline이 자기 강조색을 가진다(`appearance.accent`): libadwaita의 이름 있는 색(파랑(기본)·청록·초록·노랑·주황·빨강·분홍·보라·회색) 중 하나나 직접 고른 색(`appearance.accent_color`). GNOME이 없는 설치가 대부분이라 GNOME의 값을 읽지 않는다. 포커스 테두리([창 관리](ribbon.md))가 기본으로 이 색을 따른다. `appearance.sync_apps`(기본 켬)가 켜져 있으면 시작할 때와 강조색이 바뀔 때 GTK 앱에 알린다: gsettings의 `org.gnome.desktop.interface accent-color`에 이름 있는 색(직접 고른 색은 가장 가까운 것)을 값이 다를 때만 쓴다. 스키마나 키가 없으면(옛 gsettings-desktop-schemas) 조용히 건너뛴다. 끄면 건드리지 않는다. 로그인 화면은 쓰지 않는다.
- 화면 배율(`display.scale`)은 내장 패널의 배율이고 설정에서 바로 바뀐다. 정하지 않으면 패널의 밀도로 고르고(Y705는 2, [여러 디스플레이](multi-display.md)) \[잠정\]. 모니터의 배율은 디스플레이 배치에 있다([여러 디스플레이](multi-display.md)). 앱에는 fractional-scale로 알린다. 마우스·터치패드의 포인터 속도, 자연 스크롤, 탭하여 클릭도 설정이며 장치가 붙을 때와 설정이 바뀔 때 libinput에 적용한다.
- 볼륨 버튼은 앱에 가지 않고 음량을 5%씩 바꾸며, 화면 위쪽에 음량 표시가 잠깐 뜨고 새 음량으로 짧은 소리가 난다([상단 엣지](top-edge.md)의 음량 소리).
- 배터리가 방전 중에 15%, 5%로 떨어지면 한 번씩 알림을 띄운다. 충전하면 다시 센다.
- 스크린샷은 control center 버튼과 단축키 `Mod+Shift+S`(두 프리셋 모두)로 찍는다.

164Hz에서 프레임 예산은 약 6.1ms다. 손맛은 이 예산 안에서 터치 샘플과 프레임을 얼마나 정확히 맞추느냐로 결정된다.

- **프레임 페이싱**: 렌더는 vblank에 맞추고, 터치 샘플은 프레임 표시 시각 기준으로 보간한다.
- **가변 주사율**: 제스처와 애니메이션 중에는 최대 주사율, 정지 상태에서는 낮은 주사율로 동작한다 \[잠정\]. 메인라인 커널에서 패널 refresh 전환이 되는지는 \[미결\].
- **회전**: 가속도계 기반 자동 회전 + control center의 회전 잠금. 메인라인에서 센서가 동작한다(iio-sensor-proxy, 2026-10-08 확인).
  - 회전 애니메이션 기본값은 없음이다(2026-10-08 실사용 피드백: 돌아가는 화면이 어색했다).
  - 선택지로 Android식 회전을 둔다(설정 `display.rotation_animation = "turn"`). 돌기 직전 화면과 새 배치가 각자 원래 크기로 한 몸처럼 같이 돌고(확대·축소 없음, 패널 밖 모서리는 잘림), 옛 화면은 초반에 사라진다. 0.28초, Android의 감속 곡선. 앱이 새 크기로 다시 그릴 때까지(최대 0.3초 \[잠정\]) 시작을 미룬다. KWin, Android, ChromeOS 모두 내용 배율을 바꾸지 않는다는 조사(2026-10-08)에서 나왔다. 실사용에서는 모서리가 잘려 일부가 크게 보이는 것이 어색해 기본값으로 쓰지 않는다.
  - 회전 애니메이션 중에는 셸 제스처 입력을 막는다.
- **배율**: fractional scale을 사용한다. 기본 배율 값은 \[미결\].
- **계측**: `presentation-time`으로 터치부터 화면 표시까지의 지연을 측정해 튜닝 기준으로 쓴다.
- **홈 그리기**(2026-10-12): 홈의 내용(시계, 검색 상자, 앱 그리드)은 오프스크린 텍스처 하나에 한 번 그리고, 홈이 보이는 자리(격자에서 빈 이웃 칸까지 최대 다섯)마다 그 텍스처를 옮기고 흐리게 해 그린다. 다시 그리는 것은 보이는 내용이 바뀔 때뿐이다: 시계의 분, 검색어와 입력란 상태, 그리드 스크롤, 앱 목록과 아이콘 로드, 화면 크기·배율·회전, 키보드 높이. 칸 넘기기, 페이드, 오버뷰 줌은 다시 그리지 않는다. `RUST_LOG=subline::home=debug`가 프레임마다 홈에 든 시간을, IPC 상태의 `home_bakes`가 다시 그린 횟수를 보인다. 빈 칸의 표지와 배경 그림도 같은 식으로 텍스처 하나씩이다([홈 화면](home.md), IPC `cover_bakes`, `empty`). 둥근 모양은 쓰인 프레임 동안만 캐시에 남지만, 큰 모양(256×256 px 이상, 오버뷰의 빈 칸)은 최근에 쓴 것부터 여섯 개, 48 MiB까지 쓰지 않아도 남겨 오버뷰에 다시 들어갈 때 래스터화하지 않는다. IPC `shape_bakes`가 큰 모양을 래스터화한 횟수다.
- **세션 통합**(2026-10-09): subline 세션은 `XDG_CURRENT_DESKTOP=subline`으로 D-Bus·systemd 활성화 환경을 맞추고 XDG 자동 시작(`xdg-desktop-autostart.target`)을 띄운다. 포털은 GTK 백엔드(파일 고르기 등)와 gnome-keyring(비밀)을 쓴다(`subline-portals.conf`). polkit 인증 에이전트는 GNOME의 것이 셸 안에 있으므로 자동 시작되는 다른 에이전트(mate-polkit)를 쓴다. 키링은 greetd의 PAM이 연다. 마우스·터치패드를 쓰면 커서(앱이 정한 모양, 없으면 Adwaita 테마)가 보이고, 화면을 터치하면 숨는다. 앱이 창을 앞으로 불러오면(xdg-activation, 10초 안의 토큰) 그 창으로 간다. X11 앱은 xwayland-satellite가 있으면(PATH) 그것이 Xwayland를 띄워 일반 창으로 넘겨 준다. subline 자체는 X11 창 관리자를 두지 않는다. 이를 위해 `wp_viewporter`를 제공한다.
  - 세션 환경을 누가 맞추는가(2026-10-13) \[잠정\]: `--drm` 세션은 셋 중 하나다(`session_env.rs`). 보통은 subline이 세션 매니저 노릇을 한다: `dbus-update-activation-environment --systemd`로 `WAYLAND_DISPLAY`·`DISPLAY`·`XDG_CURRENT_DESKTOP`을 넘기고, 전 데스크톱의 포털을 멈추고, `xdg-desktop-autostart.target`을 띄운다. uwsm이 띄웠으면(cgroup이 `wayland-wm@….service`이거나 `UWSM_`로 시작하는 변수가 있으면) `uwsm finalize`만 부르고 나머지(자동 시작, 포털, 끝낼 때 정리)는 uwsm의 graphical-session에 맡긴다. `--no-session-env`이면 프로세스 밖은 건드리지 않는다(띄운 쪽이 다 한다). 프로세스 안의 `XDG_CURRENT_DESKTOP`·`DISPLAY`와 xwayland-satellite는 셋 다 같다.
  - 배포판을 가정하지 않는다(2026-10-13): 세션 목록은 `$XDG_DATA_DIRS`의 각 `wayland-sessions`(앞 디렉터리의 같은 이름 파일이 이긴다), 사용자는 NSS(`getpwent`), 아이콘의 마지막 자리는 `$XDG_DATA_DIRS`의 `pixmaps`, 설정 앱의 시간대 이름은 `$TZDIR` → `/usr/share/zoneinfo` → `/etc/zoneinfo`에서 읽는다. 바깥 도구(xwayland-satellite, monitor-sensor, pw-play, gsettings, wpctl)는 PATH에서 찾고 없으면 그 기능만 빠진다. 설치는 [다른 기기에 설치](../install.md).
- **로그인과 세션**: 인증과 세션 시작은 greetd가 맡고, 로그인 화면은 subline이 직접 그린다(`subline --greeter`, greetd IPC). 같은 OSK, 제스처, 테마를 쓰고, 잠금 화면이 같은 비밀번호 입력 화면을 다시 쓴다. greetd 설정으로 다른 로그인 화면을 쓸 수도 있다(2026-10-08 결정).
  - 부팅하면 로그인 화면이 보인다. 자동 로그인으로 건너뛰는 것은 설정으로 한다 \[잠정\].
  - 로그인 화면도 가속도계로 자동 회전한다(2단계, subline의 회전 경로를 그대로 쓴다).
  - 로그인 화면(`subline --greeter`, greetd가 `_greetd` 사용자로 실행): 위에 시계와 날짜, 가운데 카드에 사용자, 비밀번호(가림), 세션, 로그인 버튼. OSK는 늘 떠 있고 물리 키보드도 쓴다. 셸 제스처(엣지, 세 손가락)는 없다. 사용자와 세션은 탭하면 그 자리에서 목록이 펼쳐지고(길면 끌어서 스크롤하고, 던지면 끝까지 미끄러진다. 끝에서는 멈춘다) 하나를 탭해 고른다. 마지막 선택을 기억한다 \[잠정\]. 비밀번호 칸에서는 한글 조합을 하지 않는다. 인증이 실패하면 카드에 이유를 보이고 비밀번호를 비운다.
  - 입력란은 subline이 직접 가진다(셸 입력란). OSK와 물리 키보드(한글 조합 포함)가 앱의 text-input 대신 이 입력란에 입력한다. 홈 검색도 같은 입력란을 쓴다.
  - GNOME 세션도 로그인 화면에서 고를 수 있게 남긴다.
  - 진행: 1단계는 greetd와 subline 세션 파일, 시작 스크립트(기본 로그인 화면으로). subline이 로그인 세션이 되어 seatd, 센서 polkit 규칙, `tools/drm.sh`가 필요 없어진다. 2단계는 subline 로그인 화면. GDM은 지우지 않고 꺼 두어 되돌릴 수 있게 한다.
- **여러 디스플레이** (2026-10-12 사람 결정): 디스플레이마다 따로 그리고(vblank, damage, 계측), 자동 회전은 내장 패널만 한다. 켜기, 모드, 배율, 회전, 자리는 설정 앱의 디스플레이 페이지, IPC `output-set`, wlr-output-management로 바꾸고 모니터 묶음마다 `displays.toml`에 기억한다. 모드를 바꾸면 그 디스플레이만 모드셋하고 패널은 그대로 그린다([여러 디스플레이](multi-display.md)).
