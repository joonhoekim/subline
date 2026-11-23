# 제안: 움직임 줄이기와 끄기

[← 뒤로 미룬 일](backlog.md)

주인의 물음("모든 애니메이션을 비활성화하는 기능이 있니?")에서 나왔다. 지금은 줄이기(`appearance.reduce_motion`)만 있다. 셸의 움직임이 어디서 나오는지 코드에서 훑고, 줄이기와 끄기를 함께 두는 안을 적는다.

## 지금

### 움직임 줄이기 (`appearance.reduce_motion`, 기본 끔)

`access_apply`(`crates/compositor/src/access.rs`)가 `subline_motion::set_pace(3.0)`을 한다. 그 밖에는 다음과 같다.

| 무엇 | 어떻게 | 자리 |
| --- | --- | --- |
| 스프링과 이즈 | ω × 빠르기, 이즈 길이 ÷ 빠르기: 3배 빨리 끝난다 | `subline_motion`의 `Motion::shift_by`, `release_damped`, `Ease::at` |
| 놓았을 때 넘쳤다 돌아오기 | 감쇠비 1(넘지 않는다) | `subline_motion::damping` |
| 정해진 길이의 것 | 경과 시간 × 빠르기 | 회전(`turn.rs`), OSD 흐려지기(`osd.rs`), 화상 키보드 누름 흔적(`osk/draw.rs`), 잠금·로그인의 흔들기(`unlock.rs`, `greeter.rs`) |
| 크기가 변하며 나타나기 | 줄이기 동안은 크기 그대로, 흐려지기만 | 창 나타나기·사라지기(`window_fades.rs`), 스위처(`switcher.rs`), OSD 내려오기(`osd.rs`), 격자 옮기기의 기울기·튕김·지도(`moves.rs`), 디스플레이 깊이(`displays.rs`) |
| 화면 셰이더 | 시간을 멈춘다(`still`) | `shader.rs` |
| 앱 | `appearance.sync_apps`면 gsettings `enable-animations = false` | `access.rs` |
| 절전 | `power.saver_motion`이면 절전 동안 줄이기 | `config::SAVER` |

셸의 거의 모든 움직임(카메라의 줌과 홈, 칸 옮기기, 메뉴, 패널, 독, 홈 그리드, 리본)은 `subline_motion`의 `Motion`·`Slide`·`Reveal`을 지나므로 빠르기 한 곳이 닿는다.

### 빠르기가 닿지 않는 것

| 무엇 | 자리 | 성격 |
| --- | --- | --- |
| 창 크기가 바뀔 때 옛 그림을 흐리기(80 ms) | `window_fades.rs` `Resize::faded` | 꾸밈 |
| 화면 색 바뀜(야간 조명, 흑백, 반전) | `color.fade`(기본 3초) | 사람이 정하는 길이 |
| 화상 키보드 셰이더의 시간 | `osk/mod.rs`의 `run`·`since` | 꾸밈(스킨이 움직이게 둔 것) |
| 길게 누르기의 차오르는 고리 | `touch.rs` | 기다림을 알리는 것 |
| 불러오는 중의 돌기(control center) | `control_center/view.rs` | 기다림을 알리는 것 |
| 재생 위치 | `panel/media.rs`, `providers/media.rs` | 내용 |

## 제안

### M1. 세 단계를 한 설정으로

`appearance.motion`(가칭, choice): `full`(기본) / `reduced` / `off`. 설정 앱 접근성의 움직임 묶음에 한 줄이다.

- `reduced`는 지금의 줄이기와 같다.
- 옛 `appearance.reduce_motion = true`는 `reduced`로 읽는다(경고 없이). 설정 앱이 이 줄을 고치면 새 키로 쓰고 옛 키를 지운다.
- 절전의 `power.saver_motion`은 "적어도 `reduced`"다. `off`인 사람에게는 그대로 `off`다.

### M2. 끄기(`off`)가 하는 것

**스스로 움직이는 것은 그 자리로 바로 간다.** `subline_motion`에 빠르기 대신 모드(`Pace::Full | Reduced | Off`)를 두고, `Off`에서는:

- `Motion::shift_by`(겨냥, 옮기기, 이즈)는 움직임 없이 목표에 선다(`Still`). 첫 프레임부터 끝의 모습이고 `is_moving()`은 거짓이다. 다 왔을 때 하는 일(쉬면 하는 정리)은 다음 tick에서 그대로 일어난다.
- `Ease::at`은 늘 (1, 0)이다.
- `reduced()`는 참이다. 그래서 줄이기가 크기 변화를 없앤 곳(위 표)은 그대로 따른다.
- 정해진 길이의 것은 길이 0이다. 회전은 캡처 없이 바로 새 방향이다. OSD와 키 누름 흔적은 바로 나타나고 바로 사라진다(보이는 시간은 그대로). 흔들기는 하지 않는다.
- 빠르기가 닿지 않던 꾸밈도 끈다. 창 크기 흐리기는 하지 않고, 화상 키보드 셰이더는 시간을 멈춘다(화면 셰이더처럼).
- 앱에는 줄이기와 같이 `enable-animations = false`다.

**손을 따르는 것은 그대로다.** 끄는 동안 움직이는 것(끌기, 스크롤, 세 손가락 끌기, 하단 엣지)은 손가락의 자리이므로 애니메이션이 아니다. 손을 놓은 뒤의 것은 아래 Q1이다.

**기다림과 내용은 그대로다.** 길게 누르기 고리, 불러오는 중 돌기, 재생 위치는 일이 진행됨을 알리므로 끄지 않는다.

### M3. 화면 색의 바뀜

`color.fade`는 사람이 정하는 길이이고 애니메이션이라기보다 눈을 위한 것(야간 조명이 서서히 켜지기)이라 끄기와 따로 둔다 \[제안\]. 끄기를 켤 때 설정 앱이 "화면 색 바뀜 길이도 0으로" 묻지는 않는다.

## 정한 것 (주인)

- Q1: 추천대로. 던진 스크롤은 미끄러지고, 열기·닫기는 바로 그 자리로.
- Q2: 한 키(`appearance.motion`).
- Q3: 절전이 끄기까지 가게 하지 않는다("과잉 기능"). 절전은 적어도 줄이기, 끄기는 끄기 그대로.

했다. [화면 색](../design/color.md)의 움직임 끄기.

## 정할 것 (물었던 것)

- Q1. 손을 놓은 뒤: 던진 스크롤의 미끄러짐(홈 그리드, 독, 목록)과 열기·닫기로 끌다 놓은 것(하단 엣지로 홈 반쯤, 세 손가락으로 칸 반쯤)이 끄기에서 어떻게 되나.
  - (a) 던진 스크롤의 미끄러짐은 남기고(손의 힘이 남은 것), 열기·닫기는 바로 그 자리로 \[제안\]. iOS의 "동작 줄이기"도 스크롤의 관성은 남긴다.
  - (b) 둘 다 바로 그 자리로: 스크롤은 손을 떼는 곳에서 선다.
- Q2. 이름: `appearance.motion`(full/reduced/off) 하나로 합칠지, 지금 키를 두고 `appearance.animations = false`를 더할지. 둘이 함께 켜졌을 때의 뜻을 정하지 않아도 되는 하나 \[제안\].
- Q3. 절전이 `off`까지 갈 수 있게 할지(`power.saver_motion`을 choice로).

## 확인

- `subline_motion`의 단위 시험: `Off`에서 겨냥한 값이 바로 목표이고 움직이지 않는다, 던진 것은(Q1 (a)면) 미끄러진다.
- headless 시험: `off`에서 오버뷰·홈을 열고 닫을 때 다음 프레임의 `state`가 이미 끝의 줌과 보기다(`displays[].zoom`), 회전이 바로 끝난다, 창이 바로 나타난다.
- 모든 headless 시험을 `off`로 한 번 돌려(`wait_still`이 바로 돌아오는 것 말고) 쉬면 하는 일을 기다리던 곳이 깨지지 않는지 본다.

## 고칠 문서

[화면 색](../design/color.md)의 글자·커서 크기와 움직임 줄이기 표, [rift-grid](../design/rift-grid.md)의 움직임 줄이기 줄, [전원](../design/power.md)의 절전, [설정 앱의 접근성 페이지](../design/ipc.md).
