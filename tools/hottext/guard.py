#!/usr/bin/env python3
# The hang guard of one trace (TRACE-GUARD-CPU), run by tools/hottext/runner.sh in place of a wall-clock limit.
# usage: guard.py <log> <command...>: runs the command in its own session, its output to <log>, and exits with
# its status, or 124 when the guard ended it (the reason is the last line of <log>).
#
# A trace costs tens of CPU-seconds, so its wall time is a function of the host's load: a wall-clock limit ends
# a healthy trace on a busy host (RELEASE-SNAPSHOT-1210B: `timeout 900`, rc 124). The guard watches the CPU
# time of the trace's whole process tree (the tracer and its inferior, live and reaped) instead:
#   - no progress: the tree's CPU time does not grow for HOTTEXT_GUARD_IDLE seconds (default 180) of wall time.
#     A trace that is only waiting for a CPU still gains CPU time every scheduling period, however loaded the
#     host; a tree that gains none is blocked (a deadlock, a read that never returns), which is a hang;
#   - CPU ceiling: the tree has used HOTTEXT_GUARD_CPU CPU-seconds (default 600): a runaway (spinning) trace;
#   - wall backstop: HOTTEXT_GUARD_WALL seconds (default 14400, 4 h) of wall time: a trace that keeps creeping
#     forward without ending.
# The numbers and their evidence: handoff/TRACE-GUARD-CPU.md. Wall time is the monotonic clock (a suspended
# host does not count). Ending a trace kills every process of its session (an orphaned inferior would
# otherwise stay stopped under ptrace). A SIGINT, SIGTERM or SIGHUP to the guard ends the trace the same way
# (the trace's own session does not get the terminal's signals).
import os
import signal
import subprocess
import sys
import time


def knob(name, default):
    v = os.environ.get(name, "")
    try:
        return float(v) if v else default
    except ValueError:
        sys.exit(f"guard.py: {name}={v!r}: want a number of seconds")


IDLE = knob("HOTTEXT_GUARD_IDLE", 180.0)
CPU = knob("HOTTEXT_GUARD_CPU", 600.0)
WALL = knob("HOTTEXT_GUARD_WALL", 14400.0)
POLL = knob("HOTTEXT_GUARD_POLL", 5.0)
RESCAN = min(60.0, IDLE / 3)  # how often the session's members are looked up again (below)
TICK = os.sysconf("SC_CLK_TCK")


def stat(pid):
    """(ppid, session, own + reaped children's CPU ticks) of a process, or None once it is gone."""
    try:
        with open(f"/proc/{pid}/stat", "rb") as f:
            s = f.read()
    except OSError:
        return None
    w = s[s.rfind(b")") + 2:].split()  # the name may hold spaces and ')': the fields follow the last ')'
    return int(w[1]), int(w[3]), int(w[11]) + int(w[12]) + int(w[13]) + int(w[14])


def session(sid):
    """Every live process of the session (the trace's whole tree, orphans included)."""
    pids = []
    for d in os.listdir("/proc"):
        if d.isdigit():
            st = stat(d)
            if st and st[1] == sid:
                pids.append(int(d))
    return pids


def cpu_of(sid, members):
    """CPU-seconds of the session's tree: each live member's own and reaped children's time (a reaped
    process's time is in its parent's, so nothing is counted twice). A pid that left the session (reused)
    does not count."""
    return sum(st[2] for st in map(stat, members) if st and st[1] == sid) / TICK


def end(sid):
    for _ in range(3):  # a member may fork while it is being killed
        pids = session(sid)
        if not pids:
            return
        for p in pids:
            try:
                os.kill(p, signal.SIGKILL)
            except OSError:
                pass


def main():
    if len(sys.argv) < 3:
        sys.exit("usage: guard.py <log> <command...>")
    log = open(sys.argv[1], "ab")
    child = subprocess.Popen(sys.argv[2:], stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
    sid = child.pid
    asked = []

    def on_signal(signum, _frame):
        asked.append(signum)

    for s in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(s, on_signal)
    t0 = last_t = rescan = time.monotonic()
    last_cpu = 0.0
    members = [sid]
    why = None
    while True:
        try:
            rc = child.wait(timeout=POLL)
            break
        except subprocess.TimeoutExpired:
            pass
        now = time.monotonic()
        # A whole /proc scan costs ~23 ms of CPU on an 870-process Zen 1 build host: every RESCAN, and every
        # poll reads only the members found (~0.05 ms each). A member found up to RESCAN late only
        # delays its progress by that, a third of HOTTEXT_GUARD_IDLE at most.
        if now >= rescan:
            members, rescan = session(sid) or [sid], now + RESCAN
        used = cpu_of(sid, members)
        if asked:
            why = f"ended on signal {asked[0]}"
        elif used != last_cpu:
            last_cpu, last_t = used, now
            if used >= CPU:
                why = f"CPU ceiling: {used:.1f} CPU-s used (limit {CPU:g}): a runaway trace"
        elif now - last_t >= IDLE:
            why = f"no CPU progress for {now - last_t:.0f} s (limit {IDLE:g}): a hung trace"
        if why is None and now - t0 >= WALL:
            why = f"wall backstop: {now - t0:.0f} s (limit {WALL:g})"
        if why:
            break
    if why is None:
        sys.exit(rc if rc >= 0 else 128 - rc)
    end(sid)
    child.wait()
    log.write(f"trace guard: {why}; {last_cpu:.1f} CPU-s in {time.monotonic() - t0:.0f} s; the trace is ended\n".encode())
    log.close()
    sys.exit(124)


main()
