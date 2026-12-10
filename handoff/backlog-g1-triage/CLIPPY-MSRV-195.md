# CLIPPY-MSRV-195: clippy's msrv matches rust-version 1.95.0, with start-up counts unchanged

Id: CLIPPY-MSRV-195
Kind: code
Priority: 45
Size: M
Host: -
Model: opus
Effort: medium
BUDGET: 100 tool calls / 170k
Premise: #9093: every clippy run prints one config warning per crate, because clippy.toml says msrv 1.85 while Cargo.toml says rust-version 1.95.0 (next 611a2680a). REPO-HOUSEKEEPING (landed 12-08, PARTIAL) found that the 1.95 lints need about 34 hand edits in crates/rt start-up and allocator code, with more after rt. Its WIP is on task/repo-housekeeping-msrv-wip, and its ruling recommends a story of its own with before/after counts for mem and rt. Hold this story until the release start-up text windows have headroom again (trains 1164-1167), because it edits start-up code.

## The change

Start from task/repo-housekeeping-msrv-wip by merging origin/next into it, if the runner allows that merge; otherwise redo the work on next. Raise msrv to 1.95.0 and fix the lints crate by crate. Every start-up and per-call count must stay the same or go lower (cargo xtask bench --compare --counters for the rt and mem rows; the hot_text_products counts). For any lint whose fix costs instructions, allow it locally with a one-line reason instead.

**Deliverable:** a branch on next, the gate, before/after counts (plants are not needed for lint-only edits: say so).

**JOBS:** gate (direct tier), plants on new or changed code, counts.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
