# 포털 \[잠정\]

[← 설계 문서](../design.md)

(2026-10-15, [로드맵](roadmap.md#다음-할-일)의 7. 사람 결정: "xdpw 사용하고". 화면 공유와 스크린샷은 xdg-desktop-portal-wlr(xdpw) 0.8 이상이 하고 화면 고르기는 subline이 그린다. Inhibit과 GlobalShortcuts는 subline의 포털 백엔드가 한다. 아래에서 따로 적지 않은 것은 모두 \[잠정\]이고 [주인이 모아 볼 것](../owner-review.md)에 있다.)

샌드박스 앱과 브라우저는 화면 공유, 스크린샷, 잠 막기, 전역 단축키를 xdg-desktop-portal에 청한다. 포털은 데스크톱마다 고른 백엔드(`subline-portals.conf`)에 넘긴다.

| 인터페이스 | 백엔드 | 하는 것 |
| --- | --- | --- |
| Screenshot, ScreenCast | `wlr` (xdpw ≥ 0.8) | subline의 wlr-screencopy·ext-image-copy-capture로 디스플레이나 창 하나를 PipeWire 영상으로. 고르기는 subline이 그린다(아래) |
| Inhibit | `subline` | 앱의 막기가 [전원 상태](power.md)의 유휴 단계를 막는다 |
| GlobalShortcuts | `subline` | 앱이 묶은 키를 앱이 포커스가 없어도 듣는다 |
| Wallpaper, Settings | `subline` | 배경 그림, 어두운 모양·강조색(전과 같다) |
| 나머지(파일 고르기 등) | `gtk` | |

## 화면 공유 고르기

- xdpw의 `chooser_type=dmenu`, `chooser_cmd=subline msg choose-share --dmenu`다. 설정 파일은 `/etc/xdg/xdg-desktop-portal-wlr/subline`(`tools/session/install.sh`가 둔다)이고, 사람의 `~/.config/xdg-desktop-portal-wlr/subline`(또는 `config`)이 그 위에 선다. Debian의 xdpw는 0.7.1이라 창 공유가 없어 소스에서 짓는다(`tools/session/xdpw.sh`). NixOS의 nixpkgs xdpw는 충분히 새롭다(`nix/module.nix`).
- xdpw는 앱이 청한 종류(디스플레이, 창, 둘 다)의 목록을 줄마다(`Monitor: 이름 설명`, `Window: 제목 (식별자)`) 넘기고, `subline msg choose-share --dmenu`는 그 종류만 컴포지터에 청한 뒤 고른 줄을 그대로 돌려준다. 취소하면 아무것도 쓰지 않고 1로 끝나 xdpw가 공유를 거절한다. `--dmenu` 없이는 둘 다 보이고 `Monitor: 이름`·`Window: 식별자`를 쓴다(`chooser_type=simple`). 창의 식별자는 ext-foreign-toplevel-list의 것이다.
- 고르기는 셸이 그리는 판이다. 키보드가 있는 디스플레이(손에 든 디스플레이)의 아래에서 손가락을 따라오듯 스프링으로 올라온다. 위에 "화면 공유", 그 아래 디스플레이 묶음(디스플레이마다 지금 그림의 축소판과 이름)과 창 묶음(앱 아이콘과 제목)이 있다. 카드는 판의 너비만큼 줄을 채우고 다음 줄로 넘어간다. 판은 화면 높이를 넘지 않고, 넘치는 카드는 보이지 않는다. 뒤의 화면은 어두워진다.
- 카드를 누르면 고른 것이 되고 판이 내려간다. 판을 아래로 끌면 손가락을 따라 내려가고, 3분의 1 넘게 끌거나 아래로 던지면 취소, 아니면 스프링으로 돌아온다. 판 밖을 누르면 취소다. 키보드로는 ←·→·Tab이 고르고 Enter가 정하며 Esc가 취소다. 판이 떠 있는 동안 다른 키는 앱에 가지 않는다(단축키는 그대로다).
- 축소판은 판이 뜰 때 한 번, 판 없는 그 디스플레이의 프레임을 줄여 그린 것이다.
- 한 번에 하나다: 판이 떠 있는 동안 온 두 번째 요청은 거절된다(xdpw는 취소로 안다). 잠긴 동안은 거절하고, 판이 떠 있는 동안 잠그면 취소된다. `subline msg`가 끊기면(xdpw가 끝났을 때) 판은 내려간다. 기다리는 시간의 끝은 없다.
- 고른 뒤 무엇을 공유하는지는 보이지 않는다(공유 중 표시는 없다 \[미결\], 아래 [남은 것](#남은-것-미결)). 스크린샷 포털은 xdpw가 묻지 않고 찍는다(xdpw의 동작).

## Inhibit

- 앱이 `Inhibit`을 청하면 그 요청 객체(`org.freedesktop.impl.portal.Request`)가 살아 있는 동안 막는다. 포털이 요청을 닫거나(앱이 닫았거나 버스를 떠났을 때) 포털 자신이 버스를 떠나면 놓는다.
- 막기의 뜻은 플래그마다 다르다. `idle`(8)은 idle-inhibit 표면과 같다: 어둡게·끄기·끈 뒤 잠그기·유휴 잠을 막고, 잠긴 동안은 막지 않는다. ext-idle-notify의 일반 알림도 미룬다. `suspend`(4)는 유휴 잠만 막고 잠긴 동안에도 막는다. 전원 메뉴의 잠자기, 덮개, logind가 시키는 잠은 막지 않는다. `logout`(1)·`user-switch`(2)는 적어 두기만 한다(전원 메뉴의 로그아웃은 묻지 않는다). 그 막기를 어디에 쓸지는 \[미결\]이다.
- 막는 앱의 app id와 플래그는 `subline msg state`의 전원 상태(`inhibitors`)에 보인다.
- `CreateMonitor`의 세션은 `StateChanged`로 `screensaver-active`(잠겼는지)와 `session-state`(늘 1, 돌고 있음)를 듣는다. 잠그고 풀 때 보낸다. 끝내기 전에 묻기(query-end)는 하지 않고 `QueryEndResponse`는 받기만 한다.

## GlobalShortcuts

- `CreateSession`은 늘 받는다. 세션은 그 app id의 것이고, 포털이 세션을 닫거나 버스를 떠나면 끝난다.
- `BindShortcuts`는 묻지 않고 정한다. 단축키마다: 그 앱의 같은 id에 전에 묶은 키가 있으면 그것, 없으면 앱이 바란 키(`preferred_trigger`)가 비어 있을 때 그것이다. 비어 있다는 것은 subline의 바인딩(프리셋과 `[keys.bind]`), 다른 앱이 묶은 키, 시스템 키(VT 바꾸기, Ctrl+Alt+Backspace)가 아니라는 것이다. Ctrl·Alt·Mod 가운데 하나가 없는 키는 F1–F24만 받는다(글자를 빼앗지 않는다). 그 밖은 키 없이 적어 두고, 결과에는 키가 있는 것만 돌려준다. 확인하는 판은 없다(묶을 때 묻는 판을 둘지는 \[미결\]).
- 키는 XDG shortcuts 형식(`CTRL+SHIFT+a`, `LOGO+F1`)으로 읽고, `LOGO`는 Mod(`keys.mod`)다. 앱에 돌려주는 설명(`trigger_description`)은 subline의 조합 글(`Ctrl+Shift+A`)이다.
- 키 경로에서 앱 단축키는 subline의 바인딩, 창 바꾸기 줄, 화면 공유 고르기 다음이고 열린 패널·셸 입력칸·앱보다 먼저다. 잠긴 동안, 단축키를 막은 창(keyboard-shortcuts-inhibit)이 칸 화면에서 키보드를 가진 동안은 듣지 않는다. 누르면 `Activated`, 떼면 `Deactivated`를 그 app id의 살아 있는 세션 모두에 보내고 키는 앱에 가지 않는다. 살아 있는 세션이 없으면 키는 그대로 앱에 간다.
- 묶은 키는 app id마다 `$XDG_STATE_HOME/subline/shortcuts.json`에 남는다. 설정 앱의 단축키 페이지에 "앱 단축키"(앱, 설명, 키)가 있고 지울 수 있다. 지우면 살아 있는 세션은 `ShortcutsChanged`를 듣는다. 키를 새로 정하거나 바꾸는 곳은 없다 \[미결\].
- `ConfigureShortcuts`는 설정 앱의 단축키 페이지를 연다.
- 샌드박스 밖의 앱은 포털에 등록하지 않았으면 app id가 비어 있다(포털의 동작): 그런 앱들은 한 이름(빈 app id)을 나눠 쓴다.

## 구조

- 백엔드는 컴포지터 안의 `portal/` 스레드 하나가 세션 버스에 내놓는다(`org.freedesktop.impl.portal.desktop.subline`). 인터페이스마다 파일 하나(`wallpaper`, `settings`, `inhibit`, `shortcuts`)이고, 컴포지터와는 채널로 주고받는다: 포털 스레드가 받은 요청은 calloop 채널로 컴포지터에 가고, 답이 필요한 것(`BindShortcuts`)은 그 요청에 실린 답 채널로 돌아온다. 컴포지터가 보내는 것(설정의 바뀜, 단축키의 눌림, 잠금)은 포털 스레드의 보내기 채널로 신호가 된다.
- 고르기는 IPC 요청 `choose-share`다: 답은 사람이 고를 때 나간다. 판은 표면 표의 제 자리(`Chooser`)에 그린다.

## 남은 것 \[미결\]

(2026-10-15 사람 "이건 미결로 두고, 바로 작업할 항목은 아닌 거 같아." 미뤘다. 지금 동작은 위에 적은 대로다.)

- 앱 단축키를 묶을 때 묻는 판(GNOME처럼), 설정 앱에서 앱 단축키의 키를 새로 정하기.
- 화면 공유 중 표시(상단 바의 점 같은 것)와 거기서 멈추는 길.
- `logout`·`user-switch` 막기의 쓰임(전원 메뉴의 로그아웃이 막는 앱을 알려 줄지).
