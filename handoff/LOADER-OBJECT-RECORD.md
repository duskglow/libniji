# LOADER-OBJECT-RECORD: one record per loaded object (design A points 1, 2, 3, 5)

Branch `task/loader-object-record`, stacked on `task/ld-symbol-index-memo` (sync with
`--base origin/task/ld-symbol-index-memo` until that lands). Role mei `~/w/s2`. Head: `git log -1`.
Decision id reserved: **D-27.113** (row not written yet; `plan/07-decisions/s26-29.md`, at the end).
Job scripts on mei in `~/work/LOADER-OBJECT-RECORD/`: `build-count.sh <label>` (xtask so, copy products
to `~/work/LOADER-OBJECT-RECORD/<label>`, counts.sh base vs label), `clippy-count.sh <label>` (clippy, the
reloc tests, then build-count), `diag.sh` (so + the two formerly red tests). Run with
`jobrun --script <path> <label> <kind> [args]`.

## Done
* **Leg 1:** A.1 views kept as records in the scratch ARENA (`image.rs` records_*, `link.rs` end,
  `dlopen.rs` `adopted`/`start_kept`); finding 2 (`reloc::check_versions_of`: new set's requirements only).
* **Leg 2, red fixed** (commit 7185b58c7): the 2 red tests were a pre-existing loader bug the records
  exposed. `caller_index` and `pin` took the first node whose whole `[lo, hi)` held the address; the
  kernel-mapped `ld.so` (and kernel-started program) leave the gaps between segments unreserved, and with
  the start's scratch mappings kept, `libsec.so` / the pinned library were mapped inside `ld.so`'s gap.
  Now both use `dlsym::holder` (whole range + `readers::extent_holds`, as dladdr). Both tests pass (job
  `loader-object-record-fix-1`). Plant to write: drop `extent_holds` in `holds` (runpath test catches it).
* **Leg 2, commit 4884887bc:** (a) `link` builds `symbols::Object` in place in the records
  (`records_open` before the views; `record_syms`/`records_syms`; `record_keep(k, &Obj)` copies only
  the Obj), stack Table only without arena room; (b) `start_scope(all)`/`start_records(len, upto, ..)`:
  `find_at_start` looks up without `ld.so`-joining-last and reads `ld.so` only on a miss; (c) **A.2**:
  `reloc::Obj::new` keeps `soname: Option<&[u8]>` (read once); readers use it (link DT_NEEDED match,
  by_soname, by_given, provider, dladdr, dlsym:318, dlopen by_file ~3262, adopted). `fn soname` removed.

## Counts (job `loader-object-record-counts-5`, head 4884887bc content; instructions:u / faults)
| row | base 6501ddf6e | now |
|---|---|---|
| probe none | 448,262 / 142 | 448,118 / 144 |
| probe sym | 495,333 / 154 | 452,113 / 145 |
| probe locale | 464,015 / 146 | 463,843 / 148 |
| ls --version | 908,900 / 205 | 903,688 / 205 |
| vim --version | 8,055,112 / 753 | 8,018,227 / 757 |
| python3 pass | 26,158,687 / 971 | 26,187,957 / 974 (row noisy: base ranged 26.16-26.18M across runs; recheck with -r 20) |
| dlopen 1/8/16/32/52 | 610,608 / 1,588,370 / 3,535,024 / 11,095,858 / 29,777,618 | 570,826 / 1,259,857 / 2,326,515 / 5,641,139 / 15,968,926 |

## Open (in this order)
1. **Faults +2..+4 on start rows** (blocking: "no start row slower"). Suspects: the records' arena bytes
   touch a new ARENA page (n x (Obj + Object 0x128)); kept scratch mappings (`vmaps`, `views`) not unmapped
   (their pages were touched anyway; unmapping is not a fault). Count faults with records_open forced false
   to split. Report stack/fault counts (DYN-START-FAULTS-REST asked).
2. **First dlsym +4.0k over bare** (target +2k). perf record sampling is throttled (useless at 460k
   instr); reason from code: `adopted` per object (initial_place, now soname free), start_records loop,
   lookup itself, `order` fill. Measure `sym2 - sym` (1.4k: the steady per-call cost) to split.
3. **live_set proof** then **A.3 version bindings**: as leg-1 plan (record per versym index: provider +
   definition index, filled by the new object's version check; replaces `Wants`/`fill_wants`/`VersionMemo`
   in reloc.rs). Test: dlclose of a version provider's own handle while the dependent stays.
4. **A.5 deferred** positions (reloc.rs `pass1_entries`, `relocate_deferred`).
5. Plants (`docs/plants.md`): holder without extent; wrong provider index; stale name after unload (drop
   the `gone` check in by_soname); missed deferred entry; `adopted` not setting name / TLS place.
6. D-27.113 row; precheck; gate (`cargo xtask affected --run --base origin/task/ld-symbol-index-memo`);
   plants; counts. `docs/release-notes.d/LOADER-OBJECT-RECORD.md` (users notice faster dlopen).

## Jobs
* Leg 1: `loader-object-record-gate-1` RED (fixed above: superseded); counts-1/-2, bisect, variant: evidence.
* Leg 2: diag-1..3 (evidence), fix-1 (the 2 tests pass), prof-1/-2 (throttled, useless), counts-3, counts-4
  (clippy fail, superseded), counts-5 (clippy ok, reloc tests ok, counts above). No gate on this head yet.

## Not to redo
* Bisect of the red; the survey of where start views live (arena / own mappings / whole-file views).
* INFORMATIONAL for the hand-back: the holder bug was latent on base (a dlopened object mapped in a
  kernel-mapped object's segment gap was taken for that object: wrong RUNPATH/$ORIGIN, wrong pin).
