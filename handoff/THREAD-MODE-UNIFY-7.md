# THREAD-MODE-UNIFY-7: the `cargo xtask fork-locks` arm, restored

Branch `task/thread-mode-unify-7` (from `task/thread-mode-unify-6` 35779ac38). Code head bf3decfb5 (later commits touch
handoff/ only). Earlier legs: handoff/THREAD-MODE-UNIFY-6.md back to THREAD-MODE-UNIFY.md (not redone). Scope (ruling
#11593): restore the arm, show the gate running the scan, correct the leg-6 handoff and report lines. Nothing else; no
merge of next (next has moved to 2134658cb since leg 6's merge; not taken).

## What was done

- Step 0 on the inherited head 35779ac38 (shiki, role sh5): `cargo xtask clippy` rc 0, `cargo xtask static` rc 0
  (`fork-locks: ok (57 files)`, `mode-reads`: no reads outside crates/rt/src/thread/mode.rs).
- `xtask/src/main.rs`: `"fork-locks" => forkalloc::fork_locks(&root)`, next to mode_reads' `mode-reads` and
  `alloc-grant` arms. classify.rs's XTASK_AUDITS row for forkalloc.rs runs `cargo xtask fork-locks` in `affected`;
  without the arm the command printed usage and exited 0 (the leg-6 gate's `0.0s ok cargo xtask fork-locks`).
- Plant `fork-locks-subcommand` (handoff/THREAD-MODE-UNIFY-7-plants.txt): drops setxid's `SERIAL` from the fork
  child's lock reset; `cargo xtask fork-locks` must fail and name it. Without the arm it would survive.
- Corrected handoff/THREAD-MODE-UNIFY-6.md (the "nothing calls the subcommand" line) and the matching informational
  line of handoff/reports/THREAD-MODE-UNIFY-6.json.
- Precheck on bf3decfb5: GREEN (38 checks).

## Jobs (shiki, role sh5), on bf3decfb5

- `thread-mode-unify-7-gate`: GREEN (rc 0), direct tier, 27 suites (1 skipped), 11785 passed, 0 failed, conformance
  142 passed. The step `0.2s ok cargo xtask fork-locks`, and target/affected.log has `== cargo xtask fork-locks` /
  `fork-locks: ok (57 files)`: the scan runs. The `FULL: the train's` lines are the bounded-set notes leg 6 also had.
  The same 5 WARN lines as leg 6 (4 hot_text_products page-fault counts over their count bound with the ratio passing,
  window bin 0 at 64300 of 64512 bytes); this leg changes no library code; their source is not measured.
- `thread-mode-unify-7-plants`: 1 plant, 1 CAUGHT (rc 1, the `SERIAL` message).

## Open / not done

- The unknown-command exit 0 in xtask is XTASK-UNKNOWN-CMD-FAILS's (not here). No unit test checks that every
  XTASK_AUDITS command is one main.rs dispatches (review note; same story).
- Carried: the D-X.233 note for `Heap::alloc_small_failed` (next's), the code-health notes of
  handoff/THREAD-MODE-UNIFY-5.md, no plant for a SpinLock group reset.

## Exact next step

None if accepted: the branch goes to the train.
