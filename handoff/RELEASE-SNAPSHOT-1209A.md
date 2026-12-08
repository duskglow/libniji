# RELEASE-SNAPSHOT-1209A: snapshot 2026-12-08.2 of cd0fe2543 (rpcbind nss.h, ISO-2022-JP/UTF-7, #21) - IN PROGRESS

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

## check-system false positive (flag #9436, channel #48) - ruling (B), in progress
- tools/deb/check-system.sh:96 failed every system loader of next: COMPAT19-ALLOWLIST's fixed VENDOR_DIR
  `/usr/lib/niji/execstack.d` (crates/ld/src/exec_list.rs:12, D-27.102). 12-09.1 run: debs rc 1 only for that
  (9 of 9 byte-identical, SRC 18/18 ok, reprepro rc 0).
- Ruling: narrow the check to except exactly `/usr/lib/niji/execstack.d`; must still FAIL a sysroot-prefix loader
  (plant, CAUGHT) and pass the real one (a test); run from a kit overlay with its hash logged; products unchanged;
  fix lands with this branch. Better detector = OPTIONAL in the report.
- Done (uncommitted -> WIP commit): `tools/deb/loader-prefix.sh` (new) + check-system.sh calls it. Overlay installed:
  role kit `cs-overlay/check.sh` (logs `OVERLAY:` sha256 of both files when it runs, then the check) and
  `cs-overlay/deb/` (head's tools/deb + the two files); debs.sh lines 125/208 call it. Refresh the two files any time
  BEFORE debs reaches check-system (~35 min after debs starts, i.e. about 21:45Z) by:
  scp the files to mei `~/work/RELEASE-SNAPSHOT-1209A/csfix/`, then
  `ssh mei 'sh ~/work/RELEASE-SNAPSHOT-1209A/overlay.sh ~/work/snap-20261208.2-role ~/w/release-snapshot-1209a ~/work/RELEASE-SNAPSHOT-1209A/csfix'`.
  Never edit debs.sh while debs runs.
- KEY FACT: the REAL coexist loader (12-08.1 niji6 deb, NIJI_PREFIX=/usr/lib/niji) has 0 `/usr/lib/niji` strings:
  the 13-byte prefix is two overlapping 8-byte immediates, `/usr/lib` and `lib/niji` (9 x `lib/niji`). So the old and
  the current narrowed check both PASS a real sysroot loader. Next step: switch the needle to `lib/niji`, excepting
  only occurrences inside `/usr/lib/niji/execstack.d` (count `lib/niji` vs count of `/usr/lib/niji/execstack.d`);
  verify on the real cd0fe2543 system loader (debs/system libc6 deb of this run, or a product build) that its
  `lib/niji` count equals its vendor-string count (else rethink and tell the coordinator), and on the real coexist
  loader that it FAILS. Then a test (xtask/tests, e.g. a new deb_loader_prefix test running loader-prefix.sh on the
  built target/niji ld.so (pass) and on synthetic files: vendor string only (pass), `lib/niji` bare / `/usr/lib/niji/lib`
  (fail)), plants through `cargo xtask plants` (e.g. exception widened to all `/usr/lib/niji`; check removed), name
  "no spec clause". Tell the coordinator the immediates fact in the report (the old check was blind).

## Done
- Release notes e5f838907 (12-08.1 notes in; 12 covered fragments dropped; 8 newer kept); pending dir emptied.
- Probe baseline on 12-08.1 debs (mei `~/work/RELEASE-SNAPSHOT-1209A/probes-prev.txt`, `iconv-prev.txt`): p1-p5 pass;
  p6 nss fails (implicit declaration), iconv ISO-2022-JP/UTF-7 "not supported", not listed: probes discriminate.

## Exact next steps
1. Finalise loader-prefix.sh (above) and refresh the overlay before ~21:45Z; commit fix + test (+ plants job).
2. `sh status.sh` / `waitsteps.sh` (background); verdict `python3 -I tools/snapshot/validate.py verdict --state st082`;
   explain NEW lines (A-45...), one commit each. Expect COUNT moves from 12-08.1 (LOCALE-ADDRESS-SPACE, THREAD-SMALL-PARITY).
3. Probes on the new system debs (mei kit debs/system): `probes.sh <debdir> /mnt/zram/claude/rs1209a-pw-new
   ~/work/RELEASE-SNAPSHOT-1209A/probes/src` and `iconv.sh <debdir> /mnt/zram/claude/rs1209a-iw-new`.
4. Stage like 1208A (keke `~/release-staging/snapshot-20261208.2/`), branch gate on shiki (direct tier), precheck,
   report json, handback-check. Hand-back first line `COMPLETE: snapshot-ready at cd0fe2543...` or BLOCKED.
