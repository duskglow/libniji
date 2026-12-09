# RELEASE-SNAPSHOT-1209A: snapshot 2026-12-08.2 of cd0fe2543 (rpcbind nss.h, ISO-2022-JP/UTF-7, #21) - IN PROGRESS (leg 3: see LEG 2 RESULT at the end)

Branch `task/release-snapshot-1209a`. Snapshot head `cd0fe2543762bf77108d28a14dbb742c2c52f18b` (origin/next at start).
Serial **2026-12-08.2** (build.sh dates the version by the head's commit time, 12-08 19:16Z; the first try with
2026-12-09.1 built 2.39+niji20261208.1-1 = the published 12-08.1 version: discarded, state `st091-discarded`;
coordinator confirmed the restart). Prev `~/w/.scratch/RELEASE-SNAPSHOT-1208A/st081`. Next free A-id: **A-45**.
Scratch `~/w/.scratch/RELEASE-SNAPSHOT-1209A`: kit.sh lint.sh hosts.toml start.sh status.sh waitsteps.sh
waitlabel.sh, overlay.sh + check.sh, probes/ (probes.sh, iconv.sh, src incl. new p6_nss_configure_lookup.c),
st082 (this run), run-2.log, snapshot-2026-12-08.1-notes.md (copy of the emptied pending notes).

## Hosts (coordinator notes)
- Build role given shiki:~/w/sh1 lacks reprepro and rustc 1.95.0 (flag #9427). Ruling: option (c): role class on
  **mei `~/w/release-snapshot-1209a`** (synced by `sync_role.sh --story RELEASE-SNAPSHOT-1209A --base origin/next
  <worktree> mei release-snapshot-1209a`, at cd0fe2543, clean). Do not provision shiki. It must stay at the head until
  smoke/source/debs/gate/plants/heapnode end; run the branch gate on shiki:~/w/sh1 (sync the branch there).
- Kits (all mismatches 0, lint 0): mei `~/work/snap-20261208.2-role`, mei `~/work/snap-20261208.2`, keke
  `~/work/snap-20261208.2`, from the 12-08.1 kits. Tools: `~/work/RELEASE-SNAPSHOT-1209A/{kit.sh,lint.sh,tools/}` on
  mei and keke. New kit execcount (COUNT-ENV-LENGTH) NOT adopted (not NEEDED; report OPTIONAL).

## check-system false positive (flag #9436, channel #48/#49) - ruling (B): DONE on the branch
- tools/deb/check-system.sh section 2 failed every system loader of next: COMPAT19-ALLOWLIST's fixed VENDOR_DIR
  `/usr/lib/niji/execstack.d` (crates/ld/src/exec_list.rs, D-27.102).
- KEY FACT (tell the coordinator in the report): the old needle `/usr/lib/niji` never saw a real sysroot loader: the
  12-08.1 coexist loader has 0 `/usr/lib/niji` strings; the 13-byte prefix is two overlapping 8-byte immediates
  `/usr/lib` + `lib/niji` (9 x `lib/niji`).
- Fix: `tools/deb/loader-prefix.sh` counts `lib/niji`; each must lie inside `/usr/lib/niji/execstack.d`. Measured:
  12-08.1 coexist FAIL (9/9), 12-08.1 system PASS (0), cd0fe2543 product build PASS (3 = 3 vendor); THIS run's debs:
  system libc6 loader 3 = 3 PASS, coexist niji6 loader 12 vs 3 FAIL (9 of 12).
- Tests: xtask/tests/deb_loader_prefix.rs (built loader passes, vendor-only passes, immediates/string/cache/
  vendor-plus-prefix fail, missing file rc 2); crates/core/tests/deb_manifest.rs
  `check_system_fails_a_package_set_on_the_loader_prefix_verdict` (the call). The call check had to move there: an xtask
  test naming tools/deb/check-system.sh made affected select xtask tests for tools/deb/system/*.ld (TOOL_REACH) and
  turned `affected::tests::packaging_linker_scripts_select_the_packaging_checks_not_the_layout_tests` red.
- Jobs (shiki): `release-snapshot-1209a-gate2` rc 0 (direct tier, 806 passed, clippy+static ok) on 769978865;
  `release-snapshot-1209a-plants2` 5 of 5 CAUGHT (handoff/RELEASE-SNAPSHOT-1209A-plants.txt). Superseded:
  release-snapshot-1209a-plants (5/5 on 02603b800), rs1209a-gate-1 / release-snapshot-1209a-gate (old head, red,
  collided; killed with kill-label + `kill-mine sh1 --kill`).
- Overlay (role kit mei `~/work/snap-20261208.2-role/cs-overlay/`): `tree/` = mirror of the role tree (symlinks) with
  `tools/deb` a copy holding the branch's check-system.sh (1748eae0...) + loader-prefix.sh (e886e373...); `check.sh`
  logs `OVERLAY:` hashes and runs it. debs.sh lines 125/208 call it. Kit lint 0 (lint.sh excludes cs-overlay/tree).

## debs attempt 1 failed on the overlay (harness defect), attempt 2 running
- `snap-20261208-2-debs-1` rc 1 (wall 2332 s): everything up to check-system ok (REPREPRO dsc+nmu rc 0, Source/Version
  lines, WEB 9 of 9 ok), then the first overlay had no `../../spec` for manifest.py ("spec/encoding/charmaps.tsv: No such
  file"). Fixed by the mirror tree; the fixed overlay's check-system PASSES on attempt 1's debs/system (7 packages,
  2.39+niji20261208.2-1). Attempt 1 stamp + evidence kept in scratch `debs-attempt1/`; stamp inputs set to
  `attempt1-overlay-path-defect` (1202A precedent), driver restarted 21:44Z: `snap-20261208-2-debs-2` started 21:46Z.

## Done
- Release notes e5f838907 (12-08.1 notes in; 12 covered fragments dropped; 8 newer kept); pending dir emptied.
- Probe baseline on 12-08.1 debs (mei `~/work/RELEASE-SNAPSHOT-1209A/probes-prev.txt`, `iconv-prev.txt`): p1-p5 pass;
  p6 nss fails (implicit declaration), iconv ISO-2022-JP/UTF-7 "not supported", not listed: probes discriminate.

## Exact next steps
1. Wait for debs-2 (`waitsteps.sh debs`), then the rest (`waitsteps.sh` on all; ~3 h; cdiff longest). Check debs-2 log:
   OVERLAY line, `check: PASS` twice (nmu + system), ROOT identical=9, SRC, REPREPRO rc 0, WEB 9 of 9.
2. Verdict `python3 -I tools/snapshot/validate.py verdict --state st082`; explain NEW lines (A-45...), one commit each.
   Expect COUNT moves from 12-08.1 (LOCALE-ADDRESS-SPACE, THREAD-SMALL-PARITY, LOADER-SMALL-PARITY not in head).
3. Probes on the new system debs (mei kit debs/system): `probes.sh <debdir> /mnt/zram/claude/rs1209a-pw-new
   ~/work/RELEASE-SNAPSHOT-1209A/probes/src` and `iconv.sh <debdir> /mnt/zram/claude/rs1209a-iw-new`.
4. Stage like 1208A (keke `~/release-staging/snapshot-20261208.2/`), precheck on the final head (re-gate on shiki if a
   code/test file changed after 769978865; allowed.toml rows reach snapshot_validate), report json, handback-check.
   Hand-back first line `COMPLETE: snapshot-ready at cd0fe2543...` or BLOCKED. JOBS: release-snapshot-1209a-gate2,
   release-snapshot-1209a-plants2 (+ any re-gate).

## LEG 2 RESULT (00:25Z 12-09): all steps ended but cdiff; verdict NOT-READY (needs leg 3)
- debs-2 (`snap-20261208-2-debs-2`) PASS: ROOT identical=9; SRC 18 of 18 ok (dsc + nmu); REPREPRO dsc/unstable and
  nmu/excalibur rc 0, 9 entries each; WEB 9 of 9; check PASS (nmu system, system, coexist 2 pkgs); DBG 25 of 25; OVERLAY
  line logs 1748eae0../e886e373.. Source sha256: .dsc a39695294e1a3d21cfbf35507bf74bf4947ae017d42b45bd4ab90ae3e11b15bb,
  orig 183d363458ff5d6169a83976fcbb1869f7defa92769e2f98ac37cadbc4dda5c0, debian
  2cc4c6d1a40f7395a35ea312e98aa00d4bb962e2b089a533597aca07040e10de.
- Yohane probes on debs-2 system debs (mei `~/work/RELEASE-SNAPSHOT-1209A/probes-new.txt`, `iconv-new.txt`): p1-p5 and
  p6 (`__nss_configure_lookup`, -Werror=implicit-function-declaration) compile and run rc 0 dyn + static, = stock;
  iconv ISO-2022-JP (59 bytes) and UTF-7 (48 bytes): enc/dec rc 0, round trip yes, bytes equal stock, each side
  decodes the other's, both listed by iconv -l. (On 12-08.1 p6 and both iconv failed: the probes discriminate.)
- Staging inputs (12 files, sha256 checked) copied to keke `~/work/RELEASE-SNAPSHOT-1209A/stage-in/` + `../stage-release.sh`
  (head's tools/deb/stage-release.sh). NOT staged yet (verdict not READY).
- Verdict 00:22Z (st082/report.txt; `validate.py verdict --state st082 --prev .../st081`): `NOT-READY: plants, hc, cdiff,
  debs, heapnode, hdrdiff, lint, y13, startup-*, kstart-*, rstart-*`; 109 pass, 4 fail, 1 not run, 62 new, 0 recorded.
  * FAIL BLOCKING plants (rc 2): its baseline runs `tools/deb/root-system.sh` -> the HEAD's check-system.sh (no overlay)
    -> "the loader was built with the sysroot prefix /usr/lib/niji" on the system build: the SAME #9436 false positive
    (overlay covered only debs.sh). Needs: the plants step run with the fixed check (overlay its tools/deb in the plants
    copy, or the coordinator's ruling); ask the coordinator (ops flag) before changing a step's inputs. Rerun = stamp
    aside (KNOWLEDGE: set the stamp's inputs to a marker), driver restart.
  * FAIL BLOCKING hc (rc 1): header_check 48 failed of 29334, all `[defined on one side only]` SYS_listmount (16 lines
    shown in the grep) and SYS_lsm_get_self_attr (4 lines) in <x86_64-linux-gnu/sys/syscall.h>: libniji defines them,
    the reference does not. New since 12-08.1 (0 failed). Next: find which landed story added them (HEADERS-SYS-SYSCALL-
    UNCOND landed for 12-08.1; check HEADERS-EXPORTED-PROTOTYPES-SWEEP / host kernel headers on the hc host). If a libc
    change: a finding + `request` a fix story (charter: do not fix libc); if host noise: record with evidence.
  * Advisory: heapnode rc 101 -> 0 and hdrdiff rc 1 -> 0 (prev values recorded as A-rows; likely the #21 fixes and a
    __NIJI_* change: rc now matches the healthy value; record each for the serial).
  * NEW to explain/record (A-45...): debs STEP/RC lines tools/deb/check-system.sh -> <kit>/cs-overlay/check.sh (the
    ruled overlay); plants (after rerun); lint warnings 50 -> 40 (errors 10 same); y13 loader debug file 555624 ->
    565272 (ld.so changed: A-17/21/40 pattern); startup/kstart/rstart p<n> instr -250..-500 and faults +2 on both zen1
    and skl, glibc rows unchanged (library change: LOCALE-ADDRESS-SPACE-2/-3 / THREAD-SMALL-PARITY; verify with the
    previous set's rows as KNOWLEDGE says); cdiff gone-step (not ended yet).
- cdiff still running (driver alive; `sh status.sh`). Driver can be restarted with start.sh (idempotent).

## Exact next steps (leg 3)
1. hc: classify SYS_listmount / SYS_lsm_get_self_attr (which commit; libc vs host).
2. plants step: `ops flag RELEASE-SNAPSHOT-1209A challenge` describing that the snapshot's plants step baseline hits the
   #9436 false positive through root-system.sh; recommend running it with the overlay (same 2 files, hashes logged).
3. Record NEW rows (A-45..), one commit each, after checking origin/next + release-snapshot branches for the next free id.
4. When READY (or only cdiff left): stage on keke (`sh ~/work/RELEASE-SNAPSHOT-1209A/stage-release.sh --out
   ~/release-staging/snapshot-20261208.2 --head cd0fe2543762bf77108d28a14dbb742c2c52f18b --note "libniji snapshot
   2026-12-08.2 (origin/next cd0fe2543)" <12 files>`, then `sha256sum -c`), precheck on the final head (re-gate if code
   changed), report json, handback-check.
