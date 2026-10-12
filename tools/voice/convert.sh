#!/bin/sh
# convert.sh MODEL_DIR OUT_DIR -- x86_64 host: Supertonic 3 vector_estimator/vocoder -> QNN FP16 model sources
# (ve_L{64,128,256}, voc_L*), one directory each with <name>.cpp/.bin. Needs QNN_SDK_ROOT (QAIRT) and a
# Python 3.10 environment with its converter dependencies (onnx 1.16, onnxsim, numpy 1.26); the aarch64
# SDK has no full converter.
set -e
model=$(realpath "$1"); out=$(realpath -m "$2"); here=$(dirname "$(realpath "$0")")
mkdir -p "$out/b"
export PYTHONPATH=$QNN_SDK_ROOT/lib/python
export LD_LIBRARY_PATH=$QNN_SDK_ROOT/lib/x86_64-linux-clang:$(python -c 'import sys; print(sys.base_prefix)')/lib
cd "$out"
ln -sf "$model/onnx/vector_estimator.onnx" "$model/onnx/vocoder.onnx" .
for l in 64 128 256; do
	python "$here/st_bucket.py" $l
	for n in ve_L$l voc_L$l; do
		rm -rf $n
		python "$QNN_SDK_ROOT/bin/x86_64-linux-clang/qnn-onnx-converter" --input_network b/$n.onnx \
			--preserve_io layout --float_bitwidth 16 --output_path $n/$n.cpp >/dev/null
	done
done
rm -rf b vector_estimator.onnx vocoder.onnx
ls -d */
