# 제안: 햅틱 더하기, 하나의 스위치와 세기 (2026-11-22)

[← 뒤로 미룬 일](backlog.md)

주요 동작에 햅틱을 더하고, 모든 햅틱이 따르는 켜고 끄기 하나를 control center에 두고, 세기를 고를 수 있게 한다.
진동 장치가 있는 기기에서만 보이고 돈다. 코드 자리는 `a49b036e`의 것이다.

## 지금 (읽음, 기기는 관찰)

- **장치**: `haptics.rs`가 evdev force-feedback에 직접 쓴다(`EVIOCSFF`로 `FF_RUMBLE` 효과 둘을 올리고 `EV_FF`를 쓴다, `haptics.rs:9-14, 91-132`).
  `/sys/class/input/event*` 가운데 `device/name`에 `haptic`이 들어 있고 같은 시트인 것만 연다(`haptics.rs:48-74`; Y705의 aw86927 둘). udev 백엔드에서만 연다(`main.rs:184-186`).
  모터가 없으면 `play()`는 아무것도 하지 않는다. 바깥 도우미나 D-Bus는 없다.
- **무늬**: `Tick`(18 ms, 최대 세기, 상수 `haptics.rs:37`)과 `Key`(10 ms, `haptics.key_strength`). `Cue::Tap`은 무늬가 없다(이벤트만 낸다).
- **부르는 길**: 모두 `feedback.rs`의 `Cue` → `cue_felt`(`feedback.rs:109-139`)를 지난다. 마우스로 한 것은 울리지 않는다(`felt`). 부를 때마다 IPC 이벤트 `Feedback`도 낸다(시험이 이것을 본다).
- **지금 울리는 것**(`Tick`): 엣지 제스처의 단계, 스와이프·끌기가 확정점을 지날 때(`gesture.rs:292, 443, 454, 478`), 격자 끝에 막힌 이동(`moves.rs:362`), 타일 들기·놓기·자리 바뀜(`tiles.rs`),
  DnD 칸 바뀜, 오버뷰 칸 닫기 길게 누르기, dock, 홈 앱 메뉴, control center 길게 누르기, 잠금의 전원 메뉴, **틀린 비밀번호**(`lock/own.rs:410`), pip, 트레이.
  `Key`: 화상 키보드 키, 그 메뉴, 입력판.
- **설정**(`crates/config/src/knobs.rs`): `haptics.enabled`(제스처 틱, `:200`), `haptics.keys`(화상 키보드, `:201`), `haptics.key_strength`(`:268`). 둘은 따로다:
  `haptics.enabled`를 꺼도 키 진동은 남는다(`feedback.rs:92-99`). 절전이 `haptics.enabled`만 끈다(`config/src/settings.rs:94`). 틱의 세기는 설정이 없다.
  설정 앱의 햅틱 페이지는 모터가 없어도 보인다(`crates/settings/src/pages.rs:247-255`).
- **Surface Pro 9**(관찰): force-feedback을 가진 입력 장치가 하나도 없다(`/sys/class/input/event*/device/capabilities/ff`가 모두 0). 본체에 진동 모터가 없다.
  Slim Pen 2에는 햅틱이 있지만 BLE HID 출력 리포트로만 닿고, 기기 레포의 시제품 도구(`userspace/pen/pen-haptic`, root, hidraw)가 쓴다. 클릭은 되고 연속 파형은 약하다. subline은 이 길을 쓰지 않는다.

## 제안

### 1. 스위치 하나

- `haptics.enabled`를 **모든 햅틱의 스위치**로 바꾼다: `Cue::outs`에서 모든 `Out::Haptic`의 `on`에 `haptics.enabled`를 곱한다. `haptics.keys`는 그 아래의 "키만 끄기"로 남는다.
  지금 `haptics.enabled`를 꺼 둔 사람은 키 진동도 꺼지게 된다. 설명 글(`setting-haptics-enabled-about`)을 고친다. 제스처 틱만 끄는 설정이 따로 필요하면 `haptics.gestures`를 더한다 \[미결\].
- 모든 새 햅틱은 `Cue`로만 낸다(`haptics.play`를 직접 부르지 않는다). 그러면 스위치와 마우스 거르기와 IPC 이벤트를 저절로 따른다.
- **control center 타일** `haptics`(이름 "진동"): 누르면 `haptics.enabled`를 뒤집는다(설정에 쓴다. 다크 모드 타일과 같은 방식). 길게 누르면 세기 자세히(아래 슬라이더 둘).
  `there`는 새로 둘 `Haptics::has_motors()`: 모터가 없으면 타일이 숨는다(SP9에서는 보이지 않는다). 설정 앱의 햅틱 페이지도 같은 조건으로 숨기거나 "이 기기에는 진동 장치가 없어요"를 보인다.
  컴포지터가 IPC로 알려야 설정 앱이 안다: 상태에 `haptics: bool`을 더한다.

### 2. 세기

- `haptics.strength`(0~1, 기본 1.0): `Tick`의 세기. `set_key_strength`처럼 바뀌면 효과를 다시 올린다(`settings.rs:171` 옆). `haptics.key_strength`는 그대로.
- 무늬를 늘리면 세기는 무늬마다가 아니라 이 둘(틱 무리, 키 무리)만 둔다.

### 3. 더할 동작

새 무늬는 둘만 더한다: `Double`(틱 두 번, 40 ms 간격: 되돌릴 수 없는 일이 끝남)과 `Buzz`(약하게 60 ms: 거절·실패). 모두 `Cue`의 새 값이다.

| 동작 | 무늬 | 자리(넣을 곳) |
|---|---|---|
| 오버뷰에서 창 던져 닫기 확정 | `Tick` | 던지기가 문턱을 넘는 때 |
| 칸 닫기 실행(길게 누르기 끝) | `Double` | `overview.rs`의 `row_close_held` (지금 `Tick`) |
| 스크린샷 찍힘 | `Tick` | `screenshot.rs`가 파일을 남길 때 |
| 잠금 풀림 | `Double` | `lock_release` |
| 틀린 비밀번호 | `Buzz` | `lock/own.rs:410` (지금 `Tick`) |
| 거절된 제스처·동작(잠긴 동안의 셸 동작, 9개 넘는 격자) | `Buzz` | 거절하는 자리 |
| 밝기·음량이 끝(0, 최대)에 닿음 | `Tick` | 슬라이더와 키의 끝 |
| 화상 키보드 길게 눌러 뜬 대체 글자 판 | `Tick` | 판이 뜰 때 |
| 타일 경계 끌기가 기본 비율(½, ⅓)을 지남 | `Tick` | `tiles.rs`의 경계 끌기 |

알림 도착, 창 열림처럼 사람이 하지 않은 일에는 울리지 않는다.

### 4. 펜 (나중)

SP9처럼 본체에 모터가 없고 펜에 있는 기기를 위해 `haptics.rs`에 장치 종류를 하나 더 둘 수 있다: 펜 도우미에게 무늬 이름을 보내는 소켓.
연속 파형이 아직 되지 않고 도우미가 root로 돌므로 지금 하지 않는다 \[미결\]. 한다면 펜이 화면 가까이 있을 때 펜으로 한 동작에만 울린다.

## 시험

- 단위: `Cue::outs`가 `haptics.enabled`가 꺼지면 모든 햅틱의 `on`을 끈다, 새 무늬의 바이트.
- 통합(headless): 각 동작에서 `Feedback` 이벤트가 나오고, 스위치를 끄면 `on=false`, 모터가 없으면 타일이 없다.
- 기기(Y705): 손맛은 사람에게 묻는다([주인이 모아 볼 것](../owner-review.md)).

## 정할 것

- [ ] `haptics.enabled`를 전체 스위치로 바꾸는 것(키 진동도 함께 꺼짐)
- [ ] 더할 동작 목록과 무늬 둘
- [ ] 모터가 없는 기기에서 설정 페이지를 숨길지, 안내를 보일지
