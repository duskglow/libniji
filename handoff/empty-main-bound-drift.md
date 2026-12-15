# EMPTY-MAIN-BOUND-DRIFT (leg 1: attribution), branch task/empty-main-bound-drift

Base and head: origin/next c43f65bf4; this leg only measured (no code change, nothing to land yet).

## Attribution (done; do not redo)

The bound was set by DL-LAZY-START-COST (4de94151b, landed with merge 6b761cb1e): Zen 1 fast 128,996 / 95,828 =
13462, limit 13467 = 129,051 user instructions. Since then three merges changed loader or libc.so.6 code. Each was
built on mei (Skylake-SP, fast products, `cargo xtask so` in one RAM tree) and the test's exact program was counted
(its link, `oracle/exec_instr.c`, 21 runs, every run identical; reference 101,501 in all four):

| merge | landing | user instr (perf) | delta | callgrind delta |
| 6b761cb1e | dl-lazy-start-cost-4 (bound set) | 129,292 | | (30,584 total) |
| 36dae9f42 | loader-files-trust-4 | 129,532 | +240 | +227 |
| fc29c9a68 | loader-cache-soname-3 | 129,749 | +217 | +238 |
| 4e754dc9b | start-writable-layout-3 (= products of head c43f65bf4) | 129,716 | -33 | 0 |

On mei next passes (12780 against 13182). On the Zen 1 host (keke) next reads 129,531 (locale-files-trust-8-nextbase2,
95,828 reference: 13518), so Zen 1 needs at least -480 user instructions to pass at 13467. Keke's other 12-15 gate logs
read 129,102 to 129,524 on story branches. mei shows no environment effect: CPU affinity (1 to 48 CPUs) and cwd give the same
129,292. The count on keke at 6b761cb1e itself was not measured, so how much of keke's +535 came before the two
trust merges is unknown (mei's matching delta is +424).

Per function (callgrind, exact; scripts below):
- loader-files-trust-4 (+227): `niji_ld_start` +153: `aux.get(AT_UID)` and `aux.get(AT_EUID)` (entry.rs ~277) are two
  more full linear scans of the auxiliary vector, on top of `Auxv::from_words` rescans at lines 256, 274, 308, 312 and
  the gets for AT_RANDOM, AT_SECURE, AT_SYSINFO_EHDR, AT_ENTRY, AT_EXECFN. `entry::run` +34 (keep_program_name etc.),
  `trusted::system_file` +34 (trust_facts loads, open_trusted when the preload file is absent).
- loader-cache-soname-3 (+238): `niji_machine_memmove` +92, `image::open_start` +67, `link::link::{closure#12}` +65.
  On the measured path (libc.so.6 found through LD_LIBRARY_PATH, `Via::Listed`) the new checks short-circuit, so this
  is the new wrapper `open_start` -> `open_start_in` returning `Found` (a large enum) by value one more time, plus
  `Bind` and the out-parameter `st`. It is waste, not the feature's cost.

The brief's premise counted the trust files cost (+227..+300) as an accepted feature cost. Per function, most of
it is waste on this path: ~150 of loader-files-trust-4's +227 is repeated auxv scanning, and all of
loader-cache-soname-3's +238 is moving data on a path whose checks do nothing.

## Exact next step (leg 2)

1. Extend the pillar: give `niji_kernel::auxv::Auxv` (crates/kernel/src/auxv.rs) a one-pass multi-key read (e.g.
   `pick<const N>(&self, keys: [u64; N]) -> [Option<u64>; N]`). In `niji_ld_start` build the `Auxv` once and read
   AT_RANDOM, AT_SECURE, AT_UID, AT_EUID in one pass, and after the secure move read AT_SYSINFO_EHDR, AT_ENTRY,
   AT_EXECFN in one pass. `words` is already bounded at AT_NULL by `auxv_len`, so an unchecked constructor can skip
   from_words' rescan. Expected: most of the +153.
2. loader-cache-soname-3: keep `Found` in place. Either do the soname/mode check inside `open_start_in` (one
   function, the check before returning), or `#[inline(always)]` the inner function so the result is not copied.
   Same for `open_candidate`. Check `link::{closure#12}` (try_open) for the `Bind` copy. Expected: ~+200 back.
3. Count after each step with cgattr.sh (exact, callgrind) and attr.sh (perf, the test's counter), base 6b761cb1e and
   head. If Zen 1 still reads over 129,051 after both, RULING NEEDED with the numbers: the remaining accepted
   trust cost (about +75: preload open through `open_trusted`, trust facts) against the bound. Never loosen the row.
   If the run can, measure on keke at 6b761cb1e and head (the 128,996 was a branch head, not the merge).
4. Then: start-up code, so §9 applies: final gate plus `cargo xtask test` and
   `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products`,
   plants for the pick primitive and the moved checks, release counts (§11).

## Tools (mei, ~/work/EMPTY-MAIN-BOUND-DRIFT/)

trees/<sha> (git archive of each merge), attr.sh (build each tree in /mnt/zram/claude/EMPTY-MAIN-BOUND-DRIFT/build,
count with exec_instr, keep products in out2/), cgattr.sh (callgrind per function; libc.so.6 found through
`-rpath` so valgrind's launcher never sees LD_LIBRARY_PATH; with it, the host's interpreter loads libniji's libc and
asserts), cgdiff.py (per-function deltas). Traps: (a) `rsync -a` of a git archive keeps commit-time mtimes, so cargo
rebuilds nothing; use `rsync -rlpc`. (b) perf sampling (`-c 97`) was throttled to ~800 samples: useless here.

## Jobs (mei)

embd-attr2 (counts per merge, valid), embd-cgattr (callgrind per merge), embd-envprobe (affinity/cwd: no effect).
Superseded: embd-attr (stale build: mtime trap), embd-perfattr (throttled sampling).
