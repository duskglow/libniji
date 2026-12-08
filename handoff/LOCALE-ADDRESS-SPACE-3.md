# LOCALE-ADDRESS-SPACE-3: handoff

State (code head 2e580ebea, gated; later commits only handoff/): branch `task/locale-address-space-3` = origin/next (392fd46d8) + fix 2 cherry-picked from
`task/locale-address-space-2-dlsym` (af0866fd1, conflicts resolved into this story's own files) + the issue #21
measurement fix. Build role shiki `~/w/sh1` (Haswell-EP). Rulings: #9300 (fix 2 lands after a maps diff explains the
3.7 MiB), #9343 (mid-run, this story: it is explained; land fix 2; `find_need` counts a 3-entry run only with the
locale archive mapped; lower `ISSUE_21_ALLOWANCE` by the measured walk-minus-base gain).

## What the 3.7 MiB was

Not deferred loading. `find_need` bisected on "find succeeds under `ulimit -v`", and that is not monotone in the
limit. Under a low limit the archive's map (3055776 bytes) is refused (ENOMEM in the trace) and `find` succeeds in the
C locale. A 64 KiB scan of find over 3 entries (en_US.UTF-8, phase 0, fixed layout; job `locale-address-space-3-scan`)
gave this:

| limit (KiB) | next | this head |
|---|---|---|
| 8704-11583 | ok, archive not mapped | ok, archive not mapped |
| 11584-11903 | FAIL (archive mapped, rest does not fit) | FAIL |
| 11904-12159 | ok, archive mapped | ok, archive mapped |
| 12160-12415 | FAIL (the 528 KiB `Loader` map, 540224 bytes) | ok |
| 12416- | ok | ok |

The bisection probes 12288. On next that probe fails, so the bisection went up to 12392, the need with the locale
loaded. On this head it succeeds, so the bisection went down to 8684, the need without the locale. That accounts for
12392 - 8684 = 3708 KiB. The strace traces (job `locale-address-space-3-maps2`) show the archive mapped, then the
528 KiB map, at next's need, and the archive refused at this head's need.

The maps diff at exit (no limit; en_US.UTF-8; by size, permissions and name, files identical). Next has anonymous
rw-p maps of 528, 40, 16 and 8 KiB, the loader's dlopen state (592 KiB). This head has 68, 4 and 4 KiB instead (the
start scope's views and records, 76 KiB). Net -516 KiB: VmSize at exit 16484 -> 15968 under the probe preload.

## Measurements (shiki, find 4.9.0, tmpfs, fixed layout; job `locale-address-space-3-walk`, same test code)

| build | C | en_US.UTF-8 | over C | C.UTF-8 | over C |
|---|---|---|---|---|---|
| next (fix 2 out) | 12852 | 16436 | +3584 | 13444 | +592 |
| this head | 12852 | 15920 | +3068 | 12928 | +76 |
| reference | 3688 | 6676 | +2988 | - | - |

Issue #21, with the archive mapped in every counted run, over 8 phases: the walk needs 44596-44860 KiB on next and
44080-44344 on this head. The 3-entry base is 12400 on next and 11884 on this head. Walk minus base is 32196-32460 on
both. The gain in the margin is 0, so `ISSUE_21_ALLOWANCE` stays 35000 per ruling #9343: the coordinator's ~34300
estimate used next's walk from before fix 1 (45592). Fix 2's gain is held by the C.UTF-8 bound (128 KiB, red at +592).

## On the branch

* `crates/boundary/src/ld/dlopen.rs`, `dlopen/dlsym.rs`: fix 2, unchanged from af0866fd1.
* `crates/core/tests/heap_meta_products.rs`: `BUILTIN_MARGIN` 128 (from fix 2). `find_need` now needs the
  `LocaleArchive: mapped` line, and the docs record the non-monotone scan.
  `crates/core/tests/oracle/vm_size_at_exit.c` writes that line.
* `records/pending/LOCALE-ADDRESS-SPACE-3-1.toml` (series D-27, view s26-29; the coordinator assigns the id), release
  note, plants file (4 plants).

## Open / next

* The predecessor's D-7.24 still describes the +596 KiB loader state as left over. The train or a follow-up may amend
  it now that fix 2 lands.
* `FIND_PLACEMENT_SLACK` (548) could tighten: at most 8 KiB over on Haswell-EP. Zen 1 and Skylake-SP are not measured.
* Do not redo: the scan and the traces (scripts in the scratch directory; jobs above).
