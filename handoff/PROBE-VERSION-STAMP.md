# PROBE-VERSION-STAMP handoff (2026-12-10)

Branch task/probe-version-stamp (from origin/next 611a2680a). Code commit f4dfcd56d. Status: COMPLETE once the gate
job probe-version-stamp-gate-4 (keke, role r1) is green (pending at hand-back; probe-version-stamp-gate was terminated and -gate-2 and -gate-3 were stopped by me, both while still queued, before any test ran; -gate-2 was stopped because the tests moved into probe_client.rs after handback-check flagged a new test binary).

## Done
- tools/probe/remote.sh: `--install` writes `~/bin/probe.stamp` = `git hash-object --no-filters tools/probe/probe`
  (raw bytes, the same bytes scp copies) in the ssh call it already made. Every other mode puts
  `[ "$(cat ~/bin/probe.stamp)" = <caller blob> ] || { echo 'probe on keke is stale: run tools/probe/remote.sh --install' >&2; exit 2; }`
  into the existing first ssh call (`mkdir -p ~/probe-in`). That is one round trip, as before, and it runs before
  any scp upload. A missing stamp is refused the same way.
- tools/probe/README.md: documents the stamp, the message and why.
- xtask/tests/probe_client.rs (3 tests): fake `ssh`/`scp` on PATH run the remote side against a scratch HOME.
  The tests cover: a fresh install passes (the stub probe runs); a stale stamp is refused; no stamp is refused (exit 2
  with the message, the probe does not run, nothing is uploaded).

## Decisions in force
- The check uses the stamp alone and does not rehash ~/bin/probe on the host. This keeps the remote cost to one `cat`.
  A hand edit of ~/bin/probe that leaves the stamp alone is not caught; that is out of scope (owner-run host).
- The check is an exact match, not "at least as new". A branch that edits tools/probe/probe is refused against the
  installed next copy until it runs --install, and that replaces keke's shared copy (see informational).

## Not done / next step
- Live on keke (12-10): the branch's remote.sh refused keke's unstamped probe ("probe on keke is stale ...", rc 2).
  I then ran `--install`. tools/probe/probe is byte-identical to next's, so ~/bin/probe stays sha256 59a5618b5616,
  and keke now has ~/bin/probe.stamp = 81346f27d702... After that, `--find` ran. So nothing is needed after landing.
  mei and shiki have no ~/bin/probe, and remote.sh only targets keke.
- Next step: none, beyond landing it. If tools/probe/probe changes on next, run --install from next after it lands.
- Plants were not run: the brief names JOBS: gate only.
