# Smithay 포크

subline은 [joonhoekim/smithay](https://github.com/joonhoekim/smithay)의 `subline` 브랜치를 쓴다. upstream([Smithay/smithay](https://github.com/Smithay/smithay))에 없는 변경이 필요할 때 이 흐름을 따른다.

1. 포크의 `subline` 브랜치에서 고친다. 커밋 하나에 변경 하나, smithay 규칙대로 DCO 서명(`git commit -s`)을 붙인다.
2. 아래 표에 한 줄 적는다.
3. 검토해서 upstream에 낼 만한 것은 PR로 낸다. 받아들여지면 표에 적고, 다음 upstream 갱신 때 포크에서 뺀다.
4. 받아들여지지 않으면 포크에 남긴다. 이유를 표에 적는다.

## 브랜치와 갱신

- `subline` 브랜치는 upstream 커밋 위에 우리 커밋을 얹은 것이다. 지금 바탕은 `2bf8be86`(2026-10-07)이다.
- upstream을 올릴 때는 새 upstream 커밋 위로 `subline`을 rebase한다. 포크 브랜치라 force-push가 필요하다(subline 레포의 force-push 금지와는 별개다). 이전 브랜치는 `subline-<바탕 커밋>` 이름으로 남겨 둔다.
- subline의 `Cargo.lock`이 포크의 커밋을 고정한다.
- 태블릿의 `external/smithay`가 포크 사본이다. remote `fork`가 `https://github.com/joonhoekim/smithay.git`을 가리키고, 푸시는 `gh` 인증으로 한다(`git -c credential.helper='!gh auth git-credential' push fork subline`).
- 포크의 기본 브랜치는 `subline`이다. 이름을 upstream과 같게 둔 것은 GitHub에서 계정당 포크가 하나뿐이라 upstream PR 브랜치도 이 저장소에서 나가기 때문이다.

## 포크에 없어서 subline이 직접 한 것

포크를 고치는 대신 subline 코드로 한 것과, 포크(나 upstream)가 갖추면 옮길 수 있는 것이다.

- **input-method-v2** (`protocols/input_method.rs`, 2026-10-13): Smithay의 `wayland::input_method`는 Smithay의 `wayland::text_input`(좌석 user data의 `TextInputHandle`)에 묶여 있다. 입력기의 글자는 그 핸들의 text-input에만 가고, 활성화도 그 text-input의 enable에서만 온다. subline은 OSK가 커서 사각형을 읽어야 해서 text-input-v3를 직접 서빙하므로(`protocols/text_input.rs`) 둘을 함께 쓸 수 없다. 포크가 갖추면 옮길 수 있는 것: (1) `TextInputHandle`에서 활성 text-input의 커서 사각형·enable 상태를 읽는 공개 API(그러면 subline이 Smithay의 text-input으로 돌아갈 수 있다), 또는 (2) `InputMethodHandle`이 text-input을 trait로 받기. 키보드 잡기도 Smithay의 `InputMethodKeyboardGrab`은 `KeyboardGrab`이라 걸리면 모든 키를 가져가고 활성 여부를 보지 않는다. subline은 그 대신 키 경로(`input/keyboard.rs`)의 필터에서 단축키 다음에, 입력기가 활성일 때만 잡기에 키를 보낸다. 팝업도 Smithay의 `PopupKind::InputMethod`를 못 쓰므로(`PopupSurface::new`가 crate 밖에 없다) 놓기와 그리기를 직접 한다.
- **virtual-keyboard의 키맵** (`protocols/virtual_keyboard.rs`): 포크의 virtual-keyboard는 이벤트를 `InputBackend`로 넘긴다. 입력기가 돌려준 키를 좌석 키보드의 `input_from_source`로 흘리면 같은 키를 물리 키보드(입력기에 간 키)가 아직 쥐고 있어 흡수되고, 단축키와 입력기 잡기를 다시 지나 되돌아간다. 그래서 입력기의 클라이언트(장치의 `wl_seat`가 그 클라이언트의 것)가 만든 가상 키보드는 `input_forward`로 포커스된 앱에 바로 보낸다. 다른 클라이언트(wayvnc, wtype)의 것은 물리 키보드와 같은 길로 간다(2026-11-05). 둘 다 키맵은 좌석의 것으로 읽는다. 자기 키맵을 올리는 가상 키보드(wtype)를 제대로 하려면 `KeyboardHandle`이 포커스된 클라이언트에 다른 키맵을 보냈다 되돌리는 공개 API가 필요하다(wlroots는 키보드마다 키맵을 바꿔 보낸다). 지금은 다르면 경고만 남긴다.

## 변경 목록

| 커밋 | 내용 | 왜 | upstream |
| --- | --- | --- | --- |
| `7784779a` | `DmabufState::create_global_with_filter_and_default_feedback_and_version`: feedback이 있는 linux-dmabuf global을 v6 아래(v4·v5)로 광고 | smithay는 feedback이 있으면 v6을 무조건 광고한다. GTK 4.18은 v6을 bind하고 v6에서 빠진 `main_device`를 기다리다 `tranche_done`에서 죽는다. feedback 없는 v3은 Mesa가 GPU를 못 찾아 소프트웨어 GL로 떨어진다 | 미제출 |
| `92267d33` | `LibinputInputBackend`: `udev_assign_seat`·`resume`이 큐에 쌓은 이벤트를 `before_sleep`에서 꺼내 넘김 | libinput의 fd는 다음 입력에야 읽을 수 있게 된다. 시작할 때 붙어 있던 장치가 첫 터치나 키에야 컴포지터에 왔다(`tests/drm.rs`의 `devices_there_at_start_are_taken`) | 미제출 |
| `08d7bdc0` | `GlesFrame`: 그린 텍스처마다 두던 읽기 펜스(`glFenceSync`)를 프레임 끝에 하나만 두고 그 프레임이 읽은 텍스처가 함께 쥔다 | freedreno는 펜스마다 일괄을 GPU에 내보내 프레임마다 약 19번 제출했고, Mesa 26.1.6은 제출마다 약 100바이트를 잃는다. 제출이 프레임마다 2번쯤으로 줄고 bench의 overview CPU 641 → 418 ms, render p90 3.20 → 1.53 ms. 프레임 가운데에 다른 컨텍스트가 그 텍스처에 쓰면 앞 프레임의 펜스를 기다린다 | 미제출 |
| `7841d28c` | xdg_popup이 없어진 뒤의 wl_surface 커밋은 popup의 pre-commit 검사를 건너뛴다 | popup을 지운 뒤에도 표면은 커밋할 수 있다(Chromium). 역할 데이터가 비워져 부모 없음(`NotConstructed`)으로 걸리고, 그 오류를 붙일 popup이 없어 "surface missing from known popups"를 error로 남겼다. device-check의 journal 검사가 그것으로 실패했다 | 미제출 |
