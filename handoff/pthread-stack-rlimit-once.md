# PTHREAD-STACK-RLIMIT-ONCE: handoff (shift 1 -> 2)

Branch `task/pthread-stack-rlimit-once`, role n1 on keke (EPYC 7551, the CPU of the `startup_instr_c` row).
Shift 1 head: the WIP commit carrying this note. **The code is not compiled yet.**

## Done (WIP commit, uncompiled)
- `crates/boundary/src/thread.rs`: `read_at_start()` reads `RLIMIT_STACK` once (`ask_default_stack`); `default_stack()`
  reads lazily only when the start code did not run (hosted tests). `no_huge_pages()` (D-22.9) takes the kernel
  version from the vDSO's `Linux` note (`sys::vdso_linux_version`), `uname` only without one.
- `crates/boundary/src/runtime.rs`: `crate::thread::read_at_start()` after `heap::read_at_start()` in both starts.
- `crates/kernel/src/vdso.rs`: `linux_version(image)` + `linux_note` (PT_NOTE walk, name "Linux\0", type 0, 4-byte desc).
- `crates/boundary/src/sys.rs`: `vdso_linux_version()` (recorded base only, never /proc/self/auxv).
- `crates/rt/src/thread.rs`: `stack_needs_nohugepage_code(code)` + asserts in the existing nohugepage test.
- Decision id reserved: **D-22.31** (row not written yet; goes in plan/07-decisions/s22-threads.md).

## Evidence (black box, keke; scripts and traces in the scratch dir `work/PTHREAD-STACK-RLIMIT-ONCE` on keke)
- Stock 2.39, dynamic and static: one `prlimit64(RLIMIT_STACK)` before main; no rlimit or uname call from
  `pthread_create`/attr calls; after `setrlimit(RLIMIT_STACK, 1 MiB)` new threads still get 8 MiB.
- libniji base (origin/next c356487b9): dynamic start already makes `uname` before main (init_initial's mapping asks
  D-22.9), static makes it at the first `pthread_create`; `prlimit64(RLIMIT_STACK)` at the first default-attr use;
  after `setrlimit` new threads get 1 MiB (differs from stock; the fix aligns with stock and with D-22.9's text).
- So the expected start-up effect: **dynamic start +1 prlimit64 -1 uname = 0 calls** (DYN-START-RING bounds hold);
  **static start +1 call**. User instructions: unmeasured (`startup_instr_c` limit 2237 vs 2235 measured: 2 of headroom,
  so a rise is likely a RULING NEEDED with numbers: measure with `cargo xtask bench --compare --counters` on keke).
- vDSO note probe (keke, mei, shiki, kernel 6.8.0-15x): note "Linux" type 0 = 0x0006080c (6.8.12); major.minor
  agree with uname.
- chrony 4.6.1 (Debian source, built on keke: `work/PTHREAD-STACK-RLIMIT-ONCE/chrony/src/chronyd.bin`, FEAT_SCFILTER=1)
  allow-list has uname, madvise, mprotect, clone, clone3, rseq, getrlimit(97), set_robust_list, rt_sig*; NOT
  prlimit64, NOT sched_getaffinity/sched_getscheduler/sched_getparam.

## Sweep findings (item 2)
- FIXED here: prlimit64 (default stack), uname (D-22.9).
- OPEN, needs a decision: libniji's `pthread_getattr_np` issues `sched_getscheduler` + `sched_getparam` every call;
  stock issues none there (only `sched_getaffinity`, as libniji). Stock reports a per-thread record (SCHED_OTHER/0 until
  set through pthread API; stale after `sched_setscheduler`; new threads start from the creator's record;
  `pthread_getschedparam` asks the kernel once when nothing is recorded). Spec §22.2 says "actual attributes".
  Recommendation: RULING NEEDED (record-based, no calls, as stock) or a follow-up story; do not do it silently.
- INFORMATIONAL (stock does the same): getattr_np on the initial thread reads /proc/self/maps + prlimit64;
  sysconf(_SC_NPROCESSORS_ONLN) reads /sys/devices/system/cpu/online. libniji's printf path does an ioctl stock
  does not (stdio, not thread/allocator; check before reporting).

## Next steps (in order)
1. Sync (`sync_role.sh --story PTHREAD-STACK-RLIMIT-ONCE --base origin/next`), build (`cargo xtask so` as job
   `pthread-stack-rlimit-once-so2`), rerun `niji_probe.sh fix` on keke (compare with `niji_probe.sh base` output:
   no prlimit64/uname after the first getppid; setrl mode prints 8388608).
2. Tests: extend `k_vdso` (crates/boundary/tests/appendix_a_primitives.rs) to check `vdso::linux_version` against
   uname major.minor; extend `vdso_parser_rejects_damage` (crates/kernel/tests/kernel_types.rs) for a damaged note.
   Seccomp consumer test: extend `heap_meta_products::the_heap_grows_under_the_openssh_preauth_filter` or add a
   products test (filter KILL_PROCESS on prlimit64 and uname, then pthread_create + attr_init/getstacksize +
   setrlimit-then-create default 8 MiB); show it fails on base. TESTS: line in the commit if a new file.
3. D-22.31 row; amend D-22.9 (uname -> vDSO note); release note docs/release-notes.d/PTHREAD-STACK-RLIMIT-ONCE.md.
4. Measure startup_instr_c (base vs branch, keke) and the static start-up syscall count; RULING NEEDED if a bound rises.
5. Plants (docs/plants.md lines): drop the start-up call; make default_stack ignore the start value; break linux_note.
6. Gate (`cargo xtask affected --run`), §9 jobs (`cargo xtask test`; FULL_PROFILE so + hot_text_products), chrony
   `chronyd -d -F 1 -q` against the products (may need unshare -r; say why not if impossible).
