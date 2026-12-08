# DL-NAMESPACES (DL-22): handoff

Branch `task/dl-namespaces`; leg 1 ended at a0d82455b (design only); leg 2 at d4dac5c12 (WIP code).
Role keke:~/w/r5.

## Jobs and items for the final hand-back (carry them)

- keke:dl-namespaces-gate-2: direct gate on a0d82455b, rc 0 (docs-only change). SUPERSEDED:
  keke:dl-namespaces-gate-1 (static old-name red: the probe variable used the former project name;
  fixed in ffaec1460). keke:dl-namespaces-so-1 was a build to read libc.so.6's headers, not a gate.
- The decision lives in records/decisions/D-27/D-27.110.toml; plan/07-decisions/*.md are generated
  views the train regenerates (never edit them).
- REFUSED (leg 1): a Bash call that carried a leftover empty here-document for python3, chained
  with a sed edit of the probe's lib.c; the hook refused it and the edit was made with the Edit tool.
- Leg 2 starts by checking for the COORDINATOR NOTE answering #9393 (`ops log DL-NAMESPACES`);
  without it, build only what both options share (steps 1-3 below), with "is this object shared by
  every namespace" behind one function so the ruling changes one place.

## Done (leg 1: design)

- Black-box probe `tools/probe/dl/namespaces/` (lib.c, probe.c, run.sh; N-1..N-11, each item in a
  forked child). `sh tools/probe/dl/namespaces/run.sh <new dir>` prints the reference record, plus an
  N-5 rerun with 1 MiB optional static TLS (hits the real 16-namespace cap). `NIJI_LDSO=<ld.so>`
  also runs it under libniji's loader (not run yet: dlmopen is not exported). Two runs gave the same
  output.
- `plan/ph14/design.md` §11a: the probe table and the design. Decision D-27.110
  (`plan/07-decisions/s26-29.md`): lookup per namespace, `dlopen` into the caller's namespace,
  readers (`dl_iterate_phdr` per caller namespace, `_dl_find_object`/`dladdr` across all), one
  TLS module-ID space, ids reused lowest first, `RTLD_GLOBAL` outside namespace 0 refused
  `invalid mode`, no cap (R14-11 (a), needs a differences row + compat-flag decision when code
  lands), nothing at start.

## Ruling #9393: DECIDED (owner 12-08, COORDINATOR NOTE): option (a)

One libc.so.6 per process, listed in every namespace as ld.so is; libc state shared. Owner asks
for: a differences fragment (shared C-library state; also: no 16-namespace limit, ids up to
65535), the design addendum with the choice and reason (DONE in leg 2, design.md 11a "Ruling"),
option (c) named as the future path (DONE there). dlmopen at GLIBC_2.3.4, no cap, zero start-up cost.

## Done (leg 2, commit d4dac5c12, WIP; cargo xtask clippy clean on keke r5; NOT built/tested yet)

- libc: dl.S `dlmopen` entry -> `niji_dl_mopen(lmid, file, mode, caller)` in s27_dynlink.rs
  (+ Rust twin `dlmopen` export asm GLIBC_2.34). The loader's dlopen entry now takes 4 args
  (file, mode, caller, lmid); `dlopen` passes LMID_CALLER = i64::MIN (no new StartInfo field).
- Loader (dlopen.rs): `Node.ns: u16` (padding after `global`; still 176 bytes); `Loader.space`
  = namespace of the call in progress; `Loader::shared(j)` (THE one place: soname libc.so.6 or
  INTERP), `in_space`, `global_of(ns, out, local) -> Option` (ns != 0: local scope of the
  namespace's first root, then shared globals); `open_locked(.., lmid)` with N-6/N-7 texts;
  `space_scope` (cold) for a set's scope in ns != 0; `link_in_space` links a set at the end of
  its namespace chain, before the shared link maps; `unload` moves the head / clears the root;
  `unwind` clears a failed first root; `settle` copies `ns`; `View::find` walks other
  namespaces' chains (`find_spaces`); `View::ns`; dlinfo LMID reads it.
- debug.rs: `Space` (RDebug + root + 2 LinkMaps for libc/ld.so), chunks of 256 mapped on demand
  (`table::map_zeroed` now pub(super)), `space(k)`, `spaces_made()`, `space_new()` (lowest empty
  id first, else new, linked by r_next), `link_shared`, `shared_after`; `change()` sets r_state
  in every namespace.
- reloc.rs: `GrowTable::find_where`; `Uniq` has `space` + `nodes` (per-namespace unique table;
  start-time fallback only in ns 0). dlsym.rs: RTLD_DEFAULT from an ns != 0 caller.

## Exact next steps (leg 3)

1. KNOWN GAP: tests rename libc's DT_SONAME (crates/ld/tests/dlopen.rs `setup`), so
   `Loader::shared` (soname-based) misses it there: identify the C library by its NIJI_PRIVATE
   table instead (crates/ld/src/start.rs `private::find`, used in ld/link.rs:363), cached as an
   index in `Loader`; keep `shared` the one place.
2. `cargo xtask so` on keke r5, then extend crates/ld/tests/dlopen.rs (+ dlsym, rendezvous) or a
   new file with a TESTS: line: two LM_ID_NEWLM copies + dlopen of a counter lib (counters 2,1,3;
   LMID 1,2,0); dlsym across namespaces NULL with N-2 texts; N-6 refusals; id reuse after dlclose
   (N-5); dladdr/_dl_find_object/backtrace through ns 1; libc state shared (ruling); GDB batch
   via r_next if gdb exists (else SKIP with reason). Run the probe under NIJI_LDSO, compare rows.
3. dl_iterate_phdr per caller namespace (N-9) NOT done: today it lists every namespace (readers
   iterate by index). Needs the caller (dl.S entry like dlopen) + ns in the readers table, or a
   recorded difference.
4. `cargo xtask compat-gen` for dlmopen@GLIBC_2.3.4 (plan row exists, LG-1 alias); symbol
   coverage (symcov) and the known-limitations source; release note
   docs/release-notes.d/DL-NAMESPACES.md; differences fragment(s) + COMPAT id via
   `ops reserve --story DL-NAMESPACES` (or a recorded reason for none: shared libc cannot be
   switched off); D-27.110 toml update (4-arg entry, u16 ids, shared link maps).
5. Open: dlopen(RTLD_GLOBAL) from code in ns != 0 is refused `invalid mode` today (only dlmopen
   was probed): add a probe item N-12 to decide.
6. Start-up bounds (developer-flow reference section 9), precheck, gate, plants (docs/plants.md
   rows for space_new reuse, in_space filter, link_in_space, LMID), hand back.

- REFUSED (leg 2): three Bash calls carrying here-documents (a python3 one, a cat append, and the
  first try of this note's edit, whose text quoted them), refused by the hook; redone with the
  Edit tool, python3 -c and this script file.

## Do not redo

- The probe record (design §11a) is complete for the design; rerun only to compare libniji.
- Brief cites D-27.94 for "glibc.rtld.nns not read": D-27.94 is about dynamic TLS blocks and no
  record mentions `glibc.rtld.nns`; with no cap (R14-11 (a)) the tunable has nothing to set.
