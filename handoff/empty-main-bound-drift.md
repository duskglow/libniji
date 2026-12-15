# EMPTY-MAIN-BOUND-DRIFT (legs 1-2), branch task/empty-main-bound-drift

Base c43f65bf4 (origin/next when the run started; next has since gained only BUILD-MODES-NOT-UMASK). Code commit
6a78142ff; the head is the commit that adds this note and the report.

## Attribution (leg 1, commit 4ba4c6609; done, do not redo)

Each loader landing since the bound was set, counted on mei (Skylake-SP, the test's exact program, perf user
instructions / callgrind): loader-files-trust-4 (36dae9f42) +240 / +227, of which about 150 was repeated auxiliary-vector
scans in `niji_ld_start` (waste); loader-cache-soname-3 (fc29c9a68) +217 / +238, all of it `Found` moved through
the new `open_start` wrapper on a path where its checks short-circuit (waste); start-writable-layout-3 (4e754dc9b)
-33 / 0. So most of the cost counted as an accepted trust-file feature cost was waste, removed by leg 2. The
remaining accepted trust cost is about +75 (preload open through `open_trusted`, trust facts). Zen 1 (keke) read
129,531 against its 129,051 limit; its count at the bound's merge was not measured.

## What leg 2 did (done; do not redo)

- `niji_kernel::auxv::AuxIndex` + `AuxRead` (extend the pillar, §19): one pass over the vector notes each key's
  first pair (keys below 64, `u8` pair numbers); keys >= 64 and keys first seen past pair 255 fall back to
  `Auxv::get`'s scan, so every answer is `Auxv::get`'s by construction (test `aux_index_answers_as_auxv` compares
  all keys 0..80 plus large ones over five vectors). `start::secure`, `start::program`, `Arch::page_size` take
  `&impl AuxRead`; `Arch::features` still takes `&Auxv` (test impls override it).
- `niji_ld_start` builds one `AuxIndex`; secure mode reads the moved vector again (the move may overwrite `first`).
- `open_start`: the wrapper is gone. The binding guard runs where a candidate is accepted (Mapped: its `dynm`;
  Unmapped: no soname, as before; View: `bind_view`, shared with `open_candidate`), and the `Found` is written
  into the caller's `&mut Option<Found>`; `link` reads `found` in place (no take/put-back round trip).
  Differences in order only: on a soname refusal the View path now unmaps before closing (open_candidate's
  order); `bind_view` also clears `checked` for `open_candidate` (its doc already said so).
- Decision D-27.122 (records/decisions/D-27/D-27.122.toml; the s26-29 view is the train's).

## Counts (mei, Skylake-SP, the test's exact program, 21 identical runs; reference 101,501)

| build | user instr (perf) | callgrind total |
| 6b761cb1e (bound set) | 129,292 | 30,584 |
| 4e754dc9b (= base products) | 129,716 | 31,049 |
| head (l2b) | 129,075 | 30,282 |

Per function (callgrind, base -> head): niji_ld_start 1713 -> 1173 (-540), niji_machine_memmove 1021 -> 791
(-230), open_start 754 -> 723, link +23, link closure +12, Bind::binds +4. Head is below the build that set the
bound (-217 on mei). Zen 1 (keke) was not measured (not this run's role): its next read 129,531 against the limit
129,051; with mei's -641 it would read about 128,890. Projection only.

## Not done / open

- Plant for the Unmapped soname guard: no test makes a cache hit whose headers pass but whose mapping fails;
  the old wrapper's `_ => None` arm had no such test either.
- Jobs (labels prefixed empty-main-bound-drift-): embd-plants (9/9 CAUGHT), embd-gate3 (direct gate on the final head; embd-gate2 the same code before the record move), embd-s9 (§9: `cargo xtask test`, full-profile so + hot_text_products). embd-gate (superseded: only red was static lab-names, a host name in D-27.122, fixed in a73fe7d13; 2407 tests passed).

## Tools (mei ~/work/EMPTY-MAIN-BOUND-DRIFT/)

count-l2.sh <tag> (snapshot ~/w/s1 into trees/<tag>, attr.sh, cgattr.sh against 4e754dc9b), cgd.py (per-function
deltas). Traps from leg 1 still apply (rsync -rlpc, perf sampling throttled).
