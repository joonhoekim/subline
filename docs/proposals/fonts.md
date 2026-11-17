# 제안: 전역 글꼴 (목록과 sans·mono·serif)

2026-11-17 사람(subline-terminal 세션에서): "글꼴 관리를 좀 더 편하게 하고 싶어. 목록에서 보고 바로 바꿔가면서 실시간으로 변경해 본다거나..", "subline은 전역 font list 및 sans, mono, serif 같은 전역 폰트를 설정하고, subline-terminal은 그것을 받아서 추천을 받을 수 있는거지. (시스템 기본 폰트를 받는 것, 그것을 쓸지 말지는 subline-terminal에서 설정)", "폰트 목록을 구하는 로직은 공통으로 쓸 수 있을거야. (레포에 유사한 파일이 각각 생기겠지. 괜찮아.)"

이 문서는 그 가운데 subline의 몫을 적는다. 터미널의 몫(글꼴 목록에서 고르기, 시스템 기본 따르기)은 같은 날 그 레포에서 지었다(`~/git/subline-terminal/docs/plan.md`의 "글꼴 고르기").

## 지금

- 셸의 글자(`crates/compositor/src/text.rs`)는 cosmic-text가 그린다. 본문과 고정폭은 fontconfig가 `sans-serif`·`monospace`에 주는 가족이다(`fc-match`, 아래 순서의 1, 2026-11-17에 지었다). 그 가족이 글꼴 DB에 없거나 `fc-match`가 없으면 전처럼 cosmic-text의 기본(`Open Sans`, `Noto Sans Mono`), 고정폭은 그것도 없으면 처음 찾은 고정폭 글꼴이다.
- 설정 앱(`crates/settings`)은 GTK의 글꼴 이름 뒤에 fontconfig의 `sans-serif`를 붙인다.
- 전역 글꼴은 `appearance.fonts.*`로 고른다(2026-11-17, 아래 순서의 2·3). 모양 묶음의 `font`는 셸 글꼴과 고정폭 가운데 고를 뿐이다.

2026-11-17 이 기기(NixOS)에서 잰 것: fontconfig가 `monospace`에 주는 글꼴(`fc-match monospace`)은 D2Coding인데, fontdb가 fontconfig 설정에서 읽은 것은 FreeMono였고 cosmic-text는 Noto Sans Mono였다. fontdb는 별칭의 `prefer`를 읽지만 fontconfig의 규칙(우선순위, `binding`, 조건)을 다 풀지는 않는다. 그래서 "시스템의 기본 글꼴"을 알려면 fontconfig에 물어야 한다.

## 제안

**통로는 fontconfig다.** subline이 전역 글꼴을 정하면 그 결과를 fontconfig 설정으로 쓰고, 터미널을 포함한 모든 프로그램은 fontconfig에 묻는다. subline만의 IPC나 파일을 두지 않는다.

- subline-terminal은 subline에 기대지 않는다(그 레포의 규칙). fontconfig를 읽으면 Hyprland·niri·GNOME에서도 같은 코드로 시스템 기본을 따른다.
- GTK·Qt 앱, 브라우저, 다른 터미널도 같은 값을 따른다. 전역이라는 말에 맞는다.
- 이미 그렇게 돈다: 터미널은 `font`가 비면 `fc-match monospace`의 답을 쓴다.

할 일은 셋이다.

1. **역할 글꼴 셋**: `appearance.fonts.sans`, `.serif`, `.mono`(이름, 비면 손대지 않는다). 정하면 subline이 `$XDG_CONFIG_HOME/fontconfig/conf.d/`에 제 파일 하나(`50-subline.conf` 같은)를 쓴다: 세 별칭마다 `<alias binding="strong"><family>monospace</family><prefer><family>이름</family></prefer></alias>`. 비우면 그 줄을 빼고, 셋 다 비면 파일을 지운다. 사용자의 `fonts.conf`는 건드리지 않는다.
2. **목록과 고르기**: 설정 앱에 글꼴 페이지. 설치된 글꼴을 이름으로 보이고(고정폭 칸에는 고정폭만, 키 하나로 전부), 고르는 대로 미리보기 글이 바뀐다. 목록은 fontdb에서 얻는다: 얼굴마다 첫 가족 이름, 그 가족의 얼굴이 모두 `monospaced`이면 고정폭. 터미널의 `font::installed`(`crates/terminal/src/font.rs`)가 그 스무 줄이고, 같은 것을 이 레포에 둔다.
3. **셸이 제 글꼴을 따르기**: `text.rs`가 고정폭과 본문 글꼴을 fontdb의 기본 대신 fontconfig의 답으로 정한다(`fc-match -f '%{family[0]}' monospace`·`sans-serif`, 없으면 지금처럼). 설정 앱의 CSS는 이미 fontconfig를 따른다.

바뀐 것이 퍼지는 때: fontconfig는 설정 파일을 다시 읽지만 돌고 있는 프로그램은 저마다 다르다. GTK는 대체로 곧 따르고, 터미널은 글꼴 목록과 시스템 기본을 한 번 읽어 두므로 새 창부터다(설정에서 직접 고른 글꼴은 곧 바뀐다). 셸 자신은 설정을 다시 읽을 때 글꼴을 다시 고르면 된다.

## 잰 것과 권고 (2026-11-17, 에이전트)

- 사용자의 `conf.d` 파일은 NixOS에서도 이긴다: `50-subline.conf`에 `binding="strong"` 별칭을 쓰고 home-manager의 파일(`10-hm-fonts.conf`, `52-hm-default-fonts.conf`)과 같이 두었을 때 `fc-match monospace`가 D2Coding에서 고른 글꼴로, `sans-serif`가 Pretendard에서 고른 글꼴로 바뀌었다. 아래 "쓰는 자리"의 물음은 이것으로 풀린다.
- `strong` 별칭은 언어 선택도 이긴다(`sans-serif:lang=ko`도 고른 글꼴을 답한다). 한글이 없는 글꼴을 고르면 한글은 글자마다의 대체로 나온다.
- GTK 앱의 UI 글꼴은 fontconfig의 `sans-serif`가 아니라 gsettings의 `font-name`이다(이 기기는 `Adwaita Sans 11`, 고정폭은 `monospace-font-name`의 `Adwaita Mono 11`). 권고: `appearance.sync_apps`가 켜져 있으면 fontconfig 파일과 함께 `font-name`·`monospace-font-name`·`document-font-name`도 맞춘다(강조색과 글자 배율이 가는 `accent.rs`의 통로).
- 권고: 설정 앱의 목록은 fontdb가 아니라 Pango에서 얻는다(가족 이름과 고정폭 여부를 주고, 미리보기를 그리는 것도 Pango다). 설정 앱에 cosmic-text를 더하지 않는다. 터미널의 `font::installed`는 GTK가 없는 터미널의 것으로 둔다.

## 하지 않는 것

- 글꼴을 깔고 지우기(패키지 관리자의 일), 글꼴마다의 힌팅·안티에일리어싱 설정.
- 터미널에 글꼴을 밀어 넣기: 터미널의 `font`는 터미널의 설정이고, 비워 두면 시스템을 따를 뿐이다.

## 순서

셋 다 지었다(2026-11-17). 설정 앱의 목록은 권고대로 Pango에서 얻고, 고르면 곧 적용된다. gsettings 쪽은 짓지 않았다([주인이 모아 볼 것](../owner-review.md) 77).

1. `text.rs`가 fontconfig의 `monospace`·`sans-serif`를 따른다(설정은 아직 없이, 보이는 것이 fontconfig와 맞는지 스크린샷으로).
2. `appearance.fonts.*`와 fontconfig 파일 쓰기, 그 시험(쓴 뒤 `fc-match`의 답).
3. 설정 앱의 글꼴 페이지(목록, 미리보기).

## 정할 것

| 무엇 | 질문 |
| --- | --- |
| 통로 | fontconfig 파일을 쓰는 것으로 좋은가(위의 제안), subline의 설정 파일을 터미널이 따로 읽게 할 것인가 |
| 범위 | sans·serif·mono 셋 모두인가, mono부터인가 |
| 쓰는 자리 | `conf.d`의 제 파일인가(제안), 사용자의 `fonts.conf`를 고치는가. NixOS처럼 fontconfig를 시스템 설정이 쥔 곳에서 사용자 파일이 이기는지는 확인이 필요하다(`binding="strong"`으로 이긴다고 보지만 재지 않았다) |
| 셸의 글꼴 | 셸의 본문 글꼴도 전역 sans를 따르게 할 것인가, 모양 묶음이 따로 정하게 둘 것인가 |
| 크기 | 글꼴 크기(전역 배율과 따로)도 여기서 다룰 것인가 |
