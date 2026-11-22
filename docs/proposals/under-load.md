# 제안: 부하 아래의 잠금·키 반복·터치

[← 뒤로 미룬 일](backlog.md)

CPU를 오래 꽉 채운 동안 생긴 문제를 조사하고, 잴 것과 고칠 길을 적는다. 고친 것은 없다.
"관찰"은 로그·저널·`/proc`에서 본 것, "읽음"은 코드를 읽어 확인한 것, "추정"은 그 밖이다.
코드 자리는 조사 시점(`a49b036e`)의 `파일:줄`이다.

## 상황 (관찰)

- 기기: Surface Pro 9(i5-1235U, 12스레드, 16 GB), NixOS, 커널 7.3.4(`CONFIG_PREEMPT_LAZY`, `HZ=1000`), 저장 장치 NVMe, ext4.
- 부하: 커널 빌드(`nix build`, make -j12, nix `max-jobs = 12`), 부하 평균 약 12가 한 시간 넘게. 사람은 가끔 자리를 비웠다.
- 설정(`~/.config/subline/config.toml`): `[display] idle_off_min = 0`, `vrr = true`. `[power]`, `[lock]` 묶음은 없다(모두 기본값).
- 우선순위(관찰, `ps`, `systemctl show`):

| 프로세스 | cgroup | 스케줄링 |
|---|---|---|
| `subline` | `user.slice/.../session-3.scope` | SCHED_OTHER, nice 0. 스레드도 모두(디스크·trace 큐 스레드만 SCHED_BATCH nice 19) |
| `keyd` | `system.slice/keyd.service` | **SCHED_FIFO 49** |
| `sp9-digitizerd`(터치·펜 데몬, `IPTSD Virtual Touchscreen`/`Stylus` 장치를 만든다) | `system.slice/sp9-digitizerd.service` | SCHED_OTHER, nice 0 |
| `nix-daemon`(빌드) | `system.slice/nix-daemon.service` | SCHED_OTHER, nice 0, 가중치 기본 |

  루트 cgroup에 `cpu` 컨트롤러가 켜져 있어 `user.slice`와 `system.slice`가 같은 가중치로 나눈다. 터치 데몬은 빌드와 **같은 `system.slice`** 안에서 같은 우선순위로 다툰다.
- 부하 동안 libinput이 남긴 지연(관찰, `session.log`의 `libinput error: ... event processing lagging behind by N ms`, 시각 없음):
  `keyd virtual keyboard` 55 / 320 / 242 ms, `IPTSD Virtual Touchscreen` 43 / 1140 ms, 터치패드 28 / 34 / 802 ms, `gpio-keys` 100~145 ms.
  이 값은 커널이 이벤트에 찍은 시각과 컴포지터가 libinput에서 그것을 읽은 때의 차이다. keyd는 FIFO라 제때 썼을 것이므로(추정) 320 ms는 **컴포지터가 libinput을 읽지 못한 시간**이다.

## A1. 반응하지 않는 잠금 화면

### 사람이 본 것

잠그지 않았는데 잠금 화면이 떠 있었고 입력에 반응하지 않았다. 전원 키를 눌렀더니 잠들었고, 깨운 뒤에는 잘 풀렸다.

### 로그와 저널 (관찰, 시각은 KST)

| 시각 | 출처 | 내용 |
|---|---|---|
| 00:58:15 | session.log | 마지막 기록된 입력 흔적(터치 `frame called without prior events`). 키 입력은 로그에 남지 않는다 |
| 01:15:28.956 / .965 | session.log | `cancel called without prior events` ×2 |
| 01:15:28.965 | session.log | `subline::lock: session locked`, 같은 ms에 `logind: suspend` |
| 01:15:28.985 | logind | `suspend requested from client PID 2326 ('subline')`. 그 앞에 `Power key pressed`는 없다 |
| 01:15:29.110 | session.log | `PrepareForSleep(true)` |
| 01:15:30.759 | systemd-sleep | `Successfully froze unit 'user.slice'`: **컴포지터가 여기서 얼었다** |
| 01:15:30.761 | 커널 | `PM: suspend entry (s2idle)` (단조 시각 34320.63) |
| 01:16:03.200 | logind | `Power key pressed short.`: 사람이 누른 키. 컴포지터가 `handle-power-key` 막기를 쥐고 있고 이미 잠드는 중이라 아무 일도 없다 |
| 약 01:17:07 | 커널 | `Filesystems sync: 96.435 seconds` (단조 34417.06), 그 뒤 사용자 공간을 얼리고 잠든다 |
| 01:17:51 | 커널·logind | 깨어남, `Power key pressed short.`(깨운 키), tailscaled `slept 48s` |
| 01:17:54 | session.log | `password checked ok=true`, `session unlocked holder=Own` |

같은 밤 00:04:35에도 같은 모양(cancel ×2 → `session locked` → `logind: suspend`)이 있었고 00:21:27에 깼다.

### 무엇이 일어났나

1. **잠금과 잠들기는 하나의 결정에서 나왔다(읽음).** 잠금과 `logind: suspend`를 같은 때 내는 것은 정책의 `suspend()`뿐이다
   (`crates/power/src/lib.rs:511-517`: `lock && lock_on_sleep`이면 `start_lock`, 이어서 `Effect::Suspend`).
   잠금 UI를 그리는 길은 모두 `lock_take`(`crates/compositor/src/lock/mod.rs:216-228`)를 지나고 그 직전·직후에 `session locked`를 남긴다
   (`lock/mod.rs:189`, `lock/client.rs:54`). 로그 없이 잠금처럼 보이는 것을 그리는 길은 찾지 못했다(어둡게는 밝기만, 끄기는 DPMS).
   cancel 경고 두 줄은 `lock_take`가 늘 내는 것이다(`lock/mod.rs:218`의 `touch_cancel_all`, `:223`의 `touch.cancel`). 누가 화면을 만졌다는 뜻이 아니다.
2. **`suspend()`를 부른 것은 유휴 잠자기일 가능성이 가장 크다(추정).** 후보와 배제:

   | 길 | 이번에 |
   |---|---|
   | 전원 키(`power.key` 기본 `off-lock`, `lib.rs:308-318`) | 아니다. `off-lock`은 잠들지 않고, 그 길이면 먼저 `display on=false`가 남는다(`power.rs:551`). logind에도 그 전의 키가 없다 |
   | 덮개(`lib.rs:327-331`) | 아니다. `switch kind=Lid` 로그가 없다 |
   | control center·동작의 잠자기(`action.rs:367`, `control_center/items.rs:174`) | 사람이 하지 않았다고 한다 |
   | 배터리 바닥(`lib.rs:441-447`) | 아닐 것이다. 지금 86%이고 그 전 경고가 없다 |
   | **유휴 잠자기, 배터리**(`power.suspend_idle_min_battery` 기본 **15분**, `config/src/knobs.rs:389`; `lib.rs:430-435, 473-476`) | 맞아 보인다. `display.idle_off_min = 0`은 화면 끄기만 없애고(`power.rs:148`) 이 타이머는 그대로다. 그 시각 배터리였는지는 확인하지 못했다(upower 기록은 root만 읽는다) |

   유휴 시계는 키·터치·포인터로만 돈다(`power.rs:566-570`). 빌드가 도는 것은 입력이 아니다. 화면이 켜진 채(`idle_off_min = 0`)라서 사람은 **켜져 있던 화면에 갑자기 잠금이 떠오르는 것**을 봤을 것이다.
   무엇이 정책을 움직였는지는 로그에 없다: `tracing::debug!(?event, ?fx, "power")`(`power.rs:248`)가 debug라서 기본 `info`(`main.rs:156-160`)에 나오지 않는다.
3. **반응하지 않은 것은 컴포지터가 얼어 있었기 때문이다(관찰 + 추정).** logind에 잠들기를 청한 뒤 systemd-sleep이 `user.slice`를 얼렸고(01:15:30.76, systemd 261의 기본 동작),
   커널은 잠들기 전에 파일 시스템 동기화에 **96.4초**를 썼다(빌드가 쌓은 dirty 페이지, `vm.dirty_ratio = 20`). 그동안 화면은 켜진 채 마지막 프레임,
   곧 막 떠오르던 잠금 화면을 보였고, 얼어 있는 컴포지터는 입력을 읽지 못했다. 전원 키(01:16:03)도 아무것도 하지 않았다.
   잠든 것은 약 01:17:07(동기화가 끝난 때)이고 사람에게는 "전원 키를 눌렀더니 잠들었다"로 보였다. 잠금 화면 자체의 입력 경로가 굶은 것은 아니다:
   PAM은 제 스레드에서 돈다(`lock/pam.rs:39-47`).
4. 로그 쪽은 문제가 없다(읽음): 로그는 stdout으로 줄마다 바로 쓰이고(`tools/session/subline-session:15`), 시각은 쓸 때 찍힌다. 잃거나 늦게 찍히지 않는다.

맥락: 그날 밤 바깥 도구가 wireplumber를 멈췄다 다시 띄우고 카메라 커널 모듈을 다시 읽었다(00:44 입력 장치가 다시 붙음). 이 일과 이어지는 흔적은 없다.

### 고칠 것

1. **잠들기 전에 화면을 끈다.** **했다**: 정책의 `asleep()`이 미룸 막기를 놓기 전에 `ScreenOff`를 낸다(깨면 `wake`가 켠다). 지연 막기를 놓은 뒤 화면이 실제로 꺼지는 것은 다음 그리기 때라, systemd가 그보다 먼저 얼리면 빈틈이 남는다(관찰된 간격은 1.6초). 처음 제안: `suspend()`가 `Effect::ScreenOff`도 내거나, 잠금이 보인 뒤 지연 막기를 놓기 전(`asleep`, `lib.rs:519-524`)에 끈다.
   깨면 `wake`가 켠다(`lib.rs:479-490`). 그러면 사용자 공간이 얼어도 사람에게는 "잠든 것"으로 보인다. 가장 작고 효과가 크다.
2. **잠금과 잠들기를 일으킨 것을 info로 남긴다.** **했다**(`Lock`·`Suspend`·`PowerOff`를 낸 사건, `idle_s`, `ac`). `power_event`에서 효과에 `Lock`이나 `Suspend`가 있으면 사건(`Tick`=유휴, `PowerKey`, `Lid` …)과 유휴 시간을 info로 쓴다.
3. **바쁜 동안 유휴 잠자기를 미룬다** \[미결\]: 빌드처럼 오래 도는 일이 잠자기로 멈추는 것은 사람이 바라는 일이 아닐 것이다. 후보: `/proc/pressure/cpu`의 `some avg60`이나 1분 부하가 문턱을 넘으면 `suspend_after`를 미룬다, 또는 dirty 페이지(`/proc/meminfo`의 `Dirty`)가 크면 먼저 `sync`를 제 스레드에서 돌리고 끝난 뒤 청한다. 문턱과 설정 이름은 사람이 정한다.
4. 바깥 길: 빌드를 `systemd-inhibit --what=sleep`으로 감싸면 logind가 잠자기를 거절한다. 다만 지금은 잠금이 먼저 서고 잠자기만 실패한다(`SuspendFailed`, 5분 뒤 다시 청함, `lib.rs:167`). 컴포지터가 logind의 막기 목록(`ListInhibitors`)도 보면 잠그기 전에 알 수 있다 \[미결\].
5. 잠금을 잠시 멈추는 스위치는 [잠금 미루기](lock-hold.md)에 따로 적었다.

### 확인할 것

- 다음 유휴 잠자기에서 2의 로그로 원인이 `Tick`인지 본다. 그 전에는 `~/.config/subline/rust_log`에 `subline=debug`를 두면 `power.rs:248`이 남는다.
- 커널 빌드 중 `grep Dirty /proc/meminfo`와 `sync`에 걸리는 시간을 잰다.

## A2. 부하 아래에서 한 번 누른 키가 여러 번 (`aaaaaaaaaaaaa`)

### 지금의 경로 (읽음)

- 앱의 키 반복은 **클라이언트가** 한다. 컴포지터는 `wl_keyboard.repeat_info`만 알린다: 시작 500 ms·초당 30(`state.rs:212`), 설정 `keyboard.repeat_delay_ms`·`keyboard.repeat_rate`(`config/src/knobs.rs:669-670`, 적용 `settings.rs:212`).
- 컴포지터가 직접 반복하는 것은 셸이 스스로 치는 키뿐이다: 셸 칸, 홈 검색, 내장 한글 조합(`Press::Typed`, `input/keyboard.rs:159`, 타이머 `:319-346`).
  이 타이머는 이벤트 시각이 아니라 **누름을 처리한 때**부터 센다(`started = start_time.elapsed()`).
- 키는 libinput의 시각을 그대로 달고 간다(`input/keyboard.rs:92`). 화상 키보드와 입력판은 컴포지터 시작부터의 시각을 쓴다(`osk/keys.rs:484`, `input_pad/mod.rs:321`): 같은 클라이언트가 두 시간 기준을 본다.
- 입력은 메인 스레드 하나에서 읽는다. 한 번 깨면 libinput에 쌓인 것을 다 읽고, 루프 회차 끝(`main.rs:200-205`)의 `input_flush`(`frame.rs:356-360`)에서 소켓을 비운다.
  그리기나 다른 일이 길면 다음 읽기가 그만큼 늦다. 스레드 우선순위를 올리는 코드는 레포 어디에도 없다(`nice`, `SCHED_*`, rtkit 모두 없음).
- keyd 장치는 화상 키보드를 띄울지 셀 때만 뺀다(`input/devices.rs:41`, `is_remapper`). 그 밖에는 보통 키보드다.

### 원인 (추정)

13글자는 시작 500 ms + 12 × 33 ms ≈ 0.9초 동안 앱이 "눌린 채"로 본 것이다. 가장 그럴듯한 순서:

1. 컴포지터가 누름을 읽어 앱에 보낸다.
2. 컴포지터의 메인 스레드가 0.5초 넘게 libinput을 읽지 못한다(관찰된 지연: keyd 장치 320 ms, 터치 1140 ms).
3. 그동안 앱의 반복 타이머가 돈다. 뗌이 늦게 도착해서야 멈춘다.

keyd는 SCHED_FIFO 49라 굶었을 가능성은 낮다(관찰). 앱이 굶은 경우는 누름과 뗌을 한 번에 읽으므로 여러 번 반복하기 어렵다(추정).
누름과 뗌이 같은 읽기에 들어오면 같은 비우기로 나가므로 문제가 없다: 문제는 둘 **사이**에 컴포지터가 멈춘 때다.

### 고칠 길 (작은 것부터)

1. **컴포지터 메인 스레드의 우선순위.** 키·터치의 지연이 모두 여기서 나온다.
   - 가장 작게: NixOS 모듈과 `tools/session`이 세션을 `nice -n -10`쯤으로 띄운다(`CAP_SYS_NICE`나 `LimitNICE` 필요). 앱이 물려받지 않게, 앱을 띄울 때(`launch.rs`) nice를 0으로 되돌린다.
   - 더 강하게: 메인 스레드를 낮은 실시간(SCHED_RR 1~5)으로, rtkit(`org.freedesktop.RealtimeKit1.MakeThreadRealtime`)이나 `CAP_SYS_NICE`로. 그리기가 길면 다른 실시간 작업(오디오)을 막을 수 있으니 `RLIMIT_RTTIME`을 걸고, 거절되면 nice로 물러선다. 다른 컴포지터가 어떻게 하는지 먼저 본다(추정: mutter·KWin은 rtkit을 쓴다).
   - 기기 쪽: 터치 데몬(`sp9-digitizerd`)도 keyd처럼 높인다(A3). 기기 레포에서 할 일이다.
2. **늦은 뗌을 알아차려 적어 두기.** libinput 이벤트 시각과 읽은 때의 차이를 재서(`perf`에 입력 지연 분포를 더한다) 누름 뒤 `repeat_delay`를 넘겨 뗌을 읽은 경우를 센다. 고치기 전후를 견주는 수치가 된다.
3. **컴포지터가 반복하기** \[미결\]: `repeat_info`의 rate를 0으로 알려 앱의 반복을 끄고, 컴포지터가 이벤트 시각으로 반복을 정한다. 멈춘 뒤 깨어 뗌을 읽었을 때 뗌의 시각이 누름 + 시작보다 앞이면 반복을 내지 않으므로 부하와 무관하게 맞다. 대가: 반복을 보내는 방법이 `wl_keyboard` v10의 `repeated` 상태에 기대고, 그보다 낮은 클라이언트에는 뗌 없는 누름을 거듭 보내야 한다. 셸 칸의 반복 타이머(`keyboard.rs:319-346`)도 같은 이유로 이벤트 시각 기준으로 바꾸는 것이 맞다.
4. 셸 자신의 반복 타이머는 회차 안에서 뗌보다 먼저 불릴 수 있다. 콜백 안에서 libinput에 대기 중인 뗌이 있는지는 알 수 없으므로 3이 근본이다.

### 잰 것

`tools/check/under-load.py`가 메인 스레드의 런큐 대기(`schedstat`), major fault, 100 Hz로 본 상태와 D 상태의 `wchan`, PSI, `Dirty`, `session.log`의 lagging 줄을 1초마다 남긴다. 부하는 `--load cpu|io|both`면 stress-ng를 `system.slice`에서 띄우고, `none`이면 그때 도는 것(진짜 빌드)을 잰다.

stress-ng CPU 12 + 디스크 쓰기 2, 120초(관찰):

| | 한가할 때 | 부하 |
|---|---|---|
| 런큐 대기 / timeslice | 26 µs | 평균 약 0.9 ms, 최악 1.9 ms |
| 1초 동안 런큐 대기 합 | | 최악 88 ms |
| major fault, D 상태 | | 0, 0 % |
| Dirty | | 최대 1.7 GB (쓰기를 막는 한계 아래) |
| PSI memory | | 거의 0 |

CPU 경쟁만으로는 수백 ms가 나오지 않는다. nice나 실시간으로 줄일 수 있는 것은 timeslice당 1~2 ms다. 남은 후보는 커널 빌드의 메모리 압박(회수와 fault)과 dirty 한계에서의 쓰기 막힘이다. 메모리 부하는 살아 있는 세션을 OOM으로 죽일 수 있어(그런 일이 있었다) 인위로 걸지 않았다: 다음 진짜 빌드 중 `--load none`으로 잰다.

### 잴 것

- 진짜 빌드 중 `tools/check/under-load.py --load none --seconds 600`, 키를 몇 번 눌러 `input read late` 줄과 시각을 맞춘다.
- 부하 중 `RUST_LOG=subline::input=trace`로 같은 키의 누름·뗌의 이벤트 시각과 읽은 때를 남기고, 앱 쪽은 `WAYLAND_DEBUG=1`로 `wl_keyboard.key`의 도착 시각을 본다.
- `subline msg perf on` 상태에서 키를 누르고, 느린 프레임이 그 사이에 있었는지 본다(`perf status`의 오래 걸린 부분).
- 1을 넣기 전후로 libinput의 `lagging behind` 횟수와 최대값.

## A3. 터치 스크롤: 짧은 스크롤이 무시되거나 관성이 너무 세다

부하와 무관한 원인 하나와 부하에서 커지는 원인 하나가 있다.

### 지금의 경로 (읽음)

- 앱에는 진짜 `wl_touch`가 간다(`input/touch.rs:40-89`). 포인터·축 흉내는 입력판 모드뿐이다(`input_pad/mod.rs:166-187, 321-337`).
  컴포지터는 앱 터치의 관성을 계산하지 않는다. 속도 추정(`crates/gesture/src/velocity.rs`, 100 ms 창)은 셸의 화면에만 쓴다.
- 시각은 libinput 시각이다(`input/touch.rs:41`). 다만 `touch_cancel_all`은 컴포지터 시작부터의 시각을 인식기에 넣는다(`gesture.rs:195`): 두 기준이 섞인다.
- **첫 60 ms의 움직임을 붙잡는다.** 손가락 하나·둘은 인식기가 `Observing`으로 두고(`crates/gesture/src/recognizer.rs:499-507`), `decision_window_us = 60_000`(`:54`) 동안
  `Down`은 바로 보내지만 `Motion`은 슬롯마다 **마지막 위치 하나만** 들고 있다(`holding` `:450-456`, `forward` `:458-484`). 그 사이의 표본은 버린다.
  창이 지난 뒤 처음 오는 이벤트에서 한 번에 내보내고(`:206-211`, 타이머가 아니다), 그 전에 떼면 뗌의 시각으로 움직임 하나를 보낸다.
  결과: 60 ms보다 짧은 튕기기는 앱에 `down → motion 하나 → up`(motion과 up이 같은 시각)으로 간다. 더 긴 스크롤도 첫 60 ms가 한 번의 점프가 된다.
  GTK·Chromium의 속도 추정은 최근 움직임 표본들의 위치와 시각으로 하므로(추정), 표본이 하나면 속도가 0이거나 마지막 구간만 보고 튄다.
- 아래 엣지(3.5 mm)와 오른쪽 아래 엣지에서 시작한 손가락은 3 mm 움직일 때까지 움직임을 붙잡는다(`recognizer.rs:301-311`). 위 엣지(5 mm)는 앱에 가지 않는다(`:221-230`).
- **경고 두 가지**(읽음): Smithay(포크)의 `frame()`·`cancel()`은 그 앞에 보낸 down/motion/up이 없으면 경고하고, **cancel은 아예 보내지 않는다**.
  - `cancel called without prior events`: 인식기의 `Cancel`이 마지막 frame 바로 뒤에 나가서 생긴다(`recognizer.rs:476-480`). 이때 앱은 `wl_touch.cancel`을 받지 못한다. `take_from_app`(`:424`)만 이것을 피한다. 또 `surfaces_touch`는 `Cancel`을 첫 주인에서 멈추지 않고 넘겨(`surfaces.rs:478`) 창이 한 번 더 부른다.
  - `frame called without prior events`: 셸 표면이 먹은 이벤트에도 `dirty`가 서서(`recognizer.rs:485-490`) 그 표면이 frame을 받지 않으면 창으로 떨어진다(pip, 끝난 dock, 빈 레이어). 무해하지만 로그를 채운다.

### 부하에서 커지는 것 (추정)

터치는 사용자 공간 데몬(`sp9-digitizerd`)이 uinput으로 내보낸다. 커널은 uinput 이벤트에 **쓴 때**의 시각을 찍으므로, 데몬이 빌드와 같은 우선순위로 밀려 리포트를 몰아 쓰면
이벤트가 몰린 시각을 단다(관찰: 터치스크린 `lagging` 1140 ms가 한 번 있었다. 다만 그때 디스플레이 모드를 바꾸고 있었다).
몰린 시각은 두 가지로 나타난다: 같은 거리를 아주 짧은 시간에 움직인 것으로 보여 **관성이 튀고**, 짧은 제스처 전체가 60 ms 창 안에 들어가 **표본 하나로 줄어든다**.
컴포지터가 늦게 읽는 것은 시각을 바꾸지 않으므로(libinput 시각 그대로) 그 자체로는 속도를 바꾸지 않는다. 다만 앱에 몰려 도착한다.

### 고칠 길

1. **붙잡은 움직임을 버리지 않고 모아 둔다.** **했다**(`Output::Late`, 표본은 256개까지). 창 동안 슬롯마다 표본과 시각을 쌓았다가 앱에 넘길 때 원래 시각으로 모두 보낸다(한 `frame` 묶음마다). 셸이 가져가면 버린다. 앱이 보는 궤적이 원래와 같아져 속도가 맞는다. 붙잡는 시간 자체는 그대로 둔다(세 손가락 제스처 판별에 필요하다).
2. **창이 끝나면 타이머로 내보낸다**: 했다가 뺐다. 그 뒤 사람이 써 보고(Chrome에서 짧은 튕기기에 관성이 없었다) 한두 손가락은 붙잡지 않기로 했다(`docs/design/input.md`). 붙잡는 것은 세 손가락 후보뿐이라 창 끝의 타이머가 필요 없다.
3. **cancel이 실제로 나가게.** **했다**: 인식기가 cancel 앞에 앱이 가진 손가락마다 제자리 움직임을 넣고(smithay는 지난 frame 뒤에 이벤트가 있는 손가락만 cancel하고, 나머지는 cancel 뒤에도 앱에 남았다), 컴포지터는 앱에 보낸 것이 있을 때만 smithay의 frame·cancel을 부른다(두 경고와 두 번 부르기가 사라진다). 잠금이 따로 부르던 `touch.cancel`은 뺐다. `touch_cancel_all`은 libinput에서는 단조 시계로 센다. 처음 제안: 인식기의 `Cancel` 앞에도 `take_from_app`처럼 빈 움직임을 넣거나, 포크에서 pending이 없을 때도 `wl_touch.cancel`을 보내게 고친다. `surfaces_touch`가 `Cancel`을 두 번 부르지 않게 한다. `touch_cancel_all`의 시각을 libinput 기준으로 맞춘다.
4. 기기 쪽: 터치 데몬의 우선순위를 keyd처럼 올린다(`Nice=-10`이나 `CPUSchedulingPolicy=fifo`). 데몬이 디지타이저의 하드웨어 시각을 알고 있으면 그것으로 간격을 유지하는 방법도 있다(uinput은 시각을 받지 않으므로 몰림을 없앨 수는 없다).

### 잴 것

- 같은 짧은 스크롤(한 손 엄지, 5 cm 이하, 100 ms 안팎)을 한가할 때와 빌드 중에 열 번씩. 세 층에서 기록한다:
  1) `libinput record /dev/input/event27`(데몬이 낸 시각), 2) 컴포지터 입력(`RUST_LOG=subline::input=trace` 또는 터치 trace 녹화), 3) 앱이 받은 것(`WAYLAND_DEBUG=1`의 `wl_touch.motion` 시각).
  표본 수, 시각 간격, 마지막 100 ms의 속도를 견준다.
- 1을 넣은 빌드로 같은 것을 다시. 기록한 trace는 `subline msg replay`로 headless에서 되풀이할 수 있다.

## A4. 그 밖에 부하에서 볼 것

| 위험 | 지금 (읽음) | 잴 것 |
|---|---|---|
| 그리기가 굶음 | 그리기와 입력이 한 스레드. 늦은 그리기(`pacing.rs`)는 그리는 시간을 재서 vblank 앞에 시작한다: 부하에서 그 시간이 늘면 놓친 프레임 | `subline msg perf on` → 빌드 중 `perf status`의 놓친 프레임, build/render 백분위 |
| 프레임 콜백 | 전환 때 보낸다. 컴포지터가 늦으면 앱 전체가 늦다 | 같은 덤프의 commit→shown |
| PAM | 제 스레드(`lock/pam.rs:39-47`). 메인 루프를 막지 않는다 | 빌드 중 비밀번호 확인 시간(`password checked` 로그 앞뒤) |
| logind 지연 막기 | 잠금이 모든 디스플레이에 보일 때까지 잠들기를 미룬다(`lock/mod.rs:260-269`). 컴포지터가 늦으면 logind의 최대(기본 5초)를 넘겨 잠금이 보이기 전에 잠들 수 있다 | `PrepareForSleep(true)`부터 `ReleaseDelay`까지의 시간(debug 로그) |
| 잠들기 직전의 동결 | A1: `user.slice`를 얼린 뒤 파일 시스템 동기화가 길면 마지막 화면이 켜진 채 남는다 | `Filesystems sync` 시간(`journalctl -k`) |
| 햅틱·소리 되먹임 | 햅틱은 메인 스레드에서 ioctl·write 한 번(`haptics.rs`). 키 소리는 제 스레드(`key sounds`). 늦게 오는 입력이면 되먹임도 함께 늦다 | 키 누름과 소리 사이(녹음) |
| 감시자(watchdog) | **했다**, 다른 모양으로: calloop에는 poll 앞의 훅이 없어 회차 사이 시간으로는 쉬는 것과 멈춘 것을 가르지 못한다. 대신 libinput 이벤트의 시각과 읽은 때의 차이가 100 ms를 넘으면 시작에 경고 한 줄(`input read late`, 장치와 지연), 따라잡으면 한 줄(`input caught up`, 최악과 늦은 이벤트 수)을 남긴다(`input/lag.rs`). 입력이 없는 동안의 멈춤은 보이지 않는다 | `session.log`에서 두 줄의 시각과 값 |

### 다시 만들 수 있는 부하 시험

1. 부하: `stress-ng --cpu 12 --timeout 600`(CPU만), 그리고 `stress-ng --cpu 12 --hdd 2`(디스크 쓰기, A1의 동기화를 재현). 진짜 빌드는 `nix build`로 커널 하나.
   `stress-ng`를 `system.slice`에서 띄워야 빌드와 같은 조건이다: `sudo systemd-run --slice=system.slice stress-ng ...`.
2. 켜 둘 것: `subline msg perf on`, `~/.config/subline/rust_log`에 `subline=debug,subline::input=trace`(다시 로그인 필요), `journalctl -f -k -u systemd-logind`.
3. 할 것: 터미널에 같은 글자 100번 치기(반복된 글자 수), A3의 짧은 스크롤 열 번, 유휴 잠자기(`power.suspend_idle_min_battery = 1`로 줄여서, 배터리에서), 잠금 풀기.
4. 남길 것: `perf dump`, libinput `lagging` 줄 수와 최대값, `/proc/pressure/cpu`, `Dirty`, 놓친 프레임, A2·A3의 세 층 기록.
5. 1의 우선순위 변경 전후로 되풀이한다.
