# WL-KITS-RED-CAUSES: handoff

Branch `task/wl-kits-red-causes` (from origin/next 1a87f7fb5). A findings story: the only change is
`docs/plans/WL-KITS-RED-CAUSES.md` (table, causes with evidence, ranked proposals) plus this note and
`handoff/reports/WL-KITS-RED-CAUSES.json`. No code, rule or threshold changed. No decision row (nothing decided).

## State
* Reproduction: job `wl-kits-red-causes-kits` on mei (role s4), `bash validation/wl_kits.sh 1a87f7fb5...`; table
  `mei:~/wl/kits/1a87f7fb50265007dd861c142d5277664ecfa41e-release/table.txt`, log `mei:~/logs/wl-kits-red-causes-kits.log`.
  The brief said keke; the dispatch gave mei. keke's 12-08 nightly (20ab6d4fb) has the same crates/ and csys/ as
  1a87f7fb5 and is the keke table of record.
* Probe results: `mei:~/work/wl-kits-red-causes/out-k/` (fault maps per column, printf instruction profile); the
  scripts are in the plan's section 2 description (scratch `faultmap.py`, `probe.sh`, not in the repo). Old kits I
  staged on mei for the 11-23/11-24 comparison were removed afterwards.

## Findings (details in the plan)
* G1a: since 11-24, `compat_ctype_objects` (CTYPE-OBJECTS-SETLOCALE-3) builds the whole dlopen loader on the first
  LC_CTYPE change: +74k instructions and +23 faults per dynamic start. Proven by the 11-23 vs 11-24 product maps and
  by LC_ALL=C vs C.UTF-8 isolation.
* G1b/G1c: the rest of the dynamic start (faults: loader stack, relocated data; instructions: ld.so's whole-table
  passes `GnuHash::symbol_count`, `Verdefs::has_hashed`, `Dynamic::versym_versions`).
* G2: static heap footprint (ls-l-enUS known since WL-NIGHTLY-1121; du regressed 11-24..11-25, most likely
  heap-walk-address-space's in-place fit; tar-c borderline).
* G3: sed-s depends on glibc's launch context; tree.tar differs per host, and du's verdict flips between hosts.

## Open questions
* du: the exact merge in de86ab08b..623550dac is not bisected (two product builds). Story 3 starts there.
* Whether the release criterion names keke or every host gets one input tree (story 6). That is a maintainer call.

## Do not redo
* The fault maps and the start isolation (numbers in the plan; stable within +-2 over 3 runs).

## Exact next step
Brief the proposals in the plan's section 3 in rank order; CTYPE-OBJECTS-NO-LOADER first (S).
