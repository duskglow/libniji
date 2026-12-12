# TRUST-VERDICT (TF-1 of TRUSTED-FILES-DESIGN)

Branch task/trust-verdict. Premise doc: `git show origin/task/trusted-files-design:docs/plans/TRUSTED-FILES-DESIGN.md` (not on next yet).

## Done (WIP, pushed)
- `crates/ld/src/trust.rs`: pure `verdict(kind, &Facts, Who) -> Use | Ignored(Reason)`; clauses type, owner (root / real user unless secure / lazy loader owner), `mode & 0o022`, per-kind size bounds (`Kind::bounds`; ExecList and Preload may be empty). Unit table: 7 tests pass on mei.
- `exec_list::trusted` removed; `exec_stack.rs` uses `trust::dir_trusted` and `file_trusted` (verdict, root only: `secure: true`, no loader owner). Behaviour change to check: fragments larger than 1 MiB are now ignored.
- `crates/boundary/src/ld/trusted.rs`: `open_trusted(kind, path, who) -> Opened::{Absent, Ignored(reason, id), Mapped(view, id)}` and `discard`. `#[allow(dead_code)]`: no caller until TF-3/5/6. An empty file is Absent (not mapped).
- `xtask/src/trust_open.rs` + `trust_open.tsv`: static check `trust-open` (tokens `open_whole`, `impl Mapper for`; count-exact allow-list rows; stale rows fail). Has 4 unit tests, not yet seen run.

## Open
- `cargo xtask static` on mei printed `trust-open FAILED: 1 violations` but the violation text was not captured (the log shows only an unrelated `tier_fns_untagged` line, probably a different, existing check). Run `cargo xtask static 2>&1 > file` and read the trust-open lines; likely an unmatched row count (entry.rs `open_whole`: expected 2 uses, `use` line skipped) or the doc/strip handling.
- `cargo test -p xtask trust_open` output not read (the quick.log tail was cut).
- `cargo check -p niji-boundary` compiles (6 pre-existing warnings; check none is from trusted.rs).
- Not done: plants (docs/plants.md file, one per clause: type, owner, real-user-secure, loader-owner lazy, mode, each size bound, clause order, trust-open row/stale row) run through `cargo xtask plants`; `cargo xtask clippy`; `precheck`; direct-tier gate (`cargo xtask affected --run`); D-X.253 record in plan/07-decisions (R1: write it here); differences row is TF-4's, not here.
- Loader-owner source for `Who::loader_owner` is left to TF-3 (caller supplies the closure).
- Cost: none (no reader switched), count check not needed beyond the gate.

## Next step
Sync (`tools/sync_role.sh --story TRUST-VERDICT --base origin/next . mei s2`), fix trust-open, add plants, clippy/precheck, gate + plants jobs via jobrun, then report json.
