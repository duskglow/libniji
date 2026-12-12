# HEADERS-ALIAS-KERNEL-SPELLING-2 (review CR-HEADERS-ALIAS-KERNEL-SPELLING-R1, blocking item + note 5)

Branch task/headers-alias-kernel-spelling-2 (continues task/headers-alias-kernel-spelling, base origin/next).
Code head 2fd8f929e. The fix itself (D-X.256 spelling rows, F_GETLK group, h2ph limit) is unchanged; see
handoff/HEADERS-ALIAS-KERNEL-SPELLING.md.

Done: spec/tools/header_checks/alias_matrix.py, the probe matrix and the spelling oracle in the tree as a
header_check module (problems_title alias-matrix). It covers every macro-aliases.tsv pair with a name in
macro-spellings.tsv or kernel-spelled.tsv: 59 headers, 573 pairs, 11254 cells, about 15 s on keke. Cells: 7 preludes x
the kernel header absent/first/after, plus 2 postludes (Y as the kernel's text; each name as its spellings text =
the oracle). Without a kernel header the expected warnings come from the tables (macro-spellings.tsv text,
macro-groups.tsv keys, UNMATCHED rows), checked on both sides (ALIAS-MATRIX = libniji, ALIAS-SPELL = stale row). Every
cell is also compared live. FAIL: a pair with a spellings-row name whose values or warnings differ. Reported (NOTE):
pairs without a spellings name, kernel-spelled names under #ifndef that warn less with values kept, and the unit-wide
error flag. `--all` / NIJI_ALIAS_ALL=1 runs every pair; `alias_matrix.py oracle H:N[:TARGET]` re-derives a row's text.
The mman/fcntl kernel-header pair compares moved here from s07.d/50-map-anon-order.py as KERNEL-PAIR lines.

Decisions in force: gate on spellings-row pairs (rows are what the review asked to regression-test). The other classes
are reported, not allow-listed, and the split comes from the tables.

Found and NOT fixed (follow-up story; numbers from keke, this head):
- Default scope, 80 reported cells: DLFO_EH_SEGMENT_TYPE (text is not PT_GNU_EH_FRAME); IPTOS_CLASS_CS0..7,
  IPTOS_CLASS_MASK, IPTOS_LOWCOST, IPOPT_DEBMEAS (the reference warns on "X as its value", libniji does not);
  RUSAGE_LWP/RUSAGE_THREAD (libniji misses a value under "Y as X" / "both" where the reference resolves);
  libniji's <sys/resource.h> after <linux/resource.h> does not compile (enum/struct clash), the reference's does;
  21 kernel-spelled names under #ifndef warn less (list in the NOTE line).
- `--all`: 2480 pairs, 38189 cells, 2446 failing outside the gated set (e.g. values.h, elf.h hex-vs-decimal,
  arpa/nameser.h, MSG_DONTROUTE under "both").
Not done: review note 6 (squash the WIP commit 1c94d0783): squashing pushed history needs a force-push (never
allowed); squash at merge instead. Note 1 (TTYDEF_SPEED comment in s13.d/60-stage2-gaps-k.py) is outside this leg's
scope.

Do not redo: the matrix design, the run timings, the class split above.
Next step: land after review; follow-up story for the reported classes (start with `alias_matrix.py --all --table`).

Jobs (keke, final head; the role holds exactly this head's tree, nothing committed after they started):
gate headers-alias-kernel-spelling-2-gate-3, plants headers-alias-kernel-spelling-2-plants-3 (--cold, the 3 rows in
handoff/HEADERS-ALIAS-KERNEL-SPELLING-2-plants.txt; the results recorded there are plants-2's, 3/3 CAUGHT).
Superseded: -gate and -plants (older head); -gate-2 (rc 0) and -plants-2 (3/3 CAUGHT) on code 2fd8f929e: green and
the same code, rerun only so precheck can judge them (finding below).

Precheck finding (leg 2; raised as ops flag #11893, not fixed here: tooling outside this story):
`cargo xtask precheck --jobs <gate-2>,<plants-2>` on the role reports both jobs as "tested other content than this
head (spec/tools/header_checks/aliases-order-known.tsv (removed))". This is a false positive of the role-side rule
(no .git): stale_files -> removed_entries lists every merge-base entry missing from any role directory whose mtime is
newer than the job start. sync_role.sh (rsync --delete) removes the gate's gitignored __pycache__/ directories, which
bumps every python directory's mtime (197 role dirs at the 19:37:25Z sync), so the file this branch deleted before the
jobs ran (commit 4849574ab) is named after any later sync. By the verifier's git rule both tested trees (11b189f,
aa92a11) differ from HEAD only under handoff/. `ops handback-check` runs the same role-side precheck, so it stays red.
Precheck skips the rule when a job's tested tree equals the role's: so this handoff names gate-3/plants-3 before they
start, and they run on the synced final head with no later commit.

Next step: land after review; follow-up story for the reported classes (start with `alias_matrix.py --all --table`).
