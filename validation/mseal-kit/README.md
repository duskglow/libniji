# Sealing measurement kit

What sealing the trusted locale files (D-X.286, `crates/boundary/src/trusted.rs`) costs a process on the kernel it
runs on: user and kernel instructions and system calls per process that loads 1, 2 and 3 locale categories
(`LC_CTYPE`, `LC_COLLATE`, `LC_TIME`), `LC_ALL` and `setlocale(LC_ALL, "")` (`env`: all 12 categories from the
environment), with sealing on and off.

The bar, stated before measuring (the first output line, `BAR:`): sealing may add at most `MSEAL_BAR` (default
300) user instructions per `setlocale` call; each row's `VERDICT` divides `on - no` by its calls.

* `run.sh [--force-gate] [--check prctl] [--runs N] SRC WORK`: copies the libniji tree `SRC` into `WORK/tree`, adds the kit's switch
  to the copy (`NIJI_SEAL_KIT=no` turns sealing off for the process; the products of the tree itself have no
  switch), builds it (`cargo xtask so`), compiles `mseal_kit.c` with `${CC:-cc}` and counts it, started through
  the copy's loader.
* Output lines: `COUNT n=<categories> seal=<on|no> instr_u_mean=<mean of N runs> (locale files mapped: K)` (`perf
  stat -e instructions:u,instructions:k`; the kernel count needs `perf_event_paranoid` 1 or lower; without a usable perf, `wall_ns_per_process=` over N runs), `SYSCALLS ...` (one process
  under `strace -f -c`: openat, read, fstatfs, prctl, mseal, close and the total). Counted at a fixed layout
  (`setarch -R`). Not under valgrind: it hides the vDSO from its guest, so the version gate finds no kernel and
  nothing is sealed.
* The cost of sealing is `on - no` per row. The `locale files mapped` count says what a row measured: a locale whose
  categories sit in one archive maps one file for all of them; set `LOCALE=` to a locale installed as a directory of
  category files (C.UTF-8 on Debian-based systems) to see 1, 2 and 3.
* Needs: a C compiler, the Rust toolchain libniji builds with, a kernel from Linux 6.10 for the real cost, and no
  seccomp filter on the shell (with a filter, sealing is off and the rows measure the check alone). `perf`,
  `strace` and `setarch` are optional.
* `--force-gate` (for hosts before 6.10 only): seals from Linux 3.0, so the check runs and `mseal` fails with
  `ENOSYS` once; it measures the check without the kernel's sealing.
* `--check prctl`: the copy's seccomp check asks `PR_GET_SECCOMP` alone instead of reading
  `/proc/thread-self/status` first; the two runs compare the checks.

Example (a Yohane 6.12 image, unfiltered; `$SRC` is the libniji source tree of the head to measure):

    sh "$SRC/validation/mseal-kit/run.sh" --runs 1000 "$SRC" /var/tmp/mseal-kit 2>&1 | tee /var/tmp/mseal-kit.log
    sh "$SRC/validation/mseal-kit/run.sh" --check prctl --runs 1000 "$SRC" /var/tmp/mseal-kit-prctl 2>&1 |
      tee /var/tmp/mseal-kit-prctl.log
