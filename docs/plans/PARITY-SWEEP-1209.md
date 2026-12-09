# PARITY-SWEEP-1209: every non-libm row where libniji is more than 5% worse than glibc, ranked

Findings only; no product code changed. Story premise (owner 12-09): the rows not yet at parity are spread over
several tables, and no single ranked list exists. libm rows are out of scope (they wait for the owner's libm
structural review): `cbench_libm` and the libm/complex per-call specs were not run, and none is listed.

Clean room: glibc 2.39 was measured as a black box only (instruction and fault counters, through the repo's own
harnesses). No glibc, other-libc or libm source was read.

## 1. Sources and what was run

All new numbers come from current next **f67e895ae** on **the Zen 1 host** (AMD EPYC 7551), which is also the
wl_kits nightly host. Instructions:u are deterministic (sd 0.00 in every per-call row). Page faults are the lowest
of 5 runs. Time is not used.

| Table | Run here? | Job label (Zen 1 host) | Output |
|---|---|---|---|
| wl_kits (30 workloads; glibc / static / dynamic; per-start `--version`) | yes, fresh: the last nightly (12-08, 20ab6d4fb) predates 93 changed files under `crates/` and `csys/` | `parity-sweep-1209-wlkits` (2663 s) | `~/wl/kits/f67e895ae056c73651dd9de941c130fa8555f191-release/table.txt` |
| per-call (`validation/wl_percall.sh`), 46 non-libm specs, libniji **dynamic** (WL_LINK=dynamic, the way users run it), glibc dynamic, LC_ALL=en_US.UTF-8 | yes | `parity-sweep-1209-percall` | `~/work/PARITY-SWEEP-1209/percall/<spec>.txt` |
| per-call, 12 of those specs with libniji **static**, to split the dynamic-call share | yes | `parity-sweep-1209-percall-static` | `~/work/PARITY-SWEEP-1209/percall-static/` |
| cbench counted rows (`cargo xtask bench --counters-only`, static link both sides), every cbench program but cbench_libm | yes | `parity-sweep-1209-cbench` (1948 s) | `~/work/PARITY-SWEEP-1209/cbench/counters*.tsv` |
| cbench time-only programs (`cbench_thread`, `_netdb`, `_nscache`, `_aio`, `_services`: no counted rows) | **no**. Timing needs a booked timing host. Thread costs are covered by per-call `thread_cost` | - | - |
| hot-text and fault bounds (`crates/core/tests/data/hot_text_bounds.tsv`) | **no** (bounds only, not re-run). The measured start-up rows are the wl_kits per-start table and `cbench_startup` (section 2.1) | - | - |
| desktop dynamic start (inkscape, kcalc, gtk3-demo) | **no**, reused from `docs/plans/LOADER-SYMBOL-CACHE.md` (Skylake-SP host, 12-08) | - | - |
| kernel-side start-up residual | **no**, reused from `results/perf-gap-structure/README.md` (11-23, Skylake-SP host) | - | - |

**The full table** is `docs/plans/PARITY-SWEEP-1209-rows.tsv`: 445 rows (245 per-call dynamic, 114 per-call static,
56 cbench counted, 31 wl_kits). Columns: source, link, row, glibc, libniji, ratio, unit, note. Eight per-call `qsort`
rows have `check` = MISMATCH. These sorts make a different number of comparisons, so that glibc number is no
reference, and they are not ranked below.

**The dynamic-call share is small.** For the same row, static libniji is 0 to 2 instructions below dynamic libniji
(fstat 25 / 27, memcmp_hd_96 32 / 32, strcpy_80 85 / 87, fgetwc_unlocked_ascii 87 / 89). The one exception is
`strcmp_64_mix` (77 / 87). So the per-call gaps below are in libniji's own code, not in PLT or IFUNC hops.

## 2. The rows

### 2.1 Per start (every dynamic process pays these)

wl_kits per start (`<prog> --version`, median of 3, instructions:u / page faults):

| prog | glibc | libniji static | libniji dynamic |
|---|---|---|---|
| ls | 379,136 / 79 | 108,279 / 68 | 397,701 / 109 |
| printf | 338,381 / 73 | 101,887 / 59 | 335,777 / 103 |
| gawk | 644,935 / 114 | 279,039 / 118 | 811,656 / 158 |
| sed | 563,244 / 78 | 194,108 / 72 | 477,862 / 110 |
| tar | 916,290 / 85 | 567,180 / 78 | 982,632 / 118 |
| bash | 470,293 / 102 | 103,376 / 93 | 572,186 / 140 |

All 18 kit programs: dynamic start is **+28 to +44 faults** over glibc (1.28 to 1.43 per start). On 12-08 it was
+55 to +84. Dynamic start instructions range from 0.90 (sed) to 1.26 (gawk) of glibc; most programs are within ±5%.
Static start is at or below glibc in instructions everywhere. Its faults are at or below glibc except gawk 118/114,
make 115/105 and sort 81/76.

`cbench_startup` (static, counted): `startup_instr_c` 2,236 against glibc static 117,437 (0.019); printf 0.417,
setlocale 0.391, wctype 0.394, kernel instructions 0.226. No static start-up row is over 1.05.

### 2.2 wl_kits workloads (the D-X.141 rule: each row <= 1.10, geomean <= 1.00)

Verdicts on f67e895ae: **static FAIL** (3 rows, geomean instructions 0.8125); **dynamic FAIL** (23 rows, geomean
0.8616).

| kit | metric | rows over 1.10 (ratio) | 12-08 nightly |
|---|---|---|---|
| dynamic | instructions:u | printf-loop **1.135** | 1.837 |
| dynamic | page faults | bash-loop 1.296, sed-s 1.275, ls-l-enUS 1.261, du 1.247, printf-loop 1.233, gawk-regex 1.230, gawk-sum 1.204, sed-utf8 1.192, ls-lR 1.184, gawk-printf 1.181, tar-tv 1.179, md5sum 1.177, cut-tr-uniq 1.172, tar-c 1.171, gawk-utf8 1.156, tar-gz 1.150, grep-E 1.147, grep-F 1.142, seq 1.132, pipe-mix 1.127, gzip-d 1.115, grep-i-utf8 1.103 | the same rows, 1.13 to 1.43 |
| static | page faults | ls-l-enUS 1.131, du 1.129, sed-s 1.106 | the same, plus tar-c (now 1.085) |

The dynamic fault rows are the per-start +28 to +44 of section 2.1, scaled by how many faults the workload has of
its own. **printf-loop** costs 314.9k instructions per iteration dynamically, against glibc's 277.6k (+37k). Yet
`printf --version` starts are at parity (335.8k vs 338.4k). So the remaining instruction gap comes from what a
`printf "%s %d %x\n"` run does that `--version` does not (formatting's first use in a fresh process), and the
current per-start probe does not attribute it. The advisory task-clock column shows dynamic grep-F 1.198 and
grep-E 1.274. Not a verdict (build host, not booked).

### 2.3 Per call, grouped (Zen 1 host, libniji dynamic unless marked; instructions per call, glibc / libniji)

| group | rows (glibc / libniji, ratio) | reach |
|---|---|---|
| **core string kernels, mid sizes** | strlen_128 44 / 65 (1.48), memchr_128 62 / 93 (1.50), rawmemchr_128 45 / 61 (1.36), memcpy_1024 and memmove_1024 135 / 170 (1.26), strcmp_eq_16..65 31-45 / 40-56 (1.22-1.29), memcmp_eq_32 29 / 38 (1.31), memset_129..1024 37-82 / 44-103 (1.19-1.26), memset_a_1279/1280 96 / 117 (1.22), strnlen_256 1.09; memcpy/memmove/memset at 16-128 bytes +2 to +3 (1.08-1.12) | every program, many calls |
| **string copy and compare, short** | strcpy_80 and stpcpy_80 43 / 87 (2.02), strncpy and stpncpy 5..40 bytes 1.17-1.75 (+7 to +24), the `_chk` forms 1.10-1.40, strcmp_64_mix 65 / 87 (1.34), strcmp_16_mix 1.39; memcmp/bcmp/__memcmpeq head-differs 25 / 32 (1.28), meq 21 / 27; cbench static the same shape (`__memcmpeq_tail_32` 1.49, `memcmp_diff8_*` 1.20-1.25) | every program |
| **system-call wrappers** | write_4k_ref (plain `write`) 21 / 67 (**3.19**, +46); statx_file 26 / 47 (1.81); fstatat 22 / 35 (1.59); fstat 18 / 27 (1.50); stat 26 / 35 (1.35); timer_settime 25 / 53 (2.12); cbench static `sys_close_ebadf` 1.09, `waitpid_echild` 1.13 | every write; every stat-heavy tool (ls -l, du, find) |
| **stdio byte paths** | fwrite_4k 644 / 700 (1.09) and fwrite_4k_thru 455 / 508 (1.12), both about the `write` wrapper's +46; fread_32k 177 / 259 (1.46), fread_32k_feof 1.44, fread_small 1.09; getline gl_4k 176 / 202 (1.14), gl_big 1.11, strstr_getline gl_80 1.06; ferror 1.22, clearerr_unlocked 1.38 | line and block I/O: sed, awk, md5sum, cat-like tools |
| **stdio after a second thread exists** | flockfile_nest_mt 92 / 171 (1.86), putc_devnull_mt 1.55, getc_file_mt 1.42, fgets_line_mt 1.42, fputs_devnull_mt 1.17 | threaded programs |
| **heap** | realloc_chain 179 / 298 (**1.67**) | every growing buffer (getline, obstack-style growth) |
| **locale queries and ctype** | setlocale_query 44 / 73 (1.66), setlocale_query_all 1.63, uselocale_query 22 / 30 (1.36), nl_langinfo_l codeset/mon 1.40-1.50, isalpha_c 19 / 26 (1.37), `__ctype_b_loc` 14 / 16, iswalpha_ascii 22 / 35 (1.59), towlower_cjk 1.44, towupper_l 1.10, wcwidth 1.11; cbench static towctrans_tolower/toupper_utf8 37 / 61 (1.65), towupper_utf8 1.32, wcwidth_utf8 1.16 | per character in UTF-8 tools (ls width, grep -i); queries a few times per process |
| **multibyte and wide** | fgetwc_unlocked 35-98 / 89-153 (1.56-2.58), fgetwc/getwc/getwchar 1.19-1.43, fgetws 255-405 / 685-864 (2.13-2.69), ungetwc+fgetwc 1.67; printf %ls 755 / 1,692 (2.24), %lc 2.18; iconv_short 544 / 779 (1.43); mbstowcs_short 1.27; strxfrm_short 4,217 / 7,150 (1.70) | programs using wide stdio (rare in base tools) |
| **directory walks** | nftw_phys_38 4,792 / 8,868 (1.85), fts_phys_38 1.61, fts_tree_1000 754 / 1,211 per entry (1.61); cbench static fts_physical_1000 1.053 | programs using libc's fts/nftw (coreutils and findutils carry their own fts) |
| **NSS** | getpwnam_r_root 3,192 / 4,760 (1.49), getaddrinfo_localhost 12,306 / 15,171 (1.23) | ls -l, id, ssh, any name lookup |
| **regex, fnmatch, wordexp** | regcomp_literal_nosub 9,976 / 17,043 (1.71), rx_backref_long_c 1.68; wordexp 1.07-1.90 (we_arith_long 1.90); cbench static wordexp_quoted 1.44 | regcomp once per grep/sed; wordexp rare |
| **gettext** | gettext_language_steady 466 / 649 (1.39; cbench static 1.65), gettext_found 1.15, ngettext_found 1.10 | every translated message in a localized program |
| **small entries** | imaxdiv 18 / 29 (1.61), strcasecmp_c_16 54 / 63, strncasecmp_c_64 1.11, cbench static strcasecmp_* 1.15-1.44, errno_location +1, printf `%*s` 1.08, putenv cycle 1.08 | low |
| **cold first-use rows** (`cold.c`, in the spec's own unit) | cold_setlocale_enUS 2.35, cold_setlocale_env 1.96, cold_textdomain_CUTF8 2.25, cold_localtime_r 1.85 | once per process |

Rows now **ahead** of glibc that earlier tables listed as gaps: every thread row (`pthread_exit` 5,250 vs 9,540,
create+join 1,396 vs 2,291, cancel at depth 10 5,363 vs 22,476: UNWIND-NO-HANDLER-SKIP and THREAD-CREATE-COST),
`strcoll_short` (82 vs 3,290), all setlocale-to-a-locale rows (0.05-0.22), localtime_r/mktime (0.50-0.67),
printf family (0.46-0.93), malloc_free, fopen_fclose, opendir.

## 3. Ranking: gap x reach

Reach classes: **S** = every dynamic process start; **C** = per call of a function nearly every program calls
often; **T** = per call in a tool class (file walkers, locale/UTF-8 text, threads); **R** = rare path. Inside a class,
rows are ordered by (libniji - glibc) per call x how often a typical program makes the call (the per-call spec's
`typical_calls`, where the spec has one). "Covered" names a running, ready or queued story from `ops status`
(12-09 00:55Z). Only the story name is checked; I did not read those stories' briefs.

| rank | gap | reach | size of gap | cause hypothesis (one line) | covered? |
|---|---|---|---|---|---|
| 1 | dynamic start page faults (22 wl_kits rows, rule FAIL) | S | +28 to +44 faults per start (1.28-1.43) | written pages at start: the loader's deep stack frames (`ld::link::link`), relocated data of libc.so.6 (10 pages vs 7), anonymous heap and loader pages (WL-KITS-RED-CAUSES G1b) | DYN-START-FAULTS-REST (ready, held until LD-START-TABLE-WALKS lands) |
| 2 | core string kernels at 32-1024 bytes on Zen 1 (strlen/memchr/rawmemchr 1.36-1.50, memcpy/memmove_1024 1.26, strcmp_eq 1.22-1.29, memset 129-1280 1.19-1.26) | C | +7 to +35 instr per call | the Zen 1 path does more vector steps or a later exit for 128-1024 bytes than the reference (the AVX2 family rows were tuned on Intel hosts; the D-4 parity stories measured mostly Skylake-SP and Ivy Bridge) | none |
| 3 | `write` wrapper +46 (3.19x); statx/fstatat/fstat/stat +9 to +21 | C | +46 per write; +9 to +21 per stat | the shared system-call entry does work before and after the kernel call that the reference skips on the plain path (cancellation-point and errno handling are candidates); `statx` is the slowest of the stat family | none |
| 4 | printf-loop dynamic instructions 1.135 (the only dynamic instruction row over 1.10) | S (formatting programs) | +37k per process | not in the `--version` start (at parity). The first formatted conversion in a dynamic process pays a one-time cost (lazy table or locale setup reached through the dynamic product); unattributed | LD-START-TABLE-WALKS (running) targets this row, but on the 12-08 premise (start-up 401k vs 240k). That start-up gap is now gone, see section 5 |
| 5 | short strcpy/stpcpy/strncpy/stpncpy (2.02 at 80 bytes; 1.17-1.75 short), memcmp/bcmp/__memcmpeq head-differs 1.28 | C | +6 to +44 | strcpy_80 (64-127 class) takes a slower class path than 16-63; the memcmp families pay entry and length dispatch before the first compare | none (STRCPY-CLASSES covered 16-63 only) |
| 6 | realloc_chain 1.67 | C | +119 per call | growth moves blocks the size-class grid could extend in place (the D-X heap fit rule, WL-KITS-RED-CAUSES G2) | HEAP-GROWTH-IN-PLACE (ready; its target is du's large blocks: add this row) |
| 7 | static fault rows ls-l-enUS 1.131, du 1.129, sed-s 1.106 | T | +40 to +430 faults per run | heap footprint and growth copies to fresh pages (G2); sed-s depends on the launch context (G3) | LS-HEAP-FOOTPRINT, HEAP-GROWTH-IN-PLACE, WL-KITS-ONE-INPUT (all ready) |
| 8 | fread_32k 1.46, getline 1.11-1.14, ferror/clearerr +4-5 | C | +25 per line, +82 per 32 KiB read | per-call stream entry work (lock or orientation checks before the buffer copy) | STDIO-PERF-FOLLOWUPS (running) and STDIO-ENGINE-DESIGN-ANALYSIS (ready) may cover it; scope not checked |
| 9 | desktop dynamic starts (inkscape 2.37x, kcalc 1.56x, gtk3-demo 1.43x instructions, Skylake-SP, reused) | S (large programs) | +10M to +340M instr per start | binding every reference at start with no per-object memo; no lazy binding | LD-SYMBOL-INDEX-MEMO, LD-START-TABLE-WALKS (running); lazy binding (DL-20) has no story |
| 10 | kernel-side dynamic start residual (+160k kernel instr per process, reused 11-23) | S | about +8% total cycles per start | mapping and fault work in the kernel caused by the loader's map and reservation pattern (6,780 vs 2,560 KiB reserved), unattributed | none |
| 11 | locale queries and ctype per character (setlocale query 1.66, towctrans 1.65 static, iswalpha_ascii 1.59, nl_langinfo_l 1.40-1.50, isalpha 1.37, wcwidth 1.11-1.16) | T | +2 to +29 | a locale-object dereference chain per query (current locale, then category, then table) where the reference reads one cached pointer; towctrans goes through the generic mapping path | LOCALE-SMALL-PARITY (queued, ruling pending) may cover the queries; scope not checked |
| 12 | stdio with threads (flockfile_nest_mt 1.86, putc/getc/fgets _mt 1.42-1.55) | T | +26 to +88 | the stream lock is an atomic owner check plus count without a recursion fast path | none |
| 13 | NSS getpwnam_r 1.49, getaddrinfo 1.23 | T | +1.6k to +2.9k per lookup | nsswitch.conf and files parsing per lookup with no reuse | none |
| 14 | regcomp_literal_nosub 1.71 | T (once per grep/sed) | +7k per compile | the literal pattern goes through the general compiler instead of a literal fast path | none |
| 15 | nftw/fts 1.61-1.85 | T (programs using libc's walkers) | +450 per entry | per-entry allocation and stat bookkeeping | none |
| 16 | gettext_language_steady 1.39-1.65, gettext_found 1.15 | T (localized programs) | +70 to +290 per message | the LANGUAGE list is re-parsed on each call | none |
| 17 | wide stdio and multibyte (fgetwc 1.56-2.58, fgetws 2.1-2.7, printf %ls/%lc 2.2, iconv 1.43, mbstowcs 1.27, strxfrm 1.70) | R | +30 to +2.9k | conversion per character through the generic converter with no direct UTF-8 path in the wide stream | STDIO-ENGINE-DESIGN-ANALYSIS (ready) for wide stdio; none for strxfrm, iconv |
| 18 | timer_settime 2.12-4.18, imaxdiv 1.61, strcasecmp short 1.11-1.44, wordexp 1.07-1.90, regex backref 1.68, close/waitpid error paths 1.09-1.13, cold first-use rows | R | small or rare | individual | none (saturation register §7 for strcasecmp and wordexp) |

## 4. Proposed stories, ranked

| rank | Id | size | rows it moves | done looks like |
|---|---|---|---|---|
| 1 | **STRING-KERNELS-ZEN1-MID** | M | rank 2 (and the Zen 1 parts of 5) | for each of strlen, memchr, rawmemchr, memcpy/memmove, memset, strcmp, memcmp at 32-1024 bytes, the Zen 1 per-call count (`avx2_families`, `memset_sizes`, `memcmp_eq32`) is at most 1.05x glibc; the same rows are not slower on Skylake-SP or Ivy Bridge (`bench --compare --counters`); instr_limits rows added for Zen 1 at the new level |
| 2 | **SYSCALL-WRAPPER-PLAIN-PATH** | S | rank 3; through `write`, also fwrite_4k (+56) and fwrite_4k_thru (+53) of rank 8 | `write_4k_ref` at most 1.05x glibc (about 22), statx/fstatat/fstat/stat at most 1.05x; cancellation and errno behaviour unchanged (existing tests plus plants); a per-call bound pins the plain path |
| 3 | **DYN-START-FAULTS-REST** (exists, held) | M-L | rank 1: all 22 dynamic fault rows | as briefed. **Ruling asked:** release the hold now. Table walks change instructions, not written pages, and faults are the only remaining dynamic rule failures besides printf-loop |
| 4 | **PRINTF-LOOP-FIRST-FORMAT** | S | rank 4 (printf-loop dynamic 1.135) | the +37k per dynamic `printf "%s %d %x\n"` process attributed (instruction profile of one process: dynamic against static against `--version`); fixed or recorded; printf-loop dynamic instructions at most 1.10 on the Zen 1 host. Re-check against LD-START-TABLE-WALKS before briefing (section 5) |
| 5 | **STRCPY-MEMCMP-SHORT-CLASSES** | S-M | rank 5 | strcpy/stpcpy_80 and the strncpy/stpncpy 5-48 rows at most 1.10x; memcmp/bcmp/__memcmpeq head-differs at most 1.10x; no strcpy_16..63 row slower |
| 6 | fold **realloc_chain** into HEAP-GROWTH-IN-PLACE (ready) | +S | rank 6 | `builtin/realloc_chain` at most 1.10x glibc added to that story's done line |
| 7 | **STDIO-ENTRY-COST** (only if STDIO-PERF-FOLLOWUPS does not cover it) | S | rank 8, 12 | fread_32k, getline gl_4k, ferror/clearerr and the `_mt` lock rows at most 1.10x |
| 8 | **LOCALE-QUERY-ENTRIES** (only if LOCALE-SMALL-PARITY does not cover it) | S | rank 11 | setlocale(…, NULL), uselocale(0), nl_langinfo_l, isalpha, iswalpha_ascii, towctrans_* and wcwidth at most 1.10x |
| 9 | **START-KERNEL-RESIDUAL** | S (findings) | rank 10 | the +160k kernel instructions per dynamic start attributed by mapping, fault and exit (the measurement named in perf-gap-structure §6), each with a next story or a recorded "not ours" |
| 10 | **LAZY-BINDING-EXPERIMENT** (DL-20) | L | rank 9 | after LD-SYMBOL-INDEX-MEMO lands: inkscape/kcalc/gtk3-demo starts measured with lazy binding behind a flag; a ruling on whether to ship |
| 11 | **NSS-FILES-REUSE** | S-M | rank 13 | getpwnam_r and getaddrinfo(localhost) at most 1.10x; reloads still follow file changes |
| 12 | **REGCOMP-LITERAL-FAST** | S | rank 14 | regcomp_literal_nosub at most 1.10x; match results identical (existing regex suites) |
| 13 | GETTEXT-LANGUAGE-CACHE, WALKERS-PER-ENTRY | S each | ranks 15, 16 | each row at most 1.10x |

Rank 17 (wide stdio) goes to STDIO-ENGINE-DESIGN-ANALYSIS as input, not as its own story. Rank 18 stays in the
table until a program is shown to depend on it.

## 5. Notes for running and queued stories (informational)

* **LD-START-TABLE-WALKS** (running): its premise is the 12-08 table (printf-loop 1.837; dynamic start-up 401k vs
  glibc 240k per iteration on the Zen 1 host). On f67e895ae the dynamic `--version` start is at parity for printf,
  ls, md5sum, seq, cut, tr and uniq. printf-loop is 1.135, and its +37k per process is not in the start probe.
  The table walks may still cut instructions, but they alone may not move printf-loop.
* **DYN-START-FAULTS-REST** (held): the per-start fault gap halved since 12-08 (+55..+84 to +28..+44). The hold
  waits for instruction work. Faults are now the binding part of the dynamic rule.
* The brief's example row (dynamic `pthread_exit` 32k vs 8.8k) is closed: 5,250 vs 9,540 today (UNWIND-NO-HANDLER-SKIP).

## 6. Decisions checked

No behaviour changed, so nothing here departs from a decision. Records read for the proposals' constraints: D-X.141
(the workload rule; D-X.155/157 for how levels are recorded), D-22.25 (thread create/exit cost: kept by every
proposal), the WL-KITS-RED-CAUSES findings (G1-G3), docs/saturation section 7 (strcasecmp, wordexp, regex: tried before;
read first before re-briefing ranks 17-18), `crates/core/tests/data/hot_text_bounds.tsv` (start-up bounds: none
loosens or tightens here; a story that frees start-up headroom tightens `DYN_RATIO/*` and `DYN_START_RATIO/*`).
