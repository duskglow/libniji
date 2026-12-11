# STATIC-ARCHIVE-SPLIT handoff (leg 3)

Branch `task/static-archive-split` (stacked on `task/xtask-split-5`; sync with `--base origin/task/xtask-split-5`).
Role mei, role s3. Base: merge base 3bda6a11e. Leg-1/2 scratch scripts in the role host's `work/static-archive-split/`.

## Decisions in force (D-X.242)

- libc.a's Rust object is split into one member per allocated section (`xtask/src/arsplit.rs`); libc.so.6 is linked
  from the unsplit object. GNU ld places pulled members in resolution order, not archive order: the start-up relro
  cluster is one member (`arsplit::CLUSTERS`); text is placed by `.text.sorted.*` name.
- Cross-member references go through hidden aliases `__niji_split.<name>` (or `<section>.<offset>`); every layout
  key drops the prefix (`hottext::key`, `keys.py key`). `keys.py stable()` (leg 3) is the one rule for "no
  build-stable key": `anon.`/`.L` constants, their split aliases, section-index proxies. `startup_data.py` uses it,
  so the traced start-up data keys equal the base's (103 of 103; rw 6 pages, ro 1 window, as the base).
- Window bins (leg 3): a bin's 64 KiB alignment rides on its first member; `bins::plan` now puts the members a
  traced page_faults mode runs first in every bin (then the unrun ones), so the aligned member is in the probe's link.
  Each bin is one window, so libc.so's windows do not move.
- Start-up data clusters (leg 3): `.data1` and `.rodata1` each stay one member like the relro cluster (`arsplit::CLUSTERS`); resolution-order placement had grown release `.data1` by 8 bytes past the base (0x2fc8 vs 0x2fc0) and pushed `.bss` (strcmp rescan word) onto a 4th written page. Base release (`NIJI_FULL_PROFILE=1 cargo xtask so` at 3bda6a11e) passes with 12232 bytes.
- `hot_text_products::init_written_startup_objects_are_in_the_data1_cluster` skips `__niji_split.` aliases (an
  alias is a second name of an object it counts).

## Done (do not redo)

- Legs 1-2: splitter, checks, alias rules, cluster (see D-X.242). Leg 3: the three fixes above, clippy fixes in
  arsplit.rs, plants file `handoff/STATIC-ARCHIVE-SPLIT.plants` (8 plants), release note, design flag #11157 sent
  (archive-order premise of design L1 is false for GNU ld).

## Open / next step

- Jobs on the final head (see the hand-back's JOBS): static-archive-split-gate6, -plants6 (8 plants), -counts6 = one script job (role host `work/static-archive-split/counts-sizes.sh`): wl_count over all 30 kit workloads (its release build is the §9 `NIJI_FULL_PROFILE=1 cargo xtask so` check), then the sizes table (BASE default, BASE `--gc-sections`, NEW, ratio) and empty/probe start-up faults. The job exits with wl_count's rc: read the sizes table in its log (a missing row is a failed link).
- Bar for the sizes table: NEW within 2 % of BASE `--gc-sections`; start-up faults no worse; no counts row worse.
- Developer-flow §9 start-up checks (`cargo xtask test`; `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1
  cargo xtask nextest --test hot_text_products`) `cargo xtask test` and the release `nextest --test hot_text_products` not run (the fast hot_text_products ran in the gate).
- Gate WARN lines (not failures) of hot_text_products show fault COUNTs above their bounds' headroom (e.g.
  coreutils-shaped 1283 of 1154 in 1/1000); compare with the base before reading them as this story's cost.
