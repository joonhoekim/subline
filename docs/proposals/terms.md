# 제안: 용어 맞추기 (격자, 칸, 타일)

[← 뒤로 미룬 일](backlog.md)

초기 설계의 말(리본, 워크스페이스, column)이 지금 하는 일과 어긋나 있다(2026-11-23 주인: "Ribbon … 지금은 의미상 대응이 애매한 용어", "이런 네이밍이 꽤 많을거야"). 서브에이전트가 코드·문서·UI·설정·IPC를 훑은 것과 주인의 멘탈 모델로 맞출 이름과 차례를 적는다. 호환은 생각하지 않는다: 공개되지 않은 레포이고 주인만 쓴다(주인). 옛 이름을 읽는 장치 없이 한 번에 바꾸고, 커밋 메시지에 바뀐 이름을 적어 주인이 제 설정 파일을 고칠 수 있게 한다.

## 주인의 멘탈 모델

주인의 그림: 위에 **바(Bar)**, 그 아래 **격자(Grid)**, 격자를 나눈 **칸(Cell)** = 워크스페이스, 칸 안의 **타일(Tile)**, 따로 **홈(Home)**.

| 위계 | 이름 | 지금 코드 | 지금 UI·문서 |
| --- | --- | --- | --- |
| 격자 | 격자 / Grid | `Grid`, `Grids` | 격자 |
| 칸 | 칸 / Cell | `subline_layout::Cell` | 워크스페이스, 칸 (섞임) |
| 타일 | 타일 / Tile | `Tile` | 창, 타일, column |

보기(View)는 무엇을 보고 있는지로 부른다(주인: "보고 있는 화면이라면, 나는 그것을 cell 이라고 부르는게 가장 맞다").

| 보기 | 이름 | 지금 |
| --- | --- | --- |
| 칸 하나를 제 크기로 보는 평소 화면 | **칸** (`View::Cell`) | 리본 (`View::Ribbon`) |
| 줌아웃해 격자를 보는 화면 | 오버뷰 (`View::Overview`) | 그대로 |
| 앱 그리드와 검색 | 홈 (`View::Home`) | 그대로 |

지금 보고 있는 그 칸은 **지금 칸 / current cell**이다(주인: "cell under view 혹은 current cell"). 코드의 `active_cell`(91곳)도 `current_cell`로 맞춘다.

## 바꿀 것

| # | 지금 | 바꿀 이름 | 어디 | 비고 |
| --- | --- | --- | --- | --- |
| 1 | 워크스페이스 / workspace | 칸 / cell | UI(ko 23줄, 설정 페이지 이름, "워크스페이스 N", 둘러보기의 "워크스페이스 페이지"), 설정 `[workspaces]`, IPC(`Workspace`, `workspaces`, `active_workspace`, `FocusChanged.workspace`, 요청 `workspace`), 바인딩 `workspace:<n>`, 세션 파일 | 설정의 찾는 낱말에는 "워크스페이스"를 남긴다(다른 데스크톱에서 온 사람이 찾는다) |
| 2 | 리본 / ribbon | 칸 (보기) | `View::Ribbon`(146곳), `Level::Ribbon`, IPC `"ribbon"`, 둘러보기 `view:ribbon`, 문서(리본 130, ribbon 41), README, `design.md` 원칙 3, UI 1줄 | `ribbon.md`는 "칸 화면"으로. `history.md`는 기록이라 그대로. `naming.md`의 "리본이라는 선"은 "창들이 한 선이었다"로 고쳐 남긴다(이름의 유래) |
| 3 | column (동작 이름) | 타일·방향 | `focus-column-left/right` → `focus-left/right`, `move-column-left/right` → `move-tile-left/right`, `move-column-to-workspace-up/down` → `move-tile-up/down`, `focus-workspace-up/down` → `focus-up/down`, `focus-default-workspace` → `focus-default-cell`, `cycle-column-width` → `cycle-split`, `widen-column`/`narrow-column` → `grow-tile`/`shrink-tile`. IPC `Column`·`columns`·`active_column` → 타일 | UI 라벨 "창 폭"은 위아래로 나뉜 타일에도 쓰여 틀린다: "나눔 비율"로 |
| 4 | `active_cell`, `focus_cell` | `current_cell`, `go_to_cell` \[제안\] | 코드 | |
| 5 | 영어 UI의 home "grid" | app grid | en.ftl | 한국어는 이미 그리드(홈)와 격자(창)로 나뉜다 |
| 6 | `home::Cell`(홈의 앱 자리) | `home::Slot` | 코드 | 칸(`Cell`)과 겹친다 |
| 7 | whole / 한눈에 보기 | 그대로 | | 용어 표에 더한다 |

## 설정 페이지

주인: "grid / cell / tile 같은 식으로, 시각적으로 느껴지는 위계대로 재조정". 지금 "워크스페이스" 페이지에 격자(줄·칸 수, 격자마다 크기), 칸(이름, 빈 칸), 로그인(시작 칸, 복원), 칸 옮기기(`moves.*`)가 섞여 있고, 타일의 것(포커스 강조 `focus.*`)은 "모양" 페이지에 있다. 오버뷰는 보기라 따로 둔다.

안: "워크스페이스" 페이지를 **격자·칸·타일** 세 페이지로 나눈다(Q2). 아래 묶음이 각 페이지가 된다(칸 옮기기는 칸 페이지).

| 묶음 | 설정 |
| --- | --- |
| 격자 | 줄 수·칸 수(`grid.rows`, `grid.columns`), 격자마다 크기, 프리셋 |
| 칸 | 칸 이름(격자 고르기와 함께), 빈 칸에 보일 것(`empty.*`), 시작 칸 |
| 칸 옮기기 | 이동 지도와 곡선(`moves.*`) |
| 타일 | 포커스 강조(`focus.*`, "모양"에서 옮긴다) |

로그인할 때 다시 열기(`session.*`)는 칸이 아니라 세션의 것이라 "앱" 페이지로 옮긴다 \[제안\].

설정 키도 위계를 따른다: `[workspaces] rows·columns·size_N·names_N·start` → `[grid]`(격자의 것과 그 칸들의 이름) \[제안\].

## 차례

문서만 먼저 바꾸면 그 사이 문서가 아직 없는 코드 이름을 가리킨다. 그래서 개념마다 코드·시험·문서·용어 표를 한 커밋에 바꾼다(아래 1~5 대신): 보기(리본 → 칸), 워크스페이스 → 칸, column 동작, 스트립 → 상단 바, `current_cell`·`go_to_cell`·`home::Slot`·`Grade`, 설정 세 페이지.

- 보기: 했다. `View::Cell`, `Level::Cell`, IPC·둘러보기 `"cell"`, 주석과 시험의 "cell view", 문서의 "칸 화면", `ribbon.md` → `grid.md`(창 관리: 격자와 칸), README와 `naming.md`의 내력.
- 워크스페이스 → 칸, column 동작: 했다. IPC `Request::Cell`·`cells`·`current_cell`·`CellState`·`TileState`, 바인딩 `cell:<n>`, 동작 이름(3), 둘러보기 `changed:cell`, 설정 키 `[grid]`, 세션 파일의 `cells`·`windows`, UI의 "칸". 설정 앱 페이지의 이름과 id는 세 페이지로 나눌 때 바꾼다.
- 스트립 → 상단 바: 했다. `top_bar.rs`의 `TopBar`, 설정 `[top_bar]`·`shell.top_bar`, IPC `top_bar_*`·`TopBarGrid`·`EdgeOutcome::TopBar`(`"top-bar"`), 모양 파일 `[colors.top_bar]`, 둘러보기 단계 `top-bar`, 설정 앱 페이지 `top_bar`("상단 바").
- 작은 코드 이름: 했다. `Layout`의 `current_cell`·`go_to_cell`, 홈의 앱 자리 `home::Slot`, 화면 색의 `subline_color::Grade`, 영어 UI의 "app grid", 용어 표의 whole.

한 단계가 한 커밋이고, 각 커밋이 그 단계의 이름을 코드·시험·문서·용어 표(`architecture.md`의 "용어")에서 한 번에 바꾼다.

1. 문서와 용어 표: 위계, 보기의 이름, 바뀔 이름. README, `design.md`, `ribbon.md`, `naming.md`.
2. 코드의 이름: `View::Cell`, `Level::Cell`, `current_cell`, `home::Slot`. IPC의 보기 이름 `"cell"`, 둘러보기 `view:cell`.
3. 동작 이름(3)과 그 라벨, 바인딩 `cell:<n>`, 제스처 기본값, `steps.toml`.
4. UI 글: 워크스페이스 → 칸, 영어 app grid.
5. 설정 페이지 재조정과 설정 키 `[grid]`. IPC의 `Workspace`·`Column` 이름.

2·3·5는 주인의 설정 파일(`[workspaces]`, `keys.bind`)에 닿으므로 커밋 메시지에 옛 이름과 새 이름을 적고, 주인의 파일은 그 커밋 뒤에 손으로 고친다(또는 에이전트가 고쳐 보인다).

## 정한 것 (주인)

- Q1: 스트립 → **상단 바 / Top Bar**. 주인: "bar가 더 통용되는 용어". 검토: GNOME의 top bar와 같은 자리이고, 코드의 맨 `bar`는 이미 그림 속 막대(OSD, 모니터 그래프, 진행, 캡처 도구, 약 250곳)라 코드와 설정은 `top_bar`(`TopBar`, `[top_bar]`)로 한다. `strip_prefix`·`strip_suffix`·`strip_field_codes`(문자열 떼기)는 띠가 아니므로 건드리지 않는다.
- Q2: 설정은 **격자·칸·타일 세 페이지**("이미 그만큼의 양이 있거나, 곧 그렇게 될 가능성").
- Q3: `active_cell` → `current_cell`, `focus_cell` → `go_to_cell`.
- Q4: 화면 색의 `Look` → `Grade`.

## 정할 것 (물었던 것)

- Q1. 위의 띠: 지금 "스트립"(`strip.*`, "상단 스트립")을 주인의 그림대로 **바(Bar)**로 바꿀지.
- Q2. 설정: 격자 페이지 하나에 위계 묶음 \[제안\] / 격자·칸·타일 세 페이지.
- Q3. `active_cell`·`focus_cell`의 새 이름(`current_cell`, `go_to_cell`).
- Q4. 두 `Look`(셸의 모양 묶음, 화면 색의 변환): 색 쪽을 `Grade`로 바꿀지 \[제안\].
