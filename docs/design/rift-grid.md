# rift-grid와 함께 자라기

[← 설계 문서](../design.md)

rift-grid(`~/git/rift-grid`, 갈래 `grid`)는 주인이 macOS에서 쓰는 창 관리자 rift의 포크로, subline의 격자·칸·오버뷰를 흡수해 macOS 위에서 같은 방식으로 일하게 한 것이다. 두 쪽은 서로의 것을 가져가며 함께 자란다(2026-10-16 사람: "~/git/rift-grid/ 경로를 확인해줘. 이 경로는 맥에서 subline 개념을 흡수해서 만든 rift 포크야. 여기서 프리뷰 애니메이션 같은 개념들이 있을거야. 이건 subline으로 가져와서 설정으로 쓸 수 있게 두고 싶어. (기본값을 활성) 그 외에, 더 가져올 만한 부분이 있으면 같이 작업해도 좋아. 공진화하는 과정이야.").

이 문서는 2026-10-16의 rift-grid(`a6828ba`까지)와 subline(`riftsync` 갈래)을 맞대 본 것이다. rift-grid 쪽 파일은 그 레포의 `src/` 아래 경로다. subline 쪽은 `crates/compositor/src/` 아래 경로이고 따로 적지 않는다. 에이전트는 rift-grid를 읽기만 한다: 고치거나 짓지 않는다. 아래 "rift-grid가 가져갈 만한 것"은 주인이 Mac으로 가져갈지 정한다.

## 이미 둘 다 있는 것

rift-grid의 많은 것이 subline에서 왔다. 같은 생각이 두 플랫폼에서 어떻게 다른지 적는다.

| 기능 | rift-grid | subline | 다른 점 |
| --- | --- | --- | --- |
| 격자와 칸, 방향으로 이동 | `layout_engine/engine/grid.rs`, `model/virtual_workspace/grid.rs`, 위상은 `common/grid_nav.rs`(subline-grid의 사본) | `crates/layout`, `crates/grid`, `grids.rs` | rift-grid는 3×3 고정, 디스플레이마다 격자 1~9(81 워크스페이스). subline은 홀수 줄·칸, 격자마다 크기(`size_N`), 격자는 디스플레이에 속하고 오버뷰에서 넘긴다([여러 디스플레이](multi-display.md)) |
| 칸 사이 이동이 미끄러진다 | `ui/grid_motion.rs`의 `Pan`(화면 캡처를 겹친 창에 놓고 240 ms 이징) | `state.rs`의 `layout_here`가 `Desk.motion`을 스프링으로 민다 | subline은 늘 살아 있는 창을 그리며, 세 손가락이면 손가락을 1:1로 따르고 놓으면 속도를 잇는다. 대각선도 두 축이 함께 간다. rift-grid는 macOS가 창을 옮기는 동안 캡처로 가린다(화면 기록 권한이 없거나 오버뷰 중이면 바로 바뀐다) |
| 오버뷰 두 단계, Esc로 한 단계씩, 포커스 따라가기 `reveal` | `ui/mission_control/grid.rs`(`grid_fit`, `grid_follow`, `step_back`) | `overview.rs`(`overview.fit`, `overview.follow`, `overview.whole_follow`, `overview.esc`) | 같은 규칙이다. subline은 줌을 손가락으로 끌고, 한눈에 보기도 따라가는지를 따로 고른다 |
| 칸 사이 간격과 그 안의 이름 줄 | `ui/mission_control/grid.rs`(`gap_px`, `labels_fit`) | `overview.rs`(`overview.gap`, `tile_label`) | 같다 |
| 실시간 미리보기 | `live_preview_interval_ms`(기본 0, 캡처를 다시 찍는다) | 늘 살아 있다(창 표면을 그대로 줄여 그린다) | subline에는 할 일이 없다 |
| 오버뷰의 포커스 표시 | 시스템이 포커스한 창(뜬 창 포함)을 테두리로 | 리본과 같은 선을 줌과 함께(`focus.rs`) | subline은 셸이 포커스를 정하므로 둘이 어긋날 일이 없다 |
| 격자 단추, "+", 단추에 타일 놓기 | `ui/mission_control/grid.rs`의 `GridButton`, `send_window_to_grid` | `overview.rs`의 `grid_rows`, `tiles.rs`의 `tile_target` | subline이 먼저다. subline은 단추를 끌어 다른 디스플레이 줄에 놓아 격자를 넘긴다 |
| 직전 창으로 | `focus_recent_window`(Alt+Tab, 줄 없이 곧바로) | `cycle-windows`(Alt+Tab, `switcher.rs`): 누른 채면 창 줄, 바로 떼면 곧바로 직전 창 | 같은 MRU다. subline은 줄로 더 먼 창도 고른다 |
| 격자 지도 | 메뉴 막대의 3×3 지도(`ui/menu_bar/grid_map.rs`, `grid_maps = "all"`) | 스트립 왼쪽(`strip.rs`, `strip.grid_map = "all"`) | 같다. rift-grid는 그 메뉴에 격자마다 창 수와 키를 적는다 |
| 포커스 선이 미끄러진다 | `ui/borders.rs`(`animation_ms`, 이징) | `focus.rs`의 `Highlight`(스프링, 다른 창 위로 지나간다) | rift-grid는 빛(glow)과 포커스 없는 창의 테두리 색이 있다(아래) |
| 설정 앱의 격자 페이지 | `ui/settings/grid_pages.rs` | `crates/settings`(워크스페이스·오버뷰·모양 페이지) | |
| 실기기 검사 | `tools/live-check`(15초, macOS 업데이트 전후 비교) | `tools/device-check.sh`, `tools/drm-check.sh` | subline은 결과를 보고서와 스크린샷으로 남기고 업데이트 전후 비교는 하지 않는다(아래) |

## rift-grid에 있고 subline에 없던 것

| 기능 | rift-grid | subline에서 | 결정 |
| --- | --- | --- | --- |
| **이동 지도**: 움직인 뒤 잠깐 격자의 작은 지도와 번호를 화면에 보이고, 밝은 칸이 떠난 칸에서 온 칸으로 미끄러진다 | `ui/grid_motion.rs`의 `Hud`, `actor/reactor/grid_motion.rs`, `[settings.ui.grid_motion] hud`, `hud_ms`(700) | 없었다. 스트립에 작은 격자가 늘 있지만 작고 칸이 뛴다. 오버뷰 밖에서 칸이 움직이는 동안 워크스페이스 목록이 나타난다(그 거리를 따라) | 가져왔다: `moves.map`, `moves.map_ms` (아래 [이동 지도](#이동-지도)) |
| **격자를 바꿀 때 겹쳐 보이기**: 다른 격자로 가면 미끄러지지 않고, 다음 격자가 살짝 작은 데서 앞으로 나오며(앞 번호면 큰 데서 물러나며) 겹쳐진다 | `ui/grid_motion.rs`의 `Step::Grid`(불투명도와 0.94·1.06 배율) | 바로 바뀌었다(`displays.rs`의 `take_grid`가 움직임을 멈춘다) | 가져왔다: `moves.grid_fade` (아래 [격자 바꾸기](#격자-바꾸기)) |
| **데려가는 창은 제자리에**: 창을 데리고 칸 끝을 넘으면 칸들이 그 창 밑으로 미끄러지고 창은 화면에 머물다 새 자리로 간다 | `Carried`(`grid_move`) | 창이 새 칸과 함께 옆에서 들어왔다 | 가져왔다: `moves.carry` (아래 [데려가는 창](#데려가는-창)) |
| 포커스 선의 굵기와 둥글기 | `common/config/borders.rs`의 `width`, `radius` | 3 px, 반지름 10 px로 박혀 있었다(\[잠정\]) | 가져왔다: `focus.border_width`, `focus.border_radius`([창 관리](ribbon.md)의 포커스 표시) |
| 포커스 선의 빛(glow) | `borders.rs`의 아홉 조각 그림, `glow`, `glow_radius` | 없다 | 제안만: 그리기를 새로 하는 일이고(빛은 타일 밖으로 번져 이웃 창을 덮는다) 손맛을 봐야 한다. [주인이 모아 볼 것](../owner-review.md) |
| 포커스 없는 창의 테두리 색 | `inactive_color` | 없다(포커스된 것만, 창 하나면 아무것도) | 제안만: 원칙 1(콘텐츠 우선 크롬)과 부딪친다. 그 대신 `focus.dim`이 있다 |
| 칸만 넘기는 키(타일을 건너뛰고 옆 칸) | `grid_cell`(Alt+Cmd+IJKL) | 키는 타일을 먼저 지나고 칸 끝에서 넘는다. 세 손가락이 칸 하나씩이다 | 제안만: 묶을 빈 조합이 프리셋마다 다르다 |
| 앱 규칙으로 격자 정하기 | 앱 규칙의 `grid = N` | 창 규칙은 화면 속 화면(`[pip] rules`)뿐이다 | 제안만: 창 규칙 전체는 \[미결\]이 아닌 새 기능이라 주인이 정한다 |
| 시험 결과의 기준선 | `tools/test-baseline`(시험마다 결과를 남기고 업데이트 뒤 바뀐 것만 보인다) | 시험은 늘 모두 통과해야 하고, 기기 검사는 그때의 보고서다 | 제안만: 시험 커널과 `/opt/mesa-y705`를 바꾸기 전후에 `tools/device-check.sh`의 결과를 비교하는 데 쓸 만하다 |
| 메뉴 막대 메뉴의 격자 목록(창 수, 키) | `ui/menu_bar/grid_map.rs` | 스트립에 메뉴가 없다. 오버뷰의 격자 단추가 같은 일을 한다(창이 있으면 점) | 하지 않는다 |
| 겹친 창 밑의 테두리 가리기, 대역 네 개 | `borders.rs`, FORK.md의 macOS 사실 | subline은 테두리를 창과 함께 그린다 | macOS 사정이다 |
| 슬라이더의 햅틱 | `ui/settings/schema.rs`(트랙패드 햅틱, 업스트림) | 설정 앱(GTK)에는 없다. 셸의 경계 끌기에는 1/6마다 틱이 있다 | 제안만 |

## rift-grid가 가져갈 만한 것

subline에 있고 rift-grid에 없는 것이다. 주인이 Mac에 가져갈지 정한다. macOS에서 할 수 있는지는 보지 않았다.

| 기능 | subline | 메모 |
| --- | --- | --- |
| 칸 사이 이동이 손가락을 따르고 스프링으로 간다 | `layout_here`, `gesture.rs`, `subline-motion` | rift-grid의 이동은 240 ms 이징이다. 트랙패드 세 손가락 넘기기를 1:1로 따르게 하면 캡처 위에서도 같은 손맛이 된다 |
| 움직임 줄이기 | `appearance.reduce_motion`(스프링 ×3, `subline_motion::set_pace`) | macOS의 "동작 줄이기"를 따를 수 있다. 이동 지도·미끄러짐에 걸면 된다 |
| 움직이는 동안 나타나는 워크스페이스 목록 | `overview.rs`의 `workspace_move_alpha` | 이동 지도와 겹치는 일이라 목록(`overview.list`)을 기본으로 껐다 |
| 칸 가득 키우기 | `maximize-tile`(Mod+F), `tiles_maximize` | |
| 칸 안 경계 끌기, 1/6로 스프링 | `tiles.rs`의 `seam_at`, 경계 띠 | 마우스로 경계를 끌기 |
| 타일 들어 옮기기, 화면 가장자리에서 옆 칸으로 | `tiles.rs`(`tiles_lift`, 가장자리 8 mm) | rift-grid는 오버뷰에서 단추에 놓기만 있다 |
| 격자마다 크기, 홀수 줄·칸, 가운데 맞추기 | `size_N`, `subline-grid`의 `centred`·`cell_from` | rift-grid는 3×3 고정(문서에 "나중에 열 수 있다") |
| 격자가 디스플레이에 속하고 오버뷰에서 넘기기 | `displays.rs`의 `give_grid`, 오버뷰 단추 끌기 | rift-grid `docs/grids.md`의 "나중 단계"와 같은 모델이다 |
| 워크스페이스·칸 이름 | `workspaces.names`, `names_N` | 오버뷰 목록에 보인다 |
| 오버뷰의 워크스페이스 목록과 모두 닫기(길게 누르기) | `overview.rs`의 `workspace_rows` | |
| 빈 칸의 표지 | `empty.content = "cover"`, `empty.rs` | |
| 독에서 끌어 오버뷰의 자리에 앱 열기 | `dock.rs`, `tiles_open` | |
| 배치 복원 | `session.rs`, `subline-layout`의 `session` | 칸마다 타일 모양까지. rift는 제 상태 저장이 있다 |
| 프레임 계측과 성능 기준선 | `perf.rs`(`subline msg perf`), `tools/bench.sh`, `perf/baseline/` | |
| 진짜 셸을 띄우는 통합 시험 | `crates/compositor/tests/`(headless, 그린 픽셀까지) | rift-grid는 단위 시험과 live-check다 |
| 설정 파일 스키마와 핫 리로드 | `subline-config`(`subline config schema`, 1초 안에 적용) | rift는 제 설정 앱과 스키마가 있다 |

## 가져온 것의 설계

셋 다 `[moves]` 묶음의 knob이고 기본으로 켜져 있다(2026-10-16 사람 "기본값을 활성") \[잠정\]. 설정 앱 워크스페이스 페이지의 "이동 보이기" 묶음에 있다. 오버뷰에서는 하지 않는다: 오버뷰가 격자와 그 움직임을 이미 보이기 때문이다(rift-grid도 같다).

### 이동 지도

- `moves.map`("이동 지도", 기본 켬): 격자 방식에서 디스플레이의 지금 칸이나 격자가 바뀌면, 그 디스플레이 작업 영역의 가로 가운데, 아래에서 18% 높이(rift-grid와 같다) 자리에 격자의 번호와 작은 지도를 띄운다 \[잠정\]. 칸은 디스플레이 비를 따른 너비 34 px의 둥근 사각형이고 칸 사이는 5 px, 창이 있는 칸은 조금 밝게, 지금 칸은 강조색이다. 판은 어둡고 반쯤 비친다.
- 지도의 밝은 칸은 화면을 따른다: 그 자리는 지금 칸에서 보기의 움직임(`Desk.motion`)을 뺀 곳이라, 키로 옮기면 화면이 미끄러지는 그 스프링으로 떠난 칸에서 온 칸으로 가고, 세 손가락으로 끄는 동안은 손가락을 따른다. 따로 정한 시간(rift-grid의 0.2초)이 없다. 화면이 서 있는 동안 격자 밖(고무줄)으로 나가지 않는다.
- 움직임이 멈춘 뒤 `moves.map_ms`("이동 지도 시간", 기본 700 ms, 200~3000 ms) 동안 남았다가 스프링으로 흐려져 사라진다. 그동안 또 움직이면 다시 센다. 나타날 때도 흐림에서 스프링으로 온다.
- 다른 격자로 가면 번호가 바뀌고 지도가 그 격자가 놓인 쪽(뒤 번호면 오른쪽, 앞 번호면 왼쪽)에서 14 px 미끄러져 들어온다. 격자의 모양이 다르면 새 모양으로 그린다.
- 움직임 줄이기가 켜져 있으면 지도가 옆에서 들어오지 않는다. 밝은 칸은 화면을 따르므로 화면처럼 빨리 끝난다. 흐려짐은 움직임이 아니라 그대로다(색의 바뀜과 같다).
- 누를 수 없고 손가락은 그 밑으로 간다. 전체 화면 창 위에도 보인다(스트립이 없을 때 남는 표시다). 잠금과 로그인 화면에는 없다. 리본 방식(고정, 아래로 쌓기)에서는 띄우지 않는다 \[잠정\].
- 설정에서 켜고 끄면 떠 있는 지도에 바로 걸린다. IPC 상태의 디스플레이마다 `move_map`(격자 번호, 줄·칸, 밝은 칸의 자리(칸 단위 천분의 일), 판의 사각형, 보이는 정도)이 그리기와 같은 계산으로 있다.

### 격자 바꾸기

- `moves.grid_fade`("격자 바꿀 때 겹쳐 보이기", 기본 켬): 리본(과 빈 칸의 홈)에서 디스플레이가 다른 격자를 보이게 되면(Mod+숫자, 스트립의 다른 격자 누르기, 창 바꾸기로 다른 격자의 창) 떠난 격자의 창이 그 자리에 남아 흐려지고, 온 격자의 창이 그 위로 나타난다. 뒤 번호로 가면 온 격자가 0.94배에서 1로 커지며(앞으로 나온다), 앞 번호로 가면 1.06배에서 1로 줄며(뒤로 물러앉는다) 온다 \[잠정\]. 한 0→1 스프링(`gesture.spring_omega`)이 흐림과 배율을 함께 민다.
- 그동안 남은 창은 그림일 뿐이다: 입력은 온 격자의 것이고, 떠난 격자의 창은 공간에서 이미 빠졌다(전처럼). 바꾸는 도중 또 바꾸면 그때 보이던 격자가 떠나는 쪽이 된다.
- 움직임 줄이기가 켜져 있으면 배율 없이 겹치기만 한다(스프링은 세 배 빨리 끝난다).
- 끄면 전처럼 바로 바뀐다. 오버뷰 안에서 격자를 바꾸는 것은 그대로다. 같은 격자 안의 칸 이동은 이미 미끄러진다.

### 데려가는 창

- `moves.carry`("데려가는 창은 제자리에", 기본 켬): 창을 데리고(Shift) 칸 끝을 넘으면 칸들은 전처럼 스프링으로 미끄러지지만, 데려가는 창은 화면에서 있던 자리에 머물다 새 칸의 제 타일 자리로 같은 스프링으로 간다. 창이 칸을 건너가는 것이 보인다.
- 끄면 전처럼 창이 새 칸과 함께 옆에서 들어온다. 칸 안에서 옆 타일과 자리를 바꾸는 것은 그대로다(이미 스프링으로 간다).

## 남은 것

- 이동 지도와 움직이는 동안의 워크스페이스 목록은 같은 것을 두 곳에 알린다. 목록(`overview.list`)은 기본으로 끄고 지도는 켜 둔다. 둘 다 설정으로 남는다(2026-10-16 사람: "화면 중앙의 약간 하단에 뜨는 작은 지도 … 는 기본값 켜짐으로 두고, 뭔가 아예 없앨 필요는 없어보여.").
- 빛, 포커스 없는 창의 테두리, 칸만 넘기는 키, 앱 규칙의 격자, 시험 기준선은 위 표대로 제안이다.
