# 원격 접속 \[잠정\]

[← 설계 문서](../design.md)

(2026-11-05 사람: "zwlr_virtual_pointer_manager_v1 같은, 원격접속을 위한 기능 지원도 추가해두려고 해." 계획만 있고 구현 전이다. 따로 적지 않은 것은 모두 \[잠정\]이고 정할 것은 [주인이 모아 볼 것](../owner-review.md) 62에 있다. [미결 질문](open-questions.md)의 "작은 프로토콜"에 있던 virtual-pointer를 여기로 옮겼다.)

다른 기계에서 subline 세션을 보고 움직인다. subline은 원격 서버를 갖지 않는다: 이미 있는 서버가 쓰는 Wayland 프로토콜을 내놓는다. 첫 대상은 [wayvnc](https://github.com/any1/wayvnc)(VNC, wlroots 컴포지터용)이다.

## wayvnc가 쓰는 것

| 프로토콜 | 지금 |
| --- | --- |
| `ext-image-copy-capture`, `zwlr_screencopy_manager_v1` | 있다([Wayland 프로토콜](protocols.md)) |
| `zwp_virtual_keyboard_manager_v1` | 있다. 단 키가 단축키를 지나지 않는다(아래) |
| `zwlr_virtual_pointer_manager_v1` | **없다. 더한다** (Smithay에 `wayland::virtual_pointer`가 있다) |
| `ext-data-control`, `zwlr_data_control` | 있다(클립보드 주고받기) |
| `zxdg_output_manager_v1`, `wlr-output-management` | 있다(디스플레이 고르기) |

## 가상 포인터

- 가상 포인터의 움직임, 버튼, 스크롤은 실제 마우스와 같은 입력 길(`process_input_event`)을 지난다. 그래서 셸 포인터(마우스가 셸을 손가락처럼 쓰는 것), 가장자리, 포인터 잠금·가두기가 실제 마우스와 같다.
- 절대 움직임은 클라이언트가 고른 디스플레이에, 고르지 않았으면 디스플레이 전체 배치에 맞춘다(Smithay가 넘기는 대로).
- 특권 전역이다: 샌드박스 클라이언트([Wayland 프로토콜](protocols.md)의 security-context)에는 보이지 않는다. virtual-keyboard와 같은 목록에 더한다.
- 터치는 없다(원격에서는 포인터와 키보드뿐이다). 터치 전용 동작은 키나 셸 포인터로 한다.

## 가상 키보드가 단축키를 지나게

지금 가상 키보드의 키는 포커스된 앱에 바로 간다: fcitx5가 조합하지 않은 키를 앱에 돌려주는 길이라, 단축키나 입력기를 다시 지나면 입력기가 그 키를 또 받는다. 그런데 원격으로 쓰는 사람에게는 `Mod+…` 단축키와 한글 입력이 필요하다.

- 입력기(input-method-v2를 가진 클라이언트)의 가상 키보드: 지금처럼 앱에 바로.
- 다른 클라이언트(wayvnc, wtype)의 가상 키보드: 실제 키보드와 같은 길(단축키, 셸의 키, 입력기). wtype의 키도 단축키가 된다.

## 보이는 것과 안전

- 가상 포인터나 화면 복사를 쓰는 원격 클라이언트가 붙어 있는 동안 스트립 오른쪽 묶음에 표시 하나(녹화의 빨간 점 자리 옆). 누르면 [control center](control-center.md)가 그 클라이언트를 보이고 끊기(그 클라이언트의 연결을 닫는다)를 준다. 화면 공유 중 표시([포털](portal.md)의 \[미결\])와 같은 자리를 쓸 수 있다.
- 켜고 끄는 설정은 두지 않는다: 특권 전역은 이미 세션 안의 샌드박스 밖 프로그램만 쓴다(화면 복사와 가상 키보드가 그렇듯). 인증과 암호화는 wayvnc의 것이다.
- 잠긴 세션에서는 원격 입력도 잠금 화면에 간다(실제 입력과 같다). 로그인 화면(greetd의 subline)은 다른 프로세스라 원격에서 닿지 않는다(로그인 전 원격은 다루지 않는다).

## 정할 것

- 원격 표시와 끊기를 둘지(지금: 둔다).
- 가상 키보드를 단축키에 지나게 하는 것(지금: 입력기의 것만 바로).
- wayvnc를 NixOS 모듈과 Debian 설치에 넣을지(지금: 넣지 않고 [설치](../install.md)에 적는다).
- 그 다음: RemoteDesktop 포털과 libei(RustDesk, KRdp 같은 포털을 쓰는 원격 앱). xdpw에 없으므로 subline의 포털 백엔드가 맡아야 한다 \[미결\].
- 화면 없이 원격으로만 쓰는 세션(가상 디스플레이) \[미결\].

## 구조

- `protocols/virtual_pointer.rs`: `VirtualPointerManagerState`(특권 필터), `VirtualPointerHandler`가 이벤트를 `process_input_event`로 넘긴다.
- `protocols/virtual_keyboard.rs`: 클라이언트가 입력기인지 보고 길을 나눈다.
- 시험(`tests/remote.rs`, headless): 시험 클라이언트가 가상 포인터로 움직이고 누르면 앱이 버튼을 받는지, 셸 포인터로 가장자리 판이 열리는지, 샌드박스 소켓에서는 전역이 안 보이는지, 다른 클라이언트의 가상 키보드 `Mod+…`가 동작이 되는지.
- 손으로: mn56에서 wayvnc를 띄우고 다른 기계의 VNC 뷰어로 붙는다.

## 단계(구현)

| 단계 | 할 것 | 완료 기준 |
| --- | --- | --- |
| 1 | 가상 포인터 전역과 입력 길 | headless 시험, wayvnc로 포인터가 움직인다 |
| 2 | 가상 키보드의 길 나누기 | wayvnc에서 단축키와 한글 입력 |
| 3 | 원격 표시와 끊기 | 표시가 붙고 떨어진다 |
