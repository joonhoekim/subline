# 제안: 줄일 수 있는 것 (2026-11-18)

[← 뒤로 미룬 일](backlog.md)

견고함을 "불필요한 복잡성을 줄여 단순하게"의 뜻으로 보고, 어디를 줄일 수 있는지 정적 분석으로 찾았다(읽기와 grep만, 빌드와 시험은 돌리지 않았다). 네 갈래(셸 화면과 키트, 컴포지터 핵심, 설정 표·설정 앱·IPC, 작은 크레이트·시험·도구·문서)를 따로 읽었다. 줄 수는 모두 읽어서 낸 추정이다.

린트 수준의 죽은 코드는 거의 없다(`allow(dead_code)` 3곳, TODO 0개, 안 쓰는 의존성 없음, knob 251개 모두 읽히고 설정 앱에 나온다). 줄일 것은 같은 것을 두 번 쓴 곳(A)과 주인이 정할 선택지(B)다. 한 것은 여기서 지운다.

## A. 동작이 바뀌지 않는 정리

| # | 무엇 | 추정 | 비고 |
| --- | --- | --- | --- |
| A1 | 고르기 knob 51개가 9줄씩 적혀 있다. `number`·`flag`처럼 한 줄짜리 `choice()`를 더하면 `config/src/knobs.rs`가 774 → 약 370줄 | 약 400줄 | |
| A2 | 렌더러 제약 `R::TextureId: Clone + Send + 'static`이 111번 반복된다. `Bake` 트레이트(`bake.rs`)에 실으면 `R: Bake` 하나다 | 약 300줄 | 컴파일은 해 봐야 안다 |
| A3 | control center와 트레이의 "안으로 들어가는 페이지"가 같은 코드 두 벌이다(`control_center/touch.rs`·`model.rs`와 `panel/tray/touch.rs`·`mod.rs`: 같은 `Way`, 같은 `BACK_PAST`). 패널 안 목록 스크롤 4벌, 옆으로 한 칸 넘기기 4벌(탭, 달, 트레이 깊이, control center 깊이)도 같은 모양 | 약 250~300줄 | 클립보드만 `Scroller`를 쓰지 않아 고무줄과 던지기가 없다. 합치면 생긴다 |
| A4 | 시험 도우미 중복: `perf()` 5벌, `near()` 6벌, `open()` 9벌 등 39개 이름이 두 파일 이상에 있다. 사람이 볼 스크린샷을 켜는 변수도 `SUBLINE_CHECK_SHOTS` 말고 일곱 가지다 | 150~250줄 | |
| A5 | `config.toml` 고치기(`config/src/edit.rs`와 `pip.rs`·`commands.rs`·`shaders.rs`)의 "문서 읽고 version 넣기"가 10번, "값 넣기"가 6번, "키 지우고 빈 섹션 지우기"가 8번 인라인 | 100~120줄 | 공개 함수는 그대로 |
| A6 | 동작 목록 43개가 `subline-ipc`와 `subline-config`의 `actions.rs`에 따로, `Bound`도 `config/src/bind.rs`와 `compositor/src/action.rs`에 두 벌. 맞추는 시험으로만 묶여 있다 | 약 60줄 | |
| A7 | 설정 앱이 `.desktop` 읽기를 다시 구현한다(`settings/src/installed.rs`, `autostart/entries.rs`). "app_id → 앱" 규칙이 4곳 | 약 85줄 | |
| A8 | `providers/light.rs`와 `accel.rs`가 속성 이름만 다른 같은 파일이다. logind는 신호마다 스레드 하나(`bluez.rs`·트레이는 스레드 하나로 듣는다) | 약 70줄, 스레드 5개 | 기기 전용 길이라 headless 시험이 덮지 않는다 |
| A9 | 표면 표의 틱 순서(표가 `match`를 먹인다, 40줄), 일꾼 스레드 틀 4벌(`wallpaper`·`screenshot`·`greetd`·`icons`, 30줄), 색 문자열 읽기 5벌(35줄), 배터리 경고 10초 타이머(`providers_update`가 이미 바뀔 때마다 돈다), `Sharp`와 `Shaded`가 같은 포장 요소(70줄), 한 손가락 주인의 뼈대(picker·capture mode·tour, 60줄), 손가락이 `Reveal`을 당기기 3벌(40줄) | 약 300줄 | |
| A10 | 아무도 안 부르는 공개 함수 4개(`Dir::from_delta`, `Layout::incoming_tile`, `EdgeDrag::distance_mm`, `Memory::swap_used`). 크레이트 안에서만 쓰는 `pub` 약 50개를 `pub(crate)`로 좁히면 컴파일러의 죽은 코드 검사가 닿는다. `Spring`은 `subline-gesture`에 있지만 `subline-motion`만 쓴다 | — | |
| A11 | 문서: 크레이트 목록이 5곳에 있고 3곳이 어긋난다(`README.md`, `docs/testing.md`, `architecture.md`의 그림). 끝난 제안 문서(`dev-loop`, `ideas-2026-10-18`, `looks`, `resize-crossfade`, `terminal`, `shell-extras`)와 `owner-review.md`의 닫힌 항목 | — | |

함께 나온 사실:

- 레포 뿌리의 `--help`는 터치 기록이다. `subline record`가 첫 인자를 출력 경로로 쓴다(`record.rs:44`).
- `tests/pip.rs:47`과 `tests/portal.rs:240`이 돌 때마다 진짜 `~/subline-checks/{pip,portal}`에 PNG를 쓴다.
- `caps.dmabuf`는 손으로 적은 값이라 사실과 어긋난다: 렌더 노드 없는 카드의 udev는 전역을 만들지 못해도 true다.
- 들어오는 길에 따라 다른 동작(의도인지 볼 것): 스트립의 홈을 손가락으로 누를 때(`shell.rs:309`, 빈 덮개면 `empty_raise`)와 마우스로 누를 때(`strip.rs:622`, `Action::Home`). IPC의 스크린샷은 `capture.shader`를 따르지 않고 셸의 스크린샷은 따른다.
- 입력 사건의 "지금"이 세 가지 시계다: `start_time.elapsed()` 15곳, `frames.clock.now()`(`input/edge_continue.rs`), `InputTime::now()`.
- `--drm --scale`은 `settings_apply`가 덮어써 효과가 없어 보인다(읽어서 낸 판단, 돌려 보지 않았다).
- 회전을 세 곳(`rotation.current`, 출력의 변환, `head.transform`)이 갖고 손으로 맞춘다. `rotation::QUARTERS`는 `Rotation::ALL`의 다른 이름이다.
- `Domain::Audio`(`wpctl` 두 번)는 `Domain::Sound`(`pw-dump`)가 읽는 것의 부분이다.
- 세 손가락 "눌린 것이 나타날 때"를 시간으로 기다리는 시험: `osk_shader.rs:69`, `moves.rs:214,220`, `tiles.rs:144`.

## B. 정할 것

| # | 대상 | 지금 드는 비용 | 선택지 | 결정 |
| --- | --- | --- | --- | --- |
| B1 | `crates/voice`(TTS) | 1,044줄. 아무 크레이트도 기대지 않는데 `Cargo.lock`의 패키지 76개가 이것만의 것이고, 모든 빌드·시험 명령에 제외 인자가 붙는다 | 그대로 / `default-members`에서 빼기 / `subline-voice` 레포로 | **`subline-voice`로 옮긴다**(2026-11-18 사람) |
| B2 | 중첩 winit 백엔드 | `winit.rs` 158줄과 특례 약 50줄, lock 패키지 약 74개. 닿는 시험이 없다 | 그대로 / cargo feature 뒤로 / 없애기 | **없앤다**(2026-11-18 사람) |
| B3 | 딸린 도구 | `tools/drm.sh`·`tools/polkit`(greetd 뒤로 쓰지 않는다), `tools/gnome-no-touch-swipe`(참조 없음), `tools/tab.sh` | 지우기 | **지운다**(2026-11-18 사람) |
| B4 | 옛 형식 지원 | `RETIRED` 표와 옮겨 적기 약 150줄, `display.shader` 대체 25줄, 키보드 모양 v1 20줄(`tools/osk-layouts`의 예 둘이 아직 v1), 옛 세션 형식 25줄 | 그대로 / 옛 파일은 지원하지 않는다 | |
| B5 | 키 소리 knob 14개 | 종류 7가지 × (소리, 음량). 사운드팩 형식이 같은 일을 한다. 약 150줄 | 그대로 / 음량 7개만 빼기 / `sound`·`sound_volume`·`sound_pack` 셋으로 | |
| B6 | 조율용 숫자 knob | `gesture.*` 13개는 인식기 기본값(`gesture/src/recognizer.rs`)의 손으로 맞춘 사본(약 130줄), `input_pad.*` 9개(55줄), 흩어진 17개(60줄). 모양 묶음마다의 knob 셋(`PER_LOOK`, 70줄) | 그대로 / 상수로 굳히기(손맛이 지금 값에 고정된다) | |
| B7 | 모양이 여러 벌인 화면 | 잠금 스타일 5개 626줄 + 사용자 스타일 450줄 + 바깥 클라이언트, 시스템 탭 4개 약 460줄, 빈 칸 그림 5개 258줄, 키보드 스킨 셰이더 약 400줄. 사용자 파일 종류 다섯(모양 묶음, 잠금 스타일, 키보드 모양, 키보드 스킨, 사운드팩)의 읽는 틀도 5벌(60~80줄) | 화면마다: 그대로 / 내장을 TOML로 / 수 줄이기 | |
| B8 | `pad-log` | 가장자리 스크롤 조사용 기록기가 스크롤 길(`finger_axis`) 안에 엮여 있다. 약 170줄 | 그대로 / 시험이 보는 요약(`trials`)만(약 90줄 준다) / 조율이 끝나면 없애기 | |
| B9 | Wi-Fi·블루투스 흐름 두 벌 | 컴포지터(`providers/control.rs`, 막는 zbus)와 설정 앱(`wifi.rs`·`bluetooth.rs`, 비동기)이 연결·페어링을 따로 한다. 150~200줄 | 그대로 / `subline-services`로 모으기 / 설정 앱은 control center에 없는 것만 | |
| B10 | IPC 표면 | `Screenshot`과 `Shot`이 거의 같다. `FocusWindow`·`ClipboardClear`는 `msg`만 보낸다. 이벤트 `WindowClosed`·`SwipeEnded`는 듣는 곳이 없다. 시험 훅의 막기(`caps.simulated`)가 다섯은 있고 열둘은 없다 | 합치고, 훅 막기를 `kind()` 한 곳으로 | |

B4: 이 기기(Surface Pro 9)의 `config.toml`이 은퇴한 키 4개(`touchpad.edge_continue_mm` 등)를 아직 갖고 있다. 표를 없애면 그 줄을 지우기 전까지 경고가 난다.

## 손대지 않는 것

- 작은 크레이트 합치기(`grid`를 `layout`으로 등): 줄어드는 것이 거의 없고 Smithay 없는 빠른 시험을 잃는다.
- 이미 단단한 곳: 출력 설정(IPC와 wlr-output-management가 `outputs_set` 하나), 클라이언트 캡처, 설정 파일 감시, `restart.rs`, `keyboard_focus.rs`, 설정 앱의 knob 줄과 D-Bus 배관, `Scroller`·`TouchTrack`·`LongPress`의 쓰임, 앱 메뉴(독과 홈이 `draw::Menu`), 설치 스크립트.
