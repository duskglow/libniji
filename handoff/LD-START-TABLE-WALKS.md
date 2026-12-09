# LD-START-TABLE-WALKS: stop walking libc.so.6's whole tables at each dynamic start

Branch `task/ld-start-table-walks` from origin/next f67e895ae; role keke `~/w/r1` (Zen 1 host, AMD EPYC 7551).
Brief: ~/state/briefs/LD-START-TABLE-WALKS.md. The loader code is final at 5bdf53427. Leg 3 added the bounds, one test
and record updates (see the hand-back head).

## Leg 4 (LD-START-TABLE-WALKS-2): merge of next
Branch `task/ld-start-table-walks-2`, role mei `~/w/s1` (Skylake-SP). The train's merge of next stopped on two
conflicts; resolved in 00318ff97 (merge of origin/next e0eb6cee9):
- `hot_text_bounds.tsv`: next lowered the Haswell-EP DYN_START_RATIO release row by START-UP-RESIDUALS' measured gain
  (16524 -> 16489). The merged row takes both gains: 15398/14235 (this story's 2,254 on 17652/16489); next's
  history line kept. Haswell-EP is not measured in this leg (no such role host); the other rows are unchanged.
- `crates/ld/tests/reloc.rs`: both sides added tests at one place; both kept. The two version-name tests pass next's
  symbol memo (`&mut memo_room()`, the argument LD-SYMBOL-INDEX-MEMO added to `relocate_all`).
- No source conflict: next's reloc.rs changes (symbol memo, namespaces) touch other functions than fill_wants and
  check_versions_live; elf.rs and symbols.rs are unchanged on next.
- Plants rerun on the merged head: handoff/LD-START-TABLE-WALKS-2-plants.txt (the same 11 plants).
- Counts on the merged head against origin/next, same host (mei, Skylake-SP), the leg-2 kit (meas.sh, stc median of
  31, ASLR off, min = max +-1); jobs ld-start-table-walks-2-counts-next / -counts-head:

  | row | next e0eb6cee9 | head 00318ff97 | delta | glibc 2.39 |
  |---|---|---|---|---|
  | printf '%s %d %x\n' a 1 1 | 251,574 / 85 faults | 225,523 / 85 | -26,051 | 155,971 / 60 |
  | ls --version | 646,329 / 124 | 601,371 / 134 | -44,958 | 348,256 / 79 |
  | empty main (n0) | 170,571 / 65 | 148,398 / 65 | -22,173 | 102,027 / 51 |
  | printf LANG=C.UTF-8 | 251,574 / 85 | 225,523 / 85 | -26,051 | 328,025 / 79 |

  The instruction gains are the leg-2 Zen 1 gains to the instruction (printf, n0) after the merge.
- The ls +10 faults are not this story's code: `carry_initial_words` (boundary thread.rs) searches the shadow
  registry chunk from slot 0, while `shadow_entry` places the slot by probing from `shadow_hash(tp)`; one ~4 KiB slot
  per step, so faults = hashed index + 1. ASLR off, ld.so's new layout moved tp from index 1 to 11 (perf -d: all 10
  extra faults are carry_initial_words reads at a 0x1040 stride). ASLR on, 12 runs each (perf stat, env included):
  next 182-194 mean 188.4, head 182-195 mean 188.0, the same. Flagged as #9724 (recommended: a small story that
  probes from shadow_hash there, with a fault-count test). Scripts: role host `~/work/LD-START-TABLE-WALKS-2/`
  (counts.sh, faults.sh, aslr.sh).

## What is done
- A (1162e6f63) `GnuHash::symbol_count` starts from the last non-empty bucket and checks every bucket's range
  without branches; otherwise it falls back to the full scan.
- B (a7e20ed09) `Versions::each_name` (elf.rs) reads version names as fixed LE records when `Object::vers` is Some,
  with every check the iterators make; any anomaly falls back to the old iterator walk in `fill_wants` (reloc.rs).
- C (a7e20ed09, 5bdf53427) `Verdefs::hashes` / `has_hashed_in` build the provider's (vd_hash, offset) list once per
  requirement entry (at most DEF_HASHES 64, stopping where has_hashed stops). `check_versions_live` uses it.
- Leg 3: the DYN_START_RATIO rows are lowered (below); test `reloc_quick_own_version_binds_an_earlier_definition_by_name`
  added because plant b-def-index survived plants-2; plant b-need-id is recorded as equivalent, with the reason in
  the plants file.
- Decision record D-27.112 (`records/decisions/D-27/D-27.112.toml`, reserved with ops reserve).
- Per the coordinator note of 12-09 02:30Z (LOADER-OBJECT-RECORD): every fact is computed per process from the
  object's own bytes. No build-time note and no new memo struct: B fills the existing per-pass `Wants`; C's hash
  list is a local inside one version check.

## Measurements (keke kit `~/work/ld-start-table-walks/`, stc median of 31, ASLR off, every run identical +-2)
| row | base f67e895ae | head 5bdf53427 | delta | glibc 2.39 | gap before -> after |
|---|---|---|---|---|---|
| printf '%s %d %x\n' a 1 1 | 250,526 / 87 faults | 224,475 / 87 | -26,051 | 150,551 / 59 | +99,975 -> +73,924 |
| ls --version | 645,015 / 135 | 599,902 / 134 | -45,113 | 345,235 / 78 | +299,779 -> +254,667 |
| empty main (n0) | 170,165 / 65 | 147,992 / 65 | -22,173 | 96,355 / 50 | +73,810 -> +51,637 |
| printf LANG=C.UTF-8 | 250,526 / 87 | 224,475 / 87 | -26,051 | 327,173 / 78 | -76,647 -> -102,698 |
Per-phase breakdown (perf -F 6000, 10,000 printf starts, instructions per start by ld.so function), base -> head:
- symbol_count: 11,159 -> 4,747.
- Version-name walk: fill_wants 6,405 + Verdefs::next 6,333 + Vernauxes::next 3,774 + Verneeds::next 1,482
  -> fill_wants 4,612 + Vernauxes::next 2,165 + Verneeds::next 1,245.
- has_hashed 6,606 -> has_hashed_in 4,927; check_versions 2,240 -> 3,376 (hashes() is inlined into it).
- versym_versions 5,350 -> 1,712 (sampling attribution only; the function did not change).
- ld.so total: 221,074 -> 186,078.

## Bounds (hot_text_bounds.tsv DYN_START_RATIO, fast/release, ten-thousandths)
The test's own count on the head (job startup1, Zen 1): 148,381 fast and 138,228 release against the host's
95,828, ratios 15,485 and 14,425. Each row is lowered by 22,173 x 10000 / its host's reference:
- Zen 1 and `*`: 18070/16904 -> 15757/14591
- Haswell-EP: 17652/16524 -> 15398/14270 (leg 4: 15398/14235 with next's START-UP-RESIDUALS gain)
- Skylake-SP: 17040/15951 -> 14864/13775

## Open / left for later (not this story)
- Most of has_hashed_in's 4.9k is first_name_is's `Dynamic::string` byte scan; an in-place compare would cut it.
- Bigger items remain: quick_target 71.8k, hashed_string 17.9k and pass1 17.8k per start (LD-SYMBOL-INDEX-MEMO /
  LOADER-OBJECT-RECORD).
- The release-profile gain was not measured separately. Release rows use the fast count gain and pass with a margin
  of 166 at 14,425.

## Do not redo
The measurements, the A/B/C code, the plants and the merge resolution. Final jobs are named in the hand-back.
Exact next step: none for this story once the train lands it; the open items above belong to the loader design series.
