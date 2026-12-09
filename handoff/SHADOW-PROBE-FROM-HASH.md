# SHADOW-PROBE-FROM-HASH

Branch `task/shadow-probe-from-hash`, code head ad5982ac7 (synced to mei:~/w/s1, tree 7bf7b501b); this note, the
report and the fault script fix come in the commit after it.

## Done

- `crates/boundary/src/thread.rs`: claim and lookup share one probe, `shadow_probe(head, tp, claim)`, from
  `shadow_hash(tp)`, wrapping within the chunk, the next chunk only when one is full; lookup stops at the first empty
  slot and never maps or writes. `carry_initial_words` returns at once when `SHADOW_HEAD` is 0 (ad5982ac7), then
  `carry_words(&SHADOW_HEAD, tb::tp(), tb::current())`.
- Test `crates/boundary/tests/tb_shadow_carry_probe.rs` (selftest hook `carry_faults(index)`, slots 11, 63, 0).
- Run 4 on e963d8f3b: gate4 rc 0; plants4 4/4 CAUGHT (carry-scan-from-slot0 is the brief's plant; results in
  `handoff/SHADOW-PROBE-FROM-HASH-plants.txt`); counts4: seq faults 150 -> 149, ls-lR 2954 -> 2944 (wl_verdict PASS),
  startup-pair WORSE on startup_instr_c 2248 -> 2273 (+25); printf -603, setloc -846, wctype -845.
- The +25: e963d8f3b read tp, the block and hashed before seeing that no chunk exists (the usual start); the old code
  checked the head first. ad5982ac7 restores that order. MEASURED (counts5 on ad5982ac7): still +25 (2248 -> 2273),
  printf -609, setloc -842, wctype -846: the hypothesis was wrong. Only this story differs from base (105 commits on next
  since e0eb6cee9 are not in either side). Candidates: shadow_entry's claim now goes through a shared, possibly
  not-inlined shadow_probe with a runtime `claim` flag; carry_words is a second call; the per-slot `(start + k) % SHADOWS`
  plus `.get()?`. Check with objdump of target/niji libc (shadow_entry, carry_initial_words), then make the lookup and
  claim each a monomorphic inlined copy (e.g. `shadow_probe::<CLAIM>` const generic, carry_words #[inline]) and
  re-measure with startup-pair.
- Fault probe (faults5/faults6, run directly with JOBRUN_NOQUEUE=1, seconds long; faults4 waited for misnamed kits
  `-release` instead of `-release-dyn` and was cancelled; the script is fixed and now uses wl_count's env):
  base e0eb6cee9 vs head e963d8f3b, `ls --version`, mei (Xeon Platinum 8151):
  ASLR off, 64 layouts: base min/med/max 105/105/106, head 106/106/107; ASLR on, 12 runs: base 104/105/107, head
  105/107/108. The base is flat over all 64 layouts: on this host and kit `ls --version` does not reach the slot
  scan, so the premise's spread (124 vs 134, 182-195) was not reproduced. Head is +1 on every layout (e963d8f3b).

## Pending (run 5 on ad5982ac7; plants5 failed on a missing --dir, requeued as plants6)

- gate5, plants6; counts5 DONE (above); startup5 (§9: `cargo xtask test`, FULL_PROFILE `hot_text_products`, then
  `cargo xtask so` to restore the products) waits for gate5 and counts5.

## Exact next step

`ssh mei '~/bin/jobwait shadow-probe-from-hash-gate5 shadow-probe-from-hash-plants6
shadow-probe-from-hash-startup5'`. Fix startup_instr_c (above) first: startup-pair must not say WORSE (verdict
not WORSE). Then rerun the fault probe on the ad5982ac7 kit:
`JOBRUN_NOQUEUE=1 ~/bin/jobrun shadow-probe-from-hash-faults7 probe -- bash <worktree>/handoff/SHADOW-PROBE-FROM-HASH-faults.sh
e0eb6cee94f1cbf8c6baef1532e2649fce2d91b6 ad5982ac7<full sha>`: head must not exceed base (105) on any row; if it
stays +1, find the page (perf record -e page-faults -d) before landing.

## Run 5 outcome (16:50)

- gate5 rc 1: every *_products test said "the products are missing: run cargo xtask so": counts5 ran `cargo xtask so`
  in the same ~/w/s1 while gate5 ran (my job layout, not the change). Run the next gate ALONE on s1, with no counts
  or startup job in that tree at the same time. counts5 rc 1 = the startup-pair WORSE verdict above.
- startup5 did not wait for gate5 (its until-loop did not hold) and was still running at hand-back; plants6 queued.
  Treat both as unverified until re-read; rerun startup checks after the gate, in sequence.
