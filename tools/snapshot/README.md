# Snapshot validation driver

`validate.py` runs a snapshot's validation as data-driven jobs and writes one verdict. The agent running a snapshot
story reads the verdict and looks only into what it calls failed or new.

* `steps.toml`: every step. It gives the host class (`role`, `zen1`, `skylake-sp`), the kit script and its arguments,
  the steps it needs, whether it blocks, and its pass rule.
* `allowed.toml`: the differences from the previous snapshot that are recorded. Adding or widening an entry is a
  reviewed commit that names the run that showed the difference and why it is not a defect.
* `test_validate.py`: the tests (`xtask/tests/snapshot_validate.rs` runs them in the gate).

## Inputs

* `--head`: the full commit id.
* `--serial`: `YYYY-MM-DD.N`.
* `--prev`: the previous snapshot's state dir. A hand-run snapshot becomes one with `ingest`.
* `--state`: this snapshot's state dir. It must be on disk; a RAM path is refused. It keeps `params.json`,
  `steps/<id>.json` (label, inputs hash, rc) and `evidence/<id>/` (the job log and the kept files).
* `--hosts`: the host-class file. It stays outside the repository:

  ```toml
  [class.skylake-sp]
  ssh = "<host>"
  kit = "~/work/snap-{serial_compact}"          # this snapshot's job kit on that host
  prev_kit = "~/work/snap-{prev_serial_compact}"
  ram = "/mnt/zram/<user>/snap-{serial_compact}"
  role = "~/w/<role>"                            # role class only
  ```

Jobs get every input as a `SNAP_*` variable (`SNAP_HEAD`, `SNAP_SERIAL`, `SNAP_PREV_KIT`, `SNAP_LABEL`, ...) and as
expanded `{...}` arguments. No job script is ever rewritten.

## Use

```sh
V="python3 -I tools/snapshot/validate.py"
$V kit <prev kit> <new kit> --exclude debs --exclude tree ...  # on each host: rsync -a, inventory-checked
$V lint <kit> --forbid <prev head>                             # no literal inputs, no bash under sh
$V run --state S --head H --serial N --prev P --hosts F --wait # idempotent: a rerun starts only what is not done
$V run --state S --head H --serial N --prev P --hosts F --retry STEP[,STEP,...] --wait  # rerun ended steps as attempt+1
$V verdict --state S                                           # verdict.json + report.txt
```

* `--retry STEP[,STEP,...]` on `validate.py run` validates that every named step exists in `steps.toml` (failing fast
  on unknown step names). For each named step currently recorded as ended (whether `rc == 0` or `rc != 0`), it starts
  `attempt + 1` with a fresh `jobrun` label (`-2`, `-3`, ...), while leaving all other already-done steps untouched.
* When excluding per-run outputs with `validate.py kit --exclude` or `rsync`, preserve static precomputed reference
  baselines such as `logs-ystage2-stock` and nested archives such as `ref/p215-products.tgz`. Anchor top-level archive
  exclusions (for example `--exclude=/tree.tgz --exclude=/products.tgz` rather than `--exclude='*.tgz'`) and avoid
  blindly passing `--exclude 'logs-*'` without preserving `logs-ystage2-stock`.

The first line of `report.txt` is `SNAPSHOT-READY <sha>` or `NOT-READY: <steps>`. A step stops the snapshot when it
is blocking and did not pass, or when it shows a difference that no `allowed.toml` entry records. A non-blocking
failure is listed as advisory.

## Concurrency tuning

* **Three-host class split**: when three build hosts are available, assign `[class.role]` to a dedicated third host
  separate from `[class.zen1]` and `[class.skylake-sp]`, with `jobs = 3` so `debs-web`, `debs-nmu`, and `plants`
  overlap cleanly after `debs` finishes. Keeping the role builds off the `zen1` and `skylake-sp` validation hosts
  avoids CPU and RAM contention during the full validation wave.
* **Bounded `skylake-sp` job cap**: keep `jobs` under `[class.skylake-sp]` in `--hosts` bounded (for example
  `jobs = 10` with `ybuild` capped at `parallel=6`) so parallel package steps do not oversubscribe cores or RAM
  alongside the configure-diff shards.
* **Six-way cross-host `cdiff` shard parallelism**: split configure-diff across six shards — four on `skylake-sp`
  (`cdiff-0` through `cdiff-3`) and two on `zen1` (`cdiff-4` and `cdiff-5`) — so `zen1`'s spare capacity carries a
  third of the package configures while `skylake-sp` avoids being bottlenecked by all configure-diff shards. The
  agent-class `cdiff-gather` step streams `shard-4` and `shard-5` from `zen1`'s RAM dir into `skylake-sp`'s RAM dir
  before `cdiff` merges all six shards.

## Host kit script contracts

The host kits hold the per-step scripts referenced by `steps.toml`. Scripts on the critical path obey these contracts:

* `source.sh` (copied from `tools/snapshot/kit/source.sh`, step `source`, `needs = []`, blocking): runs two
  `tools/deb/source.sh` passes in parallel using `$SNAP_KIT/debs/source-work-1` and `source-work-2`, verifies both
  produce identical sha256 sums, writes `{kit}/debs/source`, cleans both work dirs, and prints `SOURCE: RESULT bad=0|1`.
  Reads only `$SNAP_ROLE`.
* `debs.sh` (step `debs`, `needs = ["source"]`, blocking): builds and proves only the staged 9 `.debs` from
  `{kit}/debs/source/*.dsc` (`dpkg-buildpackage` plain `.dsc` byte-identical to `tools/deb/build.sh` system and coexist,
  `check-system`, `check-symbols`, `check`, `mvec`, `dbg`), writes `{kit}/debs.sha`, and prints a result line with
  `bad=0|1`. Does not run the binNMU or `rustc-web` proof builds.
* `debs-nmu.sh` (step `debs-nmu`, `needs = ["debs"]`, blocking): runs the `+0yohane1` binNMU proof build of
  `{kit}/debs/source/*.dsc`, version checks, `check-system.sh --binnmu`, `manifest.py check coexist --binnmu`, and
  `reprepro`, printing a result line with `bad=0|1`.
* `debs-web.sh` (step `debs-web`, `needs = ["debs"]`, blocking): runs the `rustc-web` proof build of
  `{kit}/debs/source/*.dsc` and the CPU-model/`x86.c.o`/`.init_array` comparison against step `debs`'s plain `.dsc`
  `.debs`, printing a result line with `bad=0|1`.
* `plants.sh` (step `plants`, `needs = ["smoke"]`, blocking), `gate.sh` (step `gate`, `needs = ["smoke"]`, blocking),
  and `heapnode.sh` (step `heapnode`, `needs = ["smoke"]`): run against the role tree and `smoke`'s built products;
  they do not read `.deb` files.
* `g14bs3.sh` (step `g14bstock`, `needs = []`): runs the stock trixie gcc-14 bootstrap control without requiring
  `{kit}/debs/system` or `{kit}/tree`.
* Reference steps (`ysd-ref`, `drp-ref`, `y6r-ref`, `y13s-ref`, `y13v-ref`, `y21-ref`, `needs = []`): read only
  `{prev_kit}/debs/system` (never `{kit}/debs` or `{kit}/tree`).
* `run-cdiff-shard.sh <rundir> <k> <n>` (steps `cdiff-0` through `cdiff-3` on `skylake-sp` with `needs = ["relay"]`,
  and `cdiff-4` through `cdiff-5` on `zen1` with `needs = ["pull"]`, blocking): invokes
  `handoff/configure-diff/cdiff.sh -S <k>/<n> -o <rundir> ...` to configure and extract shard `k` of `n` into
  `<rundir>/shard-<k>` (sharing `<rundir>/base.tar` safely under lock on each host), without running `after.sh`.
* `cdiff-gather.sh <shard>...` (from `tools/snapshot/agent/cdiff-gather.sh`, step `cdiff-gather`, `class = "agent"`,
  `needs = ["cdiff-4", "cdiff-5"]`, blocking): uses `SNAP_SSH_ZEN1`, `SNAP_RAM_ZEN1`, `SNAP_SSH_SKYLAKE_SP`, and
  `SNAP_RAM_SKYLAKE_SP` to verify `done=1` in each `shard-<k>/shard.meta` on `zen1`, remove any stale copy on
  `skylake-sp`, stream each `shard-<k>` into `$SNAP_RAM_SKYLAKE_SP/cdiff/` via `tar`, verify `done=1` arrived on
  `skylake-sp`, and print `CDIFF-GATHER: RESULT shards=... bad=0|N`.
* `merge-cdiff.sh <rundir> <n>` (step `cdiff`, `class = "skylake-sp"`,
  `needs = ["cdiff-0", "cdiff-1", "cdiff-2", "cdiff-3", "cdiff-gather"]`, blocking): invokes
  `handoff/configure-diff/merge.sh <rundir> <n> [parallel]` to combine `<rundir>/shard-0..shard-(n-1)` into
  `<rundir>`, run `after.sh` (`extract.py --missing`, `diff.py`, `signals.py`, one-time signal rerun, `diff.py --rerun`,
  `differing.tar`), and run `diff.py --sides stockA,stockB`. `cdiff-0` through `cdiff-3`, `cdiff-gather`, and `cdiff`
  share `{ram}/cdiff` on `skylake-sp` (and `cdiff-4`/`cdiff-5` share `{ram}/cdiff` on `zen1`, without `-{attempt}`)
  so retrying a single shard, the gather step, or the merge step always reuses the same directory.
* `validate.sh` (step `lint`) and `ybuild/build.sh` (step `ybuild`): stay gated on `relay` and read `{kit}/debs`.
