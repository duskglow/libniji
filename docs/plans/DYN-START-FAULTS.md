# DYN-START-FAULTS: where a dynamic start's extra page faults go, and the work left to parity

Findings only; no product code changed. Question (owner 12-14): how much work is left before libniji's dynamic page
faults reach glibc's. Clean room: glibc 2.39 (the distribution's, 2.39-0ubuntu8.9) was measured as a black box: fault
counts and the mapping each fault hits. No glibc source was read, and no glibc symbol is used below.

## 0. Answer

A dynamic `--version` start costs libniji 22 to 36 more page faults than glibc under `LANG=en_US.UTF-8` (the
nightly's environment), and 15 to 24 more under `LC_ALL`/`LANG` unset (C). Five causes account for most of it, plus
gawk's libc text and a few single pages (section 3). Every one of them is libniji's own memory use or layout. None is a kernel difference or a difference in how segments are mapped:
the kernel maps both loaders and both programs the same way, and the program image itself faults 1 to 3 times *less*
under libniji. The four largest, in faults per start (median of the four programs, en_US):

| cause | extra faults per start | kind |
|---|---|---|
| heap: metadata pages plus one page per size class at start | +6 (ls) to +10 (gawk) | layout and work |
| libc.so.6 relocated data: 11 pages written vs 6 | +5 | layout |
| loader stack depth: 5-6 stack pages vs 1-2 | +3 to +5 | work |
| locale start in a UTF-8 locale (archive, alias file, state block) | +3 to +6 (0 in C) | work |
| ld.so text and ld.so state | +4 | layout |

**Estimate** (section 4): the first three fixes (heap start footprint, UTF-8 locale start, loader stack) bring the
nightly's dynamic page-fault geomean from 1.086 to about 1.03, with 3 rows still over 1.10. All five bring it to about
1.01 with 2 rows over (bash-loop and du). Those two rows' excess is mostly not start-up: their heap growth is covered
by HEAP-DESIGN-ANALYSIS. Full per-start parity (−27.5 per start) gives about 0.99 and no row over 1.10.

## 1. Measurement (step 1)

* Host: the Zen 1 build host (AMD EPYC 7551, Linux, perf 6.8). A single build role, quiet (load average 0.2) apart
  from this story's own product build, which had finished before any count below was taken.
* libniji: current next `6b761cb1e`, products built with the shipped profile (`NIJI_FULL_PROFILE=1 cargo xtask so`,
  job `dyn-start-faults-attribute-so`). Programs: the 12-14 nightly's dynamic kit binaries (coreutils 9.12 `ls`, sed,
  bash, gawk 5.4.1). Their embedded loader and libc paths were rewritten to a path of the same length that holds the
  current-next products, so the program files and their layout are byte-for-byte the kit's except for that string.
  glibc: the nightly's glibc kit (the same programs linked against the system glibc).
* Counts: `perf stat -e page-faults` of `<prog> --version`, 5 runs, median. Environment `env -i PATH=/usr/bin:/bin`
  plus `LANG=en_US.UTF-8` ("en"), or nothing more ("C").
* Fault maps: `perf record -e page-faults -c 1 -d` of the same start, 3 runs, `perf script --show-mmap-events`. Each
  fault goes to the newest mapping holding its address. File mappings are split by ELF section (file offset =
  mapping offset + address − mapping start). An anonymous mapping that begins where a file's writable mapping ends
  is that file's bss. Each fault's touching code is recorded too. Each map's total was within 2 of the
  `perf stat` median (scratch `rec.sh`, `classify.py`, `group.py`; not committed).
* Existing tooling: the `page_faults.c` modes, hot-text traces and the bins/traced-set reports measure libniji's own
  traced text and data windows per mode. They do not give faults per mapping for an arbitrary program under both C
  libraries, so this used the same perf-based map as WL-KITS-RED-CAUSES section 2.

Environment matters (ls, faults per start): glibc 65 (C) / 76 (en) / 84 (C.UTF-8). libniji at `935bc61ef` (the
nightly): 80 / 100 / 82. The nightly's per-start numbers (ls 77 vs 100) are the en case. Under C.UTF-8 ls is
already at parity (glibc 84, libniji 82). Current next is within 1 to 2 faults of the nightly's build on every
program.

## 2. Per-mapping attribution (step 2)

Median of 3 maps per row; "measured" is the perf-stat median of 5. Each cell is glibc / libniji / difference.

**en (`LANG=en_US.UTF-8`, the nightly's environment)**

| mapping | ls | sed | bash | gawk |
|---|---|---|---|---|
| ld.so text | 3 / 5 / +2 | 4 / 6 / +2 | 4 / 6 / +2 | 3 / 5 / +2 |
| ld.so read-only (headers, rodata) | 2 / 2 / +0 | 2 / 2 / +0 | 2 / 2 / +0 | 2 / 2 / +0 |
| ld.so data, relro, bss + its anonymous state | 7 / 9 / +2 | 7 / 9 / +2 | 7 / 9 / +2 | 8 / 10 / +2 |
| libc text | 18 / 15 / −3 | 18 / 16 / −2 | 18 / 16 / −2 | 18 / 23 / +5 |
| libc read-only (headers, rodata, symbol tables) | 6 / 6 / +0 | 6 / 6 / +0 | 6 / 6 / +0 | 6 / 6 / +0 |
| libc relocated data (relro, `.data1`, `.data`) | 6 / 11 / +5 | 6 / 11 / +5 | 6 / 11 / +5 | 6 / 11 / +5 |
| libc bss | 7 / 8 / +1 | 7 / 8 / +1 | 7 / 7 / +0 | 7 / 7 / +0 |
| anonymous: heap, libc state, TLS | 5 / 16 / +11 | 5 / 18 / +13 | 5 / 18 / +13 | 12 / 30 / +18 |
| stack | 2 / 5 / +3 | 1 / 6 / +5 | 2 / 6 / +4 | 1 / 6 / +5 |
| vdso, vvar | 1 / 2 / +1 | 1 / 2 / +1 | 3 / 3 / +0 | 1 / 2 / +1 |
| locale files | 7 / 10 / +3 | 7 / 10 / +3 | 7 / 10 / +3 | 7 / 10 / +3 |
| the program itself | 12 / 9 / −3 | 10 / 7 / −3 | 32 / 31 / −1 | 28 / 26 / −2 |
| libm.so.6 | - | - | - | 9 / 8 / −1 |
| **sum of the rows** | 76 / 98 / **+22** | 74 / 101 / **+27** | 99 / 125 / **+26** | 108 / 146 / **+38** |
| **measured** | 77 / 99 / **+22** | 74 / 101 / **+27** | 100 / 125 / **+25** | 109 / 145 / **+36** |

**C (no locale variables)**

| mapping | ls | sed | bash | gawk |
|---|---|---|---|---|
| ld.so text | 4 / 6 / +2 | 4 / 6 / +2 | 4 / 5 / +1 | 3 / 6 / +3 |
| ld.so read-only | 2 / 2 / +0 | 2 / 2 / +0 | 2 / 2 / +0 | 2 / 2 / +0 |
| ld.so data, relro, bss + anonymous state | 7 / 9 / +2 | 7 / 9 / +2 | 7 / 9 / +2 | 8 / 10 / +2 |
| libc text | 18 / 14 / −4 | 18 / 16 / −2 | 18 / 16 / −2 | 18 / 22 / +4 |
| libc read-only | 6 / 5 / −1 | 6 / 5 / −1 | 6 / 5 / −1 | 6 / 5 / −1 |
| libc relocated data | 6 / 11 / +5 | 6 / 11 / +5 | 6 / 11 / +5 | 6 / 11 / +5 |
| libc bss | 7 / 6 / −1 | 7 / 6 / −1 | 7 / 5 / −2 | 7 / 5 / −2 |
| anonymous: heap, libc state, TLS | 2 / 11 / +9 | 2 / 11 / +9 | 2 / 11 / +9 | 9 / 22 / +13 |
| stack | 2 / 6 / +4 | 2 / 6 / +4 | 2 / 6 / +4 | 2 / 6 / +4 |
| vdso, vvar | 1 / 1 / +0 | 1 / 1 / +0 | 3 / 3 / +0 | 1 / 1 / +0 |
| the program itself | 10 / 10 / +0 | 10 / 7 / −3 | 32 / 30 / −2 | 26 / 25 / −1 |
| libm.so.6 | - | - | - | 9 / 8 / −1 |
| **sum of the rows** | 65 / 81 / **+16** | 65 / 80 / **+15** | 89 / 103 / **+14** | 97 / 123 / **+26** |
| **measured** | 66 / 81 / **+15** | 64 / 79 / **+15** | 88 / 104 / **+16** | 99 / 123 / **+24** |

Bar check: on every program in both environments, the difference column is within 2 of the measured difference
(largest gap: gawk en, +38 vs +36).

Where the rows fall in the brief's list: the GOT and PLT live in "libc relocated data" (libniji's libc.so.6 is
`BIND_NOW` with 48 RELA and 71 RELR entries). TLS setup is in "anonymous" (E9). Brk/heap and libc state are in
"anonymous" (E2, E6, E9). No locale file other than `locale-archive` and `locale.alias` is mapped at start.

## 3. Evidence lines and causes (step 3)

Touching code is from map 1 of each program (current next). Rust paths are shortened.

* **E1. libc relocated data, +5 on every program, both environments (layout).** The relocations of libniji's
  libc.so.6 write 1,634 words (13 KiB, 3.2 pages if packed) and touch 11 pages: all 8 relro pages, and all 3 pages of
  `.data1`. The relro pages are `.data.rel.ro` pages 0x542000-0x548000 with 150 to 298 words each. One of them,
  0x549000, holds only the last 40 words of `.got`: `.got` starts at 0x548fb0 with size 0x190 and so crosses a page
  boundary. The three `.data1` pages carry 10, 1 and 75 words; `.data1` is the hot-state section `xtask coldbss` builds.
  glibc's libc.so.6: 1,214 words on 6 pages, matching its 6 faults. The writer is the loader's
  `reloc::pass1` / `relr_checked` (7 + 1 relro faults, 3 `.data1` faults). The measured 11 vs 6 is exactly the page
  count.
* **E2. Heap, ls +6, gawk +10 (layout and work).** libniji's heap is one 32 MiB reservation. ls (en) touches 11
  of its pages: 3 head and bitmap pages (`Heap::refill`, window offsets 0, 4, 8 KiB), 2 thread-cache pages
  (`Heap::first_cache`, at the end of the 16 MiB window), and 6 slab windows with 1 page each, one per size class
  in use. The first writers in those windows are catalog `bind`, `intern`, `record_for`, `conv::internal_move` twice
  and `copy_avx2`. glibc's heap for the same start is 5 pages. gawk: 22 heap pages vs 12, of which gawk's own block
  allocator first-touches 7 vs 2, because its blocks land on fresh class pages. HEAP-DESIGN-ANALYSIS (M2, line 21)
  already names "a page per class in use" as inherent to segregated storage. This is that cost at start-up scale. C: 10
  heap pages for ls.
* **E3. Stack, +3 to +5 (work).** libniji touches 5 to 6 stack pages vs glibc's 1 to 2. Touchers: `ld::link::link` 2,
  `ld::image::image_spans` 1, `Elf::bytes_at` / `Verdefs::hashes` 1, `reloc::fill_wants` or `reloc::pass1` 1,
  `niji_ld_start` 1, plus the kernel's own 1 to 2 at exec (which glibc pays as well). The loader's frames reach about 20 KiB
  deep.
* **E4. ld.so text, +2 (layout).** 5 to 6 pages of libniji's ld.so text vs 3 to 4. Touchers: `niji_machine_ld_entry`,
  `niji_machine_equal`, `niji_hot_equal_rest`, `tls::layout`, `symbols::needed_version_name`. They sit on separate
  pages of a 470 KiB text segment. The loader has no traced layout (DYN-START-INSTR-PROFILE).
* **E5. ld.so data and state, +2 (layout).** 9 vs 7: relro 3 faults (`bootstrap::relocate_self`; its 259 relocated words fall
  on 2 pages, and why one of them faults twice was not examined), the 448 KiB bss/`.lbss`/`.niji_ldso_span` region 4 (`niji_ld_start`,
  `move_sse2`, `link::finish`, `link::rendezvous_start`), and an 8 KiB anonymous block 1 (`link::finish`).
* **E6. UTF-8 locale start, +3 to +6 in en, 0 in C (work).** Under en only: `locale-archive` 9 pages vs 7
  (`global_locale::replace` 3, `locale::find_named` 2, `CtypeFile::parse` and its range checks 3); `locale.alias`
  mapped and read (1, by the catalog `Host::load`) plus a 4 KiB mapping it is copied into (1); a 16 KiB anonymous block
  that is absent under C, with 3 pages (`niji_internal_memset`, `global_locale::intern_locked`, `copy_avx2`); vvar 1
  (a clock read through the vdso, en only). glibc touches 7 archive pages and no alias file page. Its own en − C
  cost is +11 faults (ls), libniji's +18.
* **E7. libc bss, −2 to +1 (no gap).** 640 KiB `.bss`/`.lbss`. Touchers: `__niji_libc_early_init` 2, catalog
  `translate` 2, `start_under_niji_ld`, `intern_name_locked`, `__cxa_finalize`. On a par with glibc. No fix.
* **E8. libc text, −4 to −2 except gawk +4/+5 (layout).** The traced hot layout beats glibc for ls, sed and bash. gawk
  reaches libc code outside the traced start set (23 pages vs 18).
* **E9. Small anonymous blocks, about +1.** A 68 KiB block first written by `runtime::start_under_niji_ld` (1 page;
  probably the initial thread's TLS and thread block, not verified) vs glibc's 12 KiB thread block (2 pages). ld.so's
  8 KiB block (E5) vs glibc's 8 KiB (1).
* **E10. Smaller rows.** The program image: −1 to −3. libniji's loader reads fewer of the program's header pages.
  libm: −1. vdso: equal.

No row is a kernel or segment-mapping difference. Both loaders' mappings fault the same way: read faults on file
pages pick up the kernel's fault-around, and the first write to each private page costs a fault.

Not a cause any more: WL-KITS-RED-CAUSES G1a (the dlopen loader state built by the first ctype change). No map of
current next contains `dlopen::loader` or `fini_exit_loaded` (0 of 12 maps).

### Fixes

| id | fix | evidence | size | removes per start (**estimate**) |
|---|---|---|---|---|
| F1 | Heap start footprint: put the first thread cache and the first segment's bitmaps on pages start-up already touches (the head page or libc's hot bss), and pack the first few KiB of small blocks of different classes into one or two pages while the heap is young. Changes the heap's layout invariants (a page per class), so it needs a heap design ruling first | E2 | M-L | 6 (ls) to 10 (gawk); probably also some steady-state class pages (bash-loop, ls-l-enUS; not measured) |
| F2 | UTF-8 locale start: do not map `locale.alias` for a name that is already canonical (or read only what the lookup needs); check the archive's ctype data in proportion to what is used (the file-trust rule needs the check kept, only made proportionate); drop or shrink the 16 KiB state block and the vdso clock read | E6 | M | 4 to 6 in a UTF-8 locale, 0 in C |
| F3 | Loader stack depth: find the largest frames (`link::link`, `image_spans`, `fill_wants`, the ELF checks) and move their big buffers into loader state start-up already touches | E3 | M | 3 to 4 |
| F4 | libc.so.6 writable layout: end `.data.rel.ro` so `.got` does not cross a page (1, certain); pack `.data1`'s relocated words onto one page (0 to 2: whether its other pages are written later anyway is not measured); then order `.data.rel.ro` by relocation density or move relocation-free fields out (2 to 3 more, M) | E1 | S (first two), M (the rest) | 1 to 3 (S), 3 to 5 (with M) |
| F5 | ld.so layout: a traced hot layout for ld.so text, and its hot state (relro writes, bss touches, `link::finish` block) on one or two pages | E4, E5 | S-M | about 3 |
| F6 | gawk's start in the traced libc hot set | E8 | S | 3 to 5 for gawk only |

F3, F4 and F5 are the work the queued DYN-START-FAULTS-REST (WL-KITS-RED-CAUSES table row 4) names. This attribution
splits that work into separate pieces and adds F1 and F2, which together are the larger part.

## 4. Work to parity (step 4)

Ranking by faults removed per unit of work (S = 1, M = 2, L = 3; mid-range estimates, en): F1 about 7/2.5 = 2.8,
F2 about 5/2 = 2.5, F3 about 3.5/2 = 1.8, F4 (S part) 2/1 = 2.0, F5 3/1.5 = 2.0, F6 gawk only.

Ranked order: **F1, F2, then F3/F4/F5** (similar ratios). F4's S part is the cheapest certain win (1 fault per start)
and could go with any of them.

Estimated nightly dynamic page-fault geomean. **All numbers here are estimates.** Method: the 12-14 nightly's raw rows
(30 workloads, median per column), each row's dynamic faults minus (its program starts × the saving), over glibc's.
A start is an `exec` of a kit program. This applies one per-start saving to every program; the actual saving varies
by program (see E2, E6).

| after | saving per start (est.) | geomean | rows over 1.10 |
|---|---|---|---|
| today (12-14 nightly) | 0 | 1.086 | 17 |
| F1 | 7 | 1.061 | 9 |
| F1 + F2 | 12 | 1.044 | 5 |
| F1 + F2 + F3 | 16 | 1.029 | 3 (bash-loop, du, sed-s) |
| + F4 + F5 | 21 | 1.011 | 2 (bash-loop 1.110, du 1.108) |
| full per-start parity | 27.5 | 0.987 | 0 |

What the start-up work cannot reach alone: bash-loop (1 kit start) and du (10 starts) keep most of their excess. Theirs
is heap growth during the run (HEAP-DESIGN-ANALYSIS M2; WL-KITS-RED-CAUSES G2), which F1 helps only in part.
printf-loop (20,000 starts) is red on faults (1.179, cleared by about 7 per start in this estimate) and also on
instructions (1.262), which none of these fixes addresses (DYN-START-INSTR-PROFILE). The remaining
~6 faults per start after F1 to F5 are gawk's libc text (F6), E9 and noise.
