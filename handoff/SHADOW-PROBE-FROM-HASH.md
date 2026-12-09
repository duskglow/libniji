# SHADOW-PROBE-FROM-HASH (run 2: SHADOW-PROBE-FROM-HASH-2)

Branch `task/shadow-probe-from-hash-2`; code head ad5982ac7 (unchanged in run 2; later commits are handoff only).
Role mei:~/w/s2, synced with `--base origin/next` (merge base e0eb6cee9).

## Decisions in force

- `crates/boundary/src/thread.rs`: claim and lookup share one probe, `shadow_probe(head, tp, claim)`, from
  `shadow_hash(tp)`; lookup stops at the first empty slot, never maps or writes. `carry_initial_words` returns at once
  when `SHADOW_HEAD` is 0, then `carry_words`. Test `crates/boundary/tests/tb_shadow_carry_probe.rs`; plants in
  `handoff/SHADOW-PROBE-FROM-HASH-plants.txt` (4/4 CAUGHT, plants job shadow-probe-from-hash-2-plants).
- Coordinator note on #9814: land if startup_instr_c is no worse on a MATCHING-profile pair and faults <= base.

## Findings (run 2, all measured on mei, Skylake-SP)

- startup_instr_c +25 was a profile mismatch, not this change. The counts base tree (~/wl/src/<sha>/target/niji) holds
  RELEASE products (wl_prep); the role tree holds FAST ones; startup-pair links each tree's bench against whatever is
  there. Control job shadow-probe-from-hash-2-control: e0eb6cee9's OWN source built fast at a second path vs that base:
  startup_instr_c 2248 -> 2273 (+25 WORSE), printf -599, setloc -842, wctype -846, the same as head ad5982ac7 in counts5
  (2273, -609, -842, -846). Intel PT: the delta is in cpu::init_with (+16), runtime::start, process::exit (codegen of
  untouched functions). Tool gap: story STARTUP-PAIR-PROFILE-CHECK (coordinator).
- Fast-vs-fast: head ad5982ac7 built fast (counts5) and e0eb6cee9 built fast (control) both measure 2273 against the
  same base binary, so the change costs 0 instructions there. The direct pair job (shadow-probe-from-hash-2-pair) was
  ended while still queued, after ruling #9843 made it moot.
- Faults: head +1 per process start. wl counts (shadow-probe-from-hash-2-counts): seq 149 -> 150, ls-lR 2944 -> 2954
  (10 ls runs); instructions flat (-8, -38). The previous note's "150 -> 149" had base and head swapped.
  `ls --version` (shadow-probe-from-hash-2-faults): ASLR off, 64 layouts: base 105/105/106, head 106/106/107; ASLR on,
  12 runs: base 104/105/107, head 105/107/108. The base is flat over all 64 layouts: the premise's spread does not exist
  on this host and kit.
- The +1, attributed (perf -e page-faults -d, scripts in the run's scratch): an instruction fetch on `__cxa_atexit`'s
  page. Hot-group `layout-bins.tsv` identical; the only text symbol that changed size is `carry_initial_words` (cold),
  2371 -> 856 bytes; everything after it moved -0x600, so `__cxa_atexit` (run at every ls start, outside the traced
  hot group) now has a page to itself. Layout jitter (#4347). Ruling asked: #9843.

## Ruling #9843: DO NOT LAND (on merit)

The premise did not reproduce on mei, so the change has no measured gain, and on its head it costs +1 fault per start
from the layout shift. The old search is slower in theory, not wrong. The branch is kept as evidence. The layout item
(start-up-called exported entry points such as `__cxa_atexit` in the traced hot group) is on the post-series list
with #9651.

## Do not redo

The +25 hunt (settled by the control); the fault attribution; plants.

## Exact next step (only if the probe is revisited)

After that layout item lands: merge origin/next, rerun counts
(`bash validation/wl_count.sh --base <merge base> . seq ls-lR`) and the fault script
`handoff/SHADOW-PROBE-FROM-HASH-faults.sh <base sha> <head sha>`. Land only if head <= base on every row and the
premise's spread shows on some host/kit.
