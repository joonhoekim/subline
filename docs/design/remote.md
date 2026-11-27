# 원격 접속 \[잠정\]

[← 설계 문서](../design.md)

(2026-11-05 사람: "zwlr_virtual_pointer_manager_v1 같은, 원격접속을 위한 기능 지원도 추가해두려고 해." 같은 날 "다른 브랜치 만들어서, 컬러피커와 원격접속 처리하자." [미결 질문](open-questions.md)의 "작은 프로토콜"에 있던 virtual-pointer를 여기로 옮겼다. 따로 적지 않은 것은 모두 \[잠정\]이고, 그 다음에 할 것은 사람이 미뤘다([미결 질문](open-questions.md)).)

다른 기계에서 subline 세션을 보고 움직인다. subline은 원격 서버를 갖지 않는다: 이미 있는 서버가 쓰는 Wayland 프로토콜을 내놓는다. 첫 대상은 [wayvnc](https://github.com/any1/wayvnc)(VNC, wlroots 컴포지터용)이다. 깔고 띄우는 것은 사람의 몫이다([설치](../install.md#어디서든-같은-것)).

## wayvnc가 쓰는 것

| 프로토콜 | |
| --- | --- |
| `ext-image-copy-capture`, `zwlr_screencopy_manager_v1` | 화면([Wayland 프로토콜](protocols.md)) |
| `zwlr_virtual_pointer_manager_v1` | 포인터. 2026-11-05에 더했다 |
| `zwp_virtual_keyboard_manager_v1` | 키보드. 같은 날 단축키를 지나게 했다(아래) |
| `ext-data-control`, `zwlr_data_control` | 클립보드 주고받기 |
| `zxdg_output_manager_v1`, `wlr-output-management` | 디스플레이 고르기 |

모두 특권 전역이다: 샌드박스 클라이언트([Wayland 프로토콜](protocols.md)의 security-context)에는 보이지 않는다.

## 가상 포인터

- 움직임, 버튼, 스크롤은 마우스와 같은 입력 길(`process_input_event`)을 지난다. 그래서 셸 포인터(마우스가 셸을 손가락처럼 쓰는 것), 상단 바 누르기, 포인터 잠금·가두기, 화면을 깨우는 것이 마우스와 같다.
- 절대 움직임은 클라이언트가 고른 디스플레이에 맞추고(wayvnc는 디스플레이를 고른다), 고르지 않았으면 배치된 디스플레이 전체(설정의 자리와 크기)에 맞춘다.
- 터치는 없다(원격에서는 포인터와 키보드뿐이다). 터치 전용 동작은 키나 셸 포인터로 한다.

## 가상 키보드가 단축키를 지나게

입력기(fcitx5)는 조합하지 않은 키를 가상 키보드로 앱에 돌려준다. 그 키가 단축키와 입력기를 다시 지나면 입력기가 또 받으므로 앱에 바로 보낸다. 원격으로 쓰는 사람에게는 `Mod+…` 단축키와 한글 입력이 필요하다. 그래서 만든 클라이언트로 나눈다:

- 입력기(input-method-v2를 가진 클라이언트)의 가상 키보드: 앱에 바로.
- 다른 클라이언트(wayvnc, wtype)의 가상 키보드: 물리 키보드와 같은 길(단축키, 피커·캡처 모드 같은 셸의 키, 입력기). wtype의 키도 단축키가 된다.

## 보이는 것과 안전

- 가상 포인터가 있는 동안 상단 바 오른쪽 묶음의 표시(녹화의 빨간 점 다음, 노란 모니터와 포인터). 그 클라이언트가 포인터를 놓거나 끊기면 사라진다.
- 켜고 끄는 설정은 두지 않는다: 특권 전역은 이미 세션 안의 샌드박스 밖 프로그램만 쓴다(화면 복사와 가상 키보드가 그렇듯). 인증과 암호화는 wayvnc의 것이다.
- 잠긴 세션에서는 원격 입력도 잠금 화면에 간다(실제 입력과 같다). 로그인 화면(greetd의 subline)은 다른 프로세스라 원격에서 닿지 않는다(로그인 전 원격은 다루지 않는다).

## 남은 것

- 표시를 눌러 control center에서 그 클라이언트를 보고 끊기 \[미결\]: 미룬 것 가운데 첫 후보다. 화면 공유 중 표시([포털](portal.md)의 \[미결\])와 같은 자리를 쓸 수 있다.
- 키보드만 쓰는 원격(가상 키보드만 있는 클라이언트)은 표시하지 않는다.
- RemoteDesktop 포털과 libei(RustDesk, KRdp 같은 포털을 쓰는 원격 앱). xdpw에 없으므로 subline의 포털 백엔드가 맡아야 한다 \[미결\].
- 화면 없이 원격으로만 쓰는 세션(가상 디스플레이) \[미결\].
- `wlr-output-power-management`: wayvnc가 꺼진 화면을 켜는 데 쓴다. 지금은 화면이 꺼져 있으면 원격에 새 프레임이 가지 않는다(화면 복사가 꺼진 화면에서는 실패한다).

## 구조

- `protocols/virtual_pointer.rs`: 전역(특권), 이벤트를 `process_input_event`로 넘기고 장치를 `Subline.protocols.remote_pointers`에 둔다. 절대 움직임의 자리는 `input/pointer.rs`의 `output_position`이 장치의 디스플레이로 정한다.
- `protocols/virtual_keyboard.rs`: 장치를 만든 클라이언트가 입력기의 것인지 보고 길을 나눈다.
- 상단 바의 표시: `status.rs`의 `Glyph::Remote`, IPC 상태의 `status`에 `remote`.
- 시험(`tests/remote.rs`, headless, 시험 클라이언트는 `tests/common/remote.rs`): 포인터가 움직이고 창을 누르는지, 고른 디스플레이와 배치 전체, 표시가 붙고 떨어지는지, 그 키보드의 `Mod+Shift+C`가 피커를 여는지와 글자가 앱에 가는지. 샌드박스에서 안 보이는 것은 `tests/protocols.rs`.
- 2026-11-05 headless subline에 wayvnc 0.10.1을 붙여 보았다: 화면은 ext-image-copy-capture로 오고(gvnccapture), 누르기와 키(vncdotool)가 셸에 간다. wayvnc는 `wlr-output-power-management`가 없다고 경고하지만("Failed to acquire power state control") 캡처는 된다.
- 손으로: mn56에서 wayvnc를 띄우고 다른 기계의 VNC 뷰어로 붙는다.
