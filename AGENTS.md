# AGENTS.md — subline에서 일하는 에이전트를 위한 규칙

설계의 기준은 [docs/design.md](docs/design.md)다. 문서 앞머리의 "읽는 법"과 결정 표기(\[확정\]/\[잠정\]/\[미결\])를 따른다.
\[미결\]은 임의로 정하지 않는다. 가장 단순한 동작으로 두고 `TODO(미결)`을 달거나 사람에게 묻는다.
진행 순서와 완료 기준은 [구현 계획](docs/design/implementation.md)(P0~P6)이다.
코드가 어떻게 나뉘어 있는지(크레이트, 컴포지터의 층, 상태 모델, 규칙, 흐름, 표면 표, 용어, 남은 일)는 [코드 구조](docs/architecture.md)를 먼저 읽는다. 구조를 바꾸면 그 지도도 고치고, 새 개념의 이름은 그 문서의 용어 표를 따른다.

기기 포팅 작업은 별개의 y705 레포에서 한다. 기기 쪽 사정(접속, 함정, 하드웨어 상태)은 그쪽 `AGENTS.md`와 `y705-hardware-status.md`를 본다.

## 개발 루프

작업은 태블릿에서 한다(`baldur@192.168.7.2:~/git/subline`, Wi-Fi일 때 `192.168.1.131`). 빌드·실행·참고 레포가 모두 거기 있다.
사람은 Windows PC에서 VS Code Remote-SSH로 붙고, 에이전트(Claude Code)도 태블릿 위에서 돈다.

- 빌드는 네이티브(aarch64, cargo 1.95). `cargo build`, `cargo test`.
- 띄우는 길은 둘이다: 기기의 세션(`--drm`, 아래)과 headless(`tools/try.sh`, 시험). 다른 데스크톱 안에 창으로 띄우는 길(winit)은 2026-11-18 없앴다.
  사람이 화면을 보거나 입력해야 하는 시험은 살아 있는 세션에서(태블릿은 `tools/session/install.sh`, NixOS 데스크톱은 `tools/dev/swap.sh`로 넣고) 이 순서로 한다. 기기에서 자동으로 확인할 수 있는 것([시험과 검증](docs/testing.md))은 사람을 부르지 않는다.
  1. 사전 조건을 먼저 확인하고, 모자라면 한 번에 모아 요청한다: 살아 있는 세션(`subline msg version`),
     입력 장치(`grep ^N: /proc/bus/input/devices`), 빌드.
  2. 할 일, 기대 결과, 걸리는 시간을 채팅에 적고 `nautice say -a -c both "..."`로 부른 뒤 **턴을 끝낸다**.
     명령이 도는 동안 쓴 글은 명령이 끝나야 사람에게 보이므로, 안내와 실행을 한 턴에 섞지 않는다.
  3. 사람이 준비됐다고 하면 실행한다. 고정 시간을 기다리지 말고, 로그에 기대한 이벤트가 찍히면 끝낸다.
     여러 동작을 시키는 시험은 동작마다 할 일과 기대 결과를 `nautice say`로 읽어 준다(녹화기의 `gesture N` 출력을 보고 다음 단계를 읽는다).
  4. 결과는 로그와 대조한 표로 보여주고, 사람에게는 로그로 알 수 없는 것(보이는 모습)만 묻는다.
  키보드 시험에는 사람이 BT 키보드를 붙인다.
- Smithay에 의존하지 않는 크레이트(gesture, hangul, osk-layout, config, ipc, sysinfo, i18n, layout, geom, grid, motion, desktop, calendar, countdown, power, color, services, look, tutorial)는 백엔드 없이 `cargo test`로 검증한다.
- 시험은 `cargo test --workspace`로 돌린다. `just test`가 같은 것이고, `just test <파일>`은 컴포지터의 시험 파일 하나다(`justfile`은 이 명령과 `tools/`의 이름표일 뿐이다). mn56에서는 `.envrc`(`use flake`)를 `direnv allow`하면 `nix develop -c` 없이 쓴다. 자리는 [코드 구조의 시험](docs/architecture.md#시험)에 있다:
  - `crates/compositor/tests/*.rs`는 진짜 `subline --headless`를 제 `XDG_RUNTIME_DIR`로 띄워 IPC와 Wayland 클라이언트로 모는 통합 시험이다(도우미는 `tests/common/`). headless도 그리므로 그리기 경로까지 시험된다.
  - 디버그 빌드에서는 `verify_invariants()`(`invariants.rs`)가 격자·디스플레이를 바꿀 때마다 규칙을 확인하고 깨지면 패닉한다. `tests/random.rs`가 창·격자·디스플레이를 씨앗 있는 무작위로 바꾸고, `crates/layout`(배치 모델)에도 무작위 연산 시험이 있다. 규칙을 바꾸면 `invariants.rs`와 문서의 규칙 표를 함께 고친다.
  - 시험은 부하가 커도 실패하지 않아야 한다. 실패하면 다시 돌리기 전에 원인(시간을 기다리는지, 기계의 것이 그려지는지)을 찾는다([시험과 검증](docs/testing.md#headless-시험이-같은-결과를-내는-법)).
  - udev 백엔드, 출력 적용, 프레임 박자, 회전, 스크린샷·화면 복사, 입력 장치 매핑을 고쳤으면(그리고 기기에 설치하기 전에) `tools/drm-check.sh`를 돌린다([DRM 검사](docs/testing.md#drm-검사)). vkms 가상 카드와 따로 둔 시트(`seat-subline-check`)에 두 번째 `subline --drm`을 띄워 진짜 KMS·핫플러그·pageflip·libinput을 지난다. 주인의 세션(seat0, 패널의 카드)에 닿지 않아 언제든 돌려도 되고 사람을 부르지 않는다. 2분쯤 걸리고 결과는 `~/subline-checks/<시각>-drm/report.md`다. `tests/drm.rs`는 변수(`SUBLINE_DRM_CHECK_CARD`)가 없으면 그냥 지나간다.
  - 그리기나 셸 화면의 리팩터는 커밋하기 전에 `tools/scenes.sh --against <리비전>`(정한 장면들을 그 리비전의 컴포지터와 이 트리의 것으로 찍어 화소마다 비교, 약 2분, `--only a,b`로 좁힌다)이 차이 0이어야 한다. 장면을 고쳤으면 `--against` 없이(이 트리 두 번) 모두 같은지 본다. 결과는 `~/subline-checks/<시각>-scenes/report.md`와 `diff/`다. 모습을 일부러 바꿨으면 `side/`(옛것, 새것, 차이를 나란히 붙인 그림)를 사람에게 보인다([장면 비교](docs/testing.md#장면-비교)).
  - 기기에서 띄우는 시험이 아니면 headless로 한다. 손으로 볼 때는 `tools/try.sh`(start, key, copy, msg, shot, run, stop)가 제 디렉터리와 소켓으로 띄우고 앱은 따로 둔 D-Bus로 띄운다([손으로 보는 headless](docs/testing.md#손으로-보는-headless-toolstrysh)). 맨 `subline msg`는 환경의 `SUBLINE_SOCKET`을 따라 살아 있는 세션에 붙을 수 있다.
  - GPU 그리기(GLES, dmabuf, 화면 셰이더, 회전 애니메이션)는 `subline --headless --gpu`가 렌더 노드에서 세션 옆에 띄워 본다. `cargo test -p subline --test gpu`, 그리기를 고쳤으면 `SUBLINE_TEST_GPU=1 cargo test -p subline`으로 모든 headless 시험을 GPU로도 돌린다.
- 성능에 닿는 것(그리기, 프레임, 셸 화면, 데이터 제공, IPC)을 바꾸면 `tools/bench.sh`(release, GPU headless, 시나리오마다 1번, 약 3분, `--only a,b`로 좁힌다. 활발히 고치는 동안은 1번으로 충분하고, 안정된 뒤 기준선을 다시 쓸 때만 `--runs 5`)를 돌려 `perf/baseline/<호스트>.json`과 비교한다. 끝 상태 1이면 나빠진 것이니 `perf/runs/`의 JSON에서 부분을 보고 고친다.
  고치지 않은 것도 기준선과 어긋날 만큼 기기가 변했으면 기준선 대신 고치기 전과 번갈아 잰다: `tools/bench.sh --against <리비전> --only a,b`(그 리비전을 따로 짓고 옛것·새것을 번갈아 3번씩, 옛것과 견준 표). 어디서 시간을 쓰는지는 `tools/bench.sh --profile --only a`(perf record와 함수 순위)와 `perf status`의 새로 래스터한 수로 본다.
  일부러 비용이 바뀌었으면 `tools/bench.sh --update`로 기준선을 다시 쓰고 커밋 메시지에 무엇이 왜 움직였는지 적는다. 다른 빌드가 도는 동안에는 재지 않는다. 자세한 것은 [시험과 검증](docs/testing.md#gpu-headless와-성능-기준선).
- 기기에서는 greetd 로그인 화면(subline 자신, VT 7)에서 subline 세션으로 들어간다(`tools/session/install.sh`로 설치와 업데이트, `rollback`으로 이전 빌드, `uninstall`로 제거, `disable`로 `enable` 전의 로그인 관리자로 복귀. 스크립트를 고쳤으면 `tools/session/install-selftest.sh`, NixOS 쪽은 [설치한 뒤](docs/testing.md#설치한-뒤)).
  고친 뒤 `tools/session/install.sh`가 release로 짓고 바이너리를 바꾸고 살아 있는 세션을 바로 제자리에서 다시 시작한다(`subline msg restart`: 같은 PID로 exec, 로그인 세션은 남고 앱은 배치 복원이 다시 띄운다, 잠긴 세션은 잠긴 채 뜬다, [제자리 다시 시작](docs/testing.md#제자리-다시-시작)).
  그것이 안 될 때(이 기능 전의 세션, 다시 시작이 실패해 로그인 화면) 사람에게 다시 로그인(Ctrl+Alt+Backspace 후)을 부탁한다(`nautice say -c visual`).
  새 이미지가 뜨면 확인은 사람에게 묻지 않고 `tools/device-check.sh`로 한다([시험과 검증](docs/testing.md#설치한-뒤)): 조용한 단계와 운전 단계(`--intrusive`: uinput 터치·키, 회전 훅, 화면 끄기, VT 바꾸기, 잠금) 모두 바로 돌린다. 잠긴 세션은 logind로 풀고 끝에 다시 잠근다.
  결과는 `~/subline-checks/<시각>/report.md`와 스크린샷이다. 사람에게는 스크린샷으로도 알 수 없는 것(손맛)만 묻는다.
  제자리 다시 시작 다음에는 그 문서의 표(같은 PID와 로그인 세션, 로그의 `restarted`, 프레임, 입력, 도우미 하나씩)를 맞춰 본다.
  greetd `[initial_session]` 자동 로그인을 주인이 켜 두면 다시 로그인도 에이전트가 한다(세션을 끝내고 greetd를 다시 시작, [로그인 없이](docs/testing.md#로그인-없이)). 그 설정은 주인이 정하고 에이전트는 바꾸지 않는다.
  uinput 권한은 `tools/check/install.sh`(udev 규칙), 주입기 자체 시험은 `tools/check/inject-selftest.sh`(살아 있는 세션에 닿지 않는 격리 장치).
  greetd 설정(로그인 화면)을 바꿨으면 사용자 세션을 먼저 끝내고(`loginctl terminate-session <id>`) greetd를 다시 시작한다. 세션이 살아 있는 채로 restart하면 그 세션을 맡은 옛 greetd 프로세스가 남아, 세션이 끝날 때 옛 설정의 로그인 화면을 하나 더 띄운다.
  기기 세션의 로그 수준은 `~/.config/subline/rust_log`의 첫 줄(예: `subline=debug`)이 `RUST_LOG`가 된다. 파일을 만들거나 지운 뒤 다시 로그인하면 되고, 설치된 스크립트는 고치지 않는다.
  버벅임은 다시 로그인하지 않고 프레임 계측으로 본다: `subline msg perf on`, 재현, `subline msg perf status`(간격 분포, build/render 백분위, 오래 걸린 부분, 느린 프레임과 주범), `subline msg perf dump ~/perf.jsonl`(마지막 2000 프레임, 줄마다 JSON), `subline msg perf off`. `perf overlay on|off`은 오른쪽 위에 프레임 그래프를 띄운다(초록: 주사 간격 안, 노랑: 넘음, 빨강: 늦게 표시됨).
  메모리는 `subline msg mem`(`--json`)이 그때의 것을 보인다: 프로세스(RSS, 힙, 글꼴 매핑, GPU 객체), 셸이 구운 그림의 종류마다 수와 바이트, 글자·아이콘 캐시([CPU와 RAM](docs/testing.md#cpu와-ram)).
  덤프 요약: `jq -s 'map(.parts|to_entries[])|group_by(.key)|map({part:.[0].key,total_ms:(map(.value)|add/1000),worst_ms:(map(.value)|max/1000)})|sort_by(-.total_ms)' ~/perf.jsonl`.
  디스플레이 매니저를 내리기 전에 nautice 소리가 끝났는지 확인한다(재생 중 세션이 바뀌면 오디오가 멈출 수 있다).
- 기기 세션이 기대는 것: mate-polkit(인증 에이전트, XDG 자동 시작으로 뜸. subline이 시작하는 `subline-session.target`이 `xdg-desktop-autostart.target`을 끌어온다), `/etc/xdg/xdg-desktop-portal/subline-portals.conf`(install.sh가 설치), `/usr/local/bin/xwayland-satellite`(X11 앱, 소스에서 빌드: `~/build/xwayland-satellite`). 배치 복원 상태는 `~/.local/state/subline/session.json`이다. 시험 중 앱이 마구 다시 열리면 이 파일을 지우거나 `session.restore = false`.
- 다른 기기 설치는 [docs/install.md](docs/install.md): 어디서나 `tools/session/install.sh`가 배포판을 알아보고 `install-debian.sh`(짓고 깐다) 또는 `install-nixos.sh`(시스템 flake로 `nixos-rebuild switch`)를 따른다. NixOS의 패키지와 모듈은 레포의 `flake.nix`(`nix/package.nix`, `nix/module.nix`, `nix develop`).
  둘 다 `-p subline -p subline-settings`만 짓는다. `Cargo.lock`의 Smithay 리비전을 올리면 `nix/package.nix`의 `outputHashes`도 바꾼다.
  NixOS 데스크톱에서 고친 것을 살아 있는 세션에서 써 볼 때는 설치 없이 `tools/dev/swap.sh`(release 빌드를 복사해 그 파일로 제자리 다시 시작, 다시 로그인하면 설치된 것으로 돌아온다, [설치하지 않고 내 세션에 넣기](docs/testing.md#설치하지-않고-내-세션에-넣기)). 사람의 세션을 다시 시작하지만(앱이 닫혔다 다시 열린다) 언제 돌려도 된다(2026-10-21 사람).
  태블릿에도 nix가 있지만 사용자가 `nix-users`에 없어 `sudo nix build`(패키지), `sudo nix flake check`(패키지와 순수 크레이트 시험, 컴포지터의 headless 시험은 빠진다)로 짓는다. `nix develop`은 같은 라이브러리를 갖춘 셸이다.
  경로(`/usr/...`)나 Debian 전용 명령을 코드에 박지 않는다: XDG 변수, PATH, NSS로 찾는다.
- 참고 레포는 `external/`에 있다([external/README.md](external/README.md)). 기기·커널 배경 자료는 `~/git/y705`(y705 레포의 읽기 전용 사본.
  Windows PC의 y705에는 푸시 안 한 커밋이 많아서 GitHub가 아니라 PC에서 `git push baldur:y705 HEAD:main`으로 갱신한다)의 `AGENTS.md`, `y705-hardware-status.md`, `y705-mainline-plan.md`를 본다.
- 태블릿은 시험 커널로 돌기 때문에 갑자기 재부팅될 수 있다. 커밋을 자주 하고, 단계가 끝나면 푸시한다.

## 작업 규칙

- 단계마다 커밋하고, 커밋 전에 `cargo fmt --all`을 돌리고 staged diff를 확인한다. 서식은 rustfmt의 기본값이다(설정 파일 없음). 한 줄에 한 항목인 넓은 표만 `#[rustfmt::skip]`으로 둔다. 서식만 바꾼 커밋은 `.git-blame-ignore-revs`에 적는다. 원격(`origin`, GitHub 비공개)에는 단계가 끝날 때 푸시해도 된다. 원격은 주인 혼자 보므로 이미 푸시한 커밋도 고치거나 합쳐 force-push해도 된다(`--force-with-lease`).
- 코드 주석은 기본적으로 쓰지 않는다. 코드만 읽어서는 알 수 없는 제약만 한두 줄로 쓴다. 내력과 이유는 커밋 메시지에 쓴다.
- 새 헬퍼보다 기존 흐름을 먼저 고친다.
- 설계와 다르게 구현해야 하면 코드에서 우회하지 말고 설계 문서(docs/design.md와 docs/design/)를 고치는 것부터 제안한다.
- 사람이 손으로 해 봐야 하는 것(손맛, 보이는 모습)과 사람이 정할 것(\[잠정\]으로 둔 선택, \[미결\])은 단계가 끝날 때 [주인이 모아 볼 것](docs/owner-review.md)에 더한다. 사람은 그것을 한꺼번에 본다.
- 동작이나 제스처를 더하거나 바꾸면 `crates/tutorial/steps.toml`의 둘러보기 단계도 고친다(빠짐 시험과 흐름 시험 `tests/tutorial.rs`가 확인한다).
- 커밋 작성자는 `Joonhoe Kim <26rote@gmail.com>`.

## Rust를 쓸 때

코드 리뷰에서 되풀이해 나온 것들이다. 새 코드는 이것을 따르고, 옛 코드는 손댈 때 맞춘다. 모듈과 상태를 어떻게 나누는지는 [늘릴 때의 규칙](docs/architecture.md#늘릴-때의-규칙-잠정)이다.

- 목록은 한 곳에 선언한다. 같은 이름들(IPC 요청, 엣지 구역, control center의 타일, 설정의 선택지)을 두 파일에 손으로 적지 않고, `subline_ipc`의 동작 표(`actions!`)처럼 한 줄에 이름과 속성을 둔 표에서 나머지를 만든다. 어쩔 수 없이 둘이면 둘이 같은지 보는 시험을 같이 넣는다.
- 프로젝트의 enum을 나누는 `match`에 `_ =>`를 쓰지 않는다. 변형을 더하면 컴파일러가 모든 곳을 묻게 한다.
- 닫힌 값 집합은 문자열이 아니라 enum이다. 설정의 선택지는 읽는 자리에서 한 번 enum으로 바꿔 넘기고, 밖에서 보이는 이름은 `name()`이나 serde 한 곳에서 만든다. `{:?}`로 이름을 만들거나 종류를 가리지 않는다.
- 단계가 있는 상태는 enum 하나로 둔다. 함께 올 수 없는 조합이 생기는 `bool`·`Option` 필드 묶음으로 두지 않는다. 단계는 틱이나 사건을 받는 한 곳에서만 나아가고, 그리기는 읽기만 하며, 다른 모듈은 그 필드를 직접 쓰지 않는다.
- 저장하는 값과 원소가 셋 이상인 반환값은 이름 있는 구조체다. 튜플을 `.2`로 읽거나 나란한 배열을 번호로 맞추지 않는다. 인자가 일곱을 넘으면 `#[allow(clippy::too_many_arguments)]` 대신 묶고, `bool` 인자가 둘이면 enum으로 받는다.
- 두 번째 화면이 같은 것을 필요로 하면 복사하지 않고 셸 키트(`parts/`, `draw.rs`, `touch.rs`)로 올린다. 간격, 줄 높이, 손가락이 누를 최소 크기, 길게 누르는 시간은 `theme`과 모양 묶음에서 읽고, 화면 파일에 제 `PAD`를 새로 두지 않는다.
- 같은 물음(이 디스플레이에 놓인 창, 보이는 모든 출력, 유휴가 막혔는지)은 메서드 하나로만 묻는다. 조건을 자리마다 다시 쓰면 한쪽만 고치게 된다.
- 시계는 받은 것을 쓴다. 그리기와 틱은 프레임 시각을, 지어낸 입력 사건은 한 함수가 주는 시각을 쓴다. 그 안에서 `Instant::now()`를 따로 읽지 않는다.
- 설정 키는 글자 그대로 쓴다. `format!`으로 지어내야 하면 그 묶음을 `every_key_the_code_reads_is_a_knob`이 열거해 확인하게 한다.
- doc 주석은 그 항목과 함께 옮기고 함께 지운다. 주석이 드문 코드라 주인 잃은 `///`가 더 해롭다: 커밋 전 staged diff에서 본다.
- `unwrap`·`expect`는 왜 실패할 수 없는지가 그 자리에서 보일 때만 쓴다. 클라이언트나 바깥 서비스가 만든 값에는 쓰지 않는다. 스레드나 타이머를 만들지 못해도 답을 기다리는 쪽은 답을 받아야 한다(잠금과 인증은 특히).
- `unsafe`마다 Safety 한 줄을 달고, 그 둘레를 고칠 때 그 말이 아직 참인지 본다.
- 옛 키와 옛 형식을 읽는 코드를 남기지 않는다. 이름을 바꾸면 옛것을 읽는 가지와 그 시험을 같은 커밋에서 지운다.
- 시험은 시간이 아니라 일어난 일을 기다리고, 도우미는 `tests/common/`에 한 번만 둔다. 환경이 없어 건너뛰는 시험은 건너뛴다고 말한다.
