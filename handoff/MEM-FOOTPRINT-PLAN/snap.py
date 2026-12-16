#!/usr/bin/env python3
"""Stop a program at its first sleep syscall (or at exit) and attribute its anonymous pages.

usage: snap.py [--seg] -- argv...
Black-box: reads only the kernel's view (/proc/<pid>/smaps, pagemap, mem) of a traced child.
--seg: decode libniji's first heap segment (the anonymous mapping with a slab head layout).
"""
import ctypes, os, struct, sys

libc = ctypes.CDLL(None, use_errno=True)
libc.ptrace.restype = ctypes.c_long
libc.ptrace.argtypes = [ctypes.c_long, ctypes.c_long, ctypes.c_void_p, ctypes.c_void_p]
TRACEME, PEEKUSER, CONT, SYSCALL, SETOPTIONS, KILL = 0, 3, 7, 24, 0x4200, 8
O_TRACESYSGOOD, O_TRACEEXIT = 1, 0x40
EV_EXIT = 6
SLEEPS = {35, 230}  # nanosleep, clock_nanosleep
PAGE = 4096


def maps(pid):
    out, cur = [], None
    for line in open(f"/proc/{pid}/smaps"):
        f = line.split()
        if "-" in f[0] and len(f) >= 5 and ":" not in f[0]:
            lo, hi = (int(x, 16) for x in f[0].split("-"))
            cur = {"lo": lo, "hi": hi, "perm": f[1], "path": f[5] if len(f) > 5 else "", "k": {}}
            out.append(cur)
        elif f[0].endswith(":") and len(f) >= 2 and f[1].isdigit():
            cur["k"][f[0][:-1]] = int(f[1])
    return out


def pages(pid, lo, hi):
    """Per page: (present, nonzero content)."""
    n = (hi - lo) // PAGE
    with open(f"/proc/{pid}/pagemap", "rb") as pm:
        pm.seek(lo // PAGE * 8)
        ents = struct.unpack(f"{n}Q", pm.read(n * 8))
    res = []
    with open(f"/proc/{pid}/mem", "rb") as mem:
        for i, e in enumerate(ents):
            present = bool(e >> 63 & 1)
            nz = False
            if present:
                mem.seek(lo + i * PAGE)
                try:
                    nz = any(mem.read(PAGE))
                except OSError:
                    nz = False
            res.append((present, nz))
    return res


def readq(pid, addr, n):
    with open(f"/proc/{pid}/mem", "rb") as mem:
        mem.seek(addr)
        return struct.unpack(f"{n}Q", mem.read(8 * n))


def report(pid, seg):
    tot = {"Rss": 0, "Private_Dirty": 0, "Anonymous": 0}
    print(f"{'mapping':<44} {'perm':4} {'size':>7} {'rss':>6} {'pdirty':>6} {'anon':>6} {'nz_pg':>5} {'zero_pg':>7}")
    for m in maps(pid):
        k = m["k"]
        for x in tot:
            tot[x] += k.get(x, 0)
        if k.get("Private_Dirty", 0) == 0 and k.get("Anonymous", 0) == 0:
            continue
        nz = zp = 0
        if m["perm"].startswith("rw") and m["path"] in ("", "[heap]", "[stack]") or m["path"].startswith("[anon"):
            pg = pages(pid, m["lo"], m["hi"])
            nz = sum(1 for p, z in pg if p and z)
            zp = sum(1 for p, z in pg if p and not z)
            m["pg"] = pg
        name = (m["path"] or "[anon]")[-30:]
        print(f"{name:<30} {m['lo']:#014x} {m['perm']:4} {(m['hi']-m['lo'])//1024:>7} {k.get('Rss',0):>6} {k.get('Private_Dirty',0):>6} {k.get('Anonymous',0):>6} {nz:>5} {zp:>7}")
        if seg and "pg" in m and m["hi"] - m["lo"] >= (4 << 20) and m["path"] == "":
            segment(pid, m)
    print(f"TOTAL kB rss {tot['Rss']} private_dirty {tot['Private_Dirty']} anonymous {tot['Anonymous']}")


def segment(pid, m):
    lo, pg = m["lo"], m["pg"]
    META, SLAB = 256 << 10, 256 << 10
    used = lambda a, b: sum(1 for p, _ in pg[(a - lo) // PAGE:(b - lo) // PAGE] if p)
    print(f"  segment {lo:#x}: head page {used(lo, lo + PAGE)} pg, bitmaps {used(lo + PAGE, lo + META)} pg")
    nslabs = (m["hi"] - lo - META) // SLAB
    for i in range(nslabs):
        h = readq(pid, lo + 64 * (1 + i), 8)
        cls = (h[0] & 0xff) - 1
        size = h[6] >> 45 & ((1 << 17) - 1)
        front = h[7] >> 40
        a = lo + META + i * SLAB
        u = used(a, a + SLAB)
        if u or cls >= 0:
            print(f"  slab {i:2} class {cls:3} size {size:6} owner {'cache' if h[1] else 'shard':5} in_use {h[2]:5} front {front:7} resident_pg {u:3}")


def main():
    args = sys.argv[1:]
    seg = "--seg" in args
    argv = args[args.index("--") + 1:]
    pid = os.fork()
    if pid == 0:
        libc.ptrace(TRACEME, 0, None, None)
        os.kill(os.getpid(), 19)
        os.execvp(argv[0], argv)
    os.waitpid(pid, 0)
    libc.ptrace(SETOPTIONS, pid, None, ctypes.c_void_p(O_TRACESYSGOOD | O_TRACEEXIT))
    libc.ptrace(SYSCALL, pid, None, None)
    entering = True
    while True:
        _, st = os.waitpid(pid, 0)
        if os.WIFEXITED(st) or os.WIFSIGNALED(st):
            print("exited before a stop point"); return
        sig = os.WSTOPSIG(st)
        if sig == (5 | 0x80):
            if entering:
                nr = libc.ptrace(PEEKUSER, pid, ctypes.c_void_p(15 * 8), None)
                if nr in SLEEPS:
                    print(f"stop: entry of syscall {nr}"); report(pid, seg)
                    libc.ptrace(KILL, pid, None, None); os.waitpid(pid, 0); return
            entering = not entering
            libc.ptrace(SYSCALL, pid, None, None)
        elif st >> 16 == EV_EXIT:
            print("stop: exit"); report(pid, seg)
            libc.ptrace(CONT, pid, None, None); os.waitpid(pid, 0); return
        else:
            libc.ptrace(SYSCALL, pid, None, ctypes.c_void_p(sig if sig != 5 else 0))


main()
