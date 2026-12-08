#!/usr/bin/env python3
"""Check that a bench program's counted run counts one round per row, and its timing run the timing rounds
(CI-INSTR-COUNT-ONE-PASS).

    check_counted_pass.py EXE SOURCE.c ROW [--timing-rounds 7]

EXE is a C bench program built from SOURCE.c (for example target/niji/bench/cbench_hot from bench/c/cbench_hot.c);
ROW is one of its single-threaded MEASURE rows with a large iteration count (strchr_16_hit). The check counts the
whole process's instructions (user and kernel, as the limits' column) with its own counter (perf_event_open on the child, enabled at exec), apart
from the program's per-row counters (bench/c/cbench_counters.h). In each mode it runs the program with
CBENCH_ROWS=ROW and with CBENCH_ROWS naming no row (the set-up between rows still runs), and takes the difference
as the row's whole cost:

  counted (CBENCH_COUNTERS=1): row cost / (the row's instructions per call x ITERS) must be about 1: one round
      ran, and ctr_end divided by the iterations that round ran. A count divided by more iterations than ran, or a
      counted run that runs every timing round, gives about the round count.
  timing (no CBENCH_COUNTERS): the same quotient must be about the timing round count (the best-of is unchanged).

ITERS is the row's iteration count, read from its MEASURE("ROW", ITERS, ...) line in SOURCE.c. The check accepts
[0.9, 1.5) for one round and [N - 0.5, N + 0.5) for N rounds. Exit 0 when both hold, 1 otherwise, 2 when the check
cannot run (no counter, no row line, no count printed).
"""
import ctypes
import os
import re
import struct
import sys
import tempfile

PERF_EVENT_OPEN = 298  # x86-64
PERF_TYPE_HARDWARE = 0
PERF_COUNT_HW_INSTRUCTIONS = 1
# perf_event_attr flag bits (linux/perf_event.h): disabled, pinned (never multiplexed out by the program's own counters),
# exclude_hv, enable_on_exec.
DISABLED, PINNED, EXCLUDE_HV, ENABLE_ON_EXEC = 1 << 0, 1 << 2, 1 << 6, 1 << 12
PERF_FLAG_FD_CLOEXEC = 1 << 3
READ_TIMES = 1 | 2  # PERF_FORMAT_TOTAL_TIME_ENABLED | PERF_FORMAT_TOTAL_TIME_RUNNING
ATTR_SIZE = 64  # PERF_ATTR_SIZE_VER0


def iters_of(source, row):
    m = re.search(r'MEASURE\("' + re.escape(row) + r'",\s*([0-9]+)L?\s*,', open(source).read())
    return int(m.group(1)) if m else None


def run_counted(exe, row, counted):
    """Runs EXE with CBENCH_ROWS=ROW; returns (whole-process instructions, the row's ctr line fields or None)."""
    env = {k: v for k, v in os.environ.items() if k not in ("CBENCH_COUNTERS", "CBENCH_ROWS")}
    env["CBENCH_ROWS"] = row
    if counted:
        env["CBENCH_COUNTERS"] = "1"
    libc = ctypes.CDLL(None, use_errno=True)
    err = tempfile.TemporaryFile()
    r, w = os.pipe()
    pid = os.fork()
    if pid == 0:
        try:
            os.close(w)
            os.read(r, 1)  # wait until the parent's counter is attached
            os.dup2(err.fileno(), 2)
            nul = os.open(os.devnull, os.O_WRONLY)
            os.dup2(nul, 1)
            os.execve(exe, [exe], env)
        finally:
            os._exit(127)
    os.close(r)
    attr = struct.pack("=IIQQQQQIIQ", PERF_TYPE_HARDWARE, ATTR_SIZE, PERF_COUNT_HW_INSTRUCTIONS, 0, 0, READ_TIMES,
                       DISABLED | PINNED | EXCLUDE_HV | ENABLE_ON_EXEC, 0, 0, 0)
    buf = ctypes.create_string_buffer(attr, ATTR_SIZE)
    fd = libc.syscall(PERF_EVENT_OPEN, buf, ctypes.c_int(pid), ctypes.c_int(-1), ctypes.c_int(-1),
                      ctypes.c_ulong(PERF_FLAG_FD_CLOEXEC))
    os.write(w, b"x")
    os.close(w)
    _, status = os.waitpid(pid, 0)
    if fd < 0:
        sys.exit(f"check_counted_pass: perf_event_open failed (errno {ctypes.get_errno()}); cannot check")
    value, enabled, running = struct.unpack("=QQQ", os.read(fd, 24))
    os.close(fd)
    if running == 0:
        sys.exit("check_counted_pass: the whole-process counter never ran; cannot check")
    # The program's own counters may push this one off the PMU for part of the run: scale by the time it ran.
    total = round(value * enabled / running)
    if running < enabled:
        print(f"check_counted_pass: whole-process counter ran {running / enabled:.1%} of the time (scaled)")
    if not (os.WIFEXITED(status) and os.WEXITSTATUS(status) == 0):
        print(f"check_counted_pass: {exe} failed ({status:#x})", file=sys.stderr)
        sys.exit(2)
    err.seek(0)
    ctr = None
    for line in err.read().decode(errors="replace").splitlines():
        f = line.split("\t")
        if len(f) >= 7 and f[0] == "ctr" and f[1] == row:
            ctr = f
    return total, ctr


def main(argv):
    rounds = 7
    if "--timing-rounds" in argv:
        i = argv.index("--timing-rounds")
        rounds = int(argv[i + 1])
        del argv[i:i + 2]
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    exe, source, row = argv
    iters = iters_of(source, row)
    if not iters:
        print(f"check_counted_pass: no MEASURE(\"{row}\", <iters>, ...) line in {source}", file=sys.stderr)
        return 2
    total_c, ctr = run_counted(exe, row, True)
    if ctr is None or float(ctr[2]) <= 0:
        print(f"check_counted_pass: the counted run printed no instruction count for {row}", file=sys.stderr)
        return 2
    per_call = float(ctr[2])
    none = "check_counted_pass_no_row"
    setup_c, setup_t = run_counted(exe, none, True)[0], run_counted(exe, none, False)[0]
    total_t, _ = run_counted(exe, row, False)
    q_c, q_t = (total_c - setup_c) / (per_call * iters), (total_t - setup_t) / (per_call * iters)
    print(f"check_counted_pass: {row}: {per_call:.3f} instr/call x {iters} iterations; whole process (set-up only): "
          f"counted run {total_c} ({setup_c}) = {q_c:.3f} rounds, timing run {total_t} ({setup_t}) = {q_t:.3f} rounds")
    bad = []
    if not 0.9 <= q_c < 1.5:
        bad.append(f"the counted run accounts for {q_c:.2f} rounds of the row, not 1 (rounds run or divisor wrong)")
    if not rounds - 0.5 <= q_t < rounds + 0.5:
        bad.append(f"the timing run accounts for {q_t:.2f} rounds of the row, not {rounds}")
    for b in bad:
        print(f"check_counted_pass: FAIL: {row}: {b}", file=sys.stderr)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
