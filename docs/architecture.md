# 코드 구조

[← 설계 문서](design.md)

설계 문서가 "무엇을 하는가"라면 이 문서는 "코드가 어떻게 나뉘어 있는가"다. 처음 읽는 사람과 에이전트가 어디를 열어야 하는지 알게 하는 지도이고, 2026-10-13의 코드 점검에서 찾은 구조 문제와 고칠 순서를 함께 적는다. 고칠 순서는 \[잠정\]이다.

## 크레이트

```mermaid
graph LR
  compositor["subline<br/>(compositor, 20k줄)"]
  settings["subline-settings<br/>(GTK4 설정 앱, 8.7k줄)"]
  config["subline-config<br/>설정 표·displays.toml·배치 계산"]
  ipc["subline-ipc<br/>요청·응답·이벤트, 클라이언트"]
  gesture["subline-gesture<br/>터치 인식기, 스프링"]
  osk["subline-osk-layout<br/>OSK 배열·히트"]
  hangul["subline-hangul<br/>두벌식 오토마타"]
  voice["subline-voice<br/>TTS (따로 진행 중)"]
  compositor --> config & ipc & gesture & osk & hangul
  settings --> config & ipc
```

Smithay에 기대지 않는 크레이트(config, ipc, gesture, osk-layout, hangul)는 백엔드 없이 시험한다. 컴포지터 안에도 순수한 코드가 꽤 있다(EDID 읽기, `Rotation`, `.desktop` 읽기, 디스플레이 목표 계산). 이것들은 순수 크레이트로 옮길 후보다(아래 1단계).

## 컴포지터의 층

컴포지터의 거의 모든 코드는 하나의 상태 `Subline`(`state.rs`)에 `impl Subline`을 파일마다 나눠 붙인 모양이다. 파일은 모듈이지만 상태는 하나라서, 실제 경계는 "어느 필드를 읽고 쓰는가"다. 아래 층은 그 기준으로 그렸다.

```mermaid
graph TB
  subgraph 백엔드
    udev[udev.rs<br/>DRM·libinput·핫플러그]
    headless[headless.rs]
    winit[winit.rs]
  end
  subgraph 입력
    input[input.rs<br/>키·포인터·터치 정규화]
    gesture[gesture.rs<br/>인식기 출력 → 셸 동작, 차지 순서]
    action[action.rs<br/>바인딩 → 동작]
  end
  subgraph 모델
    ribbon["ribbon.rs·bsp.rs<br/>배치 모델(순수)"]
    screens[screens.rs<br/>디스플레이·격자 소유·Desk 바꿔 끼우기]
    outputs[outputs.rs<br/>머리·목표·displays.toml]
    session[session.rs<br/>배치 저장·복원]
    settingsrs[settings.rs<br/>config.toml 감시·적용]
  end
  subgraph 배치
    state[state.rs<br/>relayout·layout_here]
  end
  subgraph 셸 화면
    shell["shell.rs<br/>보기 상태(홈·리본·오버뷰)"]
    home[home.rs] & overview[overview.rs] & dock[dock.rs] & strip[strip.rs]
    notify[notify.rs] & cc[control_center.rs] & osk[osk.rs] & tiles[tiles.rs] & empty[empty.rs] & greeter[greeter.rs]
  end
  subgraph 그리기
    render[render.rs<br/>장면 조립·Camera]
    text[text.rs<br/>Paint 캐시]
    icons[icons.rs]
    turn[turn.rs]
  end
  subgraph 바깥
    ipcrs[ipc.rs·msg.rs]
    om[output_management.rs]
    system[system.rs<br/>D-Bus 스레드]
  end
  udev & headless & winit --> input --> gesture --> shell
  input --> action --> shell
  udev & headless --> outputs --> screens
  gesture --> home & overview & dock & strip & notify & cc & osk & tiles & empty
  shell --> state
  screens --> state
  state --> ribbon
  render --> home & overview & dock & strip & notify & cc & osk & tiles & empty
  udev & headless & winit --> render
  ipcrs --> action & outputs
  om --> outputs
  system --> cc
```

### 상태 모델

```mermaid
classDiagram
  class Subline {
    ribbon : 지금 디스플레이가 보이는 격자, grids에서 꺼내 둔 것
    grids : Vec~Ribbon~ — 번호마다, 꺼낸 자리는 빈 것
    grid : 꺼낸 격자 번호
    camera, overview, tiles, dock, strip, empty ... : 지금 디스플레이의 셸
    home, osk, notes, cc, icons, paint ... : 전역 셸
    recognizer, drag, edge, shell_touch ... : 입력
    settings, session, outputs
  }
  class Screens {
    list : Vec~Screen~
    owned : 격자마다 속한 디스플레이와 원래 디스플레이 EDID
    remembered : 디스플레이마다 마지막에 보이던 격자
    mirrors : Vec~Mirror~
  }
  class Screen {
    output
    desk : Option~Box~Desk~~ — 지금 디스플레이만 None
  }
  class Desk {
    지금이 아닌 디스플레이의 셸 상태
    — Subline 필드 17개를 같은 이름으로 한 벌 더
  }
  Subline --> Screens
  Screens --> Screen
  Screen --> Desk
```

- **지금 디스플레이**: 다룰 디스플레이의 셸 상태는 `Subline`의 필드에 직접 있고, 나머지 디스플레이의 것은 `Screen.desk`에 넣어 둔다. `with_screen(i, f)`가 둘을 바꿔 끼우고(`swap_desk`) 일을 마친 뒤 되돌린다. 셸 코드가 디스플레이 하나만 아는 모양으로 남는 대신, 같은 필드 목록이 네 곳(구조체, 초기화, `Desk::new`, `swap_desk`)에 있어 손으로 맞춰야 한다.
- **꺼낸 격자**: 지금 디스플레이가 보이는 격자는 `grids[grid]`에서 `ribbon`으로 꺼내 두고, 그 자리는 빈 격자다. `grids`를 직접 훑는 코드는 빈 격자를 본다(`all_windows`가 두 번 세지 않는 것이 이 덕이다).

### 드러나지 않은 규칙

코드 어디에도 적혀 있지 않지만 깨지면 안 되는 것들이다. 리팩터링에서 타입으로 옮기는 것이 목표다.

1. 디스플레이가 있으면 `desk == None`인 `Screen`은 정확히 하나다.
2. `with_screen` 밖에서는 지금 디스플레이가 키보드 디스플레이다. 새 창은 `self.ribbon`, 곧 지금 디스플레이로 간다.
3. 두 디스플레이가 한 격자를 보이지 않는다(`grids_settle`이 먼저 모두 비켜 세운다).
4. 모든 격자가 같은 방식(`workspaces.mode`)이라 세션 코드는 지금 격자의 `self.ribbon.kept()`·`grid()`를 모든 격자의 것으로 쓴다.
5. 격자 방식에서 `Workspace.columns`는 `tiles`에서 나온다. `tiles`를 바꾸면 `sync()`를 불러야 한다.
6. `Ribbon.cell`, `Subline.cells`·`grid_cells`·`settled`는 같은 디스플레이를 다시 배치한 뒤에만 맞다. 오버뷰와 타일 코드가 이것을 읽는다.
7. 입력 상태 가운데 `tiles.touch`는 디스플레이마다, `drag`·`edge`·`shell_touch`·`shell.top_zone`은 전역이다. 입력이 먼저 `focus_display`를 부르기 때문에 맞는다.
8. `Shell`, `Home`, `Highlight`는 일부 필드만 디스플레이마다다(`highlight.told/tell`은 바꿔 끼운 뒤 다시 되돌린다).

### 흐름

```mermaid
sequenceDiagram
  participant B as 백엔드
  participant I as input.rs
  participant R as Recognizer
  participant G as gesture.rs handle_outputs
  participant S as 셸 화면
  participant L as relayout
  B->>I: InputEvent
  I->>I: 키: 바인딩·Esc·검색·필드·한글
  I->>R: 터치 (0..1로 정규화, 회전 적용)
  R->>G: Output(Forward / SwipeBegin / Edge…)
  G->>S: Forward는 차지 순서: 배너→패널→OSK→독→타일→셸→앱
  S->>L: 상태가 바뀌면 relayout
```

- **설정**: `config.toml`을 1초마다 봐서 `Settings::parse` → `settings_apply`가 인식기·키·장치·배율·격자 크기·셸을 한꺼번에 고친다. 쓰기는 `settings_set` → 임시 파일 → 이름 바꾸기.
- **디스플레이**: udev 변경 → `scan`(커넥터 차이) → `head_added/removed/modes_changed` → `outputs_plugged` → 목표 계산 → `outputs_apply`(끄기 → 켜기 → 모드 → 배율·회전·자리) → `add_screen`/`add_mirror` → `relayout`. IPC `output-set`과 wlr-output-management도 같은 길이다.
- **IPC**: 유닉스 소켓의 JSON 줄. `handle_request`가 `perform`·`outputs_set`·`screenshot`·시험 훅으로 나눈다. 이벤트는 모든 구독자에게 동기로 쓴다.

## 설정 앱

```mermaid
graph TB
  main[main.rs] --> window[window.rs<br/>사이드바·검색·페이지]
  window --> pages[pages.rs<br/>페이지 표 PAGES·Extra]
  pages -->|Extra::None| knobs[knobs.rs<br/>설정 하나 → 줄]
  pages -->|Extra::*| custom[페이지 모듈<br/>display·workspaces·keys·gestures·about·apps…]
  pages -->|Extra::*| system[시스템 페이지<br/>wifi·bluetooth·sound·power·datetime·locale·users]
  knobs & custom --> file[file.rs<br/>config.toml 큐·감시]
  system --> bus[bus.rs<br/>zbus 동적 프록시·watch]
  custom --> ipcs[subline-ipc<br/>Version·Bindings·Outputs]
  file --> config[subline-config]
```

## 용어 \[잠정\]

같은 낱말이 둘 이상의 뜻으로 쓰이는 것이 코드를 읽기 어렵게 하는 가장 큰 이유다. 리팩터링에서 이름을 이 표로 맞춘다.

| 뜻 | 쓸 이름 | 지금 섞여 쓰이는 것 |
| --- | --- | --- |
| 화면 하나(모니터, 패널) | **Display** (`displays.rs`) | `Screen`, screen/display/output/head/desk |
| 백엔드가 아는 커넥터 설명 | **Head** | (그대로) |
| Smithay의 출력 | `Output` (smithay 타입에만) | |
| 디스플레이 하나의 셸 상태 | **Desk** | `Desk`와 `Subline`의 흩어진 필드 |
| 번호 붙은 격자(1~9) | **Grid** | `grids: Vec<Ribbon>`, `blank_ribbon`, `Ribbon::grid()` |
| 격자 안의 배치 모델 | **Layout** (지금의 `Ribbon`) | ribbon(타입이자 `View::Ribbon`) |
| 격자 방식의 칸 / 리본 방식의 워크스페이스 | **Cell** / **Workspace** | 서로 섞임 |
| 셸의 보기 상태(홈·리본·오버뷰) | **View** | `view()`는 사각형, `shell.view`는 상태 |
| 디스플레이의 보이는 사각형 | **Viewport** | `view()` |
| 주 디스플레이 | **main** | primary/main 섞임 |

## 찾은 문제

### 바로 고칠 것 (기능 결함)

- `power.rs`: 페이지가 보일 때 `bus::watch` 셋이 동시에 `refresh()`를 돌리고 `filling` 표시를 `.await` 너머로 들고 있어, 채우는 중에 전원 모드 스위치가 신호를 내 암호가 필요한 `ActiveProfile` 설정을 보낼 수 있다.
- 설정 앱 단축키 페이지의 동작 목록(`keys::ACTIONS`)에 `screenshot`이 없다. 그 바인딩이 "모르는 동작"으로 보이고 고를 수 없다. 동작 목록이 세 곳(`keys::ACTIONS`, `GESTURE_ACTIONS`, `ipc::Action`)에 따로 있다.
- `window.toplevel().unwrap()`(`dock.rs:1018`, `overview.rs:298, 410`): X11 창(xwayland-satellite)은 Wayland 창이라 괜찮을 가능성이 크지만 확인이 필요하다.
- **여러 기기**: 주 디스플레이의 물리 크기를 `gesture::Config::default().screen_mm = (189.5, 118.4)`(Y705 패널)로 고정해 쓴다. 다른 기기에서는 mm 기준 제스처 문턱이 모두 틀린다. udev는 실제 크기를 읽고 있다.
- IPC 이벤트 쓰기가 느린 구독자마다 최대 100 ms 컴포지터를 멈출 수 있다.

### 구조 문제 요약

- **컴포지터 핵심**: `screens.rs`(992줄)가 일곱 가지 일(디스플레이 목록, Desk 바꿔 끼우기, 격자 소유와 수명, 창 옮기기, 좌표 변환, 출력별 그리기, IPC 스냅숏)을 한다. `layout_here`(112줄)가 인식기 설정, 스크롤, OSK 밀기, 칸 계산, configure, 대화상자, 강조를 한꺼번에 한다. `self.ribbon` 직접 접근이 약 140곳이다.
- **백엔드**: 공통 추상화는 켜기·끄기·모드의 3메서드 trait 하나이고, 능력은 `Subline`의 플래그 아홉 개(`headless`, `libinput`, `cursor.drawn`, `rotation.can_animate`…)로 흩어져 있다. 스크린샷 경로를 `rotation.can_animate`로 고른다. 프레임 끝 처리, 출력 만들기, 그리기 계측이 세 백엔드에 따로 있다.
- **셸 화면**: 같은 것을 화면마다 다시 짰다. 고무줄 끝(6곳, 한계값이 제각각), 던지기 놓기(5곳), 축 잠그기(7곳, notify는 자기 `Axis`), 길게 누르기 타이머(5곳, `LONG_PRESS`가 다섯 번 정의되고 하나는 420 ms), 아이콘이 없을 때 첫 글자(5가지), 배지·알약(5곳), 시계·날짜 머리(3곳), 색 상수(`WHITE` 10번, 강조 파랑 6번). `.element(...).map(ShellElement::Memory)`가 약 80번. 레이아웃은 캐시 없이 그리기·히트·틱·터치마다 다시 계산한다(`dock_layout` 호출 14곳).
- **파일이 섞음**: `notify.rs`(D-Bus 서버, 그림 디코딩, 모델, 레이아웃, 그리기, 터치), `control_center.rs`(스크린샷, 설정 앱 열기, 효과음), `strip.rs`(패널 그릇과 sysfs 읽기), `overview.rs`(홈과 빈 칸의 터치), `home.rs`(굽기 일반 코드), `gesture.rs`(틱 묶기, 진동, `Rotation`).
- **설정과 파일**: 설정 파일 경로, 임시 파일 쓰기, 1초 감시가 컴포지터·설정 앱·`outputs.rs`에 두세 번씩 있다. `settings.rs`에 libinput 장치 설정이 있다.
- **설정 앱**: 페이지 함수의 모양이 네 가지이고 페이지가 `pages::find("…").expect`로 자기를 다시 찾는다. `knobs::row`(197줄)가 네 종류마다 같은 쓰기·되돌리기·듣기 코드를 되풀이한다. 시스템 페이지 여섯이 같은 뼈대("버스 없음" 자리, watch 클로저, 주기 새로 읽기)를 복사했다. 설치된 앱 고르기가 pinned와 autostart에 거의 그대로 두 번 있다.

## 목표 구조 \[잠정\]

```mermaid
graph TB
  subgraph core["핵심 (상태와 규칙)"]
    displays["displays/<br/>Display 목록·거울·좌표·터치/OSK 디스플레이"]
    grids["grids.rs<br/>Grids: 번호·소유·수명·꺼내기"]
    desk["desk.rs<br/>Desk: 디스플레이 하나의 셸 상태 (한 구조체)"]
    layoutp["layout_pass.rs<br/>relayout을 단계 함수로"]
    winidx["windows.rs<br/>표면→창, 창→격자 색인"]
  end
  subgraph backend["백엔드"]
    caps["BackendCaps"]
    frame["frame_done·make_output 공통"]
    udevs["udev/ (세션·커넥터·그리기)"]
  end
  subgraph kit["셸 키트"]
    theme["theme.rs 색·글꼴·시간 상수"]
    painter["draw.rs Painter·표시 목록"]
    motionk["motion.rs Scroller·Reveal"]
    touchk["touch.rs TouchTrack·LongPress"]
    surfaces["surfaces.rs 차지·틱·그리기 순서 표"]
  end
  subgraph shellmods["셸 화면 (키트 위에서)"]
    s1[home·empty] & s2[overview] & s3[dock] & s4[strip·panel] & s5["notify/ (server·model·view·touch)"] & s6[osk] & s7[control_center]
  end
  pure["순수 크레이트로: EDID·Rotation·desktop·디스플레이 목표 계산·파일 경로·원자적 쓰기·감시"]
  backend --> core
  shellmods --> kit
  shellmods --> core
  core --> pure
```

## 순서 \[잠정\]

단계마다 headless 통합 시험(`crates/compositor/tests`)과 단위 시험이 그대로 지나가야 한다. 동작은 바꾸지 않는다(0단계만 결함 수정).

| 단계 | 내용 | 위험 |
| --- | --- | --- |
| 0 | 결함: power 새로 읽기 겹침, `screenshot` 동작, 동작 표 하나로(양방향 시험), 주 디스플레이 mm를 실제 크기로, `toplevel().unwrap()` 확인 | 낮음~중간 (mm는 기기의 제스처 느낌이 바뀔 수 있다) |
| 1 | 순수 코드 옮기기와 중복 지우기: `theme.rs`, 시계·날짜·굽기·`app_color`를 제자리로, EDID·`Rotation`·desktop를 순수 크레이트로, 경로·원자적 쓰기·파일 감시를 config에, `heads_info`·변환 함수·`parent_of` 하나로, `ColumnWidth` serde로 `session::Width` 없애기, 입력 장치 설정을 `input`으로, 강조색 동기화를 `accent.rs`로 | 낮음 |
| 2 | 핵심 개념: `Grids`(꺼내기는 그대로, 접근을 API로), `Desk` 한 구조체(바꿔 끼우기를 `mem::swap` 하나로, 전역 부분은 먼저 빼기), `screens.rs`를 displays·coords·grid_moves·snapshot으로, `layout_here`를 단계 함수로 | 중간 |
| 3 | 백엔드: `BackendCaps`, 공통 `frame_done`·`make_output`, winit도 `outputs::Backend`, 디스플레이 목표 계산을 순수 함수로 | 중간 |
| 4 | 셸 키트: `Painter`, `Scroller`·`Reveal`, `TouchTrack`·`LongPress`, 화면 순서 표, 패널 그릇을 `panel.rs`로, notify·osk·control_center 나누기 | 중간 (그리기 순서와 손맛 값은 매개변수로 그대로 두고 나중에 맞춘다) |
| 5 | 설정 앱: `widgets.rs`·IPC 도우미·앱 고르기 하나로, `SystemPage` 도우미, 페이지 표에 빌더 함수, `knobs` 나누기, 모델/뷰 나누기 | 낮음~중간 |
| 6 | 이름 맞추기(위 용어 표), 프레임 레이아웃 캐시(perf로 확인) | 낮음 / 중간~높음 |
