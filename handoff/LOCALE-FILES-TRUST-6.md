# LOCALE-FILES-TRUST-6 handoff (TF-5, leg 7: the release-profile layout red)

Branch task/locale-files-trust-6 (continues task/locale-files-trust-5; code approved there, this leg is layout only).
Head: see handoff/reports/LOCALE-FILES-TRUST-6.json.

Step 0: clippy and `cargo xtask static` were green on the inherited head (1c2b85aa2).

Cause of CI's red (release profile, WINDOW-BIN-BYTES): the locale start path grew hot text, and the planner
(xtask/src/bins.rs: groups placed whole, widest signature first) then put the tool-mode-only group
(textdomain, strtoul, strtol_narrow, getenv: 4020 bytes, plus the rebind,tool group 1428) in bin 1 instead of
bin 2, so tool mode ran in 3 windows (budget 2). Measured on keke, NIJI_FULL_PROFILE=1 cargo xtask so:
- origin/next: tool 2/2; tool-run bytes 117939 (bin0 59860, bin2 58079; bin 2 used 64649 of 65536).
- inherited head, CI log: judge_file (1961 B, new) in bin 1, Mapper::map +751, file_as new 794, find_file new 284.
- after commit 0b7b0262b (unmapped_owner `#[cold] #[inline(never)]`: it had been inlined into judge_file; find_file
  `#[inline(always)]`): judge_file left the hot group, locale 2/2 (was 3), fork 2/2 (CI saw 1: layout jitter, so
  the fork budget is NOT tightened: on this head it is 2, not 1), tool still 3/2: tool-run bytes 118855 (+916 over
  next), the 5448-byte tool group sits in bin 1.
- commit eec68b132: the charmap/alias branch of Mapper::map moved to `#[cold] #[inline(never)] map_plain`
  (only locale files are on the start path). Result, job locale-files-trust-6-so2 (red, only WINDOW-BIN-BYTES):
  locale 2/2, fork 2/2, tool still 3/2. Tool-run bytes 118278 (next 117939, so +339 left to remove; bin 1 still holds
  the 5448-byte tool group). Members new or grown against next (tool mode): file_as new 1105 (a rename of the old
  Source::file, ~+27 for the `locale` flag), Mapper::map +425 (631 -> 1056), find_named +44, niji_sys_openat new 15.
  Layout files on keke: ~/work/lft6-base-layout-bins.tsv (next), ~/work/lft6-so2-layout-bins.tsv (this head).

Next step: remove about 400+ more bytes of tool-run text from the locale accept path (Mapper::map's locale branch is
the +425), rebuild with `NIJI_LAYOUT_BASE_BINS=~/work/lft6-base-layout-bins.tsv NIJI_FULL_PROFILE=1 cargo xtask so`
(role n2 holds this branch, synced at eec68b132; jobrun label must start `locale-files-trust-6-`) and read
`~/logs/locale-files-trust-6-<label>.log` (`grep "windows per mode"`). Target: tool 2/2, every mode within its budget, start-up rows <= next. If tool is still 3: the
tool group needs about 4020 bytes free in bin 2 at placement (base layout: ~/work/lft6-base-layout-bins.tsv on
keke); cut tool-run bytes of the accept path further (candidates: Kind::bounds match inlined in verdict,
Opened/Facts/Identity copies in open_judged, the 1024-byte path buffer in map_trusted, report_refused's
reportable/name call moved into one cold function) and rebuild. No budget goes up (owner R2).
If fork reads 1/2 on the final head, tighten its budget to 1 (layout/contracts.tsv, windows-release) only if it
holds in the run that names it; it read 2 in this run's two builds.

Then: `cargo xtask precheck`, direct-tier gate (`cargo xtask affected --run`), plants for the changed behaviour
(the cold outlining has no behavioural change: one plant, cold-path accept still maps: the existing
locale tests cover it), and the section-9 checks:
`NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products`, `cargo xtask test`.

Do not redo: the trust code (approved at -5); the diagnosis above.
