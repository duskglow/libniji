# LOCALE-FILES-TRUST-6 handoff (TF-5, leg 9: the release-profile layout red, tool mode 3/2)

Branch task/locale-files-trust-6 (continues task/locale-files-trust-5; code approved there, this story is layout only).
Head: see handoff/reports/LOCALE-FILES-TRUST-6.json. Role keke:~/w/n2 (jobrun labels start `locale-files-trust-6-`).

Do not redo: the trust code (approved at -5); the diagnosis below; the commits already on the branch.

## Exact planner numbers (measured this leg, so7; throw-away eprintln in `bins::put`, not committed)
Static (libc.a) plan, group `{tool}` (5448 B: textdomain, strtoul, strtol_narrow, getenv + the rebind,rebind.pre,tool 1428 B group):
- bin 0: 63304 + group > 64512: no.
- bin 1: 58380, fits (64076), but bin 1 does not yet count `tool`: it is the only fit, so tool opens a third window.
- bin 2: has `tool` (the locale,tool group went there), 60126 + 5448 = 65793 > 65536: **refused by 257 bytes**.
- So the tool count is 2/2 once bin 2 holds 257 bytes less at that moment (cut from bin 2's members or from the
  5448 B group itself; all bytes that signature `tool`/`locale,tool` runs count). Aim for ~350 (alignment padding moves).
- A model outside the build is useless: a replay of the plan over the layout tsv with guessed alignments did not
  reproduce the real extents. To re-read the numbers, re-add the one-line eprintln at the top of `put`'s loop
  (print `extent(items,&b.members)`, extent with `rest`, `capacity(n)`, `fits`, `b.modes.contains("tool")`) and run
  `so` (6 minutes to the plan; the log keeps stderr). Do not commit it.

## Done this leg (committed)
- open_judged keeps one copy of the file's version: `Facts` holds it; the result is read from the `Stat` in memory
  after `close` through `core::hint::black_box` (a register copy was spilled twice across mmap/close).
  Measured: Mapper::map 859 -> 850, locale,tool group sum 53218 -> 53042 (-176 B vs so3/so4 together with the
  first commit), bin 2 61707 -> 61579. Not enough (needs 257 more).
- Mapper::map asm (so5, annotated in the previous reading): remaining waste on the accept path:
  1. `Stat::default()` zero fill (9 x movaps) then Facts built field by field from it (~120 B of moves):
     a Facts that borrows the Stat or whose fields are filled where the kernel wrote them would drop most of it
     (touches niji_trust `Facts`, the loader door too: both sites).
  2. the 1024-byte path buffer: memset + memcpy + bounds checks in `map_trusted` (the loader door has its own).
  3. result copy into the 7-word `gl::Identity` out slot (56 B) and `identity_from`.
  4. `trust_kind`'s 15-byte `__memcmpeq` call plus `secure()` called on both arms.
  5. file_as +121 B (new-file branch: record_file's 7 identity stores), find_named +44.
  Any of 1 + 3 + 5 should clear 257 B; keep open_judged shared and the trust semantics untouched.
- If cuts do not reach it: a tooling ruling (planner, xtask/src/bins.rs `put`): a group that fits no bin already
  counting its modes but fits a bin that does not could instead be split, its prefix going to the counting bin
  (here 5191 of 5448 B fit bin 2) and the rest placed after; it still opens bin 1 for the remainder, so it helps
  only if the remainder (< 257 B, one or two functions) can go to bin 0/2 by a later fit. Not verified. Do not
  raise any budget (R2).

## Next step
1. Cut >= 350 B on the locale accept path as above (item 1 or 3+5 first), push, sync, rerun
   `NIJI_LAYOUT_BASE_BINS=~/work/lft6-base-layout-bins.tsv NIJI_FULL_PROFILE=1 cargo xtask so` as a jobrun
   (label locale-files-trust-6-so8) until `windows per mode ... tool 2/2` and every mode within budget, start-up
   rows <= next.
2. Then `cargo xtask precheck`, direct-tier gate (`cargo xtask affected --run`), plants for the changed behaviour
   (outlining only: one plant, a refusal not reported through `report_if_wrong`), then
   `NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products` and `cargo xtask test`. Fork's budget is not
   tightened (it reads 2/2 in every build here).
3. After the cuts: clippy + `cargo xtask static` on the new head (not yet run this leg: the changes are 4 lines).
