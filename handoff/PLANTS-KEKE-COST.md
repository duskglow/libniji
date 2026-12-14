# PLANTS-KEKE-COST: why a plant costs more on keke (handoff, run 2: PLANTS-KEKE-COST-2)

Branch `task/plants-keke-cost-2` (stacks on `task/plants-keke-cost`). No code change: measurement only. Steps 2-3 of
the first brief (placement weight, per-host trend) are an ops story (#12329, owe #630); it waits for these numbers.

## Correction of run 1 (#12338, accepted): keke DOES build plants without incremental

keke's `~/.cargo/config.toml` has `[build] incremental = false` (BUILD-IN-RAM, 10-21: role targets in tmpfs). Cargo's
`build.incremental` overrides every profile, and every plants copy inherits it. Run 1 checked only `CARGO_INCREMENTAL`
and missed it. mei and shiki have no such line. Evidence: in every keke warm copy, `target/debug/incremental` has 0
entries; on mei it has 8, on shiki:sh3 2.4 GiB after one run. Run 1's "not incremental" conclusion and its 3x
"CPU-s per plant" placement weight are withdrawn.

## 1. A keke plants job: fixed cost vs per-plant time (7 days to 12-14 00:20Z; plants logs joined to jobs.tsv)

Copy-seconds = job wall x copies used. "Rest" = baselines that print no time, plus a copy idling while the other ends.

| | keke | mei | shiki |
|---|---|---|---|
| jobs (logs) | 190 | 151 | 166 |
| 1-copy jobs: fixed share of copy-s (product baselines / rest / timed baselines; sync ~0) | 45% (21 / 21 / 2) | 52% (35 / 15 / 2) | 65% (37 / 26 / 2) |
| 2+-copy jobs: fixed share | 56% | 58% | 64% |
| plant time per plant, copy-s (1 copy / 2+ copies) | 187 / 197 | 94 / 77 | 99 / 90 |
| job copy-s per plant (1 / 2+) | 340 / 444 | 195 / 186 | 279 / 253 |
| job CPU-s per plant (cpu_tree_s / plants; whole job, includes fixed costs) | 882 / 813 | 430 / 266 | 794 / 364 |

keke's fixed share is **not** higher than the other hosts'. Its excess is in per-plant time. The run-1 figure
"912 vs 311 CPU-s per plant" was job CPU-s per plant, not a compile rate.

**Per-plant build ratio.** Same plant id, same story, median of keke / other:

| plants | keke / mei | keke / shiki |
|---|---|---|
| no product (incremental debug test build), 1 copy on both | **7.5x** (78 s vs 10 s, n=5) | 5.4x (n=4) |
| no product, 2+ copies on both | 5.8x (n=40) | 4.6x (n=36) |
| product (mutant rebuild of the release fat-LTO products, never incremental) | **2.1x** (n=29) | 1.6x (n=18) |

Product plants (which no host builds incrementally) measure compile throughput: 1.6-2.1x. No-product plants are
5-7.5x, because keke alone rebuilds them without incremental.

## 2. Cold product builds and multi-copy jobs, per host (same 7 days)

| | keke | mei | shiki |
|---|---|---|---|
| jobs using 2+ copies | 112 of 190 (59%) | 90 of 151 (60%) | 146 of 166 (88%) |
| same plant, 2+-copy job vs 1-copy job (same host), median | 1.1x (n=77) | 1.1x (n=13) | 1.0x (n=11) |
| product baseline builds (jobs with one): median (p25-p75) | 488 s (312-536), 138 (114) | 269 s (171-322), 113 (98) | 406 s (242-583), 115 (102) |
| warm product baselines (< 30 s) | 7 of 138 | 0 of 113 | 2 of 115 |

The product baseline is a full rebuild in practically every job on every host. keke's rate is no higher (cost ratio
1.8x = throughput). Copies cost about 1.1x everywhere. Cold copies and copy count do not explain keke's gap.

## 3. A/B on shiki:sh3: incremental for the copy's builds (same 3 plants, `--copies 1`)

| plant (units recompiled) | on (shiki default) | `CARGO_INCREMENTAL=0` (keke's config) | keke, run 1 (off) |
|---|---|---|---|
| fgets-count (niji-boundary, niji) | 7 s | 39 s | 44 s |
| fgets-slow-none (niji-boundary, niji) | 13 s | 38 s | 41 s |
| ram-limit-max (xtask) | 13 s | 54 s | 87 s |
| sum | **33 s** | **131 s** (-75% with incremental) | 172 s |

Jobs `plants-keke-cost-2-plants-inc` (564 s wall, 1,743 CPU-s, mem_peak 5.55 GB; cold copy, product baseline 392 s) and
`plants-keke-cost-2-plants-noinc` (706 s, 2,143 CPU-s, mem_peak 3.74 GB; product baseline 354 s). Incremental data is
2.4 GiB per copy (3.3 GiB target). The plants reset restores `incremental` with the other cache entries, so it does not
grow per plant. Products' `target/product/fast/incremental` stays empty: the release profile is not incremental.

**keke /dev/shm projection** (39 GiB, 36 GiB free now): at most 7 warm copies in use at once in 7 days, giving
+17 GiB during jobs. But idle copies live until 6 idle hours have passed (ram-sweep), and keke used up to 18 distinct
copies in one 6-hour window. Keeping incremental data across jobs could add 43 GiB, which does not fit.

**Recommendation (the owner decides; the coordinator takes it, #12338).** Adopt incremental for plant copies only:
- Make it a per-copy override inside xtask plants: `CARGO_INCREMENTAL=1` on the copy's commands, never the job env or
  the host config. The copy builds into its own target (`exec.rs` removes `CARGO_TARGET_DIR`), so nothing reaches
  keke's NVMe role targets. With the env on the whole job, the `cargo xtask` self-build in the NVMe role would write
  there too.
- Keep the product build as it is: `CARGO_INCREMENTAL=1` would also make the release/LTO product build incremental.
  Leave that profile off, and check the product bytes are unchanged.
- Remove the copy's `incremental` directories when the job ends. The saving is the reuse within the job (the
  baseline's state reused by every plant), and this caps the RAM at the copies in use (≤ 17 GiB at the 7-day peak).
  Job mem_peak +1.8 GB, under `COPY_PEAK_BYTES` (14 GiB).
- Expected: no-product plants on keke -75% (shiki A/B; that change's own story measures keke before and after). Then
  re-derive the placement weight: compile throughput is 1.6-2.1x, not 3x.

## Open questions / next step

1. Owner ruling on the recommendation above. If it is adopted, a story changes `xtask/src/plants/exec.rs` (the env
   override), adds the end-of-job removal, and adds plants for both. It measures keke with the same plants file
   before and after.
2. Product baselines cost 13-37% of plants copy-seconds on every host and are almost never warm. A fully
   unchanged copy still rebuilt for 354 s: the previous run's restored plant file gets a fresh mtime, and that
   invalidates the release fat-LTO chain. This is not measured further; it is a candidate for its own story.

The plants file (run from the role root, `--copies 1`):

```
fgets-count | crates/boundary/src/stdio.rs | lit:    with(fp, how, |g, file, ext| sc::gets_into(g, file, ext, buf))? ==>     with(fp, how, |g, file, ext| sc::gets_into(g, file, ext, &mut buf[1..]))? | cargo test -p niji --test stdio_short_io | msg:FAILED|panicked
ram-limit-max | xtask/src/plants/copies.rs | lit:env.into_iter().chain(cgroups).chain(available).min() ==> env.into_iter().chain(cgroups).chain(available).max() | cargo test -p xtask the_ram_limit_is_the_smallest_known | msg:FAILED|panicked
fgets-slow-none | crates/boundary/src/stdio.rs | lit:        Err(f) => fgets_slow(buf, fp, how, f), ==>         Err(_) => Ok(None), | cargo test -p niji --test stdio_short_io | msg:FAILED|panicked
```

The per-plant split (build seconds and units recompiled per plant log), run on the host with the plants `--dir`:

```
for f in "$1"/logs/*.log; do
  case "$f" in *.so.log|*.so-restore.log) continue;; esac
  fin=$(grep -oE "Finished .* in [0-9.]+(s|m [0-9]+s)" "$f" | tail -1 | sed -E 's/.* in //')
  units=$(grep -E "^ *Compiling " "$f" | awk '{print $2}' | tr '\n' ' ')
  echo "$(basename "$f" .log): build ${fin:-?}; compiled: ${units:-none}"
done
```

Not to redo: the per-host split and pairing (sections 1-2), the shiki A/B (decisive at -75% against a 25% bar), the
gate hypothesis (no plants job ran under the gate). The collection scripts are in the run's scratch dir; this page
carries their results.
