# PERF-GAPS-1210: rows above 1.00 against stock glibc, ranked by what users notice

Planning story, no library code. Briefs in this directory, in rank order: DYN-START-FAULTS-LOADER,
PRINTF-LOOP-START, DYN-START-INSTR-PROFILE, LIBC-DATA-STARTUP-PAGES.

## Sources and how fresh they are
* Nightly static-vs-dynamic sweep (liella-wlkits timer): run 2026-12-10 02:30Z on keke (Zen 1, EPYC 7551), next
  611a2680a (committed 02:06Z), `keke:~/wl/kits/611a2680af409f3011782b88cc94419b089e8a84-release/table.txt`. 8.5 h
  old at the time of writing. It already includes the 12-10.1 snapshot's start-up gains (dynamic start -21k..-27k
  instructions, -2..-3 faults; snapshot head ff1a0bf92, 00:05Z, is an ancestor of 611a2680a).
* Start-up tables (state/RELEASE-CRITERIA.md: empty main, 3 libs, clock_gettime; Skylake-SP and Zen 1): latest
  recorded values are the 12-10.1 snapshot's A-63/A-64 rows (handoff/RELEASE-SNAPSHOT-1210A.md: pie0 Zen 1
  134,332 instructions, 48 faults). Same age as the nightly or older.
* Perf landings after the nightly (15:26Z-15:57Z): LD-ELF-VIEW-ONCE-2 (its own keke numbers: bare start -17.1k
  instructions, ls -42.6k, bare-start pages 27,304 -> 12,894 bytes P), STARTUP-ALIGN-16-2 (within noise),
  HEAP-RELEASE-EMPTY-3 (heap release after frees, not start-up), STRING-KERNELS-ZEN1-MID-5 (Zen 1 string kernels).
  So the dynamic instruction rows below are somewhat lower on current next; the fault rows barely move.

## Re-measurement on current next (e0ec02283): what worked and what did not
* Jobs on shiki (Haswell E5-2697 v3), role sh3: `perf-gaps-1210-counts` (wl_kits.sh: refused by the host's state,
  rc 1 at once: shiki has no validation build trees, `wl_prep: no link command for sort`),
  `perf-gaps-1210-counts-2` and `-3` (scratch `pg_counts.sh`: libniji built at 611a2680a and e0ec02283, host
  programs with PT_INTERP rewritten to the products, perf stat median of 11, ASLR off).
* **Dynamic rows: INVALID.** All three columns (glibc, libniji old, libniji new) came out equal within 1 instruction and 0 faults,
  and a manual run printed the host loader's assertion text: the libniji loader was not what ran, so these numbers
  are glibc's. Cause not established (a symlinked interpreter under /tmp handing off to the host loader, or the
  shiki relay of STARTUP-RELAY-EXEC-SHIKI, are candidates). The dynamic rows below are therefore the nightly's
  (keke, 611a2680a), not current next. A re-measure needs keke or mei's kit (`validation/wl_kits.sh`).
* **Static part L: valid** (static libc.a, no loader): see the last row.

## Rows above 1.00 (nightly 611a2680a unless marked)

Frequency: S = every program start, C = common call or workload, R = rare.

| rank | row | ratio | absolute | freq | covered by |
|---|---|---|---|---|---|
| 1 | dynamic per-start page faults, all 18 programs | 1.30-1.46 (bash 131/100, ls 104/77, gzip 92/75, gawk 153/111, printf 99/72) | +26..+42 faults per start | S | DYN-START-FAULTS-LOADER, LIBC-DATA-STARTUP-PAGES (new); DYN-START-FAULTS-REST landed 12-09, successors not run |
| 1 | dynamic workload page faults > 1.10 (21 rows: sed-s 1.363, bash-loop 1.280, printf-loop 1.267, du 1.198, cut-tr-uniq 1.187, md5sum 1.184, ls-l-enUS 1.173, ...) | 1.10-1.36 | +30..+770k faults per run (the per-start excess x starts) | S | same as above |
| 2 | dynamic printf-loop instructions:u | 1.367 (5.97e9 / 4.37e9); dyn at glibc's per-start cost still 1.380 | +80k per loop iteration (20,000 starts) | S/C (shell loops of small commands) | PRINTF-LOOP-START (new): `printf --version` is 0.99, so the excess is in the format/locale path of each start, not the fixed loader cost |
| 3 | dynamic per-start instructions: gzip 1.456, gawk 1.264, bash 1.149, sort 1.067, tar 1.062, make 1.056, ls 1.042, wc 1.025, du 1.013, seq 1.008, uniq 1.005, md5sum 1.002 | 1.00-1.46 | gzip +94k, gawk +167k, bash +71k per start | S | DYN-START-INSTR-PROFILE (new); LD-ELF-VIEW-ONCE-2 (landed 15:56Z) took ls -42.6k on keke, not yet in these rows |
| 4 | dynamic workload instructions 1.000-1.010: grep-F 1.010, gzip-d 1.003, diff 1.002, md5sum 1.001, grep-E 1.000 | <= 1.010 | 0.2-0.7M per run | C | start-up share (static column is <= 1.000 on each): moves with ranks 1-3, no own brief |
| 5 | static page faults sed-s 1.226 (only static row over 1.10) | 1.226 | +48 faults per run | R (static programs) | not briefed: the table's own note (WL-NIGHTLY-1121) shows the ratio depends on the kit's `sh -c`/`env` launch form (glibc 27 heap pages there, 68-73 run directly) |
| 5 | static page faults 1.00-1.10: du 1.095, tar-c 1.075, ls-l-enUS 1.050, gawk-regex 1.033, grep-E 1.032, grep-F 1.031, ... | <= 1.095 | +10..+315 faults per run | R | HEAP-GROWTH-IN-PLACE-3, HEAP-RELEASE-EMPTY-3, LS-HEAP-FOOTPRINT-2 landed; under the 1.10 rule; no brief |
| 6 | static md5sum instructions:u | 1.000 (365,717,175 / 365,713,239) | +3,936 per run | R | no brief: below any measurable bar |
| 7 | part L: `page_zero_unmappable` run-time NUL scan of a constant path (STATIC-MALLOC-PROFILE) | 1.000 | **measured 0**: static `setlocale(LC_ALL, "")`, libc.a at e0ec02283 vs a variant with `from_nul_free_terminated` (no scan): 7,321 vs 7,325 instructions (LANG unset), 20,056 vs 20,052 (LANG=C.UTF-8), median of 21, 19 system calls each | R | not briefed: the variant is not cheaper in either environment (+-4, alignment jitter), so the 40-60 instruction estimate does not hold on current next; the 3 system calls are the probe itself (openat, read, close of /proc/sys/vm/mmap_min_addr, seen in strace) |

Advisory only (task-clock on a build host, not a decision input): static diff 1.078, tar-gz 1.016; dynamic tar-c
1.028, wc 1.014, gawk-regex 1.014, diff 1.010.

## Ranking rule
Start-up of every dynamic program first (ranks 1 and 3), then the start cost of small commands run in loops
(rank 2: the only dynamic instruction row over 1.10), then common calls; static-only rows last (static linking
against libniji is rare for users). Within start-up, faults before instructions because 21 rows fail the 1.10 rule
on faults and one on instructions.
