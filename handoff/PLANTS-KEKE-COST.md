# PLANTS-KEKE-COST: why a plant costs more on keke (handoff)

Branch `task/plants-keke-cost` (base 7ab7c927f). No code change: measurement only, as the coordinator's note on #12327
narrowed the scope. Steps 2-3 of the brief (placement weight, per-host trend) went to an ops story.

## Premise corrections (#12327, accepted)

- keke plant copies are **not** built with `CARGO_INCREMENTAL=0`. Nothing in the plants path sets it: the prescribed
  command (`jobrun ... cargo xtask plants`), `~/bin/jobrun`, `~/bin/shared`, xtask plants, `Cargo.toml` and
  `.cargo/config.toml`. Only `ops/ci.py` (`job_cmd`, `gate_cmd`) sets it, and only for CI. keke role targets hold
  incremental data (`r1-plant`: 623 units, 7.7 GB). Incremental is already on, so step 1's adopt rule did not apply.
- Steps 2-3 change `ops/dispatcher.py` and `ops/trend.py` (liella-ops). This worktree is libniji.

## Numbers (7 days of plants logs and `~/logs/jobs.tsv` on keke, mei, shiki; scripts in the scratch dir)

| what | keke (EPYC 7551, Zen 1) | mei (Xeon Platinum 8151) | shiki (Xeon E5-2697 v3) |
|---|---|---|---|
| "plant in" median, all plants (n) | 117 s (917) | 15 s (887) | 22 s (1063) |
| mutant product rebuild median (n) | 342 s (391) | 163 s (463) | 285 s (298) |
| same plant id run by the same story on both hosts: keke/other ratio, median (p25-p75) | - | 5.2x (3.1-8.7), n=98 | 3.5x (1.6-5.0), n=69 |
| plants jobs holding those shared ids: wall per plant / CPU-s per plant | 297 s / 912 s | 119 s / 311 s | - |
| cpu/wall of a plants job, median (all jobs) | 2.97 | 2.53 | 2.70 |
| cold warm-copy syncs (>= 10,000 files written) | 103 of 293 (35%) | 78 of 258 (30%) | 52 of 228 (23%) |
| warm-copy root | /dev/shm (roles on /mnt/nvme) | /mnt/zram mostly | /mnt/zram mostly |

What the numbers rule out:
- **Plant mix**: with the same plants on both hosts, keke is still 5.2x mei (per "plant in") and 2.5x (per job wall).
- **Waiting** (slot queue, a lock, the other copy): cpu/wall is the same on all three (2.5-3.0). keke spends about
  **3x the CPU-seconds** for the same plants (912 vs 311 s per plant).
- **Cold copies**: keke's cold-sync rate (35%) is close to mei's (30%). No plants job ran under `~/bin/gate`, and
  nothing evicted a warm copy (no budget or eviction line in any log). The copy sync takes about 2 s and the reset
  under 1 s on every host.
- **Copies interfering**: one plant (`snap-postrm-not-packaged`) took 20 s in a one-copy keke run and 505 s / 542 s
  in two-copy runs. In those runs its product rebuild took 490 s against 2 s, because that copy rebuilt the products
  from cold. The per-plant time includes a mutant product rebuild, so the cold-vs-warm state of *that copy's* product
  build dominates.

### The split: one controlled plants run on keke:n3 (job `plants-keke-cost-plants`, 3 plants, `--copies 1`)

| step | fgets-count | fgets-slow-none | ram-limit-max |
|---|---|---|---|
| cargo build (units recompiled) | 43.8 s (niji-boundary, niji) | 40.7 s (niji-boundary, niji) | 86 s (xtask, opt-level 0 per D-X.212) |
| test run | 0.03 s | 0.04 s | < 0.01 s |
| plant in (total) | 44 s | 41 s | 87 s |

The rest of the job: warm-copy sync 2.1 s (cold: n3's warm copy was empty), the cold `cargo xtask so` baseline 470 s,
and baselines of 69 s and 81 s. Job: 922 s wall, 3,227 CPU-s, mem_peak 3.9 GB, anon_peak 2.7 GB. Host during the
run: load 25-32 on 60 vCPUs, 2000 MHz reported. Compare mei: its xtask plants rebuilt the same one unit (xtask,
opt-level 0) in a mean of 39 s (n=4, per-plant logs still on mei), against 86 s here (2.2x).

**Cause, with numbers.** A plant's time is almost entirely rustc: recompiling the mutated crate and the crates that
depend on it. The test run is under 0.1 s; sync, reset and waiting are about 3 s. keke does the same compile work at
about 1/3 of mei's throughput per CPU-second (912 vs 311 CPU-s per plant for the same plants), on Zen 1 cores at
2.0 GHz under shared load. That makes the compile step 2.2-3x slower on keke. The rest of the 5.2x "plant in" median
gap comes from the plants with a mutant product rebuild, whose time depends on whether that copy's product build was
warm (2 s vs 490 s for the same plant). It is not incremental compilation, not the copy, not the queue and not the
mix.

**Proposed fixes (none small enough or inside libniji/xtask for this run):**
- Ops story (steps 2-3): weight plants placement by CPU-s per plant (keke ~3x mei), and judge the trend per host.
- Systemic (helps every host): cut what one mutant recompiles. A mutant anywhere in `xtask` recompiles the whole
  crate (86 s here, 39 s on mei). A mutant in `niji-boundary` recompiles `niji-boundary` and `niji` (41-44 s). Split
  `xtask` into a small crate per tool area, so a plant in `xtask/src/plants/` rebuilds only that crate. Measure that
  first; it is a design change needing a ruling.

The plants file used (`--copies 1`, run from the role root):

```
fgets-count | crates/boundary/src/stdio.rs | lit:    with(fp, how, |g, file, ext| sc::gets_into(g, file, ext, buf))? ==>     with(fp, how, |g, file, ext| sc::gets_into(g, file, ext, &mut buf[1..]))? | cargo test -p niji --test stdio_short_io | msg:FAILED|panicked
ram-limit-max | xtask/src/plants/copies.rs | lit:env.into_iter().chain(cgroups).chain(available).min() ==> env.into_iter().chain(cgroups).chain(available).max() | cargo test -p xtask the_ram_limit_is_the_smallest_known | msg:FAILED|panicked
fgets-slow-none | crates/boundary/src/stdio.rs | lit:        Err(f) => fgets_slow(buf, fp, how, f), ==>         Err(_) => Ok(None), | cargo test -p niji --test stdio_short_io | msg:FAILED|panicked
```

## Open questions / next step

1. Run the same plants file (reproduced above) in a mei role with `--copies 1`, and extract the split
   with `/home/claude/w/.scratch/PLANTS-KEKE-COST/split1.sh` (`ssh <host> bash -s < split1.sh <plants dir>`). That gives the build-vs-test split for the mei side of the comparison. This run had no mei role.
2. The ops story (steps 2-3) can use the table above. Judge the plants trend per host, and weight placement by CPU-s
   per plant (keke ~3x mei for the same plants).

Not to redo: the incremental A/B (incremental is already on), the gate hypothesis (no plants job ran under the gate),
warm-copy eviction (none happened).
