# 포털

[← 설계](../design.md)

샌드박스 앱과 브라우저는 화면 공유, 스크린샷, 잠 막기, 전역 단축키를 xdg-desktop-portal에 요청한다. 포털은 데스크톱마다 고른 백엔드(`subline-portals.conf`)에 넘긴다. 이 문서는 어느 백엔드가 무엇을 맡는지와 subline이 맡은 것의 동작을 다룬다.

| 인터페이스 | 백엔드 | 하는 것 |
| --- | --- | --- |
| Screenshot, ScreenCast | xdg-desktop-portal-wlr(xdpw) 0.8 이상 | subline의 화면 복사([Wayland 프로토콜](protocols.md))로 디스플레이나 창 하나를 PipeWire 영상으로. 무엇을 공유할지는 subline이 그리는 고르기 판이 정한다 |
| Inhibit | subline | 앱의 막기가 [전원](power.md)의 유휴 단계를 막는다 |
| GlobalShortcuts | subline | 앱이 묶은 키를 앱이 포커스가 없어도 듣는다 |
| Wallpaper, Settings | subline | 배경 그림, 어두운 모양과 강조색 |
| 나머지(파일 고르기 등) | gtk | |

화면 공유를 xdpw에 맡기는 것은 PipeWire 영상 경로를 새로 구현하지 않기 위해서다. 창 하나의 공유에는 xdpw 0.8의 ext-image-copy-capture가 필요하다.

## 화면 공유 고르기

**연결 방법**

- xdpw의 고르기 명령이 `subline msg choose-share --dmenu`다. xdpw는 앱이 요청한 종류(디스플레이, 창, 둘 다)의 목록을 줄마다 넘기고, 명령은 그 종류만 컴포지터에 요청한 뒤 고른 줄을 그대로 돌려준다.
- 취소하면 아무것도 쓰지 않고 1로 끝나 xdpw가 공유를 거절한다.
- 설정 파일은 설치가 둔다([설치](../install.md)). 사용자의 xdpw 설정이 그보다 우선한다.

**판**

- 키보드가 있는 디스플레이의 아래에서 스프링으로 올라온다. 뒤의 화면은 어두워진다.
- 위에 "화면 공유", 그 아래 디스플레이 묶음(지금 그림의 축소판과 이름)과 창 묶음(앱 아이콘과 제목)이 있다. 축소판은 판이 뜰 때 한 번, 판 없는 그 디스플레이의 프레임을 줄여 그린다.
- 카드는 판의 너비만큼 줄을 채우고 다음 줄로 넘어간다. 판은 화면 높이를 넘지 않는다.

**고르기와 취소**

- 카드를 누르면 고른 것이 되고 판이 내려간다.
- 판을 아래로 끌면 손가락을 따라 내려가고, 3분의 1 넘게 끌거나 아래로 던지면 취소, 아니면 돌아온다. 판 밖을 누르면 취소다.
- 키보드는 ←·→·Tab이 고르고 Enter가 정하며 Esc가 취소다. 판이 떠 있는 동안 다른 키는 앱에 가지 않는다(단축키는 그대로다).

**한 번에 하나**

- 판이 떠 있는 동안 온 두 번째 요청은 거절된다.
- 잠긴 동안은 거절하고, 판이 떠 있는 동안 잠그면 취소된다.
- 고르기 명령이 끊기면(xdpw가 끝나면) 판은 내려간다. 기다리는 시간의 끝은 없다.

**고른 뒤**

- 공유 중 표시는 없다. 정하지 않았다([미결 질문](open-questions.md)).
- 스크린샷 포털은 xdpw가 묻지 않고 찍는다.

## Settings

- 앱이 어두운 모양을 원하는지(`appearance.dark`), 강조색, 대비를 `org.freedesktop.appearance`로 답하고, 바뀌면 `SettingChanged`를 보낸다. GNOME 서비스에 기대지 않기 위해 subline이 맡는다.
- 그 밖의 설정 이름공간은 gtk 백엔드가 답한다.
- GSettings만 읽는 앱을 위해 `appearance.sync_apps`가 켜져 있으면 GSettings의 같은 값과 GTK 3 테마(Adwaita일 때만 Adwaita-dark)도 맞춘다.
- 셸 자체의 색은 이 값과 상관없이 모양 묶음이 정한다([모양 묶음](looks.md)).

## Inhibit

- 요청 객체가 살아 있는 동안 막는다. 포털이 요청을 닫거나(앱이 닫았거나 버스를 떠났을 때) 포털이 버스를 떠나면 놓는다.

| 플래그 | 막는 것 |
| --- | --- |
| `idle` | idle-inhibit 표면과 같다: 어둡게, 끄기, 끈 뒤 잠그기, 유휴 잠. 잠긴 동안은 막지 않는다. 유휴 알림(ext-idle-notify)의 일반 알림도 미룬다 |
| `suspend` | 유휴 잠만, 잠긴 동안에도. 전원 메뉴의 잠자기, 덮개, logind가 시키는 잠은 막지 않는다 |
| `logout`, `user-switch` | 적어 두기만 한다. 어디에 쓸지는 정하지 않았다([미결 질문](open-questions.md)) |

- 막는 앱의 app id와 플래그는 `subline msg state`의 전원 상태에 보인다.
- `CreateMonitor`의 세션은 잠그고 풀 때 `StateChanged`(잠겼는지, 세션 상태는 늘 "돌고 있음")를 듣는다. 끝내기 전에 묻기(query-end)는 하지 않는다.

## GlobalShortcuts

**묶기**

- `CreateSession`은 늘 받는다. 세션은 그 app id의 것이고, 포털이 세션을 닫거나 버스를 떠나면 끝난다.
- `BindShortcuts`는 묻지 않고 정한다. 단축키마다, 그 앱의 같은 id에 전에 묶은 키가 있으면 그것, 없으면 앱이 요청한 키가 비어 있을 때 그것이다.
- 비어 있다는 것은 subline의 단축키, 다른 앱이 묶은 키, 시스템 키(VT 바꾸기, Ctrl+Alt+Backspace)가 아니라는 것이다.
- Ctrl·Alt·Mod 가운데 하나가 없는 키는 F1–F24만 받는다. 앱이 글자를 빼앗지 않게 하기 위해서다.
- 그 밖은 키 없이 적어 두고, 결과에는 키가 있는 것만 돌려준다. 묶을 때 묻는 판은 없다. 둘지는 정하지 않았다([미결 질문](open-questions.md)).
- 키는 XDG shortcuts 형식(`CTRL+SHIFT+a`, `LOGO+F1`)으로 읽고, `LOGO`는 Mod다.

**누르기**

- 키 경로에서 앱 단축키는 subline의 단축키, 창 바꾸기, 화면 공유 고르기 다음이고 열린 패널, 셸 입력칸, 앱보다 먼저다.
- 잠긴 동안, 단축키를 막은 창이 칸 화면에서 키보드를 가진 동안은 듣지 않는다.
- 누르면 `Activated`, 떼면 `Deactivated`를 그 app id의 살아 있는 세션 모두에 보내고, 키는 앱에 가지 않는다. 살아 있는 세션이 없으면 키는 그대로 앱에 간다.

**기억과 고치기**

- 묶은 키는 app id마다 `$XDG_STATE_HOME/subline/shortcuts.json`에 남는다.
- 설정 앱에서 앱 단축키를 보고 지울 수 있다. 지우면 살아 있는 세션은 `ShortcutsChanged`를 듣는다. 키를 새로 정하거나 바꾸는 곳은 없다. 정하지 않았다([미결 질문](open-questions.md)).
- `ConfigureShortcuts`는 설정 앱의 단축키 페이지를 연다.
- 샌드박스 밖의 앱은 포털에 등록하지 않았으면 app id가 비어 있다(포털의 동작). 그런 앱들은 빈 app id 하나를 나눠 쓴다.
