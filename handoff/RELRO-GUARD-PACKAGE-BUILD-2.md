# RELRO-GUARD-PACKAGE-BUILD-2 (libniji#43): handoff

Branch `task/relro-guard-package-build-2`, head 9b37c6692 (code) plus this note.

## Done (review CR-RELRO-GUARD-PACKAGE-BUILD-R1, both blocking findings)
1. `tools/deb/build.sh` sets `: "${NIJI_LAYOUT_RATCHETS=report}"; export NIJI_LAYOUT_RATCHETS` right after
   `set -eu`, so every caller (debian/rules and the snapshot's debs step, which runs build.sh directly) reports
   the D-X.1002 ratchets. A caller's value is kept (`=` not `:=`, so an explicit empty also enforces). The
   `debian/rules` export is dropped as redundant. `RatchetMode::parse` now also accepts `enforce` (explicit
   enforce for callers of build.sh). Test `layout_ratchets_report_only_when_asked` checks build.sh's default
   and export lines come before `cargo xtask so`, and `enforce` parsing.
2. D-X.1002: pinned 1.99.1 and upstream 1.95.0 both counted 598 at 12-16.1; Debian's 1.95.0+dfsg1 counted 642.

## Jobs (mei, role s2)
- `rgpb2-gate` (direct tier), `rgpb2-plants` (handoff/RELRO-GUARD-PACKAGE-BUILD-2-plants.txt, 3 plants).
- `rgpb2-buildsh`: build.sh run directly in two scratch copies with bounds forced to 100 words / 1 page:
  no caller value -> must warn and build (rc 0); `NIJI_LAYOUT_RATCHETS=enforce` -> must fail.
  Script `mei:~/work/RELRO-GUARD-PACKAGE-BUILD-2/proof.sh`, logs under `/dev/shm/claude/RELRO-GUARD-PACKAGE-BUILD-2/proof-1/`.

## Not done (non-blocking review notes, follow-up)
- A `from_lookup` seam so a plant covers the env -> checks wiring (so.rs:687, checks.rs:851).
- Surface the `so: WARNING: layout ratchet not enforced` line in the snapshot step's result.

## Exact next step
All three jobs rc 0 on 9b37c6692: gate (affected: ok), plants 3/3 CAUGHT, build.sh proof (default: both
  ratchets warned, system .debs written, rc 0; enforce: failed at the RELRO page bound, rc 1). Next: landing.
