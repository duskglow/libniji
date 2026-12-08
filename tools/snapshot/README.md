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
$V verdict --state S                                           # verdict.json + report.txt
```

The first line of `report.txt` is `SNAPSHOT-READY <sha>` or `NOT-READY: <steps>`. A step stops the snapshot when it
is blocking and did not pass, or when it shows a difference that no `allowed.toml` entry records. A non-blocking
failure is listed as advisory.
