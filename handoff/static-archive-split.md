# STATIC-ARCHIVE-SPLIT handoff (leg 4, STATIC-ARCHIVE-SPLIT-2)

Branch `task/static-archive-split-2` (origin/next merged at 8504ae853, which carries XTASK-SPLIT-6; sync with
`--base origin/next`). Role shiki sh3; kit counts on mei in `~/w/sas2-cnt` (no validation trees on shiki). Job
scripts in `work/STATIC-ARCHIVE-SPLIT-2/` on both hosts (`sizes.sh`, `basebuild.sh`, `basehot.sh` on shiki,
`kitcounts.sh` on mei).

## Leg 4 (review CR-STATIC-ARCHIVE-SPLIT-R1)

- Blocking 1 fixed: `member()` maps an `SHF_LINK_ORDER` section's `sh_link` to its section's index in the member
  (error if outside it); `verify()` compares the mapped link. Fixture: `.rodata.meta.fb` (`"ao"`, linked to fb).
- Blocking 2 fixed: fixture `.rodata.str1.1` holds a duplicate the link editor removes, so "xyz" moves 8 -> 4;
  `msg` reaches it by section symbol + 8 (`.reloc`) from another unit; the static-link test's `_start` exits 1 unless
  `msg` points at "xyz" (an independent check of the merge model, which `verify` shares with the splitter).
- Note 3 fixed: both sides of `verify()` canonicalise a reference to `Ref` = (place, addend), a mergeable section's
  place by offset, so a same-member reference with a nonzero addend (fixture: COMDAT group `gm`) passes.
- Note 4 fixed: D-X.242 says libc.so.6's windows stay and the order inside them changes.
- Plants `handoff/STATIC-ARCHIVE-SPLIT-2.plants` (5, all caught: `-plants.txt`).
- Not done (out of this leg's scope): review notes 1 (the step's loops scale units x object; not timed) and 2 (one
  shared xtask ELF reader): separate stories if wanted.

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
- Leg 4 jobs (shiki unless noted), code head c09fe6856 (later commits: handoff only): gate1 green (direct tier),
  plants2 5/5 caught, precheck green. basebuild2 (BASE release static products in the kit cache), basehot (BASE fast
  hot_text_products with counts shown) and basehot-rel (BASE release) are done: logs `~/logs/static-archive-split-2-*`.

## Open / next step (leg 5)

1. **BLOCKER (startup2 = `cargo xtask test` on the code head): 35 failures.** Most are `s22_cancel` (conformance
   binary SIGSEGV, status 139: `reader()` calls address 0 where `__pthread_unwind_next` should be; that binary has no
   `__pthread_unwind_next` symbol). Also `forced_unwind_products::static_programs_unwind_with_the_unwinder_they_link`
   (static `plain.niji` SIGSEGV) and `noproc_products::noproc_equals_the_reference` (get_nprocs line counts; maybe
   host). No other branch's log on shiki shows these, so treat them as this story's until shown otherwise.
   Evidence so far: the `s22_cancel` binary was built 21:19 (in the first §9 job, which `gate 16G` killed for memory).
   Relinking the same source against the current fast products, both with `scripts/niji-cc` and with the harness's
   line (`cc -std=c17 -O1 -static -nostdlib -fno-builtin -Wl,--gc-sections`, crt1, libc.a), extracts c-s7292.o and
   RUNS (exit 0). So either that cached binary is stale, or the failure depends on the products at that moment.
   Job `static-archive-split-2-unwind-recheck` (shiki) removes the cached s22_cancel and reruns
   forced_unwind_products, s22_threads_clauses and noproc_products: read it first. If forced unwind still crashes,
   gdb the static `plain.niji` (libniji only). Suspects: the `.eh_frame` split (CIE copies, personality and LSDA
   references through proxies) or `_Unwind_ForcedUnwind` (only weakly referenced by niji-unwinder.o; no member
   defines it in the trace).
2. Then rerun section 9 in ONE job with `~/bin/gate 32G` (16G is too small for `cargo xtask test`): `cargo xtask
   test && NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products
   --no-capture`, then `work/STATIC-ARCHIVE-SPLIT-2/sizes.sh 8504ae8532e2d21da1d6025251638e7074be8f75 ~/w/sh3`
   (needs sh3's release build; empty/probe/hello/sortl/fmt sizes, faults, instructions; exits 1 past 2 %).
3. Mei job `static-archive-split-2-kitcounts` (started from `~/w/sas2-cnt`, synced at 717c3fc2d = same code):
   WL_LINK=static wl_count over the 30 workloads, checks every kit binary is static, kit sizes table vs BASE
   `--gc-sections`, `--version` faults. Read its tail; it exits 1 on a size row over 2 %.
4. hot_text_products WARN (#11202), fast profile, BASE (basehot) vs NEW (gate1), same host: startup-only 10 vs 10
   faults (the WARN is the glibc reference reading 28 vs 29: not this story); first localtime_r (and + mktime) 34 vs
   36 faults, reference 31 both: **+2 faults, this story's**. Compare the release numbers (basehot-rel vs item 2)
   before calling it a cost; the release run is the bound.
