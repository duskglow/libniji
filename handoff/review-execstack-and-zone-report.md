# Handoff: REVIEW-EXECSTACK-AND-ZONE-REPORT (planning, independent review)

- Branch: task/review-execstack-and-zone-report. The head is the commit that adds this file.
- Deliverable: plan/reviews/REVIEW-EXECSTACK-AND-ZONE-REPORT.md. No code changes, no jobs (`JOBS: none`).
- Verdict: not a rabbit hole. Continue with named changes. -5 is the last code leg.
- Evidence used:
  - the ops db `runs` rows (read-only);
  - `ops log` for the 5 members;
  - the -1 to -4 report json on their branches;
  - code reviews CR-...-3-R1 and CR-...-4-R2;
  - `crates/core/src/time.rs::read_open` on task/execstack-and-zone-report-4;
  - `spec/abi/rust-abi.toml` and `xtask/src/rust_dylib.rs` / `affected/select.rs`;
  - `ops/tripwire.py::is_gain`;
  - `tools/draft_continuation.py`.
- Hosts: none used (no jobs).
- Decisions in force: none made here. The coordinator and owner act on the report.
- Open questions:
  - Ruling needed: should the tripwire's story-count trigger also require cost growth, or a repeated red cause
    (#8157)?
  - Routing (coordinator):
    - -5 scope: the rust-abi.toml wiring, plus a rust-dylib job, the before/after counts, and the stale plant line.
    - To TRUST-OVERFLOW-OWNER-RANGE: R1 notes 2 and 5, and R2 note 3.
    - A tooling story: a static cross-check of rust-abi.toml against Cargo path dependencies.
    - Make the draft_continuation recheck marker idempotent.
    - #12473: a fault count over its bound only warns.
- Do not redo: the premise numbers have been checked ($4.90, 7 legs, 343 calls, about 6.2 h). Every red has its
  cause identified in section 1 of the review.
- Exact next step: the coordinator reads section 6 of the review and sets the -5 notes before it runs.
