# 시험과 검증

[← 설계 문서](design.md) · [코드 구조](architecture.md#시험)

사람 없이 개발한다는 목표의 바닥은 "모든 동작을 사람이 보지 않고 확인할 수 있다"이다. 이 문서는 동작마다 어느 층이 그것을 확인하는지, 아직 확인하지 못하는 것은 무엇이고 어떻게 확인하게 할지를 적는다. 층은 아래로 갈수록 실제에 가깝고 느리다. 확인할 수 없는 곳은 남겨 두지 않고 아래 [아직 확인하지 못하는 것](#아직-확인하지-못하는-것)에 계획과 함께 적는다. 이 문서의 기준값과 절차는 따로 적지 않으면 \[잠정\]이다.

## 층

| 층 | 무엇으로 | 어디서 | 확인하는 것 |
| --- | --- | --- | --- |
| 단위 | `cargo test -p subline-config -p subline-ipc -p subline-gesture -p subline-osk-layout -p subline-hangul -p subline-sysinfo -p subline-settings -p subline-check`, 컴포지터 모듈의 `#[cfg(test)]` | 어디서나 | 순수 계산: 배치 모델, 인식기(기록한 터치 재생), 두벌식, OSK 히트, 설정 표, sysinfo(가짜 파일 나무), 회전 좌표, 합성 제스처, uinput ioctl 번호 |
| headless | `cargo test -p subline` (`crates/compositor/tests/*.rs`) | 어디서나 | 진짜 `subline --headless`를 IPC와 Wayland 클라이언트로 몬다. pixman으로 그려 그리기 경로도 지나고, 디버그 빌드라 `verify_invariants`가 돈다. 제스처는 IPC `replay`로 넣는다 |
| GPU headless | 다른 절(성능 시험) | 기기 | GLES로 그리는 headless와 성능 시나리오. 이 문서의 다른 절이 맡는다 |
| 실기기 조용한 단계 | `tools/device-check.sh` | 기기의 살아 있는 세션 | 읽기만: IPC, 디스플레이, 입력 장치의 자리, 스크린샷과 grim, 실제 클라이언트(foreign-toplevel, swayidle, wl-clipboard), 로그와 저널, 쉴 때의 CPU와 프레임 |
| 실기기 운전 단계 | `tools/device-check.sh --intrusive` | 기기의 살아 있는 세션, 주인이 손을 뗐을 때 | 진짜 커널·udev·libinput 경로의 터치와 키(uinput), DRM 백엔드 위의 회전, 화면 끄기, VT 바꾸기, 잠금, 실제 앱(mpv, GNOME 앱)과 MPRIS |

## 실기기 검사

`tools/device-check.sh`는 `subline-check`(이 레포의 `crates/check`, 패키지에는 들지 않는다)를 짓고 `subline-check live`를 돌린다. 소켓은 `$SUBLINE_SOCKET`, 없으면 `$XDG_RUNTIME_DIR`에서 살아 있는 가장 새 `subline.*.sock`이고, 그 이름(`subline.<WAYLAND_DISPLAY>.<pid>.sock`)에서 클라이언트가 붙을 `WAYLAND_DISPLAY`와 컴포지터의 pid를 얻는다. SSH로 붙은 에이전트도 그대로 쓴다.

```sh
tools/device-check.sh                         # 조용한 단계만
tools/device-check.sh --intrusive             # 주인이 10분 넘게 손대지 않았으면 운전 단계까지
tools/device-check.sh --intrusive --force     # 손댄 지 얼마 안 됐어도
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
| inputs | 터치스크린이 모두 어느 디스플레이에 닿고, 그 가운데 내장 디스플레이가 있다 |
| screenshots | 켜진 디스플레이마다 IPC 스크린샷이 모드(회전하면 뒤바뀐 모드) 크기이고 한 색이 아니다 |
| grim | `grim -o`(wlr-screencopy)가 IPC 스크린샷과 크기가 같고 채널마다 평균 8 이하로 다르다 |
| toplevels | wlr-foreign-toplevel이 격자의 창만큼 있고 지금 격자의 앱이 모두 있다 |
| swayidle | `swayidle -w timeout 3600 true`가 2초 동안 살아 있다(ext-idle-notify) |
| clipboard | wl-copy로 넣은 것을 wl-paste가 그대로 읽는다(data-control) |
| journal | 세션 로그(`~/.local/state/subline/session.log`)에 ERROR와 패닉이 없다. 세션 시작 뒤의 사용자 저널(warning 이상)과 시스템 저널(err 이상)은 `journal.txt`에 모은다 |
| idle-perf | 10초 동안 CPU 5% 이하, 그릴 창이 없으면 프레임 30개 이하. 그동안 주인이 만졌으면 정보로만 남긴다 |

### 운전 단계

세션을 실제로 몬다. 그래서 문을 둔다: 컴포지터에 검사 훅이 있고(아래), 잠겨 있지 않고, 주인의 마지막 입력(`state.idle_ms`, 화면이 꺼지고 켜지는 것은 세지 않는다)이 `--idle-min`(기본 10분)보다 오래됐거나 화면이 꺼져 있을 때만 돈다. `--force`는 이 문을 넘는다. 문이 닫히면 `gate` 줄이 건너뜀이 된다.

터치와 키는 `subline-check inject serve`가 만든 uinput 장치(아래 [주입기](#주입기))로 넣는다. 단계마다 IPC 상태(보기, 독, 패널, 탭, 포커스, 전체 화면, 회전, 잠김)와 이벤트(`edge-ended`, `window-opened`)로 결과를 확인하고 스크린샷을 남긴다. 시작할 때 perf 계측을 켜고 끝에 분포를 본다.

| 단계 | 하는 것 | 확인 |
| --- | --- | --- |
| prepare | `session.json`을 결과 폴더에 복사, 처음 상태를 적고 패널·독·오버뷰를 닫는다. 화면이 꺼져 있으면 켠다 | |
| inject | uinput 터치스크린과 키보드를 만든다 | libinput이 둘을 보고(`inputs`), 터치스크린이 내장 디스플레이에 닿는다 |
| home | 아래 엣지에서 70 mm 끌기 | 홈, `edge-ended bottom home` |
| search | 키보드로 c a l c | 홈 아이콘이 줄고, 아래 빈 곳 탭에 다시 다 보인다(주인의 입력 모드에 따라 한글로 조합되어도 된다) |
| launch | `home-apps`가 준 자리의 GNOME 계산기(없으면 시계, 문자표, 글꼴)를 탭 | 새 창이 열리고 리본으로 간다 |
| mpv | `mpv --fs av://lavfi:testsrc`(소리 없음), F11 세 번 | 전체 화면 → 타일 → 전체 화면 → 타일 |
| media | | 미디어 탭이 mpv(mpv-mpris)를 따른다 |
| swipe | 세 손가락 왼쪽, 오른쪽 | 포커스가 옮겨 갔다 돌아온다(끝 칸이면 반대쪽) |
| overview | 아래 엣지 40 mm | 오버뷰 |
| dock | 아래 엣지 15 mm | 독 |
| panel | 위 엣지 가운데 끌기, 탭 머리에서 옆으로 두 번, 가운데 탭 탭, 아래 탭 | 알림 → 시스템 → 미디어 → 시스템, 닫힘 |
| control-center | 위 엣지 오른쪽 끌기, 아래 탭 | 열리고 닫힘 |
| pinch | 네 손가락 모으기 | 오버뷰 |
| long-press | 가운데 0.8초 | 스크린샷만(아래 표) |
| traces | 기록한 `edge-bottom-home-1`, `edge-bottom-dock-1`(패널이 바로 서 있을 때만) | 홈, 독 |
| rotation | 센서 훅으로 `left-up`(이미 90이면 `normal`), 돌아간 화면의 위 엣지 끌기, 원래 방향으로 | 출력 회전이 바뀌고 회전 애니메이션이 끝나며, 돌아간 좌표의 터치가 패널을 연다 |
| screen-power | `screen-power` 끄기 2초, 켜기 | 꺼진 동안 프레임 0~1개, 켜면 다시 그린다 |
| vt | `sudo chvt`로 다른 VT(`--vt`, 기본 1, 지금이 1이면 2) 2초, 돌아오기 | 떠난 동안 프레임 0~1개, 돌아와서 다시 그리고 디스플레이가 켜져 있다 |
| lock | `subline-check lock --seconds 4` | 잠기고, 그동안 IPC 셸 동작이 거절되고, 4초 뒤 풀린다 |
| perf | | 느린 프레임(주사 간격을 넘긴 일)이 5% 이하 |
| restore | 연 창을 `close-window`로 닫고 mpv를 끝낸다. 패널·독·오버뷰를 닫고 처음 격자·칸·보기로, 화면이 꺼져 있었으면 다시 끈다. perf를 원래대로 | 창 목록과 보기가 처음과 같고 패널 회전도 같다. `session.json`이 다르면 적는다 |

VT·화면 끄기의 프레임 확인과 perf 기준은 기기의 세션(dmabuf를 내놓고 headless 디스플레이가 없는 것)에서만 판정한다. 시험용 컴포지터는 스크린샷을 위해 언제나 그리기 때문이다. VT 바꾸기는 기기의 세션이 아니면 하지 않는다(시험용 컴포지터 밑에서 VT를 바꾸면 주인의 화면을 가져간다). mpv에는 출력 방식을 정해 준다: dmabuf가 있으면 Wayland GPU 문맥, 없으면 공유 메모리. 맡겨 두면 GPU가 안 될 때 mpv가 drm 문맥으로 내려가 패널을 직접 잡으려 한다.

운전 단계를 기기 밖에서 시험할 때는 headless subline에 `--via replay`로 돌린다: 같은 trace를 IPC `replay`로, 키를 IPC `key`로 넣는다. uinput만 빠진다(그것은 아래 자체 시험이 본다).

```sh
rt=$(mktemp -d /tmp/sl.XXXX); export XDG_RUNTIME_DIR=$rt XDG_CONFIG_HOME=$rt XDG_STATE_HOME=$rt
dbus-run-session -- sh -c 'subline --headless=1904x3040@2 --touch-rotation=0 --notifications --physical-keyboard & sleep 2;
  subline-check live --intrusive --force --via replay --skip vt --out /tmp/drive'
```

### 검사 훅

기기에만 있는 경로를 하드웨어 없이 지나게 하는 IPC다([셸 인터페이스](design/ipc.md)).

- `sensor <normal|left-up|bottom-up|right-up>`: monitor-sensor가 한 말처럼 가속도계 값을 넣는다. 회전 잠금이 아니면 내장 패널이 돈다. DRM에서는 회전 애니메이션(캡처와 셰이더), 출력 회전, 터치 회전이 실제로 돈다.
- `screen-power on|off`: 전원 키·idle과 같은 화면 끄기와 켜기. 전원 키(`device-key 116`)는 뒤집기만 한다.
- 이벤트 `feedback {kind: sound|haptic, name, on}`: 울릴 차례인 효과음과 진동 패턴마다, 설정이 켜져 있는지와 함께. 소리를 내지 않고 효과를 확인한다.
- `state`의 `idle_ms`(주인의 마지막 입력부터), `screen_off`, `rotation_lock`.
- `inputs`: libinput 장치와 터치스크린마다 닿는 디스플레이.
- `home-apps`: 홈이 보이는 동안 아이콘의 자리. 검사는 손가락처럼 그 가운데를 탭한다.
- `close-window <id>`: 검사가 연 창만 닫는다.

### 주입기

`subline-check inject`는 `/dev/uinput`으로 멀티터치 터치스크린(MT 프로토콜 B, 슬롯 10개, `INPUT_PROP_DIRECT`)과 키보드를 만든다. 터치스크린의 축은 기기의 패널(`NVTCapacitiveTouchScreen`, 0..19039 × 0..30399)을 그대로 베끼고, 패널이 없으면 `--axes WxH`(기본 1904x3040)다. uinput 장치는 USB가 아니므로 subline은 패널의 것처럼 내장 디스플레이에 놓는다(`touch_display_of`). 내장 디스플레이가 꺼져 있으면 패널의 터치처럼 버려진다. 따로 설정은 필요 없다.

- 입력: 기록한 trace(패널 원래 좌표 0..1, 기록된 시각 그대로), 합성 제스처(탭, 길게 누르기, n손가락 스와이프, 엣지 끌기, 모으기·벌리기; 보이는 화면의 비율과 mm로 적고, 패널이 돌아 있으면 그만큼 되돌려 원래 좌표로 바꾼다), 키 조합(`alt+F11`), 글자.
- `serve`는 표준 입력의 JSON 줄(`{"play": 파일}`, `{"keys": [...]}`, `{"text": "..."}`)을 받아 줄마다 `ok`로 답한다. 장치를 한 번만 만들어 libinput이 한 번만 본다.
- 권한: `tools/check/install.sh`가 udev 규칙(`/etc/udev/rules.d/72-subline-check.rules`)을 깔아 `input` 그룹이 `/dev/uinput`을 쓰게 한다. 그 그룹의 사용자는 주인처럼 키와 터치를 넣을 수 있게 된다(이미 모든 키를 읽을 수 있는 그룹이다). 규칙이 없으면 검사는 `sudo -n`으로 주입기를 띄운다.
- 격리: `--isolated`로 만든 장치는 같은 규칙이 `ID_SEAT=seat-subline-check`에 앉힌다. seat0의 세션(살아 있는 subline의 libinput)은 그것을 열지 않고, 노드를 직접 연 리더만 본다. `tools/check/inject-selftest.sh`가 이것으로 주입기 자체를 시험한다: 장치를 만들고, 살아 있는 subline이 열지 않았는지 확인한 뒤(열었으면 아무것도 넣지 않고 멈춘다) `libinput debug-events`로 읽어 탭의 자리, 기록한 trace의 길이(5% 안), 키 차례를 맞춰 본다.

uinput 키보드가 있는 동안 subline은 물리 키보드가 붙었다고 본다(화상 키보드가 저절로 뜨지 않는다). 운전 단계가 끝나면 장치가 사라져 원래대로다.

## 설치한 뒤

에이전트가 기기에서 바이너리를 바꾼 뒤의 차례다. 사람은 로그인만 한다.

1. release 빌드를 고치고 `tools/session/install.sh`로 바이너리를 바꾼다.
2. 사람에게 Ctrl+Alt+Backspace 뒤 다시 로그인해 달라고 한다(`nautice say -c visual`, 배너만). 아래 자동 로그인을 켜 두었으면 이 단계도 없다.
3. 새 세션이 뜨면(`subline msg version`이 답하면) `tools/device-check.sh`를 돌린다. 운전 단계는 사람이 기기를 떠난 뒤 `--intrusive`로, 아니면 다음 기회에.
4. `report.md`의 실패를 고친다. 보이는 모습은 스크린샷으로 본다.

### 로그인 없이

로그인을 사람 없이 하는 길은 greetd의 `[initial_session]`이다. greetd는 시작할 때 한 번 이 명령을 그 사용자로 비밀번호 없이 띄우고, 그 세션이 끝나면 평소의 로그인 화면(`[default_session]`)을 보인다.

```toml
[initial_session]
command = "subline-session"
user = "baldur"
```

이것을 켜 두면 에이전트는 바이너리를 바꾼 뒤 사용자 세션을 끝내고(`loginctl terminate-session <id>`) greetd를 다시 시작해(`sudo systemctl restart greetd`, 세션을 먼저 끝내는 까닭은 AGENTS.md) 새 세션에 바로 들어간다. 부팅할 때도 로그인 화면 없이 세션이 뜬다. 그 대가로 기기를 켠 사람은 누구나 주인의 세션을 얻는다. 자체 잠금 화면이 생기기 전에는 잠금도 없다(\[미결\] 자체 잠금 화면). 켤지는 주인이 정한다. 이 레포의 `tools/session/greetd.toml`과 기기의 `/etc/greetd/config.toml`은 바꾸지 않았다.

다른 길은 쓰지 않는다: greetd의 소켓으로 로그인하려면 비밀번호를 알아야 하고, `tools/drm.sh`(seatd)는 로그인 세션이 아니라 설치한 세션 그대로가 아니다.

## 동작마다 확인하는 층

| 영역 | 단위 | headless | 실기기 조용한 | 실기기 운전 | 남은 것 |
| --- | --- | --- | --- | --- | --- |
| 배치 모델(리본, 격자, BSP, 규칙) | 무작위 연산 | 무작위 시험, `verify_invariants` | 창 수(toplevels) | 창 열고 닫기 | |
| 제스처 인식(엣지, 세 ·네 손가락, 모으기, 탭) | 기록 재생 | `replay` | | uinput 합성·기록 trace, `edge-ended` | 주인 손의 느낌(아래) |
| 터치 → 디스플레이 매핑, 터치 회전 | 회전 좌표 | | `inputs` | uinput + `sensor` | 두 터치스크린 동시 |
| 키 경로, 단축키, 한글 조합 | 두벌식 벡터 | IPC `key`, 입력기 시험 | | uinput 키보드(F11, 홈 검색) | |
| 홈, 독, 오버뷰, 패널과 탭, control center | | IPC 상태, 스크린샷 | 스크린샷 | 제스처 + 상태 + 스크린샷 | |
| 길게 누르기 메뉴(독 아이콘, 타일 들기) | | 일부(tiles 시험) | | 스크린샷만 | 메뉴 상태를 IPC로 |
| 전체 화면 | | fullscreen 시험 | | mpv `--fs`, F11 | |
| 미디어 탭(MPRIS) | | 버스 시험 | | mpv-mpris | |
| 회전과 회전 애니메이션 | | `sensor` 훅(애니메이션 없이) | 출력 회전 | `sensor` 훅, DRM 위 애니메이션 | 실제 가속도계 |
| 화면 끄기(DPMS) | | `screen-power` 상태 | 상태 | 끄기·켜기, 프레임 | 패널이 실제로 꺼졌는지 |
| VT 바꾸기, 세션 멈춤·되살리기 | | | | `chvt` 왕복, 프레임 | |
| 잠금(ext-session-lock) | | lock 시험 | | 잠그는 클라이언트 | |
| 진동, 효과음 | | `feedback` 이벤트 | | `feedback` 이벤트 | 모터와 스피커의 실제 출력 |
| 화면 캡처(screencopy), 스크린샷 | | capture 시험 | grim 대 IPC | 단계마다 | |
| foreign-toplevel, data-control, idle-notify | | protocols 시험 | 실제 클라이언트 | | |
| 디스플레이 핫플러그, 모드 설정 | 배치 계산 | `output-add`·`output-remove` | 모드 | | 실제 커넥터와 KMS |
| 프레임 박자, 성능 | | perf 시험 | 쉴 때 CPU·프레임 | 단계 동안 분포 | GPU headless 절 |
| 세션 저장·복원 | | session 시험 | | `session.json` 비교 | |
| 그리터·greetd 로그인 | | greeter 시험 | | | 실제 PAM 로그인(아래) |
| 설정 앱 | 순수 부분 | | | | GTK 화면(아래) |

## 아직 확인하지 못하는 것

| 무엇 | 왜 못 하나 | 계획 |
| --- | --- | --- |
| 실제 모니터 핫플러그와 DRM 모드 설정 | 이 커널에 가상 KMS가 없다. headless의 `output-add`는 KMS를 지나지 않는다 | y705 커널에 `CONFIG_DRM_VKMS`를 켠다. vkms의 configfs(`/sys/kernel/config/vkms`)로 커넥터를 만들고 꽂고 빼며 `subline --drm`이 그것을 보게 한다. 검사에 hotplug 단계(디스플레이 수, `outputs`, 격자 넘기기, 스크린샷)를 더한다 |
| 실제 가속도계 | IIO 더미 장치가 없다. 지금은 `sensor` 훅이 monitor-sensor 자리에 값을 넣는다 | `CONFIG_IIO_SIMPLE_DUMMY`(configfs의 iio sw 장치)를 켜 iio-sensor-proxy가 읽는 가짜 가속도계를 두고, 값을 써서 monitor-sensor → subline 전체를 지난다 |
| 진동 모터와 스피커의 실제 출력 | 소리는 내지 않기로 했고(기기 오디오 DSP가 재생 중 세션이 바뀌면 멈춘다), 모터의 떨림은 읽을 길이 없다 | 효과음은 `pw-dump`로 재생 스트림이 생겼다 사라지는지를 소리 없이 본다(널 싱크로 보낸 `SUBLINE_SOUND_CMD`나 음소거 싱크). 진동은 `feedback` 이벤트와 force-feedback 장치에 올라간 효과(EVIOCSFF 성공, 쓰기 성공)를 로그로 확인하는 데서 멈춘다 |
| 손맛(스프링, 던지기, 고무줄) | 느낌은 사람의 것이다 | 느낌을 수치로 바꾼다: 기록한 trace를 넣고 perf 덤프나 새 IPC로 프레임마다의 위치 궤적을 받아, 손가락을 따르는 지연(프레임 수), 놓은 뒤 스프링의 오버슈트와 안착 시간, 던지기의 거리를 기준값과 비교한다. 기준값은 주인이 좋다고 한 빌드의 궤적이다 |
| 길게 누르기 메뉴, 독 메뉴, 타일 들기의 화면 | IPC 상태에 없다 | 메뉴와 들린 타일을 `state`에 내놓는다(`menu`, `lifted`). 그때까지 운전 단계는 스크린샷만 남긴다 |
| 패널이 실제로 꺼졌는지(DPMS) | 프레임이 멈춘 것만 본다 | DRM 커넥터의 `DPMS`·`ACTIVE` 속성을 IPC `outputs`에 내놓는다(sysfs의 DRM 쓰기는 하지 않는다) |
| headless 회전 스크린샷 | headless 캔버스가 회전한 출력도 모드 크기(세로)로 그려, `sensor`로 돌린 뒤의 스크린샷이 잘린다(2026-10-13 운전 단계 시험에서 봄) | headless 캔버스를 출력 회전에 맞춘다(GPU headless 작업과 함께) |
| 두 터치스크린 동시 | 인식기가 하나다([코드 구조](architecture.md#남은-것)) | 인식기를 장치마다로 나눈 뒤 주입기로 장치 둘을 만들어 동시에 넣는다 |
| 실제 PAM 로그인(그리터 → greetd → 세션) | 비밀번호가 필요하다 | 시험 사용자를 만들어 그 비밀번호로 주입기가 그리터에 친다. 주인이 사용자를 만들지 정한다 |
| 설정 앱의 화면 | GTK 앱을 몰 도구가 없다 | headless subline 위에 띄워 AT-SPI(접근성 버스)로 위젯을 찾고 누르며 스크린샷을 남긴다 |
| 블루투스 키보드, 외부 USB 터치 모니터 | 기기가 있어야 한다 | 주입기에 `BUS_USB`로 만드는 옵션을 더해 USB 터치 모니터의 매핑(`[touch] output`)을 본다. 블루투스는 uhid로 같은 것을 만든다 |

## 정한 것 \[잠정\]

- 운전 단계의 문: 주인의 마지막 입력에서 10분, 또는 화면이 꺼져 있을 때. 쉰 시간은 화면이 꺼지고 켜지는 것으로 다시 세지 않는다.
- 쉴 때의 기준: CPU 5%, 10초에 프레임 30개. grim과 IPC 스크린샷의 차이는 채널마다 평균 8.
- 느린 프레임 5% 넘으면 실패.
- 홈에서 여는 앱: GNOME 계산기, 시계, 문자표, 글꼴 가운데 처음 깔린 것.
- 주입한 장치의 이름은 `subline-check touchscreen`·`keyboard`, 격리하면 `subline-check isolated …`.
