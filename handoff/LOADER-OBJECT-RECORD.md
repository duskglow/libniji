# LOADER-OBJECT-RECORD: one record per loaded object (design A points 1, 2, 3, 5)

Branch `task/loader-object-record`, stacked on `task/ld-symbol-index-memo` (sync with
`--base origin/task/ld-symbol-index-memo` until that lands). Role mei `~/w/s2`. Leg 1 head: see `git log -1`.
Decision id reserved: **D-27.113** (row not written yet; write it in `plan/07-decisions/s26-29.md` at the end).

## Done (leg 1)
* **A.1 views** (`image.rs` `records_open`/`record_keep`/`start_records`, `link.rs` end, `dlopen.rs`
  `adopted`/`start_kept`): `link` keeps each start object's `Obj` + `symbols::Object` as records in the scratch
  ARENA (16 KiB static, after the views; no mapping), plus the image views' scratch mappings (`vmaps`, `views`),
  which are then not unmapped. `start_scope()` and `adopt_start()` take the records first (`start_records` fills
  a missing slot with `start_object`: whole-file-view objects and `ld.so` joining last). Arena full or more than 64
  objects: no records, the old path (StartScope, start_object) as before.
* **Finding 2**: `reloc::check_versions_of(objs, base..k, live)`; `load_set` checks the new set's requirements only.

## Measurements (mei, `~/work/LOADER-OBJECT-RECORD/counts.sh label=productdir ...`; perf stat -r 5, env -i launcher
included, so absolute values are higher than the plan's table 2.1; compare rows only)
| row | base 6501ddf6e | A.1 | 
|---|---|---|
| probe none | 448,343 / 143 f | 449,262 / 143 |
| probe sym | 495,383 / 155 | 462,532 / 147 |
| ls --version | 908,971 / 204 | 910,893 / 203 |
| vim --version | 8,054,706 / 758 | 8,056,479 / 756 |
| python3 pass | 26,181,589 / 972 | 26,156,503 / 973 |
| dlopen 1/8/16/32/52 | 610,695 / 1,588,431 / 3,534,935 / 11,095,901 / 29,778,905 | 581,741 / 1,560,450 / 3,508,393 / 11,072,079 / 29,756,777 |
With finding 2 (leg-1 head, job `loader-object-record-counts-2`, label a2): none 449,167 / 144 f; sym 462,438 /
148; ls 910,865 / 204; vim 8,055,966 / 754; python3 26,169,970 / 973; dlopen 1/8/16/32/52: 574,210 / 1,283,304 /
2,392,857 / 5,872,896 / 16,587,496 (faults 176/233/298/460/998, base 179/235/301/462/1002).
Product dirs kept: `~/work/LOADER-OBJECT-RECORD/{base,after-a1,after-2}`.

## RED FIRST: A.1 breaks two kernel-started tests (fix this before anything else)
Gate `loader-object-record-gate-1` (leg-1 head) failed 2 of 419: `niji-ld::dlclose
s1_2_c_6_thread_local_destructor_keeps_its_object_loaded` ("kernel-started: thread_local pin exit: check 3: closed
under a pending destructor") and `niji-ld::runpath_search secure_dlopen_caller_origin_only_trusted` ("not secure:
the caller's $ORIGIN/lib/cdep used": the dlopen from the caller library returned NULL).
* Bisected (`~/work/LOADER-OBJECT-RECORD/bisect.sh`, products swapped into target/niji): base ok, A.1-only FAIL,
  leg-1 head FAIL. Variant with `start_kept` returning `None` (link still keeps records and mappings;
  `variant.sh`): both **pass**. So the adopted record contents differ from `start_object`'s, not the address layout.
* Both tests map a caller address to an object (pins: the object holding the dso address; runpath: `caller_index`)
  and both are kernel-started. `ld.so PROGRAM` runs of `adprobe.c` (dladdr, link maps, dl_iterate_phdr after a
  dlopen) are identical to base. A kernel-started adprobe exits 127 on mei (the plan's known PT_INTERP limit), so
  use the tests themselves (`cargo test -p niji-ld --test runpath_search -- --exact secure_dlopen_caller_origin_only_trusted`).
* Suspects not yet ruled out: the kernel-started program's link-time view (`image_view(prog, .., false)`: arena
  head/spans, Copy segments copied BEFORE relocation, while `start_object` copies after); the `ld.so` record when a
  start object names it (`own_object` with `own_views`, kept). Compare `range(o)` (dlopen.rs `describe`) and
  `o.dynm` RUNPATH of each kept record with `start_object(k)`'s in a debug build: a per-k fallback (use
  `start_object` for one k at a time) finds the object in a few builds.

## Open problems (fix before hand-back; brief's proof is blocking)
1. **Start rows +~900 instructions** (~380 per object: the record copies in `record_keep`). Fix: write the
   records in place. `syms` is built after the DT_NEEDED loop (n known): take the arena records there and write
   `Object::new` straight into them (drop the `syms` stack Table); write `Obj`s into the same records (the loop
   builds them into `objs`; one copy of `Obj` only, or build `objs` in the record too once n is known). Report
   stack/fault counts (DYN-START-FAULTS-REST asked).
2. **First dlsym still +13.3k** over bare (target <= +2k). libniji's libc.so.6 has no DT_NEEDED on ld.so, so ld.so
   joins last and `start_object(n)` reads its image and runs `Object::new` at the first dlsym. Profile first
   (`perf record` of `dlprobe sym`). Options: a cheap ld.so record (its own view at its start? measure the per-start
   cost), or the remaining cost is elsewhere (adopted(): Dynamic::once for SONAME per object; fixed by point 2).
3. **A.2 identity** not started: plan was a `pub soname: Option<&'a [u8]>` field on `reloc::Obj`, derived once
   where each Obj is made (link.rs 79/304 with the SONAME already read for `is_interp` at ~221; image.rs
   `parse`/`own_object`; dlopen.rs `start_object` 1253, new object ~2448; `adopted` uses it). Readers:
   `by_soname`, `by_given`, `soname()` callers (dlopen.rs 1203, 3256 `by_file`, dladdr.rs 390), `reloc::provider`,
   link.rs:106. Test literals in crates/ld/tests/reloc.rs (9) need the field (libv/libd/libc6 tests set -soname).
4. **A.3 version bindings** not started: per version index of an object's versym, provider object + definition
   index, filled once by the version check of the new object; replaces `Wants`/`fill_wants`/`VersionMemo`
   (reloc.rs ~638-760, 999-1000, 1122-1123). **Before it**: the live_set proof. `live_set` (dlopen.rs ~1896) keeps
   deps_of + binds_of; a `vn_file` provider that is not a DT_NEEDED dependency (or matches by `o.name` a different
   object than the dependency resolution) is NOT kept by it. Fix: append each new object's version providers
   outside its deps to its binds in load_set (after `check_versions_of`), then the test (dlclose of the provider's
   own handle while the dependent stays: RTLD_NOLOAD still finds the provider).
5. **A.5 deferred**: pass 1 records deferred positions (reloc.rs `pass1_entries` ~1120-1158; `relocate_deferred`
   ~995) so pass 2 visits only those.
6. Plants (none written yet): wrong provider index, stale name slice after unload (drop the `gone` check in
   by_soname), missed deferred entry; for A.1: `adopted` not setting the name / TLS place.
7. D-27.113 row, the dlopen row table of the plan, then precheck, gate, plants.

## Jobs (leg 1)
* `loader-object-record-gate-1` (mei): affected --run on ee838118b: RED (2 tests, above).
* `loader-object-record-counts-1`, `-counts-2`, `-bisect`, `-variant` (mei): evidence only.
* Superseded: none.

## Not to redo
* The survey: start views live in the ARENA (`scratch(.., arena=true)` for link's program view and open_start's
  dependency views) or own mappings; Found::View objects read a whole-file view unmapped by `views_close`.
