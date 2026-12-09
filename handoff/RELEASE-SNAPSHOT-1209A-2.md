# RELEASE-SNAPSHOT-1209A-2: snapshot 2026-12-08.2 of cd0fe2543 is SNAPSHOT-READY and staged (continues RELEASE-SNAPSHOT-1209A)

Branch `task/release-snapshot-1209a-2` (= `task/release-snapshot-1209a` + this note and the report). Snapshot head
`cd0fe2543762bf77108d28a14dbb742c2c52f18b`, serial 2026-12-08.2, prev `~/w/.scratch/RELEASE-SNAPSHOT-1208A/st081`.
State `~/w/.scratch/RELEASE-SNAPSHOT-1209A/st082`, verdict `verdict-3.txt` next to it. The record of legs 1-3 is
handoff/RELEASE-SNAPSHOT-1209A.md. Next free A-id stays **A-53** (no new rows this leg).

## This leg (02:4x-03:45Z 12-09)
- Step 0 on the inherited head f999a0653 (mei `~/w/s1`): clippy rc 0, static rc 0.
- Branch proof on mei `~/w/s1` (synced `--base origin/next`, 21 changed files): `release-snapshot-1209a-2-gate2` rc 0
  (direct tier, 11 suites, 806 passed, clippy + static ok); `release-snapshot-1209a-2-plants` 5 of 5 CAUGHT
  (handoff/RELEASE-SNAPSHOT-1209A-plants.txt, unchanged). Superseded: `release-snapshot-1209a-2-gate` (role synced
  against the parent branch: 0 changed files, 0 tests); `rs1209a2-gate`, `rs1209a2-plants` (refused by jobrun: label).
- Ruling #9499 (coordinator note 02:20Z; answers #9453/#9454): kit edits only, no libc change.
  * plants: role kit mei `~/work/snap-20261208.2-role/plants.txt`: the two direct `sh tools/deb/check-system.sh
    target/rp` calls -> `sh $SNAP_KIT/cs-overlay/check.sh target/rp` (old file: mei `~/work/RELEASE-SNAPSHOT-1209A-2/`).
    The plants logs show `OVERLAY: 1748eae0... check-system.sh e886e373... loader-prefix.sh`.
  * hc: zen1 kit keke `~/work/snap-20261208.2/hc.sh` line 24 `rm -rf "$d.m/x86_64-linux-gnu"` after the merge copy (old
    file: keke `~/work/RELEASE-SNAPSHOT-1209A-2/`). Pre-test first (keke job `release-snapshot-1209a-2-hcpre`, form only):
    old merge 48 failed, fixed 0 failed, fixed dir = tree libc-include (diff -r 0 lines).
  * Kit lint after the edits: no problem in an input; the remaining 12 (role) / 20 (zen1) are outputs the run itself
    wrote after leg 1's lint 0 (debs.sha, gai-p23x/test-oracles/*.stamp).
- Reruns: stamps + evidence set aside to `plants-attempt1/`, `hc-attempt1/` (inputs set to
  `attempt1-check-system-false-positive` / `attempt1-duplicate-multiarch-dir`), driver restarted 03:04Z.
  `snap-20261208-2-plants-2` rc 0 (746 s): 6 of 6 CAUGHT. `snap-20261208-2-hc-2` rc 0 (2187 s): header_check 0 failed of
  29287 on system, coexist and tree; units vs tree 0 lines differ.
- Verdict 03:44Z: `SNAPSHOT-READY cd0fe2543762bf77108d28a14dbb742c2c52f18b`; 112 pass, 2 fail (advisory heapnode/hdrdiff,
  recorded A-46/A-47: rc is the healthy value now), 0 new, 56 recorded.
- Staging: keke `~/release-staging/snapshot-20261208.2/` already held the 12 files (written 22:49Z 12-08): its 12 hashes
  = stage-in.sha256, `sha256sum -c SHA256SUMS` 12 OK, MANIFEST head cd0fe2543.

## Open / not done here
- OPTIONAL (owed, separate story per the ruling): form.py treats x86_64-linux-gnu/<h> as <h> for installed sets.
- OPTIONAL: a sysroot-prefix detector by interpreter search path instead of substrings (ruling #9436).
- INFORMATIONAL: start-up +2 user faults per process since 12-08.1 (team post #51 to next-keeper).
- Lesson: my note poll counted log lines; a COORDINATOR NOTE is not a log line (it arrived through a tool hook 40 min
  after it was sent). Poll with a cheap call instead.

## Exact next step
None for this snapshot: the coordinator publishes the tag from the keke staging dir and tells Yohane.
