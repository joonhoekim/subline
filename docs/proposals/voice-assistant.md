# 제안: 음성 비서 (subline-voice, 가칭)

2026-11-08 사람과 나눈 대화에서 나왔다. 같은 날 따로 된 레포 `subline-voice`(`~/git/subline-voice`, GitHub 비공개)로 옮겼고 설계는 그쪽 `docs/design.md`에 있다. 여기에는 subline 쪽에 남는 것만 둔다.

## subline 쪽 (나중에, 하나씩)

- 조작은 지금의 `subline msg`로 한다. 비서의 가이드는 기계가 읽는 동작 목록 `subline msg help --json`([셸 인터페이스](../design/ipc.md))에서 만든다.
- 부르기: 처음엔 비서가 띄우는 떠 있는 버튼이라 subline은 고치지 않는다. 독 칸·가장자리 제스처·전원 키(Y705에 여유 키가 없다)로 부르려면 동작 하나(`assistant`)를 더한다. 그때 `crates/tutorial/steps.toml`도.
- TTS 크레이트(`crates/voice`, `subline-tts`)는 2026-11-18 그 레포의 `crates/tts`(`sv-tts`)로 옮겼다. 데이터 만들기는 그쪽 `tools/tts`.
