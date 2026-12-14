# TRUSTED-FILES-THREAT-MODEL-REVIEW: an adversarial review of the trusted-files threat model

Planning report (no code change; story TRUSTED-FILES-THREAT-MODEL-REVIEW). It reviews
docs/plans/TRUSTED-FILES-THREAT-MODEL.md (TFTM below) before TF-3 LOADER-FILES-TRUST, TF-4 LOADER-CACHE-SONAME,
TF-5 LOCALE-FILES-TRUST and TRUST-MSEAL are unheld. The reviewer did not write TFTM.

**Evidence.** TFTM and the code it cites at next 21ea6535b (`boundary/src/ld/{trusted,image,dlopen,entry,link}.rs`,
`boundary/src/locale.rs`, `legacy/src/global_locale.rs`, `core/src/trust_report.rs`, `xtask/src/trust_open.tsv`).
docs/plans/TRUSTED-FILES-DESIGN.md (sections 2, 4, 8: R1 to R6). The four briefs. Rulings #12440 and #12447/#12448 and
their code on `task/execstack-and-zone-report-4` (a6bbd2809: `niji_trust::Who::unmapped_owner`, `core/src/time.rs`
`unmapped_owner`; **not on next**), and the review note on CR-EXECSTACK-AND-ZONE-REPORT-3-R1. Kernel man pages:
user_namespaces(7), chmod(2), mmap(2), proc(5). No new probe was run.

## Verdict

| story | can be unheld? | blocked by |
|---|---|---|
| TF-3 LOADER-FILES-TRUST | **no** | RV1, RV2 (it builds M2 first, and with it the namespace rule) |
| TF-4 LOADER-CACHE-SONAME | **yes** | nothing; RV14 is an owner question that does not change its scope |
| TF-5 LOCALE-FILES-TRUST | **no** | RV1, RV2, RV3 (G1) |
| TRUST-MSEAL | **no, until its brief changes** | RV19 (the brief still seals in `open_trusted`, which TFTM's G2 shows is wrong) |

RV1 to RV3 are one decision for the coordinator: **which single namespace rule `niji_trust` has**. The
recommendation, which settles all three: adopt #12447's `unmapped_owner` as the only namespace rule, strengthened by
RV2; M2's loader owner goes through it when it equals the overflow uid; G1 is dropped for the namespace case and kept
(if at all) only for plain processes.

## 1. Attacker capabilities (brief question 1)

A1, A2, A4, A6, A9 to A17: each is closed by a named mechanism or is a listed residual with its stake; no finding.
A3, A5, A7 and A8 have findings below.

**RV1 (blocking TF-3, TF-5; conflicts with coordinator ruling #12447).** TFTM and #12447 give `niji_trust` two
different rules for the same fact (an owner shown as the overflow uid):

| | TFTM (M2, G1, C6, C12) | #12447 (a6bbd2809) |
|---|---|---|
| how the overflow owner is admitted | as the loader owner (the loader file shows the same uid) | `Who::unmapped_owner`, its own clause |
| secure processes | admitted (the loader-owner clause ignores `secure`) | never ("a secure process admits neither") |
| namespace check | none | only in a non-initial namespace, from `/proc/self/uid_map` on the rare path |
| overflow uid | 65534 | read from `/proc/sys/kernel/overflowuid`, never hard-coded |
| static program | G1: its own file's owner | the same `unmapped_owner` clause (plain processes) |

Two clauses for one fact is the "compounding local fixes" failure (thread_common principle 5), and C6/C12 as written
would pass code that #12447 forbids. **Fix (one line in M2):** "An owner equal to the overflow uid is admitted only
through `Who::unmapped_owner` (#12447, as amended by RV2); M2's loader owner is `None` when the loader file's owner is
the overflow uid." Whether a *secure* process in a namespace admits it is the coordinator's call; #12447 says no, and
the cost of no is that a set-ID program inside `unshare -r` or a rootless container with host-owned files ignores the
host cache and locales (S6, rare). Recommendation: keep #12447's no.

**RV2 (blocking TF-3, TF-5; also a defect in #12447's code).** The overflow uid is ambiguous when the namespace maps
it. Rootless containers commonly map 0 to 65535, so 65534 is a real user inside (a daemon running as `nobody`), and
its files show the same uid as an unmapped owner's. That user can rewrite them. TFTM's lab host is itself such a
namespace (65,536 IDs, section 0). TFTM's argument for the loader-owner rule ("whoever can replace that file already
runs code") fails here: the shown uid names a set of owners, only some of whom control the loader. #12447's code
(time.rs, "the uid map is not the identity map") has the same gap; it was a non-blocking note on
CR-EXECSTACK-AND-ZONE-REPORT-3-R1. Stake: S2 in a plain process, S1 inside the namespace if RV1 keeps secure
processes in.
**Fix (one line in A5 and M2):** "The overflow uid stands for an unmapped owner only when it lies outside every range
of `/proc/self/uid_map`; read only when the owner equals it; otherwise the owner clause treats it like any other
uid." C12 adds a pure test of the `uid_map` check with a map that covers the overflow uid (refused) and a plant that
skips the range test. The facts are added to A5 and X3 as text (section 4); the rule itself is the coordinator's.

**RV3 (blocking TF-5 if G1 is adopted as worded).** G1 trusts a static program's own file's owner "by the same
argument" as the loader. The argument does not hold for a set-group-ID or file-capability program owned by a user
who is not privileged in that group. chmod(2): an owner outside the file's group, without `CAP_FSETID`, cannot set
`S_ISGID`. A write by such an owner also drops the set-ID bits and capabilities (kernel behaviour; to confirm by
probe). So the owner cannot run code in that secure process, and G1 would admit their files into it. **Fix (one line
in G1):** "The program's own file's owner counts only in a plain process" (in a plain process it only matters inside a
namespace, which RV1's rule already covers, so G1 can be dropped).

**RV4 (non-blocking; applied).** M2 said "the file the kernel ran as the loader … never from the environment", but
not which name. `AT_EXECFN` and `argv[0]` are names the caller chose and can resolve to another file after the exec.
For G1 that would let a caller choose the "loader owner" of a secure program (S1). M2 and C6 now name `PT_INTERP` or
`/proc/self/exe` and exclude the others.

**RV5 (non-blocking; applied).** A3/X2 said a writable directory on a trusted path presents *root-owned* files. It
presents a file of any owner the verdict admits: the loader owner and, in a plain process, the real user. The victim's
own file of attacker-influenced text, presented as a preload file in a co-install, is S2. A3 also missed the
directories the *user* names (`LOCPATH`, a `TZ=:file` path under #12440) that others can write; there S3 and S4 reach
that user's process. With `protected_hardlinks=0` hard links reach any such file, and with `protected_symlinks=0`
symbolic links in sticky world-writable directories do. X2 is reworded. A7's "markers do not depend on it" was
checked and holds (`O_NOFOLLOW` on the directory and on each marker, `trust_report.rs` lines 180 and 197).

**RV6 (non-blocking; applied).** C5 says a device at the path is "refused without waiting". The verdict runs after
`openat`, so a device's driver open runs first, and what `O_NONBLOCK` means there is up to the driver. Added as
residual X8 (S4, only through X2 or a directory the user names).

**RV10 (blocking TF-5 until applied; applied).** A8 says a crafted file that is *malformed* must never crash, and C7
checks access bounds. A file can also be well formed, within every access bound, and still carry values that a
consumer uses as a size or limit (a locale's `MB_CUR_MAX` above `MB_LEN_MAX`, a string longer than a caller's buffer
allows). FILE TRUST BOUNDARIES requires that "parsing a hostile file can never turn into a crash", and the files
include stale or foreign root-owned archives and `LOCPATH` files. C7 now requires range checks at parse for every
such value, with out-of-range values treated as `Malformed`.

**RV15 (non-blocking; applied).** C4 says each kind here "grants". F1 can also carry an administrator's hardening (a
preloaded allocator or audit library). If a mode or owner mistake gets it ignored, that hardening is gone from every
process, and only the `LOG_CRIT` record says so. R1 accepted ignore-as-absent, so this is a residual rather than a
conflict. It was missing, and is added as X9.

**RV18 (non-blocking; applied).** A5 hard-coded 65534; #12447 requires the value from `/proc/sys/kernel/overflowuid`.

## 2. The stories' "must never" lists and the checklist (brief question 2)

| story | fail open | forgeable reports | start-up cost | finding |
|---|---|---|---|---|
| TF-3 | stated ("any byte of an ignored file"; C3, C4) | C9 (general) | stated, but incomplete | RV7, RV8 |
| TF-4 | stated (a skip never ends the search); the no-`DT_SONAME` pass is residual X5 | C9 | one compare | RV16 |
| TF-5 | stated (as absent; C3) | C9 | no added call on the normal path | RV8 |
| TRUST-MSEAL | stated (no error, no change without the call) | n/a | `setlocale` rows | RV19 |

**RV7 (non-blocking; applied).** TF-3's cost bound counted only the cache. The design's own table charges +720 for the
preload file when it exists as well. On `dlopen` the cost is per call, not per first use as the design's table says:
`dlopen.rs` `Env::read_with` calls `read_cache` for each `Env`, and `Drop` unmaps it.
TF-3's "must never" and C11 now say
"+720 per file read at start, and per `dlopen` that maps the cache". Whether a per-`dlopen` cost is covered by R2 ("per
dynamic start") is for the coordinator to confirm once TF-3 measures the `dlopen` rows.

**RV8 (non-blocking; applied).** Neither C11 nor the "must never" lists accounted for the rare path's cost. When an
owner is neither root nor the real user, that path costs the loader-owner `fstat`, plus the `/proc` reads of #12447 (an
open, read and close of two files). Inside a namespace it runs on every start, so it falls outside R2's +720. C11 now
asks for it to be counted once under `unshare -r` and stated.

**RV9 (non-blocking; applied).** As written, C1 and C2 would flag code that is correct. `Glue::identity` is a path
`fstatat` that `global_locale` `revisit` uses (D-X.13). It is safe because an unchanged identity only reuses a mapping
that was already accepted, and a changed one is mapped again. `Glue::read_prefix` and `Glue::list_dir` serve the alias
file (F7) and the charmaps (F9), which the design keeps outside the verdict (section 4, under R1). TFTM's asset table
did not mention F7, F9 or F10. Section 1 and C2 now say so.

**RV11 (non-blocking; applied).** C7's test, "cuts the file after its `fstat` size", cannot be built without an
injection point between `fstat` and parse, and the bytes under `MAP_PRIVATE` are fixed in length. The real risks are
an access past the slice and a field read twice (once to check it, once to use it). C7 now asks for a test of the pure
parser over a short slice and for no double reads of a field.

**RV16 (non-blocking; applied).** Q1's Yohane cache check covered only `Malformed`. TF-4's guard on a distribution's
cache can skip and report legitimate entries at every start, which is S5 noise at `LOG_CRIT` and S6 if the default
directories do not hold the object. Q1 now asks TF-4 to count those entries.

**RV17 (non-blocking; applied).** TF-5's mechanism said "the loader's" for what is the locale loader's "not installed"
path.

**RV19 (blocking TRUST-MSEAL; brief change, coordinator).** The TRUST-MSEAL brief still says to seal in `open_trusted`
the cache, preload file, archive and locale files. TFTM's G2 is correct against the code: `read_cache` unmaps a view
that fails to parse, `link.rs` `finish` unmaps the views from start-up, and `dlopen` unmaps per call. **Fix:** amend the
brief to G2's scope (M7: accepted locale mappings only, after acceptance, counted on the `setlocale` rows; its bar
"start-up rows no worse beyond one failed call" moves to the `setlocale` rows).

**Checkability.** C1 to C17 can be checked by reading code or running a named test once RV9 and RV11 are applied. One
limit worth knowing: C13's hard-link half proves nothing beyond its symbolic-link half on a host with
`protected_hardlinks=1`, where a test user can link only files it may write. The verdict judges the opened inode either
way.

## 3. Conflicts with rulings, for the coordinator (brief question 3; none decided here)

| # | ruling | conflict | recommendation |
|---|---|---|---|
| K1 | #12447 (coordinator) | RV1, RV2: the namespace rule in M2/G1/C6/C12 differs from #12447. #12447's own code (`task/execstack-and-zone-report-4`) has the RV2 gap. | One rule, #12447's, with the range test of RV2, applied in that branch before it lands and reused by M2. |
| K2 | #12447 and TFTM G3 | F8's code builds its own `Who` and takes `real_uid` from `getuid()` at each call (time.rs). G3 takes it from the auxiliary vector, fixed for the process. A root daemon that drops privileges gets different answers for its zone file and its locale files. | F8 moves to M2 when M2 lands (TF-3 or TF-5). Record that in D-X.254's extension (RV12). |
| K3 | owner R5 ("with a size bound and cleanup") | A13 and Q3: the markers have no bound on their count, and the four stories add new reasons and keys. | Take Q3 to the owner as it stands. This does not block the four stories, which never touch M5. |
| K4 | security model: "secure by default", "malice not just mistakes" | G4 and X5b: after all four stories, a secure program still binds, by default, an object found through the cache that group or others can write (S1). TFTM defers G4 until after TF-4. | Ask the owner for G4 now. Ask also whether the same zero-cost check applies to objects from the default directories, so that TF-4's differences row covers both. Does not block TF-4's scope (RV14). |
| K5 | owner R2 (+720 "per dynamic start") | RV7: the cost per `dlopen` and for the preload file was not in R2's number. | Confirm that R2 covers them once TF-3 has measured them. Not a blocker. |

**RV12 (non-blocking; partly applied).** TFTM said the checklist applies to F3 and F8 "unchanged". After #12440 and
#12447 it does not: F8 has `loader_owner: None`, `unmapped_owner`, `getuid()`, the default path only, and `TZ=:file`
from the real user. Section 1 now says this. The routing question is K2.

**RV13.** No conflict was found with R1, R3, R4 or R6.

**RV14.** See K4. It is non-blocking for TF-4.

## 4. Text-only fixes applied to TFTM (each listed)

1. A header line pointing to this review.
2. A5: the overflow uid is read from `/proc/sys/kernel/overflowuid`, and the overflow uid may also be a mapped user
   (RV18, the fact of RV2).
3. X2: covers every admitted owner, the directories the user names (`LOCPATH`, `TZ=:file`) and both `protected_*`
   settings (RV5).
4. X3: the mapped in-namespace user of the overflow uid (RV2's fact).
5. X8: a device's driver open runs before the verdict (RV6).
6. X9: a preload file used for hardening (RV15).
7. TF-3 "must never": +720 per file read (cache and preload) and per `dlopen` that maps the cache (RV7).
8. Section 1: F3 and F8 under #12440 and #12447; F7, F9 and F10 outside the verdict by the design (RV9, RV12).
9. C2: the `Glue::identity` exception (RV9).
10. C6 and M2: how the loader file is identified (RV4).
11. C7: one read per field, range checks on consumer-used values, a buildable test (RV10, RV11).
12. C11: the preload, `dlopen` and namespace rare-path costs (RV7, RV8).
13. Q1: TF-4 counts guard failures on a distribution's cache (RV16).
14. TF-5 mechanism: "the locale loader's" (RV17).

Not applied, because each changes a rule rather than its wording: RV1, RV2 (the rule), RV3, RV19, K1 to K5.
