# 음성 데이터 만들기 (`subline-tts`)

`subline-tts`(`crates/voice`)는 Supertonic 3를 돌린다. 백엔드는 둘이다(`--backend auto|htp|cpu`).

- **htp**: 길이 예측과 텍스트 인코더는 CPU(tract)에서, flow-matching 단계(`vector_estimator`)와 vocoder는
  Hexagon NPU(QNN HTP)에서 돈다. 아래 준비물과 순서가 이것을 위한 것이다.
- **cpu**: 네 모델 모두 ONNX Runtime에서 정확한 길이로 돈다. `libonnxruntime.so`는 실행할 때 연다
  (`ORT_DYLIB_PATH`, 없으면 동적 로더가 찾는다). 필요한 데이터는 `supertonic-3/onnx`와 `voice_styles`뿐이다.
  NixOS에서는 `nix build .#subline-tts`(`nix/voice.nix`)가 모델과 런타임 경로까지 묶는다.

`auto`는 QNN을 넣고 빌드했고 `supertonic-3/htp`가 있으면 htp, 아니면 cpu다.
데이터는 `~/.local/share/subline/voice`(`SUBLINE_VOICE_DIR`)에 있다.

```
qnn/lib/        libQnnHtp.so libQnnSystem.so libQnnHtpV81Stub.so libQnnHtpPrepare.so libcdsprpc.so*
qnn/dsp/        libQnnHtpV81Skel.so libqnnhtpv81.cat     (DSP가 읽는 skel, ADSP_LIBRARY_PATH)
supertonic-3/onnx/        duration_predictor.onnx text_encoder.onnx tts.json unicode_indexer.json
supertonic-3/voice_styles/ F1..F5 M1..M5
supertonic-3/htp/         ve_L{64,128,256}.bin voc_L{64,128,256}.bin   (이 기기에서 만든 HTP 컨텍스트)
```

QNN 헤더와 라이브러리는 Qualcomm 소유라 레포에 넣지 않는다. 빌드할 때 `QNN_SDK_ROOT`가 있어야 HTP 백엔드가 들어간다
(없으면 `subline-tts`는 HTP를 열 때 실패한다).

```
QNN_SDK_ROOT=~/build/npu/qairt/2.42.0.251225 cargo build --release -p subline-voice
```

## 준비물

- QAIRT(QNN SDK) 2.42: Qualcomm 공개 다운로드(`softwarecenter.qualcomm.com/api/download/software/sdks/Qualcomm_AI_Runtime_Community/All/<버전>/v<버전>.zip`, 로그인 불필요).
- `libcdsprpc.so`: [quic/fastrpc](https://github.com/quic/fastrpc)를 prefix에 빌드한 것. 셸 위치 설정은 y705 `tools/agent/npu-setup.sh`.
- Supertonic 3 모델: [Supertone/supertonic-3](https://huggingface.co/Supertone/supertonic-3)(가중치는 OpenRAIL-M).
- NPU를 쓰는 사용자는 `fastrpc` 그룹에 있어야 한다(`/dev/fastrpc-cdsp`). 다시 로그인하기 전에는 `sg fastrpc -c …`.

## 순서

1. x86_64 호스트(빌드 컨테이너)에서 변환: `convert.sh MODEL_DIR OUT_DIR`. aarch64판 SDK에는 변환기의 직렬화 모듈이 없다.
   Python 3.10과 변환기 의존성(onnx 1.16, onnxsim, numpy 1.26)이 필요하다.
   `st_bucket.py`가 그래프를 HTP가 받는 모양으로 바꾼다.
   - 정적 크기: 텍스트 길이 256, 잠재 길이 L은 버킷 64/128/256. 텍스트 쪽 패딩은 결과가 같고, L 패딩은 끝쪽이 조금 달라진다.
   - `Erf`(변환기 미지원)를 GELU tanh 근사로 바꾼다.
   - edge `Pad`를 Slice/Expand/Concat으로 바꾼다.
   - 상수 key와의 attention `MatMul`은 상수를 앞에 둔 꼴(`(Kᵀ·Qᵀ)ᵀ`)로 바꾼다. 그대로 두면 HTP 컴파일이 `fp16_conv.cc required_h_before > filt_h`로 실패한다.
2. 태블릿에서 `runtime.sh SUPERTONIC_DIR LIBCDSPRPC_DIR DATA_DIR`로 런타임과 CPU 쪽 파일을 둔다.
3. 태블릿에서 `contexts.sh OUT_DIR DATA_DIR`로 모델 .so를 네이티브로 빌드하고 컨텍스트를 만든다(모델마다 수십 초).

## nautice

`~/.local/bin/nautice-tts-npu`가 `NAUTICE_TTS_CMD`다. `subline-tts`가 종료 코드 2(지원하지 않는 언어)면 espeak-ng를,
다른 실패면 CPU판(`nautice-tts-local`)을 쓴다. `subline-tts`는 nautice의 TTS 명령 규약(`NAUTICE_TTS_OUT`,
`NAUTICE_TTS_LANG`, `NAUTICE_TTS_RATE`)을 그대로 읽는다.

## 상주 (`--serve`)

문장마다 `subline-tts`를 띄우면 HTP를 열고 컨텍스트를 올리고 tract 텍스트 모델을 최적화하느라 0.7–0.8 s가 든다.
`subline-tts --serve`는 그것을 한 번만 하고(시작에 0.3–0.4 s, 버킷 64/128/256 컨텍스트를 모두 올린다) stdin의 JSON 줄을 차례로 받는다.
subline-voice 데몬의 `[tts] serve`가 쓴다(약속은 subline-voice `docs/terminal-voice.md`의 "상주 TTS").

```
→ {"text":"…","out":"/abs/path.wav","lang":"ko"?,"voice":"F1"?,"speed":1.05?}
← {"ok":true,"out":"…","secs":0.42,"audio":2.84}      secs: 합성에 든 시간, audio: 소리 길이
← {"ok":false,"error":"language zh is not supported"}  지원하지 않는 언어, 틀린 JSON, 없는 목소리: 답하고 계속 받는다
```

- 빠진 `lang`/`voice`/`speed`는 명령줄(`--lang --voice --speed`, 없으면 `NAUTICE_TTS_*`)을 따른다. `lang`이 `auto`면 글로 짐작한다.
- 한 번에 하나씩, 받은 차례대로 줄마다 꼭 하나 답한다(빈 줄에도 `{"ok":false,"error":"empty request"}`). `out`은 절대 경로.
- stdin이 닫히면 남은 줄을 마저 하고 0으로 끝난다. SIGTERM/SIGINT/SIGHUP은 하던 합성을 단계 사이에서 멈추고 답 없이 128+신호로 끝난다. 어느 쪽이든 NPU를 풀고 나간다. SIGKILL만은 막을 수 없어 DSP 메모리가 재부팅까지 샌다.
- QNN 라이브러리가 stdout에 로그(`<W> Initializing HtpProvider`)를 찍으므로, 답은 원래 stdout으로 쓰고 fd 1은 stderr로 돌려 둔다.
- 메모리: 컨텍스트 6개가 DSP 쪽 system heap dma-buf 약 560 MB(34개). 프로세스 RSS는 준비 직후 약 110 MB, tract 계획(모델마다 최근 4개 길이)과 할당자가 쥔 메모리가 더해져 길이가 여럿 오면 약 250 MB에서 멈춘다(2026-11-09 길이 30개를 차례로: 113 → 256 MB). 컨텍스트 파일은 올린 뒤 버린다(QNN이 복사한다. 지우고 덮어써도 같은 소리).
- tract 텍스트 모델은 길이가 기호면 분석이 실패하고(`Reshape`), 글을 채워 길이를 맞추면 소리가 달라진다. 그래서 길이마다 최적화하고 최근 4개 길이만 남긴다(같은 문장·알림 문구가 다시 오면 0.2–0.6 s 빠르다). 모든 길이를 미리 데우면 RSS가 3.5 GB를 넘어 그만뒀다.

시험은 기기에서 `tools/voice/serve-check.sh [subline-tts] [--bench]`(차례, 오류 뒤 계속, EOF·SIGTERM(합성 중, 쉬는 중) 뒤 0/143, system heap dma-buf가 제자리로. `--bench`는 아래 표).

2026-11-09, release, 한국어 F1, ms(벽시계, 프로세스 띄우기 포함):

| 문장 | 한 번 쓰기 | serve 처음 길이 | serve 같은 문장 다시 |
|---|---|---|---|
| 오늘 저녁 일곱 시에 회의가 있어요. | 789 | 569 | 423 |
| 빌드가 끝났고 시험은 모두 통과했어요. | 772 | 592 | 437 |
| 비서 세션이 확인을 기다려요. | 758 | 581 | 429 |
| 내일 아침에는 비가 온다고 해요. | 768 | 586 | 439 |

serve 시작에서 준비까지 426 ms. 남은 시간의 대부분은 NPU의 flow 8단계와 vocoder(약 0.36 s)다. 처음 보는 길이는 tract 최적화 약 0.2 s가 더 든다.
