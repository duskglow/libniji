# WL-KITS-RED-CAUSES: why the nightly wl_kits release check has been red since 11-21

Findings only; no code changed. The rule (D-X.141, `validation/wl_kits.py`): every workload row <= 1.10x glibc in
instructions:u and page faults, geomean instructions:u <= 1.00. The geomeans pass (12-08 Zen 1 host: static 0.8233,
dynamic 0.8761); single rows fail. Hosts: the Zen 1 host (EPYC 7551) runs the nightly; the Skylake-SP host (Xeon 8151) is
this story's build role. Clean room: glibc was measured as a black box (counts and the mapping a fault hits); no
glibc symbol or code is used below.

## 1. The rows over 1.10 (step 1)

Sources:
* the Zen 1 host nightly logs `Zen 1 host:~/logs/nightly-wlkits-2026MMDD.log` (11-21 to 12-08; 11-25's run has no table (a kit link
  failure, fixed by WL-PREP-HEADERS); no runs 12-04 to 12-07). Table of 12-08 (sha 20ab6d4fb):
  `Zen 1 host:~/wl/kits/20ab6d4fb9af9bfabbcb7d5eeafd8e969dcc7a5c-release/table.txt`. 20ab6d4fb and current next 1a87f7fb5
  differ in no file under `crates/` or `csys/` (62 commits: headers, xtask, docs).
* Reproduction on current next 1a87f7fb5, the Skylake-SP host (this story's role; the brief named the Zen 1 host, the dispatch named the Skylake-SP host):
  job `wl-kits-red-causes-kits`, log `Skylake-SP host:~/logs/wl-kits-red-causes-kits.log`, table
  `Skylake-SP host:~/wl/kits/1a87f7fb50265007dd861c142d5277664ecfa41e-release/table.txt`. See section 1b.

### 1a. the Zen 1 host, 12-08 nightly (20ab6d4fb = next's libc code), with first night over 1.10

| kit | metric | workload | ratio | glibc / libniji | over 1.10 since |
|---|---|---|---|---|---|
| static | page faults | ls-l-enUS | 1.139 | 3130 / 3564 | 11-21 (first nightly) |
| static | page faults | du | 1.151 | 3306 / 3805 | 11-26 (1.071 on 11-24; 1.128 at 623550dac, 11-25) |
| static | page faults | sed-s | 1.104 | 212 / 234 | flaps 1.094-1.113 since 11-21 |
| static | page faults | tar-c | 1.107 | 403 / 446 | flaps 1.090-1.117 since 11-22 |
| dynamic | instructions:u | printf-loop | 1.837 | 4.37e9 / 8.03e9 | 11-21 (4.52; 1.76 from 11-23) |
| dynamic | page faults | printf-loop | 1.712 | | 11-21 (1.43; 1.74 from 11-24) |
| dynamic | page faults | md5sum 1.415, du 1.349, ls-l-enUS 1.343, seq 1.383, cut-tr-uniq 1.373, bash-loop 1.423, gzip-d 1.294, tar-gz 1.295, sed-utf8 1.289, sed-s 1.278, tar-tv 1.275, ls-lR 1.261, pipe-mix 1.250, gawk-utf8 1.243, tar-c 1.243, gawk-regex 1.219, gawk-sum 1.206, gzip-c 1.202, gawk-printf 1.177, grep-i-utf8 1.164, grep-F 1.142, grep-E 1.139 | | | all since 11-21 (1.10-1.43); every one stepped up about +0.07 on 11-24 |

Static: 4 rows (all page faults). Dynamic: 24 rows (23 page faults + printf-loop instructions). wc dynamic faults
sits at 1.093-1.111 and crosses on some nights.

### 1b. the Skylake-SP host reproduction (current next 1a87f7fb5)

Job `wl-kits-red-causes-kits` (the Skylake-SP host, exit 0, 1116 s: prep-static 444 s, workloads 667 s, 5 rounds). Verdicts:
static FAIL (1 row over 1.10, geomean 0.8175), dynamic FAIL (24 rows, geomean 0.8731).

| kit | metric | workload | the Skylake-SP host ratio | glibc / libniji | the Zen 1 host 12-08 |
|---|---|---|---|---|---|
| static | page faults | ls-l-enUS | 1.141 | 2671 / 3047 | 1.139 |
| static | page faults | du | 0.948 | 3118 / 2955 | **1.151** |
| static | page faults | sed-s | 1.100 (not over) | 221 / 243 | 1.104 |
| static | page faults | tar-c | 1.081 | 409 / 442 | 1.107 |
| dynamic | instructions:u | printf-loop | 1.395 | 5.61e9 / 7.82e9 | 1.837 |
| dynamic | page faults | printf-loop 1.564, bash-loop 1.426, ls-l-enUS 1.381, md5sum 1.345, cut-tr-uniq 1.316, seq 1.314, sed-utf8 1.279, tar-tv 1.271, tar-gz 1.271, sed-s 1.258, gzip-d 1.253, ls-lR 1.245, tar-c 1.237, gawk-utf8 1.230, pipe-mix 1.213, gawk-regex 1.198, gawk-sum 1.190, gawk-printf 1.180, gzip-c 1.171, du 1.158, grep-i-utf8 1.158, grep-E 1.144, grep-F 1.134 | | | the same 23 rows (wc 1.082 here) |

Per start (`--version`, the Skylake-SP host): ls glibc 379,384 instr / 78 faults, static 111,242 / 71, dynamic 474,679 / 136; printf
338,801 / 75, 104,852 / 61, 412,512 / 129. The dynamic rows reproduce on both hosts. The static rows other than
ls-l-enUS are near 1.10 or host-dependent (du, G3). printf-loop's instruction ratio differs by host because glibc's
own per-iteration cost does (Skylake-SP 281k, Zen 1 218k); libniji's dynamic one is about 400k on both.

## 2. Causes (step 2)

Probes on the Skylake-SP host against the current-next kits (`~/wl/kit/1a87f7fb5...-release{,-dyn}`), the Zen 1 host's input tree
(`tree.tar` md5 30afe5ba72d1 copied to `Skylake-SP host:~/work/wl-kits-red-causes/kwork`), and the Zen 1 host's 11-23/11-24 dynamic
products and kit binaries copied to the same paths on the Skylake-SP host. Fault maps: `perf record -e page-faults -c 1 -d`, each
fault classed by the mapping it hits and the libniji code that touched it (scratch `faultmap.py`, `probe.sh`; results
`Skylake-SP host:~/work/wl-kits-red-causes/out-k/`). Every count below was stable within +-2 over 3 runs.

### G1. Dynamic start-up: about +60 faults and +100k-300k instructions per program start (23 fault rows, printf-loop)

Per start (`<prog> --version`, the Zen 1 host nightly 12-08): dynamic 130-194 faults vs glibc 72-110 (+55 to +84); static is
at or below glibc (62-124). Each workload pays it once per program start, so the rows with few faults of their own
(md5sum 142, seq 133, wc 270) and the many-start rows (printf-loop 20,000 starts, bash-loop, ls/du 10 starts) are
the highest. The kit uses no other dynamic object than libniji's libc.so.6 and ld.so.

Fault map of one dynamic `ls --version` (the Skylake-SP host, current next): 137 faults vs glibc 79, static 71.

| mapping | glibc | libniji dynamic | libniji code touching the extra pages |
|---|---|---|---|
| anonymous rw | 15 | 51 | `niji_machine_move_sse2` 9 and `ld::dlopen::loader` 6 (the dlopen state, G1a), `Heap::refill` 5, `copy_avx2` 4 |
| stack | 2 | 14 | `ld::link::link` 5, `ld::dlopen::fini_exit_loaded` 4 (G1a), others 1 each |
| libc.so.6 rw (relocated data) | 7 | 13 | `niji_ld::reloc::pass1` 10 |
| libc.so.6 r-x / r-- | 19 / 6 | 19 / 9 | |

**G1a. Since 11-24: the first `setlocale` that changes LC_CTYPE builds the whole dlopen loader state.**
`crates/boundary/src/locale.rs` `compat_ctype_objects` (commit 0651a9714, CTYPE-OBJECTS-SETLOCALE-3, merged
dec27a871 between the 11-23 and 11-24 nightlies) resolves six `<name>@GLIBC_2.2.5` objects with `niji_dl_sym`. The
first loader call (`dlopen::loader`) maps `size_of::<Loader>()` and copies the start objects into it, and at exit
`fini_exit` now finds a loader and runs `fini_exit_loaded` (its frame touches 4 stack pages). Evidence:
* the Zen 1 host's 11-23 (1c70414bd) vs 11-24 (de86ab08b) dynamic products, same `ls --version` on Skylake-SP host: 113 -> 136 faults
  (the Zen 1 host nightly: 114 -> 139). The new touchers in the 11-24 map are exactly `dlopen::loader`, `move_sse2` (the copy)
  and `fini_exit_loaded`. Neither is in the 11-23 map.
* Isolation on current next (the Skylake-SP host, 3 runs each, `ls --version`):

  | | LC_ALL=C (no ctype change) | LC_ALL=C.UTF-8 | cost of the change |
  |---|---|---|---|
  | glibc | 212,878 instr / 66 faults | 384,982 / 85 | +172k / +19 |
  | libniji static | 25,107 / 47 | 40,638 / 50 | +15.5k / +3 |
  | libniji dynamic | 310,714 / 91 | 400,500 / 117 | +89.8k / +26 |

  The dynamic-only part of a ctype change is about +74k instructions and +23 faults per start. A start pays it when
  the program's `setlocale(LC_ALL, "")` changes LC_CTYPE from "C" (a UTF-8 environment; not the rows that set
  LC_ALL=C). The nightly's per-start counts (the Zen 1 host `ls --version` dynamic 138) match the UTF-8 case measured here
  (137 under LANG=en_US.UTF-8), so its starts pay it.
* No landed or open story fixes it (ops status 12-08).

**G1b. The rest of the dynamic start's faults (+25 per start with LC_ALL=C: 91 vs 66).** The loader's stack
(`ld::link::link` 5 pages, deep frames), relocation writes into libc.so.6's data (`reloc::pass1` touches 10 pages vs
glibc's 7 for the same mapping), and the loader's and heap's anonymous pages. The DYN-START-* stories worked this
area (DYN_TRUE_BOUND 67 for the release startup-only program); none is open now.

**G1c. Dynamic start instructions (printf-loop's 1.837).** Without a ctype change a dynamic start costs 311k user
instructions vs glibc's 213k and libniji static's 25k. Profile of 200 dynamic `printf '%s %d %x\n' a i i` starts
(`perf record -e instructions:u`, printf process only): ld.so holds most of it, led by three passes over whole
symbol tables at every start: `GnuHash::symbol_count` 11.6%, `Verdefs::has_hashed` 6.3%,
`Dynamic::versym_versions` 5.6%, then `ld::link::link` 4.6%, `reloc::pass1` 4.6%, `Dynamic::once` 3.8%,
`Elf::image_span_kind_with` 3.6%, `start::ld_env` 3.4%, `Elf::dynamic` 3.3% (the ELF parse and check functions add
about 12% more). printf-loop at 1.10 needs about 160k fewer instructions per start on the Zen 1 host (401k -> 240k per loop
iteration), so G1a (74k) alone does not clear it.

### G2. Static heap footprint: ls-l-enUS, du, tar-c (3 static fault rows)

Fault maps of one run of the workload's command (the Skylake-SP host, the Zen 1 host's tree):

| command | glibc | libniji static | where libniji's extra pages are |
|---|---|---|---|
| `LC_ALL=en_US.UTF-8 ls -lR tree` | 372 | 414 (+42) | anonymous (heap) 285 pages: ls's `gobble_file` first touch 148, `copy_erms_a64` 26, `memmove` 21, `Heap::refill` 13, `sort_files` 8 |
| `du -s tree` | 381 | 357 (-24) | anonymous 313: `memmove` first touch 271 (copies into fresh pages) |
| `tar -cf - -C tree . \| cat` (with the shell and cat) | 345 | 375 (+30) | anonymous: `fill_erms` 30, `memmove` 20, `Heap::refill` 16, `move_avx2` 10 |

* **ls-l-enUS** (since the first nightly): the +42 pages per run match WL-NIGHTLY-1121's +43 heap pages (same
  touchers). That story found it and handed it to a heap story. No heap story has it yet.
* **du**: it regressed between 11-24 (de86ab08b, 1.071) and 11-25 (623550dac, 1.128). The same static du binaries
  on the Skylake-SP host (the Skylake-SP host's tree): 273 -> 282 faults per run, all of it in `memmove` first touches (188 -> 197), i.e. a growing
  block that moves to fresh pages on growth. The range holds three heap merges: heap-walk-address-space (af62ba45a:
  56 size classes, 8 per doubling, so the realloc in-place fit changed (`realloc_in_place_fit_rule`: 481 stays,
  480 moves)), heap-find-depth-need-3 (6009cd053) and internal-alloc-routing-3 (56554f82b). The change to the
  in-place fit is the most likely one. Not bisected (two product builds, about 40 min of the Skylake-SP host).
* **Host dependence of du (measurement, see G3):** on the Skylake-SP host, libniji static du is below glibc both on the Skylake-SP host's own
  tree (282 vs 299) and on the Zen 1 host's tree.tar freshly extracted (357 vs 381). On the Zen 1 host the nightly has 380 vs 331 per run.
  So the static du row depends on the host's tree as found on disk, not only on tree.tar's content.
* **tar-c** flaps around 1.10 (1.090-1.117). Its extra pages are heap fill and copy in the same allocator paths.

### G3. Measurement issues (evidence; the rule and thresholds stay as they are)

* **sed-s static (1.104, flapping):** WL-NIGHTLY-1121 measured glibc's sed heap at 27 pages under the kit's
  `sh -c "env ..."` launch and 68-73 run directly. Run directly, libniji is below glibc (105 vs 136). The row's verdict
  depends on glibc's launch-context heap count, 22 faults out of 234. A real 22-page gap still exists in this launch
  form (`Heap::refill` 13, `memset` 12 in libniji's heap), so it is not only an artefact.
* **Inputs differ per host:** `~/wl/work/tree.tar` differs (the Zen 1 host 30afe5ba72d1, the Skylake-SP host 006fe7b231e5), and du gives
  opposite verdicts on the Skylake-SP host for both. The table is valid only for the host it ran on. The release criterion should
  name the host (the Zen 1 host) or ship one tree.
* **The shell is counted:** each kit command runs under the host's `sh -c` (and `cat`, `env`), linked against
  glibc and counted in all three columns. This is fair (the same in every column) but makes small rows' ratios
  depend on the shell's own faults. It is not a cause of any red row.

## 3. Proposed stories (step 3), ranked by rows fixed per effort

| rank | Id | size | cause | rows it can move | done looks like |
|---|---|---|---|---|---|
| 1 | CTYPE-OBJECTS-NO-LOADER | S | G1a | grep-F (482 -> ~459 vs 422) and grep-E (493 -> ~470 vs 433) below 1.10 (estimated from -23 faults per start); the other dynamic fault rows back by about the 11-24 step (+0.07); printf-loop instructions about -0.34 (74k x 20,000 / 4.37e9) when every start pays it | the six legacy ctype objects resolve without building the dlopen loader state (a start-scope lookup over the start objects, or no lookup when no start object has a COPY of them); dynamic `ls --version` with LC_ALL=C.UTF-8 costs at most static's +3 faults and +16k instructions over LC_ALL=C; a test pins "no dlopen state after setlocale" |
| 2 | LD-START-TABLE-WALKS | M | G1c | printf-loop instructions (needs about -160k per start with G1a's 74k); geomean dynamic | `GnuHash::symbol_count`, `Verdefs::has_hashed`, `Dynamic::versym_versions` not run over libc.so.6's whole tables at each start (done once at build, cached in the image, or made lazy); dynamic `printf` start at or below glibc's instructions:u on the Zen 1 host; DYN_START_INSTR bound lowered |
| 3 | HEAP-GROWTH-IN-PLACE | M | G2 du (+ tar-c) | du static (1.151), tar-c static (1.107) | bisect de86ab08b..623550dac with the du binary (two builds); then large-block growth extends in place or remaps instead of copying to fresh pages; du static faults <= 1.10x glibc on the Zen 1 host, no measured row slower |
| 4 | DYN-START-FAULTS-REST | M-L | G1b | the remaining dynamic fault rows after 1 (need about -30 more faults per start) | the loader's stack depth (`ld::link::link`), relocated-data pages (`reloc::pass1` 10 vs 7) and anonymous pages cut; dynamic `--version` per-start faults within 1.10x glibc on the Zen 1 host |
| 5 | LS-HEAP-FOOTPRINT | M | G2 ls-l-enUS | ls-l-enUS static (1.139) | per size class page counts for `ls -lR tree` (WL-NIGHTLY-1121's next step); the +42 pages per run removed; row <= 1.10 on the Zen 1 host |
| 6 | WL-KITS-ONE-INPUT | S | G3 | none directly; makes the verdict host-independent | one tree.tar for every host (or the rule names the Zen 1 host); sed-s's launch-context dependence recorded next to the row |

No one-line fix is obvious and proven. Story 1 is the nearest: its trigger is one function
(`compat_ctype_objects`), but the alternative lookup has to keep the D-numbers of CTYPE-OBJECTS-SETLOCALE (an old
binary's COPY of an object must still be found), so it is a small story, not a line.
