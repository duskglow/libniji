# REVIEW-MALLOC-SECCOMP-SSHD: hand-off

Branch: task/review-malloc-seccomp-sshd (head: see the hand-back). Kind: planning. No code changes, no jobs.

Review: `plan/reviews/REVIEW-MALLOC-SECCOMP-SSHD.md`. Verdict: not a rabbit hole. Continue with named changes.

## Decisions in force
- None made here. The reviewer recommends; the coordinator and the owner act.

## Flags raised during the run (coordinator answers them)
- #9003 (info): the final code (c95486987, leg 2's design) has no VM ssh-login proof. Only leg 1's head (3ba67b622)
  was proven on the copy of yohane.img on kanon. Recommend one login on -4's final head before the blocker snapshot.
- #9004 (info): MALLOC-SECCOMP-SSHD-4 was admitted to mei:~/w/s1 (Xeon Platinum 8151). The only `startup_instr_c`
  row is keyed AMD EPYC 7551 (keke), so -4 cannot reproduce or verify the red on its own role.

## Data used (for anyone re-checking)
- `jobs.tsv` on keke and mei: 23 jobs, 13.2 h wall, 36.2 CPU-h. Each §9 start-up job ran about 1 h 56 m.
- Agent time per leg from `ops log`: 3 h 31 m, 2 h 23 m, 2 h 34 m.
- `bench/instr_limits.tsv` on next: `startup_instr_c` 2155 (2075 measured when set); CI measured 2314 on a4e8a1cfc.

## Open questions
- RULING: does a blocker land its smallest proven fix first? (review, process item 1)
- RULING: bring owe #297 forward during the freeze, or use the manual stop-gap. (review, process item 2)

## What not to redo
- The premise arithmetic (agent time and job time) and the impact-direction check are done; the numbers are in the
  review.

## Exact next step
- Coordinator: answer #9003 and #9004 to -4. Then the two rulings, and the §9 and precheck change (review, process
  item 3).
