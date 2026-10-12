#!/bin/sh
# runtime.sh SUPERTONIC_DIR LIBCDSPRPC_DIR DATA_DIR -- on the tablet: put the QNN runtime, the HTP skel,
# libcdsprpc (quic/fastrpc) and the CPU-side Supertonic files where subline-tts looks for them.
set -e
st=$(realpath "$1"); rpc=$(realpath "$2"); data=$(realpath -m "$3"); q=$QNN_SDK_ROOT
a=$q/lib/aarch64-oe-linux-gcc11.2
mkdir -p "$data/qnn/lib" "$data/qnn/dsp" "$data/supertonic-3/onnx"
cp "$a/libQnnHtp.so" "$a/libQnnSystem.so" "$a/libQnnHtpV81Stub.so" "$a/libQnnHtpPrepare.so" "$data/qnn/lib/"
cp -a "$rpc"/libcdsprpc.so* "$data/qnn/lib/"
cp "$q/lib/hexagon-v81/unsigned/libQnnHtpV81Skel.so" "$q/lib/hexagon-v81/unsigned/libqnnhtpv81.cat" "$data/qnn/dsp/"
cp "$st"/onnx/duration_predictor.onnx "$st"/onnx/text_encoder.onnx "$st"/onnx/tts.json "$st"/onnx/unicode_indexer.json "$data/supertonic-3/onnx/"
cp -r "$st/voice_styles" "$st/LICENSE" "$data/supertonic-3/"
du -sh "$data"/*
