#!/usr/bin/env bash
# subline-tts --serve end to end on the device: requests in order, errors that keep serving,
# clean exit on stdin EOF and on SIGTERM mid-request, NPU dma-bufs back to where they were.
# usage: serve-check.sh [SUBLINE_TTS] [--bench]   (default: subline-tts on PATH)
# The dma-buf check needs passwordless sudo (debugfs); without it that step is skipped.
set -u
tts=subline-tts
bench=0
for a in "$@"; do
	case $a in
	--bench) bench=1 ;;
	*) tts=$a ;;
	esac
done
tts=$(command -v "$tts") || { echo "no subline-tts" >&2; exit 2; }
if ! id -nG | grep -qw fastrpc; then
	exec sg fastrpc -c "$(printf '%q ' "$0" "$@")"
fi
work=$(mktemp -d "${XDG_RUNTIME_DIR:-/tmp}/serve-check.XXXXXX")
trap 'rm -rf "$work"' EXIT
fails=0
ok() { echo "ok   $*"; }
bad() { echo "FAIL $*"; fails=$((fails + 1)); }

heap() {
	sudo -n cat /sys/kernel/debug/dma_buf/bufinfo 2>/dev/null |
		awk '/^[0-9]/ && $5 == "system" { n++; b += $1 } END { printf "%d %d\n", n, b }'
}
can_heap=0
sudo -n true 2>/dev/null && can_heap=1
heap_back() {
	[ $can_heap = 1 ] || { echo "skip dma-buf check (no sudo -n)"; return; }
	local now i
	for i in $(seq 50); do
		now=$(heap)
		[ "$now" = "$1" ] && { ok "$2: dma-bufs back to $now (system heap: count bytes)"; return; }
		sleep 0.1
	done
	bad "$2: dma-bufs $1 before, $now after"
}

start() {
	coproc SERVE { exec "$tts" --serve --timing 2>"$work/err"; }
	exec {in}>&"${SERVE[1]}" {out}<&"${SERVE[0]}"
	eval "exec ${SERVE[1]}>&- ${SERVE[0]}<&-"
}
ask() {
	local line
	printf '%s\n' "$1" >&"$in"
	IFS= read -r -t 120 line <&"$out" || { echo "(no answer)"; return; }
	echo "$line"
}
wait_err() {
	local i
	for i in $(seq 1200); do
		grep -q "$1" "$work/err" && return
		kill -0 "$pid" 2>/dev/null || break
		sleep 0.05
	done
	bad "no \"$1\" from subline-tts: $(tail -1 "$work/err")"
	exit 1
}
wav_ok() { [ -s "$1" ] && [ "$(head -c 4 "$1")" = RIFF ]; }

before=$(heap)
start
pid=$SERVE_PID
r=$(ask '{"text":"안녕하세요. 상주 음성 합성 시험입니다.","out":"'"$work"'/1.wav"}')
case $r in *'"ok":true'*) wav_ok "$work/1.wav" && ok "ko: $r" || bad "ko: no wav: $r" ;; *) bad "ko: $r" ;; esac
r=$(ask '{"text":"This is the resident speech test.","out":"'"$work"'/2.wav","lang":"en","voice":"M3","speed":1.3}')
case $r in *'"ok":true'*) wav_ok "$work/2.wav" && ok "en M3 1.3: $r" || bad "en: no wav: $r" ;; *) bad "en: $r" ;; esac
r=$(ask '{"text":"你好","out":"'"$work"'/3.wav","lang":"zh"}')
case $r in *'not supported'*) [ -e "$work/3.wav" ] && bad "zh wrote a file" || ok "zh refused: $r" ;; *) bad "zh: $r" ;; esac
r=$(ask 'not json')
case $r in *'"ok":false'*) ok "bad json: $r" ;; *) bad "bad json: $r" ;; esac
r=$(ask '{"text":"x","out":"'"$work"'/4.wav","voice":"Q9"}')
case $r in *'"ok":false'*) ok "bad voice: $r" ;; *) bad "bad voice: $r" ;; esac
r=$(ask '   ')
case $r in *'empty request'*) ok "blank line: $r" ;; *) bad "blank line: $r" ;; esac
printf '%s\n%s\n' '{"text":"첫째.","out":"'"$work"'/a.wav"}' '{"text":"둘째 문장은 조금 더 깁니다.","out":"'"$work"'/b.wav"}' >&"$in"
IFS= read -r -t 60 r1 <&"$out"
IFS= read -r -t 60 r2 <&"$out"
case "$r1|$r2" in *a.wav*'|'*b.wav*) ok "two at once, in order" ;; *) bad "order: $r1 | $r2" ;; esac
exec {in}>&-
wait "$pid"
st=$?
[ $st = 0 ] && ok "stdin EOF: exit 0" || bad "stdin EOF: exit $st"
heap_back "$before" "after EOF"

before=$(heap)
start
pid=$SERVE_PID
long=$(printf '긴 글을 읽는 도중에 멈추는 시험입니다. %.0s' $(seq 30))
wait_err ready
printf '%s\n' '{"text":"'"$long"'","out":"'"$work"'/long.wav"}' >&"$in"
wait_err 'long.wav: started'
kill -TERM "$pid"
wait "$pid"
st=$?
[ $st = 143 ] && ok "SIGTERM: exit 143" || bad "SIGTERM: exit $st"
grep -q 'stopped during a request' "$work/err" && ok "SIGTERM stopped the request" || bad "SIGTERM did not stop the request: $(tail -1 "$work/err")"
IFS= read -r -t 1 r <&"$out" && bad "answered after SIGTERM: $r"
heap_back "$before" "after SIGTERM"
exec {in}>&- {out}<&-

before=$(heap)
start
pid=$SERVE_PID
wait_err ready
kill -TERM "$pid"
wait "$pid"
st=$?
[ $st = 143 ] && ok "SIGTERM while idle: exit 143" || bad "SIGTERM while idle: exit $st"
heap_back "$before" "after idle SIGTERM"
exec {in}>&- {out}<&-

if [ $bench = 1 ]; then
	sentences=("오늘 저녁 일곱 시에 회의가 있어요." "빌드가 끝났고 시험은 모두 통과했어요." "비서 세션이 확인을 기다려요." "내일 아침에는 비가 온다고 해요.")
	ms() { date +%s%3N; }
	t0=$(ms)
	start
	pid=$SERVE_PID
	wait_err ready
	ready=$(($(ms) - t0))
	declare -a first again
	for round in first again; do
		for i in "${!sentences[@]}"; do
			t=$(ms)
			ask '{"text":"'"${sentences[$i]}"'","out":"'"$work"'/s'$i'.wav","lang":"ko"}' >/dev/null
			eval "$round[$i]=$(($(ms) - t))"
		done
	done
	exec {in}>&- {out}<&-
	wait "$pid"
	echo
	echo "| sentence | one-shot ms | serve 1st ms | serve again ms |"
	echo "|---|---|---|---|"
	for i in "${!sentences[@]}"; do
		t=$(ms)
		printf '%s' "${sentences[$i]}" | "$tts" --lang ko --out "$work/o$i.wav" 2>/dev/null
		echo "| ${sentences[$i]} | $(($(ms) - t)) | ${first[$i]} | ${again[$i]} |"
	done
	echo "serve start until ready: $ready ms"
fi

[ $fails = 0 ] && echo "all ok" || echo "$fails failed"
[ $fails = 0 ]
