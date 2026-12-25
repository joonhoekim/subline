# 시험과 검증

[← 설계](design.md) · [코드 구조](architecture.md)

무엇을 바꾸면 무엇으로 확인하는지, 그 도구를 어떻게 쓰는지를 적는다. 목표는 모든 동작을 눈으로 보지 않고 확인하는 것이다. 층은 아래로 갈수록 실제에 가깝고 느리다. 아직 확인할 수 없는 것은 [아직 확인하지 못하는 것](#아직-확인하지-못하는-것)에 계획과 함께 둔다.

## 층

| 층 | 무엇으로 | 어디서 | 확인하는 것 |
| --- | --- | --- | --- |
| 단위 | `cargo test -p subline-<크레이트>`, 컴포지터 모듈의 `#[cfg(test)]` | 어디서나 | Smithay에 기대지 않는 크레이트(calendar, check, color, config, countdown, cursor, desktop, geom, gesture, grid, hangul, hanja, i18n, ime, ipc, languages, layout, look, motion, osk-layout, power, services, sysinfo, tutorial, settings의 순수 부분)의 계산 |
| headless | `cargo test -p subline` | 어디서나 | 진짜 `subline --headless`를 IPC와 Wayland 클라이언트로 조작한다. pixman으로 그려 그리기 경로도 거치고, 디버그 빌드라 `verify_invariants`가 돈다 |
| GPU headless | `SUBLINE_TEST_GPU=1 cargo nextest run -p subline` | 렌더 노드가 있는 곳 | GLES 그리기, dmabuf, 화면 셰이더, 회전 애니메이션, damage 추적([GPU headless](#gpu-headless)) |
| 포털 끝까지 | `SUBLINE_TEST_XDPW=<xdpw 바이너리> cargo test -p subline --test portal xdpw` | 세션의 PipeWire가 있는 곳 | xdg-desktop-portal-wlr이 headless에 붙어 고른 창의 PipeWire 영상을 만든다 |
| 장면 비교 | `tools/scenes.sh` | 같은 기계에서 두 빌드 | 정한 장면들의 화소([장면 비교](#장면-비교)) |
| 성능 기준선 | `tools/bench.sh` | 기준선을 만든 기계 | 시나리오마다 프레임 비용, CPU 시간, 메모리([성능 기준선](#성능-기준선)) |
| DRM(vkms) | `tools/drm-check.sh` | vkms가 있는 커널, 세션 옆에서 | 진짜 udev 백엔드: KMS, 핫플러그, pageflip, DPMS, libinput, 회전, screencopy, 잠금, 다시 시작([DRM 검사](#drm-검사)) |
| VM | `tools/vm.sh` | nix와 `/dev/kvm`이 있는 곳 | 작업 트리의 빌드를 로그인 세션으로 쓰는 NixOS 창: 진짜 KMS·libinput·logind·PAM·로그인 화면을 손으로 본다([VM](#창으로-보는-vm-toolsvmsh)) |
| 실기기 조용한 단계 | `tools/device-check.sh` | 기기의 살아 있는 세션 | 읽기만: IPC, 디스플레이, 입력 장치, 스크린샷, 실제 클라이언트, 로그, 쉴 때의 CPU([실기기 검사](#실기기-검사)) |
| 실기기 운전 단계 | `tools/device-check.sh --intrusive` | 기기의 살아 있는 세션 | uinput 터치와 키, 회전, 화면 끄기, VT 바꾸기, 잠금, 실제 앱 |

## 단계

워크스페이스의 시험(단위, headless)은 세 단계로 돌린다. 어느 시험이 어느 경로를 보는지는 단계가 고르고, 그 밖에 돌릴 도구는 [무엇을 바꾸면 무엇을 돌리나](#무엇을-바꾸면-무엇을-돌리나)에 있다.

| 단계 | 명령 | 돌리는 것 |
| --- | --- | --- |
| 고치는 동안 | `just check [REV]` | `cargo fmt --all --check`, 바뀐 크레이트의 clippy(경고가 하나라도 있으면 실패), `just test-changed`가 고른 시험 |
| 바꾼 것의 시험 | `just test-changed [REV]` | [바뀐 경로가 고르는 시험](#바뀐-경로가-고르는-시험) |
| 커밋 전 | `just test` | 모든 크레이트의 시험을 [cargo nextest](#cargo-nextest)로, 그리고 doc 시험 |

`just test-changed`만 통과한 것은 커밋하지 않는다. 표가 모르는 관계는 `just test`가 잡는다.

### 바뀐 경로가 고르는 시험

`tools/test-changed.py`가 REV(기본은 `HEAD`)에 대한 작업 트리와 index, git이 아직 모르는 파일을 보고 고른다. `tools/test-changed.py explain [REV]`는 경로마다 무엇을 골랐는지 보인다.

- 크레이트의 경로는 cargo의 의존 관계로 고른다: 그 크레이트와 그것에 기대는 크레이트의 시험이다.
- 컴포지터의 통합 시험은 `tools/test-changed.toml`의 행이 고른다. 경로가 든 행의 시험 파일과 컴포지터의 단위 시험이 돈다. 다른 크레이트의 경로도 행에 있으면 컴포지터에서는 그 행의 시험만 돈다.
- 행에 없는 컴포지터의 경로(`state.rs` 같은 넓은 모듈, `tests/common/`)는 컴포지터의 시험 전체를 돌린다. 시험 파일을 고치면 그 파일이 돈다.
- 크레이트 밖의 경로는 표의 `nothing`(문서, 기기 도구)이면 아무것도 돌리지 않고, `everything`(`Cargo.lock`, flake, nextest 설정)이거나 표에 없으면 전체를 돌린다.
- 표가 낡지 않게 `tests/changed.rs`가 확인한다: 표의 시험 이름과 경로가 있고, 모든 시험 파일이 어느 행이나 `broad`(전체와 함께만 도는 것)에 있다. 시험 파일을 더하면 표에 넣는다.

### cargo nextest

`just test`와 `just test-changed`는 [cargo nextest](https://nexte.st)로 시험마다 프로세스 하나를 띄워, 모든 크레이트의 시험을 한꺼번에 나눠 돌린다. 설정은 `.config/nextest.toml`이다. `cargo test`도 같은 시험을 돌린다.

- 시험끼리 프로세스의 상태를 나누지 않는다. 임시 파일과 폴더는 이름에 pid를 넣는다.
- DRM 시험은 카드 하나를 쓰므로 test-group `drm`으로 하나씩 돈다.
- 오래 걸리는 시험과 GPU 시험은 test-group `heavy`다. 먼저 시작해 실행의 끝을 늦추지 않고, 한 번에 넷까지만 돌아 나머지 시험이 기계를 쓴다.
- 멈춘 시험은 1분마다 느리다고 알리고 5분에 끊는다.
- nextest는 doc 시험을 돌리지 않는다. `just test`가 `cargo test --workspace --doc`으로 따로 돌린다.

## 무엇을 바꾸면 무엇을 돌리나

[단계](#단계)의 시험에 더해 돌릴 것이다.

| 바꾼 것 | 돌릴 것 |
| --- | --- |
| 그리기(GLES, dmabuf, 셰이더, 회전) | `SUBLINE_TEST_GPU=1 cargo nextest run -p subline` |
| 그리기나 셸 화면의 리팩터 | `tools/scenes.sh --against <리비전>`, 차이 0 |
| 그리기, 프레임, 셸 화면, 데이터 제공, IPC | `tools/bench.sh --only <고친 곳>` |
| udev 백엔드, 출력 적용, 프레임 박자, 회전, 스크린샷·화면 복사, 입력 장치 매핑, 입력 경로 | `tools/drm-check.sh` |
| 기기에 새 이미지 | [설치한 뒤](#설치한-뒤)의 차례 |
| `tools/session/install*.sh` | [설치 스크립트 시험](#설치-스크립트-시험) |
| 주입기 | `tools/check/inject-selftest.sh`([주입기](#주입기)) |
| 동작이나 제스처 | `crates/tutorial/steps.toml`과 [둘러보기의 시험](#둘러보기의-시험) |

## headless 시험

`crates/compositor/tests/*.rs`가 시험이고 도우미는 `tests/common/`에 한 번만 둔다.

### headless 시험이 같은 결과를 내는 법

결과가 기계와 그 바쁨에 따라 바뀌지 않아야 실패를 믿을 수 있다. 실패하면 다시 돌리기 전에 원인(시간을 기다리는지, 기계의 것이 그려지는지)을 찾는다.

**기계의 것이 그려지지 않는다.** 시험의 컴포지터(`common::isolated`의 환경)는:

- 시계는 `SUBLINE_CLOCK`(유닉스 초)과 `TZ=UTC`로 한 시각에 고정된다. `/sys`·`/proc`는 `SUBLINE_SYSINFO_ROOT`의 바뀌지 않는 작은 파일 트리에서 읽는다.
- 앱: 시험의 `XDG_DATA_HOME`·`XDG_DATA_DIRS`에 아이콘 없는 앱 34개. 34개면 세로 화면의 마지막 줄에 둘이 남아 가운데가 비고, 시험들이 거기를 빈 곳으로 탭한다. 아이콘 테마만 기계의 것을 그대로 쓴다.
- 서비스: headless는 D-Bus 서비스와 `wpctl`을 띄우지 않는다. 띄우는 시험(`tests/control.rs`)은 `--system-services`로 제 버스의 가짜 NetworkManager·BlueZ에 붙는다(`DBUS_SYSTEM_BUS_ADDRESS`가 없으면 시작하지 않는다). `SUBLINE_WPCTL=false`, `SUBLINE_PW_DUMP=false`, `SUBLINE_RFKILL`, 빈 `SUBLINE_RECORDER`, `SUBLINE_SOUND_CMD`로 기계의 소리·무선·녹화에 닿지 않는다. 효과음은 이벤트 `feedback`으로 본다.
- 설정: `common::BASE`가 깔린다. 그림과 자리를 박은 시험이 기본값이 바뀔 때마다 깨지지 않게 하는 옛 값들이고, 시험이 같은 키를 적으면 시험의 값이 이긴다. `SUBLINE_TEST_SET=섹션.키=값,…`은 시험 전체를 설정 하나만 바꿔 돌린다.
- 달력은 시험의 `calendars`만 읽는다(`common::calendar::sample`). libinput이 없어 물리 키보드가 없는 것으로 본다(`--physical-keyboard`).

**시간이 아니라 일어난 일을 기다린다.** 바쁜 기계는 느려질 수만 있다.

- 그렸다: 시험 클라이언트는 커밋 뒤 `wl_display.sync`의 답이 와야 그렸다고 한다(`Synced`). 그 뒤의 스크린샷에는 그 버퍼가 보인다. `TestWindow::caught_up()`은 보낸 configure를 다 들은 뒤 마지막 것을 그렸는지 기다린다.
- 긴 누름: 상태의 `long_presses_waiting`이 0이 될 때까지 누른다(`Compositor::wait_held()`).
- 설정: 상태의 `settings_reads`가 늘 때까지(`Compositor::configure()`).
- 프레임: 정한 시간 동안의 수가 아니라 정한 수가 걸린 시간을 잰다. 시간과 견주는 것은 상한(주사율보다 빠르지 않다)뿐이다.
- IPC 질의(state, outputs, perf status)는 다시 그리기를 부르지 않는다. 그래서 "다른 디스플레이는 가만히 있다"를 볼 수 있다.
- 키: 누르고 떼는 키는 `Request::KeyTap`으로 한 번에 보낸다. 따로 보내면 그 사이에 셸의 키 되풀이가 들 수 있다. 누른 채 두는 키(Shift, Mod)만 `Request::Key`.
- 움직이는 그림: 첫 프레임 하나가 아니라 움직이는 동안(`animating`) 찍은 모든 그림이 처음 자리와 멈춘 자리 사이에 있는지 본다. 늦게 찍힌 그림은 시험을 약하게 할 뿐 실패시키지 않는다.
- 가짜 서비스: 상태를 옮기기 전에 그 호출이 왔는지(`system.calls()`) 기다린다. 늦게 온 호출이 옮긴 상태를 덮어쓴다.
- 남은 `sleep`은 "그동안 아무 일도 없다"를 보는 것뿐이다. 느린 기계에서는 통과만 한다.

이 원칙은 바쁜 루프와 다른 빌드를 곁에 두고 전체 시험을 수십 번 연달아 돌려 확인한다. 환경이 없어 건너뛰는 시험은 `common::skipped`로 `<시험>: skipped, <없는 것>`을 stderr에 바로 쓴다(libtest는 통과한 시험의 출력을 감춘다).

### headless가 흉내 내는 것

- 디스플레이: `--headless=WxH[@배율],…`(첫째가 주 디스플레이), IPC `output-add`·`output-add-twin`·`output-remove`. 모드 바꾸기용 모드 몇 가지를 내놓고, EDID는 꽂힌 차례라 다시 꽂은 모니터가 같은 모니터다. 물리 크기는 Y705 패널로 보아 기기에서 녹화한 터치가 그대로 맞는다. vblank는 주기에 맞춘 타이머다.
- 입력: `replay`(기록한 trace), `pointer-motion`·`pointer-button`·`pointer-axis`, `key`, `device-key`(evdev 코드: 음량, 밝기, 마이크, 미디어, 전원), 아래 검사 훅.
- 상태는 IPC `state`로 읽어 단언한다. 필드의 출처는 `subline msg help`와 `crates/ipc`다.

### 검사 훅

기기에만 있는 경로를 하드웨어 없이 거치게 하는 IPC다. 목록은 `subline msg help`가 출처다.

- `sensor <normal|left-up|bottom-up|right-up>`: 가속도계 방향. 센서를 따르는 동안(상태의 `auto_rotate`) 내장 패널이 돈다. `rotation-lock`.
- `light <lux>`(조도), `backlight [value]`(읽거나 바로 두기, 하한 밑과 0도), `keyboard-backlight [value]`, `switch lid|tablet-mode on|off`, `screen on|off`(전원 키의 화면 끄기).
- `touchpad {gesture, time_us}`: 터치패드 제스처 하나. `pad-scroll`, `pad-contacts`(headless만, 손가락의 자리 mm): 터치패드 없이 가장자리 스크롤 이어 가기 경로를 거친다.
- `pen …`, `pen-tablet on|off`: 가짜 펜.
- `candidates`(headless만): 변환 엔진 없이 후보를 보인다. `{"strip": true}`는 화상 키보드 위에 줄의 자리를 두고, `{"show": {"given": …, "language": "ja"}}`는 엔진이 줄 후보(`subline_ime::Candidates`, `null`이면 거둔다)를 그 언어의 한자 모양으로 보인다. 보이는 것과 셸이 엔진에 물을 것은 `state`의 `candidates`에 있다.
- `power`(headless만): 정책 시계 앞당기기, logind 흉내(`prepare-for-sleep`, `session-lock`, `session-unlock`), 충전기, 자체 잠금 풀기와 깨뜨리기. headless는 PAM을 부르지 않는다: `SUBLINE_TEST_PASSWORD`가 비밀번호이고(없으면 모두 틀린다), `SUBLINE_TEST_CHECK_DIES`면 검사 스레드가 답 없이 죽는다(틀린 것으로 끝나야 한다).
- `inputs`(장치와 닿는 디스플레이), `home-apps`·`home-menu`·`home-buttons`·`home-found`(누를 것들의 자리), `close-window`·`focus-window`(검사가 연 창만).
- 이벤트 `feedback {kind: sound|haptic, name, on}`: 울릴 차례인 효과음과 진동. 소리 없이 효과를 확인한다.
- 상태의 `idle_ms`, `screen_off`, `rotation_lock`.

### 그림을 남기는 시험

`SUBLINE_CHECK_SHOTS=<폴더>`가 있으면 그림을 남긴다. 개발자가 눈으로 볼 모습에 쓴다.

- `cargo test -p subline --test control`: control center.
- `cargo test -p subline --test calendar -- --ignored`: 시험 달력을 ko·en으로.
- `cargo test -p subline --test text_size -- --ignored`: 모든 셸 화면을 글자 크기 1.0·1.5·1.6, 세로·가로로.

### 손으로 보는 headless: `tools/try.sh`

모습을 보거나 키를 넣어 볼 때는 즉석 스크립트 대신 이것을 쓴다. `start [WxH]`가 제 런타임·설정·상태 디렉터리에서 `SUBLINE_SOCKET`과 `WAYLAND_DISPLAY`를 지우고 headless를 띄우고, 다른 하위 명령은 그 소켓을 이름으로 부른다: `key`(키 이름, 치는 글자, `ctrl+v` 같은 조합), `copy`, `msg`, `shot [파일] [x,y,w,h]`, `run`(앱을 따로 둔 D-Bus로), `env`, `log`, `stop`. 앱과 아이콘은 이 기계의 것이다. 일본어와 중국어의 엔진은 [`tools/dev/ime-data.sh`](#변환-엔진의-시험)를 한 번 돌려 두거나 `SUBLINE_IME_DATA`를 정하면 쓴다.

환경에 살아 있는 세션의 `SUBLINE_SOCKET`이 있으면 맨 `subline msg`는 그 세션에 붙는다. headless에는 `try.sh msg`를 쓴다.

### 창으로 보는 VM: `tools/vm.sh`

쓰고 있는 세션을 다시 시작하지 않고 손으로 써 본다. QEMU 창 안의 NixOS([`nix/vm.nix`](../nix/vm.nix))가 작업 트리의 subline으로 바로 로그인한다.

```sh
tools/vm.sh                       # 빌드하고 띄운다. 이미 떠 있으면 새 빌드로 제자리에서 다시 시작
tools/vm.sh --release --no-build  # release로, 마지막 빌드 그대로
tools/vm.sh msg state             # 그 안의 subline msg. ssh, shot, key도 있다
tools/vm.sh stop                  # 끈다. reset은 디스크(설정과 홈)도 지운다
tools/vm.sh drm-check             # DRM 검사를 창 없는 VM에서
```

- 처음 한 번은 VM을 만드느라 650 MB쯤 받는다. 그 뒤로는 cargo 빌드 다음에 20초쯤이면 뜬다. 빌드는 언제나 nix 개발 셸에서 한다.
- 포인터가 창 위에 있으면 Super를 포함한 키가 VM으로 가고, 창을 벗어나면 돌아온다. 터치도 전달되지만, 화면 가장자리에서 시작한 제스처는 바깥 세션이 먼저 받는다. 창 크기를 바꾸면 VM의 해상도가 따라간다.
- 사용자는 `dev`, 비밀번호도 `dev`(잠금 화면)다. 호스트가 NixOS이면 호스트의 앱도 홈에 보인다. 설정과 로그인은 VM의 것이다.
- ssh는 이 컴퓨터의 127.0.0.1에서만, 따로 만든 키로 된다.
- 디스크, 키, 로그는 `$XDG_STATE_HOME/subline/vm`에 있어서 `target`을 지워도 남는다. 체크아웃이 여럿이어도 VM은 하나다.
- 없는 것: 소리, 센서, 배터리, 백라이트, 펜. 프레임 박자와 지연도 기기와 다르므로 손맛의 마지막 확인은 [기기에서](#설치하지-않고-내-세션에-넣기) 한다.
- GPU가 없는 화면(소프트웨어 렌더러) 위에 창을 띄우면 QEMU가 죽을 수 있다.

## GPU headless

`subline --headless[=…] --gpu[=/dev/dri/renderDN]`은 디스플레이마다 렌더 노드(기본은 첫 `renderD*`)에 GLES 렌더버퍼를 두고 기기와 같은 GPU 단계(셸 요소, 회전 애니메이션, 화면 셰이더)로 그린다. 렌더 노드는 DRM master도 seat도 필요 없어 세션 옆에서 돈다.

- 렌더버퍼는 패널의 픽셀 그대로이고 출력의 회전을 입혀 그린다(CRTC가 읽는 모양).
- linux-dmabuf를 그 노드로 내놓아 GPU로 그리는 앱이 기기처럼 버퍼를 넘긴다. 시험의 `DmabufWindow`는 GBM 버퍼를 넘긴다.
- `perf`의 render는 GL 호출을 내는 시간, submit은 GPU 펜스를 기다린 시간이다.
- IPC `screenshot`은 셰이더 앞의 프레임을 새로 그린 것, `--shown`은 디스플레이의 버퍼가 지금 담은 것(damage마다 덧그린 결과, 셰이더 뒤)이다. 둘이 같아야 damage 추적이 맞다([화면 캡처](design/capture.md)).

`tests/gpu.rs`는 GPU와 pixman의 그림이 같은지(채널마다 3 안으로 99.5%), dmabuf 창, 셰이더의 자리, damage 추적(버퍼가 새로 그린 프레임과 같다), 회전을 본다. 렌더 노드가 없으면 건너뛴다.

pixman은 색을 버리고 GPU는 반올림해 같은 색이 한 단계 다를 수 있다. 화소를 그대로 견주는 시험은 그만큼을 받는다.

## DRM 검사

`tools/drm-check.sh`는 vkms 가상 카드와 따로 둔 시트(`seat-subline-check`)에 두 번째 `subline --drm`을 띄워 진짜 KMS·핫플러그·pageflip·libinput을 거친다. 쓰고 있는 세션(seat0, 패널의 카드)·입력·센서에 닿지 않고 소리와 진동도 없어 언제든 돌려도 되고 개발자를 부르지 않는다. 2분쯤 걸린다. 커널을 바꾼 뒤에도 돌린다. sudo를 쓸 수 없거나 이 컴퓨터의 udev에 손대지 않으려면 `tools/vm.sh drm-check`로 VM 안에서 돌린다. 보고서는 `target/vm-check/share/out`에 생긴다. VM에서는 컴퓨터가 바쁘면 vblank의 프레임 수가 모자랄 수 있다.

```sh
tools/drm-check.sh                # 준비, 시험, 정리, 보고
tools/drm-check.sh --no-live      # 운전 단계 전체는 빼고
tools/drm-check.sh -- uinput      # cargo test의 거르기
tools/drm-check.sh setup          # 카드와 규칙만(손으로 띄워 볼 때), teardown으로 치운다
```

- 준비: udev 규칙과 도는 동안 카드·`/dev/uinput`을 사용자에게 주는 규칙을 `/run/udev/rules.d`에 둔다(NixOS에서도 된다). vkms configfs에 CRTC·커넥터 셋인 카드를 만든다: Virtual-1은 내장 패널, Virtual-2·3은 처음엔 빠진 모니터이고 시험이 sudo 없이 꽂는다. 카드가 그 시트에 앉지 않았으면 아무것도 띄우지 않는다.
- 띄우기: `LIBSEAT_BACKEND=noop`으로 노드를 직접 연다. 런타임·`HOME`·세션 버스는 시험의 것이고, 진짜 가속도계는 잡지 않고(`SUBLINE_ACCELEROMETER=off`) 방향은 IPC `sensor`로 넣는다. `tests/drm.rs`는 `SUBLINE_DRM_CHECK_CARD`가 없으면 건너뛴다.
- 커널 쪽 확인은 `sudo -n cat /sys/kernel/debug/dri/N/state`다. sudo가 안 되면 그것만 빼고 알린다.
- 결과: `~/subline-checks/<시각>-drm/report.md`(시험마다 ok/FAILED와 잰 값), `shots/`, 실패한 시험의 `logs/`, `live/report.md`.

| 시험 | 통과 기준 |
| --- | --- |
| card and seat | Virtual-1이 내장·주 디스플레이로 켜짐. 다른 누구도 카드를 열지 않았고 subline은 다른 카드와 seat0의 입력을 열지 않았다 |
| vblank | 새것 없는 창도 2초에 프레임 콜백 90~130번. GL 창(`es2gears_wayland`)이 있으면 출력마다 2초에 flip 110번 넘게, 간격(커널 vblank 시각 사이)이 8.4 ms 아래이거나 33.4 ms 넘는 일이 거의 없다 |
| gamma | 야간 조명과 화이트 포인트가 GAMMA_LUT에, 흑백이면 셰이더로. gamma-control 클라이언트의 램프가 LUT가 되고 둘째는 `failed` |
| hotplug | 모니터가 패널 오른쪽, 빼면 그 격자가 패널로 와 기다리고, 다시 꽂으면 돌려받는다. 셋이면 CRTC 셋 |
| mirror | 거울은 자리가 없고 그림이 같다(평균 차 4 아래), 모니터만 남으면 셸을 그린다 |
| modes | KMS의 모드와 스크린샷 크기, 다시 꽂아도 새 세션에서도 같은 모드 |
| dpms | 끄면 CRTC가 꺼지고 프레임 0~1개, 켜면 다시 그린다 |
| readback | IPC 스크린샷, 셸의 스크린샷, grim이 평균 8 이하로 다르다 |
| sensor | 패널이 돌고 애니메이션이 오류 없이 끝나며, 스크린샷이 세워진 크기로 같다. KMS 모드는 그대로 |
| tablet-mode | 켜진 채 생긴 uinput 스위치를 알고 센서를 따른다. 끄면 패널이 기본 방향으로 돌아오고 돌지 않는다 |
| uinput | 검사 시트의 터치스크린과 키보드가 패널에 놓이고, 엣지 끌기가 패널을 열고, 친 글자가 홈 검색에 든다 |
| pen | uinput 펜의 모든 표본이 tablet-v2 창에 보인다. p90이 다섯 프레임을 넘으면 실패 |
| usb touch | `[touch] output`의 디스플레이에 놓이고 거기서 엣지가 패널을 연다 |
| lock | 잠기고 잠금 표면이 그려지며 풀린다 |
| restart | PID가 같고 패널이 다시 켜지며 카드를 쥔 디스크립터 수가 전과 같다. 프레임 콜백과 알림 이름이 돌아온다 |
| live | 운전 단계 전체(`--isolated`, vt·journal·traces 빼고)가 통과 |

기기에 달린 것: 모든 키보드를 잡는 리매퍼는 검사 시트의 키보드도 잡는다([리매퍼 함정](#주입기)). live의 `media`는 mpv-mpris가 있어야 한다. vkms를 GPU가 그려 주지 않는 기계(llvmpipe)에서는 `idle-perf`·`perf`를 건너뛴다.

## 실기기 검사

`tools/device-check.sh`는 `subline-check`(`crates/check`, 패키지에 들지 않는다)를 빌드하고 `subline-check live`를 돌린다. 소켓은 `$SUBLINE_SOCKET`, 없으면 `$XDG_RUNTIME_DIR`의 가장 새 `subline.*.sock`이고, 그 이름에서 `WAYLAND_DISPLAY`와 pid를 얻는다. SSH로 붙은 에이전트도 그대로 쓴다.

```sh
tools/device-check.sh                                   # 조용한 단계만
tools/device-check.sh --intrusive                       # 운전 단계까지, 바로
tools/device-check.sh --intrusive --only home,rotation
tools/device-check.sh --intrusive --skip vt,lock
```

결과는 `~/subline-checks/<시각>/`: `report.md`, `report.json`, 단계마다의 스크린샷, 넣은 제스처의 trace(`subline msg replay`로 다시 넣는다), 상태·perf의 JSON, `journal.txt`. 에이전트는 `report.md`를 읽고 실패한 줄의 스크린샷을 본다. 개발자에게는 스크린샷으로도 알 수 없는 것만 묻는다. 실패가 있으면 끝 상태 1이다.

### 조용한 단계

언제 돌려도 된다. 바꾸는 것은 잠깐 켜는 perf 계측과 클립보드 왕복(원래 클립보드 내용을 되돌려 놓는다)뿐이다.

| 검사 | 통과 기준 |
| --- | --- |
| version | 스키마가 맞고 데스크톱 클라이언트가 기대는 전역(session-lock, screencopy, idle-notify, foreign-toplevel, data-control, layer-shell, input-method)이 있다 |
| state, outputs | 정보. 켜진 디스플레이마다 모드와 주사율 |
| inputs | 터치스크린이 모두 어느 디스플레이에 닿고, 그 가운데 내장 디스플레이가 있다 |
| screenshots | 디스플레이마다 모드(돌았으면 뒤바뀐) 크기이고 한 색이 아니다 |
| grim | `grim -o`가 IPC 스크린샷과 크기가 같고 채널마다 평균 8 이하로 다르다 |
| toplevels | foreign-toplevel이 격자의 창만큼 있다 |
| swayidle | `swayidle -w timeout 3600 true`가 2초 동안 살아 있다 |
| clipboard | wl-copy로 넣은 것을 wl-paste가 그대로 읽는다 |
| session | `subline-session.target`과 `graphical-session.target`이 활성이고 실패한 자동 시작 유닛이 없다 |
| journal | 세션 로그에 ERROR와 패닉이 없다(마지막 `restarted` 뒤만) |
| idle-perf | 10초 동안 CPU 5% 이하, 그릴 창이 없으면 프레임 30개 이하. 그동안 사용자가 기기를 만졌으면 정보로만 |

### 운전 단계

부르면 바로 돈다: 사용자가 기기에서 손을 뗐는지 기다리지 않는다. 문(`gate`)은 검사 훅이 있는지만 본다. 잠긴 세션은 logind로 풀고(`loginctl unlock-session`) 끝에 다시 잠근다. 바깥 잠금 클라이언트(`lock.command`)는 logind가 풀지 못해 문이 닫힌다. 터치와 키는 [주입기](#주입기)로 넣고, 단계마다 IPC 상태와 이벤트(`edge-ended`, `window-opened`)로 확인하고 스크린샷을 남긴다.

| 단계 | 하는 것 → 확인 |
| --- | --- |
| prepare | 열린 판을 닫고 영문으로, 꺼진 화면을 켠다 → 못 하면 실패 |
| inject | uinput 터치스크린과 키보드 → libinput이 보고 내장 디스플레이에 닿는다 |
| home, overview, dock | 아래 엣지 70·40·15 mm → 홈(`edge-ended bottom home`), 오버뷰, 독 |
| search | c a l c → 홈 아이콘이 줄고 빈 곳 탭에 다시 다 보인다 |
| launch | GNOME 계산기(없으면 시계, 문자표, 글꼴) 탭 → 새 창, 칸 화면 |
| mpv, media | `mpv --fs av://lavfi:testsrc`, F11 세 번 → 전체 화면과 타일이 번갈고, 미디어 탭이 mpv를 따른다 |
| swipe | 세 손가락 왼쪽, 오른쪽 → 포커스가 갔다 돌아온다 |
| panel, control-center | 위 엣지 가운데·오른쪽 끌기, 탭 넘기기 → 알림 → 달력 → 시스템, 열리고 닫힘 |
| pinch | 네 손가락 모으기 → 오버뷰 |
| long-press | 가운데 0.8초 → 스크린샷만 |
| traces | 기록한 엣지 trace → 홈, 독. trace는 패널의 비율이라 세로로 긴 패널이 기본 방향일 때만 |
| rotation | `sensor`로 돌리고 돌아간 위 엣지 끌기 → 출력이 돌고 돌아간 좌표의 터치가 패널을 연다. 회전 잠금이면 건너뛴다 |
| screen-power | 끄기 2초, 켜기 → 꺼진 동안 프레임 0~1개 |
| vt | `sudo chvt`로 다른 VT 2초 → 떠난 동안 프레임 0~1개, 돌아와 다시 그린다 |
| lock | 동작 `lock`, logind로 풀기, 다음에 `subline-check lock` → 자체 잠금으로 잠기고 풀린다. 클라이언트 잠금 동안 IPC 셸 동작이 거절된다 |
| perf | 느린 프레임이 5% 이하. 평면에 올라간 프레임도 적는다 |
| restore, relock | 처음의 창·보기·판·한/영·화면·잠금으로 → 처음과 같다. `session.json`이 다르면 적는다 |

- VT 바꾸기는 기기의 세션에서만 한다: 시험용 컴포지터 밑에서 VT를 바꾸면 쓰고 있는 화면을 가져간다. perf 기준도 기기의 세션에서만 판정한다.
- mpv에는 출력 방식을 정해 준다. 맡기면 GPU가 안 될 때 drm 문맥으로 내려가 패널을 직접 잡으려 한다.
- 기기 밖에서는 headless에 `--via replay`로 돌린다. 같은 trace를 IPC `replay`로, 키를 IPC `key`로 넣고 uinput만 빠진다:

```sh
rt=$(mktemp -d); export XDG_RUNTIME_DIR=$rt XDG_CONFIG_HOME=$rt XDG_STATE_HOME=$rt
dbus-run-session -- sh -c 'subline --headless=1904x3040@2 --touch-rotation=0 --notifications --physical-keyboard & sleep 2;
  subline-check live --intrusive --via replay --skip vt --out /tmp/drive'
```

### 주입기

`subline-check inject`는 `/dev/uinput`으로 멀티터치 터치스크린(MT B, 슬롯 10개, `INPUT_PROP_DIRECT`, 축은 기기 패널의 것을 베낀다)과 키보드를 만든다. USB가 아니므로 subline은 패널의 것처럼 내장 디스플레이에 놓는다.

- 넣는 것: 기록한 trace, 합성 제스처(화면 비율과 mm로 적고 회전만큼 되돌린다), 키 조합, 글자. `serve`는 표준 입력의 JSON 줄마다 `ok`로 답하고 장치를 한 번만 만든다.
- uinput 키보드가 있는 동안 subline은 물리 키보드가 붙었다고 본다.
- 권한: `tools/check/install.sh`가 udev 규칙을 깔아 `input` 그룹이 `/dev/uinput`을 쓰게 한다. 이미 모든 키를 읽는 그룹이 넣을 수도 있게 되는 것이다. 규칙이 없으면 `sudo -n`으로 띄운다. NixOS에서는 규칙이 `/run/udev/rules.d`에 놓여 다음 부팅까지다.
- 격리: `--isolated`로 만든 장치는 규칙이 `ID_SEAT=seat-subline-check`에 앉혀 seat0의 세션이 열지 않는다. `--usb`를 더하면 `ID_BUS=usb`가 붙어 USB 터치 모니터처럼 `[touch] output`에 놓인다. `subline-check live --isolated`는 운전 단계를 검사 시트에 넣는다.
- 자체 시험: `tools/check/inject-selftest.sh`가 격리한 장치를 만들고, 살아 있는 subline이 열지 않았는지 확인한 뒤(열었으면 멈춘다) `libinput debug-events`로 탭의 자리, trace의 길이(5% 안), 키 차례를 맞춰 본다.
- 리매퍼 함정: 모든 키보드를 잡는(EVIOCGRAB) kanata, keyd는 격리한 키보드도 잡아 그 키를 seat0에 다시 낸다. 그 설정에서 `subline-check isolated keyboard`와 `… usb keyboard`(`5355:0001`)를 뺀다(kanata `linux-dev-names-exclude`, keyd `-5355:0001`). 빠뜨리면 키만 오지 않아 자체 시험과 DRM 검사가 실패한다. 주입기는 제 키보드가 잡혔으면(EBUSY) 치지 않고 "held by another program"으로 멈춘다: 키가 쓰고 있는 세션으로 새지 않는다.

## 설치와 다시 시작

### 설치한 뒤

에이전트가 기기에서 바이너리를 바꾼 뒤의 차례다.

1. `tools/session/install.sh`가 release로 빌드하고 바이너리를 바꾸고, 살아 있는 세션을 바로 [제자리에서 다시 시작](#제자리-다시-시작)한다. 잠긴 세션은 잠긴 채 뜬다. 끝 줄이 "runs the installed binary"인지 본다. 잘못됐으면 `install.sh rollback`.
2. 다시 시작이 안 되면(이 기능 전의 세션, 실패해 로그인 화면) 개발자에게 Ctrl+Alt+Backspace 뒤 다시 로그인을 부탁한다. [로그인 없이](#로그인-없이)가 켜져 있으면 에이전트가 한다.
3. `subline msg version`이 답하면 `tools/device-check.sh --intrusive`.
4. 제자리 다시 시작이었으면 [확인 표](#다시-시작한-뒤-확인할-것)를 맞춰 본다.
5. `report.md`의 실패를 고친다.

NixOS에서는 `install.sh --flake <dir>`이 전환한 뒤 세션을 그 시스템의 바이너리로 다시 시작한다([설치](install.md)).

### 설치 스크립트 시험

`tools/session/install-selftest.sh`는 mount·PID namespace에서 `/usr`, `/etc`, `/var`를 overlay로 덮고 `systemctl`·`udevadm`을 기록만 하게 바꿔, 새 기기(greetd 원래 설정, GDM)부터 설치, `enable`, `[initial_session]`이 든 업데이트, `greeter`, `rollback`, `uninstall`을 돌린다. 기기의 파일과 세션에 닿지 않는다.

- Debian 쪽만 본다(어느 기계에서든 `SUBLINE_INSTALL_DISTRO=debian`). 세션 다시 시작은 기기에서 한 번 `install.sh`로 본다.
- `install-nixos.sh`를 고쳤으면 NixOS 기계에서 `install.sh --flake DIR -- --override-input subline git+file://$PWD`로 깔아 본다.

### 설치하지 않고 내 세션에 넣기

`tools/dev/swap.sh`는 컴포지터, 설정 앱, `subline-ime`의 release 빌드를 `$XDG_STATE_HOME/subline/dev/<커밋>[-dirty-<시각>]/`로 복사하고 세션을 그 파일로 제자리에서 다시 시작한다. 손맛을 볼 때 설치를 건너뛴다. 쓰고 있는 세션을 다시 시작하지만 언제 돌려도 된다.

- 다시 로그인하면 설치된 것으로 돌아온다. 깨진 빌드도 로그인 한 번이면 원래대로다. 어느 이미지인지는 `/proc/<pid>/exe`로 안다.
- 세션은 제 바이너리 옆에 `subline-settings`가 있으면 그 디렉터리를 PATH 맨 앞에 두어, 설정 앱과 `subline msg`도 같은 빌드다.
- NixOS에서는 복사본에 패키지와 같은 rpath(`SUBLINE_RPATH`)를 `patchelf`로 넣고, 설정 앱을 GSettings 스키마(`SUBLINE_SCHEMAS`)를 넣는 스크립트로 감싼다. 없으면 libEGL을 못 찾거나 색 고르기 대화상자가 죽는다. `subline-ime`은 `tools/dev/ime-data.sh`가 찾은 엔진의 디렉터리를 넣는 스크립트로 감싼다. 개발 셸 밖에서 부르면 스스로 `nix develop`으로 들어간다.
- 세션이 `restart <바이너리>`를 알아야 한다: 한 번은 그런 빌드를 설치하고 다시 로그인한다.
- `--no-build`는 마지막 빌드 그대로. `eval "$(tools/try.sh env)"` 뒤에 부르면 그 headless에 넣는다. 복사본은 셋만 남긴다.

### 제자리 다시 시작

`subline msg restart`(동작 `restart`)는 컴포지터가 같은 프로세스에서 제 바이너리를 다시 exec하게 한다. PID가 그대로라 logind 세션, scope, greetd의 자식이 남고 로그인 화면을 거치지 않는다.

1. 요청에 먼저 답하고 루프를 멈춘다. 배치(`session.json`)를 바로 쓴다.
2. `subline-session.target`을 멈추고 5초까지 기다린다. `graphical-session.target`에 딸린 서비스가 디스플레이가 있는 동안 끝난다. 새 이미지가 타깃을 다시 시작한다.
3. 도우미(xwayland-satellite)를 SIGTERM으로 끝내고 1초까지 기다린다. exec는 죽음이 아니라서 그대로 두면 둘이 된다.
4. Wayland 소켓과 IPC 소켓은 듣는 채로 떼어 두고, 넘길 상태(클립보드 기록, 창마다 그 클라이언트의 프로세스)를 파일 이름이 없는 메모리(memfd)에 적는다. 나머지 상태는 로그아웃처럼 버린다: DRM을 시작 전으로 되돌리고(콘솔이 잠깐 보일 수 있다) 시트를 닫는다(logind 백엔드는 `ReleaseControl`을 기다려 받는다).
5. 물려받은 것과 두 소켓 밖의 디스크립터를 close-on-exec로 하고, 처음의 명령줄과 환경에 `SUBLINE_RESTARTED=<Wayland 이름>`과 `SUBLINE_RESTARTED_SOCKETS`(두 소켓의 디스크립터와 파일), `SUBLINE_RESTARTED_CARRIED`(그 메모리의 디스크립터)를 더해 `/proc/self/exe`가 가리키던 경로를 exec한다. 설치가 파일을 바꿨으면 새 파일이다. 버리기가 5초를 넘으면 다른 스레드가 그냥 exec한다.
6. 새 이미지는 넘겨받은 두 소켓에서 그대로 듣는다. 시트 열기를 10초까지 다시 해 보고, 활성 세션인데 15초 안에 pageflip이 없으면 끝나 검은 화면 대신 로그인 화면이 뜬다.
7. 연결되어 있던 클라이언트는 끊긴다. 배치 복원이 앱을 다시 띄우고(스스로 다시 연결한 프로세스의 앱은 빼고), 새 로그인이 아니므로 `grid.start`와 상관없이 보이던 격자·칸·포커스로 돌아온다.

소켓을 넘기는 이유는 둘이다.

- **파일이 그대로다**: 소켓 파일을 이름이 아니라 파일로 쥔 쪽(소켓을 bind mount한 컨테이너, 예를 들어 Waydroid)이 다시 시작한 뒤에도 연결할 수 있다.
- **틈이 없다**: 다시 시작하는 동안 연결한 클라이언트는 거절당하지 않고 기다리다가 새 이미지에 붙는다.

새 이미지는 넘겨받은 소켓이 듣고 있는지, 그 경로에 bind된 것인지, 경로의 파일이 넘겨준 쪽이 알던 파일인지 확인한다. 아니면 닫고 같은 이름으로 다시 bind한다. 소켓을 넘길 줄 모르는 바이너리로 가면 그 바이너리가 다시 bind한다. 이때 옛 파일을 쥔 쪽의 연결은 거절되지 않고 답 없이 기다린다. Wayland 이름의 잠금 파일(`.lock`)은 넘기지 않고 새 이미지가 다시 잡는다.

- `subline msg restart <바이너리>`는 그 파일로 간다. 절대 경로이고, 컴포지터의 사용자나 root의 것이며, 파일과 디렉터리를 남이 쓸 수 없어야 한다. 아니면 아무 일도 없다.
- 잠긴 세션은 잠긴 채 뜬다(옛 이미지가 `SUBLINE_RESTARTED_LOCKED`로 알린다). 잠금은 첫 IPC 답보다 먼저 걸린다.

**logind 경로**(DRM 검사는 noop 백엔드라 거치지 않는다): `ReleaseControl`이 장치를 풀고 VT를 텍스트 모드로 되돌리며, 새 이미지의 `TakeControl`이 다시 그래픽으로 바꾼다. 다른 컨트롤러가 있으면 `TakeControl`은 EBUSY라서 exec 전에 시트를 닫고, 닫지 못했으면 다시 해 본다. 세션은 PID로 찾으므로 같은 세션이고, 세션의 fifo는 greetd의 PAM 프로세스가 쥐어 디스크립터를 닫아도 세션이 끝나지 않는다. 다른 VT에 있을 때 다시 시작하면 비활성으로 뜨고 돌아왔을 때 켜진다.

#### 다시 시작한 뒤 확인할 것

| 확인 | 어떻게 |
| --- | --- |
| 같은 프로세스, 새 바이너리 | 전후의 `pgrep -u $USER -x subline`이 같고 `readlink /proc/<pid>/exe`에 "(deleted)"가 없다 |
| 같은 로그인 세션 | `loginctl show-session <id> -p State -p Active -p Type`이 `active`, `yes`, 전과 같은 Type |
| 시트를 다시 잡았다 | `session.log`에 `restart: exec`, `restarted`가 있고 `the seat is not free yet`, `no frame shown`이 없다. logind 저널에 오류가 없다 |
| 화면이 그린다 | `perf on` 2초 뒤 `perf status`의 프레임이 0이 아니고, `subline msg screenshot`이 셸을 보인다 |
| 입력 | `subline msg inputs`가 전과 같다 |
| 도우미가 하나 | `pgrep -P <pid> -a`에 xwayland-satellite 하나 |
| 앱이 돌아왔다 | `state`의 창이 `session.json`과 같은 자리 |
| 환경 | `systemctl --user show-environment`의 `WAYLAND_DISPLAY`가 같고 자동 시작이 다시 떴다(`device-check`의 `session`) |

개발자에게는 VT가 텍스트로 돌았다 오는 깜박임이 거슬리는지만 묻는다.

### 로그인 없이

제자리 다시 시작이 안 될 때 손을 쓰지 않고 로그인하는 방법은 greetd의 `[initial_session]`이다. greetd가 시작할 때 한 번 그 사용자로 비밀번호 없이 띄우고, 끝나면 평소의 로그인 화면을 보인다.

```toml
[initial_session]
command = "subline-session"
user = "<사용자>"
```

켜져 있으면 에이전트는 세션을 끝내고(`loginctl terminate-session <id>`) greetd를 다시 시작한다. 세션을 먼저 끝내는 이유: 살아 있는 채 다시 시작하면 그 세션을 맡은 옛 greetd 프로세스가 남아, 세션이 끝날 때 옛 설정의 로그인 화면을 하나 더 띄운다. 대가로 기기를 켠 누구나 그 사용자의 세션을 얻으므로, 켤지는 기기의 관리자가 정하고 에이전트는 바꾸지 않는다. greetd의 소켓으로 로그인하는 방법은 비밀번호가 필요해 쓰지 않는다.

### 기기 세션의 로그와 배치 복원

- `~/.config/subline/rust_log`의 첫 줄(예: `subline=debug`)이 기기 세션의 `RUST_LOG`다. 만들거나 지운 뒤 다시 로그인한다. 설치된 스크립트는 고치지 않는다.
- 세션 로그는 `~/.local/state/subline/session.log`다. 로그는 제 스레드가 쓰므로 저널이 늦어도 프레임이 멈추지 않고, 큐가 차면 `log: N lines left out`을 남긴다.
- 세션이 실행한 앱의 출력은 세션 로그가 아니라 저널에 있다: `journalctl --user -t <프로그램>`([실행한 앱의 출력](design/session.md#실행한-앱의-출력)).
- 배치 복원 상태는 `~/.local/state/subline/session.json`이다. 시험 중 앱이 마구 다시 열리면 이 파일을 지우거나 `session.restore = false`.

## 성능 기준선

```sh
tools/bench.sh                    # 모든 시나리오 1번, 나빠지면 끝 상태 1
tools/bench.sh --only overview,dock
tools/bench.sh --runs 5           # 안정된 뒤 기준선을 다시 쓸 때
tools/bench.sh --update           # 이번 결과를 기준선으로
tools/bench.sh --list
```

다른 플래그(`--cpu`, `--dumps DIR`, `--no-pin`)는 스크립트 머리말에 있다. `cargo bench -p subline --bench shell`(`crates/compositor/benches/shell.rs`)을 release로 부르고, 번마다 새 `subline --headless=1904x3040@2 --gpu`(기준 기기의 패널, 세로)를 띄워 워밍업 뒤 `perf`를 켜고 잰다.

흐름:

1. 성능에 닿는 것을 바꾸면 고친 곳만 `--only`로 1번 돌린다.
2. 실패하면 `perf/runs/`의 JSON에서 부분(`part_*`)과 번마다의 값을 본다. 실패한 시나리오는 bench가 한 번 더 재고 모든 번으로 다시 판정한다.
3. 고치지 않은 것도 어긋나면 기기의 상태(클럭, 열, 부하)가 변한 것이다. 기준선 대신 [`--against`](#두-빌드를-번갈아---against)로 고치기 전과 번갈아 잰다. 어디서 시간을 쓰는지는 [`--profile`](#프로파일---profile)과 [래스터 수](#프레임이-새로-래스터한-것)로 본다.
4. 일부러 비용이 바뀌었으면 `--update`로 다시 쓰고 커밋 메시지에 무엇이 왜 움직였는지 적는다.
5. 다른 빌드가 도는 동안에는 재지 않는다.

### 시나리오

같은 결과를 내려고 홈의 앱은 아이콘 없는 가짜 `.desktop` 60개, 창은 단색, 제스처는 정한 경로나 기록한 trace를 실제 시간으로 넣는다. 컴포지터는 가장 빠른 CPU 묶음에 묶는다: 어느 코어에 앉느냐로 CPU 시간이 두 갈래로 갈리기 때문이다.

| 시나리오 | 하는 것 |
| --- | --- |
| pen, pen-direct | 120 Hz 디스플레이의 펜 창, 133 Hz의 원 3초. 프레임 콜백에서 그림 / 표본마다 그림 |
| idle | 창 넷, 10초 쉼. 바쁜 루프를 잡는다 |
| grid-cells | 네 칸에 창들, 칸 사이를 여덟 번 옮긴다 |
| overview | 창 여섯, 오버뷰 들어가고 나오기 네 번 |
| dock | 창 열여섯, 독 띄우고 넘치는 독을 옆으로 끌기, 두 번 |
| home | 홈, 위아래 끌기, 검색 칸 탭, "app 1" 치고 지우기 |
| osk-home | 홈 검색 칸에서 화상 키보드로 한글, Shift, 기호, 한/영, 영문, 지우기 |
| osk-window | 같은 타자를 text-input 창 위에서 |
| osk-shader | 프레임마다 그리는 셰이더 스킨(`tools/osk-skins/ripple`에 `animate = "always"`)으로 같은 타자 |
| panel-tabs | 패널, 시스템 탭(3초 갱신), 미디어, 알림, 닫기 |
| calendar | 시험의 달력, 달 밀기 네 번, 날, 오늘로 |
| notifications | 알림 20개, 목록 끌기 |
| open-close | 창 둘 옆에 열고 닫기 세 번 |
| fullscreen | 전체 화면 켜고 끄기 세 번 |
| two-displays | 패널과 2560x1440, 모니터에 영상(dmabuf), 패널에서 오버뷰 세 번 |
| screen-shader | 움직이는 `tests/shaders/crt.frag` 3초와 오버뷰 |
| tile-drag | 타일 둘의 선을 잡고 끌고 다니다 놓기 |
| video | 영상 창(dmabuf, 프레임마다) 3초 |

### 지표와 판정

번마다 잰다: build·render·GPU 기다림과 그 합(work)의 p50·p90·p99·최대, 프레임 수, 느린 프레임(work가 주사 간격을 넘김), 늦은 간격, 부분마다 평균, 둘째 디스플레이의 프레임, 펜의 표본 → 보임 p90(`pen_p90_ms`)과 놓친 프레임(`missed`), 래스터 수와 내용의 나이(판정하지 않는다), CPU 시간(스레드마다 `se.sum_exec_runtime`의 합), `VmRSS`, `VmHWM`.

결과는 `perf/runs/<호스트>-<시각>.json`(커밋하지 않는다). 기준선은 `perf/baseline/<호스트 이름>.json`(지표마다 중앙값·최소·최대)이고 기계마다 따로다. 그 기계의 것이라 git에 넣지 않는다. 새 기계에서는 처음 `--update`로 만들고, 기준선이 없으면 재기만 하고 판정하지 않는다. pixman(`--cpu`)은 `<호스트 이름>-cpu.json`이다.

중앙값을 기준선의 중앙값과 견주어, 허용 폭(상대와 절대 가운데 큰 것)을 넘으면 실패다:

| 지표 | 허용 |
| --- | --- |
| work·build·render·GPU p90 | 15% 또는 0.5 ms |
| 펜 p90 | 15% 또는 1.5 ms |
| CPU 시간 | 15% 또는 30 ms |
| RSS | 10% 또는 8 MB |
| 프레임 수 | 25% 또는 10 |
| 느린 프레임, 놓친 프레임 | 50% 또는 3 |

기준선의 프레임이 30개보다 적은 시나리오(idle)는 백분위수를 판정하지 않는다. 표의 `!`는 나빠짐, `+`는 좋아짐, spread는 번들 사이에서 가장 크게 흔들린 폭이다. 기기는 가끔 한 바퀴를 통째로 다른 클럭 상태로 돈다: 실패를 다시 재는 이유이고, 거짓 실패가 잦으면 `--runs`를 늘린다.

### 두 빌드를 번갈아: `--against`

```sh
tools/bench.sh --against REV [--runs N] [--only a,b]
```

- `tools/against.sh`가 REV를 대상 디렉터리 아래 `against/src` worktree로 꺼내 `against/target`에 빌드하고, 다음 번을 위해 남긴다. 처음에는 이 트리의 의존성 빌드를 빌린다. 장면 비교도 같은 것을 쓴다.
- 같은 bench 바이너리가 옛것과 새것(커밋하지 않은 것까지)을 번갈아 띄우고, 번마다 먼저 도는 쪽을 바꿔 기기의 변화가 두 쪽에 고루 가게 한다. `--runs`는 쪽마다이고 기본 3이다.
- 표는 옛것과 새것의 중앙값, 범위, 바뀐 비율이다. 같은 허용 폭으로 옛것과 견주고 기준선 파일은 건드리지 않는다. 값은 `perf/runs/…-against.json`.
- 시나리오는 이 트리의 것이라 REV가 모르는 IPC를 쓰면 돌지 않는다. 빼거나 더 가까운 REV를 고른다.

### 설정 하나를 켜고 끄고: `--with`

`tools/bench.sh --with 섹션.키=값[,…] [--only a,b]`는 같은 컴포지터를 그 설정 없이와 함께 번갈아 띄워 `--against`와 같은 표로 견준다. 시나리오가 제 설정에 적은 키는 바꾸지 않는다. 기본값을 정하기 전에 켠 것과 끈 것을 잴 때 쓴다(예: `display.late_frame_callbacks`를 `--only video,pen,pen-direct`로).

### 프로파일: `--profile`

`tools/bench.sh --profile [--only a,b]`는 `profiling` 프로필(release에 줄 단위 디버그 정보, `target/profiling/subline`)로 컴포지터를 빌드해, 잰 번 동안 `perf record -p`를 붙여 `perf/profiles/<시나리오>.data`에 남기고 함수를 self와 children 순으로 15개씩 보인다. 더 보려면 `perf report -i …`.

- 하이브리드 Intel CPU(`/sys/bus/event_source/devices/cpu_core`)에서는 `-e cpu_core/cycles/u --call-graph lbr --user-callchains`만 되므로 컴포지터가 큰 코어에 묶여 있어야 한다. 다른 기계는 `cycles:u`와 dwarf다. 순위는 `--no-inline`이다: 인라인된 틀이 이름 없이 위를 차지한다.
- LBR 사슬은 32단쯤이라 바깥 함수의 children은 실제보다 작다. 숫자 표는 다른 빌드의 것이라 판정하지 않는다.
- 손으로 잴 때 함수 이름이 엉뚱하면 기록한 뒤 바이너리가 다시 빌드된 것일 수 있다: perf는 report할 때 그 경로의 파일을 읽는다.

### 프레임이 새로 래스터한 것

셸의 글자와 모양은 `Paint`가 내용으로 캐시해, 바뀌지 않으면 다시 래스터하지 않는다. 캐시 키가 프레임마다 바뀌면(애니메이션 동안 폭이 바뀌는 판) 캐시가 한 번도 맞지 않는다. `perf`는 주 디스플레이의 build마다 새로 만든 것을 종류마다 센다: labels(글), shapes(둥근 사각형과 테), glyphs(상단 바의 상태 그림), figures(시스템 탭의 그림), measures(글의 크기 재기).

- `perf status`의 `made anew in a build (cache misses)`: 종류마다 프레임당 p50·p90·최대, 그런 프레임 수, 느린 프레임에서 만든 수. 덤프에는 프레임마다 `"rasters"`.
- 느린 프레임에서 많으면 그 build는 래스터다. 0이 아닌 프레임이 이어지면 캐시 키가 프레임마다 바뀌는 것이다.
- build 밖(키보드 글자를 미리 래스터하는 타이머), 다른 디스플레이, 아이콘은 세지 않는다. 다시 구운 프레임은 따로 `re-baked frames`이고, 상태의 `home_bakes`, `cover_bakes`, `shape_bakes`가 횟수다. `RUST_LOG=subline::home=debug`는 프레임마다 홈에 든 시간을 적는다.

## 프레임과 지연 재기

### 살아 있는 세션의 프레임 계측

버벅임은 다시 로그인하지 않고 본다. 꺼져 있을 때의 비용은 시계 읽기 몇 번이다.

```sh
subline msg perf on
(재현)
subline msg perf status            # 간격 분포, build/render 백분위, 오래 걸린 부분, 느린 프레임과 주범
subline msg perf dump ~/perf.jsonl # 마지막 2000 프레임, 줄마다 JSON
subline msg perf off
subline msg perf overlay on|off    # 오른쪽 위의 프레임 그래프
```

- 오버레이: 초록은 주사 간격 안, 노랑은 넘음, 빨강은 늦게 표시됨.
- `status`의 `missed frames`와 그 아래 줄이 놓친 프레임, 앞서 그리는 시간, 여유다.
- 덤프 요약:

```sh
jq -s 'map(.parts|to_entries[])|group_by(.key)|map({part:.[0].key,total_ms:(map(.value)|add/1000),worst_ms:(map(.value)|max/1000)})|sort_by(-.total_ms)' ~/perf.jsonl
```

- 가변 주사율은 headless와 vkms에 없어 기기에서만 본다(`subline msg outputs`의 `vrr on|off`). 화면 셰이더는 `subline msg shaders`가 목록과 빠진 까닭을 보인다.

### 직접 스캔아웃

창이 합성 없이 평면에 올라가는지는 `perf status`의 `direct scanout (frames)`가 보인다: 평면에 올라간 프레임, 형식이 맞지 않아 그린 프레임, 올리다 실패한 프레임. `device-check`의 perf도 적는다. headless에는 평면이 없어 늘 0이다. 시험은 전체 화면 `mpv --fs --vo=gpu`로 한다(`--vo=dmabuf-wayland`는 소프트웨어 디코딩을 dmabuf로 올리지 못한다).

오르지 않을 때 볼 것:

- 보기가 움직이는 동안(카메라, 칸, 줌)과 화면 셰이더가 켜진 동안은 평면을 쓰지 않는다. 정한 동작이다.
- 평면의 회전: `drm_info`의 `rotation`이 0°·180°뿐이면 화면이 90°·270°일 때 못 쓴다.
- 오버레이에는 스캔아웃 후보만 오른다. 창 자신의 표면은 후보이고 팝업은 아니다.
- 형식과 modifier: 앱이 평면의 형식을 앞세운 dmabuf 피드백을 받아 다시 할당하기 전의 처음 프레임들은 실패한다.
- 커널의 거절: `echo 0x14 | sudo tee /sys/module/drm/parameters/debug`를 1~2초만 켜고 `dmesg`(끝나면 0으로).
- 평면 구성을 바꾸는 커밋이 vblank를 놓치면 간격이 두 주기로 벌어진다: 간격 분포로 본다.

### 창의 내용이 보일 때까지

`perf` 동안 창의 커밋마다 "커밋 → 그 커밋이 든 프레임이 보인 vblank"를 잰다. 프레임이 나가기 전에 같은 창이 다시 커밋하면 앞의 것은 `replaced`로 센다.

- `perf status`의 `content age`(p50, p90, p99, 최대, 보인 커밋과 바뀐 커밋), bench의 `content_*`.
- 프레임 콜백마다 그리는 창(`video`, `pen`)은 주기의 앞에서 커밋하고 컴포지터는 끝에서 잡아, 내용이 거의 한 주기 묵는다.
- 입력에서 비롯한 커밋은 펜만 표본까지 거슬러 잰다.
- headless의 vblank는 타이머라 이 값은 컴포지터가 언제 내는지만 보인다. 패널의 전환, 평면, VRR, 진짜 툴킷의 그리기 시간은 안 보인다. 한 주기보다 느리게 그리는 창의 프레임 수는 `tests/pen.rs`의 `rates_of_windows_that_take_long_to_draw`가 본다.

### 펜에서 화면까지

펜 표본이 화면에 보일 때까지를 세 곳에서 같은 방법으로 잰다([프레임](design/frames.md)).

- 시험 클라이언트(`tests/common/pen.rs`의 `PenWindow`. `framed`면 프레임 콜백에서, 아니면 표본마다 커밋)가 "보낸 때 → 보인 vblank"를 잰다. 컴포지터는 구간(event>read, read>flush, flush>commit, commit>shown)을 잰다.
- headless: bench의 `pen`, `pen-direct`. `tests/pen.rs`가 동작(커서, 사라지는 태블릿, 기울기)을 본다.
- vkms: DRM 검사의 `pen`. uinput 펜이 libinput을 거치고, 구간 값이 보고서의 Notes에 있다.
- 도는 세션: `subline-check pen [--framed|--direct] [--hz N] [--secs S] [--json]`. 전체 화면 창에 IPC `pen`으로 원을 그려 그 패널과 주사율에서 잰다. 디지타이저와 손은 거치지 않는다.
- 디지타이저와 패널의 응답은 알 수 없다. 펜 끝과 선의 간격은 고속 카메라로 찍어 눈으로 본다.
- 프레임 콜백에서 그리는 창은 "다음 콜백까지 평균 반 주기 + 보일 때까지 한 주기"가 바닥이다.

### 이 층에서 알 수 없는 것

- 패널의 실제 박자: 고주사율 pageflip, VRR, 커널이 늘이는 간격, 평면. 실기기의 perf가 본다.
- 손가락에서 화면까지: `replay`는 libinput을 거치지 않는다. 터치부터 표시까지는 `presentation-time`으로 잰다.
- 화면에 보이는 것(색, 잔상), 전력, 발열.
- 실제 앱의 비용: 시나리오의 창은 단색이다. 실제 앱(`mpv --vo=gpu --gpu-context=wayland`)은 GPU headless에 붙여 손으로 보고 기준선에는 넣지 않는다.

## 장면 비교

그리기와 셸 화면의 리팩터가 화면을 바꾸지 않았는지 본다. 커밋한 기준 그림은 기계마다 깨지므로(글꼴과 아이콘이 기계의 것) 두지 않고, 같은 기계에서 옛 리비전과 이 트리로 같은 장면을 찍어 견준다. 약 2분.

```sh
tools/scenes.sh --against main                  # main과 이 트리(커밋하지 않은 것까지)
tools/scenes.sh                                 # 이 트리를 두 번: 장면이 늘 같게 나오는지
tools/scenes.sh --against main --only home,dock
tools/scenes.sh --list
```

`--no-gpu`는 pixman만, `--gpu`는 렌더 노드만(기본은 둘 다).

- 장면은 `tests/scenes.rs`의 `#[ignore]` 시험이다. 컴포지터는 `SUBLINE_BIN`, GPU는 `SUBLINE_TEST_GPU`로 고른다. REV는 `tools/against.sh`가 dev 프로필로 빌드해, 두 쪽 모두 `verify_invariants`가 돈다.
- 장면은 늘 이 트리의 것이다. 옛 컴포지터가 모르는 IPC를 쓰는 장면은 "missing in old"가 된다. 더 가까운 리비전을 고른다.
- 장면은 움직임이 멎고 창이 마지막 크기로 그린 뒤, 두 번 잇달아 찍은 그림이 같을 때 남긴다.

결과는 `~/subline-checks/<시각>-scenes/`: `old/`, `new/`, 다른 장면만 `diff/`(다른 화소를 자홍색으로)와 `side/`(옛것, 새것, 차이를 나란히), `report.md`(장면마다 다른 화소 수, 채널 차이의 최대와 평균). 다르거나 한쪽에 없으면 끝 상태 1이다.

- 리팩터는 차이 0이어야 한다. 일부러 바꾼 모습이면 리팩터와 나눠 커밋하고 `side/`를 개발자에게 보인다.
- 장면을 고쳤으면 `--against` 없이 돌린다. 같은 바이너리가 다른 그림을 내면 그 장면이 무언가(시계, 늦게 오는 것)를 기다리지 않은 것이다.
- 보지 못하는 것: 움직임, 박자와 성능, 입력 경로, 장면에 없는 화면.

## CPU와 RAM

오래 켜 둔 세션의 메모리와 쉬는 동안의 CPU는 bench와 따로 잰다.

- **`subline msg mem`**(`--json`): 그때의 프로세스(`VmRSS`·`RssAnon`·`RssFile`·`VmHWM`, `[heap]`, 글꼴 매핑, DRM fd의 `drm-total-*`·`drm-resident-*`), 셸이 구운 그림의 종류마다 수와 바이트, 글자·모양·아이콘 캐시. 화면 밖 텍스처와 스왑체인은 세지 않는다.
- **살아 있는 세션은 읽기만**: `/proc/<pid>/status`, `smaps_rollup`, 스레드마다 `se.sum_exec_runtime`(1분의 차이), `perf`. GPU 메모리는 RSS에 없다: 렌더 노드·카드 fd의 fdinfo `drm-total-memory`.
- **headless로 되풀이**: release `--gpu`를 기기의 것으로(`SUBLINE_SYSINFO_ROOT=/`, 빈 `SUBLINE_CLOCK`) 띄워 단계를 수십 번 되풀이하며 늘어나는지 본다. pixman에서는 늘지 않고 GPU에서만 늘면 드라이버 쪽이다. 어느 Mesa였는지 함께 적는다.
- **어디서 늘었나**: 제 headless에만 `sudo gdb -p <pid> -batch -ex 'call (void)malloc_stats()' -ex 'call (int)malloc_trim(0)'`. glibc는 힙 꼭대기 아래의 빈 페이지를 돌려주지 않으므로 RSS가 줄지 않는다고 새는 것은 아니다. 새는 할당은 bpftrace로 `malloc`·`free`에 uprobe를 걸어 스택마다 모은다(반환 주소에 서명하는 기계에서는 heaptrack이 죽는다). GPU 제출 횟수는 `strace -e trace=ioctl`로 센다.
- 설정 앱은 headless 위에서 `dbus-run-session`으로 띄워 잰다(GL 렌더러의 몫은 `GSK_RENDERER=cairo`와 견준다).

### 부하 아래

CPU를 오래 채우는 일(커널 빌드) 동안 잠금이 답하지 않거나, 키가 여러 번 입력되거나, 짧은 스크롤이 묻힐 때.

- `tools/check/under-load.py [--seconds 120] [--load cpu|io|both|none] [--terminal] [--pid PID]`: 메인 스레드를 1초마다 적는다(런큐 대기, major fault, D 상태의 `wchan`, PSI, `Dirty`, libinput `lagging behind`와 `input read late` 줄). `--load`는 stress-ng를 빌드처럼 `system.slice`에서 띄우고, `none`은 진짜 빌드를 잰다. `--terminal`은 부하를 이 터미널의 cgroup에서 띄운다: 세션과 CPU를 나누는 것은 이쪽이다. 결과는 `~/subline-checks/<시각>-load/`.
- 컴포지터는 libinput 이벤트가 100 ms 넘게 늦게 읽히면 `input read late`, 따라잡으면 `input caught up`을 남긴다.
- 같이 켤 것: `perf on`, `rust_log`에 `subline=debug,subline::input=trace`, `journalctl -f -k -u systemd-logind`.
- 할 것: 같은 글자 치기, 짧은 스크롤, 유휴 잠자기, 잠금 풀기. 터치는 `libinput record`, 컴포지터의 trace, 앱이 받은 것(`WAYLAND_DEBUG=1`)을 견준다.
- 메모리 부하는 세션을 OOM으로 죽일 수 있어 인위로 걸지 않는다. CPU 경쟁만으로는 런큐 대기가 몇 ms에 그치므로, 수백 ms가 보이면 메모리 회수나 dirty 쓰기 막힘을 의심한다.

## 주제별 진단과 시험

### 입력

- **가장자리 스크롤 이어 가기의 기록**(`touchpad.edge_continue`, [입력](design/input.md)): 다시 로그인하지 않고 켜고 끈다.

  ```sh
  subline msg pad-log on | status | dump ~/pad.jsonl | off
  ```

  `status`는 이어진 스크롤마다 한 줄이다: 가장자리까지 거리, 속도, 시간과 거리, 끝낸 까닭(`lifted`, `moved`, `more-fingers`, `libinput-stop`, `taken`), 앱이 끝을 들은 때와 그 앞 200 ms에 받은 스크롤(0에 가까워야 던지지 않는다). 덤프는 손가락의 보고(`frame`), 보낸 스크롤(`axis`), 멈춤과 판정(`rest`), 끝(`end`, `stop-*`)을 줄마다 적는다. "빠르다·느리다"면 `rest`의 `speed`와 `continue`의 양, "튄다"면 `end` 앞뒤의 `axis`와 `stop-sent`의 `late_px`, "시작이 안 된다"면 `rest`의 `verdict`와 `to_edge_mm`(없으면 `frame`), "저절로 끝난다"면 `end`의 `why`와 `moved_mm`를 본다.
- **뗄 때 앱이 던지는지**: `tests/touchpad.rs`가 끝을 보내는 차례를 각 툴킷의 소스에서 옮긴 규칙(`gtk_throw`, `chromium_throw`, `firefox_throw`)에 넣어 본다. 진짜 앱으로는 따로 띄운 headless에서 GTK4 앱과 Chrome에서 스크롤을 이어 가다가 떼어 뒤의 화면을 견준다. 시간에 걸린 판정은 `subline-gesture`의 단위 시험이 본다.
- **화상 키보드가 뜨지 않거나 창이 비키지 않는 앱**: `state`의 `text_input`(app id, text input 수, 켜졌는지, 커서, purpose와 힌트, 올린 양 `lift`).
- **키 소리**: 키마다 `feedback {kind: sound, name: "key-<분류>"}`.
- **셸 화면 위의 마우스가 앱으로 새지 않는지**: `tests/dock.rs`, `tests/notify.rs`, `tests/panel.rs`(오른쪽 버튼·휠이 창에 가지 않고 Esc가 닫는다).
- **터치 기록**: `subline record`가 남긴 trace를 headless `replay`로 다시 넣어 판정을 단언한다.

### 창과 셸 화면

- 크기가 늦게 바뀌는 창: `tests/tiles.rs`의 늦게 그리는 창(`Ask::Hold`/`Draw`).
- 그리기와 같은 계산으로 알리는 상태: `move_map`, `zoom`·`dips`, `top_bar_grids`·`top_bar_more`, `drawers`·`drawer_drop`, `pip`, `ongoing`.
- 홈의 글이 밝은 배경에서 읽히는지: `app_names_read_on_a_white_background`(WCAG 4.5:1).
- 타이머: IPC `countdown`의 `timer { ms, sound, notify }`. 빠진 `sound`·`notify`는 켜짐이다: 탭의 마지막 선택에 휘둘리지 않게.
- control center의 배율: 걸리는 것은 headless가, KMS 적용은 DRM 검사가 본다.
- 원격: `tests/remote.rs`, 손으로는 headless에 wayvnc를 붙인다.
- 컬러 피커: `tests/picker.rs`, 셰이더 아래의 색은 `tests/gpu.rs`.
- 클립보드 기록: `tests/clipboard.rs`.
- 특수문자와 이모지: `tests/symbols.rs`, 찾기의 차례는 `subline-symbols`의 단위 시험.
- 한자: `tests/hanja.rs`. 시험 창(`Typing`)이 제 글을 알리는 앱, 늦게 알리는 앱, 알리지 않는 앱, 비밀번호 칸을 흉내 낸다.
- 후보: `tests/candidates.rs`. 엔진 대신 `candidates` 요청으로 목록과 줄, 누르기와 넘기기, 셸 입력칸의 자리를 본다. `SUBLINE_CHECK_SHOTS=<디렉터리>`를 주면 찍은 그림을 거기에 남긴다.
- 화상 키보드의 언어: 판 파일은 `subline-osk-layout`의 시험이 언어마다의 글자가 다 있는지 보고, `tests/osk_languages.rs`가 진짜 키보드에서 친다.
- 조합 방식: `subline-languages`의 시험. `tests/words/<표>.tsv`의 한 줄이 치는 키와 나와야 할 글이다.

### 변환 엔진의 시험

`subline-ime`의 시험은 두 가지다.

- **가짜 엔진**(`crates/ime/tests/helper.rs`): `subline-ime --fake`를 띄워 셸 쪽 연결(`Link`)과 프로토콜, 시간 제한, 죽었을 때, 배운 것 지우기를 본다. 엔진이 필요 없다. 글자를 치면 대문자로 조합하고 후보 셋을 주며, `1`–`3`은 고르기, Space는 변환, Enter는 넣기다. `!`는 도우미를 죽이고 `?`는 답을 멈춘다. 컴포지터까지의 길은 `crates/compositor/tests/engines.rs`가 같은 엔진으로 본다: headless 컴포지터는 `SUBLINE_IME_FAKE`에 적힌 파일이 있으면 가짜 엔진을 띄우고, 엔진이 받은 물음을 그 파일에 적는다.
- **진짜 엔진**(`crates/ime/tests/engines.rs`): `SUBLINE_IME_DATA`가 가리키는 디렉터리의 mozc와 librime으로 돈다. 없으면 건너뛴다고 말하고, `SUBLINE_IME_ALL=1`이면 하나라도 빠졌을 때 실패한다.

```sh
SUBLINE_IME_DATA=$(tools/dev/ime-data.sh) cargo nextest run -p subline-ime
SUBLINE_IME_DATA=$(tools/dev/ime-data.sh) cargo test --release -p subline-ime --test engines -- --ignored --nocapture times
```

- `tools/dev/ime-data.sh`는 엔진이 있는 디렉터리를 출력한다: `SUBLINE_IME_DATA`, 없으면 nix로 만든 `target/ime-data`, nix가 없으면 `install.sh`가 둔 `/usr/local/share/subline/ime`이다.
- 둘째 줄은 키마다 답이 오는 시간(쉬는 기계와 모든 코어가 바쁜 기계)과 메모리를 잰다.
- 설치한 엔진이 되는지는 `subline-ime --probe`가 엔진마다 답한다.

### 둘러보기의 시험

동작이나 제스처를 바꾸면 `crates/tutorial/steps.toml`도 고친다. `subline-tutorial` 단위 시험이 `Action::ALL`에서 빠진 동작을 찾고, `tests/tutorial.rs`가 흐름을 본다:

- 동작이 있는 단계는 묶인 키(`Request::Bindings`)를 누르고 카드가 그 키를 보이는지 본다. 키가 없는 동작은 카드가 다른 방법을 보이는지 보고 동작으로 한다.
- 동작이 없는 단계(오버뷰에서 돌아가기, 타일 길게 누르기, 한/영)는 사용자가 하듯이 한다.
- 여러 번 눌러야 하는 단계는 누를 때마다 셸이 멎기를 기다려 카드의 `met`을 본다.

### 화면과 전원

- 글자 크기: 홈과 키보드 글자가 크기 범위 끝에서 겹치지 않는지 단위 시험이 실제 글꼴로 잰다.
- 움직임 줄이기: `subline_motion` 단위 시험, headless에서 다음 프레임의 `state`가 이미 끝인지.
- 밝기의 바닥: 순수 크레이트의 비율 → raw, headless(`tests/power.rs`, `tests/edge.rs`의 가짜 백라이트)에서 슬라이더와 키가 하한에서 멈추고, IPC로 넣은 하한 밑 값이 유지하지 않으면 돌아가는지.
- 화면 색: `state`의 `color`가 디스플레이마다 행렬의 경로(`ctm`, `lut`, `shader`, `none`), `curve`, `degamma`, `white`와 `white_target`을 보인다. 야간 조명을 켜고 끌 때 모드셋이 없는지는 기기에서 모드셋 추적으로 본다.
- 잠금과 전원: `state`의 `power`(정책, 잠금의 소유자, 풀기 단계, 틀린 횟수, 잠 요청 수)와 [검사 훅](#검사-훅)의 `power`([전원](design/power.md), [잠금](design/lock.md)).

## 동작마다 확인하는 층

| 영역 | 단위 | headless | DRM(vkms) | 실기기 | 남은 것 |
| --- | --- | --- | --- | --- | --- |
| 배치 모델 | 무작위 연산 | 무작위 시험, `verify_invariants` | live | toplevels, 창 열고 닫기 | |
| 제스처 인식 | 기록 재생 | `replay` | uinput, live | uinput 합성·기록 trace | 손맛 |
| 터치 → 디스플레이, 터치 회전 | 회전 좌표 | | 내장, USB | inputs, uinput + `sensor` | 두 터치스크린 동시 |
| 키, 단축키, 한글 | 두벌식 벡터 | `key`, 입력기 | uinput, live | F11, 홈 검색 | |
| 터치패드, 스크롤 이어 가기 | 판정의 시각 | `touchpad`, `pad-*`, 던지기 규칙 | | | 손맛 |
| 펜 | | `tests/pen.rs`, bench | uinput 펜 | `subline-check pen` | 디지타이저, 패널 응답 |
| 홈, 독, 오버뷰, 패널, control center | | 상태, 스크린샷, 장면 | live | 제스처 + 상태 + 스크린샷 | |
| control center의 명령 | services | 가짜 서비스(`tests/control.rs`) | | | 진짜 서비스 |
| 길게 누르기 메뉴, 타일 들기 | | 일부(tiles) | | 스크린샷만 | 메뉴 상태를 IPC로 |
| 전체 화면, 미디어 탭 | | fullscreen, 버스 시험 | live(mpv) | mpv, mpv-mpris | |
| 회전과 애니메이션 | | `sensor`, GPU 회전 | 출력 회전, 애니메이션 | `sensor` | iio-sensor-proxy |
| 화면 끄기(DPMS) | | `screen` | CRTC `active` | 끄기·켜기, 프레임 | 기기 패널의 CRTC |
| VT 바꾸기 | | | 건너뜀 | `chvt` 왕복 | |
| 잠금 | 스타일 읽기 | lock | 잠그는 클라이언트 | 자체 잠금, logind | 실제 PAM |
| 전원 정책, 덮개, 전원 키 | power | power | | `screen` | 실제 잠과 덮개 |
| 끌어 놓기 | | dnd | | | 실제 앱 사이, 손가락 |
| 화면 색 | color | color, gpu의 셰이더 | CTM·GAMMA_LUT | | 눈으로 본 색 |
| 포털 | | portal, xdpw | | | 실제 브라우저 |
| 트레이, 화면 속 화면 | 규칙 맞추기 | tray, pip | | | 실제 앱 |
| 진동, 효과음 | | `feedback` | 모터를 열지 않음 | `feedback` | 실제 출력 |
| 캡처, 스크린샷 | | capture, 돌린 출력 | IPC 대 셸 대 grim | grim 대 IPC | |
| foreign-toplevel, data-control, idle-notify | | protocols | live | 실제 클라이언트 | |
| 핫플러그, 모드 | 배치 계산 | `output-add`·`output-remove` | 꽂고 빼기, 거울, 모드 | 모드 | |
| 프레임 박자, 성능 | | perf, frames, bench | flip 수와 간격 | 쉴 때와 단계 동안 | |
| GPU 그리기, dmabuf, 셰이더 | 셰이더 변환 | gpu, `SUBLINE_TEST_GPU=1` | | 실제 앱 | |
| 카드와 시트 고르기 | | | 다른 카드·seat0을 열지 않음 | | |
| 세션 저장·복원 | | session | live | `session.json` 비교 | |
| 그리터·greetd | | greeter | | | 실제 PAM 로그인 |
| 제자리 다시 시작 | | restart | restart(noop) | [확인 표](#다시-시작한-뒤-확인할-것) | |
| 설정 앱 | 순수 부분 | | | | GTK 화면 |

## 아직 확인하지 못하는 것

| 무엇 | 왜 못 하나 | 계획 |
| --- | --- | --- |
| iio-sensor-proxy가 가속도계를 읽어 알리기까지 | 기준 기기의 가속도계는 IIO가 아닌 센서 허브로 오고, 가짜 가속도계를 시스템 프록시가 보면 쓰고 있는 화면이 돌 수 있다 | 경계는 subline이 받는 방향 이름이다: DRM 검사가 `sensor`로 넣는다. 프록시까지 볼지는 정하지 않았다([미결 질문](design/open-questions.md)) |
| 진동과 스피커의 실제 출력 | 소리는 내지 않는다(재생 중 세션이 바뀌면 기기 오디오가 멈출 수 있다). 모터의 떨림은 읽을 방법이 없다 | 효과음은 널 싱크에서 `pw-dump`로 스트림이 생겼다 사라지는지. 진동은 `feedback`과 force-feedback 효과의 업로드 성공까지 |
| 손맛(스프링, 던지기, 고무줄) | 느낌은 직접 써 봐야 안다 | trace를 넣어 받은 위치 궤적(지연, 오버슈트, 안착 시간, 던지기 거리)을 손맛이 좋다고 확인한 빌드의 것과 견준다 |
| 길게 누르기 메뉴, 타일 들기 | IPC 상태에 없다 | `state`에 내놓는다. 그때까지 스크린샷만 |
| 기기 패널이 실제로 꺼졌는지 | 실기기 검사는 프레임이 멈춘 것만 본다 | 패널 카드의 debugfs `state`를 `sudo -n`으로 읽는다 |
| 기록한 trace를 DRM 위에서 | trace는 세로 패널 좌표이고 vkms에는 세로 모드가 없다 | headless `replay`와 운전 단계가 본다 |
| 두 터치스크린 동시 | 인식기가 하나다 | 장치마다로 나눈 뒤 주입기로 둘을 넣는다 |
| 실제 PAM 로그인 | 비밀번호가 필요하다 | 시험 사용자로 주입기가 그리터에 입력한다. 둘지는 정하지 않았다([미결 질문](design/open-questions.md)) |
| 설정 앱의 화면 | GTK 앱을 조작할 도구가 없다 | headless 위에서 AT-SPI로 위젯을 찾고 누르며 스크린샷을 남긴다 |
| 블루투스 키보드 | 기기가 있어야 한다 | uhid로 HID 장치를 만들어 검사 시트에 앉힌다 |
| DEGAMMA_LUT를 비웠다 채울 때의 깜빡임 | 드라이버마다 다르고 vkms에는 없다 | 기기 패널에서 깜빡임과 커밋 시간을 잰다. 깜빡이면 곧은 LUT로 둔다 |
