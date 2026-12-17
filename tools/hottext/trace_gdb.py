# Hot-text tracer (PAGEFAULTS-2): run under `gdb -batch -x trace_gdb.py --args <static program> ...`.
# Arms a one-shot int3 byte on every function of OUR static binary, runs it, and writes the names of
# the functions that executed (every name at each hit address) to $HOT_TEXT_OUT, one per line, in
# first-touch order (HOT-ORDER: the list keeps that order and the link lays the group out by it).
# libniji products only (the binary is linked against libc.a); never point it at glibc.
#
# LAYOUT-TRACE-HOST-CANONICAL (LT-4): the trace is a function of the program, not of the host.
#  * CPU: the program never sees the host's CPU. Its two CPU entries (`niji_machine_cpuid`,
#    `niji_machine_xgetbv0`; every CPUID / XCR0 read of the library goes through them) are answered
#    by the tracer from a fixed virtual CPU, and the program runs once per CPU class (CLASSES below:
#    every combination of the two decisions that choose code, AVX2 and ERMS). The runs are merged into
#    one first-touch order (merge()): the first class's order, then every function only another class
#    ran, right after the function that class ran before it. So every candidate a class decision can
#    pick is in the list, whichever the build host would have picked.
#  * Environment: the program's environment is exactly the HOT_TEXT_ENV_<NAME>=<value> variables
#    given to gdb, as NAME=value in name order (nothing of the host's or gdb's own environment);
#    cwd `/`; address randomisation off; stdin $HOT_TEXT_STDIN, stdout /dev/null; the program runs
#    from a copy at a path of fixed length (argv[0]), so the work directory's path does not reach it.
#  HOT_TEXT_CLASSES (comma list of CLASSES names, default all) picks the classes; `host` alone runs the
#  host's own CPU (no virtual CPU: a diagnosis aid, never a list the build groups).
#
# TRACE-TIME-PIN: the trace is a function of the program, not of how fast it ran. Under gdb a program
# runs far slower than live, and the library times its once-a-second file checks (crates/legacy/src/
# recheck.rs: `now`, `due`): a real clock let a slow trace run a check the live program never runs
# (mktime's zone-file stat). So every time source the library
# reads is answered from one virtual clock (VCLOCK below), in every class (`host` too), and its own
# code never runs:
#  * the vDSO's clock_gettime, gettimeofday and time, at the library's vDSO call entries
#    (`niji_machine_vcall2` / `niji_machine_vcall3`, target first, and `niji_machine_vtail1` /
#    `niji_machine_vtail2`, target last, when their target is one of these: the other
#    vDSO calls, getcpu and clock_getres, run as they are);
#  * the system call fallbacks `niji_sys_clock_gettime`, `niji_sys_gettimeofday`, `niji_sys_time`.
#  Every clock read advances the virtual clock by CLOCK_STEP_NS (1 us): two reads always differ, and
#  a program's reads are far under the one-second interval apart, as they are live. The clock restarts
#  at every run of the program. HOT_TEXT_SLOW=<seconds> (the check in regen.sh) sleeps that long at
#  every time read: a source answered from the host's time then shows as a different trace.
#
# TRACE-NUMA-PIN: the trace is a function of the program, not of the host's NUMA topology. The heap
# (D-3.20) asks once how many nodes the process may allocate on and, when more than one, reads the
# calling thread's node at its slow paths (D-3.12, D-3.21) and places each shard's memory on its node.
# Every trace sees one virtual topology, in every class (`host` too): VNODES (2) allowed nodes, the
# program running on node 0.
#  * The node count: `get_mempolicy(MPOL_F_MEMS_ALLOWED)` at the library's generic system call entry
#    `niji_sys_syscall` (crates/boundary/src/raw.rs allowed_node_count, its one caller) is answered
#    with nodes 0..VNODES-1; the call never reaches the kernel. Other system calls run as they are.
#  * The node read: the rseq area's `node_id` (written by the kernel: no entry to answer at), else the
#    vDSO's getcpu, both inside `<KernelPages as Pages>::shard` (crates/boundary/src/heap.rs, out of
#    line for this; `OwnPages` calls it): answered 0 there, its own code never runs. Pinning the
#    program to node 0's CPUs instead fails where the build's CPU set (a slot) holds none of them.
#  Why two nodes on node 0 (measured, handoff/TRACE-NUMA-PIN.md): the layout traced so keeps
#  the NUMA path the 2-node build hosts run live in the start-up group, and a 1-node host runs a
#  subset of it, with no bound of hot_text_products exceeded on either.
#  HOT_TEXT_HOST_NODES=<n> (test-only; the check in regen.sh) simulates a host that allows n nodes,
#  the program on node 0: the tracer answers as that host would, and the virtual topology answers
#  over it, so the trace must not change. The tracer prints how many node counts and node reads it
#  answered; regen.sh fails when the start-up trace shows none (an entry the tracer no longer finds).
#
# The trace is a function of the program, not of thread timing (D-27.118). The order is first touch over
# every thread, so two threads running at once would interleave their first touches as the scheduler
# happens to (`page_faults forkmt`: every trace a different order). gdb resumes only the thread that
# stopped (`scheduler-locking on`): a thread the program creates stays stopped at its first instruction
# for the whole trace, as if it had not been scheduled yet. A stop reported by any other thread than the
# one resumed fails the trace by name. A traced path that waits for another thread to run cannot end
# under this; guard.py ends it as making no progress.
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time

import gdb

binp = gdb.current_progspace().filename
out_path = os.environ["HOT_TEXT_OUT"]
stdin_path = os.environ.get("HOT_TEXT_STDIN", "/dev/null")


def fail(msg):
    sys.stderr.write("trace_gdb: %s\n" % msg)
    sys.stderr.flush()
    os._exit(2)


# The lines a caller parses (report()) go to stderr and, with HOT_TEXT_REPORT=<file>, to that file too. Parse the
# file: the program writes to the same stderr, and a fork parent gdb detached goes on writing there while the trace
# runs, so a line of the program can land inside a line of the tracer. The file is the tracer's alone.
report_path = os.environ.get("HOT_TEXT_REPORT")
if report_path:
    open(report_path, "w").close()


def report(line):
    sys.stderr.write("trace_gdb: %s\n" % line)
    sys.stderr.flush()
    if report_path:
        with open(report_path, "a") as f:
            f.write("trace_gdb: %s\n" % line)


# The virtual CPUs (Intel SDM vol. 2A, CPUID; bit numbers as crates/rt/src/cpu.rs reads them).
L1D_BASE = (1 << 0) | (1 << 4) | (1 << 8) | (1 << 15) | (1 << 23) | (1 << 24) | (1 << 25) | (1 << 26)  # FPU TSC CX8 CMOV MMX FXSR SSE SSE2
L1C_V3 = (1 << 0) | (1 << 9) | (1 << 12) | (1 << 13) | (1 << 19) | (1 << 20) | (1 << 22) | (1 << 23) | (1 << 26) | (1 << 27) | (1 << 28) | (1 << 29)
L7B_V3 = (1 << 3) | (1 << 5) | (1 << 8)  # BMI1 AVX2 BMI2
L7B_ERMS = 1 << 9
E1C_V3 = (1 << 0) | (1 << 5)  # LAHF LZCNT
E1D = (1 << 11) | (1 << 20) | (1 << 29)  # SYSCALL NX LM
# name -> (leaf 1 ECX, leaf 7 EBX, 80000001h ECX, XCR0, XSAVE area size)
CLASSES = {
    "v3-erms": (L1C_V3, L7B_V3 | L7B_ERMS, E1C_V3, 0x7, 832),
    "v3": (L1C_V3, L7B_V3, E1C_V3, 0x7, 832),
    "base-erms": (0, L7B_ERMS, 0, 0, 0),
    "base": (0, 0, 0, 0, 0),
}
# The host features a class's code paths execute (lscpu / /proc/cpuinfo flag names).
NEEDS = {"v3-erms": ("avx", "avx2", "fma", "bmi1", "bmi2", "movbe", "f16c", "abm"), "v3": ("avx", "avx2", "fma", "bmi1", "bmi2", "movbe", "f16c", "abm")}


def cpuid(cls, leaf, sub):
    l1c, l7b, e1c, xcr0, xsize = CLASSES[cls]
    if leaf == 0:
        return (0xD, 0x756E6547, 0x6C65746E, 0x49656E69)  # max leaf 0xd, "GenuineIntel"
    if leaf == 1:
        return (0x000306F0, 0x00010800, l1c, L1D_BASE)
    if leaf == 7 and sub == 0:
        return (0, l7b, 0, 0)
    if leaf == 0xD and sub == 0 and xcr0:
        return (xcr0, xsize, xsize, 0)
    if leaf == 0x80000000:
        return (0x80000008, 0, 0, 0)
    if leaf == 0x80000001:
        return (0, 0, e1c, E1D)
    return (0, 0, 0, 0)


classes = [c for c in os.environ.get("HOT_TEXT_CLASSES", ",".join(CLASSES)).split(",") if c]
virtual = classes != ["host"]
if virtual:
    for c in classes:
        if c not in CLASSES:
            fail("HOT_TEXT_CLASSES: unknown class %r (classes: %s, or host)" % (c, " ".join(CLASSES)))
    with open("/proc/cpuinfo") as f:
        flags = set(next((ln.split(":", 1)[1].split() for ln in f if ln.startswith("flags")), []))
    for c in classes:
        missing = [n for n in NEEDS.get(c, ()) if n not in flags]
        if missing:
            fail("class %s runs code this host cannot execute (missing %s): trace on an x86-64-v3 host" % (c, " ".join(missing)))

# The names at one address (aliases: `bcmp`, `__memcmpeq`, `niji_machine_equal`) are written in
# byte order (LAYOUT-TRACE-HOST-CANONICAL-3): nm sorts by the caller's locale (en_US ignores the
# underscores, C does not), so its order was a host input; nm runs in the C locale and the names are
# sorted here as well.
#
# LAYOUT-LDSO-ORDER: HOT_TEXT_LDSO=<interpreter> traces the interpreter instead of the program: the program
# is a dynamic one whose PT_INTERP is that file, and the functions are the interpreter's. Its symbol
# values are offsets in its image; every run stops at its first instruction (`starti`: the interpreter's
# entry, where the kernel starts the process), takes the load base from there (pc - e_entry) and puts
# the breakpoints and the answered entries at base + offset. Everything else (virtual CPU, clock,
# topology, environment, host files) is as for a static program.
ldso = os.environ.get("HOT_TEXT_LDSO", "")
# LAYOUT-DYN-TRACE: HOT_TEXT_LIB=<libc.so.6> traces that shared library's functions in a dynamic program run by
# this build's interpreter: every run stops at its first instruction, then at each of the interpreter's link-map
# events (r_debug, `set stop-on-solib-events`) until a mapping of that file at offset 0 shows in the process's
# maps; its start is the load base. The interpreter maps the library before it runs any of its code, so arming
# there (base + offset, as for the interpreter) misses no function. The names written are the library's.
# HOT_TEXT_CLASS_FREE=1: the program runs no code a CPU class chooses (an empty main), so its class runs may be
# the same (the check that they differ, the proof the program saw the virtual CPU, is the tool probe's).
lib = os.environ.get("HOT_TEXT_LIB", "")
if ldso and lib:
    fail("HOT_TEXT_LDSO and HOT_TEXT_LIB: trace one image per run")
image = ldso or lib
syms_of = image or binp
names = {}
nm_env = dict(os.environ, LC_ALL="C")
nm = subprocess.run(["nm", "--defined-only", syms_of], capture_output=True, text=True, check=True, env=nm_env).stdout
for line in nm.splitlines():
    p = line.split()
    if len(p) == 3 and p[1] in "tTwWiI":
        names.setdefault(int(p[0], 16), []).append(p[2])
names = {a: sorted(ns) for a, ns in names.items()}
by_name = {n: a for a, ns in names.items() for n in ns}
emul = {}
if virtual:
    for n, kind in (("niji_machine_cpuid", "cpuid"), ("niji_machine_xgetbv0", "xgetbv")):
        if n not in by_name and ldso:
            continue  # an interpreter that reads no CPU feature has nothing to answer
        if n not in by_name:
            fail("%s: no %s: the virtual CPU cannot answer for it" % (binp, n))
        emul[by_name[n]] = kind
# TRACE-TIME-PIN: the library's time entries (header). A program that never reads the time links none.
TIME_ENTRIES = {"niji_machine_vcall2": "vcall", "niji_machine_vcall3": "vcall",
                "niji_machine_vtail1": "vtail1", "niji_machine_vtail2": "vtail2",
                "niji_sys_clock_gettime": "clock_gettime", "niji_sys_gettimeofday": "gettimeofday", "niji_sys_time": "time"}
clocks = {by_name[n]: kind for n, kind in TIME_ENTRIES.items() if n in by_name}
slow = float(os.environ.get("HOT_TEXT_SLOW", "0") or 0)
CLOCK_STEP_NS = 1000
MONO0 = 1000 * 10**9  # the monotonic clocks' start (any value above 0: 0 is the library's "never checked")
REALTIME0 = 1759579200 * 10**9  # the wall clock's start (the probes' own date, 2025-10-04)
REALTIME_IDS = (0, 5, 8, 11)  # CLOCK_REALTIME, _COARSE, _ALARM, CLOCK_TAI
MONO_IDS = (1, 2, 3, 4, 6, 7, 9)  # MONOTONIC, PROCESS/THREAD_CPUTIME, MONOTONIC_RAW, _COARSE, BOOTTIME, _ALARM
VCLOCK = {}
# TRACE-NUMA-PIN: the virtual topology (header). get_mempolicy is system call 239 on x86-64; the
# library passes it to `niji_sys_syscall(nr, a0..a5)`: nr in rdi, the mask in rdx, maxnode in rcx,
# the flags in r9. The node read is `<KernelPages as Pages>::shard` (v0-mangled: its path ends in
# `11KernelPages` ... `5Pages5shard`), returning the node in rax.
NR_GET_MEMPOLICY = 239
MPOL_F_MEMS_ALLOWED = 4
VNODES = 2
VIRTUAL_NODES = True
NODE_READ = re.compile(r"11KernelPages.*5Pages5shard$")
topo = {by_name["niji_sys_syscall"]: "count"} if "niji_sys_syscall" in by_name else {}
topo.update({a: "read" for a, ns in names.items() if any(NODE_READ.search(n) for n in ns)})
TOPO_ANSWERS = {"count": 0, "read": 0}  # all runs; printed at the end (regen.sh checks start-up's)
HOST_NODES = os.environ.get("HOT_TEXT_HOST_NODES", "")
if HOST_NODES and not HOST_NODES.isdigit():
    fail("HOT_TEXT_HOST_NODES: want a node count, got %r" % HOST_NODES)

# LAYOUT-LDSO-ORDER: the interpreter's entry offset (e_entry of its ELF header) and the image offsets of
# everything above; rebase() moves them to this run's load base.
LDSO_ENTRY = 0
if ldso:
    with open(ldso, "rb") as f:
        head = f.read(64)
    if head[:4] != b"\x7fELF" or head[4] != 2 or struct.unpack_from("<H", head, 16)[0] != 3:
        fail("%s: not an ELF64 shared object" % ldso)
    LDSO_ENTRY = struct.unpack_from("<Q", head, 24)[0]
OFFSETS = [(d, dict(d)) for d in (names, emul, clocks, topo)]
BASE = [0]


def rebase(base):
    if base & 0xFFF or base <= 0:
        fail("%s: load base 0x%x from the entry stop is not a page start" % (image, base))
    BASE[0] = base
    for d, d0 in OFFSETS:
        d.clear()
        d.update({a + base: v for a, v in d0.items()})


def nodes_answer():
    """The allowed-node count the program is told: the virtual topology's. Without it, the host's:
    the simulated host's (HOT_TEXT_HOST_NODES), else None (the kernel answers)."""
    host = int(HOST_NODES) if HOST_NODES else None
    return VNODES if VIRTUAL_NODES else host


def answer_topology(kind):
    """At a topology entry's stop (header): answer get_mempolicy(MPOL_F_MEMS_ALLOWED) or the node
    read; any other system call runs."""
    if kind == "count":
        if reg("rdi") != NR_GET_MEMPOLICY or not reg("r9") & MPOL_F_MEMS_ALLOWED:
            return
        n = nodes_answer()
        if n is None:
            return
        mask, maxnode = reg("rdx"), reg("rcx")
        words = (maxnode - 1 + 63) // 64  # the kernel writes maxnode - 1 bits, in whole longs
        if n >= 64 or words < 1 or words > 1024:
            fail("get_mempolicy: a %d-node answer does not fit a mask of %d bits" % (n, maxnode - 1))
        if mask:
            gdb.selected_inferior().write_memory(mask, struct.pack("<%dQ" % words, (1 << n) - 1, *([0] * (words - 1))))
    elif not VIRTUAL_NODES and not HOST_NODES:
        return  # the host's node: the kernel answers
    gdb.execute("set $rax = 0")  # get_mempolicy succeeded; the node read: node 0
    leave_entry()
    TOPO_ANSWERS[kind] += 1

# The program's copy at a fixed-length path (argv[0] is the path gdb runs).
stage = tempfile.mkdtemp(prefix="niji-trace.", dir="/tmp")
prog = os.path.join(stage, "p")
shutil.copy(binp, prog)
env = sorted((k[len("HOT_TEXT_ENV_"):], v) for k, v in os.environ.items() if k.startswith("HOT_TEXT_ENV_"))
# `symbol-file` with no argument drops gdb's symbols of the program (addresses come from nm above): gdb reads them
# again for every fork child it follows, 7.7 G user instructions per child of a release `page_faults fork`.
for cmd in ["set confirm off", "set pagination off", "set breakpoint always-inserted on", "set startup-with-shell off",
            "set disable-randomization on", "file " + prog, "symbol-file", "set cwd /", "unset environment"] + \
           ["set environment %s=%s" % kv for kv in env]:
    gdb.execute(cmd, to_string=True)
# HOT_TEXT_FOLLOW_FORK=child (TIMING-COV-FORK-COW-FAULTS): trace the parent up to its first fork,
# then the child to its exit. `fork` does not copy the page tables of file-backed text, so a fork
# child faults on every 64 KiB text window its path touches; the parent's later path is not traced.
if os.environ.get("HOT_TEXT_FOLLOW_FORK") == "child":
    gdb.execute("set follow-fork-mode child")
# The program, its arguments, environment and cwd are settings of this inferior. Following a fork child makes the
# child's inferior current, which has none of them (gdb 15.1, probed: a later `starti` there runs the program with
# no arguments, the host's environment and cwd), so every run starts from this one (home_inferior()).
HOME_INFERIOR = gdb.selected_inferior().num


def home_inferior():
    """Select the inferior the settings above went to; drop the exited inferiors fork following left."""
    gdb.execute("inferior %d" % HOME_INFERIOR, to_string=True)
    for inf in gdb.inferiors():
        if inf.num != HOME_INFERIOR and inf.pid == 0:
            gdb.execute("remove-inferiors %d" % inf.num, to_string=True)

# With startup-with-shell off, gdb ignores `run < file > file` (HOT-ORDER-3: p_cat read an empty stdin
# and never reached fwrite), so the inferior inherits gdb's own stdin/stdout: point them at the files.
for fd, path, mode in ((0, stdin_path, os.O_RDONLY), (1, "/dev/null", os.O_WRONLY)):
    f = os.open(path, mode)
    os.dup2(f, fd)
    os.close(f)


def reg(name):
    return int(gdb.selected_frame().read_register(name)) & 0xFFFFFFFFFFFFFFFF


def answer(kind, cls):
    """Return from the CPU entry at pc with the virtual CPU's answer (its own code never runs)."""
    inf = gdb.selected_inferior()
    if kind == "cpuid":
        regs = cpuid(cls, reg("rdi") & 0xFFFFFFFF, reg("rsi") & 0xFFFFFFFF)
        inf.write_memory(reg("rdx"), struct.pack("<4I", *regs))
    else:
        gdb.execute("set $rax = %d" % CLASSES[cls][3])
    leave_entry()


def leave_entry():
    """Return from the entry at pc to its caller (the entry's own code never runs)."""
    inf = gdb.selected_inferior()
    sp = reg("rsp")
    ret = struct.unpack("<Q", bytes(inf.read_memory(sp, 8)))[0]
    gdb.execute("set $rsp = %d" % (sp + 8))
    gdb.execute("set $pc = %d" % ret)


def vdso_time_fns():
    """The vDSO's clock_gettime, gettimeofday and time: {address: kind} in this run's process."""
    if "vdso" in VCLOCK:
        return VCLOCK["vdso"]
    inf, fns = gdb.selected_inferior(), {}
    with open("/proc/%d/maps" % inf.pid) as f:
        span = next((ln.split()[0] for ln in f if ln.rstrip().endswith("[vdso]")), None)
    if span is not None:
        lo, hi = (int(x, 16) for x in span.split("-"))
        img = bytes(inf.read_memory(lo, hi - lo))
        phoff, phent, phnum = struct.unpack_from("<Q", img, 0x20)[0], *struct.unpack_from("<HH", img, 0x36)
        loads = [struct.unpack_from("<IIQQ", img, phoff + i * phent) for i in range(phnum)]
        vaddr = min(p[3] for p in loads if p[0] == 1)  # PT_LOAD
        with tempfile.NamedTemporaryFile(prefix="niji-vdso.", dir="/tmp") as t:
            t.write(img)
            t.flush()
            out = subprocess.run(["nm", "-D", "--defined-only", t.name], capture_output=True, text=True, check=True, env=nm_env).stdout
        for line in out.splitlines():
            p = line.split()
            name = p[-1].split("@")[0].removeprefix("__vdso_")  # nm -D writes the version: clock_gettime@@LINUX_2.6
            if len(p) == 3 and name in ("clock_gettime", "gettimeofday", "time"):
                fns[lo - vaddr + int(p[0], 16)] = name
        if not fns:
            fail("the vDSO at %s exports no clock_gettime, gettimeofday or time: the virtual clock cannot find them" % span)
    VCLOCK["vdso"] = fns
    return fns


def time_read(kind):
    """At a time entry's stop: (kind, args) when this call reads the time, else None (a vDSO call
    entry calling another vDSO function)."""
    if kind == "vcall":
        kind = vdso_time_fns().get(reg("rdi"))
        return None if kind is None else (kind, (reg("rsi"), reg("rdx")))
    if kind == "vtail1":  # f(a): the target is the last argument
        kind = vdso_time_fns().get(reg("rsi"))
        return None if kind is None else (kind, (reg("rdi"), 0))
    if kind == "vtail2":  # f(a, b)
        kind = vdso_time_fns().get(reg("rdx"))
        return None if kind is None else (kind, (reg("rdi"), reg("rsi")))
    return kind, (reg("rdi"), reg("rsi"))


def virtual_ns(clock):
    """The virtual clock `clock` (a clockid_t) after one more read, or None for an id it has not."""
    clock = clock & 0xFFFFFFFF
    if clock not in REALTIME_IDS and clock not in MONO_IDS:
        return None
    VCLOCK["ns"] += CLOCK_STEP_NS
    return VCLOCK["ns"] + (REALTIME0 if clock in REALTIME_IDS else MONO0)


def answer_time(kind, args):
    """Return from a time entry with the virtual clock's answer (header)."""
    inf = gdb.selected_inferior()
    if kind == "clock_gettime":
        ns = virtual_ns(args[0])
        if ns is None:
            return  # an id the virtual clock has not: the call runs (EINVAL)
        if args[1]:
            inf.write_memory(args[1], struct.pack("<qq", ns // 10**9, ns % 10**9))
        gdb.execute("set $rax = 0")
    elif kind == "gettimeofday":
        ns = virtual_ns(0)
        if args[0]:
            inf.write_memory(args[0], struct.pack("<qq", ns // 10**9, ns % 10**9 // 1000))
        if args[1]:
            inf.write_memory(args[1], struct.pack("<ii", 0, 0))
        gdb.execute("set $rax = 0")
    else:  # time
        sec = virtual_ns(0) // 10**9
        if args[0]:
            inf.write_memory(args[0], struct.pack("<q", sec))
        gdb.execute("set $rax = %d" % sec)
    leave_entry()


# HOT_TEXT_REDIRECT (canon_host.sh): `<host path>=<file>` joined by `:`. At the entry of each path
# system call below the tracer points the path argument at the file (copied below the stack pointer).
# A file `@run/<name>` is <name> in a directory the tracer empties before every run of the program
# (ruling #5223: the name-service cache region, so every run creates it, whatever the host's
# /dev/shm holds).
redirect = {}
run_dir = os.path.join(stage, "run")  # same length on every host: stage is mkdtemp's fixed-length name
for item in filter(None, os.environ.get("HOT_TEXT_REDIRECT", "").split(":")):
    k, _, v = item.partition("=")
    if v.startswith("@run/"):
        v = os.path.join(run_dir, v[len("@run/"):])
    redirect[k.encode()] = v.encode() + b"\0"
# open stat lstat access unlink openat newfstatat unlinkat faccessat statx faccessat2: the path argument's
# register (unlink too, so no failure path removes a host file the redirected open did not create).
PATH_ARG = {2: "rdi", 4: "rdi", 6: "rdi", 21: "rdi", 87: "rdi", 257: "rsi", 262: "rsi", 263: "rsi", 269: "rsi", 332: "rsi", 439: "rsi"}
NOT_SYSCALL = (1 << 64) - 1  # %orig_rax at a stop that is not a system call's (a breakpoint's trap)
CATCH = "catch syscall open stat lstat access unlink openat newfstatat unlinkat faccessat statx faccessat2"


# Host files a traced program may read besides the redirected ones: the residual inputs canon_host.sh
# prints digests of (message catalogs and locale.alias, zone files), the kernel's own files, and the
# program's scratch files. Any other path a probe opens, stats or unlinks (absent ones included: a
# host that has one runs another path) is host state the list would follow: the trace fails.
HOST_OK = (b"/usr/share/locale/", b"/usr/share/locale-langpack/", b"/usr/share/zoneinfo/", b"/proc/", b"/sys/", b"/dev/null", b"/dev/urandom", b"/tmp/", run_dir.encode() + b"/")
host_reads = set()


def read_path(addr):
    """The NUL-terminated path at addr, read a page at a time (never past the page it ends in)."""
    inf, p = gdb.selected_inferior(), b""
    while len(p) < 4096:
        n = 4096 - (addr + len(p)) % 4096
        part = bytes(inf.read_memory(addr + len(p), n))
        if b"\0" in part:
            return p + part.split(b"\0", 1)[0]
        p += part
    return p


def redirect_path():
    """At a path system call's entry stop: point its path at the tree's file when redirected."""
    r = PATH_ARG.get(reg("orig_rax"))
    if r is None:
        return
    inf = gdb.selected_inferior()
    p = read_path(reg(r))
    if p not in redirect:
        full = p if p.startswith(b"/") else b"/" + p  # cwd is /
        if not full.startswith(HOST_OK):
            host_reads.add(full.decode(errors="replace"))
        return
    new = redirect[p]
    at = (reg("rsp") - 4096 - len(new)) & ~15  # below the red zone, in the mapped stack
    inf.write_memory(at, new)
    gdb.execute("set $%s = %d" % (r, at))


# TRACE-INT3 (HOT-TRACER-INT3): the one-shot set is `int3` bytes the tracer writes into the process itself, not
# gdb breakpoints. gdb's cost of a breakpoint grows with the number it holds (creating 8,042 took 15.2 of a
# `page_faults true` trace's 17.0 CPU-s, growing about as k^2.3, and every stop walked them all:
# handoff/hot-tracer-cost.md), and a static program has thousands of functions. Each run (the `starti` stop: a
# static program's entry, or the interpreter's after rebase()) reads the first byte of every one-shot function
# and writes 0xcc there; only the per-call entries (CPU, clock, topology) and any address gdb itself holds a
# breakpoint at are gdb breakpoints. The trap of an armed byte reaches gdb as a SIGTRAP it has no breakpoint
# for (`handle SIGTRAP nopass`: the program never sees it), which gdb reports as a stop that is not a
# BreakpointEvent; the tracer checks the byte before pc is its 0xcc, writes the function's byte back, moves pc
# back onto it and counts the function. A one-shot function so stops once per run by construction:
#  * threads (all-stop): a second thread can trap on the same byte before the first stop is handled; every
#    address armed in this run is kept (EVER), and a thread that stops with pc-1 in it after its byte is back
#    is rewound only. A trap at an address never armed (the program's own int3, or a missed rewind) and a
#    thread rewound twice at one address fail the trace by name.
#  * system call stops (HOT_TEXT_REDIRECT's catchpoint): an armed byte at a system call stop's pc runs at the
#    next resume and is counted then, with nothing run between: the first-touch order is unchanged.
#  * fork (`catch fork`): a fork child is a copy, armed bytes included. HOT_TEXT_FOLLOW_FORK=child follows it
#    (its armed bytes are wanted) and gdb detaches the parent: at the fork stop, before the resume that
#    detaches it, the parent gets every still-armed byte back (read back: none is left 0xcc). A fork the trace
#    does not follow, or a vfork (one memory for both), would leave a process running int3 bytes nobody
#    handles: the trace fails by name. A follow-child run that sees no fork fails too, in every class run.
# Measured (HOT-TRACER-INT3, Zen 1 host, same products, every output byte-identical): user instructions of one test-form
# trace (1 class) 26.0-27.4 G -> 1.17-1.24 G; the build's 29 traces 972 G -> 57 G (probe traces 17-20x).
INT3 = b"\xcc"
SIGTRAP = "SIGTRAP"
ARMED = {}  # address -> its original byte: armed in this run, not hit yet
EVER = set()  # every address armed in this run
LAST = {"kind": None}  # the kind of the latest stop: "bp", "fork", "vfork", "trap" or "signal"
CATCH_FORK = {}  # catchpoint number -> "fork" / "vfork" (this run's)
gdb.execute("handle SIGTRAP stop print nopass", to_string=True)
FOLLOW_CHILD = os.environ.get("HOT_TEXT_FOLLOW_FORK") == "child"


def on_stop(event):
    """The kind of the stop: a gdb breakpoint's (the per-call entries, the catchpoints) or the tracer's own trap."""
    if isinstance(event, gdb.BreakpointEvent):
        kinds = [CATCH_FORK.get(bp.number) for bp in event.breakpoints]
        LAST["kind"] = next((k for k in kinds if k), "bp")
    elif isinstance(event, gdb.SignalEvent) and event.stop_signal != SIGTRAP:
        LAST["kind"] = "signal"
    else:
        LAST["kind"] = "trap"


gdb.events.stop.connect(on_stop)


def gdb_breakpoint_addrs():
    """The addresses gdb holds an enabled breakpoint at, its own internal ones included (an interpreter's
    shared-library event): an int3 byte there would be gdb's shadow byte, so these stay gdb breakpoints."""
    out = gdb.execute("maint info breakpoints", to_string=True)
    addrs = set()
    for line in out.splitlines():
        m = re.search(r"\s(?:y|y-)\s+(0x[0-9a-f]+)\s", line)
        if m:
            addrs.add(int(m.group(1), 16))
    return addrs


def arm(addrs):
    """Write int3 over the first byte of every address in `addrs` (in this run's process); return the ones left to
    gdb breakpoints (gdb already holds one there)."""
    inf = gdb.selected_inferior()
    held = gdb_breakpoint_addrs()
    ARMED.clear()
    EVER.clear()
    left = []
    for addr in addrs:
        if addr in held:
            left.append(addr)
            continue
        b = bytes(inf.read_memory(addr, 1))
        if b == INT3:
            fail("0x%x (%s) already starts with an int3 byte: the tracer cannot arm it" % (addr, "/".join(names.get(addr, ["?"]))))
        ARMED[addr] = b
        inf.write_memory(addr, INT3)
    EVER.update(ARMED)
    if left:
        sys.stderr.write("trace_gdb: %d one-shot function(s) left to gdb breakpoints (gdb holds one there)\n" % len(left))
    return left


def on_trap(pc, tid, rewound):
    """At the tracer's own trap (pc just past an armed byte): the byte back, pc onto it; the function's address
    when this is its first touch, else None."""
    at = pc - 1
    if at not in EVER:
        fail("a trap at 0x%x the tracer never armed (the program's own int3, or a missed rewind; pc 0x%x)" % (at, pc))
    if (tid, at) in rewound:
        fail("thread %s trapped twice at 0x%x (%s): its byte was not written back" % (tid, at, "/".join(names.get(at, ["?"]))))
    rewound.add((tid, at))
    inf = gdb.selected_inferior()
    first = at in ARMED
    if first:
        if bytes(inf.read_memory(at, 1)) != INT3:
            fail("the byte at 0x%x is not the tracer's int3 at its trap" % at)
        inf.write_memory(at, ARMED.pop(at))
    gdb.execute("set $pc = %d" % at)
    return at if first else None


def on_fork(kind):
    """At a fork catchpoint's stop, in the parent: give the parent its bytes back when gdb is to detach it."""
    if kind == "vfork":
        fail("a vfork: the child shares the parent's memory and its armed bytes; the tracer follows no vfork")
    if not FOLLOW_CHILD:
        fail("a fork the trace does not follow (HOT_TEXT_FOLLOW_FORK=child): the detached child would run armed bytes")
    inf = gdb.selected_inferior()
    for addr, b in ARMED.items():
        inf.write_memory(addr, b)
    left = [a for a in ARMED if bytes(inf.read_memory(a, 1)) == INT3]
    if left:
        fail("the fork parent keeps %d armed byte(s) after their restore (0x%x first)" % (len(left), left[0]))


def lib_base():
    """LAYOUT-DYN-TRACE (header): from the entry stop, run to the interpreter's link-map event that has the
    library mapped; return its load base (the start of its mapping at file offset 0)."""
    want = os.path.realpath(lib)
    gdb.execute("set stop-on-solib-events 1", to_string=True)
    try:
        for _ in range(64):
            with open("/proc/%d/maps" % gdb.selected_inferior().pid) as f:
                for ln in f:
                    p = ln.split()
                    if len(p) >= 6 and int(p[2], 16) == 0 and os.path.realpath(p[5]) == want:
                        return int(p[0].split("-")[0], 16)
            gdb.execute("continue", to_string=True)
            try:
                gdb.selected_frame()
            except gdb.error:
                fail("%s: the program ended before the interpreter mapped it" % lib)
        fail("%s: not mapped after 64 link-map events" % lib)
    finally:
        gdb.execute("set stop-on-solib-events 0", to_string=True)


def run_one(cls):
    """One run of the program on class `cls`: the function start addresses in first-touch order."""
    home_inferior()
    gdb.execute("starti", to_string=True)
    gdb.execute("set scheduler-locking on", to_string=True)  # one thread runs (header); gdb takes it with a process
    if ldso:
        rebase(int(gdb.selected_frame().pc()) - LDSO_ENTRY)
    elif lib:
        rebase(lib_base())
    VCLOCK.clear()
    VCLOCK.update(ns=0)
    every = set(clocks) | set(topo) | (set(emul) if cls != "host" else set())  # entries answered at every call
    made, bp_once = [], {}
    for addr in sorted(every):
        bp = gdb.Breakpoint("*0x%x" % addr, internal=True)
        bp.silent = True
        made.append(bp)
    CATCH_FORK.clear()
    for kind in ("fork", "vfork"):
        gdb.execute("catch " + kind, to_string=True)
        CATCH_FORK[gdb.breakpoints()[-1].number] = kind
    entry = int(gdb.selected_frame().pc())
    # The interpreter's entry is counted at this stop (below), so it is not armed; a static program's entry is
    # armed like every function and counted at its trap.
    for addr in arm([addr for addr in names if addr not in every and not (ldso and addr == entry)]):
        bp = gdb.Breakpoint("*0x%x" % addr, internal=True)  # gdb holds a breakpoint here: a one-shot of its own
        bp.silent = True
        made.append(bp)
        bp_once[addr] = bp
    if redirect:
        shutil.rmtree(run_dir, ignore_errors=True)
        os.mkdir(run_dir)
        gdb.execute(CATCH, to_string=True)
    hit, seen, in_call, rewound, forks = [], set(), set(), set(), 0
    if ldso:
        # Stopped at the entry (the starti stop, not a breakpoint's): it is the first function run.
        if entry not in names:
            fail("%s: no function at its entry (offset 0x%x)" % (ldso, LDSO_ENTRY))
        seen.add(entry)
        hit.append(entry)
    resumed = gdb.selected_thread().ptid  # the one thread let run; None: the fork child gdb follows
    gdb.execute("continue", to_string=True)
    while True:
        try:
            pc = int(gdb.selected_frame().pc())
        except gdb.error:
            break
        tid = gdb.selected_thread().ptid
        if resumed is not None and tid != resumed:
            fail("thread %s stopped while only thread %s was resumed: the first-touch order would follow thread timing" % (tid, resumed))
        kind = LAST["kind"]
        if kind == "trap":
            at = on_trap(pc, tid, rewound)
            if at is not None and at not in seen:
                seen.add(at)
                hit.append(at)
        elif kind in ("fork", "vfork"):
            on_fork(kind)
            forks += 1
        # A system call stop (the catchpoint) is told from a breakpoint by %orig_rax (the call's number at a
        # system call stop, -1 at a breakpoint's trap), never by the pc: the instruction after a `syscall` can be
        # a function's address (a label such as niji_machine_cancel_window_end) whose armed byte has not run yet
        # (it runs at the resume, and is counted then). Entry and return stops alternate per thread.
        elif redirect and reg("orig_rax") != NOT_SYSCALL and tid not in in_call:
            in_call.add(tid)
            redirect_path()
        elif redirect and tid in in_call:
            in_call.discard(tid)
        elif kind == "bp" and pc in names and pc not in seen:  # the per-call entries' first call; gdb-held one-shots
            seen.add(pc)
            hit.append(pc)
            if pc in bp_once:
                bp_once.pop(pc).enabled = False
        if kind != "bp":  # the answered entries are gdb breakpoints: a trap's or fork's pc is none of them
            pass
        elif pc in emul and cls != "host":
            answer(emul[pc], cls)
        elif pc in clocks and (not redirect or reg("orig_rax") == NOT_SYSCALL):  # its breakpoint, not a system call stop
            read = time_read(clocks[pc])
            if read is not None:
                if slow:
                    time.sleep(slow)
                answer_time(*read)
        elif pc in topo and (not redirect or reg("orig_rax") == NOT_SYSCALL):  # its breakpoint, not a system call stop
            answer_topology(topo[pc])
        resumed = None if kind == "fork" else gdb.selected_thread().ptid
        try:
            gdb.execute("continue", to_string=True)
        except gdb.error:
            break
    if FOLLOW_CHILD:
        # One line per run: a test reads it to see that every class run followed the child.
        report("class %s: %d fork(s) followed, %d functions" % (cls, forks, len(hit)))
        if not forks:
            fail("HOT_TEXT_FOLLOW_FORK=child, and the program never forked in the run of class %s" % cls)
    late = sorted(gdb_breakpoint_addrs() & EVER)  # one gdb set after arm() over an armed byte: its shadow was the int3
    if late:
        fail("gdb set breakpoint(s) of its own at armed address(es) during the run: %s" % " ".join("0x%x" % a for a in late[:8]))
    for bp in gdb.breakpoints() or ():  # the entries' and the catchpoints (gdb lists internal breakpoints too)
        if bp.is_valid():
            bp.delete()
    for bp in made:
        if bp.is_valid():
            bp.delete()
    if image:  # offsets in the image: the same in every run, whatever the base
        hit = [a - BASE[0] for a in hit]
    return hit


def merge(runs):
    """The first run's order; a function only a later run touched goes right after the function that
    run touched before it (or first, when it is that run's first), in that run's order."""
    order = list(runs[0])
    at = {a: i for i, a in enumerate(order)}
    for run in runs[1:]:
        prev = None
        for a in run:
            if a not in at:
                i = 0 if prev is None else order.index(prev) + 1
                order.insert(i, a)
                at = {x: k for k, x in enumerate(order)}
            prev = a
    return order


runs = [run_one(c) for c in classes]
# TRACE-INT3: every run starts where the first did (its entry); a run that does not ran without its one-shot
# bytes armed.
for c, r in zip(classes[1:], runs[1:]):
    if r[:1] != runs[0][:1]:
        fail("class %s: its run did not start at the function the first run started at (one-shot bytes not armed)" % c)
report("node count answered %d times, node read %d times" % (TOPO_ANSWERS["count"], TOPO_ANSWERS["read"]))
shutil.rmtree(stage, ignore_errors=True)
if host_reads:
    fail("the program read host files the tree does not supply (canon_host.sh): %s" % " ".join(sorted(host_reads)))
# The virtual CPU reached the program: a class with AVX2 and one without never run the same code
# (start-up reads XCR0 only when CPUID shows OSXSAVE and AVX). Equal runs mean the program saw one CPU,
# the host's, and the list would follow it.
# LAYOUT-LDSO-ORDER: not for the interpreter, whose start-up chooses no code by CPU class (its CPU entries
# are still answered); the same interpreter trace on two hosts is the check (handoff/LAYOUT-LDSO-ORDER.md).
if virtual and not ldso and not os.environ.get("HOT_TEXT_CLASS_FREE"):
    for a in classes:
        for b in classes:
            if CLASSES[a][1] & L7B_V3 and not CLASSES[b][1] & L7B_V3 and runs[classes.index(a)] == runs[classes.index(b)]:
                fail("classes %s and %s ran the same functions: the program did not see the virtual CPU" % (a, b))
out_names = OFFSETS[0][1] if image else names
with open(out_path, "w") as f:
    for addr in merge(runs):
        for n in out_names.get(addr, []):
            f.write(n + "\n")
# GATE-HONEST-METRICS (#8133): HOT_TEXT_ADDRS=<file> also writes the entry address of every function that ran
# (hex, one per line, the order above), so a test can check where each lies in the traced program's link map
# without mapping names back (a local name can be defined twice).
if os.environ.get("HOT_TEXT_ADDRS"):
    with open(os.environ["HOT_TEXT_ADDRS"], "w") as f:
        for addr in merge(runs):
            f.write("%x\n" % addr)
