# 개발 루프를 줄이기 — 고치고, 띄워 보고, 내 세션에 넣기

[← 뒤로 미룬 일](backlog.md) · [시험과 검증](../testing.md)

(2026-10-21 사람: "이 개발/테스트 루프를 더 편리하고 단순하게 만들 방법은 없을까?", "계획을 구체화하는 것부터.") 클립보드 기록을 만들며 실제로 걸린 곳 넷을 줄이는 계획이다. 2026-10-21에 세 단계 모두 구현했다(`dev-loop` 갈래의 7da9cc6, 4290502, c4b7e18). 사람이 정한 것은 [정한 것](#정한-것)에 있다.

## 지금의 루프와 걸린 곳

데스크톱(mn56, NixOS)에서 한 바퀴:

1. 고친다 → `nix develop -c cargo test -p subline -p subline-config … -p subline-check` (크레이트 20개를 나열한다).
2. 보이는 모습은 headless를 손으로 띄워 본다: 임시 런타임 디렉터리, 소켓 변수, 키를 누르려고 IPC 소켓에 JSON을 직접 쓴다, 스크린샷을 잘라 본다.
3. 내 세션에 넣는다: `~/nixos-config`에서 `nix run .#build-switch -- --override-input subline path:$HOME/git/subline`, 그리고 **다시 로그인**. `subline msg restart`는 `/proc/self/exe`가 가리키는 store 경로를 다시 exec하므로 새 코드가 들어가지 않는다.

걸린 곳:

| # | 무엇 | 비용 |
| --- | --- | --- |
| 1 | 내 세션에 새 바이너리를 넣으려면 NixOS 재빌드(수 분)와 다시 로그인(앱이 모두 닫힌다) | 가장 크다. 손맛을 보려면 매번 치러야 한다 |
| 2 | headless를 손으로 다룰 도구가 없다. 2026-10-21에 `subline msg`가 환경의 `SUBLINE_SOCKET`을 따라 **살아 있는 세션에 붙었다**(옛 버전이 모르는 요청이라 거절돼 해는 없었다) | 매번 즉석 스크립트, 그리고 사고의 위험 |
| 3 | 명령마다 `nix develop -c` | 작지만 잦다 |
| 4 | 시험 명령이 크레이트 20개의 나열이다(AGENTS.md) | 작지만 잦다. 나열이 실제 크레이트와 어긋날 수 있다 |

## 1. 고친 바이너리로 제자리 다시 시작

**목표**: `cargo build --release` 뒤 한 줄로 살아 있는 세션이 새 코드로 다시 뜬다. 같은 PID라 로그인 세션이 남고, 앱은 배치 복원이 다시 띄운다(지금의 제자리 다시 시작과 같다).

```sh
tools/dev/swap.sh            # release 빌드 → 복사·rpath → subline msg restart <그 파일>
```

### 컴포지터

- IPC에 바이너리를 주는 다시 시작을 더한다. CLI는 `subline msg restart [PATH]`. 지금의 `Request::Restart`(단위 변형)는 그대로 두고 새 변형 `RestartInto { binary: PathBuf }`를 더한다(옛 클라이언트와 JSON이 그대로) \[잠정\].
- `restart.rs`의 `binary()`가 주어진 경로를 먼저 쓴다. 받기 전에 확인한다(설정으로 켜고 끄지 않는다, 2026-10-21 사람):
  - 절대 경로, 일반 파일, 실행 비트.
  - 컴포지터와 같은 사용자의 것이고 group·other가 쓸 수 없다(디렉터리도).
  - 실패하면 다시 시작하지 않고 IPC 오류로 답한다(세션은 그대로).
- 한 번 다른 바이너리로 뜨면 그 뒤의 인자 없는 `restart`도 그 파일을 다시 쓴다(`/proc/self/exe`가 그것이므로). 다시 로그인하면 시스템에 설치된 것으로 돌아간다. 실험이 세션을 깨도 로그인 한 번이면 원래대로라는 뜻이라 안전장치로 둔다. 개발 이미지로 돈다는 것을 화면에 보이지 않는다(2026-10-21 사람). `subline msg version`과 `/proc/<pid>/exe`로 안다.
- 새 이미지가 뜨지 못하면 지금 규칙대로(15초 안에 pageflip이 없으면 끝) greetd 로그인 화면으로 떨어지고, 다시 로그인하면 store의 것이 뜬다.

### NixOS에서 빌드한 바이너리가 그대로는 돌지 않는 이유

`nix/package.nix`의 `postFixup`은 `patchelf --add-rpath`로 libGL, wayland, libxkbcommon, linux-pam의 경로를 넣는다(dlopen으로 여는 것들). `nix develop` 안의 cargo 빌드는 그 경로를 `LD_LIBRARY_PATH`로만 받으므로, 세션의 환경에서 exec하면 EGL을 열지 못한다. 그래서 `swap.sh`가 한다:

1. `cargo build --release -p subline` (개발 셸 안에서).
2. `target/release/subline`을 `$XDG_STATE_HOME/subline/dev/subline-<git 짧은 해시>[-dirty]`로 복사한다(cargo가 다음 빌드로 덮어도 세션이 쓰는 파일은 그대로, 무엇이 떠 있는지 이름으로 안다). 오래된 것은 셋만 남긴다.
3. 복사본에 `patchelf --add-rpath "$LD_LIBRARY_PATH"`(개발 셸이 주는 것). `patchelf`를 개발 셸의 `packages`에 더한다. Debian(태블릿)에서는 이 단계를 건너뛴다(시스템 라이브러리).
4. `subline msg restart <복사본>`. 새 이미지가 답하면 `subline msg version`과 `/proc/<pid>/exe`를 보여 준다.

태블릿은 지금처럼 `tools/session/install.sh --restart`가 맞다(설치된 파일을 바꾼다). `swap.sh`는 설치 없이 잠깐 넣어 보는 길로 두 기기 모두에서 쓸 수 있다.

### 시험

- `tests/restart.rs`에 하나 더: headless를 바이너리 복사본 A로 띄우고, 복사본 B로 `RestartInto`, 같은 PID와 `/proc/<pid>/exe`가 B인지, 창이 돌아오는지. 남의 파일·쓰기 가능한 파일·없는 파일은 오류로 답하고 그대로 살아 있는지.
- 손으로: mn56에서 `swap.sh` 한 번, 그다음 다시 로그인해 store 버전으로 돌아오는지.

### 문서

[시험과 검증](../testing.md#제자리-다시-시작)의 4단계(바이너리를 고르는 규칙)와 "설치한 뒤", AGENTS.md의 개발 루프(NixOS 줄), 메모리의 mn56 항목.

## 2. headless를 손으로: `tools/try.sh`

**목표**: 에이전트와 사람이 같은 명령으로 따로 떨어진 headless를 띄우고, 넣고, 보고, 끈다. 살아 있는 세션에는 닿지 않는다.

```sh
tools/try.sh start [1600x1000] [-- 컴포지터 인자]   # 띄우고 기다린다
tools/try.sh copy "글"                              # wl-copy로 클립보드에
tools/try.sh key down down enter                     # 키 이름, ctrl+v 같은 조합
tools/try.sh msg state                               # 그 headless의 subline msg
tools/try.sh shot [파일] [x,y,w,h]                    # 스크린샷, 영역을 주면 자른다
tools/try.sh run foot                                # 앱을 그 headless에 띄운다
tools/try.sh stop
```

- `start`는 `mktemp -d /tmp/sl-try.XXXX`를 `XDG_RUNTIME_DIR`·`XDG_CONFIG_HOME`·`XDG_STATE_HOME`으로 쓰고, **`SUBLINE_SOCKET`과 `WAYLAND_DISPLAY`를 지운 환경**에서 `setsid`로 띄운다. 그 디렉터리를 `target/try/current`에 적고 PID와 로그(`target/try/log`)를 남긴다. 이미 떠 있으면 그것을 쓴다. 바이너리는 `target/debug/subline`(`--release`로 바꾼다). 앱 목록과 아이콘은 이 기계의 것을 그대로 쓴다(`XDG_DATA_DIRS`와 `XDG_DATA_HOME`을 바꾸지 않는다, 2026-10-21 사람).
- 다른 하위 명령은 모두 `current`의 소켓을 `SUBLINE_SOCKET`으로 명시해 부른다. 소켓이 없거나 그 PID가 살아 있지 않으면 거절한다(살아 있는 세션으로 새지 않는다).
- `stop`은 적힌 PID만 끈다(이름으로 `pkill`하지 않는다. 2026-10-21에 `pkill -f`가 자기 셸을 죽였다).
- `shot`의 자르기는 ImageMagick이 있으면 쓰고, 없으면 전체만 저장한다 \[잠정\].
- `env`는 `eval "$(tools/try.sh env)"`로 그 headless를 가리키는 변수를 준다(손으로 앱을 띄울 때).

### 컴포지터: `subline msg key`

`try.sh key`가 기대는 CLI. IPC에는 이미 `Key { code, pressed }`와 `KeyTap { code }`가 있고 CLI만 없다.

- `subline msg key <이름|조합>...`: `up down left right enter esc tab space backspace delete home end pageup pagedown f1..f12`, 글자와 숫자, `ctrl+v`, `super+v`, `shift+tab`. 조합은 modifier를 누르고, 키를 tap하고, modifier를 거꾸로 뗀다.
- 이름 표는 `msg.rs`에 둔다(evdev 코드, `linux/input-event-codes.h`의 값). 모르는 이름은 쓰는 법을 보이고 끝낸다.

## 3. `nix develop -c` 없애기: `.envrc`

- 레포에 `.envrc` 한 줄(`use flake`), `.gitignore`에 `.direnv/`.
- mn56은 home-manager로 direnv와 nix-direnv가 켜져 있다(`~/nixos-config/modules/shared/programs/cli.nix`). 처음 한 번 사람이 `direnv allow`.
- 태블릿(Debian, direnv 없음)에는 영향이 없다.
- 에이전트의 Bash는 셸 훅을 거치지 않을 수 있으므로, 에이전트는 계속 `nix develop -c`나 `direnv exec . <명령>`을 쓴다. 이 항목은 사람의 터미널을 위한 것이다.

## 4. 시험 명령 줄이기

- 크레이트 나열은 "voice만 뺀 워크스페이스 전체"와 같다(2026-10-21 확인: `crates/*`의 21개 가운데 나열에 없는 것은 `subline-voice`뿐이다). 그러면 AGENTS.md의 명령이 `cargo test --workspace --exclude subline-voice`로 줄고, 새 크레이트가 생겨도 빠지지 않는다.
- `justfile`(mn56에 just가 있다) — 스크립트를 부르는 얇은 이름표로만 둔다. 태블릿에서는 아래 명령을 그대로 쓴다:

| 이름 | 하는 것 |
| --- | --- |
| `just test [시험]` | 전체, 또는 `cargo test -p subline --test <시험>` |
| `just try …` | `tools/try.sh …` |
| `just swap` | `tools/dev/swap.sh` |
| `just install` | mn56: `~/nixos-config`에서 override-input으로 build-switch(그 뒤는 다시 로그인 또는 `swap`) |
| `just drm-check`, `just bench` | 지금의 도구 |

## 끝난 뒤의 한 바퀴

```sh
just test clipboard          # 고친 곳의 시험
just try start && just try key super+v && just try shot   # 모습 보기
just swap                    # 내 세션에서 손맛 보기 (다시 로그인하면 원래대로)
```

## 순서

1. `subline msg key`와 `tools/try.sh`(작고, 곧바로 사고를 막는다).
2. `RestartInto`와 `tools/dev/swap.sh`, 시험, 문서(가장 크게 줄인다. 설계 문서부터).
3. `.envrc`, 시험 명령, `justfile`(작다).

각 단계는 따로 커밋하고, 2는 mn56에서 `swap.sh`로 한 번 넣어 본 뒤 끝낸다.

## 정한 것

2026-10-21 사람이 정했다.

1. **다시 시작이 받을 바이너리**: 위의 확인(절대 경로, 실행 파일, 같은 사용자의 것, 남이 쓸 수 없음)만으로 받는다. 따로 켜는 설정은 두지 않는다. IPC 소켓은 이미 그 사용자만 열 수 있어서 새로 생기는 권한은 없다.
2. **개발 이미지의 표시**: 두지 않는다.
3. **`try.sh`의 앱 목록**: 이 기계의 앱을 그대로 보인다.
