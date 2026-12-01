# Syscall sweep

Which system calls each exported wrapper issues on x86_64, the reference C library against libniji. Built for
seccomp-filtered programs, whose allowlists are written against the reference's call numbers.

Clean room: the reference is observed only as a black box. `probes.c` calls public interfaces only (man-pages,
POSIX); `run.py` runs it under strace against each library and compares the call names. No C library source,
header text beyond ordinary compilation, disassembly or debugger is used.

```
tools/syscall_sweep/run.py --niji target/niji --out DIR [--only a,b] [--repeat 3] [--enosys 435,316]
tools/syscall_sweep/window.py DIR PROBE [ref|niji]     # one probe's traced windows, with arguments
```

* One probe per function (`./probes --list`). Raw marker writes split each run into window 1 (first call in the
  process: first-use calls show here) and window 2 (an ordinary repeat). Other threads and processes are compared
  per task, in creation order; a process's calls after its own execve are not counted.
* libniji runs the same binary through its `ld-linux-x86-64.so.2 --library-path`. Start-up (execve to the first
  marker) is measured once, apart, with libniji's loader as PT_INTERP.
* `report.md`: one row per differing window. Kind A: libniji issues a call the reference does not (an allowlist
  written for the reference kills or fails it); B: libniji omits a call; C: same calls, other counts or order.
* `--enosys`: a seccomp filter makes those call numbers fail with ENOSYS, as a container profile does, so the
  traces show whether each library falls back.
* Needs gcc and strace; runs about 320 probes x 2 libraries x 3 repeats in under two minutes. Not part of the gate.
