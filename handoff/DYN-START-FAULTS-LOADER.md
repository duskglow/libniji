# DYN-START-FAULTS-LOADER: three per-start faults cut (path store, rseq, AT_SECURE); the stack's account

**State:** branch `task/dyn-start-faults-loader` from next dc4cb6ded. Code e95bacb52 (later commits: handoff/ only).
No D-row: no behaviour or interface change (a mapping replaced by arena bytes, a store before a system call, a
cache cell written without a read first).

## Method (keke, Zen 1; bare-name programs, the libniji loader checked to run)
`~/work/dyn-start-faults-loader/bp.sh L`: release products built with `NIJI_PREFIX=/dev/shm/claude/dl/L` (so the
pinned `libc.so.6` resolves bare-name to `$P/lib`), the host's ld.so.cache in `$P/etc` (libselinux, libtinfo, ... found
through the cache, as on a distribution), and the HOST's `/usr/bin/{ls,bash,printf,gawk}` copied with PT_INTERP
rewritten to `$P/ld.so` (NUL padded). The job log's strace shows the libniji loader opening `$P/etc/ld.so.cache` and
`$P/lib/libc.so.6`. glibc = the same host binaries unchanged. `meas.sh 11 L...`: 11 rounds, glibc and each label
interleaved, `env -i`, `setarch -R`, perf stat instructions:u + page-faults; medians (every run identical here).
Fault maps: `fm.sh` (DYN-START-FAULTS-REST's, perf record -d per fault, classed by mapping).

## Numbers (job `dyn-start-faults-loader-counts`, base b0 = dc4cb6ded, n3 = e95bacb52; faults / instructions:u)
| program | glibc | base | now | excess base -> now |
|---|---|---|---|---|
| ls --version | 78 / 349,872 | 115 / 531,260 | 108 / 531,174 | +37 -> +30 |
| bash --version | 97 / 409,527 | 120 / 592,948 | 117 / 592,924 | +23 -> +20 |
| printf '%s %d %x\n' a 1 2 | 59 / 155,705 | 77 / 194,974 | 74 / 194,953 | +18 -> +15 |
| gawk --version | 144 / 962,481 | 177 / 1,904,469 | 175 / 1,904,471 | +33 -> +31 |
Target (+12 on ls/bash/printf) NOT reached; account below.

## Kept (each removed >= 1 fault per start on the fault map; no instructions row up more than 0.0001%)
* `PathStore::at_start`: the start's first 512 path bytes from the loader's scratch arena (`image::arena_bytes`), not
  a 16 KiB mapping at the first search hit (its memmove fault gone; one mmap fewer).
* `register_rseq` writes the area's first word (zeros) before the system call: the kernel's read-then-write of the
  untouched TLS page (two faults) becomes one user write fault.
* `process::secure_at_start` (libc, `start_under_niji_ld`): AT_SECURE's answer stored without reading the cell first
  (read fault + write fault on one bss page -> one).

## Dropped by the decision rule (0 faults alone; measured as n1/n2)
* `CACHE_PATH` built at build time (read_cache 4136 -> 24 B frame) and `OWN_LIB_DIR` + one PathBuf in `search`
  (8424 -> 4200 B): the stack stayed at 5 pages. `link`'s 9,128 B frame sets the depth: under it, `open_start`
  (search chain) and `finish` (5,096 B) -> reloc::pass1 (2,312 B) reach the same 4th/5th page. These two cuts pay
  only together with a smaller `link` frame: re-apply them in that story (code in commits 1af734b4e, e5441e71b).

## What remains (ls, base fault map, libniji vs glibc)
* stack 5 vs 1: `link` 9.1 KiB (16-entry inline tables: `objs` Obj, parent, paths, ids, phdrs, maps, vmaps, edges 32,
  search chain 16 Scopes) + the chains above. Next: those tables in the LOADER-OBJECT-RECORD arena (only used entries
  touched; arena pages already touched), then re-apply the two dropped cuts: about -3.
* heap anonymous mapping 12 (first_cache, refill, one page per size class at 256 KiB strides): heap stories.
* libc thread mapping (57,344 B, `thread::carry_initial_words` touches 5 pages at 4,160-byte strides; `foreign_words`
  reads then writes one page: 7 faults): not loader code; worth its own story (about -5).
* ld.so's own views (`own_object`: 880 B and 384 B mappings, 1 fault each): kept mapped on purpose (image.rs
  `scratch`: arena-backed views made dladdr/dlclose tests fail); 2 faults.
* libc .data/RELRO and text: LIBC-DATA-STARTUP-PAGES (layout), not here.

## Jobs (keke)
counts `dyn-start-faults-loader-counts` (rc 0), gate `dyn-start-faults-loader-gate-3`, start-up
`dyn-start-faults-loader-startup` (NIJI_FULL_PROFILE so + hot_text_products), plants `dyn-start-faults-loader-plants-3`.
Superseded: gate (killed, old head), gate-2 (killed, dropped cuts), plants (killed, old file), plants-2 (2 SURVIVED:
weak plants, replaced; see the plants file).

## Next step
LINK-FRAME story: `link`'s per-object tables into the scratch arena (records arena), measure stack pages on bare-name
ls/printf with `bp.sh`/`meas.sh`; then re-apply 1af734b4e's CACHE_PATH and e5441e71b.
