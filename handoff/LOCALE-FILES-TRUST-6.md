# LOCALE-FILES-TRUST-6 handoff (TF-5, leg 8: the release-profile layout red, tool mode 3/2)

Branch task/locale-files-trust-6 (continues task/locale-files-trust-5; code approved there, this story is layout only).
Head: see handoff/reports/LOCALE-FILES-TRUST-6.json. Role keke:~/w/n2 (jobrun labels start `locale-files-trust-6-`).

Do not redo: the trust code (approved at -5); the diagnosis below; the commits already on the branch.

## Measured (keke, `NIJI_LAYOUT_BASE_BINS=~/work/lft6-base-layout-bins.tsv NIJI_FULL_PROFILE=1 cargo xtask so`)
Windows per mode (release): every mode within budget except tool 3/2 (locale 2/2, fork 2/2: fork never read 1).
Tool-run bytes (sum of hot members whose signature has `tool`; layout files in keke:~/work/lft6-*-layout-bins.tsv):
- next 117939 (bin0 59860, bin2 58079); so2 (eec68b132) 118278; so3 (fbd9abfa8) 118212; so4 (fast path) 118248.
- Growth against next sits in: Mapper::map 631 -> 990, Source::file/file_as 984 -> 1105, find_named +44,
  niji_sys_openat +15 (new symbol).
- fbd9abfa8 (one close site in open_judged; refusal test + reason name moved to cold `report_if_wrong`) saved only 66 bytes.
- TRIED AND REVERTED (695ce7ffb, reverted at 8774c50df): a root-owned fast path in `trust::verdict`
  with `verdict_checked` out of line. It cut Mapper::map by 131 bytes but the traced run (locale files owned by the
  build user, not root) goes through `verdict_checked`, so it entered the hot list (+167): net +36. Lesson: the
  trace's locale files are user-owned; the owner clauses ARE on the traced start path.

## Why tool is 3/2 (planner, xtask/src/bins.rs `plan` / `put`)
The tool-only group (textdomain, strtoul, strtol_narrow, getenv: 4020 bytes) and the `rebind,rebind.pre,tool` group
(1428) sit in bin 1 (together 5448 B) instead of bin 2 as on next. Bin 2 holds (so3/so4): locale,rebind,rebind.pre,tool
44486 (+551 over next); locale,strings,strings.pre,tool 8696; rebind,rebind.pre,strings 2594; rebind-only 1224
(that group was in bin 1 on next). Hot bytes in bin 2 ~60.8k of 65536, but `fits` uses the extent with 64-byte
alignment padding, and the 1428 group (placed first, wider signature) did not fit bin 2 at its turn, so it opened
`tool` in bin 1, and bin 1 then wins the 4020 group on the lowest-bin tie. Needed: about 400-700 fewer bytes in bin 2
(or in bin 0, whose head-room is 1024) at placement time; exact number unknown (extent with padding is not printed).

## Next step (one of; first is cheapest)
1. Read the placement numerically instead of guessing: add a throw-away test or `eprintln!` run of `bins::plan` over
   keke:~/work/lft6-so4-layout-bins.tsv items (bytes, align from the section name's prefix `h0xxxx`: members of
   start-up-only groups align 16, others 64; see STARTUP_ALIGN) to print each group's turn, the extents of bins 0 and 2
   and which bin refused it. That gives the exact number of bytes the 44486 group (Mapper::map, file_as, find_named,
   openat) must lose. (Throw-away: do not commit it.)
2. Then cut that many bytes on the locale accept path without touching the trust semantics: candidates measured
   in the asm of Mapper::map (231 instructions): the 1024-byte buffer memset+memcpy in `map_trusted`; `trust_kind`'s
   15-byte memcmp (secure() is called on both arms: compute it first); Identity copies (Stat -> trust Identity ->
   Facts -> Opened -> gl::Identity, ~100 B); Opened returned through memory; file_as's new-file branch (record_file's
   7 identity stores). A cut that keeps open_judged shared (the review asked for one sequence) is the rule.
3. If the exact number is over ~600 bytes, flag a ruling: either the planner should put the `rebind,tool` group in the
   bin both its start-up modes already touch before taking the lowest bin, or the rebind-only 1224-byte group
   should not be placed ahead of the tool groups; both are tooling changes (owner R2 forbids only budget increases).
   Do not raise any budget.

After the tool count is 2/2 with every mode within budget and start-up rows <= next: `cargo xtask precheck`,
direct-tier gate (`cargo xtask affected --run`), plants for the changed behaviour (the cold outlining has no
behaviour change: one plant, e.g. a refusal not reported through `report_if_wrong`; the existing locale tests cover
the accept path), then `NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products` and `cargo xtask test`.
Fork's budget is not tightened (it reads 2/2 in every build here).
