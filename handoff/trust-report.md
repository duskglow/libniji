# TRUST-REPORT (TF-2 of TRUSTED-FILES-DESIGN)

Branch task/trust-report (stacked on task/trust-verdict-2, not on next; sync with `--base origin/task/trust-verdict-2`).

## Done (leg 2)
- Built on shiki:~/w/sh4; lib, integration (4 tests incl. a real set-group-ID copy, whose secure state is read from the status file's Gid: line because its /proc/self/auxv is unreadable to its own user) and niji-ld tests pass. `Identity::key` test added. clippy clean.
- Gate job `trust-report-gate`: 24 suites ok, 12737 tests pass; only `cargo xtask static` failed: 4 tests lacked `no spec clause` tags. Tags now added (re-sync).
- Plants file handoff/TRUST-REPORT-plants.txt (16 plants; marker-owner and send-flags declared equivalent = untested gaps, to report). First run REFUSED two plants matching 2 sites; anchors fixed (excl, send-flags). Sync rc 4 = BUSY while a gate runs.

## Next steps
1. Sync; run `cargo xtask static` on sh4 and fix leftovers; run plants: `jobrun trust-report-plants3 plants -- sh -c ". ~/.cargo/env; cd ~/w/sh4 && cargo xtask plants handoff/TRUST-REPORT-plants.txt --dir /mnt/zram/claude/TRUST-REPORT/plants-3 --timeout 600"`; fix any WARN/MISSED.
2. Rerun the affected gate only if static changed code (tests are green otherwise); name the label.
3. Gaps to state: R5 marker bound = name-length bounded + tmpfs cleared at boot only; another-owner marker untested (non-root); DONTWAIT flags untested; loader LD_DEBUG=trust flag reading not wired (TF-3).
4. handoff/reports/TRUST-REPORT.json, `ops handback-check`, hand-back with `JOBS:` line.

## Leg 3
Static rc 0. Plants trust-report-plants5: 13 CAUGHT, 2 EQUIVALENT, 0 survived (results in handoff/TRUST-REPORT-plants.txt). Gate trust-report-gate was green (12737) before tag-only edits. Remaining: nothing; hand back.

## Leg 4 (TRUST-REPORT-2, branch task/trust-report-2, role keke:~/w/n4, synced with --base origin/next since trust-verdict-2 is in next)
- Review blockers done: the marker check is a predicate on the status (`owns_marker`); unit test `marker_owner_type_and_mode` injects another owner, root, modes, set-user-ID, directory, symlink. `a_full_or_absent_logger_drops_the_record_without_blocking` fills a never-read logger queue (fresh senders until a fresh one is refused) and runs a report in a child under the hang guard: `Dropped`, not blocked. MSG_NOSIGNAL: not observable (unconnected, never shut-down private socket gives no EPIPE); plant declared equivalent.
- Test binary kept; why in the commit's TESTS: line (s26 is the generated syslog(3) clause file with a process-wide logger lock; syslog_stream and secure_env are other fixtures).
- Plants now in handoff/TRUST-REPORT-2-plants.txt (16 plants; supersedes TRUST-REPORT-plants.txt).
- Jobs: gate trust-report-2-gate, plants trust-report-2-plants (keke). If s03_memory_symbols kernel_pages_place_a_later_segment... alone fails again: it is S03-PLACEMENT-UNDER-LOAD's, not this branch's.
- Not here: LD_DEBUG=trust wiring is TF-3 (LOADER-FILES-TRUST).
- Results: gate trust-report-2-gate rc 0 (24 suites, 12741 passed, 0 failed); plants trust-report-2-plants 15 CAUGHT, 1 EQUIVALENT (send-nosignal), 0 survived; send-dontwait is caught by the test's hang guard.
- Next step: none; land.

## Leg 5 (TRUST-REPORT-3, branch task/trust-report-3, stacked on task/trust-report-2; role keke:~/w/r3, synced with --base origin/task/trust-report-2)
- Review CR-TRUST-REPORT-2-R1, the 3 blockers, done:
  1. `owns_marker` also needs `st.nlink == 1`: another user's hard link to one of this user's markers never silences. Unit case (nlink 2) in `marker_owner_type_and_mode`.
  2. `reports_once_per_version` puts a symbolic link, then a second hard link, to an own 0600 file at the marker name (private directory, so protected_symlinks/hardlinks do not apply) and expects `Sent`.
  3. `Buf` is gone: the datagram and marker name use `core::net::Text` (new `push_hex_fixed` for the 16-digit key); `marker_path` returns `None` on Text's overflow flag (unit test `marker_name`). One stack-only `log::sockaddr` (returns `Text<110>`) serves log and trust_report; log's allocation is gone. `PATH_LOG` from log, `S_IFMT`/`S_IFREG` from uapi.
- Decision: `Text` stays in `core::net`; it is already the crate's shared fixed text (nss, gai, nscache use it), and moving it touches ~10 files for no behaviour. Move it to a neutral module only if the reviewer insists.
- Cheap notes done: `unsafe_euid` -> `euid`; the set-group-ID test's doc and helper (`set_group_id_from_status`, case `sgid`) say what it covers; module doc states the R5 bound (names bounded, count not, tmpfs clears at boot); superseded handoff/TRUST-REPORT-plants.txt removed.
- Notes NOT done (outside this leg's scope): `report_to` is public in every build (selftest-only hook asked for); a marker is kept when the send is `Dropped` (a lost record silences that version until reboot: unlink the marker on Dropped would fix it); `debug_asks_for` / `report_ignored` have no caller until TF-3; old WIP commit subjects on the branch (history not rewritten: no force-push).
- Plants: handoff/TRUST-REPORT-3-plants.txt (9: 5 new behaviours plus 4 re-proven on rewritten code: marker-owner-unit, priority, field-cap, control-bytes).
- Jobs (keke): gate trust-report-3-gate, plants trust-report-3-plants.
- Results: gate trust-report-3-gate rc 0 (direct tier: 11 suites ok, 4492 passed, 0 failed); plants trust-report-3-plants 9 caught (sockaddr-path by timeout only, the whole syslog_stream binary blocks in accept), narrowed line rerun as trust-report-3-plants2: caught by syslog_stream_slow_reader_gets_whole_record.
- Gate trust-report-3-gate2 (final code head): see report. Next step: review round 2; then the notes listed above as NOT done, if the coordinator wants them in this story.
- The MEMO tag on SEEN (code health D-X.233, comment only) came after the first gate; trust-report-3-gate2 is the gate of the final code head 9c0672090 (trust-report-3-gate superseded). Plants ran on the code before that comment; no plant pattern touches it.
- Final jobs (code head 9c0672090): gate trust-report-3-gate2 rc 0 (11 suites ok, 4492 passed, 0 failed); plants trust-report-3-plants3: 9 of 9 caught. Superseded (ran before the MEMO comment): trust-report-3-gate, trust-report-3-plants, trust-report-3-plants2.

## Leg 6 (TRUST-REPORT-4, branch task/trust-report-4, stacked on task/trust-report-3; role mei:~/w/s2, synced with --base origin/task/trust-report-3)
- Inherited head 7db288c01: clippy 0, static 0.
- Review CR-TRUST-REPORT-3-R2 blocker (= ruling #12083) done: `claim_marker` answers Made / Unmarked / Seen; `report_in` builds the marker path once and, when the send is Dropped, unlinks it only if this process made it (O_EXCL success), never a file it found there. Claim carries no path (clippy large_enum_variant).
- Ruling #12084 done: `report_to` exists only with the `selftest` feature; `report` -> private `report_in`. niji builds without selftest.
- Test extended: `a_full_or_absent_logger_drops_the_record_without_blocking`: marker dir empty after the absent-logger Dropped; a 0644 file found at a marker name survives a Dropped send; the same version with a logger present is Sent; after the full-logger Dropped only the earlier marker is left; drained logger -> Sent.
- Plants: handoff/TRUST-REPORT-4-plants.txt (dropped-keeps-marker, dropped-unlinks-found caught; report-to-public equivalent: a build gate).
- Jobs (mei): gate trust-report-4-gate rc 0 (direct tier: 6 suites ok, 445 passed, 0 failed); plants trust-report-4-plants: 2 CAUGHT, 1 EQUIVALENT, 0 survived.
- Every way another user can touch the marker path, with its test or reason: see the hand-back in handoff/reports/TRUST-REPORT-4.json (informational).
- Left open (not in this leg's scope): the in-process SEEN slot stays set after a Dropped send, so a flooded logger loses that version for the rest of this one process (other processes report); SEEN full after 32 keys counts as seen (module doc silent); report_ignored / debug_asks_for have no caller until TF-3.
- Next step: review; then land.

## Leg 7 (TRUST-REPORT-5, branch task/trust-report-5, stacked on task/trust-report-4; role keke:~/w/n4, synced with --base origin/task/trust-report-4)
- Inherited head 2908c07c0: clippy 0, static 0.
- Coordinator ruling #12152 done (design change, D-X.271): `send_once` looks for this user's marker (fstatat, no follow), sends, and only on Sent makes the marker (`O_CREAT|O_EXCL|O_NOFOLLOW`, mode 0, then `fchmod` 0600: umask-proof; a failed fchmod leaves a mode-0 file that never silences). Nothing unlinks a marker anywhere; the `Claim` enum and the Dropped unlink are gone.
- Ruling #12135 done: on Dropped, `forget` frees the key in SEEN; `first_time` now looks for the key in every slot before taking an empty one (a freed slot can leave a hole before a recorded key).
- Added (my decision, in D-X.271): markers count only in a directory owned by root or the euid that others cannot write to, or that is sticky (`dir_guards_markers`); it is opened `O_PATH|O_DIRECTORY` and checked by `fstat`, markers made relative to that fd. Why: without it, in a writable non-sticky directory another user can rename a marker, or hard-link one and unlink the original, to get a one-link marker at another version's name. `S_ISVTX` added to kernel uapi.
- Review notes done: umask (fchmod), Cargo.toml selftest comment, module doc states the 32-key table. Not done: report_ignored / exec_list::debug_asks_for have no caller until TF-3.
- Tests (extended, no new file): `a_full_or_absent_logger_drops_the_record_without_blocking` fails one send in-process through `Faulty` (no marker, no unlinkat called, same process reports again, then SeenInProcess); `reports_once_per_version` adds a hard link of a real marker (both names report, never silenced; after the link goes, SeenByMarker), a 0777 vs 01777 marker directory, 8 concurrent first loads (>= 1 record, records == Sent); unit `marker_dir_owner_and_mode`, `once_per_key` hole case; `marker_name` test renamed `marker_names` (it shadowed the helper).
- Test marker directories are made 0700 by a helper (`marker_dir`): under umask 002 a plain create_dir is group-writable and would no longer count markers.
- Plants: handoff/TRUST-REPORT-5-plants.txt (8: marker-before-send, unlink-on-dropped, no-fchmod, dropped-keeps-key, seen-behind-hole, dir-not-sticky, dir-owner, marker-nlink re-proven on the new path).
- The threat list (every way another user can touch the marker path) is in handoff/reports/TRUST-REPORT-5.json, informational.
- Gate cost: adding one constant to crates/kernel/src/uapi.rs puts 248 of 328 test targets in the direct tier (97 one-hop users); a constant no other module names cannot change them.
- Jobs (keke, code head 606e4084b): gate trust-report-5-gate rc 0 (direct tier: 16 suites ok, 10890 passed, 0 failed; conformance 68 passed); plants trust-report-5-plants: 8 of 8 CAUGHT (results in handoff/TRUST-REPORT-5-plants.txt).
- Next step: review; then land. Open: report_ignored / debug_asks_for wait for TF-3.

## Leg 8 (TRUST-REPORT-6, branch task/trust-report-6, stacked on task/trust-report-5; role keke:~/w/n1, synced with --base origin/task/trust-report-5)
- Inherited head a77077b11: clippy 0, static 0.
- Ruling on CR-TRUST-REPORT-5-R4 (#12247, the owner's frame check: the last leg) done. Markers moved into `/dev/shm/niji-trust-<euid>`: `mkdirat` 0700, opened `O_PATH|O_DIRECTORY|O_NOFOLLOW`, counted only when `fstat` shows a directory of the euid with no group/other bits (`dir_is_private`). That one check replaces `owns_marker` (owner/mode/nlink) and the sticky-parent `dir_guards_markers` (ruling #12219's check, now on the private directory). A marker is any regular file `<kind>-<32 hex>` in it, made `O_CREAT|O_EXCL|O_NOFOLLOW` 0600 after a Sent; the mode-0 + `fchmod` step is gone (no mode check left to satisfy).
- Key: `Identity::key` -> u128, first 128 bits of SHA-256 (new `crates/ld/src/sha256.rs`, FIPS 180-4, no indexing for the loader's lints) of kind name + 7 identity fields LE. SEEN keeps the low 64 bits (`table_key`); residual recorded in D-X.271.
- Review notes: O_NOFOLLOW (part of the directory open), Cargo.toml comment re-wrapped. `S_ISVTX` removed from uapi again (no user).
- D-X.253 has no row on this branch or on next (it is only proposed in docs/plans/TRUSTED-FILES-DESIGN.md section 7), so ruling #12219's directory check is named in D-X.271.
- LOCAL(sha256 copy): mathtools has its own std SHA-256 (check_cache.rs). Sharing it would make the tool crate depend on niji-ld, or move the code into niji-kernel/rt (a wide direct tier). Unifying is a follow-up, not this leg.
- Tests (extended, no new file): `reports_once_per_version` (lone link in the parent at the old and new marker names -> Sent; private dir 0770/0705/01777 -> Sent; symlink at the directory name -> Sent; 0700 -> SeenByMarker); unit tests `marker_dir_owner_and_mode`, `marker_names`, `once_per_key` (table_key), `digests_match_sha256sum`, and the key's known answer. Cases that tested per-marker checks (squat 0644, symlink/hard link at a marker name, linked real marker, the "found file stays" case) went with those checks. Only the user can make a name in the private directory now.
- Plants: handoff/TRUST-REPORT-6-plants.txt (8: dir-mode, dir-owner, dir-nofollow, mkdir-mode, key-not-sha, sha-schedule, sha-padding, marker-64).
- Jobs (keke, code head 42070e3d0): gate trust-report-6-gate rc 0 (direct tier: 19 suites ok, 12683 passed, 0 failed; conformance 167 passed); plants trust-report-6-plants2: 8 of 8 CAUGHT. Superseded: trust-report-6-plants (refused at once: a `lit:` pattern held ` | `, which splits a plants line; dir-nofollow now uses the `perl:` form).
- Next step: none. The chain closes (owner 12-13); further findings of this class are D-X.271 residuals. Still open: report_ignored / exec_list::debug_asks_for have no caller until TF-3 (TF-3 should remove the allow(dead_code)).
