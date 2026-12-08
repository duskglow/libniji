# PLANTS-COPY-RESET-OUTPUTS: handoff (shift 1 -> shift 2)

Branch task/plants-copy-reset-outputs (from origin/next 64eafd7ac). Role keke:~/w/r1 (synced at 64eafd7ac, clean).
Brief: a plant never sees files an earlier plant's command wrote (team finding #29). Read the brief's Proof list.

## State
- NEW xtask/src/plants/reset.rs (WIP, NOT compiled yet, not wired in): snapshot()/reset()/mark()/Marks/BACKUP.
  Read its module doc first: it is the design.
- Nothing else changed yet.

## Design (decided this shift; keep it)
- Source area (outside target/, fuzz/target/, .git): restore by content after each plant. Added paths removed; a
  changed/removed file or symlink rewritten with its pre-plant text (fresh mtime). Text = stash (source files with
  ctime >= `ready` mark, read at each snapshot: baseline outputs such as headers-gen's 244 headers, earlier restores)
  else the tree's file (refused if its ctime >= `start` mark: tree changed during the run).
- Target area (outside cargo cache entries CARGO_PROFILE_ENTRIES of profile dirs, which cargo fingerprints judge):
  hard link of every file/symlink into target/.plants-pre-plant before the plant; after: replaced (new inode) or
  removed -> rename the link back (exact); added -> removed; rewritten in place (same inode) -> removed and reported
  in Reset::lost. Why: test-locales is existence-keyed (oracle.rs locale(): made only when missing), so a plant's
  outputs there leak; so-cache/test-verdicts/test-oracles are content-keyed (self-healing). so.rs writes products
  both via fs::copy (in place) and rename, so both paths happen.
- Marks: ctime of a file made in the logs dir (kernel coarse clock; compare file times only with file times):
  `start` before take_warm/sync or the cold rsync, `ready` after the copy check.
- Products: if Reset::lost is empty, set products_hold_mutant and `held` back to their pre-plant values (the products
  are exactly back; saves an so-restore rebuild); else products_hold_mutant = true.

## Exact next steps
1. plants.rs: `mod reset;` beside `mod reach;`. sync_warm: remove `<copy>/target/.plants-pre-plant` (reset::BACKUP)
   before pruning (its hard-linked CACHEDIR.TAG would make prune recurse into it). remove_all, CARGO_PROFILE_ENTRIES,
   COPY_EXCLUDES are private in plants.rs: child module uses super:: (allowed).
2. run_copy: marks: `start` = reset::mark(&logs.join(".copy-start")) before the warm/cold copy; `ready` after the
   copy check ("copy check: all N source paths"). Before `write_fresh(&file, &mutant)`: snapshot (Err -> print ERROR,
   stop(out, EXIT_SURVIVED)); keep pre values of products_hold_mutant/held. After `write_fresh(&file, &original)`:
   reset(&copy, &cfg.src, &snap, &marks); print one line "{pre} {id}: copy reset to its pre-plant state in X s (N
   source paths restored, M target paths put back, K added paths removed, L rewritten in place: removed[, products
   rebuilt before the next plant that reads them])"; Err -> stop. Products as in Design.
3. Existing tests record into the copy (builds.txt, cmds.txt appended in the copy by BUILD/prepare and commands):
   a correct reset undoes those lines. Move those records outside the copy (absolute path under the toy base) and
   re-check the expected counts (a_products_command_gets_the_products_rebuilt_with_the_mutant: u2's so-restore is no
   longer needed when pr's reset is exact; ordinary_plants_build_ungrouped_and_layout_plants_traced; the warm tests
   ~1709-1731, 1922-2000).
4. New tests (no spec clause, PLANTS-COPY-RESET-OUTPUTS): toy A writes gen/out.txt from its mutant and fails, B reads
   it without regenerating: B same verdict as alone; a command killed by --timeout after writing; a target/
   existence-keyed output (B sees none); reset() unit test of every change kind (new file/dir, in-place change,
   replace, remove, mode, symlink, unreadable dir) incl. lost for an in-place target change.
5. xtask/src/affected.rs XTASK_AUDITS: add ("xtask/src/plants/reset.rs", &[]) beside plants/reach.rs (line ~2081),
   else a new file under xtask/src/<m>/ is FULL.
6. docs/plants.md "What it does": a paragraph on the reset; records/decisions/D-X record (`ops reserve --story
   PLANTS-COPY-RESET-OUTPUTS D-X`); release-notes.d fragment if xtask stories add them.
7. Proof on keke (scratch keke:~/work/PLANTS-COPY-RESET-OUTPUTS: proof.sh <tag>, proof-29.plants (A, B1, D, B2),
   proof-29-alone.plants (B1, B2); copies of them in the scratch dir on chisato). BEFORE job
   `plants-copy-reset-outputs-before` was started at ~07:25Z on origin/next (note: started with an extra arg
   `before` after the kind: it runs fine (tag arg accepted, 0 of 4 plants read products); if it ever needs a rerun, use a new label, e.g.
   as `jobrun --script <proof.sh> plants-copy-reset-outputs-before2 probe` with tag hard-coded or via env).
   Expected before: shared B1/B2 "CAUGHT (declared equivalent, but caught)"; alone EQUIVALENT. After the fix (sync,
   new label ...-after): shared B1/B2 EQUIVALENT.
8. Timing: handoff/AFFECTED-PACKAGING-LD-plants.txt (9 xtask unit-test plants) before (origin/next) and after,
   same role, after the proof jobs (they share plants-warm/r1/copy-1); per-plant time from log mtimes + the reset
   line's own seconds.
9. Gate, plants for the new code (a plants file on reset.rs/plants.rs), precheck, report, hand-back with JOBS.
