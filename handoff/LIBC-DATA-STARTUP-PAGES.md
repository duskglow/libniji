# LIBC-DATA-STARTUP-PAGES: libc.so.6's relocated and exported writable objects in its start-up cluster

**Branch** `task/libc-data-startup-pages` from origin/next dc4cb6ded. Code 4c09d2751 + cb6c2286b (97bcf1cc4 reverted by 99973115f),
MSRV-safe table reads 395b0a171 (final code head); this note and the reports on top. Decision row D-X.224 (reserved).
Run 2 (LIBC-DATA-STARTUP-PAGES-2, branch `task/libc-data-startup-pages-2`, same code): reran the gate, start-up
checks, counts and plants on 395b0a171 (section "Jobs"); no code change. Ruling #10346 (keep) is in force.

## Page map (mei, Skylake-SP; release products of next dc4cb6ded; ASLR off, empty env)

Dynamic relocation targets of libc.so.6 outside RELRO (`relmap.py`: RELR + RELA decoded, mapped to `.symtab`):

| page | section | relocations | objects |
|---|---|---|---|
| first of `.data` | .data | 1 | `DW.ref.rust_eh_personality` |
| mid `.data` | .data | 7 | `h_errlist` 5, `stdin`, `obstack_alloc_failed_handler` |
| last of `.data` | .data / .data1 | 8 | compat ctype table pointers (6), `tzname` (in .data1) |
| 2 pages | .data1 | 70 | `global_locale::C` 68, `stdout`, `stderr` |

The objects are in plain `.data.<symbol>` input sections (the C layer is compiled into a Rust crate object), so no
`.data.rel*` section-name pattern selects them; `.data1` (12160 bytes) had only 128-byte alignment in libc.so.6
(no start object; its anchor aligned only `.rodata1`), 4 pages.

`perf record -e page-faults -d` of `ls --version` after step 1 (relocated objects only): the two `.data` pages it
freed were still touched, by `__fpu_control` (the library's start: every process) and `optind` (the loader's
copy relocation of ls, plus libc's getopt). In the base, relocation had already faulted those pages, hiding them.
So step 2 moves every exported `.data` object too (a copy relocation reads it at start in any program that
refers to it).

## What changed

* `xtask/src/coldbss.rs` `relocated_data` / `move_relocated_data` / `move_relocated_data_object`: in
  libc.so.6's own input copy (`libc-so-input.a`) and its compat object (linked into libc.so.6 only), every
  `.data.<symbol>` section with a relocation section, or whose symbol the library exports
  (`spec/abi/versions.tsv`), is renamed `.data1` (never `.data.rel.ro*`). libc.a is not touched.
* `csys/src/machine/entry.S` (`-DNIJI_LIBC_SO` anchor): `.data1` starts on 4 KiB (gap under a page: one
  writable PT_LOAD).
* `xtask/src/so.rs` `check_relocated_data`: the build refuses a libc.so.6 with a RELR/RELA target inside
  `.data` or `.data1` off a page; `relr_targets` decodes DT_RELR.
* Tests (xtask unit): `relocated_data_picks_data_sections_with_relocations`, `relr_targets_decodes_addresses_and_bitmaps`,
  `relocated_data_errors_names_relocations_into_data`.

## Numbers

Per start, `<prog> --version`, faults / user instructions, median of 11, ASLR off, empty environment; mei
(Skylake-SP), release products; base = next dc4cb6ded's dynamic kit, new = the same programs repointed at the
products of the code in cb6c2286b (identical to the final head's code; job `libc-data-startup-pages-counts-3`),
glibc = the host build. Run 2 remeasured on the final head's products (job `libc-data-startup-pages-2-gate`): the same
fault column for all 18; instructions move by at most 0.03 points (largest rise now printf +0.067%, under 0.1%).

```
prog               base            new          glibc      dF     dI%
bash        109/ 429750    105/ 429103     86/ 299211      -4  -0.151
cut          83/ 210595     82/ 210699     62/ 170356      -1   0.049
diff         87/ 300842     86/ 300156     65/ 232448      -1  -0.228
du           83/ 252472     82/ 252595     62/ 202995      -1   0.049
gawk        127/ 609500    124/ 609573     98/ 456785      -3   0.012
grep         91/ 384924     90/ 384263     66/ 327117      -1  -0.172
gzip         79/ 221796     78/ 221738     66/ 171519      -1  -0.026
ls           87/ 261402     86/ 261522     65/ 204137      -1   0.046
make        122/ 316898    121/ 317005     90/ 247656      -1   0.034
md5sum       82/ 216940     81/ 217064     61/ 172845      -1   0.057
printf       80/ 202854     77/ 202976     60/ 165265      -3   0.060
sed          85/ 340568     84/ 340672     63/ 297918      -1   0.031
seq          82/ 213611     81/ 213719     61/ 170767      -1   0.051
sort         88/ 306147     87/ 306216     62/ 236429      -1   0.023
tar          91/ 848810     88/ 848268     71/ 704746      -3  -0.064
tr           82/ 207046     81/ 207165     62/ 167533      -1   0.057
uniq         83/ 212029     82/ 212152     61/ 168536      -1   0.058
wc           84/ 234959     83/ 235078     61/ 184317      -1   0.051
```

* Decision rule (ls, bash, printf each >= 2 faults; no instruction row > +0.1%): bash -4, printf -3, **ls -1**:
  NOT MET for ls (coordinator ruling on #10346, 19:41Z: accept, keep it). Instructions: largest rise +0.060% (printf), all within the 0.1% bar. Every one of the 18
  programs loses 1..4 faults; none rises. Ruled: keep (#10346).
* ls's other page: `niji_boundary::options::NEXT` (getopt's state, 8 bytes, `.data`), written by ls's first
  `getopt_long`; before, it shared a page with `h_errlist` and the relocation write hid it. Declaring it in
  `startup-state.list` (97bcf1cc4) also moves it in libc.a: the static probe's `.data1+.bss` bin went to
  12296 bytes, 8 over its 3 pages (WINDOW-BIN-BYTES broken, 4 pages touched), so it was reverted (99973115f).
  A libc.so.6-only placement of getopt's state (the same rename pass, a named list) would give ls -2: next step.
* Static libc.a: the renames run on `libc-so-input.a` and the compat object only, and the entry.S change is in
  the `NIJI_LIBC_SO` anchor only; the static layout contracts and `hot_text_products` run in the final gate.
* After: libc.so.6 `.data1` 0x30b0 bytes at a page start (3 pages + 0xb0), every non-RELRO relocation target
  inside it (`relmap.py`); the build check `check_relocated_data` holds.

## Do not redo

* A linker-script fragment selecting `.data.rel*`: the archive has no such non-RELRO input sections.
* Measuring with the 11-20 kits: the programs' crt objects differ; `meas.sh` (scratch, copied to
  mei:~/work/libc-data-startup-pages/) repoints the base kit (same-length path rewrite) at new products.

## Follow-up brief (coordinator, #10346): getopt's state on a cluster page in libc.so.6 only

Premise: P2, dynamic start of every getopt user (ls, most tools). After this story a dynamic `ls --version`
still faults on one `.data` page of libc.so.6 for `niji_boundary::options::NEXT` (8 bytes), written by the first
`getopt_long`. Declaring it in `crates/libc-so/startup-state.list` moves it in libc.a too and breaks the static
probe's `.data1+.bss` bin by 8 bytes (+1 page; 97bcf1cc4, reverted). Change: a libc.so.6-only placement, e.g. a
short named list the `move_relocated_data` pass (xtask/src/coldbss.rs) also renames in `libc-so-input.a`, or
first-call state a trace of the dynamic probes keys for the library only. Decision rule: ls -1 more fault per
start (median of 11, ASLR off), no start-up instruction row above +0.1%, libc.a's layout contracts unchanged.
Measure with `meas.sh` (mei:~/work/libc-data-startup-pages/; base kit ~/wl/kit/<sha>-release-dyn).

## Jobs (mei)

* Final code head 395b0a171 (run 2, role s3, synced tree b4bfbbe13): `libc-data-startup-pages-2-gate` rc 0
  (clippy, `cargo xtask affected --run`, `cargo xtask test`, `NIJI_FULL_PROFILE=1` so + hot_text_products 40 passed,
  then `meas.sh` on the final products: the counts on the final head), `libc-data-startup-pages-2-plants` rc 0
  (8 CAUGHT, 0 SURVIVED; `handoff/LIBC-DATA-STARTUP-PAGES-2-plants.txt`, identical to this story's plants file).
* Superseded: `libc-data-startup-pages-gate-4` and `-plants-6` (run 1) tested a tree from before 395b0a171.
* Next has moved past dc4cb6ded (55 commits at 22:50Z); the measured base is the merge base, as section 9 pairs it.
* plants-4 on d4f493c3d (code as final but for the clippy fix): 8 CAUGHT, 0 SURVIVED (the committed plants file).
* Decision: records/decisions/D-X/D-X.224.toml (the generated view is the train's).
