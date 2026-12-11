# STATIC-MALLOC-REALLOC-KEY-2 (handoff): the static route keyed on `realloc`, proved; gate2's setloc red explained

Branch `task/static-malloc-realloc-key-2` = `task/static-malloc-realloc-key` 359ae8d57 (no code change in this run) +
this note, the plants results and the report. Base: merge base next e0ec02283 (primed on shiki as
`~/wl/src/e0ec02283...`; its fast products `~/wl/products/e0ec02283...`). Role shiki:~/w/sh4 (Haswell-EP). Design,
decisions and behaviour table: handoff/STATIC-MALLOC-REALLOC-KEY.md (D-X.220), unchanged.

## Step 0
clippy and `cargo xtask static` on the inherited head 359ae8d57: both rc 0 (shiki).

## Why gate2 (mei) read setloc +23 WORSE (coordinator note 12-10T20:14Z)
Tools (scratch, copies in shiki `~/work/STATIC-MALLOC-REALLOC-KEY-2/`): `count.c` (instr_row's child: fork, pipe,
user-mode counter enabled on exec, same argv/env, exec name of the same length as `/proc/self/exe`; optional
ADDR_NO_RANDOMIZE), `launch.c` + `trace.py` (gdb single-step from the exec to exit, one pc per instruction, rep
iterations folded), `agg.py` (per-function counts via nm, `.llvm.<hash>` suffixes dropped), `dist.py`. Programs: the
startup-pair's own unpadded pair, `target/niji/bench/pair/{base,head}-pad0x0/cbench_startup`. Jobs
static-malloc-realloc-key-2-trace and -rand.
* **Exact, randomization off** (5 children each): setlocale 54084 (one base child 54085) vs 54084; printf 58627 vs
  58626; wctype 54564 vs 54563; true 2214 vs 2214. Head is never above base.
* **gdb trace, setlocale**: base 54055, head 54055 instructions; every function's count is equal (the only names that
  differ are `.llvm.<hash>` suffixes of intern_name_locked, setlocale_env, publish_global, same counts). So on this
  head there is no added instruction at all: neither chain code nor part L (L belonged to the link-route head
  3747d2be4 that STATIC-MALLOC-PROFILE traced).
* **Where the spread comes from**: four randomized gdb traces of the SAME base program differ from its fixed trace by
  +5, 0, -18, +19, all in `niji_machine_copy_avx2`/`move_avx2` (memcpy/memmove: -18..+13) and `fill_avx2` (memset:
  +6): their instruction counts follow the alignment of randomized stack and heap buffers.
* **200 randomized children per side, interleaved**: base and head have the same value set (setloc 54067, 54072,
  54084, 54090, 54099, 54104, 54117, ...), min 54067 both, max 54117 both; medians 54090 vs 54098 from frequencies
  alone (printf medians 58641 vs 58633, wctype 54578 vs 54569: head lower there). startup-pair's verdict (median of
  5 rounds' min-of-5 above the base's max) can therefore go WORSE on equal code: gate2's base 54071/54071/54076 vs
  head 54071/54094/54103 is that. The same pair on shiki (job -pair): setloc +0, printf -1, wctype +10, c +0, ok.
* No bound raised, no row ignored. Tooling suggestion flagged (#10359): count startup-pair's children with
  ADDR_NO_RANDOMIZE (exact), report randomized rows only.

## Jobs (shiki, head 359ae8d57 code)
* static-malloc-realloc-key-2-gate (script ~/work/STATIC-MALLOC-REALLOC-KEY-2/gate.sh, every step runs, rc per step):
  precheck 0, `affected --run` 0, `cargo xtask test` 0, startup-pair 0, bench --compare --counters cbench_malloc 0,
  static per-call base vs head 0, full-profile so 0, full-profile hot_text_products 0 (40 passed). Failed: none.
  * startup-pair (5 rounds, base e0ec02283): c +0, printf -1, setloc +0, wctype -1, kinstr_c -2318, ok.
  * Per-call, same build static vs dynamic (instr/op): realloc_null_24 146.2 / 145.1, realloc_within_usable 194.2 /
    193.2, realloc_moving 425.4 / 424.4, malloc_free_64 121.2 / 121.1: the static `realloc` thunk's +1 per call, as
    designed; malloc/free +0.
  * Static per-call against the base's products: head <= base on every cbench_malloc row (malloc_free -1.98,
    realloc_null_24 -1.00, ...). NOT a gain of this story: the wl-built base products (`~/wl/src/e0ec02283...`,
    plain `cargo xtask so`) read `heap::DEBUG` at the entry of `__libc_malloc`, `__libc_free` and `realloc`
    through a GOT-relaxed `mov $sym,%rax; mov 0x30(%rax),%eax` (2), the head with one `mov sym+0x30(%rip),%eax`;
    leg 3 found next's tree build on mei with the 1-instruction form (identical to the branch). Same toolchain and
    flags; the crate hashes differ, so a codegen-unit placement difference is the likely cause (not chased). This
    one instruction is also printf's and wctype's -1 (one malloc each); setloc calls no allocator entry.
  * layout-bins vs base: every member in the same bin; one size change, bin 0 61303 -> 61313 bytes (+10):
    `stdio::new_slot` 796 -> 806, the T22 fallback arm (`routed_reserve`, already `#[cold] #[inline(never)]`; the
    +10 is its call site). Window bin 0 64072 of 64512 (WARN under 1%, headroom 440). Other diffs are `.llvm.`/crate
    hash renames only.
  * hot_text_products (full profile): dynamic empty main 12297 of 12492 user instructions (Haswell-EP), ok.
* static-malloc-realloc-key-2-plants: 3 plants, 3 CAUGHT (handoff/STATIC-MALLOC-REALLOC-KEY-2-plants.txt).
* static-malloc-realloc-key-2-pair (startup-pair, first run, setloc +0 ok), -trace, -rand: the evidence above.

## Open
* mei's own trace not rerun (mei is not this run's host); the mechanism is the same kind (gate2's base and head share
  the minimum 54071).
* keke fast dyn empty main ratio: not run (no role on keke); libc.so.6 allocator code identical to next (leg 3).

## Not to redo
The trace tooling above; the exact setloc diff (+0); the plants (3/3 CAUGHT on shiki).

## Exact next step
None for this story: hand-back COMPLETE (branch carries task/static-malloc-realloc-key's code unchanged). If the
train's startup-pair goes WORSE on a row by the median alone (equal minimum), it is the randomized copy/fill
spread above; the exact check is `count <dir> setlocale 5 1` (randomization off) on both programs.
