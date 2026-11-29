# 트레이

[← 설계 문서](../design.md)

(2026-10-15, [로드맵](roadmap.md#다음-할-일) 8. 사람 결정: "트레이는 패널 탭 안에 넣기", 낮은 우선순위, GNOME 서비스에 기대지 않는다.) 앱이 올리는 상태 아이콘(nm-applet, blueman, Discord·Slack 같은 Electron 앱, Telegram, KeePassXC, Syncthing 도구)을 위 가운데 패널의 탭 **트레이**에 모은다. 상단 바에 아이콘 줄을 두지 않는다. 상단 바 가운데는 지금 칸의 창을 보이는 자리다([상단 엣지](top-edge.md)). 아래 세부는 따로 적지 않으면 \[잠정\]이다.

## 버스

- subline이 세션 버스의 `org.kde.StatusNotifierWatcher`이고, 스스로 호스트로 등록한다(`org.kde.StatusNotifierHost-<pid>`). 알림 서버처럼 기기 세션에서만 하고, headless는 `--notifications`일 때(시험의 버스)만 한다. 로그인 화면에서는 하지 않는다.
- 다른 프로그램이 watcher 이름을 이미 가졌으면 비켜 서고 트레이는 비어 있다. 그 watcher가 바꿔치기를 허락했어도(zbus의 기본) 빼앗지 않는다: 이름은 아무도 갖지 않았을 때만 잡는다. 로그에 한 번 남긴다. 그 watcher의 호스트가 되어 읽는 것은 하지 않는다 \[잠정\].
- `panel.tray_tab`을 꺼도 watcher는 그대로다. 다른 바(waybar, DankMaterialShell)의 호스트도 subline의 watcher에 붙어 같은 항목을 본다.
- **등록**: `RegisterStatusNotifierItem(service)`의 `service`가
  - 버스 이름(잘 알려진 이름이나 고유 이름)이면 그 이름의 `/StatusNotifierItem`이다.
  - `/`로 시작하는 경로면(Ayatana·libappindicator가 이렇게 보낸다) 부른 쪽의 고유 이름과 그 경로다.
  - 같은 것을 다시 등록하면 하나로 친다. 항목의 열쇠는 `이름 + 경로`이고 `RegisteredStatusNotifierItems`도 그 글이다.
- 항목의 주인(고유 이름)이 버스를 떠나면(`NameOwnerChanged`) 그 항목을 뺀다. `StatusNotifierItemRegistered`·`Unregistered`를 알리고, `IsStatusNotifierHostRegistered`는 참, `ProtocolVersion`은 0이다. `RegisterStatusNotifierHost`는 받아 두고 `StatusNotifierHostRegistered`를 알린다.
- 읽기와 앱에 보내는 명령은 [데이터 제공 층](top-edge.md)의 트레이 스레드가 한다. 컴포지터 스레드는 D-Bus를 기다리지 않는다. 앱에 보내는 것(누르기, 휠, 메뉴 누르기)은 제 스레드에서 해서 느린 앱이 읽기를 붙잡지 않는다. 앱이 2초 안에 답하지 않으면 그 읽기는 버린다.
- XEmbed 트레이(옛 X11 앱의 `GtkStatusIcon`)는 다루지 않는다. snixembed 같은 바깥 다리를 띄우면 SNI 항목으로 보인다.

## 항목

- 읽는 속성: `Id`, `Title`, `Status`, `IconName`·`IconThemePath`·`IconPixmap`, `AttentionIconName`·`AttentionIconPixmap`, `ToolTip`(제목만), `ItemIsMenu`, `Menu`. 처음 등록될 때 모두 읽고, 그 항목의 `NewIcon`·`NewAttentionIcon`·`NewTitle`·`NewStatus`·`NewToolTip`이 올 때마다 다시 읽는다. 폴링하지 않는다.
- **상태**: `Passive`는 숨긴다. `Active`는 보통, `NeedsAttention`은 주의 아이콘(없으면 보통 아이콘)과 점이다.
- **아이콘**: 이름이 있으면 `IconThemePath` 아래(그 자리와 그 아래 hicolor 배치), 다음 셸의 테마(hicolor, Adwaita)의 status·apps·devices·panel 폴더에서 찾는다. 이름으로 찾지 못했거나 이름이 없으면 픽셀(`IconPixmap`, ARGB32 네트워크 바이트 순서)을 쓴다. 크기가 여럿이면 64 px 이상 가운데 가장 작은 것, 없으면 가장 큰 것이고, 128 px까지 줄여 둔다. 둘 다 없으면 이름의 첫 글자를 앱 색의 칸에 쓴다.
- **이름**: `Title`, 없으면 `ToolTip`의 제목, 없으면 `Id`.

## 트레이 탭

- 탭 패널의 마지막 탭이다: 알림 · 달력 · 시스템 · 미디어 · 트레이. 보이는 항목(`Passive`가 아닌 것)이 없어도 탭은 늘 있고, 그때는 가운데에 "트레이 아이콘이 없어요" 한 줄을 보인다 \[잠정\]. 탭이 생겼다 없어지며 다른 탭의 자리가 움직이지 않게 하려는 것이다. `panel.tray_tab`(기본 켜짐, 설정 앱 상단 패널 페이지의 "탭")으로 끈다.
- 내용은 네 열의 격자다. 칸마다 아이콘(40 px)과 그 아래 한 줄 이름이 있다. 차례는 등록한 차례다.
- **누르기**: `ItemIsMenu`가 참이고 메뉴가 있으면 메뉴를 연다. 아니면 `Activate(x, y)`를 보내고(누른 자리의 화면 좌표) 패널이 들어간다. 앱이 제 창을 띄우기 때문이다.
- **길게 누르기**: control center 타일처럼 0.5초 동안 칸이 왼쪽부터 차오르고, 다 차면 진동과 함께 메뉴가 들어온다. 메뉴가 없는 항목은 `ContextMenu(x, y)`를 보내고 패널이 들어간다.
- **휠**: 칸 위의 휠은 `Scroll(delta, "vertical")`(옆 휠은 `"horizontal"`)이다. `delta`는 휠의 logical px를 반올림한 것이다 \[잠정\].
- 세로 끌기는 다른 탭처럼 패널을 올리고 내린다.

## 메뉴

- `com.canonical.dbusmenu`로 읽는다. 열 때 `AboutToShow(0)`, `GetLayout(0, -1, [])`. 하위 메뉴를 열 때 `AboutToShow(id)`를 보내고 참이 오면 다시 읽는다. 열려 있는 동안 `LayoutUpdated`·`ItemsPropertiesUpdated`가 오면 다시 읽는다.
- 줄: `label`(밑줄 `_`은 떼고 `__`는 `_`), `enabled`(거짓이면 흐리고 눌러도 아무 일 없다), `visible`(거짓이면 뺀다), `type`이 `separator`면 가는 선, `toggle-type`이 `checkmark`나 `radio`면 `toggle-state`대로 왼쪽에 체크나 점, `icon-name`이 있으면 작은 아이콘, `children-display`가 `submenu`면 줄 끝에 ›. `icon-data`, 단축키 표시는 그리지 않는다 \[잠정\].
- 메뉴는 탭 안의 하위 화면이다. control center의 자세히처럼 오른쪽에서 미끄러져 들어오고, 패널의 높이는 격자와 메뉴의 높이 사이를 오간다. 머리줄은 "‹ 항목 이름"이고, 하위 메뉴는 한 단계 더 들어온다(머리줄은 그 줄의 이름).
- 돌아가기: 머리줄을 누르거나, 오른쪽으로 끌거나(손가락을 1:1로 따라오고, 3분의 1 넘게 끌었거나 던지면 한 단계 돌아가고 아니면 스프링으로 제자리), Esc.
- 메뉴가 화면보다 길면 판 안에서 스크롤된다: 손가락을 따르고, 끝에서 조금 늘어나고, 놓으면 미끄러진다(알림 목록과 같다).
- 줄을 누르면 `Event(id, "clicked", 0, 시각)`을 보내고 패널이 들어간다 \[잠정\]. 데스크톱의 메뉴가 누르면 닫히는 것과 같다. 하위 메뉴의 `opened`·`closed` 이벤트는 보내지 않는다.
- 패널이 들어가거나 다른 탭으로 가면 메뉴는 닫히고 다음에는 격자다(들어가는 동안은 메뉴가 그대로 보인다). 메뉴의 항목이 사라지면 메뉴도 닫힌다. 보고 있던 하위 메뉴가 다시 읽은 배치에 없으면 있는 곳까지 돌아간다. 메뉴는 한 번에 하나만 읽는다: 두 디스플레이에서 서로 다른 항목의 메뉴를 열면 나중 것만 줄이 보인다 \[잠정\].

## 상단 바

- 어느 항목이 `NeedsAttention`이면 상단 바 가운데 묶음 끝(알림 개수 옆)에 작은 호박색 점이 생긴다 \[잠정\]. 점을 누르면 패널이 트레이 탭으로 열린다. 알림 개수처럼 패널이 나오는 만큼 흐려지되 자리는 지킨다.

## 남은 것 \[미결\]

(2026-10-15 사람 "일단 이것도 미결로 생략." 미뤘다.)

- XEmbed 트레이(옛 `GtkStatusIcon` 앱): 세션이 snixembed 같은 다리를 띄울지.
- 툴팁 본문, 겹친 아이콘(`OverlayIconName`·`OverlayIconPixmap`), 메뉴 줄의 그림 데이터(`icon-data`).
- 메뉴 여럿을 한 번에(두 디스플레이에서 다른 항목의 메뉴).
