# PLANTS-BASELINE-TIMEOUT: handoff (COMPLETE: premise gone)

Branch: task/plants-baseline-timeout. Base: origin/next ff1a0bf92. No code change. This note and the report are the only commit.

## Premise (backlog #97, 11-21)
`cargo xtask plants` gave the baseline product build a fixed 2400 s limit, and a traced `so` on the Zen 1 host took
2414-2636 s with 2 copies.

## Why the premise no longer holds (checked on current origin/next)
- xtask/src/plants.rs has no fixed 2400 s limit. The product build (`so`/`so-traced`, baseline and per plant) has
  its own limit, `--prepare-timeout`, default 3600 s (`DEFAULT_PREPARE_TIMEOUT`, commit c5aea4a0b, 11-13). It is
  separate from the 600 s per-plant `--timeout`. docs/plants.md lines 9-15 document it. SPINUP-TRIAGE-1208 #119 had
  already marked #97 OBSOLETE.
- Brief point 2 already holds. A baseline timeout prints the step (`so`/`baseline-N`), the limit, the flag that sets
  it and the plant ids whose command it is. The `ended()` helper produces this, and the existing tests
  `a_timeout_names_its_limit_and_the_baseline_names_its_plants` and `baseline_prepare_timeout_is_reported` cover it.
- Measured: I read the plants logs from the last 14 days under ~/logs on the build hosts (165 on the Zen 1 host,
  216 + 134 on the other two). The slowest baseline product builds took 1707 s on the Zen 1 host, 1009 s and 975 s
  elsewhere. That is below 3600 s, with at least 2.1x headroom. None of the 9 baseline timeouts hit the build limit.
  All 9 were plant test commands that reached the per-plant `--timeout` (600 s in 8 of them, 120 s in 1).

## Informational (not this story)
7 of the 9 baseline timeouts were broad plant commands, such as `cargo xtask affected --run --files
records/compat/COMPAT-1.toml` (XTASK-RECORD-READERS, PLANTS-NO-PRODUCTS-REBUILD proofs). Those commands run longer
than the 600 s per-plant limit even without a mutant. That limit is the owner's rule (11-05). The fix is narrower
plant commands, not a longer limit. The messages already name the plants.

## Not to redo
Do not derive a build timeout from the measured build time. The fixed 3600 s default has never fired in the last
14 days of logs. If the Zen 1 host's traced build ever approaches it, `--prepare-timeout` overrides it per run.
