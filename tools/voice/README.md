# 음성 데이터 만들기 (`subline-tts`)

`subline-tts`(`crates/voice`)는 Supertonic 3를 돌린다. 길이 예측과 텍스트 인코더는 CPU(tract)에서,
flow-matching 단계(`vector_estimator`)와 vocoder는 Hexagon NPU(QNN HTP)에서 돈다.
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
