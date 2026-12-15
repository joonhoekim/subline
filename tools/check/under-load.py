#!/usr/bin/env python3
"""What holds the live session's main thread up under load.

Samples the compositor's main thread (its run queue wait, major faults, and where it sleeps,
100 times a second) beside the system's pressure, dirty pages and libinput's lag lines, while a
load runs in system.slice as a build would (stress-ng through sudo systemd-run), or while
whatever load there is runs (--load none). --terminal runs the load from here instead, in the
cgroup of this terminal's session, as a build typed into it would.

    tools/check/under-load.py [--seconds 120] [--load cpu|io|both|none] [--terminal] [--pid PID]

Writes ~/subline-checks/<time>-load/{samples.tsv,report.md}.
"""

import argparse
import collections
import datetime
import os
import pathlib
import re
import subprocess
import sys
import time

LAG = re.compile(r"lagging behind by (\d+)ms|input read late.*lag_ms=(\d+)")


def read(path, default=""):
    try:
        with open(path) as f:
            return f.read()
    except OSError:
        return default


def session_pid():
    me = os.getuid()
    found = []
    for d in pathlib.Path("/proc").iterdir():
        if not d.name.isdigit():
            continue
        try:
            if d.stat().st_uid != me or read(d / "comm").strip() != "subline":
                continue
        except OSError:
            continue
        cmd = read(d / "cmdline").split("\0")
        if "--drm" in cmd:
            found.append(int(d.name))
    return min(found) if found else None


def psi(kind):
    some = read(f"/proc/pressure/{kind}").split("\n")[0]
    m = re.search(r"avg10=([\d.]+).*total=(\d+)", some)
    return (float(m.group(1)), int(m.group(2))) if m else (0.0, 0)


def meminfo():
    out = {}
    for line in read("/proc/meminfo").splitlines():
        k, _, v = line.partition(":")
        if k in ("Dirty", "Writeback", "MemAvailable", "SwapFree"):
            out[k] = int(v.split()[0])
    return out


def start_load(kind, seconds, terminal):
    if kind == "none":
        return None
    unit = f"subline-load-{os.getpid()}"
    args = ["stress-ng", "--timeout", f"{seconds + 5}s", "--quiet"]
    if kind in ("cpu", "both"):
        args += ["--cpu", str(os.cpu_count())]
    if kind in ("io", "both"):
        args += ["--hdd", "2", "--hdd-bytes", "2G", "--temp-path", "/var/tmp"]
    stress = subprocess.run(["sh", "-c", "command -v stress-ng"], capture_output=True, text=True).stdout.strip()
    if not stress:
        sys.exit("stress-ng is not on PATH")
    args[0] = stress
    if terminal:
        return subprocess.Popen(args)
    subprocess.run(["sudo", "systemd-run", "--quiet", "--collect", "--slice=system.slice", f"--unit={unit}", *args], check=True)
    return unit


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seconds", type=int, default=120)
    ap.add_argument("--load", choices=["cpu", "io", "both", "none"], default="both")
    ap.add_argument("--terminal", action="store_true")
    ap.add_argument("--pid", type=int)
    a = ap.parse_args()

    pid = a.pid or session_pid()
    if not pid:
        sys.exit("no subline --drm of this user")
    task = f"/proc/{pid}/task/{pid}"
    state_dir = pathlib.Path(os.environ.get("XDG_STATE_HOME", pathlib.Path.home() / ".local/state")) / "subline"
    log = state_dir / "session.log"
    log_from = log.stat().st_size if log.exists() else 0
    out = pathlib.Path.home() / "subline-checks" / (datetime.datetime.now().strftime("%Y%m%d-%H%M%S") + "-load")
    out.mkdir(parents=True)

    unit = start_load(a.load, a.seconds, a.terminal)
    print(f"pid {pid}, load {a.load} ({unit if isinstance(unit, str) else "this terminal" if unit else "none"}), {a.seconds} s -> {out}", flush=True)

    rows = []
    states = collections.Counter()
    sleeping = collections.Counter()
    last = None
    t0 = time.monotonic()
    next_second = t0 + 1
    try:
        while time.monotonic() - t0 < a.seconds:
            stat = read(f"{task}/stat")
            if not stat:
                print("the session went away", flush=True)
                break
            st = stat.rpartition(")")[2].split()[0]
            states[st] += 1
            if st == "D":
                sleeping[read(f"{task}/wchan").strip() or "?"] += 1
            now = time.monotonic()
            if now >= next_second:
                next_second += 1
                run, wait, slices = (int(x) for x in read(f"{task}/schedstat").split())
                majflt = int(read(f"/proc/{pid}/stat").rpartition(")")[2].split()[9])
                cur = (run, wait, slices, majflt, psi("cpu")[1], psi("memory")[1], psi("io")[1])
                if last:
                    d = [c - l for c, l in zip(cur, last)]
                    m = meminfo()
                    rows.append({
                        "t": round(now - t0),
                        "run_ms": d[0] / 1e6, "wait_ms": d[1] / 1e6, "slices": d[2],
                        "wait_per_slice_us": d[1] / 1e3 / d[2] if d[2] else 0.0,
                        "majflt": d[3],
                        "psi_cpu_ms": d[4] / 1e3, "psi_mem_ms": d[5] / 1e3, "psi_io_ms": d[6] / 1e3,
                        "dirty_mb": m.get("Dirty", 0) / 1024, "writeback_mb": m.get("Writeback", 0) / 1024,
                        "avail_mb": m.get("MemAvailable", 0) / 1024,
                    })
                    r = rows[-1]
                    print(f"{r['t']:4d}s wait {r['wait_ms']:7.1f} ms ({r['wait_per_slice_us']:6.0f} us/slice) "
                          f"run {r['run_ms']:6.1f} ms majflt {r['majflt']:4d} dirty {r['dirty_mb']:6.0f} MB "
                          f"psi cpu/mem/io {r['psi_cpu_ms']:5.0f}/{r['psi_mem_ms']:4.0f}/{r['psi_io_ms']:4.0f} ms", flush=True)
                last = cur
            time.sleep(0.01)
    finally:
        if isinstance(unit, str):
            subprocess.run(["sudo", "systemctl", "stop", unit], capture_output=True)
        elif unit:
            unit.terminate()
            unit.wait()

    lags = []
    if log.exists():
        with open(log, errors="replace") as f:
            f.seek(log_from)
            for line in f:
                m = LAG.search(line)
                if m:
                    lags.append(int(m.group(1) or m.group(2)))

    cols = list(rows[0]) if rows else []
    with open(out / "samples.tsv", "w") as f:
        f.write("\t".join(cols) + "\n")
        for r in rows:
            f.write("\t".join(f"{r[c]:.2f}" if isinstance(r[c], float) else str(r[c]) for c in cols) + "\n")

    def worst(key):
        return max((r[key] for r in rows), default=0)

    total = sum(states.values()) or 1
    lines = [
        f"# Under load: {a.load}, {a.seconds} s, pid {pid}",
        "",
        "| what | value |",
        "|---|---|",
        f"| main thread run queue wait, all told | {sum(r['wait_ms'] for r in rows):.0f} ms |",
        f"| worst second's wait | {worst('wait_ms'):.0f} ms |",
        f"| worst second's wait per slice | {worst('wait_per_slice_us'):.0f} us |",
        f"| major faults | {sum(r['majflt'] for r in rows)} (worst second {worst('majflt')}) |",
        f"| dirty, worst | {worst('dirty_mb'):.0f} MB |",
        f"| PSI some per second, worst: cpu / memory / io | {worst('psi_cpu_ms'):.0f} / {worst('psi_mem_ms'):.0f} / {worst('psi_io_ms'):.0f} ms |",
        f"| libinput lag lines | {len(lags)}{f' (worst {max(lags)} ms)' if lags else ''} |",
        "",
        "Main thread state, sampled at 100 Hz: " + ", ".join(f"{k} {100 * v / total:.1f}%" for k, v in states.most_common()),
        "",
    ]
    if sleeping:
        lines += ["Uninterruptible sleep (D), where:", ""] + [f"- `{k}`: {v} samples" for k, v in sleeping.most_common(10)] + [""]
    (out / "report.md").write_text("\n".join(lines))
    print("\n".join(lines))


if __name__ == "__main__":
    main()
