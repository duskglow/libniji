# PROBE-VERSION-STAMP handoff (2026-12-10, updated by PROBE-VERSION-STAMP-2 and -3)

Branch task/probe-version-stamp-2 (stacked on task/probe-version-stamp, from origin/next 611a2680a). Code commit
f4dfcd56d; lab-names fix 94d1a7837. Gate: probe-version-stamp-2-gate (keke, role n1) on the final head.

## Done
- tools/probe/remote.sh: `--install` writes `~/bin/probe.stamp` = `git hash-object --no-filters tools/probe/probe`
  (raw bytes, the same bytes scp copies) in the ssh call it already made. Every other mode puts
  `[ "$(cat ~/bin/probe.stamp)" = <caller blob> ] || { echo 'probe on <host> is stale: run tools/probe/remote.sh --install' >&2; exit 2; }`
  into the existing first ssh call (`mkdir -p ~/probe-in`). That is one round trip, as before, and it runs before
  any scp upload. A missing stamp is refused the same way.
- tools/probe/README.md: documents the stamp, the message and why.
- xtask/tests/probe_client.rs (3 tests): fake `ssh`/`scp` on PATH run the remote side against a scratch HOME.
  The tests cover: a fresh install passes (the stub probe runs); a stale stamp is refused; no stamp is refused (exit 2
  with the message, the probe does not run, nothing is uploaded).
- PROBE-VERSION-STAMP-2: `cargo xtask static` (lab-names) was red on the inherited head, because the README and the
  tests named the host. The README now says "Zen 1" and `<host>`. The tests check `probe on ` plus the rest of the
  message, no longer set the host address variable (the fake ssh ignores the destination), and drop
  NIJI_LAB_HOSTS/NIJI_OPS so the operator's host map stays out.

## Decisions in force
- The check uses the stamp alone and does not rehash ~/bin/probe on the host. This keeps the remote cost to one `cat`.
  A hand edit of ~/bin/probe that leaves the stamp alone is not caught; that is out of scope (owner-run host).
- The check is an exact match, not "at least as new". A branch that edits tools/probe/probe is refused against the
  installed next copy until it runs --install, and that replaces keke's shared copy.

## Not done / next step
- keke already has ~/bin/probe.stamp (81346f27d702..., stamped live in the first run); probe bytes = next's.
- Next step: none, beyond landing it. If tools/probe/probe changes on next, run --install from next after it lands.
- PROBE-VERSION-STAMP-3 (branch task/probe-version-stamp-3, same base): the CI red that ended run 2
  (cbench_startup/startup_instr_c 2249 > 2237, train 3e465d159) is not this branch. It changes no crate
  (only tools/probe, xtask/tests/probe_client.rs, handoff/), so every libniji product equals its base. The same
  train carried HEAP-RELEASE-EMPTY (crates/rt/src/heap.rs, boundary runtime.rs, core config.rs; a tunable read at
  start-up), the plausible cause. Flagged #10163; no code change here. Clippy and static green on the inherited head.
- Plants added: handoff/plants/PROBE-VERSION-STAMP-3.plants (check ignored, wrong stamp on install, refusal status
  dropped, no stamp on install): 4 of 4 CAUGHT (probe-version-stamp-3-plants, keke).
  Gate: probe-version-stamp-3-gate (keke, role n1).
