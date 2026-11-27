# 시험과 검증

[← 설계 문서](design.md) · [코드 구조](architecture.md#시험)

사람 없이 개발한다는 목표의 바닥은 "모든 동작을 사람이 보지 않고 확인할 수 있다"이다. 이 문서는 동작마다 어느 층이 그것을 확인하는지, 아직 확인하지 못하는 것은 무엇이고 어떻게 확인하게 할지를 적는다. 층은 아래로 갈수록 실제에 가깝고 느리다. 확인할 수 없는 곳은 남겨 두지 않고 아래 [아직 확인하지 못하는 것](#아직-확인하지-못하는-것)에 계획과 함께 적는다. 이 문서의 기준값과 절차는 따로 적지 않으면 \[잠정\]이다.

## 층

| 층 | 무엇으로 | 어디서 | 확인하는 것 |
| --- | --- | --- | --- |
| 단위 | `cargo test -p subline-config -p subline-ipc -p subline-gesture -p subline-osk-layout -p subline-hangul -p subline-sysinfo -p subline-i18n -p subline-layout -p subline-geom -p subline-grid -p subline-motion -p subline-desktop -p subline-calendar -p subline-power -p subline-color -p subline-services -p subline-settings -p subline-check`, 컴포지터 모듈의 `#[cfg(test)]` | 어디서나 | 순수 계산: 배치 모델, 인식기(기록한 터치 재생), 두벌식, OSK 히트, 설정 표, sysinfo(가짜 파일 나무), 회전 좌표, 합성 제스처, uinput ioctl 번호 |
| headless | `cargo test -p subline` (`crates/compositor/tests/*.rs`) | 어디서나 | 진짜 `subline --headless`를 IPC와 Wayland 클라이언트로 몬다. pixman으로 그려 그리기 경로도 지나고, 디버그 빌드라 `verify_invariants`가 돈다. 제스처는 IPC `replay`로 넣는다 |
| GPU headless | `cargo test -p subline --test gpu`, `SUBLINE_TEST_GPU=1 cargo test -p subline` | 렌더 노드가 있는 곳(세션 옆에서) | 기기의 GLES 그리기 경로, dmabuf 가져오기, 화면 셰이더, 회전 애니메이션, damage 추적([아래](#gpu-headless와-성능-기준선)) |
| 포털 끝까지 | `SUBLINE_TEST_XDPW=/usr/local/libexec/xdg-desktop-portal-wlr cargo test -p subline --test portal xdpw` | 세션의 PipeWire가 있는 곳 | xdg-desktop-portal-wlr이 제 버스에서 headless에 붙어, 화면 공유 고르기로 고른 창의 PipeWire 영상을 만든다(세션의 PipeWire에 영상 노드 하나를 잠깐 만든다. 변수가 없으면 지나간다). subline의 포털 백엔드(Inhibit, GlobalShortcuts)와 고르기는 보통 `tests/portal.rs`가 제 버스에서 본다 |
| 성능 기준선 | `tools/bench.sh` | 기준선을 만든 기기 | release GPU headless의 시나리오마다 프레임 비용, CPU 시간, 메모리를 기준선과 비교 |
| 장면 비교 | `tools/scenes.sh` (`crates/compositor/tests/scenes.rs`) | 어디서나, 같은 기계에서 두 빌드 | 정한 장면들을 옛 리비전의 컴포지터와 이 트리의 것으로 찍어 화소마다 비교([아래](#장면-비교)) |
| DRM(vkms) | `tools/drm-check.sh` (`crates/compositor/tests/drm.rs`) | 기기(vkms가 있는 커널), 주인의 세션 옆에서 | 진짜 udev 백엔드: KMS 모드 설정, 커넥터 핫플러그, 출력마다의 pageflip과 vblank, DPMS, GBM·EGL(Mesa kmsro로 기기 GPU에서 그린다), libinput의 uinput 터치·키, IPC의 감지기 값 → 회전, screencopy, 잠금. 커널의 원자 상태(debugfs)로 맞춰 본다. 끝에 운전 단계 전체를 이 인스턴스에 돌린다 |
| 실기기 조용한 단계 | `tools/device-check.sh` | 기기의 살아 있는 세션 | 읽기만: IPC, 디스플레이, 입력 장치의 자리, 스크린샷과 grim, 실제 클라이언트(foreign-toplevel, swayidle, wl-clipboard), 로그와 저널, 쉴 때의 CPU와 프레임 |
| 실기기 운전 단계 | `tools/device-check.sh --intrusive` | 기기의 살아 있는 세션(잠겨 있으면 풀고 다시 잠근다) | 진짜 커널·udev·libinput 경로의 터치와 키(uinput), DRM 백엔드 위의 회전, 화면 끄기, VT 바꾸기, 잠금, 실제 앱(mpv, GNOME 앱)과 MPRIS |

### headless 시험이 같은 결과를 내는 법

시험이 실패하면 그 실패를 믿을 수 있어야 한다. 그래서 headless 시험은 기계에 따라, 또 기계가 얼마나 바쁜지에 따라 결과가 바뀌지 않게 한다.

시험의 컴포지터(`tests/common/mod.rs`의 `Compositor`)에는 기계의 것이 그려지지 않는다.

- 시계: `SUBLINE_CLOCK`(유닉스 초)이 있으면 시계와 날짜가 그 시각에 서 있다. 시험은 2026-10-13 09:41에 `TZ=UTC`로 둔다. 전에는 상단 바의 시계가 두 스크린샷 사이에 분을 넘겨 그림이 달라졌다.
- 기계: `SUBLINE_SYSINFO_ROOT`가 있으면 `/sys`·`/proc`를 그 아래에서 읽는다. 시험은 바뀌지 않는 작은 나무를 준다: 배터리 80% 방전 중, 올라온 `wlan0`, CPU·메모리·디스크·온도·GPU 하나씩(모니터 탭의 줄이 다 있다). 전에는 태블릿의 배터리와 Wi-Fi가 상단 바에 그려지고 그 너비와 숫자가 바뀌었다.
- 앱: `XDG_DATA_HOME`·`XDG_DATA_DIRS`를 시험의 디렉터리로 두고 아이콘 없는 앱 34개(`App 00`…)를 둔다. 34개는 세로 952 폭에서 마지막 줄에 둘이 남아 화면 가운데가 비는 수다(시험들이 거기를 빈 곳으로 탭한다). 아이콘 테마(커서, 기호 아이콘)는 기계의 데이터 디렉터리의 `icons`만 이어 준다. 전에는 기계에 깔린 앱의 아이콘이 시작한 뒤 1초 넘게 하나씩 풀리며 홈을 모든 디스플레이에서 다시 그렸다.
- 시스템 서비스: headless는 제어 스레드(D-Bus 서비스, `wpctl`)를 띄우지 않는다. 띄우는 시험(`tests/control.rs`)은 `--system-services`로 띄우고, 그것은 `DBUS_SYSTEM_BUS_ADDRESS`가 없으면 시작하지 않는다(이 기계의 시스템 버스에 닿지 않는다). 시험이 제 버스에 NetworkManager와 BlueZ를 두고 모든 부름을 적는다(`common/services.rs`). 모든 headless 시험은 `SUBLINE_WPCTL=false`, `SUBLINE_PW_DUMP=false`, `SUBLINE_RFKILL=<시험 디렉터리의 파일>`, `SUBLINE_RECORDER=`(녹화 프로그램 없음)로 띄운다: 무엇을 눌러도 이 기계의 소리·무선·녹화에 닿지 않고, control center의 타일 수가 기계에 wf-recorder가 있든 없든 같다. control center 시험의 그림은 `SUBLINE_CHECK_SHOTS=<dir> cargo test -p subline --test control`이 남긴다.
- 설정: 시험의 설정 파일에는 늘 `common::BASE`가 깔린다: 시험의 그림과 자리를 그렸던 옛 기본값(`appearance.look = "default"`, `overview.gap = 0.04`, `overview.whole_fit = false`, `overview.follow = "reveal"`, `moves.map_ms = 700`). 시험이 그 키를 적으면 시험의 값이 이긴다(`with_base`). 2026-10-17 주인이 쓰던 값이 기본이 되면서 픽셀과 자리를 박은 시험 스물셋이 그 기본에 묶이지 않게 했다. 새 기본값 자체는 `subline-config`의 시험이, 점 묶음은 `tests/looks.rs`가 본다.
- 달력: 달력 탭은 `$XDG_DATA_HOME/calendars`를 읽으므로 시험의 디렉터리 밖(주인의 일정)은 보지 않는다. 일정이 필요한 시험은 `common::calendar::sample`로 시험 시각 둘레의 vdir(London 시각의 매주 반복과 EXDATE, 종일 여행, New York 시각의 통화, 떠 있는 시각)을 쓴다. `SUBLINE_CHECK_SHOTS=<dir> cargo test -p subline --test calendar -- --ignored`가 그 달력을 ko·en으로 찍는다.

시험은 시간이 아니라 일어난 일을 기다린다.

- 그렸다: 시험 클라이언트(`client.rs`의 창, `shell.rs`의 layer·팝업·잠금)는 버퍼를 커밋한 뒤 `wl_display.sync`를 보내고, 그 답이 와야 그렸다고 한다(`Synced`). 답은 앞선 요청을 모두 처리한 뒤에 오므로, 그 뒤에 IPC로 청한 스크린샷에는 그 버퍼가 보인다. `drawn()`은 그 버퍼의 configure(너비, 높이, 전체 화면)이고, `TestWindow::caught_up()`은 왕복 한 번으로 보낸 configure를 다 들은 뒤 마지막 것을 그렸는지 기다린다.
- 긴 누름: 상태의 `long_presses_waiting`은 시간이 아직 안 된 긴 누름 타이머의 수다. `Compositor::wait_held()`는 손가락을 내린 뒤 그것이 0이 될 때까지 기다린다. 컴포지터가 얼마나 느리든 그가 긴 누름이라고 볼 만큼 누른다.
- 설정: 상태의 `settings_reads`는 바뀐 설정 파일을 읽은 횟수다. `Compositor::configure()`는 파일을 쓰고(내용이 바뀌었으면) 그것이 늘 때까지 기다린다.
- 프레임: 정한 시간 동안 몇 프레임인지가 아니라 정한 수의 프레임이 걸린 시간을 재고, 상한(주사율보다 빠르지 않다)만 시간과 견준다. 바쁜 기계는 느려질 수만 있기 때문이다.
- IPC의 물음(state, outputs, perf status 등)은 다시 그리기를 부르지 않는다(`frames::questions_draw_nothing`). 전에는 시험이 상태를 물을 때마다 모든 디스플레이가 그려져, "다른 디스플레이는 가만히 있다"를 볼 수 없었다.
- 소켓: IPC 소켓은 듣기 시작한 뒤에 제 이름이 보인다.
- 키: 셸이 받는 키(홈 검색, 셸의 입력 칸)는 셸이 벽시계로 되풀이한다(`keyboard.repeat_delay_ms`, 기본 500 ms). 누름과 뗌을 따로 보내면(`Request::Key` 둘) 그 사이에 시험이 늦어질 때 되풀이가 먼저 든다: `>`가 `>>`가 되면 홈 검색에는 팔레트 대신 `>`를 실행할 줄 하나만 남는다(`home::a_command_palette_after_the_prompt`가 부하에서 실패했다). 누르고 떼는 키는 `Request::KeyTap`으로 보낸다: 한 번에 누르고 떼어 사이에 아무것도 오지 않는다. 누른 채로 두는 키(Shift, 단축키의 Mod)만 `Request::Key`로 보낸다.
- 움직이는 그림: "아직 움직이기 전"의 스크린샷은 바쁜 기계에서 이미 움직인 뒤다(디버그 빌드의 스크린샷 한 장이 0.5초쯤 걸린다). 첫 프레임 하나를 보지 말고 움직임이 그리는 길을 본다: 움직이는 동안(`animating`) 찍은 모든 그림에서 그것이 처음 자리와 쉰 자리 사이에 있는지(`overview::a_scroll_on_the_current_cell_view_leaves_the_one_below_in_place`: 아래 줄은 보기를 따라갈 뿐 지금 줄의 미끄러짐을 타고 갔다 돌아오지 않는다). 늦게 찍힌 그림은 시험을 약하게 할 뿐 실패시키지 않는다. 잘못된 길을 잡을 틈을 넓히려면 `gesture.spring_omega = 8`(가장 느린 스프링)로 둔다.
- 가짜 서비스와 프로그램: 셸은 탭에 바로 답하고(타일이 "켜는 중…") 서비스에는 그 뒤에 제 스레드에서 말한다. 시험이 가짜 서비스의 상태를 옮기기 전에 그 부름이 왔는지(`system.calls()`) 기다린다: 늦게 온 부름이 옮긴 상태를 덮어쓴다(`WirelessEnabled`가 장치를 내린다). 시험이 띄우는 가짜 프로그램은 시험이 기다리는 흔적(인자 파일)을 남기기 전에 받을 신호를 잡아 둔다(`trap ... INT`가 먼저).

남은 `sleep`은 "그동안 아무 일도 없다"를 보는 것뿐이다(예: 잠금 너머로 클릭이 가지 않는다). 느린 기계에서는 통과만 하고 실패하지 않는다.

확인: 2026-10-14, 바쁜 루프(`sh -c 'while :; do :; done'`) 8개를 곁에 두고(다른 에이전트의 빌드도 돌아 부하 평균 15~20) 전체 시험(554개)을 20번 연달아 돌렸다. 한 번도 실패하지 않았다(한 번에 250~550초). 고치기 전에는 같은 부하에서 한 번에 넷이 실패했다. `SUBLINE_TEST_GPU=1`로도 모두 통과한다.

### 손으로 보는 headless: `tools/try.sh`

시험으로 쓰기 전에 모습을 보거나 키를 넣어 볼 때는 즉석 스크립트 대신 `tools/try.sh`를 쓴다(2026-10-21). `start [WxH]`가 제 런타임·설정·상태 디렉터리에서 `SUBLINE_SOCKET`과 `WAYLAND_DISPLAY`를 지우고 headless를 띄우며, 다른 하위 명령은 모두 그 소켓을 이름으로 부른다: `key`(`subline msg key`: 키 이름이나 그 키가 치는 글자, `ctrl+v` 같은 조합), `copy`, `msg`, `shot [파일] [x,y,w,h]`, `run`(앱을 따로 둔 D-Bus로), `env`, `log`, `stop`(적어 둔 PID만). 앱 목록과 아이콘은 이 기계의 것이다. 환경에 살아 있는 세션의 `SUBLINE_SOCKET`이 있으면 맨 `subline msg`는 그 세션에 붙는다(2026-10-21에 그렇게 붙었다): headless에는 `try.sh msg`를 쓴다.

## 실기기 검사

`tools/device-check.sh`는 `subline-check`(이 레포의 `crates/check`, 패키지에는 들지 않는다)를 짓고 `subline-check live`를 돌린다. 소켓은 `$SUBLINE_SOCKET`, 없으면 `$XDG_RUNTIME_DIR`에서 살아 있는 가장 새 `subline.*.sock`이고, 그 이름(`subline.<WAYLAND_DISPLAY>.<pid>.sock`)에서 클라이언트가 붙을 `WAYLAND_DISPLAY`와 컴포지터의 pid를 얻는다. SSH로 붙은 에이전트도 그대로 쓴다.

```sh
tools/device-check.sh                         # 조용한 단계만
tools/device-check.sh --intrusive             # 운전 단계까지, 바로
tools/device-check.sh --intrusive --only home,rotation   # 고른 단계만 (prepare·inject는 함께 적는다)
tools/device-check.sh --intrusive --skip vt,lock
```

결과는 `~/subline-checks/<시각>/`(`--out`으로 바꾼다)에 남는다: `report.md`(표), `report.json`(같은 것을 기계가 읽게), 단계마다의 스크린샷(`NNN-<단계>-<디스플레이>.png`), 넣은 제스처의 trace(`traces/`, 패널 원래 좌표라 `subline msg replay`로 다시 넣을 수 있다), 상태·디스플레이·입력 장치·perf의 JSON, `journal.txt`. 에이전트는 `report.md`를 읽고 실패한 줄의 스크린샷을 본다. 실패가 하나라도 있으면 끝 상태가 1이다.

### 조용한 단계

언제 돌려도 된다. 세션에 입력을 넣지 않고, 바꾸는 것은 잠깐 켜는 perf 계측(원래 꺼져 있었으면 다시 끈다)과 클립보드 왕복(주인의 글자를 되돌려 놓는다. 글자가 아닌 것이 들어 있으면 건너뛴다)뿐이다.

| 검사 | 통과 기준 |
| --- | --- |
| version | 스키마가 맞고 데스크톱 클라이언트가 기대는 전역(session-lock, screencopy, idle-notify, foreign-toplevel, data-control, layer-shell, input-method)이 모두 있다 |
| state | 정보: 보기, 창 수, 잠김, 쉰 시간, 화면 |
| outputs | 켜진 디스플레이마다 모드와 주사율이 있다 |
| inputs | 장치가 하나라도 있고(시작할 때 붙어 있던 것도), 터치스크린이 모두 어느 디스플레이에 닿고, 그 가운데 내장 디스플레이가 있다 |
| screenshots | 켜진 디스플레이마다 IPC 스크린샷이 모드(회전하면 뒤바뀐 모드) 크기이고 한 색이 아니다 |
| grim | `grim -o`(wlr-screencopy)가 IPC 스크린샷과 크기가 같고 채널마다 평균 8 이하로 다르다 |
| toplevels | wlr-foreign-toplevel이 격자의 창만큼 있고 지금 격자의 앱이 모두 있다 |
| swayidle | `swayidle -w timeout 3600 true`가 2초 동안 살아 있다(ext-idle-notify) |
| clipboard | wl-copy로 넣은 것을 wl-paste가 그대로 읽는다(data-control) |
| session | `subline-session.target`과 `graphical-session.target`이 활성이고 실패한 자동 시작 유닛(`app-*@autostart.service`)이 없다. 도는 것은 정보로 남긴다 |
| journal | 세션 로그(`~/.local/state/subline/session.log`)에 ERROR와 패닉이 없다(제자리 다시 시작이 있었으면 마지막 `restarted` 뒤만 센다). 세션 시작 뒤의 사용자 저널(warning 이상)과 시스템 저널(err 이상)은 `journal.txt`에 모은다 |
| idle-perf | 10초 동안 CPU 5% 이하, 그릴 창이 없으면 프레임 30개 이하. 그동안 주인이 만졌으면 정보로만 남긴다 |

### 운전 단계

세션을 실제로 몬다. 부르면 바로 돈다(주인이 손을 뗐는지 기다리지 않는다, 2026-10-15 사람 결정). 문(`gate`)은 컴포지터에 검사 훅이 있는지만 본다. 세션이 잠겨 있으면 logind로 풀고(`loginctl unlock-session <id>`, 자체 잠금이 풀린다. id는 상태의 `power.session`) 끝에 다시 잠근다(`relock`, `loginctl lock-session`): 찾은 잠금 상태로 되돌린다. 바깥 잠금 클라이언트(`lock.command`)는 logind가 풀지 못하므로 그때는 문이 닫힌다. `--force`는 예전 이름으로만 남았다(하는 일이 없다).

터치와 키는 `subline-check inject serve`가 만든 uinput 장치(아래 [주입기](#주입기))로 넣는다. 단계마다 IPC 상태(보기, 독, 패널, 탭, 포커스, 전체 화면, 회전, 잠김)와 이벤트(`edge-ended`, `window-opened`)로 결과를 확인하고 스크린샷을 남긴다. 시작할 때 perf 계측을 켜고 끝에 분포를 본다.

| 단계 | 하는 것 | 확인 |
| --- | --- | --- |
| prepare | `session.json`을 결과 폴더에 복사, 처음 상태를 적고 control center·패널·오버뷰·독을 상태가 닫혔다고 할 때까지 닫는다. 내장 조합이 한글이면 한/영 키(없으면 오른쪽 Alt)로 영문으로 바꾼다. 화면이 꺼져 있으면 켠다 | 닫지 못하거나 영문으로 바뀌지 않으면 실패 |
| inject | uinput 터치스크린과 키보드를 만든다 | libinput이 둘을 보고(`inputs`), 터치스크린이 내장 디스플레이에 닿는다 |
| home | 아래 엣지에서 70 mm 끌기 | 홈, `edge-ended bottom home` |
| search | 키보드로 c a l c(영문으로, control center와 패널이 닫힌 채) | 홈 아이콘이 줄고, 아래 빈 곳 탭에 다시 다 보인다 |
| launch | `home-apps`가 준 자리의 GNOME 계산기(없으면 시계, 문자표, 글꼴)를 탭 | 새 창이 열리고 칸 화면으로 간다 |
| mpv | `mpv --fs av://lavfi:testsrc`(소리 없음), F11 세 번 | 전체 화면 → 타일 → 전체 화면 → 타일 |
| media | | 미디어 탭이 mpv(mpv-mpris)를 따른다 |
| swipe | 세 손가락 왼쪽, 오른쪽 | 포커스가 옮겨 갔다 돌아온다(끝 칸이면 반대쪽) |
| overview | 아래 엣지 40 mm | 오버뷰 |
| dock | 아래 엣지 15 mm | 독 |
| panel | 위 엣지 가운데 끌기, 탭 머리에서 옆으로 두 번, 달력 탭 탭, 아래 탭 | 알림 → 달력 → 시스템 → 달력, 닫힘 |
| control-center | 위 엣지 오른쪽 끌기, 아래 탭 | 열리고 닫힘 |
| pinch | 네 손가락 모으기 | 오버뷰 |
| long-press | 가운데 0.8초 | 스크린샷만(아래 표) |
| traces | 기록한 `edge-bottom-home-1`, `edge-bottom-dock-1`(패널이 바로 서 있고 세로로 긴 패널일 때만: trace의 점은 패널의 비율이라, 가로로 넓은 패널에서는 같은 끌기가 처음에 위보다 옆으로 더 가서 엣지가 아니다) | 홈, 독 |
| rotation | 센서 훅으로 `left-up`(이미 90이면 `normal`), 돌아간 화면의 위 엣지 끌기, 원래 방향으로. 회전 잠금이거나 센서를 따르지 않으면(키보드를 편 자세) 건너뛴다 | 출력 회전이 바뀌고 회전 애니메이션이 끝나며, 돌아간 좌표의 터치가 패널을 연다 |
| screen-power | `screen-power` 끄기 2초, 켜기(그새 `lock.after_off`로 잠겼으면 logind로 푼다) | 꺼진 동안 프레임 0~1개, 켜면 다시 그린다 |
| vt | `sudo chvt`로 다른 VT(`--vt`, 기본 1, 지금이 1이면 2) 2초, 돌아오기 | 떠난 동안 프레임 0~1개, 돌아와서 다시 그리고 디스플레이가 켜져 있다 |
| lock | 자체 잠금: `subline msg action lock`, 스크린샷(`own-lock`), `loginctl unlock-session`. 다음에 `subline-check lock --seconds 4` | 상태가 `power.lock = locked`, `holder = own`이고 logind로 풀린다(logind 세션이 없거나 `lock.command`가 있으면 자체 잠금은 정보로 건너뛴다). 클라이언트로 잠기고, 그동안 IPC 셸 동작이 거절되고, 4초 뒤 풀린다 |
| perf | | 느린 프레임(주사 간격을 넘긴 일)이 5% 이하 |
| restore | 연 창을 `close-window`로 닫고 mpv를 끝낸다. 패널·독·오버뷰를 닫고 처음 격자·칸·보기(오버뷰도)로, 열려 있던 control center·패널·독을 다시 열고 한글이었으면 한글로, 화면이 꺼져 있었으면 다시 끈다. perf를 원래대로 | 창 목록, 보기, control center, 패널, 한/영이 처음과 같고 패널 회전도 같다. `session.json`이 다르면 적는다 |
| relock | 처음에 잠겨 있었으면 `loginctl lock-session` | 다시 잠긴다 |

VT 바꾸기의 프레임 확인과 perf 기준은 기기의 세션(dmabuf를 내놓고 headless 디스플레이가 없는 것)에서만 판정한다. 화면을 끈 동안은 시험용 컴포지터도 기기처럼 그리지 않으므로 화면 끄기의 프레임은 어디서나 판정한다. VT 바꾸기는 기기의 세션이 아니면 하지 않는다(시험용 컴포지터 밑에서 VT를 바꾸면 주인의 화면을 가져간다). mpv에는 출력 방식을 정해 준다: dmabuf가 있으면 Wayland GPU 문맥, 없으면 공유 메모리. 맡겨 두면 GPU가 안 될 때 mpv가 drm 문맥으로 내려가 패널을 직접 잡으려 한다.

운전 단계를 기기 밖에서 시험할 때는 headless subline에 `--via replay`로 돌린다: 같은 trace를 IPC `replay`로, 키를 IPC `key`로 넣는다. uinput만 빠진다(그것은 아래 자체 시험이 본다).

```sh
rt=$(mktemp -d /tmp/sl.XXXX); export XDG_RUNTIME_DIR=$rt XDG_CONFIG_HOME=$rt XDG_STATE_HOME=$rt
dbus-run-session -- sh -c 'subline --headless=1904x3040@2 --touch-rotation=0 --notifications --physical-keyboard & sleep 2;
  subline-check live --intrusive --via replay --skip vt --out /tmp/drive'
```

### 검사 훅

기기에만 있는 경로를 하드웨어 없이 지나게 하는 IPC다([셸 인터페이스](design/ipc.md)).

- `sensor <normal|left-up|bottom-up|right-up>`: iio-sensor-proxy가 알린 것처럼 가속도계 값을 넣는다. 센서를 따르는 동안(`state`의 `auto_rotate`: 회전 잠금이 아니고 `display.auto_rotate`가 허락한다)이면 내장 패널이 돈다. `rotation-lock on|off|toggle`은 회전 잠금이다(`tests/rotation.rs`). DRM에서는 회전 애니메이션(캡처와 셰이더), 출력 회전, 터치 회전이 실제로 돈다.
- `backlight [value]`: 백라이트의 값을 읽거나(`value/max`와 슬라이더·키의 하한) 그 값으로 바로 둔다. 하한 밑, 0도 된다(설정 앱의 아주 어둡게가 이것을 쓴다). headless는 가짜 백라이트(`machine/sys/class/backlight/…`)를 읽고, 시스템 버스가 없어 파일은 쓰지 않는다. `state`의 `brightness`로 확인한다.
- `light <lux>`: iio-sensor-proxy의 `LightLevel`처럼 조도를 넣는다. `display.auto_brightness`가 켜져 있으면 밝기가 따라간다. 상태의 `auto_brightness`(조도, 목표, 사람의 조정)와 `brightness`로 확인한다. 상태의 `color`는 야간 조명이 켜졌는지, 지금 행렬과 목표(1000분의 1), 반전, 바뀌는 중인지, 디스플레이마다 어디서 하는지(`ctm`·`lut`·`shader`·`none`)를 보인다.
- `touchpad {gesture, time_us}`: libinput의 터치패드 제스처 하나(`swipe-begin {fingers}`, `swipe-update {dx, dy}`, `swipe-end {cancelled}`, `pinch-*`, `hold-*`). `time_us`로 손가락의 빠르기를 정한다.
- `pad-scroll {dx, dy}`: libinput의 두 손가락 스크롤 하나(둘 다 0이면 손가락을 뗀 끝). `pad-contacts {size, at}`(headless만): 가로·세로 `size` mm인 터치패드 위 손가락들의 자리(mm), 이벤트 노드의 한 보고처럼. 둘로 가장자리에서 스크롤 잇기(`touchpad.edge_continue`)를 터치패드 없이 지난다(`tests/touchpad.rs`: 앱까지 가는 길, 끝을 보내는 차례를 GTK·Chromium·Firefox가 던지는 규칙에 넣어 본 것, `pad-log`). 시간에 걸린 판정(멈춤, 기다림, 속도, 무엇이 끝내는지)은 시각을 넣는 `subline-gesture`의 단위 시험이 본다.
- `switch {switch: lid|tablet-mode, on}`: libinput 스위치처럼 덮개를 닫거나(on) 열고, 태블릿 모드를 켜고 끈다. 덮개는 다음 루프에 디스플레이를 다시 정한다(`outputs`로 확인). 태블릿 모드는 한 번이라도 넣으면 그 기기에 스위치가 있는 것으로 센다: 끄면 내장 패널이 바로 서고 센서를 따르지 않는다. `subline msg switch lid|tablet-mode on|off`.
- `screen-power on|off`: 전원 키의 `off`와 같은 화면 끄기(`lock.after_off` 뒤 잠근다)와 켜기. 전원 키(`device-key 116`)는 `power.key`대로 한다(기본: 끄고 잠근다).
- `power`(headless에서만): 전원 정책의 시계 앞당기기, logind 흉내(PrepareForSleep, 세션의 Lock·Unlock), 충전기, 자체 잠금 풀기·깨뜨리기. 시험이 기다리거나 재우지 않고 비밀번호를 모르게 한다(`tests/power.rs`, `tests/lock.rs`, [전원 상태](design/power.md#자체-잠금-화면-잠정)). 비밀번호 검사는 headless에서 `SUBLINE_TEST_PASSWORD`가 대신하고, `SUBLINE_TEST_CHECK_DIES`가 있으면 검사 스레드가 답 없이 죽는다(틀린 비밀번호로 끝나야 한다).
- `device-key <evdev>`: 시스템 키를 누르고 뗀다. 음량(115·114·113), 밝기(225·224·243), 마이크(248), 미디어(164·163·165·166·200·201). `state`의 `osd`(보이는 OSD), `brightness`(셸이 아는 백라이트, 1000분의 1)로 확인한다.
- 이벤트 `feedback {kind: sound|haptic, name, on}`: 울릴 차례인 효과음과 진동 패턴마다, 설정이 켜져 있는지와 함께. 소리를 내지 않고 효과를 확인한다.
- `state`의 `idle_ms`(주인의 마지막 입력부터), `screen_off`, `rotation_lock`.
- `inputs`: libinput 장치와 터치스크린마다 닿는 디스플레이.
- `home-apps`: 홈이 보이는 동안 아이콘의 자리. 검사는 손가락처럼 그 가운데를 탭한다.
- `close-window <id>`: 검사가 연 창만 닫는다.

### 주입기

`subline-check inject`는 `/dev/uinput`으로 멀티터치 터치스크린(MT 프로토콜 B, 슬롯 10개, `INPUT_PROP_DIRECT`)과 키보드를 만든다. 터치스크린의 축은 기기의 패널(`NVTCapacitiveTouchScreen`, 0..19039 × 0..30399)을 그대로 베끼고, 패널이 없으면 `--axes WxH`(기본 1904x3040)다. uinput 장치는 USB가 아니므로 subline은 패널의 것처럼 내장 디스플레이에 놓는다(`touch_display_of`). 내장 디스플레이가 꺼져 있으면 패널의 터치처럼 버려진다. 따로 설정은 필요 없다.

- 입력: 기록한 trace(패널 원래 좌표 0..1, 기록된 시각 그대로), 합성 제스처(탭, 길게 누르기, n손가락 스와이프, 엣지 끌기, 모으기·벌리기; 보이는 화면의 비율과 mm로 적고, 패널이 돌아 있으면 그만큼 되돌려 원래 좌표로 바꾼다), 키 조합(`alt+F11`), 글자.
- `serve`는 표준 입력의 JSON 줄(`{"play": 파일}`, `{"keys": [...]}`, `{"text": "..."}`)을 받아 줄마다 `ok`로 답한다. 장치를 한 번만 만들어 libinput이 한 번만 본다.
- 권한: `tools/check/install.sh`가 udev 규칙(`/etc/udev/rules.d/72-subline-check.rules`)을 깔아 `input` 그룹이 `/dev/uinput`을 쓰게 한다. 그 그룹의 사용자는 주인처럼 키와 터치를 넣을 수 있게 된다(이미 모든 키를 읽을 수 있는 그룹이다). 규칙이 없으면 검사는 `sudo -n`으로 주입기를 띄운다. `/etc`를 손으로 쓰지 않는 곳(NixOS)에서는 규칙이 `/run/udev/rules.d`에 놓여 다음 부팅까지다(그 그룹에 사용자가 없으면 `sudo -n` 쪽으로 돈다).
- 격리: `--isolated`로 만든 장치는 같은 규칙이 `ID_SEAT=seat-subline-check`에 앉힌다. seat0의 세션(살아 있는 subline의 libinput)은 그것을 열지 않고, 노드를 직접 연 리더만 본다. `tools/check/inject-selftest.sh`가 이것으로 주입기 자체를 시험한다: 장치를 만들고, 살아 있는 subline이 열지 않았는지 확인한 뒤(열었으면 아무것도 넣지 않고 멈춘다) `libinput debug-events`로 읽어 탭의 자리, 기록한 trace의 길이(5% 안), 키 차례를 맞춰 본다. 모든 키보드를 잡는(EVIOCGRAB) 리매퍼(kanata, keyd)는 격리한 키보드도 잡아 그 키를 seat0의 세션에 다시 내므로, 그 설정에서 `subline-check isolated keyboard`와 `subline-check isolated usb keyboard`를 빼 둔다(kanata는 `linux-dev-names-exclude`). 빠뜨리면 키만 오지 않아 이 시험과 DRM 검사의 uinput·live가 실패한다. 주입기는 키를 치기 전에 제 키보드가 다른 프로그램에 잡혔는지(EVIOCGRAB가 EBUSY) 보고, 잡혔으면 치지 않고 "held by another program … 5355:0001" 오류로 멈춘다: 키가 주인의 세션으로 새지 않는다(2026-11-24, keyd의 `ids = *`가 잡고 있었다).

uinput 키보드가 있는 동안 subline은 물리 키보드가 붙었다고 본다(화상 키보드가 저절로 뜨지 않는다). 운전 단계가 끝나면 장치가 사라져 원래대로다.

`--isolated --usb`로 만든 장치는 DRM 검사의 규칙(`73-subline-drm-check.rules`)이 `ID_BUS=usb`를 붙여 USB 터치 모니터처럼 `[touch] output`의 디스플레이에 놓인다. `subline-check live --isolated`는 운전 단계의 장치를 격리해 만든다: 검사 시트의 subline(아래 DRM 검사)만 그것을 받는다.

## DRM 검사

`tools/drm-check.sh`는 주인의 세션(seat0, 패널의 카드)을 건드리지 않고 진짜 `--drm` 백엔드를 시험한다. 언제든 돌려도 된다: 주인의 화면·입력·센서에 닿지 않고, 소리(`SUBLINE_SOUND_CMD=true`, 화상 키보드의 키 소리도 이것으로 끈다)와 진동(다른 시트의 모터는 열지 않는다)도 없다.

```sh
tools/drm-check.sh                  # 준비, 시험, 정리, ~/subline-checks/<시각>-drm/report.md
tools/drm-check.sh --no-live        # 운전 단계 전체(약 1분)는 빼고
tools/drm-check.sh -- uinput        # cargo test의 거르기
tools/drm-check.sh setup            # 카드와 규칙만 (손으로 띄워 볼 때), teardown으로 치운다
```

- 준비: udev 규칙 둘(`tools/check/72-subline-check.rules`, `73-subline-drm-check.rules`)을 `/run/udev/rules.d`에 깔고(`/etc/udev/rules.d`에 같은 것이 없을 때만, 정리할 때 다시 뺀다. `/etc`가 읽기 전용인 NixOS에서도 같다), 도는 동안만 카드·`/dev/uinput`·격리 장치를 돌린 사용자의 것으로 하는 규칙(`74-subline-drm-check-owner.rules`)을 만들어 같이 두고, `vkms`를 `create_default_dev=0`으로 올리고(이미 올라 있었으면 그대로 두고 내리지도 않는다), configfs에 `/sys/kernel/config/vkms/subline-check`를 만든다: CRTC 셋, 각각 주 평면과 커서 평면, 인코더, 커넥터. Virtual-1은 내장 패널 자리(`SUBLINE_BUILTIN_CONNECTOR`), Virtual-2·3은 모니터로 처음엔 빠져 있다. 커넥터의 `status` 파일은 사용자에게 넘겨 시험이 sudo 없이 꽂고 뺀다. 규칙이 카드를 `ID_SEAT=seat-subline-check`에 앉히고 `master-of-seat`·`uaccess`를 떼므로 seat0의 세션과 logind는 그 카드를 보지 않는다. 카드가 그 시트에 앉지 않았으면 아무것도 띄우지 않고 멈춘다.
- 시험마다 `subline --drm --drm-device=/dev/dri/cardN --seat=seat-subline-check --no-session-env`을 사용자로 띄운다(`LIBSEAT_BACKEND=noop`: 준비가 준 소유권으로 노드를 직접 연다, `video`·`input` 그룹이 아니어도 된다. vkms에는 다른 마스터가 없어 DRM 마스터가 된다). `XDG_RUNTIME_DIR`·설정·상태·`HOME`은 시험의 임시 폴더, 세션 버스는 시험의 것이다. 진짜 가속도계는 주인의 것이라 `SUBLINE_ACCELEROMETER=off`로 잡지 않고, 시험은 IPC `sensor`로 방향을 넣는다.
- 기기에 달린 것: 모든 키보드를 잡는 리매퍼(keyd의 `[ids] *`, kanata)는 검사 시트의 키보드도 잡아 키가 닿지 않는다(`uinput_touch_and_keys_on_its_seat_reach_it`, live의 `search`·`mpv`). 그 설정에서 주입기의 장치(`5355:0001`, keyd면 `-5355:0001`)를 뺀다. live의 `media`는 mpv의 MPRIS 플러그인(mpv-mpris)이 있어야 한다. vkms를 GPU가 그려 주지 않는 기기(llvmpipe)에서는 live의 `idle-perf`·`perf`를 건너뛴다.
- 커널 쪽 확인은 `sudo -n cat /sys/kernel/debug/dri/N/state`(커넥터 → CRTC, CRTC의 `active`와 모드)다. sudo가 안 되면 그 확인만 빼고 알린다.
- 결과: `report.md`(시험마다 ok/FAILED와 잰 값: 프레임 수, 간격, 스크린샷 차이), `cargo-test.txt`, `shots/`, 실패한 시험의 컴포지터 로그 `logs/`, 운전 단계의 `live/report.md`.

| 시험 | 하는 것 | 확인 |
| --- | --- | --- |
| card and seat | 띄우기 | Virtual-1이 내장·주 디스플레이로 1024x768@60, KMS에서 켜짐. 다른 누구도 카드를 열지 않았고 subline은 다른 카드와 seat0의 입력 노드를 열지 않았다 |
| vblank | 패널과 모니터에 창 하나씩, 그다음 `es2gears_wayland` 하나씩 | 새것 없는 창도 2초에 90~130번 프레임 콜백, GL 창이 있으면 출력마다 2초에 110번 넘게 flip하고 간격이 8.4 ms 아래이거나 33.4 ms 넘는 일이 거의 없다. 간격은 vblank 이벤트가 가진 커널의 시각 사이다(2026-10-15 전에는 이벤트를 처리한 때라, 한 디스플레이를 그리느라 늦게 처리한 이벤트 다음 것이 8.4 ms 아래로 보여 두 번에 한 번 실패했다) |
| gamma | 창 하나, 야간 조명 3000 K, 흑백, wlr-gamma-control 클라이언트 둘 | vkms는 CTM 없이 GAMMA_LUT(256)만 있다: 야간 조명이 CRTC의 GAMMA_LUT 블롭(카드에서 읽는다)에 이득으로 들어가고(`path` = `lut`), 흑백이면 셰이더로 가고 LUT가 비며, 화이트 포인트의 곡선은 같은 LUT에 이득보다 앞에 구워지고(`curve` = `lut`) 흑백이면 함께 셰이더로 가며, 둘째 클라이언트는 `failed`, 클라이언트의 램프가 LUT가 되고 야간 조명을 켜면 곱해지며, 놓으면 빈다. 속성 커밋에 걸린 시간을 적는다 |
| hotplug | Virtual-2 꽂기, 거기 창, 빼기, 다시 꽂기, Virtual-3 | 모니터가 패널 오른쪽, 빼면 그 격자가 패널로 와서 기다리고 KMS에서 꺼짐, 다시 꽂으면 돌려받음, 셋이면 CRTC 셋 |
| mirror | Virtual-2를 Virtual-1의 거울로, 다시 따로, Virtual-1 끄기 | 거울은 자리가 없고 KMS에서 켜져 있으며 그림이 같다(평균 차 4 아래), 모니터만 남으면 셸을 그린다 |
| modes | Virtual-2를 1920x1080, Virtual-1을 800x600, 빼고 꽂기, 컴포지터 다시 띄우기 | KMS의 모드, 스크린샷 크기, `displays.toml`로 다시 꽂아도 새 세션에서도 같은 모드 |
| dpms | `screen-power off`, `on` | KMS에서 CRTC가 꺼지고 프레임 0~1개, 켜면 다시 켜지고 그린다 |
| readback | 단색 창 | IPC 스크린샷과 셸의 스크린샷(둘 다 GLES로 읽어 옴, pixman은 `--gpu` 없는 headless뿐)에서 창의 색, 둘의 차, grim(wlr-screencopy)과 IPC의 차가 평균 8 이하 |
| sensor | IPC `sensor`가 `left-up`, `normal`을 넣음 | 패널 출력이 90으로 돌고 회전 애니메이션(캡처와 층)이 오류 없이 끝나며, 두 스크린샷이 세워진 768x1024로 같다. KMS 모드는 그대로 |
| tablet-mode | `inject --isolated serve`의 `tablet-mode`(검사 시트의 uinput 스위치 `SW_TABLET_MODE`: 켜진 채로 생기고, 꺼지고, 다시 켜진다), 그때마다 IPC `sensor` | 켜진 채로 온 스위치는 libinput이 장치를 잡을 때 알리고 패널은 센서를 따른다. 꺼지면 `auto_rotate`가 내려가고 패널이 바로 서며 `sensor`에 돌지 않는다. 다시 켜면 돈다 |
| uinput | `inject --isolated serve` | 검사 시트의 터치스크린과 키보드를 libinput이 보고 패널에 놓으며, 위 엣지 끌기가 패널을 열고, 홈 검색에 친 글자가 아이콘을 줄인다 |
| pen | `inject --isolated serve`의 `pen-device`, `pen-stroke` | 검사 시트의 uinput 펜(화면에 바로 닿는 태블릿, 필압·기울기)을 libinput이 보고 tablet-v2 창에 알리며, 133 Hz의 원 400개 표본이 모두 보인다. 커널 시각 → vblank의 구간 값과 놓친 프레임을 적는다(프레임 콜백에서 그리는 창과 표본마다 그리는 창). p90이 다섯 프레임을 넘으면 실패 |
| usb touch | `[touch] output = "Virtual-3"`, `inject --isolated --usb serve` | 터치스크린이 Virtual-3에 놓이고 거기서 끈 엣지가 그 디스플레이에서 패널을 연다 |
| lock | `subline-check lock --seconds 3` | 잠기고 패널에 잠금 표면이 그려지며 풀린다 |
| restart | `restart` | PID가 같고, 패널이 KMS에서 다시 켜지며, 카드를 쥔 디스크립터 수가 전과 같다(옛 이미지의 것이 닫혔다). 새 창에 프레임 콜백이 다시 온다(60개가 10초 안에, 박자는 vblank 시험이 본다), 새 이미지가 감지기 값으로 패널을 돌린다, 알림 이름을 다시 잡는다. noop 백엔드라 logind의 `TakeControl`·`ReleaseControl`은 지나지 않는다 |
| pause | | 건너뜀: 아래 표 |
| live | 운전 단계 전체(`live --intrusive --isolated --skip vt,journal,traces`), 패널을 2560x1600으로 | 운전 단계의 표가 모두 통과. vt는 seat0의 화면을 가져가고, journal은 주인의 로그이며, traces는 기기의 세로 패널에서 기록한 것이라 뺀다 |

DRM 검사로 찾은 것(2026-10-13): 작은 디스플레이(1024x768이나 800x600을 배율 2로)에서 오버뷰의 맞춤 영역과 홈의 앱 영역이 음수 크기가 되어 컴포지터가 패닉했다(headless 회귀 시험 `displays::a_small_display_draws_every_view`). 돌아간 출력의 IPC 스크린샷이 모드 크기로 잘렸다(`hooks::a_sensor_reading_turns_the_panel`).

### 언제 돌리나

- udev 백엔드(`udev/`), 출력 적용(`outputs.rs`, `displays.rs`), 프레임 박자(`frame.rs`), 회전·스크린샷·화면 복사, 입력 장치 매핑을 고쳤을 때, 기기에 설치하기 전에.
- 커널을 바꾼 뒤(vkms, configfs, debugfs가 그대로인지).

## 설치하지 않고 내 세션에 넣기

`tools/dev/swap.sh`(2026-10-21): 컴포지터와 설정 앱의 release 빌드를 `$XDG_STATE_HOME/subline/dev/<커밋>[-dirty-<시각>]/`로 복사하고 살아 있는 세션을 그 파일로 [제자리에서 다시 시작](#제자리-다시-시작)한다. 손맛을 볼 때 설치(NixOS면 시스템 재빌드)를 건너뛴다. 다시 로그인하면 설치된 것으로 돌아오므로, 깨진 빌드도 로그인 한 번이면 원래대로다. 개발 이미지로 돈다는 것을 화면에 보이지 않는다(2026-10-21 사람): `/proc/<pid>/exe`로 안다. 세션(`--drm`)은 제 바이너리 옆에 `subline-settings`가 있으면 그 디렉터리를 PATH 맨 앞에 두므로(2026-10-27), 거기서 띄운 설정 앱과 `subline msg`도 같은 빌드다. NixOS에서는 설정 앱을 패키지의 감싸개(wrapGAppsHook4)처럼 GTK의 GSettings 스키마 디렉터리를 `XDG_DATA_DIRS`에 넣는 스크립트로 감싼다(개발 셸의 `SUBLINE_SCHEMAS`): 없으면 색 고르기 대화상자가 스키마를 못 찾아 앱이 죽는다. 복사본은 셋(과 지금 도는 것)만 남긴다.

- NixOS에서는 개발 셸 밖에서 cargo 빌드가 libEGL을 찾지 못한다(`nix/package.nix`의 `postFixup`이 rpath를 넣기 때문이다). 그래서 복사본에 개발 셸의 `SUBLINE_RPATH`(패키지와 같은 목록)를 `patchelf --add-rpath`로 넣는다. 개발 셸 밖에서 부르면 스스로 `nix develop`으로 다시 들어간다.
- 세션이 `restart <바이너리>`를 알아야 한다: 이 기능이 든 빌드를 한 번은 설치하고 다시 로그인한다. NixOS에서는 `install.sh --flake <dir>`이 전환한 뒤 세션을 그 시스템의 바이너리로 다시 시작한다([설치](install.md#nixos--flake)). `/proc/<pid>/exe`로 확인한다.
- `--no-build`는 마지막 release 빌드를 그대로 넣는다. `eval "$(tools/try.sh env)"` 뒤에 부르면 그 headless에 넣는다(이 도구를 시험할 때).

### 가장자리 스크롤의 기록

가장자리에서 스크롤 잇기(`touchpad.edge_continue`, [입력](design/input.md))의 손맛은 사람의 것이지만, 무엇이 일어났는지는 기록이 말한다. 다시 로그인하지 않고 켜고 끈다(`perf`와 같은 자리, 끄면 드는 것이 없다. 메모리에 마지막 60000줄, 이어진 스크롤 50개).

```
subline msg pad-log on                 # 켜면 새로 시작한다
(터치패드로 써 본다)
subline msg pad-log status             # 이어진 스크롤마다 한 줄
subline msg pad-log dump ~/pad.jsonl   # 모든 것을 JSON 줄로 (파일을 주지 않으면 ./subline-pad.jsonl)
subline msg pad-log off
```

`status`의 한 줄: 시작한 때, 앞선 손가락에서 가장자리까지(mm), 이어진 속도(px/s와 줄/초), 이어진 시간과 거리, 무엇이 끝냈는지(`lifted`, `moved`, `more-fingers`, `libinput-stop`, `taken`)와 그때 멈춘 자리에서 손가락이 움직인 거리, 앱이 끝(`axis_stop`)을 들은 때(마지막으로 이어진 스크롤에서 몇 ms 뒤)와 그 앞 200 ms에 앱이 받은 스크롤(0에 가까워야 앱이 던지지 않는다).

덤프의 줄(`t_ms`는 입력 이벤트의 시계, `ev`가 종류):

| `ev` | 무엇 |
| --- | --- |
| `on` | 켠 때의 터치패드(이름, 크기 mm, 읽히는지)와 설정(px/s로) |
| `frame` | 터치패드의 한 보고: 손가락들의 자리(mm, 왼쪽 위에서) |
| `axis` | 앱에 보낸 스크롤 하나. `from`이 `fingers`(libinput의 손가락 스크롤), `continue`(이어진 것), `settle`(끝 앞의 보이지 않는 셋) |
| `rest` | 손가락이 `wait_ms` 동안 멈췄다: 자리, 축, 가장자리까지 거리, 판정(`goes`와 속도, `outside`: 구역 밖, `no-scroll`: 스크롤 중이 아님) |
| `end` | 이어지던 것이 끝났다: 까닭, 손가락의 자리, 멈춘 자리에서 움직인 거리, 이어진 시간과 보낸 양 |
| `stop-held` · `stop-dropped` · `stop-sent` | libinput의 끝을 미뤘다 · 손가락이 다시 스크롤해 보내지 않았다 · 앱에 보냈다(`after_ms`, `late_px`, `settled`) |

읽는 법: "빠르다"거나 "느리다"면 `rest`의 `speed`(설정 `edge_continue_lines_s`에 20을 곱한 px/s)와 `axis`의 `continue`가 실제로 간 양, "튄다"면 `end` 앞뒤의 `axis`(끝 직전에 값이 커졌는지, `end` 뒤에 `fingers`가 얼마나 왔는지)와 `stop-sent`의 `late_px`, "시작이 안 된다"면 `rest`의 `verdict`와 `to_edge_mm`(줄이 없으면 `wait_ms` 동안 0.5 mm 안에 머물지 않은 것이다: `frame`으로 본다), "저절로 끝난다"면 `end`의 `why`와 `moved_mm`.

## 설치한 뒤

에이전트가 기기에서 바이너리를 바꾼 뒤의 차례다. 사람이 할 일은 없다(제자리 다시 시작이 안 될 때만 로그인).

1. 고친 뒤 `tools/session/install.sh`가 release로 짓고 바이너리를 바꾼다. 살아 있는 세션이 바뀐 바이너리를 돌리고 있으면 바로 그 세션을 [제자리에서 다시 시작](#제자리-다시-시작)한다(`subline msg restart`가 새 이미지가 답할 때까지 기다린다). 잠긴 세션은 잠긴 채로 다시 뜬다. 끝 줄이 "runs the installed binary"인지 본다. 새 빌드가 잘못됐으면 `install.sh rollback`으로 직전 빌드로 돌아간다.
2. 다시 시작이 안 되면(이 기능 전의 세션, 다시 시작이 실패해 로그인 화면) 사람에게 Ctrl+Alt+Backspace 뒤 다시 로그인해 달라고 한다(`nautice say -c visual`, 배너만).
3. 새 이미지가 뜨면(`subline msg version`이 답하면) `tools/device-check.sh`를 돌린다. 운전 단계(`--intrusive`)도 바로 돌려도 된다. 잠겨 있으면 풀고 돌린 뒤 다시 잠근다.
4. `report.md`의 실패를 고친다. 보이는 모습은 스크린샷으로 본다.

`install.sh` 자체를 고쳤으면 `tools/session/install-selftest.sh`를 돌린다. mount·PID namespace에서 `/usr`, `/etc`, `/var`를 overlay로 덮고 `systemctl`과 `udevadm`을 기록만 하는 것으로 바꿔, 새 기기(greetd의 원래 설정, GDM)에서 설치, `enable`, `[initial_session]`을 넣은 뒤의 업데이트, `greeter`, `rollback`, `uninstall`까지 돌려 본다. 기기의 파일과 세션에는 닿지 않는다. 세션 다시 시작은 그 안에서 보지 못하므로 기기에서 한 번 `install.sh`로 본다. selftest는 Debian 쪽만 본다(어느 기기에서든 `SUBLINE_INSTALL_DISTRO=debian`). `install-nixos.sh`를 고쳤으면 NixOS 기기에서 `install.sh --flake DIR -- --override-input subline git+file://$PWD`로 한 번 깔아 본다.

### 제자리 다시 시작

`subline msg restart`(IPC `restart`, 묶을 수 있는 동작 `restart`)는 컴포지터가 같은 프로세스에서 제 바이너리를 다시 exec하게 한다. PID가 그대로라 logind 세션, 그 scope, greetd의 자식이 남고, 로그인 화면을 거치지 않는다. 하는 일과 차례(`restart.rs`):

1. 요청에 먼저 답하고 루프를 멈춘다. 배치(`session.json`)는 저장 지연(1초)을 기다리지 않고 바로 쓴다.
2. 도우미(`PR_SET_PDEATHSIG`로 띄운 xwayland-satellite)를 SIGTERM으로 끝내고 1초까지 기다린다. exec는 죽음이 아니라 그대로 두면 새 이미지의 것과 둘이 된다.
3. 로그아웃할 때처럼 상태를 버린다: DRM은 시작 전의 상태로 되돌리고(콘솔이 잠깐 보일 수 있다), 시트의 이벤트 소스를 루프에서 빼서 libseat 시트를 닫는다(logind 백엔드는 `ReleaseControl`을 동기로 부른다). 루프의 핸들을 쥔 소스가 루프를 살려 두므로 시트는 손으로 뺀다.
4. stdio와 시작할 때 물려받은 것(번호, 장치, inode가 같은 것) 밖의 모든 디스크립터를 close-on-exec로 하고, 처음 시작한 명령줄과 환경에 `SUBLINE_RESTARTED=<Wayland 이름>`을 더해 exec한다. 바이너리는 `/proc/self/exe`가 가리키던 경로다: 설치가 파일을 바꿨으면(링크가 "… (deleted)") 그 경로의 새 파일, 아무것도 없으면 옛 이미지 그대로. `subline msg restart <바이너리>`(IPC `restart-into`)는 그 파일로 간다: 절대 경로의 실행 파일이고, 컴포지터의 사용자나 root의 것이며, 파일과 그 디렉터리를 남이 쓸 수 없어야 한다. 아니면 오류로 답하고 아무 일도 없다(2026-10-21 사람: 이 확인만으로 받는다). 그 뒤의 다시 시작도 그 파일을 쓰고, 다시 로그인하면 설치된 것이 뜬다. 버리기가 5초 넘게 걸리면 다른 스레드가 그냥 exec한다.
5. 새 이미지는 그 변수를 환경에서 지우고 같은 Wayland 이름을 다시 잡는다(IPC 소켓은 PID가 같아 경로도 같다). 시트 열기는 10초까지 다시 해 본다(logind가 옛 컨트롤러가 간 것을 아직 못 봤을 때). 세션이 활성인데 15초 안에 pageflip이 하나도 없으면 오류로 끝난다: greetd가 로그인 화면을 보이고, 검은 화면에 멈춰 있지 않는다. 옛 이미지가 띄운 앱은 새 이미지의 자식으로 남아 끝나는 대로 거둔다.
6. 클라이언트는 연결을 잃고 끝난다. 배치 복원이 앱을 다시 띄워 제자리에 놓는다(`--drm`이나 `--session`). 새 로그인이 아니므로 `grid.start`와 상관없이 디스플레이마다 보이던 격자와 칸, 포커스된 창으로 돌아온다(2026-11-10).

정한 것 \[잠정\]: Wayland 소켓은 넘기지 않고 같은 이름으로 다시 만든다(클라이언트는 어차피 끊긴다). 잠긴 세션을 다시 시작하면 새 이미지는 자체 잠금(또는 `lock.command`)으로 잠긴 채 뜬다(잠근 클라이언트는 연결과 함께 사라지므로, 옛 이미지가 `SUBLINE_RESTARTED_LOCKED`로 알린다). 잠금은 첫 IPC 답보다 먼저 걸린다. xwayland-satellite가 SIGTERM에 Xwayland의 잠금 파일을 남기면 새 이미지는 다음 빈 X 디스플레이를 쓴다.

**logind의 길.** DRM 검사(noop 백엔드)는 디스크립터가 닫혀 DRM master가 새 이미지로 넘어가는 것까지만 본다. 기기 세션은 logind 백엔드이고, systemd 257과 libseat 0.9.1의 소스로 본 차례는 이렇다:

- logind는 세션 컨트롤러를 D-Bus 연결의 고유 이름으로 쥐고(`sd_bus_track`) 연결이 끊기면 `session_drop_controller`로 놓는다. 명시적인 `ReleaseControl`도 같은 함수다: 장치를 모두 풀고(DRM은 master를 떨구고, evdev는 revoke) VT를 텍스트 모드·자동 전환으로 되돌린다(`session_restore_vt`).
- `TakeControl`은 같은 세션의 소유자면 받고, 다른 컨트롤러가 있으면 `force=false`(libseat가 늘 이것)로는 EBUSY다. 세션은 libseat가 `XDG_SESSION_ID`나 PID로 찾으므로 PID가 같은 새 이미지는 같은 세션을 연다. 새 컨트롤러는 VT를 다시 그래픽 모드로 바꾼다(`session_prepare_vt`).
- subline은 exec 전에 시트를 닫아 `ReleaseControl`을 기다려 받으므로, 새 이미지의 `TakeControl`이 먼저 오는 경쟁은 없다. 시트를 닫지 못하고 exec하면(버리기가 걸려 다른 스레드가 exec했을 때) 연결이 끊긴 것을 logind가 볼 때까지 EBUSY일 수 있어 10초 동안 다시 해 본다.
- 세션의 fifo(pam_systemd가 CLOEXEC로 dup한 것)는 greetd의 PAM 프로세스가 쥐고 subline에는 없어서, 디스크립터를 닫아도 세션이 끝나지 않는다.
- 위험: VT가 텍스트 모드로 돌았다 오는 사이 콘솔이 잠깐 보인다. 세션이 다른 VT에 있을 때 다시 시작하면 새 이미지는 비활성 세션으로 뜨고 화면은 돌아왔을 때 켜진다(첫 프레임 감시는 활성일 때만 센다). 새 이미지가 시트나 카드를 못 얻으면 오류로 끝나 greetd의 로그인 화면이 뜬다. 처음 몇 번은 아래로 확인한다.

**처음 실기기에서 돌릴 때 확인할 것.** 이 기능이 들어가기 전의 세션은 `restart`를 모르므로 처음 한 번은 다시 로그인해야 한다. 그 뒤 주인이 손을 뗐을 때 `tools/session/install.sh`(또는 `subline msg restart`)를 하고 에이전트가 스스로 맞춰 본다:

| 확인 | 어떻게 |
| --- | --- |
| 같은 프로세스, 새 바이너리 | 전후의 `pgrep -u $USER -x subline`이 같고, `readlink /proc/<pid>/exe`에 "(deleted)"가 없다 |
| 같은 로그인 세션 | `loginctl show-session <id> -p State -p Active -p Type`이 `active`, `yes`이고 Type과 세션 id가 전과 같다(greetd 세션은 `tty`) |
| 시트를 다시 잡았다 | `~/.local/state/subline/session.log`에 `restart: exec`, `restarted`가 있고 `the seat is not free yet`나 `no frame shown`이 없다. `journalctl -b -u systemd-logind`에 그 시각의 오류가 없다 |
| 화면이 그린다 | `subline msg perf on`, 2초 뒤 `perf status`의 프레임 수가 0이 아니다. `subline msg screenshot`이 셸을 보인다 |
| 입력 | `subline msg inputs`가 터치스크린과 키보드를 전처럼 보인다(revoke된 옛 디스크립터가 아니라 새로 연 것) |
| 도우미가 하나씩 | `pgrep -P <pid> -a`에 xwayland-satellite 하나 |
| 앱이 돌아왔다 | `subline msg state`의 창이 다시 시작하기 전의 `session.json`과 같은 자리 |
| 환경 | `systemctl --user show-environment`의 `WAYLAND_DISPLAY`가 같은 이름. 새 이미지가 `subline-session.target`을 멈췄다 다시 시작해 자동 시작(polkit 에이전트)이 새 디스플레이로 다시 떴다(`device-check`의 `quiet/session`) |

사람에게는 VT가 텍스트로 돌았다 오는 깜박임이 거슬리는지만 묻는다.

### 직접 스캔아웃

창의 버퍼가 합성 없이 디스플레이의 평면에 바로 올라가는지는 `subline msg perf on`, 재현, `subline msg perf status`의 `direct scanout (frames)` 줄로 본다: 커서를 뺀 요소가 평면에 올라간 프레임, 버퍼 형식이 어느 평면에도 맞지 않아 그린 프레임, 평면에 올리다 실패해 그린 프레임의 수다. `device-check`의 perf 단계도 같은 수를 적는다. headless에는 평면이 없어 늘 0이다.

보기가 움직이는 동안(카메라, 칸, 손가락이 잡은 줌)은 평면을 쓰지 않고 다 그린다(`view_moving`, 커서 평면은 그대로). mn56(AMD Phoenix, 1920×1080@60)의 살아 있는 세션에서 칸을 오갈 때 평면에 올라가 있거나 막 내려온 프레임은 간격이 33 ms였고 그 밖의 프레임은 16~17 ms였다. 작업은 3 ms대라 프레임 안의 일이 아니라 평면 구성을 바꾸는 커밋이 다음 vblank를 놓친 것으로 본다. 이동의 앞머리에 2~4 프레임이 빠졌다.

2026-10-29 태블릿(DSI, Adreno)에서 `mpv --fs --vo=gpu`(1920×1080 시험 영상)로 잰 것:

| 화면 방향 | 창 표면의 종류 | 평면에 올라간 프레임 | GPU 그리기 p50 |
| --- | --- | --- | --- |
| 90°(가로) | 무엇이든 | 0 / 684 | 0.20 ms |
| 0°(세로) | `Unspecified`(전) | 0 / 450 | 0.26 ms |
| 0°(세로) | `ScanoutCandidate`(지금) | 255 / 353 | 0.11 ms |

- 이 기기의 평면은 0°와 180°로만 돈다(`drm_info`의 `rotation`). 화면이 90°·270°면 버퍼를 돌려야 해서 어느 창도 평면에 올라가지 않는다. 버퍼를 미리 돌려 그리는 앱(`wl_surface.set_buffer_transform`)이면 될 수 있다.
- Smithay는 `Kind::ScanoutCandidate`인 요소만 오버레이 평면에 올리고, 기본 평면에는 화면과 같은 형식의 버퍼만 올린다. 창 자신의 표면은 `ScanoutCandidate`이고 팝업은 아니다(`render::surface_elements`).
- `mpv --vo=dmabuf-wayland`는 소프트웨어 디코딩 프레임을 dmabuf로 올리지 못해 이 시험에 쓰지 않는다.

같은 날 mn56(AMD Phoenix, DP-1 1920×1080, 회전 없음)에서 같은 시험:

| 무엇이 있었나 | 평면에 올라간 프레임 | 평면에 올리다 실패 | GPU 그리기 p50 |
| --- | --- | --- | --- |
| 화면 셰이더(`[shaders] chain`) 켬 | 0 | 0 | 0.32 ms |
| 셰이더를 비켜 둠, 창 표면이 후보 | 0 | 443 / 537 | 0.28 ms |
| 더해 dmabuf 피드백(스캔아웃 tranche) | 0 | 502 / 566 | 0.47 ms |
| 더해 기본 평면에 다른 형식 허용(지금) | 270 / 459 | 33 | 0.04 ms |

- 화면 셰이더가 켜져 있으면 프레임을 오프스크린에 그리므로 평면을 쓰지 않는다(예상대로).
- mpv는 AMD에서 10비트(`AB30`)에 렌더링용 압축(DCC) modifier로 그린다. 그 버퍼는 평면에 올리면 실패한다. 표면이 평면에 올라갔거나 올리다 실패하면 그 표면에 스캔아웃 tranche(디스플레이 평면이 받는 형식과 modifier를 앞세운 dmabuf 피드백)를 보낸다. 받은 mpv는 다른 modifier로 다시 할당한다. 처음 33 프레임의 실패가 그 전이다.
- 화면의 swapchain은 `AR24`라 `FrameFlags::ALLOW_PRIMARY_PLANE_SCANOUT`만으로는 `AB30` 버퍼가 기본 평면에 가지 못하고, AMD의 오버레이 평면은 이 경우 커널의 원자적 검사를 지나지 못했다. `ALLOW_PRIMARY_PLANE_SCANOUT_ANY`로 기본 평면에 그 형식 그대로 올린다(Smithay가 먼저 시험 커밋을 하므로 안 되면 합성으로 돌아간다).
- 커널이 거절하는 까닭은 `echo 0x14 | sudo tee /sys/module/drm/parameters/debug`(atomic·KMS)를 1~2초만 켜고 `dmesg`로 본다(끝나면 0). 옆 칸 창의 그림자 10 px가 화면 끝에 걸쳐 오버레이 후보가 되면 AMD가 "Viewport width 10 smaller than 24"로 거절한다: 그 요소만 합성으로 돌아간다.

### 로그인 없이

바이너리를 바꾼 뒤의 길은 위의 제자리 다시 시작이 먼저다. 그것이 안 될 때(실패해 로그인 화면으로 떨어졌을 때, 이 기능 전의 세션) 로그인을 사람 없이 하는 다른 길은 greetd의 `[initial_session]`이다. greetd는 시작할 때 한 번 이 명령을 그 사용자로 비밀번호 없이 띄우고, 그 세션이 끝나면 평소의 로그인 화면(`[default_session]`)을 보인다.

```toml
[initial_session]
command = "subline-session"
user = "baldur"
```

이것을 켜 두면 에이전트는 바이너리를 바꾼 뒤 사용자 세션을 끝내고(`loginctl terminate-session <id>`) greetd를 다시 시작해(`sudo systemctl restart greetd`, 세션을 먼저 끝내는 까닭은 AGENTS.md) 새 세션에 바로 들어간다. 부팅할 때도 로그인 화면 없이 세션이 뜬다. 그 대가로 기기를 켠 사람은 누구나 주인의 세션을 얻는다. 자체 잠금 화면이 생기기 전에는 잠금도 없다(\[미결\] 자체 잠금 화면). 켤지는 주인이 정한다. 이 레포의 `tools/session/greetd.toml`과 기기의 `/etc/greetd/config.toml`은 바꾸지 않았다.

다른 길은 쓰지 않는다: greetd의 소켓으로 로그인하려면 비밀번호를 알아야 한다.

## GPU headless와 성능 기준선

pixman으로 그리는 headless는 기기의 그리기 경로(GLES, dmabuf, 화면 셰이더, 회전 애니메이션)를 지나지 않고, 기기의 성능은 사람이 세션에서 `subline msg perf`를 켜야 보였다. 둘 다 렌더 노드에서 사람 없이 본다.

### GPU headless

`subline --headless[=WxH[@배율],...] --gpu[=/dev/dri/renderDN]`은 디스플레이마다 GPU의 렌더 노드(주지 않으면 `/dev/dri`의 첫 `renderD*`)에 GLES 렌더버퍼 하나를 두고 그 주사율로 그린다. 렌더 노드는 DRM master도 seat도 필요 없어서 주인의 세션이 도는 옆에서 돈다.

- 프레임은 기기와 같은 `gpu.rs`(`GpuStages::frame`)가 만든다: 셸 요소, 회전 애니메이션(`turn.rs`), 화면 셰이더(`shader.rs`). 렌더버퍼는 패널의 픽셀 그대로이고 출력의 회전을 입혀 그린다(CRTC가 읽는 모양). pixman headless도 같은 모양으로 그린다.
- linux-dmabuf를 그 렌더 노드로 내놓는다. GPU로 그리는 앱(mpv, Firefox, Chromium)이 기기처럼 버퍼를 넘기고, 시험의 `DmabufWindow`(`tests/common/dmabuf.rs`)는 GBM에서 받은 버퍼를 넘긴다.
- `perf`의 render는 GL 호출을 내는 시간, submit은 GPU의 펜스를 기다린 시간이다(기기에서는 pageflip에 넘기는 시간인 자리). 그래서 GPU가 실제로 쓴 시간이 보인다.
- `BackendCaps`: `turn`, `shader`, `dmabuf`가 켜진다. 회전은 기기처럼 애니메이션한다(`sensor` 훅).
- IPC `screenshot`은 기기처럼 셰이더를 거치기 전의 프레임을 새로 그린 것이다(clean, 커서와 함께. GPU에서는 GLES로, 그래서 dmabuf 창도 보인다). `--shown`(`rendition: as-shown`)은 headless에서는 디스플레이의 버퍼가 지금 담은 것(지난 프레임들이 damage마다 덧그린 결과, 셰이더 뒤, 성능 그래프까지, 패널 픽셀)을 읽고, 기기에서는 프레임을 마지막 단계(셰이더)까지 새로 그린다. 둘이 같아야 damage 추적이 맞다([두 가지 그림](design/capture.md#무엇을-찍나)).

시험:

| 시험 | 본다 |
| --- | --- |
| `gpu::the_gpu_draws_what_the_cpu_draws` | 같은 창 둘에서 GPU와 pixman의 스크린샷이 채널마다 3 안으로 99.5% 넘게 같다 |
| `gpu::a_dmabuf_window_is_drawn` | dmabuf 창의 버퍼가 받아들여져 그 색으로 보인다 |
| `gpu::a_video_on_the_gpu_draws_every_refresh_and_waits_for_the_gpu` | 프레임마다 새 dmabuf를 내는 창이 있으면 초마다 프레임이 오고, 그린 프레임마다 GPU를 기다린 시간이 있다 |
| `gpu::a_screen_shader_runs_on_the_gpu` | 스크린샷은 셰이더 앞, 버퍼(`shown`)는 셰이더 뒤 |
| `gpu::the_cpu_buffer_holds_a_whole_frame`, `the_gpu_buffer_holds_a_whole_frame` | 창 열기, 오버뷰, 홈, 독을 지난 뒤 버퍼가 새로 그린 프레임과 같다(damage 추적) |
| `gpu::the_cpu_turns_a_display`, `the_gpu_animates_a_turn` | 돌린 뒤 스크린샷은 바로 선 크기, 버퍼는 패널 크기. GPU는 회전을 프레임마다 그린다 |

`tests/gpu.rs`는 렌더 노드가 없으면 건너뛴다. `SUBLINE_TEST_GPU=1 cargo test -p subline`은 모든 headless 시험을 `--gpu`로 돌린다. 2026-10-13에 처음 돌렸을 때 330개 가운데 거울 시험 둘만 실패했다: 지우는 색 0.05가 pixman에서는 버림으로 12, GPU에서는 반올림으로 13이다. 그 두 시험이 한 단계 차이를 받게 한 뒤 341개가 모두 통과한다. 화소를 그대로 비교하는 시험을 새로 쓸 때는 이 차이를 생각한다.

### 성능 기준선

```sh
tools/bench.sh                      # 모든 시나리오 1번, 표, 기준선보다 나빠지면 끝 상태 1(실패한 시나리오는 다시 잰다)
tools/bench.sh --runs 5             # 5번의 중앙값: 안정된 뒤 기준선을 다시 쓸 때
tools/bench.sh --runs 3 --only overview,dock
tools/bench.sh --update             # 이번 결과를 기준선으로 (커밋한다)
tools/bench.sh --cpu                # pixman으로 (기준선 <호스트>-cpu.json)
tools/bench.sh --list
tools/bench.sh --dumps DIR          # 번마다의 perf 덤프를 DIR/<시나리오>-<번>.jsonl로 남긴다
tools/bench.sh --against main --only overview   # main의 컴포지터와 이 트리의 것을 번갈아(3번씩), main과 견준다
tools/bench.sh --profile --only overview        # 시나리오마다 컴포지터의 perf record와 함수 순위
```

`cargo bench -p subline --bench shell`(`crates/compositor/benches/shell.rs`, `harness = false`)을 부른다. release로 짓고, 시나리오의 각 번마다 새 `subline --headless=1904x3040@2 --gpu`(기기의 패널, 세로, 배율 2, 60 Hz)를 띄운다. 한 번 몸풀기로 돌린 뒤 `perf`를 켜고 비우고 다시 돌려 잰다.

| 시나리오 | 하는 것 |
| --- | --- |
| pen, pen-direct | 120 Hz로 둔 디스플레이에 펜을 받는 창 하나, 133 Hz의 원을 3초. 표본 → 보임과 놓친 프레임([아래](#펜에서-화면까지)) |
| idle | 창 넷, 10초 쉼. 바쁜 루프를 잡는다 |
| overview | 격자의 창 여섯, 오버뷰 들어가고 나오기 네 번 |
| dock | 창 열여섯, 독 띄우기, 넘치는 독 옆으로 끌기 두 번, 내리기를 두 번 |
| home | 홈, 위아래 끌기 두 번, 검색 칸 탭(화상 키보드), "app 1" 치고 지우기 |
| osk-home | 홈의 검색 칸에서 화상 키보드를 탭해 친다: 한글, Shift, 기호 잠그고 풀기, 한/영, 영문, 지우기 12번(0.1초 간격) |
| osk-window | 같은 타자를 글자를 받는 창(text-input) 위에서 |
| osk-shader | 글자를 받는 창 위에 셰이더 스킨(`tools/osk-skins/ripple`에 `animate = "always"`: 프레임마다 그린다)의 키보드를 올리고, 같은 타자, 1초 뒤 내린다 |
| panel-tabs | 패널 열기, 시스템 탭(모니터가 3초 동안 갱신), 미디어, 알림, 닫기 |
| calendar | 시험의 달력(`tests/common/calendar.rs`)으로 달력 탭, 달을 왼쪽으로 두 번·오른쪽으로 두 번 밀기, 날 하나, ›, 달 이름(오늘로), 닫기 |
| notifications | 제 세션 버스에 알림 20개, 패널에서 목록 끌기 |
| open-close | 창 둘 옆에 새 창을 열고(바래며 커지고 둘은 자리를 내준다) 앱을 끊어 닫기(유령이 바래고 둘은 돌아온다) 세 번 |
| fullscreen | 창 셋, 전체 화면 켜고 끄기 세 번 |
| two-displays | 패널과 2560x1440, 모니터에 영상 창(dmabuf, 프레임마다), 패널에서 오버뷰 세 번 |
| screen-shader | `tests/shaders/crt.frag`(시간으로 움직인다) 3초와 오버뷰 한 번 |
| tile-drag | 격자의 타일 둘, 선을 잡고 끌고 다니다 제자리에 놓기 |
| video | 영상 창 하나(dmabuf, 프레임마다 새 버퍼) 3초 |

같은 결과를 내려고: 홈의 앱은 아이콘 없는 가짜 `.desktop` 60개(`XDG_DATA_DIRS`), 창은 정해진 단색, 제스처는 정해진 합성 경로나 기록한 trace를 실제 시간으로 넣는다. 컴포지터는 가장 빠른 CPU 묶음(cpufreq 정책의 최고 주파수, 이 태블릿은 6·7번)에 묶는다(`--no-pin`으로 끈다). 묶기 전에는 어느 코어에 앉느냐에 따라 CPU 시간이 두 갈래로 갈려 같은 시나리오가 296~553 ms로 흔들렸다.

재는 것(시나리오의 한 번마다): `perf` 덤프의 프레임마다 build·render·GPU 기다림과 그 합(work)의 p50·p90·p99·최대, 프레임 수, 느린 프레임(work가 주사 간격을 넘김), 늦은 간격, 부분마다 평균, 새로 래스터한 것의 수(`rasters`, 종류마다 `rasters_<종류>`, 그런 프레임 수 `raster_frames`, [아래](#프레임이-새로-래스터한-것)), 둘째 디스플레이의 프레임과 render p90. 프로세스에서: CPU 시간(스레드마다 `/proc/<pid>/task/*/sched`의 `se.sum_exec_runtime`을 더함. 없으면 `stat`의 utime+stime), CPU %, `VmRSS`, `VmHWM`.

결과는 `perf/runs/<호스트>-<시각>.json`(커밋하지 않는다)에 번마다의 값과 요약을 쓴다. 기준선은 `perf/baseline/<호스트>.json`(커밋한다)이고, 지표마다 번들의 중앙값·최소·최대다. 판정은 중앙값을 기준선의 중앙값과 견주어, 허용 폭(상대와 절대 가운데 큰 것)을 넘으면 실패다 \[잠정\]:

| 지표 | 허용 |
| --- | --- |
| work·build·render·GPU p90 | 15% 또는 0.5 ms |
| CPU 시간 | 15% 또는 30 ms |
| RSS | 10% 또는 8 MB |
| 프레임 수 | 25% 또는 10 |
| 느린 프레임 | 50% 또는 3 |

기준선의 프레임이 30개보다 적은 시나리오(idle)는 백분위수를 판정하지 않는다. 표의 `!`는 나빠진 것, `+`는 좋아진 것, spread는 판정하는 연속 지표(백분위수, CPU, RSS) 가운데 번들 사이에서 가장 크게 흔들린 폭이다. 실패한 시나리오는 같은 횟수를 한 번 더 재고 모든 번으로 다시 판정한다(기기가 가끔 한 바퀴를 통째로 다른 상태로 돈다, 아래).

흐름:

1. 그리기, 프레임, 셸 화면, 데이터 제공, IPC처럼 성능에 닿는 것을 바꾸면 `tools/bench.sh`를 돌린다(전체 약 12분, 고친 곳만 `--only`로).
2. 실패하면 `perf/runs/`의 JSON에서 부분(`part_*`)과 번마다의 값을 보고 원인을 찾는다. 다시 돌려 같으면 진짜다. 고치지 않은 코드도 기준선과 어긋나면(기기의 상태가 기준선을 쓴 때와 다르다) 기준선 대신 고치기 전의 리비전과 번갈아 잰다(`--against`, [아래](#두-빌드를-번갈아---against)). 어디서 시간을 쓰는지는 `--profile`([아래](#프로파일---profile))과 래스터 수로 본다.
3. 일부러 비용을 늘렸거나(새 기능) 줄였으면 `--update`로 기준선을 다시 쓰고, 커밋 메시지에 무엇이 왜 움직였는지 적는다.
4. 다른 기기에서는 `perf/baseline/<그 호스트>.json`을 처음 `--update`로 만든다. 기준선은 기기마다 따로다.

2026-10-13 이 태블릿(Adreno 840, freedreno, Mesa 26.1, 커널 7.3.0-rc4-tb323fu-t49)의 기준선(`perf/baseline/baldur.json`)은 5번의 중앙값이다. 다섯 번 가운데 넷은 p90이 ±5%, CPU 시간이 ±3% 안이었지만, 한 번(첫 바퀴)은 모든 시나리오의 CPU 시간이 절반쯤이고 GPU p90이 1.5~2.5배였다(CPU와 GPU의 클럭이 다른 상태로 보인다). 그런 바퀴가 섞인 3번짜리 비교에서 dock의 GPU p90이 1.30 → 3.33 ms로 거짓 실패가 났고, 그래서 실패한 시나리오를 다시 재는 단계를 두었다. 거짓 실패가 잦으면 `--runs`를 늘린다. 눈에 띈 것: panel-tabs는 시스템 탭에서 build p90이 7~15 ms이고 느린 프레임이 15개쯤이다(패널 부분 평균 2.2 ms). home은 build p99가 16 ms이고 느린 프레임이 14개쯤이다(검색과 끌기 동안 홈 부분). screen-shader는 1904x3040에서 GPU p90이 14 ms다.

같은 날 덤프(`--dumps`)로 원인을 찾아 고쳤다(같은 고정 코어, 5번의 중앙값, 기준선을 다시 씀):

- panel-tabs: 느린 프레임은 모니터의 숫자가 아니라 탭이 미끄러지는 동안이었다. 패널의 높이가 페이지를 따라가는데 배경이 패널만 한 둥근 모양이라, 프레임마다 약 1800x2600 px를 CPU로 새로 래스터했다(패널 부분 5~16 ms). 이제 `draw::rounded_slab`(두 끝 + 단색 가운데)이다. 모니터 탭이 그대로 있는 동안은 표본마다(1 Hz) 한 프레임뿐이고, 그 프레임의 GPU 기다림(10~12 ms)은 쉬던 GPU의 첫 프레임이다(패널을 처음 여는 프레임도 같다).
- home: 스크롤하는 프레임마다 홈 전체(요소 약 180개)를 다시 구웠고, 굽기의 damage 추적이 그리기보다 비쌌다(굽기 5 ms 가운데 3 ms). 굽기는 요소를 바로 그리고, 홈은 층을 띠로 한 번 굽고 스크롤은 띠를 옮긴다(`home::Bands`). 검색을 지울 때 앱 이름 60개를 다시 래스터하던 것(16~20 ms)도 굽기가 모든 이름을 붙들어 없앴다.

| 시나리오 | 지표 | 전 | 후 |
| --- | --- | --- | --- |
| panel-tabs | work p90 / p99 | 15.6 / 23.8 ms | 5.2 / 15.9 ms |
| | build p90 / p99 | 10.2 / 15.8 ms | 0.34 / 1.6 ms |
| | 느린 프레임 | 19 | 1 |
| | CPU 시간 | 972 ms | 332 ms |
| home | work p90 / p99 | 12.0 / 21.3 ms | 6.9 / 13.5 ms |
| | build p90 / p99 | 5.6 / 11.4 ms | 0.65 / 5.0 ms |
| | render p90, GPU p90 | 4.5, 4.9 ms | 2.9, 4.3 ms |
| | 느린 프레임 | 7 | 1 |
| | CPU 시간 | 1583 ms | 551 ms |

다른 시나리오는 나빠지지 않았다. 남은 것: home에서 화상 키보드가 떠 있는 동안 render가 4~5 ms(키보드의 요소 약 280개를 damage 추적이 매 프레임 본다), 키보드가 처음 뜨는 프레임에 키 글자를 래스터한다(약 6 ms). screen-shader의 GPU 시간은 셰이더 자체의 값이다.

2026-10-14에 화상 키보드를 고쳤다. 화상 키보드를 탭해 치는 시나리오(osk-home, osk-window)를 더해 원인을 보았다: 키를 누를 때마다 키보드의 요소 약 280개를 damage 추적이 보았고(창 위에서 render p90 11 ms), 층이 처음 바뀔 때마다 글자를 래스터했다. 이제 키보드는 판과 키 몸통, 글자를 두 텍스처로 굽고 눌린 키·미리보기·팝업만 그 위에 그린다([코드 구조](architecture.md#셸-키트)의 `OskBaked`). 층·래치·한/영·크기가 바뀔 때만 다시 굽고(한 번 3~10 ms), 내려가 있는 동안 모든 층의 글자를 타이머로 조금씩 래스터해 두고 지금 상태의 텍스처를 미리 구워서, 키보드가 뜨는 프레임은 굽지 않는다. 화소는 그대로다: 키보드 상태 열한 개(누름과 미리보기, Shift, 잠금, 기호, 영문, Ctrl, 길게 누른 팝업)의 스크린샷이 pixman에서는 비트까지 같고, GPU에서는 글자 가장자리 약 2000 화소가 채널마다 2 안으로 다르다(텍스처를 한 번 더 샘플링하는 반올림).

전후는 같은 bench 바이너리 아래 옛 컴포지터와 새 컴포지터를 번갈아(옛·새·옛·새, 5번씩, 고정 코어) 잰 중앙값이다. 그동안 다른 작업이 기기를 바쁘게 해서(부하 3~20) GPU p90은 둘 다 기준선보다 높고 흔들렸다:

| 시나리오 | 지표 | 전 | 후 |
| --- | --- | --- | --- |
| home | render p90 | 2.87 ms | 0.73 ms |
| | work p90 / p99 | 9.5 / 22.2 ms | 6.9 / 15.0 ms |
| | CPU 시간 | 226 ms | 128 ms |
| osk-home | render p90 | 5.29 ms | 0.94 ms |
| | work p90 / p99 | 12.7 / 23.2 ms | 9.2 / 18.7 ms |
| | 느린 프레임 | 17.5 | 6 |
| | CPU 시간 | 452 ms | 185 ms |
| osk-window | render p90 | 11.0 ms | 0.38 ms |
| | work p90 / p99 | 18.2 / 24.3 ms | 5.2 / 12.4 ms |
| | GPU p90 | 9.8 ms | 4.3 ms |
| | 느린 프레임 | 32 | 0.5 |
| | CPU 시간 | 781 ms | 99 ms |
| | RSS | 140 MB | 127 MB |

osk-window의 build p99는 1.9 → 3.9 ms로 늘었다: 층이 바뀌는 프레임의 굽기다. 기기가 조용해지지 않아 기준선은 부하 아래 잰 한 바퀴(5번)로 고쳤다: home은 그 바퀴의 중앙값이 더 낮은 지표만 바꾸고(GPU p90 4.3 ms, 프레임 수는 그대로), osk-home·osk-window는 새로 넣었다. 그래서 두 새 시나리오의 GPU p90(약 6 ms)은 조용한 기기에서는 넉넉하다. 조용할 때 `--update --only osk-home,osk-window`로 다시 잰다.

### 두 빌드를 번갈아: `--against`

기준선은 그것을 쓴 때의 기기 상태(클럭, 열, 다른 부하)를 담는다. 상태가 바뀌면 같은 코드가 기준선보다 크게 다르게 나온다(Surface Pro 9에서 고치지 않은 dock의 CPU 시간이 한 번은 252 ms, 다음 번은 700 ms, render p90 0.39 → 1.09 ms). 바꾼 것을 판정할 때는 같은 때의 옛 컴포지터와 견준다:

```sh
tools/bench.sh --against REV [--runs N] [--only a,b] [--dumps DIR]
```

- `tools/bench.sh`가 REV를 대상 디렉터리(`CARGO_TARGET_DIR`, 없으면 `target/`) 아래 `against/src`의 git worktree로 꺼내 `against/target`에 release로 짓는다(`tools/against.sh`, [장면 비교](#장면-비교)도 같은 것을 쓴다). 둘 다 남겨 두어 다음 번에는 바뀐 것만 짓는다. 처음에는 이 트리의 빌드에서 의존성의 라이브러리를 하드 링크로, 그 지문과 빌드 스크립트를 복사로 빌려 의존성을 다시 짓지 않는다.
- 같은 bench 바이너리(이 트리의 시나리오와 시험 도우미)가 시나리오마다 옛것과 새것(이 트리, 커밋하지 않은 것까지)을 번갈아 띄운다. 번마다 먼저 도는 쪽을 바꿔(옛·새, 새·옛, …) 도는 동안 기기가 변하는 것이 두 쪽에 고루 간다. `--runs`는 쪽마다의 번이고 기본 3이다. 컴포지터는 `Compositor::new(..).bin(경로)`로 고르고, 주지 않으면 `SUBLINE_BIN` 또는 cargo가 지은 것이다(`common::binary`).
- 표는 시나리오마다 지표 한 줄씩 옛것과 새것의 중앙값과 번들의 범위(`[최소-최대]`), 바뀐 비율이다. 판정은 기준선과 같은 허용 폭으로 옛것의 중앙값과 견주고(`!` 나빠짐, `+` 좋아짐), 나빠진 시나리오가 있으면 끝 상태 1이다. 기준선 파일은 읽지도 쓰지도 않는다(`--update`와 함께 쓰지 않는다).
- 번마다의 값은 `perf/runs/<호스트>-<시각>-against.json`(`old`, `new`), `--dumps`는 `DIR/<시나리오>-old|new-<번>.jsonl`이다.
- 시나리오는 이 트리의 것이라 REV의 컴포지터가 모르는 IPC나 동작을 쓰면 돌지 않는다. 그때는 그 시나리오를 빼거나 더 가까운 REV를 고른다.

### 프로파일: `--profile`

```sh
tools/bench.sh --profile [--only a,b]
```

- `[profile.profiling]`(release에 `debug = "line-tables-only"`)으로 컴포지터만 지어(`target/profiling/subline`, release와 따로라 다른 빌드가 덮어쓰지 않는다) 그것을 잰다. 시나리오마다 몸풀기 뒤 잰 번 동안만 그 프로세스(모든 스레드)에 `perf record -p`를 붙여 `perf/profiles/<시나리오>.data`(커밋하지 않는다)에 남기고, 끝에 시나리오마다 컴포지터의 함수를 제 몫(self)과 부른 것까지 친 몫(children) 순으로 15개씩 보인다. 더 보려면 `perf report -i perf/profiles/<시나리오>.data`.
- 사건은 기기에 따라 고른다. 하이브리드 Intel CPU(`/sys/bus/event_source/devices/cpu_core`가 있다, Surface Pro 9)에서는 `-e cpu_core/cycles/u --call-graph lbr --user-callchains`만 된다(`perf_event_paranoid` 2에서 `cycles:u`의 호출 사슬은 cpu_atom에서 실패하고, dwarf·fp는 `--user-callchains` 없이 실패한다). 그래서 컴포지터가 큰 코어에 묶여 있어야 한다(bench의 기본, `--no-pin`이면 작은 코어의 표본은 빠진다). 다른 기기에서는 `-e cycles:u --call-graph dwarf --user-callchains`. 어느 쪽이든 `-F 3999`(999면 overview 한 번이 표본 500개쯤이다)이고 순위는 `perf report --no-inline`이다(인라인된 틀이 `{closure#2} (inlined)`처럼 이름 없이 위를 차지한다). 처음에 `perf record -- true`로 해 보고, perf가 없거나 막혀 있으면 그 까닭과 함께 끝난다.
- LBR의 사슬은 32단쯤이라 깊은 스택의 바깥 함수(루프, `main`)의 children 몫은 실제보다 작다. self 순위와 안쪽 함수의 children이 믿을 만하다.
- 숫자 표는 perf가 붙은 다른 빌드의 것이라 보이기만 하고 판정하거나 `perf/runs/`에 쓰지 않는다. `--runs`를 주면 마지막 번의 기록이 남는다.
- 디버그 정보 없는 release를 손으로 잴 때 함수 이름이 엉뚱하게(zbus, hashbrown) 나오던 것은 기록한 뒤 바이너리가 다시 지어진 탓일 수 있다: perf는 report할 때 그 경로의 파일을 읽는다(`-N`으로 빌드 ID 캐시에 사본을 두지 않는다). 프로파일 빌드는 따로 있어 bench가 release를 다시 지어도 바뀌지 않는다.

### 프레임이 새로 래스터한 것

셸의 글자와 모양은 `Paint`가 내용으로 들고 있어, 바뀌지 않으면 다시 래스터하지 않는다. 열쇠가 프레임마다 바뀌면(애니메이션 동안 폭이 바뀌는 판처럼) 캐시는 한 번도 맞지 않고 프레임마다 래스터한다. `perf`는 주 디스플레이의 build마다 캐시가 새로 만든 것(맞지 않은 것)을 종류마다 센다:

| 종류 | 세는 것 |
| --- | --- |
| labels | 글(`Paint::label`·`block`·`haloed`)의 래스터 |
| shapes | 둥근 사각형(`rounded`)과 테(`ring`)의 래스터 |
| glyphs | 상단 바의 상태 그림(`glyph`) |
| figures | 시스템 탭의 그림(`figure`) |
| measures | 글의 크기 재기(`measure`·`width`·`fit`, 래스터는 아니지만 글을 짠다) |

- 덤프의 프레임마다 `"rasters": {"labels": 0, ...}`, `subline msg perf status`에는 새로 만든 것이 있는 종류마다 한 프레임의 p50·p90·최대, 그런 프레임 수, 모두, 느린 프레임에서 만든 수가 나온다(`made anew in a build (cache misses)`). 느린 프레임의 수가 크면 그 프레임의 build는 래스터다. 프레임마다 0이 아닌 종류가 이어지면 열쇠가 프레임마다 바뀌는 것이다.
- build 바깥(키보드의 글자를 미리 래스터하는 타이머)과 다른 디스플레이의 build에서 만든 것은 세지 않는다. 아이콘은 제 스레드에서 읽으므로 세지 않는다. 홈·커버·배경·키보드를 다시 구운 프레임은 따로 `re-baked frames`다.
- bench는 번마다 `rasters`(모두), `rasters_<종류>`, `raster_frames`를 적고, 표의 `rasters` 칸이 모두다. 판정하지는 않는다.

### 설정 하나를 켜고 끄고: `--with`

```sh
tools/bench.sh --with display.late_latch=false [--runs N] [--only a,b]
```

같은 컴포지터를 그 설정 없이(옛 쪽)와 그 설정으로(새 쪽) 번갈아 띄워 `--against`와 같은 표로 견준다. 설정은 `섹션.키=값`을 쉼표로 잇고, 시나리오가 제 설정에 적은 키는 바꾸지 않는다. 번마다의 값은 `perf/runs/<호스트>-<시각>-with.json`이다.

### 창의 내용이 보일 때까지

창이 커밋한 내용이 화면에 보일 때 얼마나 묵은 것인지를 컴포지터가 잰다: `perf` 동안 창의 커밋마다 "커밋한 때 → 그 커밋이 든 프레임이 보인 vblank". 한 프레임이 나가기 전에 같은 창이 다시 커밋하면 앞의 것은 화면에 따로 보이지 않으므로 뒤의 것으로 바꾸고 `replaced`로 센다.

- `subline msg perf status`의 `content age` 줄(p50, p90, p99, 최대와 프레임 수로 본 값, 보인 커밋과 바뀐 커밋의 수), IPC의 `PerfStatus.content`.
- bench의 모든 시나리오에 `content_p50_ms`·`content_p90_ms`·`content_p99_ms`·`content_max_ms`·`content_shown`·`content_replaced`가 생긴다(창이 커밋한 시나리오만). 판정 지표는 아니다. 두 쪽을 견주는 표(`--against`, `--with`)에는 펜의 p50·p99와 함께 나온다.
- 프레임 콜백마다 그리는 창은 `video`(콜백마다 새 dmabuf를 붙이는 창, 60 Hz)와 `pen`(콜백에서 잉크를 찍는 창, 120 Hz)이다. 그런 창은 주기의 앞에서 커밋하고 컴포지터는 끝에서 잡으므로 내용은 거의 한 주기를 묵는다.
- 입력에서 비롯한 커밋은 펜만 표본까지 거슬러 잰다(아래). 손가락과 키는 커밋부터다.
- 프레임 콜백을 전환 때 보내는 지금의 값(headless GPU, release, Surface Pro 9, 세 번의 범위): `video`(60 Hz, 주기 16.7 ms) p50 14.6~14.8 / p90 15.0~15.1 / p99 15.2~15.5 ms, `pen`(120 Hz, 주기 8.3 ms) p50 8.05~8.07 / p90 8.15~8.17 / p99 8.19~8.24 ms(펜 표본 → 보임은 p50 12.5 / p90 15.9 / p99 16.6~16.7 ms), `pen-direct`(표본마다 커밋) p50 6.7~7.4 / p90 9.4~10.3 ms. 콜백마다 그리는 창의 내용은 주기에서 그 창이 그리는 시간(0.3 ms쯤)을 뺀 만큼 묵는다.
- 콜백을 늦게 보내는 설정(`display.late_frame_callbacks`)을 켠 것과 끈 것은 `tools/bench.sh --with display.late_frame_callbacks=true --only video,pen,pen-direct`로 견준다. 잰 값은 [디스플레이·성능](design/display.md)의 프레임 페이싱에 있다.
- headless의 vblank는 단조 시계의 주기 배수에 맞춘 타이머라, 이 값은 컴포지터가 콜백과 프레임을 언제 내는지만 보인다. 패널의 전환이 늦는 것, 평면에 바로 오른 창, 가변 주사율, 진짜 툴킷이 콜백 뒤 그리는 데 걸리는 시간은 보이지 않는다.

### 펜에서 화면까지

펜 표본 하나가 화면에 보일 때까지를 세 곳에서 같은 방법으로 잰다(2026-11-19, 단계마다의 값은 아래).

- 재는 것: 시험 클라이언트(`tests/common/pen.rs`의 `PenWindow`: tablet-v2 창, 끝이 닿은 동안 표본마다 점을 찍고 커밋마다 presentation feedback을 청한다. `framed`면 툴킷처럼 프레임 콜백에서, 아니면 표본이 오는 대로 커밋한다)가 표본마다 "보낸 때(단조 시계) → 그 점이 보인 vblank"를 잰다. 컴포지터는 `perf` 동안 구간(event>read, read>flush, flush>commit, commit>shown)을 잰다: 그 클라이언트의 다음 커밋까지라 아래쪽 값이다.
- headless: `tools/bench.sh`의 `pen`(프레임 콜백에서 그림)과 `pen-direct`(표본마다 그림). 가짜 디스플레이를 120 Hz로 두고 IPC `pen`으로 133 Hz의 원을 3초 그린다. `pen_p90_ms`(표본 → 보임의 p90)와 `missed`(놓친 프레임)가 기준선의 판정 지표다. `tests/pen.rs`는 같은 클라이언트로 동작(바로 내보내기, 그리지 않기, 커서, 사라지는 태블릿, 도구 커서, 기울기)을 본다.
- vkms: `tools/drm-check.sh`의 `pen`. `subline-check inject`의 `pen-stroke`가 검사 시트의 uinput 펜으로 같은 원을 그려 libinput을 지난다. 구간 값을 보고서의 Notes에 적는다. 이벤트 시각은 커널이 찍은 것이다.
- 도는 세션: `subline-check pen [--framed|--direct] [--hz N] [--secs S] [--json]`. 전체 화면 창을 띄우고 IPC `pen`으로 원을 그려 그 세션의 패널과 주사율에서 잰다(평면에 오른 프레임 수, 놓친 프레임, 지금 얼마나 앞서 그리는지도 낸다). 태블릿을 건드리지 않으므로 디지타이저와 손은 지나지 않는다. `subline msg pen in|out|motion|down|up X Y [필압] [eraser]`, `subline msg pen-tablet on|off`가 같은 가짜 펜을 손으로 넣는다.
- 알 수 없는 것: 디지타이저가 재는 데 걸리는 시간, 패널의 응답. 펜 끝과 선의 간격은 카메라(240 fps)로 찍어 사람이 본다.

펜에서 화면까지를 줄인 단계(A 계측만, B 입력 뒤 바로 비우기와 그릴 것이 바뀔 때만 다시 그리기, C 늦게 잡기와 전환 때의 프레임 콜백, [디스플레이·성능](design/display.md))마다 잰 값, 표본 → 보임 p50 / p90 / p99:

| 어디서 | 클라이언트 | A | B | C |
|---|---|---|---|---|
| headless GPU 120 Hz (release) | 프레임 콜백에서 그림 | 28.2 / 31.6 / 32.5 ms | 20.8 / 24.2 / 25.0 ms | 12.5 / 16.0 / 16.8 ms |
| headless GPU 120 Hz (release) | 표본마다 그림 | 22.6 / 30.1 / 32.2 ms | 12.4 / 15.8 / 16.7 ms | 7.5 / 10.7 / 11.6 ms |
| vkms 60 Hz (디버그, llvmpipe), 프레임 수 | 프레임 콜백에서 그림 | 2.51 / 2.92 / 3.63 | 2.28 / 2.69 / 2.80 | 1.45 / 1.86 / 2.06 |
| vkms 60 Hz (디버그, llvmpipe), 프레임 수 | 표본마다 그림 | 2.35 / 2.82 / 3.61 | 1.59 / 2.03 | 0.88 / 1.28 / 1.58 |
| 패널(Surface Pro 9, 120 Hz, `display.vrr` 켬, `subline-check pen`) | 프레임 콜백에서 그림 | 21.2 / 24.6 / 25.2 ms | | 12.7 / 16.2 / 16.9 ms |
| 패널(같음) | 표본마다 그림 | 20.8 / 24.4 / 25.1 ms | | 7.6 / 11.0 / 11.7 ms |

headless는 시험 클라이언트가, vkms와 패널은 컴포지터와 `subline-check pen`이 잰 것이다. B에서 read>flush가 3.3 ms에서 0.02 ms가 됐고, 펜을 받는 앱 위에서 컴포지터가 만드는 프레임이 줄었다(bench `pen-direct` 584 → 365, CPU 335 → 163 ms). 프레임 콜백에서 그리는 창의 1.5 프레임은 "다음 콜백까지 평균 반 주기 + 그 프레임이 보일 때까지 한 주기"라, 콜백을 늦춰 보내지 않는 한 바닥이다(`display.late_frame_callbacks`, 기본 끔). 패널에서 재지 않은 것: 가변 주사율을 끈 때, `display.late_latch`를 끈 것과의 비교, `display.vrr_pen`, 평면에 오른 창, 진짜 펜.

### 이 층에서 알 수 없는 것

- 기기의 실제 주사율과 박자: headless는 60 Hz(시험이 120 Hz 모드로 바꿀 수 있다)이고 vblank는 단조 시계의 주기 배수에 맞춘 타이머다(CRTC처럼 고정 박자: 프레임은 다 그린 뒤의 첫 vblank에 보인다. 2026-11-19 전에는 프레임을 시작한 때부터 주사 한 번 뒤였다). 164 Hz 패널의 pageflip, VRR, 커널이 늘이는 주사 간격, 직접 스캔아웃과 오버레이 평면([직접 스캔아웃](#직접-스캔아웃))은 실기기 검사의 perf(`device-check`)가 본다.
- 손가락에서 화면까지의 지연: IPC `replay`는 libinput을 지나지 않는다. 펜은 [아래](#펜에서-화면까지)처럼 잰다(디지타이저와 패널의 응답은 빼고).
- 화면에 실제로 보이는 것(색, 감마, 패널의 잔상)과 전력, 발열로 느려지는 것.
- 다른 일과 함께 돌 때: 기준선은 기기가 한가할 때 잰다. 다른 빌드가 돌면 CPU 시간과 GPU 기다림이 흔들린다.
- 실제 앱의 그리기 비용: 시나리오의 창은 단색이고 영상은 CPU가 채운 dmabuf다. 실제 앱은 손으로 한 번 확인했다(2026-10-13): `mpv --vo=gpu --gpu-context=wayland`가 GPU headless에 붙어 그렸고(스크린샷에 영상), 3초에 프레임 164개, build p90 0.18 ms, render p90 0.42 ms였다. 기준선에는 넣지 않았다(앱의 버전과 설정에 따라 바뀐다).

## 장면 비교

그리기와 셸 화면을 고치는(키트를 뽑고, 파일을 나누고, 상태 기계를 드러내는) 리팩터가 화면을 바꾸지 않았는지 본다. headless 시험은 화소 몇 개만 보고, 커밋한 기준 그림은 기계마다 깨진다(글꼴과 아이콘 테마가 기계의 것이다). 그래서 기준 그림을 두지 않고, 같은 기계에서 옛 리비전의 컴포지터와 이 트리의 것으로 같은 장면들을 찍어 견준다.

```sh
tools/scenes.sh --against main       # main의 컴포지터와 이 트리의 것(커밋하지 않은 것까지)
tools/scenes.sh                      # 이 트리를 두 번: 장면이 늘 같게 나오는지
tools/scenes.sh --against main --only home,dock,panel
tools/scenes.sh --no-gpu             # pixman만 (--gpu는 렌더 노드만, 기본은 둘 다)
tools/scenes.sh --list               # 장면들
```

- 장면은 `tests/scenes.rs`의 시험 하나씩이고 `#[ignore]`다: `tools/scenes.sh`가 `--include-ignored`로 돌린다. `SUBLINE_CHECK_SHOTS=<dir>`가 있으면 장면마다 `NN-이름.png`(GPU면 `NN-이름-gpu.png`)를 남기고, 없으면 건너뛴다고 말한다. 컴포지터는 `SUBLINE_BIN`(`common::binary`), GPU는 `SUBLINE_TEST_GPU`로 고른다. 그래서 `cargo test -p subline`에서는 모두 ignored로 센다.
- 환경이 없어 건너뛰는 시험(렌더 노드, `SUBLINE_DRM_CHECK_CARD`, `SUBLINE_TEST_XDPW`, `SUBLINE_CHECK_SHOTS`, fc-match)은 `common::skipped`로 `<시험>: skipped, <없는 것>`을 말한다. libtest가 통과한 시험의 `eprintln!`을 감추므로 stderr에 바로 쓴다.
- 장면은 늘 이 트리의 것이고 옛것과 새것 모두를 몬다(bench의 `--against`처럼). 옛 컴포지터가 모르는 IPC나 동작을 쓰는 장면은 옛 쪽에서 실패해 "missing in old"가 되고, 보고서 끝에 그 장면의 패닉이 붙는다. 그때는 더 가까운 리비전을 고른다.
- 짓기: REV는 `tools/against.sh`가 bench와 같은 worktree(`target/against/src`)와 대상(`target/against/target`)에 dev 프로필로, 증분 없이 `-p subline`만 짓는다. 이 트리는 시험의 빌드 그대로다. 두 쪽 모두 디버그 빌드라 `verify_invariants`가 시험에서처럼 돈다. cargo는 `-j ${CARGO_BUILD_JOBS:-4}`다.
- 장면 하나는 제 headless(`common::isolated`: 서 있는 시계, 가짜 기계, 아이콘 없는 앱 34개)를 띄워 단색 시험 창과 IPC로 만든다. 찍기 전에 움직임이 멎기(`wait_still`)와 창이 마지막 크기로 그리기(`caught_up`)를 기다리고, 두 번 잇달아 찍은 그림이 같을 때 남긴다: 아이콘은 제 스레드에서 풀려 애니메이션 없이 늦게 올 수 있다.
- 비교는 `scenes.rs`의 `compare`(`SUBLINE_SCENES_COMPARE=<dir>`)가 시험의 PNG 읽기(`Shot`)로 한다.

장면(세로 952x1520, 따로 적지 않으면): 홈, 검색을 친 홈, 한 칸에 창 둘, 최대화한 타일, 두 칸에 창이 있는 3x3 격자의 오버뷰와 격자 전체(격자의 변은 홀수라 2x2는 없다), 칸 화면 위의 독, 독 아이콘의 메뉴, 알림 하나가 있는 패널의 탭마다(`panel_tabs`가 주는 것: 알림, 달력, 시스템, 미디어), control center의 타일, 자세히 하나(키보드), 글 칸의 화상 키보드(full, mobile), 자체 잠금(기본과 내장 a~e), 그리터, 캡처 모드, 색 고르기, Alt+Tab의 줄, 꺼낸 서랍, 화면 속 화면, 빈 칸, 두 디스플레이(가로 1520x952와 1280x720, 둘 다 찍는다), 90°로 돈 패널 위의 알림 패널.

결과는 `~/subline-checks/<시각>-scenes/`(`--out`으로 바꾼다): `old/`, `new/`, 다른 장면만 `diff/`(새 그림을 어둡게 하고 다른 화소를 자홍색으로)와 `side/`(옛것, 새것, 차이를 왼쪽부터 나란히 붙인 한 장), 쪽마다 시험 출력(`old-cpu.log` 등), `report.md`. 보고서의 표는 장면마다 크기, 다른 화소 수(어느 채널이든 다르면 센다, `!`), 채널 차이의 최대(0~255)와 평균(모든 화소의 모든 채널 위의)이다. 다른 장면이나 한쪽에 없는 장면이 있으면 끝 상태 1이다. Surface Pro 9에서 장면 시험 23개(그림 32장) × pixman·GPU를 두 쪽 합쳐 약 70초에 찍고, REV를 새로 지으면 1~2분이 더 든다.

- 언제: 그리기나 셸 화면의 리팩터를 커밋하기 전에 고치기 전의 리비전과 견준다. 리팩터는 차이가 0이어야 한다. 차이가 있으면 `diff/`를 보고, 일부러 바꾼 모습이면 리팩터와 나눠 커밋한다. 모습을 일부러 바꿨을 때는 `side/`의 그림을 사람에게 보인다.
- 장면을 더하거나 고치면 이 트리를 두 번 돌려(`tools/scenes.sh`) 모두 같은지 본다. 같은 바이너리가 다른 그림을 내면 그 장면은 무언가(시계, 기계, 늦게 오는 것)를 기다리지 않은 것이다.
- 보지 못하는 것: 움직임(쉰 그림만 찍는다), 박자와 성능(그것은 [성능 기준선](#성능-기준선)), 입력의 길(제스처가 어디로 가는지는 시험이 본다), 기계마다 다른 글꼴과 아이콘이 바뀌어서 생기는 차이(같은 기계라 두 쪽이 같다), 장면에 없는 화면.

## CPU와 RAM

성능 기준선은 시나리오의 프레임과 CPU 시간을 보지만, 오래 켜 둔 세션의 메모리와 쉬는 동안의 CPU는 따로 잰다.

재는 법:

- **컴포지터가 스스로 말하는 것**: `subline msg mem`(`--json`)은 프로세스(`VmRSS`·`RssAnon`·`RssFile`·`VmHWM`, `[heap]`의 Rss, 글꼴 파일 매핑의 수와 Rss, DRM fd의 fdinfo `drm-total-*`·`drm-resident-*`의 합. 가져온 클라이언트 버퍼도 들어간다)와 셸이 구운 그림(홈, 빈 칸의 표지, 화상 키보드, 배경, 크기 바꾸기의 창 그림, 종류마다 수와 바이트, GPU인지), 셸의 CPU 캐시(글자 라벨, 모양, 상태 그림, 그림표, 잰 크기, 아이콘)를 그때 하나로 보인다. 그림은 만들고 놓을 때 세고, 캐시와 `/proc`는 물을 때만 읽는다. 화면 셰이더·유리·회전의 화면 밖 텍스처와 스왑체인은 세지 않는다.
- **살아 있는 세션은 읽기만 한다**: `/proc/<pid>/status`(`VmRSS`, `RssAnon`, `RssFile`, `VmHWM`), `/proc/<pid>/smaps_rollup`과 `smaps`(매핑마다 Rss), 스레드마다 `/proc/<pid>/task/*/sched`의 `se.sum_exec_runtime`(1분 동안의 차이), `subline msg perf on|status|off`. GPU가 쓰는 메모리는 RSS에 잡히지 않는다: 렌더 노드나 카드 fd의 `/proc/<pid>/fdinfo/<fd>`의 `drm-total-memory`. 이 SoC에서는 GPU 메모리도 같은 RAM이다.
- **headless**: release `subline --headless=1904x3040@2 --gpu`를 기기의 것으로 띄운다(실제 `/sys`·`/proc`는 `SUBLINE_SYSINFO_ROOT=/`, 흐르는 시계는 빈 `SUBLINE_CLOCK`, 기기의 앱과 아이콘은 `XDG_DATA_DIRS`). 단계(홈, 오버뷰, 패널의 시스템 탭 네 모양)마다 위의 값을 적고, 같은 단계를 수십 번 되풀이해 늘어나는지 본다. pixman(`--gpu` 없이)으로도 돌려, GPU에서만 늘면 그리기 드라이버 쪽이다.
- **어디서 늘었나**: 제 headless에만 `sudo gdb -p <pid> -batch -ex 'call (void)malloc_stats()' -ex 'call (int)malloc_trim(0)'`(쓰는 바이트와 붙들고만 있는 바이트), bpftrace로 libc의 `malloc`·`free`에 uprobe를 걸어 끝까지 풀리지 않은 할당을 스택마다 모은다. heaptrack은 이 기기에서 Mesa의 스택(PAC로 서명된 반환 주소)을 풀다가 죽는다. GPU 제출 횟수는 `sudo strace -f -p <pid> -e trace=ioctl`의 `DRM_IOCTL_MSM_GEM_SUBMIT`이다. 설정 앱은 headless 위에서 `dbus-run-session`과 따로 둔 XDG 디렉터리로 띄운다.

2026-10-14 이 태블릿(release, GPU headless, 창 둘, 6·7번 코어에 묶음)의 숫자. CPU는 그 단계 동안 프로세스 전체:

| 상태 | CPU | RSS | GPU 메모리 |
| --- | --- | --- | --- |
| 시작, 창 없음 | | 101 MB (anon 30, file 71) | 74~88 MB |
| 창 둘 | | 120 MB | 153 MB |
| 60초 쉼 | 12.8 ms (0.02%) | 그대로 | |
| 홈 열기 / 끌기 두 번 / 닫기 | 80 / 177 / 63 ms | +0.2 MB | |
| 오버뷰 들어가고 나오기 두 번 | 290 ms | +2 MB | |
| 시스템 탭을 열어 둔 10초(네 모양 모두 비슷) | 250 ms, 샘플러 스레드 185 ms | 모양마다 +1~6 MB | +1~4 MB |
| 위 한 바퀴(약 70초)를 20번 | | 138 → 201 MB, 바퀴마다 +3.1 MB | 그대로 |
| 살아 있는 세션, 47분, 거의 쉼 | 163 ms/분 (0.27%) | 159 MB (heap 65, libLLVM 33, 바이너리 15, libgallium 12, Noto CJK 10) | 157 MB |
| 설정 앱 시작 | 쉬면 0 | 186 MB (heap 62, libLLVM 40, libgallium 15) | |

- 쉴 때는 거의 쓰지 않는다: 움직이는 것이 없으면 그리지 않고, 분마다 시계만 다시 그린다.
- **바퀴마다 늘던 3 MB의 대부분은 Mesa다.** pixman에서는 같은 되풀이가 늘지 않는다. 풀리지 않은 할당은 freedreno가 GPU에 제출할 때마다 남기는 약 100바이트였다(Mesa 26.1.6). 30줄짜리 EGL 프로그램(렌더버퍼에 `glClear`와 `glFinish`를 2만 번)으로 subline 없이 재현된다: +2.2 MB, 펜스 종류와 스레드 컨텍스트(`GALLIUM_THREAD=0`)에 상관없다. subline은 프레임마다 약 19번 제출한다. Smithay의 `GlesFrame`이 그리는 텍스처마다 `glFenceSync`를 두고(`TextureSync::update_read`, 다른 컨텍스트가 그 텍스처에 쓰기 전에 기다리라고), freedreno는 펜스마다 일괄을 내보내기 때문이다. 그 펜스를 끈 포크 사본으로 재 보면(재기만 했다) 패널을 열고 닫는 되풀이에서 15초의 제출이 1475 → 223번, 늘어나는 것이 5번에 0.8 → 0.1 MB이고, bench는 overview CPU 704 → 429 ms와 render p90 3.39 → 1.44 ms, dock 456 → 363 ms와 1.78 → 0.89 ms, home render p90 2.07 → 0.80 ms였다. 포크에서 고쳤다(아래 표). Mesa의 누수 자체는 [남은 것](architecture.md#남은-것)에 있다.
- 시스템 탭의 비용은 그리기가 아니라 온도 읽기였다. 이 기기에는 hwmon 칩 83개와 열 영역 78개가 있고, 영역 하나를 읽으면 펌웨어에 묻는다(약 0.3 ms). 영역은 thermal_hwmon이 만든 hwmon 장치로도 보여 모두 두 번 읽혔고, 표본마다 칩의 이름과 라벨도 새로 읽었다.
- 닫은 화면의 글자와 그림은 프레임 끝에 버려지지만, glibc는 힙 꼭대기 아래에서 풀린 페이지를 돌려주지 않는다. 시스템 탭의 네 모양을 지난 뒤 주 아레나의 7.4 MB가 비어 있으면서 RSS에 남아 있었다.
- 설정 앱의 RSS 가운데 57 MB는 GTK의 GL 렌더러(Mesa, libLLVM)다. `GSK_RENDERER=cairo`면 129 MB(anon 90 → 36 MB)이지만 1904x3040을 CPU로 그리고, 컴포지터가 그 shm 버퍼를 올려야 한다.

이 태블릿은 2026-10-14부터 y705 레포의 프로젝트 Mesa(26.1.6에 freedreno autotune 펜스 수정, LLVM 없음, `/opt/mesa-y705`)를 기본으로 쓴다. 수정으로 제출마다 새던 것이 멎고, libLLVM이 빠져 GL 프로세스가 약 40 MB 작다(bench RSS 126~140 → 83~94 MB). Debian의 Mesa로 한 명령만 돌리려면 `mesa-debian <명령>`, 모두 되돌리려면 `sudo mesa-select debian`이다. 숫자를 비교할 때는 어느 Mesa였는지 함께 적는다.

고친 것:

| 무엇 | 전 | 후 |
| --- | --- | --- |
| 온도 파일을 한 번 찾아 두고, hwmon이 보여 주는 열 영역은 건너뛴다(`Sensors::inputs`·`read`) | 시스템 탭 10초에 샘플러 185 ms, 프로세스 255 ms | 97 ms, 164 ms |
| `Paint`가 픽셀을 4 MB 버리면 `malloc_trim`(한 번 0.3~2 ms) | 한 바퀴 뒤 146.7 MB, 홈을 닫은 뒤 128.7 MB | 139.1 MB, 125.6 MB |
| Smithay 포크: 읽기 펜스를 프레임에 하나만(`08d7bdc0`) | bench overview CPU 641 ms, render p90 3.20 ms, dock 430 ms·1.74 ms, home render p90 1.56 ms | 418 ms·1.53 ms, 343 ms·0.89 ms, 0.80 ms |

bench는 가짜 기계(온도 하나)와 짧은 시나리오라 둘 다 거의 보이지 않는다(`malloc_trim`은 two-displays 한 번에 4번). 같은 날 `tools/bench.sh`는 home·osk·ribbon·screen-shader·two-displays의 CPU 시간이 기준선보다 16~48% 높았는데, 고치기 전 커밋(c1809bd)으로 two-displays와 ribbon-swipe를 다시 재도 같았다(635 대 646 ms, 273 대 284 ms). 기기의 상태라 기준선은 다시 쓰지 않았다.

### 부하 아래

CPU를 오래 채우는 일(커널 빌드) 동안 잠금이 답하지 않고, 한 번 누른 키가 여러 번 들어가고, 짧은 터치 스크롤이 묻힌 것을 계기로 둔 도구와 순서다.

- `tools/check/under-load.py [--seconds 120] [--load cpu|io|both|none] [--pid PID]`: 살아 있는 세션의 메인 스레드를 1초마다 적는다: 런큐 대기(`schedstat`), major fault, 100 Hz로 본 상태와 D 상태의 `wchan`, PSI, `/proc/meminfo`의 `Dirty`, `session.log`의 libinput `lagging behind` 줄과 컴포지터의 `input read late` 줄. `--load cpu|io|both`면 stress-ng를 빌드처럼 `system.slice`에서 띄우고(`sudo systemd-run`), `none`이면 그때 도는 것(진짜 빌드)을 잰다. 결과는 `~/subline-checks/<시각>-load/{samples.tsv,report.md}`다.
- 컴포지터는 libinput 이벤트의 시각과 읽은 때의 차이가 100 ms를 넘으면 시작에 경고 한 줄(`input read late`, 장치와 지연), 따라잡으면 한 줄(`input caught up`, 최악과 늦은 이벤트 수)을 남긴다(`input/lag.rs`). 입력이 없는 동안의 멈춤은 보이지 않는다.
- 로그는 메인 스레드가 쓰지 않는다(`log.rs`): 줄을 큐(4096줄)에 넣고 제 스레드가 stdout에 쓴다. 저널이 늦게 받아도 프레임이 서지 않는다. 큐가 차면 기다리지 않고 빠뜨린 수를 다음 줄 앞에 적는다(`log: N lines left out`). 끝날 때, 다시 exec하기 전, 패닉 줄 앞에서 큐를 비운다. 신호로 죽으면 큐에 남은 줄은 잃는다.
- 같이 켜 둘 것: `subline msg perf on`(놓친 프레임, build/render 백분위), `~/.config/subline/rust_log`에 `subline=debug,subline::input=trace`(다시 로그인), `journalctl -f -k -u systemd-logind`(잠들기 전 `Filesystems sync`의 시간).
- 할 것: 터미널에 같은 글자를 여러 번 치기(반복된 글자 수), 한 손 엄지로 5 cm 이하의 짧은 스크롤 열 번, 유휴 잠자기(배터리에서 `power.suspend_idle_min_battery = 1`), 잠금 풀기. 터치는 세 층을 견준다: `libinput record`(입력 데몬이 낸 시각), 컴포지터의 입력 trace, 앱이 받은 것(`WAYLAND_DEBUG=1`의 `wl_touch.motion` 시각).
- 메모리 부하는 살아 있는 세션을 OOM으로 죽일 수 있어 인위로 걸지 않는다. 진짜 빌드 중 `--load none`으로 잰다.

stress-ng CPU 12 + 디스크 쓰기 2를 120초 건 첫 측정(Surface Pro 9): 메인 스레드의 런큐 대기는 timeslice마다 26 µs에서 평균 약 0.9 ms(최악 1.9 ms), 1초 동안의 합은 최악 88 ms, major fault와 D 상태는 0, `Dirty`는 최대 1.7 GB였다. CPU 경쟁만으로는 커널 빌드 중 본 수백 ms(libinput이 남긴 지연: keyd 키보드 320 ms, 터치스크린 1140 ms)가 나오지 않는다. 남은 후보는 빌드의 메모리 압박(회수와 fault)과 dirty 한계에서의 쓰기 막힘이다.

## 동작마다 확인하는 층

| 영역 | 단위 | headless | DRM(vkms) | 실기기 조용한 | 실기기 운전 | 남은 것 |
| --- | --- | --- | --- | --- | --- | --- |
| 배치 모델(칸 화면, 격자, BSP, 규칙) | 무작위 연산 | 무작위 시험, `verify_invariants` | live(창 열고 닫기) | 창 수(toplevels) | 창 열고 닫기 | |
| 제스처 인식(엣지, 세 ·네 손가락, 모으기, 탭) | 기록 재생 | `replay` | uinput 엣지, live의 합성 제스처 | | uinput 합성·기록 trace, `edge-ended` | 주인 손의 느낌(아래) |
| 터치 → 디스플레이 매핑, 터치 회전 | 회전 좌표 | | 검사 시트의 uinput: 내장, USB(`[touch] output`) | `inputs` | uinput + `sensor` | 두 터치스크린 동시 |
| 키 경로, 단축키, 한글 조합 | 두벌식 벡터 | IPC `key`, 입력기 시험 | uinput 키보드(홈 검색), live | | uinput 키보드(F11, 홈 검색) | |
| 홈, 독, 오버뷰, 패널과 탭, control center | | IPC 상태(control center는 누를 곳까지), 스크린샷, 작은 디스플레이 | live | 스크린샷 | 제스처 + 상태 + 스크린샷 | |
| control center의 자세히와 명령(Wi-Fi, 블루투스, 소리, 비행기 모드, 마이크, 녹화) | services 크레이트 | 가짜 NetworkManager·BlueZ·wpctl·pw-dump·rfkill·녹화 프로그램(`tests/control.rs`) | | | | 진짜 서비스와 기기(주인이 손으로, [주인이 모아 볼 것](owner-review.md)) |
| 길게 누르기 메뉴(독 아이콘, 타일 들기) | | 일부(tiles 시험) | | | 스크린샷만 | 메뉴 상태를 IPC로 |
| 전체 화면 | | fullscreen 시험 | live(mpv) | | mpv `--fs`, F11 | |
| 미디어 탭(MPRIS) | | 버스 시험 | live(mpv-mpris) | | mpv-mpris | |
| 회전과 회전 애니메이션 | | `sensor` 훅(애니메이션 없이), 스크린샷 크기 | IPC `sensor` → 출력 회전, DRM 위 애니메이션, 두 스크린샷 | 출력 회전 | `sensor` 훅, DRM 위 애니메이션 | iio-sensor-proxy 자체(아래) |
| 화면 끄기(DPMS) | | `screen-power` 상태 | 커널의 CRTC `active`, 프레임 | 상태 | 끄기·켜기, 프레임 | 기기 패널의 CRTC(아래) |
| VT 바꾸기, 세션 멈춤·되살리기 | | | 건너뜀(아래) | | `chvt` 왕복, 프레임 | |
| 잠금(자체 잠금, ext-session-lock) | 사용자 스타일 읽기 | lock 시험(모양 A–E, 풀기) | 잠그는 클라이언트, 잠금 표면의 색 | | 자체 잠금과 logind로 풀기, 잠그는 클라이언트 | 실제 PAM 비밀번호 |
| 전원 정책(어둡게·끄기·잠금·잠, 덮개, 전원 키, 앱의 막기) | power 크레이트의 `Policy` | power 시험 | | | `screen-power` | 실제 잠과 덮개 |
| 끌어 놓기 | | dnd 시험(시험 클라이언트 `common/dnd.rs`) | | | | 실제 앱 사이, 손가락 끌기 |
| 화면 색(야간 조명, 흑백·반전, 감마) | color 크레이트 | color 시험, gpu 시험의 셰이더 | CTM·GAMMA_LUT 속성 | | | 눈으로 본 색 |
| 포털(화면 공유 고르기, Inhibit, GlobalShortcuts) | | portal 시험, `SUBLINE_TEST_XDPW`로 xdpw 끝까지 | | | | 실제 브라우저의 화면 공유 |
| 트레이 | | tray 시험(제 버스의 항목) | | | | 실제 트레이 앱 |
| 화면 속 화면 | config의 규칙 맞추기 | pip 시험(시험 클라이언트 `client::Pip`) | | | | Firefox |
| 진동, 효과음 | | `feedback` 이벤트 | 다른 시트의 모터를 열지 않음 | | `feedback` 이벤트 | 모터와 스피커의 실제 출력 |
| 화면 캡처(screencopy), 스크린샷 | | capture 시험, 회전한 출력 | IPC 대 셸의 GLES 읽기 대 grim, 돌린 패널 | grim 대 IPC | 단계마다 | |
| foreign-toplevel, data-control, idle-notify | | protocols 시험 | live | 실제 클라이언트 | | |
| 디스플레이 핫플러그, 모드 설정 | 배치 계산 | `output-add`·`output-add-twin`(EDID가 같은 모니터, MST 포트)·`output-remove` | configfs로 꽂고 빼기, 거울, 모니터만, KMS 모드, `displays.toml` | 모드 | | |
| 프레임 박자, 성능 | | perf 시험 | 출력마다 vblank의 flip 수와 간격(es2gears) | 쉴 때 CPU·프레임 | 단계 동안 분포 | GPU headless 절 |
| GPU 그리기, dmabuf, 화면 셰이더 | 셰이더 변환 | `tests/gpu.rs`, `SUBLINE_TEST_GPU=1` |  | | 실제 앱 | |
| 카드와 시트 고르기 | | | 다른 카드·seat0 입력을 열지 않음, 누구도 그 카드를 열지 않음 | | | |
| 세션 저장·복원 | | session 시험 | live | | `session.json` 비교 | |
| 그리터·greetd 로그인 | | greeter 시험 | | | | 실제 PAM 로그인(아래) |
| 제자리 다시 시작 | | restart 시험(같은 PID, 바꾼 파일, 같은 소켓, 바로 저장, 새는 디스크립터, 창이 제자리로) | restart(noop 시트, KMS, vblank, 도우미) | | | logind 시트 넘기기(아래) |
| 설정 앱 | 순수 부분 | | | | | GTK 화면(아래) |

## 아직 확인하지 못하는 것

| 무엇 | 왜 못 하나 | 계획 |
| --- | --- | --- |
| iio-sensor-proxy가 가속도계를 읽어 subline에 알리기까지 | 기기의 가속도계는 IIO가 아니라 SSC 센서 허브(libssc, QRTR)로 오고, iio-sensor-proxy는 시스템 버스의 서비스 하나다. `iio_simple_dummy`(configfs `iio/devices/dummy`)는 축이 x 하나(`in_accel_x_raw`, 값을 쓸 수 없다)라 프록시의 udev 규칙(x·y·z)에 들지 않는다. 가짜 가속도계를 시스템 프록시가 보게 하면 주인의 화면이 돌 수 있고, 따로 띄운 프록시도 같은 SSC 허브를 연다 | 확인하는 경계는 subline이 받는 방향 이름이다: DRM 검사가 IPC `sensor`로 그 이름을 넣어 subline(회전, 애니메이션, KMS)을 지난다. D-Bus로 잡고 놓는 것(`providers/accel.rs`)은 기기에서 본다. 프록시까지 보려면 \[미결\]: uinput 가속도계(`INPUT_PROP_ACCELEROMETER`, 프록시의 `input-accel`)를 따로 둔 시스템 버스(`DBUS_SYSTEM_BUS_ADDRESS`)와 SSC를 막은 마운트 이름공간의 프록시에 물리는 길. 주인이 정한다 |
| 세션 멈춤·되살리기(libseat) | DRM 검사의 인스턴스는 libseat의 noop 백엔드라 세션이 멈추지 않고, seat0이 아닌 시트에는 VT가 없으며 seatd·logind는 여기서 seat0만 맡는다 | 기기 세션의 운전 단계 `vt`(`chvt` 왕복)가 확인한다. 가상 시트에서 하려면 logind 다중 시트에 그 시트의 세션이 있어야 한다 |
| 진동 모터와 스피커의 실제 출력 | 소리는 내지 않기로 했고(기기 오디오 DSP가 재생 중 세션이 바뀌면 멈춘다), 모터의 떨림은 읽을 길이 없다 | 효과음은 `pw-dump`로 재생 스트림이 생겼다 사라지는지를 소리 없이 본다(널 싱크로 보낸 `SUBLINE_SOUND_CMD`나 음소거 싱크). 진동은 `feedback` 이벤트와 force-feedback 장치에 올라간 효과(EVIOCSFF 성공, 쓰기 성공)를 로그로 확인하는 데서 멈춘다 |
| 손맛(스프링, 던지기, 고무줄) | 느낌은 사람의 것이다 | 느낌을 수치로 바꾼다: 기록한 trace를 넣고 perf 덤프나 새 IPC로 프레임마다의 위치 궤적을 받아, 손가락을 따르는 지연(프레임 수), 놓은 뒤 스프링의 오버슈트와 안착 시간, 던지기의 거리를 기준값과 비교한다. 기준값은 주인이 좋다고 한 빌드의 궤적이다. 2026-10-14의 빌드(main 98c0c44)를 주인이 써 보고 문제없다고 했다 |
| 길게 누르기 메뉴, 독 메뉴, 타일 들기의 화면 | IPC 상태에 없다 | 메뉴와 들린 타일을 `state`에 내놓는다(`menu`, `lifted`). 그때까지 운전 단계는 스크린샷만 남긴다 |
| 기기 패널이 실제로 꺼졌는지(DPMS) | DRM 검사가 같은 코드로 vkms의 CRTC가 꺼지는 것은 보지만, 기기의 실기기 검사는 프레임이 멈춘 것만 본다 | 실기기 검사가 패널 카드의 `/sys/kernel/debug/dri/1/state`를 읽기만 해서(`sudo -n`) DSI-1의 CRTC `active`를 맞춰 본다. 패널 자체(백라이트)는 남는다 |
| 기기에서 기록한 trace를 DRM 위에서 | trace는 기기의 세로 패널(1904x3040) 좌표이고 vkms에는 세로 모드가 없다 | headless `replay`와 기기의 운전 단계가 본다 |
| 두 터치스크린 동시 | 인식기가 하나다([코드 구조](architecture.md#남은-것)) | 인식기를 장치마다로 나눈 뒤 주입기로 장치 둘을 만들어 동시에 넣는다 |
| 제자리 다시 시작의 logind 길(`ReleaseControl` → exec → `TakeControl`, VT 모드) | DRM 검사의 인스턴스는 noop 백엔드이고, logind는 seat0의 세션만 맡는다 | 위 [처음 실기기에서 돌릴 때](#제자리-다시-시작)의 표를 에이전트가 IPC·`loginctl`·로그로 맞춰 본다. 실패하면 새 이미지가 끝나 로그인 화면이 뜬다 |
| 실제 PAM 로그인(그리터 → greetd → 세션) | 비밀번호가 필요하다 | 시험 사용자를 만들어 그 비밀번호로 주입기가 그리터에 친다. 주인이 사용자를 만들지 정한다 |
| 설정 앱의 화면 | GTK 앱을 몰 도구가 없다 | headless subline 위에 띄워 AT-SPI(접근성 버스)로 위젯을 찾고 누르며 스크린샷을 남긴다 |
| 블루투스 키보드 | 기기가 있어야 한다 | uhid로 블루투스 HID 장치를 만들어 검사 시트에 앉힌다. USB 터치 모니터의 매핑은 DRM 검사의 `--usb`가 본다 |

## 정한 것 \[잠정\]

- 운전 단계는 부르면 바로 돈다. 잠긴 세션은 logind로 풀고 끝에 다시 잠근다(2026-10-15 사람 결정, 전에는 주인이 10분 손대지 않았을 때만 돌았다).
- 쉴 때의 기준: CPU 5%, 10초에 프레임 30개. grim과 IPC 스크린샷의 차이는 채널마다 평균 8.
- 느린 프레임 5% 넘으면 실패.
- 홈에서 여는 앱: GNOME 계산기, 시계, 문자표, 글꼴 가운데 처음 깔린 것.
- 주입한 장치의 이름은 `subline-check touchscreen`·`keyboard`, 격리하면 `subline-check isolated …`, USB로 보이게 하면 `subline-check isolated usb …`.
- 제자리 다시 시작: `install.sh`는 바로 한다(2026-10-15, 잠긴 세션은 잠긴 채 다시 뜬다). 도우미를 1초, 버리기를 5초 기다리고, 새 이미지는 시트를 10초 다시 해 보며 첫 pageflip을 15초 기다린다.
- headless 시험의 세계: 시계 2026-10-13 09:41 UTC, 가짜 기계(배터리 80% 방전 중, Wi-Fi), 아이콘 없는 앱 34개. 변수 이름 `SUBLINE_CLOCK`, `SUBLINE_SYSINFO_ROOT`. 상태의 시험용 수 `long_presses_waiting`, `settings_reads`.
- DRM 검사: 검사 시트의 이름 `seat-subline-check`, vkms 장치 `subline-check`(커넥터 셋, Virtual-1이 내장). 60 Hz에서 2초에 flip 110개 이상, 새것 없는 창의 프레임 콜백 90~130개. 거울과 원본의 차 평균 4, IPC 스크린샷·셸의 스크린샷·grim 사이 8.
