# LOCALTIME-FAULT-ROW-WARN: why the first-localtime_r fault rows read over their bound and only warn

Branch `task/localtime-fault-row-warn`, base next 65e3860bf. Evidence only: no code, bound or record changed.
Coordinator flag #13451 (ruling).

## 1. Why an over-bound row only warns (the check works as recorded)

`check_ratio` (crates/products/tests/image/hot_text_products.rs) compares `niji * 1000 <= bound * reference`.
`niji` is the whole-process page faults up to the end of the first `localtime_r` (or the first `mktime` after it).
`reference` is the same `page_faults.c` mode linked against the host C library. `bound` is
`LOCALTIME_RATIO` / `LOCALTIME_MKTIME_RATIO` (`1259/1259`) in `crates/core/tests/data/hot_text_bounds.tsv`,
indexed by profile. The result goes to `fault_bound(holds, msg)`:

```rust
fn fault_bound(holds: bool, msg: &str) {
    if holds { return; }
    if std::env::var(FAULT_BOUNDS_ENV).is_ok_and(|v| v == "enforce") { panic!("{msg}"); }
    eprintln!("FAULT-COUNT REPORT (non-blocking, D-X.136; {FAULT_BOUNDS_ENV}=enforce makes it fail): {msg}");
}
```

So the row is the right row and the right comparison. It does not block on purpose: every ratio row is a release
metric (owner ruling R2, D-X.136), kept by D-X.165(3) and again by D-X.264(4). D-X.264(4) gives the reason: a
ratio moves when the reference moves, so a blocking ratio would turn gates red for changes a story did not make.
Only the exact start-up rows (`TRUE_BOUND`, `DYN_TRUE_BOUND`) block. Making the localtime rows block is a change
to that ruling. It is not a bug fix.

The bound was set in 2cf62b7fd (EXECSTACK-AND-ZONE-REPORT-6, merged at 03aa4c21b) from a count of 39. It is
`1259/1259`, one value for both profiles. On the Zen 1 host at 03aa4c21b, fast read 40 (1291, already over) and
release read 39 (1259, at the bound). So the fast row was over its bound from the day it was set.

## 2. What moved the count (one host: keke, Zen 1, fast products, every run identical)

Count of start-up + first localtime_r (and + first mktime: the same at each commit), against the reference's 31:

| next commit (first-parent order) | count | ratio |
|---|---|---|
| 03aa4c21b (bound set, EXECSTACK-AND-ZONE-REPORT-7 merge) | 40 (release 39) | 1291 (1259) |
| e1700dab7 | 40 | 1291 |
| 62b6b0eb2 | 40 | 1291 |
| 73f10066a | 41 | 1323 |
| 2d5c75336 | 40 | 1291 |
| 884847086 (LOCALE-LAZY-CTYPE-3) | 38 | 1226 |
| **9edf4b5e7 (TRUST-OVERFLOWUID-LAZY; first parent 884847086)** | **43** | 1388 |
| 65e3860bf (this base) | 42 | 1355 |

Between unrelated merges the count moves by up to 2 (layout, docs/plans/LAYOUT-JITTER.md). The one clear step is
+5 at 9edf4b5e7 (TRUST-OVERFLOWUID-LAZY, D-X.1007). The probe runs under `unshare -r -m` (`faults_env`), where
host-root zone files show as the overflow uid, so the path that story changed runs on every probe.

Ruled out: the story's `#[cold] #[inline(never)]` on `read_overflow_uid` and `owner_map_in`. Removed on 65e3860bf
(experiment only, not committed), the count is still 42. Not attributed: whether the +5 is the story's own work or
layout. Its record says the probe still makes the same two small /proc reads per run, so the work should be the
same and layout is likely. Unmeasured, though.

Base row, release: the earlier run's "release" pass on 65e3860bf printed `fast`, so its release build did not
take. Release on next is the gates' 1355 (42), not measured here.

## 3. Verdict

The cost came from a landing, so no re-base (the brief). The check follows the owner's ruling. Coordinator ruling on #13451:
accepted. The +5 counts as TRUST-OVERFLOWUID-LAZY's own cost until shown otherwise. The fault map goes to the trust
area as a follow-up after the downtime. This branch is DO NOT LAND, JOBS: none.

## Open questions / rulings

- Who attributes the +5: fault-map 884847086 against 9edf4b5e7 (LAYOUT-JITTER section 5, design D's
  own-or-layout split). Owned by the trust area or LAYOUT-JITTER-JUDGE.
- Recommendation for the systemic part: keep ratios report-only (D-X.264(4)). Once design D can tell own
  windows from layout windows, give the localtime rows an exact own-window row, as TRUE_BOUND has.
- After the attribution: `1259/1259` takes one value for two profiles that differ (fast 40, release 39 when set).

## Do not redo

The bisect above (jobs `localtime-fault-row-warn-ltfr-*` on keke) and the `#[cold]` experiment
(`...-ltfr-nocold-exp`). Scripts: keke `~/work/LOCALTIME-FAULT-ROW-WARN/measure*.sh`.

## Next step

Fault-map pair 884847086 / 9edf4b5e7 under `unshare -r -m`, as `faults_env` runs it.
