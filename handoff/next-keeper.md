# next-keeper: current state (rewritten at every shift change)

Run NEXT-KEEPER-SHIFT-12120809, shift 1 ended ~10:00Z 12-12 by REFRESH (context full). origin/next 7571b33f0.
Scratch: /home/claude/w/.scratch/NEXT-KEEPER-SHIFT-12120809/ (wt, wt2, wt3 = merge worktrees; chain.sh, chain.log;
a77/a83 post bodies; resolve.py). Build role: keke:~/w/n3 (ONE role: gates run one after another).

## IN FLIGHT: three CI CONFLICT merges (charter step 4), each committed locally, NONE PUSHED YET
| req | story / branch | merged head (local branch) | gate label (keke) | state at 10:00Z |
|-----|----------------|---------------------------|-------------------|-----------------|
| #79 (claim #80) | THREAD-MODE-UNIFY-7 task/thread-mode-unify-7 (was 33bcfc7ec) | ad0fb13aa (nk-merge-tmu7, wt), next 6fb215b35; also merges clean with 7571b33f0 | next-keeper-shift-12120809-tmu7-gate | running since 08:2xZ; clippy, so, niji, boundary, math OK so far, no FAIL |
| #81 (claim #82) RELEASE BLOCKER | LAYOUT-RUSTC-196-2 task/layout-rustc-196-2 (was 78e62699f) | acd655fb6 (nk-merge-lr196, wt2), next 7571b33f0 | next-keeper-shift-12120809-lr196-gate | not started (waits for tmu7) |
| #84 (claim #85) | BSS-BY-FIRST-USE-2 task/bss-by-first-use-2 (was b56567de5) | 680998099 (nk-merge-bss2, wt3), next 7571b33f0 | next-keeper-shift-12120809-bss2-gate | not started |
- chain.sh (scratch) waited tmu7 -> synced wt2 + started lr196 -> bss2. It dies with this session: CHECK chain.log and
  `ssh keke ~/bin/jobwait <label>` (rc 3 running); start what is missing by hand (the two commands in chain.sh
  `start()`: sync_role.sh --story NEXT-KEEPER-SHIFT-12120809 --base origin/next <wt> keke n3; jobrun <label> gate).
  Never sync a tree while another gate runs in n3. If next moved a lot, consider LAYOUT-RUSTC-196-2 first (release).
- Per merge when its gate ends: rc 0 (or only known-red #77 aio in a workers config) -> check origin/task/<b> did not
  move (`git ls-remote origin refs/heads/task/<b>`), `git -C <wt> push origin <local>:task/<b>`, then
  `ops team post NEXT-KEEPER-SHIFT-12120809 answer "resolved <head> gate <rc>" --reply-to <req>` and
  `ops team close <req> "resolved <head>"` + close the claim. A red that is the merge's: fix if mechanical, else
  answer with the files. A red on the fork-thread rows (see #83) after these merges is information for #83.
- Resolutions (all mechanical; details in each merge commit message):
  #79: 12 conflicts = next's phase! wrappers vs the branch's lock-group types/pub(crate) on the same statics; kept
  next's phase+zeroed, branch's static inside; deleted list's one line LOCK_GROUPS_USED -> phase!{startup(fork), zeroed}
  in crates/rt/src/sync.rs. Clippy of the merged workspace was clean in the gate.
  #81: libc_so.rs: next dropped prepare_libc_so_input's root param; kept next's call + branch's check_plan_definitions.
  #84: list lines -> spawn::SHELL_USERS phase!{startup(fork), zeroed}; global_locale::SLOTS phase!{first_use(gettext),
  zeroed} (was the list's LAST entry, page-aligned; coldbss::state_order sorts page-aligned last in its tag, and
  gettext is the last tag). Watch hot_text_products init_startup_data_pages_hold_at_every_data_phase (finds SLOTS in
  .lbss by name/alias) in its gate: if it cannot find SLOTS under a phase section, that test needs a change =
  NOT mechanical -> answer #84 with the file and the choice.

## OPEN: #83 (request, STRPTIME-INPUT-CURSOR-3; story on hold for it) fork-thread bounds red in trains 1271/1272
- Interim answer #86 posted. Established: two different rows (1271 PERF-NUM-PARSE-CURSOR-5: fork CHILD 8 at all six
  data pads vs FORK_MT_BOUND =7, uniform +1; 1272 STRPTIME: fork PARENT 6 at data 0x2000 only vs
  FORK_MT_PARENT_BOUND =4); both bounds exact in crates/core/tests/data/hot_text_bounds.tsv (zero headroom by
  design); neither story touches fork or adds statics (code only: strz.rs ZText cursor, num/time parse); train 1270
  on next 7571b33f0 passed. Logs mei:~/logs/ci-gate-c0f98d898-1797065026.affected.log, ci-gate-ca24eacb1-1797066793.affected.log.
- NEXT: page-fault map of the forkmt child/parent (KNOWLEDGE "Which page" recipe; full-profile products) on next vs
  each merged tree (next + story via merge-tree/commit-tree) at the failing pad; name the objects/pages; then answer
  (a) per-story cause + smallest fix or (b) shared cause + fix-story request to the coordinator. ~1 h per tree in n3,
  after the three gates (or ask the coordinator for a second role if it is urgent).

## OPEN (unchanged)
- #77 known-red aio_products::aio_equals_the_reference, confirmed flaky, answer #78 (2/18 direct gates since 12-09,
  shiki, workers configs). Close #77/#78 when AIO-SUSPEND-SIGNAL-2 lands (`ops log AIO-SUSPEND-SIGNAL-2 | grep -i landed`).
- #52 (finding, mine): ld.so dynamic-start text not grouped; close when an ld.so text-order story lands.

## Checked, nothing to post
- sigev_thread wall-clock red (#11325): fixed on next 42e586d4c (SIGEV-RETRY-DETERMINISTIC).

## Not chased: #56-#73 release-engineer posts; old developer posts #1-#43.

## Hand-back of this run (when all above is done): COMPLETE with JOBS naming the three gate labels (keke).
