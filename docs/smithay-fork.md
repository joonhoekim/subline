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

## 변경 목록

| 커밋 | 내용 | 왜 | upstream |
| --- | --- | --- | --- |
| `7784779a` | `DmabufState::create_global_with_filter_and_default_feedback_and_version`: feedback이 있는 linux-dmabuf global을 v6 아래(v4·v5)로 광고 | smithay는 feedback이 있으면 v6을 무조건 광고한다. GTK 4.18은 v6을 bind하고 v6에서 빠진 `main_device`를 기다리다 `tranche_done`에서 죽는다. feedback 없는 v3은 Mesa가 GPU를 못 찾아 소프트웨어 GL로 떨어진다 | 미제출 |
