# THREAD-MODE-UNIFY-5: the D-22.38 record conflict with next, resolved

Branch `task/thread-mode-unify-5` (from `task/thread-mode-unify-4` c0b28a83f). Code head 20b03bd6e, the merge of
origin/next b6af177b4 (later commits touch handoff/ only). Earlier legs: handoff/THREAD-MODE-UNIFY-4.md, -3.md,
-2.md and THREAD-MODE-UNIFY.md (not redone). No code change in this leg (the coordinator's scope).

## What was done

- `git merge origin/next`: one conflict, `records/decisions/D-22/D-22.38.toml` (body only). Both sides amended
  the row from the same base. This chain changed the thread-mode sentences: one notion of single-threaded, the
  fork child's mode, and lock groups as const generics. ALLOC-TOKEN-BOUNDARY-3 changed only the five `cap::Alloc`
  sentences. Neither side touched the other's sentences, so the resolved row is this chain's body with the base
  Alloc sentences replaced by next's. The header (`tests`) is this chain's, since next left it unchanged. I also
  added the missing space in next's "body.Code". A sentence-level diff against both sides confirms that nothing
  else changed.
- `cargo xtask records check`: ok (967 decision records). `cargo xtask precheck`: GREEN (38 checks; clippy and
  msrv ok).

## Jobs (mei, role s3)

- `thread-mode-unify-5-gate` on 20b03bd6e: GREEN, 27 suites, 11775 passed, 0 failed, conformance 142 passed,
  4 WARN lines (leg 4 also had 4; its handoff does not list them: two openat counts at 5 of 5, start-up-only program faults 358 of 345 as a
  WARN, bin 0 at 64184 of 64512 bytes). The selection names FULL steps for the chain's files: FULL is the train's.

## Open / not done

- Precheck prints code-health notes (D-X.233, notes, not reds): long lines grew in boundary netdb, report, stdio,
  sync, terminal and users, and in legacy accounting, exit_handlers and nss, and xtask `main` grew by one line.
  They come from this chain's code against next. Out of this leg's scope (no code change).
- Carried from leg 4: there is no plant for a SpinLock group reset. Locks on the clusters' pages stay ungated.

## Exact next step

None if the gate is green: the branch goes to the train.
