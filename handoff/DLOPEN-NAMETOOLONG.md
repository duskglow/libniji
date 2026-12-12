# DLOPEN-NAMETOOLONG: dlopen of a too-long name reports the truer error

Branch task/dlopen-nametoolong-2 (stacked on task/dlopen-nametoolong), head 8402e9cd7 (+ this handoff
commit). Role mei:~/w/s3. Jobs on this head: mei dlopen-nametoolong-2-gate (rc 0, direct tier: 6 suites,
319 passed, 0 failed). No plants this leg: comment only, no behaviour changed; plants-6 (6/6 caught,
handoff/DLOPEN-NAMETOOLONG-plants.txt) covers the code, which is unchanged since 81dd13ff1.

## Leg 2 (review CR-DLOPEN-NAMETOOLONG-R1, the one blocking item)
The doc comment on `Found::TooLong` (crates/boundary/src/ld/dlopen.rs) now states the rule the code
applies: from `find`, a miss reported as too long because the name or path exceeds the limits
(`dl::miss_too_long`, D-27.119; checks 14, 15); from `candidate`, the per-candidate pass-over signal.
The dead [`Tried`] link is gone. Verified: `cargo doc -p niji-boundary --document-private-items` with
`-D rustdoc::broken_intra_doc_links` reports nothing in dlopen.rs (5 unresolved links elsewhere in the
crate, pre-existing, e.g. heap.rs:731). Step 0: clippy and static were green on the inherited head.

## Rule in force (D-27.119, `niji_ld::dlopen::miss_too_long`)
A miss is reported "<name>: cannot open shared object file: File name too long" when:
- a bare name is past NAME_MAX (rows 7-9);
- a path given whole (no `$`) is PATH_MAX bytes or more (PathBuf refuses it before any open): rows 2, 15;
- otherwise every open the kernel saw failed ENAMETOOLONG: rows 1, 5; a search that also met a
  missing candidate keeps not-found (16, 17); unbuildable search candidates skipped (11, 12).

## Not done here (review notes, non-blocking; for the coordinator to route)
- Shared cause: `candidate()` turns every failed open into None, so a direct path's EACCES, ELOOP,
  ENOTDIR also read not-found (the reviewer's probe: the reference reports the open's errno). A
  follow-up story carrying the errno would replace the TooLong special case.
- DT_NEEDED: `find` also serves dlopen's dependency loop, so a too-long dependency name now gets the
  too-long text; the start-time loader keeps FILE_MISSING (link.rs). Not probed.
- `miss_too_long` compares against niji_kernel::path::PATH_MAX; the PathBuf refusal it mirrors uses
  niji_ld::search::PATH_MAX (equal today).
- Unprobed edges of the bare-name rule: a bare name with `$` past NAME_MAX; a long-named file opened
  but skipped (wrong class) on a file system with longer components.
- No test or plant pins `| Found::TooLong` in the RTLD_NOLOAD arm (DLOPEN-NOLOAD-ERROR will decide
  NOLOAD texts; ruling #11691).

## Next step
None for this story: land after the coordinator's review of leg 2.
