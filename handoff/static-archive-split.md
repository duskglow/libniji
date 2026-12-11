# STATIC-ARCHIVE-SPLIT handoff (leg 2)

Branch `task/static-archive-split` (stacked on `task/xtask-split-5`; sync with `--base origin/task/xtask-split-5`).
Role mei, role s3. Base products (merge base 3bda6a11e, job `static-archive-split-base-so`, kind baseline) in the
role host's `work/static-archive-split/base/`. Scripts there: `map.sh` (links page_faults.c against base and split
products with maps into `work/static-archive-split/map/`), `order.sh`, `sizes.sh` (leg 1, not run yet).

## Done (do not redo)

- Leg 1: `xtask/src/arsplit.rs` (D-X.242), the splitter and its checks; plants file `handoff/STATIC-ARCHIVE-SPLIT.plants`.
- Leg 2 (commit 02d23284a and the D-X.242 update), measured on the probe's link maps:
  - GNU ld places the members it pulls in the order it resolves them, NOT archive order (probe: 168 descents in .text,
    12 in .data.rel.ro). The design (STATIC-LINK-PULL-DESIGN.md L1 "archive order = today's layout order") assumed the
    opposite. Text is unaffected (`.text.sorted.*` is placed by name); the relro cluster
    (`.data.rel.ro.local.niji_startup*`) is now one member (`arsplit::CLUSTER`).
  - Proxy aliases at function starts were being written as start-up keys (53 of 155). A proxy for a local whose name
    is unique in the object (or a section that starts with one) is now `__niji_split.<name>`, and `hottext::key` and
    keys.py drop that prefix. The start-up text keys now equal the base's (102).
  - The window-bin check only reports (no longer fails) a bin that no counted mode runs and that starts off its
    boundary (its aligned first member is not pulled).
  - Unit tests: `cargo test -p xtask --bin xtask -- arsplit:: binbudget:: hottext::` 37 green (job
    `static-archive-split-so4`).

## Open (exact next step)

1. `cargo xtask so` (job `static-archive-split-so4`, log on mei) still fails one contract, WINDOW-BIN-BYTES:
   relro data bin 3 pages > 2 (rw 7 pages, base 6), and one start-up object in `.rodata` (`__niji_split.15023.0`, a
   section-index proxy, 0x5f8c68). Cause: the traced `startup-data.keys` (so-cache trace f562de81..., written by
   tools/hottext/startup_data.py) gained 662 keys over the base trace a836bc39... (`anon.*`, `.Lanon.*`, `.LCPI*`,
   and section-index names like `13329.1460`). The split aliases are hidden GLOBALS in libc.a, while the base's
   `anon.*` were locals. Check how startup_data.py chooses objects: `symbols()` line 88 reads every nm data symbol
   of the probe; `object_keys()` line 120 is per object. Probably a library-object filter that reads globals of
   libc.a now sees the aliases. Fix it at the source, as for the text keys: that step should not see
   `__niji_split.` names (either skip PROXY_PREFIX names where it lists library objects, or give the filter the
   same view the base had). Then rebuild. Goal: the data keys equal the base's, then rw 6 and ro 1.
   When diffing key lists, print only `diff | wc -l` and `head`: a full diff is about 700 lines.
2. Sizes: install `sizes.sh` (leg-1 scratch copy) in the role host's work dir and run it as a jobrun `test` job;
   kit programs via `validation/wl_count.sh` (counts job). Bar: within 2 % of the gc link; start-up faults no worse;
   no instruction row worse.
3. Gate (`cargo xtask affected --run --base origin/task/xtask-split-5`), plants (`cargo xtask plants
   handoff/STATIC-ARCHIVE-SPLIT.plants`; add a plant for the cluster: e.g. drop the CLUSTER arm in plan(), caught
   by `every_relocation_and_fde_survives_the_split`), release note `docs/release-notes.d/STATIC-ARCHIVE-SPLIT.md`.
4. Flag (not yet sent): design L1's premise "members are placed in archive order" is false for GNU ld (numbers
   above). `ops flag STATIC-ARCHIVE-SPLIT info "..."`.
