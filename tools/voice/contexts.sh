#!/bin/sh
# contexts.sh SRC_DIR DATA_DIR -- on the tablet: build each converted model natively and serialize it
# into an HTP context binary at DATA_DIR/supertonic-3/htp/<name>.bin. Needs QNN_SDK_ROOT and the
# fastrpc group (or sg fastrpc).
set -e
src=$(realpath "$1"); data=$(realpath -m "$2"); q=$QNN_SDK_ROOT
mkdir -p "$data/supertonic-3/htp"
for d in "$src"/*/; do
	n=$(basename "$d"); b=$d/build
	rm -rf "$b"; mkdir -p "$b/jni"
	cp "$q"/share/QNN/converter/jni/*.cpp "$q"/share/QNN/converter/jni/*.hpp "$q"/share/QNN/converter/jni/linux/QnnModelPal.cpp "$b/jni/"
	cp "$d/$n.cpp" "$d/$n.bin" "$b/jni/"
	cp "$q/share/QNN/converter/Makefile.oe-linux-aarch64-gcc11.2" "$b/Makefile"
	(cd "$b" && QNN_SDK_ROOT=$q QNN_MODEL_LIB_NAME=lib$n.so make -s -j8 CXX=g++ TARGET_PREFIX= >/dev/null 2>&1)
	printf '{"graphs":[{"graph_names":["%s"],"vtcm_mb":0,"O":2}],"devices":[{"htp_arch":"v81"}]}' $n >"$b/be.json"
	printf '{"backend_extensions":{"shared_library_path":"libQnnHtpNetRunExtensions.so","config_file_path":"%s"}}' "$b/be.json" >"$b/cfg.json"
	LD_LIBRARY_PATH=$data/qnn/lib:$q/lib/aarch64-oe-linux-gcc11.2 ADSP_LIBRARY_PATH=$data/qnn/dsp \
		"$q/bin/aarch64-oe-linux-gcc11.2/qnn-context-binary-generator" --backend libQnnHtp.so \
		--model "$b/libs/aarch64-oe-linux-gcc11.2/lib$n.so" --binary_file $n \
		--output_dir "$data/supertonic-3/htp" --config_file "$b/cfg.json" >"$b/ctx.log" 2>&1
	echo "$n: $(du -h "$data/supertonic-3/htp/$n.bin" | cut -f1)"
done
