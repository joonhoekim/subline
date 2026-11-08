# 제안: 음성 비서 (TTS, STT, Claude Code)

2026-11-08 사람과 나눈 대화에서 나왔다. 사람: "TTS, STT + subline 컨트롤 가이드 정도 + claude code 연결. claude-code를 연결할 수 있을지가 관건이고."

## 흐름

```
입력 시작(GUI) → 녹음(arecord -D hw:0,1) → 입력 끝(GUI) → STT → claude -p(가이드 + 셸) → 답 → subline-tts → 스피커
```

컴포지터 밖의 프로그램으로 둔다. 컴포지터가 하는 일은 셸을 통해 조작되는 것(`subline msg`)뿐이다.

## 정한 것 (2026-11-08 사람)

- **입력은 GUI로 시작한다.** 마우스나 터치로 입력 시작과 끝을 알린다(누르는 동안 듣기 또는 한 번 눌러 시작·한 번 더 눌러 끝). Y705에는 여유 키가 없어서 키로 하려면 전원 키 동작을 바꿔야 한다. 그것은 나중 일이다. 호출어("자비스")는 마이크를 늘 열고 감지 모델을 늘 돌려야 해서 지금은 하지 않는다.
- **권한은 묶지 않는다.** Claude Code는 아무 명령이나 돌릴 수 있다(`--permission-mode bypassPermissions` 또는 `--dangerously-skip-permissions`). 말 한마디가 셸 명령이 된다는 것을 알고 정했다.

## Claude Code 연결: 확인함

2026-11-08 `tools/try.sh`의 headless subline에서 돌려 봤다(Claude Code 2.1.319):

```
claude -p "오버뷰 좀 열어줘" \
  --append-system-prompt-file guide.md \
  --allowedTools "Bash(./target/debug/subline msg:*)" \
  --model claude-haiku-5-5 --output-format json
```

- 모델이 `msg state`로 상태를 보고 `action overview`를 불러 오버뷰가 열렸다. 같은 말을 한 번 더 하자 "이미 오버뷰 상태"라며 다시 누르지 않았다(토글이라서).
- 한 턴 4.7 s(API 4.4 s), $0.003, 두 차례. 로그인은 기기에 로그인된 Claude Code 계정을 그대로 쓴다(키가 따로 필요 없다).
- 대화를 이어 가려면 결과의 `session_id`를 받아 `--resume <id>`로 넘긴다. 답을 말하면서 받으려면 `--output-format stream-json --include-partial-messages`.

시험에 쓴 가이드(초안):

```
너는 태블릿 데스크톱 subline의 음성 비서다. 사람의 말은 음성인식으로 들어오고, 네 답은 음성으로 읽힌다.
답은 한두 문장, 마크다운 없이 말하듯 쓴다.
화면 조작은 `subline msg ...`로 한다. 먼저 `msg state`로 지금 상태를 본다.
쓸 수 있는 것: action <이름>(overview, home, control-center, notifications, toggle-keyboard,
focus-column-left/right, close-window ...), workspace <n>, key <키>, screen on|off.
```

컨트롤 가이드는 `subline msg` 사용법(`subline msg`를 인자 없이 돌리면 나온다)에서 추린다. 앱 실행은 `.desktop`과 `home-apps`.

## 부품

| 부품 | 상태 |
|---|---|
| 마이크 | 있음. WCD9395, `arecord -D hw:0,1`, `MIC_GAIN=15`(y705 `y705-hardware-status.md`) |
| TTS | 있음. `crates/voice`의 `subline-tts`(NPU, Supertonic 3, 한국어) |
| Claude Code | 확인함(위) |
| STT | 없음. 후보는 CPU의 whisper.cpp(small, 한국어)와 sherpa-onnx SenseVoice. 나중에 NPU로. whisper-small은 TTS 검증 받아쓰기로 한 번 썼다(y705 `y705-mainline-plan.md` 10-13) |
| 입력 GUI | 없음. 떠 있는 버튼(layer-shell)이나 창 |
| 듣는 중·생각 중 표시 | 없음. 그 GUI가 같이 한다 |

## 남은 것

- 포크하거나 그대로 쓸 오픈소스가 있는지(아래 "찾아본 것").
- STT 엔진과 모델.
- GUI의 모양(떠 있는 버튼, 가장자리 제스처, 독의 칸).
- 답을 끝까지 듣기 전에 말하기 시작할지(stream-json으로 문장마다 TTS).

## 찾아본 것 (2026-11-08)

결론: 통째로 포크할 것은 없다. Linux, 터치 GUI, Claude Code를 함께 갖춘 것이 없고, 있는 것은 macOS 전용이거나 받아쓰기(커서에 글 넣기)만 한다. 부품은 가져다 쓴다.

| 이름 | 무엇 | 쓸 곳 |
|---|---|---|
| [sherpa-onnx](https://k2-fsa.github.io/sherpa) | 오프라인 STT·VAD 엔진. Rust 크레이트([docs.rs](https://docs.rs/sherpa-onnx))와 aarch64 빌드가 있다. 한국어 모델: SenseVoice(zh·en·ja·ko·yue, int8, 2025-09-09), 스트리밍 Zipformer 한국어(2024-06-16), 비스트리밍 Zipformer 한국어(2024-06-24) | **STT 첫 후보.** `crates/voice` 옆에 Rust로 붙는다 |
| Whisper(whisper.cpp, [Qualcomm AI Hub Whisper-Small](https://huggingface.co/qualcomm/Whisper-Small)) | 한국어 정확도는 Whisper-Large-V3가 SenseVoice-Small보다 낫다(CommonVoice CER 5.59 % 대 8.28 %, [비교](https://whispernotes.app/en/blog/sensevoice-fastest-cjk-transcription)). AI Hub에 QNN 컨텍스트가 있지만 다른 SoC용이라 v81용은 직접 변환해야 한다(TTS 때 한 길) | 정확도가 모자라면. NPU판은 나중에 |
| [VoiceMode](https://github.com/mbailey/voicemode) (MIT) | Claude Code에 붙는 MCP 서버. Claude Code가 듣기·말하기 도구를 부른다. whisper.cpp와 Kokoro로 오프라인도 된다. Linux와 NixOS 지원 | 거꾸로 된 모양(대화를 Claude Code 세션이 쥔다)의 참고. TTS·STT를 OpenAI 호환 API로 내놓으면 그대로 붙일 수도 있다 |
| [Voxtype](https://www.sourcepulse.org/projects/23318193) (MIT), [hyprwhspr](https://github.com/twidi/hyprwhspr) | Wayland의 누르는 동안 듣기 받아쓰기(whisper.cpp, Parakeet) | 녹음·누름 처리의 참고 |
| [OpenWhispr](https://github.com/lcretan/OpenWhisper.openwhispr) | 받아쓰기와 LLM(OpenAI·Anthropic) 데스크톱 앱 | 참고만. GNOME Wayland에서는 놓는 신호가 없어 한 번 눌러 켜고 끈다 |
| [Claude Whisper](https://pypi.org/project/claude-whisper/), Clui CC | Agent SDK 위의 누르는 동안 듣기, 떠 있는 창 | macOS(MLX) 전용. 모양만 참고 |
| [Pipecat](https://pypi.org/project/pipecat-ai/0.0.33) | 음성 에이전트 틀(VAD, 턴 나누기, 스트리밍) | 끊고 끼어들기가 필요해질 때. 지금은 크다 |

Claude Code 쪽은 `claude -p`로 충분하다(위에서 확인). 더 붙잡고 싶으면 Agent SDK(Python·TypeScript)가 같은 것을 라이브러리로 준다.

제안하는 첫 판:
1. STT는 sherpa-onnx SenseVoice(CPU)와 Silero VAD. `subline-stt`로 `crates/voice`에 둔다.
2. GUI는 직접 만든다(layer-shell 떠 있는 버튼: 누르면 듣기, 놓으면 끝, 듣는 중·생각 중·말하는 중 표시).
3. 그 프로그램이 `claude -p --resume`을 부르고, 답을 문장마다 `subline-tts`로 읽는다.
