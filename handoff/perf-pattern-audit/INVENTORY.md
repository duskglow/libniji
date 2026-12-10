# PERF-PATTERN-AUDIT: wasteful-pattern inventory (evidence for EFFICIENT-BY-CONSTRUCTION)

Tree: next 9b818d928. Host: keke (Zen 1, EPYC 7551), role n2. Jobs: `perf-pattern-audit-counts` (tail rows),
`perf-pattern-audit-counts-2` (tail rows again, fixed rows, locked operations). Harness: `kit/tailcost.c`, one source
linked against the host glibc (dynamic) and libniji's libc.a (static, conformance link line); user-mode instructions
per call from perf_event_open, minimum of 3 rounds of 2000 calls, empty-call baseline subtracted. Run-to-run drift
0.00 on both libraries, both jobs. Each row: a fixed head the result needs, then a tail of T = 0 / 200 / 4000 units
the result does not need. Full tables: `counts-instructions.md`, `counts-locked.md`. All 464 unbounded-measure sites
in crates/boundary (with enclosing function): `measure-sites.tsv` (made by `kit/scan_measure.py`).

## Root cause (coordinator item 7)

1. **The only general way to read C text is to measure it whole.** Rust may not read past the NUL (F1), and the
   engines take `&[T]`, so the boundary turns every C string into a slice with `strz::strz` (291 sites), `wcsz` (109),
   `strz_opt` (40), `strz_mut*` (16) before any work. That is the easy path, so it is taken everywhere: parsers,
   prefix tests, span searches, comparisons. Every later fix was a local shortcut beside the idiom: `STRTOL_HEAD = 20`
   (s08_numeric.rs:35) for signed strtol only, a fixed window for strtod (the step 238 -> 368 at T = 200, flat after),
   `Chunks` for scanf input (D-12.37), SHORT-1 kernels for strchr/strchrnul/strncmp (D-4.35), 50+ `strz_n` heads.
   The unsigned strtoul path, the wide family and the s04 span functions never got one. Pillar 1 (NUL-bounded cursor)
   removes the cause.
2. **Wide text has no scanner at all.** strz.rs's header: "Wide text is still scanned unit by unit". `wcsz` is a Rust
   unit loop at 5 instructions per unit, and every wide entry point calls it, twice for comparisons (wcscmp
   10 instr/unit). A missing primitive: the C layer has vector byte scanners only.
3. **The printf engine's input abstraction has no span search.** `parse_from` (core/src/printf.rs:514-540) is
   generic over the unit and walks literal text one unit at a time through an indexed closure; libniji pays 6.1
   instructions per literal byte where glibc pays 0.27 (8 KiB buffer) to 0.85 (truncated). The plan cache keeps only
   formats of up to 40 bytes (`PLAN_CACHE_FMT`, printf.rs:1972), so longer formats are re-parsed every call.
4. **The thread mode is not visible where the locks are.** `alone()`/`lock_alone()` live in boundary (thread.rs:304,
   311); `rt::heap` cannot ask, so its large-block path takes `large.lock` and 4-6 atomic RMWs per malloc/free with one
   thread (heap.rs:1903, 1908-1913, 1970-1974). Every lock site must remember to ask; only stdio, sync, dirtree and
   fork do (D-12.35, MUTEX-2). Pillar 6 (mode as a type) removes the cause.
5. **Instruction counts cannot see a locked operation** (one instruction, ~20 cycles), and the bench rows use short
   inputs, so neither a length-dependent cost nor a single-thread atomic ever shows up as a slow row: the reason both
   strtol and sscanf were found by accident.

## Instances (measured; instructions per call, glibc -> libniji at T = 0 / 200 / 4000)

| # | pattern | function(s) | where (file:line) | glibc | libniji | users | pillar | brief |
|---|---|---|---|---|---|---|---|---|
| 1 | a, f (unit loop) | wcstol, wcstoul, wcstod (+ all `wcsto*`, `__wcsto*_internal`, `_l`) | s08_numeric.rs:497, 851 (`wcsz`) | 214/235/235 | 268/1278/20278 | common in wide programs | 1 + wide scanner | PERF-WIDE-CURSOR |
| 2 | a, b (both strings) | wcscmp, wcscoll (C locale) | s04_strings.rs:1070, 1076 | 32/32/32 | 59/2059/40059 | common | 1 | PERF-WIDE-CURSOR |
| 3 | a | wcschr, wcsspn (+ wcscspn, wcspbrk, wcsrchr-free paths) | s04_strings.rs:1154, 1186 | 28/28/28 | 68/1268/24068 | common | 1 | PERF-WIDE-CURSOR |
| 4 | f (unit loop), c | printf family literal text; formats > 40 bytes re-parsed | core/printf.rs:538, 1972; conv.rs:2679 | snprintf 497/784/3883 | 385/1684/24756 | every printf with text | 1 + 2 | PRINTF-LITERAL-SPAN |
| 5 | a | strtoul, strtoull, strtoumax, strtoul_l, `__strtoul_internal` | s08_numeric.rs:401-452 | 199/206/206 | 225/273/545 | common | 1 | PERF-NUM-PARSE-CURSOR |
| 6 | a (fixed window) | strtod, strtof, atof, strtold | s08_numeric.rs (strtod_narrow window) | 684/684/684 | 238/368/368 | common | 1 (retires the window) | PERF-NUM-PARSE-CURSOR |
| 7 | a | a64l (reads at most 6 chars) | s08_numeric.rs:1146 | 43/43/43 | 93/137/409 | rare | 1 | PERF-NUM-PARSE-CURSOR |
| 8 | a | inet_aton, inet_addr, ether_aton(_r) | s15_sockets.rs:212, 218, 475, 481 | 650/650/650; 247 | 431/471/743; 246/286/558 | rare | 1 | PERF-NUM-PARSE-CURSOR |
| 9 | a, c | strptime, strptime_l, getdate(_r) | s23_time.rs:357, 363, 369, 375; core/time/parse.rs:193 | 465/465/465 | 4870/4912/5184 | log parsers | 1 + 3 | STRPTIME-SETUP-ONCE |
| 10 | a | strspn, strcspn, strpbrk | s04_strings.rs:539, 545, 551 | 36/36/36 | 127/167/439 | common | 1 | PERF-SPAN-CURSOR |
| 11 | a (per token: O(line x tokens)) | strtok_r, strtok, strsep | s04_strings.rs:866-902 -> string_compat -> conv.rs:1027 `text_at` | 124/124/124 | 163/203/475 | common | 1 | PERF-SPAN-CURSOR |
| 12 | a, b (both strings) | strverscmp (versionsort) | s04_strings.rs:431 | 44/44/44 | 107/187/731 | ls -v, sort -V | 1 | PERF-SPAN-CURSOR |
| 13 | a | strcasestr (haystack) | s04_strings.rs:527 | 247/284/293 | 306/379/651 | rare | 1 | PERF-SPAN-CURSOR |
| 14 | d | malloc/free of 256 KiB: 4 locked ops per pair (glibc 0), +55 instr | rt/heap.rs:1903-1913, 1970-1974 | 363, 0 locked | 418, 4 locked | common | 6 | HEAP-LARGE-MODE |
| 15 | e, a, b | fnmatch decodes the whole subject into a vector first | core/pattern/fnmatch.rs:155-156 | slope 85/k | slope 78/k (same) | - | 1 | none (no gap vs reference) |

Users: start-up (none of these is on the start-up path), common call, rare call. Ranking by users x cost: 4, 1-3,
11/10, 5, 14, 9, then 6-8, 12, 13. Briefs: one per change, grouped where one change fixes several (below).

## Clean (measured, no instance): what the fixes must not lose

strtol, strtoimax, atoi, atol (STRTOL_HEAD; flat, 60 fewer than glibc), sscanf %d (flat since SCANF-INPUT-WINDOW;
glibc's grows 76/k), strstr, wcsstr, strcmp, strncat (flat, +67 fixed), strcoll C (flat), getenv (17 per 1000
entries vs 40), localtime_r (flat in environment size), mktime (6000 per 1000 entries, the same slope as glibc),
strftime, gmtime_r, malloc/free 64, realloc, getc, fgets, sprintf %d, strerror.

## Seen, not briefed (fixed per-call gaps without a length term; cause unknown, profile first)

fputc on an fmemopen stream +140 (365 vs 225); setlocale(LC_ALL, NULL) +43 (83 vs 40); rand/random +25 and 1.5 locked
ops per call (glibc 2.0: parity in kind; a single-thread path would go below it). Candidates for one PERF-FIXED-GAPS
profiling story; recommended after the briefs below.

## Allocation (pattern e)

The exports allocate almost nowhere (scan: 2 sites). Allocation sits in the engines: fnmatch (23 sites), scanf (19),
printf boundary (18), regex, glob. No black-box allocation count exists for libniji (its internal calls bypass the
`malloc` symbol), so pattern e is not measured here: see the checklist line.

## Review checklist lines (coordinator item 6; for rules/, text for the coordinator)

For patterns no check can see, every performance-touching brief carries:
- "Reads only what the answer needs: no measure, copy or decode of input past the point the result depends on."
- "Set-up is derived once: no table, locale view, environment read or plan rebuilt per call that a cached record
  could answer (name the record)."
- "Allocation: none on a path the reference serves without one; if one is needed, say why in the handoff."
- "Locks and atomics: none paid with one thread on a path that has the mode at hand; name the mode source."
