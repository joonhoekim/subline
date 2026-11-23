# 데스크톱으로 가져오기 — NixOS에서 하이프랜드 자리를 맡으려면

[← 뒤로 미룬 일](backlog.md) · [로드맵](../design/roadmap.md)

subline은 태블릿을 위해 만들었지만 끝에 가서는 사람의 데스크톱(NixOS, `nixos-config` 레포)에서 하이프랜드를 대체하는 것이 목표라서,
그 자리가 요구하는 것과 빠진 것의 거리를 2026-10-13에 재 뒀다. 그때 적은 격차는 모두 메웠다: layer-shell, 화면 셰이더, input-method-v2,
screencopy, session-lock, xdg-decoration과 작은 프로토콜들([프로토콜](../design/protocols.md)), 키보드 포커스가 바뀌면 포인터 포커스를 다시 계산하기([입력](../design/input.md)),
NixOS 패키지와 모듈([다른 기기에 설치](../install.md)), 배포판을 가정하지 않기([디스플레이·성능](../design/display.md)의 세션 환경). 데스크톱을 언제 주 세션으로 쓸지는 \[미결\]이다(2026-10-15 사람 "전부 미결로 생략한다.").
여기에는 남은 것과 바깥 셸을 띄워 본 기록만 둔다.

## 남은 것

- **nixos-config 쪽 세션**: 그 레포의 `modules/nixos/subline/`이 이 레포의 모듈을 가져오고 하이프랜드 모듈과 같은 틀로 나머지를 둔다 \[잠정\]. uwsm으로 띄우면 하이프랜드와 같은 `wayland-wm@subline….service` 이름이 생겨 DMS 유닛의 `wantedBy`에 더하면 셸이 같이 뜬다(target이 아니라 service에 거는 까닭은 하이프랜드 모듈 주석, ordering cycle). 설정은 니리·하이프랜드처럼 `$HOME`에 시드하고(`rice_sync`), 레포로 되받는 것은 `apps/rice/save`에 한 줄 더한다.
- **워크스페이스를 바깥 셸에**: ext-workspace(디스플레이·격자·칸을 group·workspace 두 층에 어떻게 놓을지가 먼저다, \[미결\]의 작은 프로토콜, [미결 질문](../design/open-questions.md))나, 셸 설정이 `subline msg events`를 읽는 길.
- 바깥 셸의 판 뒤 블러(`ext-background-effect-v1`, [프로토콜](../design/protocols.md)).

## DMS를 띄워 본 것 (2026-10-22)

사람이 "다른 그래픽 셸들로 꾸며볼 수 있을지" 궁금해서 mn56의 살아 있는 subline 세션(6da83ed)에
DMS 1.6.1(quickshell 0.3.1)을 `dms run`으로 띄우고, `shell.top_bar = false`(핫리로드)로 상단 바를 잠깐 껐다.
사람의 감상: "dock의 위치 계산이 타일링에 안들어간 것 정도만 빼면 (이건 auto hide를 켜면 되고) 그냥 지금 바로 실사용해도 문제가 없어보여",
"subline의 graphic shell의 경쟁력이 생각보다 매우 높다.. DMS도 더 꾸밀 수 있는 물건이지만, subline의 디자인이 더 좋은데".

| 무엇 | 본 것 |
| --- | --- |
| 바 | 상단 바를 켠 채면 상단 바 밑에 매달리고, 끄면 맨 위로 올라가며 창이 그만큼 비켜 선다 |
| 독 | 늘 떠 있고 창 자리에서 빠지지 않는다. DMS 독이 배타 영역을 청하지 않는 것으로 보이나 확인하지 않았다. DMS의 자동 숨기기로 피한다 |
| 컴포지터 알아보기 | `Unrecognized Wayland socket owner: subline-6da83ed` → `No compositor detected`. Hyprland·i3/sway IPC가 없어 워크스페이스 위젯이 숨는다 |
| 블러 | DMS의 블러는 screencopy가 아니라 `ext-background-effect-v1`을 찾는다. 없어서 꺼진다 |
| 알림 | subline이 이름을 갖고 있어 DMS는 등록하지 못하고, 놓이면 다시 시도한다(`notifications.server = false`) |
| 감마 | gamma-control을 잡는다. mn56의 모니터는 LUT가 있어 subline의 야간 조명과 둘 다 켜면 겹친다 |
| 디스플레이, 클립보드, 트레이 | output-management, data-control, subline의 SNI watcher로 붙는다 |
| polkit | mate-polkit이 이미 있어 DMS의 에이전트는 물러난다 |
| 오버뷰의 배경 | 빈 칸의 `frosted`는 subline의 배경 그림(`background.image`)을 흐린 것인데, 칸 사이로는 DMS의 background 층(다른 그림, 카메라를 따르지 않음)이 보인다. 사람: "타일들 사이로 다른 이미지를 보는 형상이 재밌었어". layer 배경이 있으면 subline의 그림을 쓰지 않는다는 규칙([프로토콜](../design/protocols.md))이 빈 칸의 모양에는 닿지 않는다 |

둘이 같은 것을 맡는 곳은 하나만 켠다: 야간 조명, 유휴와 잠금(DMS의 idle-notify와 subline의 전원 정책, 이을 때는 `lock.command`), 알림.
워크스페이스를 보이려면 ext-workspace(디스플레이·격자·칸을 group·workspace 두 층에 어떻게 놓을지가 먼저다, \[미결\]의 작은 프로토콜)나,
셸 설정이 `subline msg events`를 읽는 길이 있다.

셸을 컴포지터 밖으로 빼는 것도 함께 따져 봤다. 창 픽셀을 다루는 것(홈, 오버뷰, 리본, PiP, 회전)과 손가락을 1:1로 따르는 것은
프로세스 경계를 넘으면 한 프레임 늦고 창 텍스처를 볼 수 없어 컴포지터에 남아야 하고, 설정 앱도 컴포지터·셸과 함께 묶여 있다.
사람: "DMS 붙여보는 건 좋은데, 이걸 위해 다른 걸 포기할 생각까지는 없어". 그래서 셸은 안에 두고, 바깥 셸은 지금의 layer-shell과 셸 구성으로 열어 둔 문이면 충분하다 \[잠정\].
바깥 셸에서 가져올 만한 것: 벽지에서 뽑은 색으로 GTK·Qt·터미널을 함께 맞추기(matugen), 플러그인, 날씨.
