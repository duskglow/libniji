# LOADER-OBJECT-RECORD: one record per loaded object (design A points 1, 2, 3, 5)

Branch `task/loader-object-record`, stacked on `task/ld-symbol-index-memo` (sync with
`--base origin/task/ld-symbol-index-memo` until that lands). Role mei `~/w/s2` (Skylake-SP 8151). Head: `git log -1`.
Decision row **D-27.113** written (`plan/07-decisions/s26-29.md`, after D-27.111). Release note
`docs/release-notes.d/LOADER-OBJECT-RECORD.md`. Job scripts on mei in `~/work/LOADER-OBJECT-RECORD/`:
`build-count.sh <label>`, `clippy-count.sh <label>` (clippy, reloc tests, build-count), `faults.sh <label>` (start
rows, base and label alternated twice, -r 30), `plants.txt`. Run with `~/bin/jobrun --script <path> <label> <kind> [args]`.

## Done (legs 1-3)
* **A.1 records:** `link` builds each start object's `symbols::Object` in its record in the scratch arena and keeps
  the `Obj` (`image.rs` records_*); the first `dlsym`/`dlopen` completes a kept record **in place** (`adopt`: name,
  TLS place; leg 3, was read/copy/write). Arena 32 KiB (untouched past use). `link`'s stack view table has 1 inline
  entry (records hold the views). `find_at_start`: constant `START_ORDER`, ld.so-joining-last read only on a miss,
  `find_in_state` keeps the CAP-word scope arrays out of the start-answer frame.
* **A.2 identity:** `Obj::soname` from `Dynamic::soname()` (offset noted in the section's checking pass, stored as
  u32 in the reader's padding: `Dynamic { b, be, soname, strtab, elf }`, `Object` stays 0x128). `elf_reader` asserts
  it equals `get(dt::SONAME)` on every input.
* Finding 2 (`check_versions_of`: new objects only). Holder by extent (`dlsym::holder`; latent bug, see below).

## Counts (job `loader-object-record-counts-10`, content = head; instructions:u / faults, -r 5)
| row | base 6501ddf6e | now |
|---|---|---|
| probe none | 448,271 / 143 | 448,852 / 144 |
| probe sym | 495,449 / 154 | 450,027 / 145 (**+1,175 over bare**, target +2k: met) |
| probe sym2 | 496,629 / 155 | 451,007 / 144 |
| probe locale | 464,000 / 147 | 464,612 / 148 |
| ls --version | 908,852 / 202 | 906,007 / 204 |
| vim --version | 8,055,007 / 757 | 8,030,622 / 756 |
| python3 pass | 26,156,894 / 972 | 26,169,327 / 974 (row noisy, 26.16-26.19M for base) |
| dlopen 1/8/16/32/52 | 610,616 / 1,588,388 / 3,535,115 / 11,095,845 / 29,777,262 | 571,422 / 1,265,947 / 2,339,251 / 5,669,276 / 16,011,230 |

Fault split (job `loader-object-record-norec-1`, records forced off): none 143, locale 147, vim 754 vs base
143/147/756 in the same run; base alone varies 1-3 faults run to run (ls 202/204/205). Repeated comparison:
job `loader-object-record-faults-1` (-r 30, base/new alternated twice; both rounds agree):
none 448,205-448,208 / 142 vs 448,861-448,863 / 143; sym 495,240 / 154 vs 450,037-450,047 / 144-145; locale
463,967-463,981 / 147 vs 464,602-464,606 / 148; ls 908,834-908,853 / 204-205 vs 906,006-906,013 / 206; vim
8,054,857-8,054,942 / 755 vs 8,030,693-8,031,050 / 757; python3 26,181,701-26,185,143 / 972 vs
26,178,910-26,181,648 / 973. **So: +1 fault on every start row (+1..2 ls/vim) and +~640 instructions on bare/locale:
a real cost, also present with records off (norec-1), not yet located.** ld.so: .text +1.6 KiB, .rodata +4 KiB
(START_ORDER, 512 words: could be 64 + a fallback), the RW segment moved up one page.

## Open (in this order)
1. **Start rows +1 fault (+1..2 ls/vim), bare start +~640 instructions** (none, locale; 0.13%): present with records forced off too (norec-1: +700),
   so not the records; not the DT_SONAME walk (removed: -40). Bisect leg-1/2 start-path changes (`keep_map` to
   `vmaps`, `keepable`, `Obj::new`, `view` closure) with build-count variants.
2. **live_set proof** then **A.3 version bindings** (record per versym index: provider + definition index, filled
   by the new object's version check; replaces `Wants`/`fill_wants`/`VersionMemo`). Test: dlclose of a version
   provider's own handle while the dependent stays.
3. **A.5 deferred** positions (reloc.rs `pass1_entries` returns positions; `relocate_deferred` visits only them;
   API used by link and dlopen).
4. Plants for 2-3: wrong provider index, missed deferred entry.
5. **Coverage owed** (plants-1, handoff/LOADER-OBJECT-RECORD-plants.txt): `holder-extent` SURVIVED (the runpath test
   caught the holder bug only by layout chance; needs a test that maps an object into a kernel-mapped object's
   segment gap deterministically); `adopt-no-tls-place` SURVIVED (find whether an adopted start record's TLS place
   is read at all: if `adopt_start` overwrites it, drop the write; else add a dlopen/dlsym test that uses it).
   `stale-soname-after-unload`: dlclose basic checks 48/49 added (B unloaded mid-table, A reopened); plants-3 judges.

## Jobs (leg 3)
norec-1 (split), counts-6..-10 (6: dlsym fix; 7-9 compile failures, superseded; 10: final code), faults-1,
gate-2 (green, 806657674 content), gate-3 (green, 8d652a58e), gate-4 (50a41389e: dlclose checks 48/49), plants-1
(1 caught, 3 survived), plants-2 (stale-soname survived: unload at the table's end), plants-3 (after checks 48/49).
RAM dirs `/mnt/zram/claude/LOADER-OBJECT-RECORD/plants-<n>`.

## Not to redo
* Bisect of the leg-1 red; survey of where start views live; perf record (throttled, useless at 460k instructions).
* INFORMATIONAL: the holder bug was latent on base (an object `dlopen`ed into a gap between a kernel-mapped object's
  segments was taken for that object: wrong RUNPATH/$ORIGIN, wrong pin).
