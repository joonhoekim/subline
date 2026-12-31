# 커서 테마와 마우스별 설정

[← 설계](../design.md)

커서를 어떤 그림으로 그리고 언제 움직이고 멈추는지, 그리고 마우스마다 따로 둘 수 있는 것을 다룬다. 커서의 크기는 [화면 색과 보기 쉽게](color.md#글자와-커서-크기), 마우스와 터치패드의 공통 설정은 [입력 소유권](input.md#마우스와-터치패드)에 있다.

## 테마 고르기

`appearance.cursor_theme`가 테마 하나를 이름으로 고른다. 비워 두면(기본) 시스템의 테마(`XCURSOR_THEME`, 없으면 Adwaita)다. 이름은 다음 차례로 찾는다.

1. 내장 테마: `pixel`(픽셀), `cat`(도트 고양이), `space`(우주 로켓), `dungeon`(던전 탐험), `pizza`(피자), `sprout`(새싹), `reef`(산호초), `jelly`(젤리). 젤리는 [모양 묶음](looks.md)의 강조색을 따른다.
2. 내 테마: `~/.config/subline/cursors/<이름>/theme.toml`.
3. 깔려 있는 Xcursor 테마.

읽을 수 없는 테마는 무엇이 틀렸는지 경고하고 시스템의 테마로 그린다. 고르는 곳은 설정 앱의 커서 페이지이고, 움직임까지 미리 보인다. 내 테마의 `theme.toml`을 고쳐 저장하면 바로 다시 읽는다. 곁의 그림 파일만 고쳤을 때는 `theme.toml`도 한 번 저장해야 한다.

## 움직임과 멈춤

모양마다 프레임이 세 가지까지 있다.

| 프레임 | 언제 |
| --- | --- |
| `frames` | 쓰는 동안 되풀이한다. 첫 프레임이 가만히 있을 때의 그림이다 |
| `moving` | 포인터가 움직이는 동안(마지막 움직임에서 150 ms까지) `frames` 대신 |
| `rest` | 쉴 때 한 번. 마지막 프레임에 머문다 |

- **쉰다**: 3초 동안 움직이지도 누르지도 스크롤하지도 않으면, 하던 차례를 끝까지 마치고 `rest`를 한 번 보인 뒤 멈춘다. `rest`가 없으면 첫 프레임에서 멈춘다. 차례 중간에 끊지 않아 어색한 자세로 서지 않는다.
- **쉬는 커서는 아무것도 그리게 하지 않는다**: 다음 프레임의 타이머가 없으므로 화면을 다시 그리는 일도 없다. 움직이는 동안에도 프레임이 바뀔 때만 그린다.
- **기다림을 알리는 모양**(`wait`, `progress`)은 60초까지 움직인다. 3초 만에 멈추면 일이 멈춘 것으로 보이기 때문이다.
- **움직임 줄이기**(`appearance.motion`이 `reduced`나 `off`)에서는 모든 모양이 첫 프레임에 머문다. 펜을 받는 앱 위의 펜 커서도 언제나 그렇다.
- 깔려 있는 Xcursor 테마에도 같은 규칙을 쓴다.

앱이 직접 그리는 커서 표면은 앱의 것이라 subline이 멈출 수 없다.

## 테마 만들기

파일 하나로 완결되는 텍스트다. 그림은 글자로 된 격자나 SVG를 안에 쓰거나, 곁의 `.svg`·`.png` 파일을 이름으로 부른다.

```toml
version = 1
name = "내 화살표"
base = "pixel"

[palette]
"#" = "#202028"
w = "#ffffff"
a = "accent"

[art]
mine = """
#....
##...
#w#..
#wa#.
#####
"""
dot = """
aa
aa
"""

[default]
hotspot = [0, 0]
frames = ["mine", "mine + dot@6,6"]
frame_ms = [400, 120]
rest = "mine"
```

- **모양**은 CSS의 커서 이름(`default`, `pointer`, `text`, `ew-resize` …)으로 된 표다. 없는 모양은 가장 가까운 것이 대신하고 끝은 `default`다. `base`를 주면 내장 테마에서 시작해 적은 것만 바꾼다. 같은 이름의 색과 그림을 바꾸면 `base`의 모양에도 걸린다.
- **프레임**은 그림 이름이고, `"그림 + 그림@x,y"`로 겹친다. 시간은 `frame_ms`·`moving_ms`·`rest_ms`에 하나로 주거나 프레임마다 준다(기본 120 ms, 가장 짧게 16 ms).
- **크기**의 단위는 커서 크기의 1/24이다(`units`로 바꾼다). 격자와 PNG는 정수배로만 키워 점이 고르고, SVG는 어느 크기로나 그린다.
- **색**은 `#rrggbb`·`#rrggbbaa`이거나 모양 묶음의 색 `accent`·`text`·`ground`다. SVG에서는 `look-accent`(칠), `look-accent-line`(선), `look-accent-stop`(그라데이션) 클래스가 그 색을 받는다. `text`와 `ground`도 같다.
- 모르는 키, 없는 그림, 팔레트에 없는 글자는 오타로 보고 테마 전체를 읽지 않으며 자리를 알린다. `subline cursor check 폴더`가 같은 것을 고르기 전에 보여 준다.

## 앱에도 같은 테마

자기 커서를 직접 그리는 앱은 Xcursor 테마를 읽는다. `appearance.sync_apps`가 켜져 있으면 고른 테마를 `~/.local/share/icons/subline-<이름>`에 Xcursor 테마로 쓰고 gsettings의 `cursor-theme`에 알린다. subline이 띄우는 앱에는 `XCURSOR_THEME`도 준다. 이미 떠 있는 앱이 바꾼 테마를 언제 읽는지는 앱에 달렸다.

처음 알릴 때 앱이 쓰던 테마를 상태 디렉터리에 적어 두고, 테마를 비우면 그것으로 되돌린다. 그사이 다른 도구가 고른 값은 그대로 둔다. `~/.local/share/icons`에서 subline이 쓰지 않은 폴더는 덮어쓰지 않는다.

## 다른 OS에서 쓰기

`subline cursor list`가 테마의 이름을 보이고, `subline cursor export 이름 --to 형식 [폴더]`가 내장 테마나 내 테마를 다른 형식으로 쓴다.

| 형식 | 나오는 것 | 까는 법 |
| --- | --- | --- |
| `xcursor` | Xcursor 테마 폴더(24–96 px) | `~/.local/share/icons`에 넣고 그 데스크톱에서 고른다 |
| `windows` | `.cur`·`.ani` 17개와 `install.inf` | `install.inf`를 오른쪽 버튼으로 눌러 설치하고 마우스 속성에서 고른다 |
| `macos` | `.cape` 파일 하나 | macOS에는 커서 테마가 없어 Mousecape라는 앱이 필요하다 |

움직임은 형식이 담을 수 있는 만큼만 옮겨진다. 다른 시스템은 포인터가 움직이는지 쉬는지를 커서에 알리지 않으므로 `moving`과 `rest`는 빠진다. 대신 기다림이 아닌 모양은 차례마다 첫 프레임에 4초씩 머문다. `.cape`는 프레임마다 다른 시간을 담지 못해, 기다림을 알리는 모양만 움직인다. 강조색을 따르는 테마는 내보낼 때의 색으로 굳는다.

Windows와 macOS 파일은 형식의 규격에 맞춰 만들고, 실제 기기에서 확인하지는 않았다.

## 마우스마다 따로

`[[mouse.devices]]` 표 하나가 마우스 하나다. 이름은 장치가 알리는 이름이고 `subline msg inputs`와 설정 앱이 보여 준다.

```toml
[[mouse.devices]]
name = "Logitech MX Master 3"
speed = 0.3
natural_scroll = true
middle_pan = true
cursor = "cat"
buttons = { side = "overview", extra = "click:middle" }
```

- **값**: `[mouse]`의 어느 키든 이 마우스에만 다른 값을 줄 수 있고, 적지 않은 것은 `[mouse]`를 따른다.
- **커서**: 그 마우스를 움직이면 그 마우스의 테마로 바뀐다. 앱에 알리는 테마는 `appearance.cursor_theme` 하나라, 자기 커서를 직접 그리는 앱 위에서는 바뀌지 않는다.
- **버튼**: `right`, `middle`, `side`, `extra`, `forward`, `back`, `task`에 다른 버튼의 클릭(`click:middle`), 단축키에 묶을 수 있는 [동작](keys.md), 또는 `none`을 준다. 왼쪽 버튼은 바꿀 수 없다: 잘못 바꾸면 되돌리러 누를 버튼이 없다. 누른 뒤 설정이 바뀌어도 떼기는 누를 때 정한 대로 간다. 잠금 화면과 로그인 화면에서는 준 동작이 걸리지 않는다.
- **구분은 이름으로**: 같은 모델 두 개는 이름이 같아 나눌 수 없다. 꽂는 자리나 일련번호로 나누지 않는 것은, 자리는 바꿔 꽂으면 달라지고 일련번호는 없는 마우스가 많아서다.
- 터치패드는 `touchpad.*` 하나를 따르고 커서도 공통의 것이다.
