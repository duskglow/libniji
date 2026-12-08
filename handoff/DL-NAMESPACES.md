# DL-NAMESPACES (DL-22): handoff

Branch `task/dl-namespaces`; leg 1 ended at a0d82455b (design only, no code) plus this note's update.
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

## Open: RULING NEEDED (challenge #9393, flagged 17:25Z)

libniji's libc.so.6 has no PT_TLS; all per-thread state is the thread block at fixed %fs offsets
(`crates/rt/src/tls.rs`: errno 0x80, heap_cache 0x90, descriptor/keys 0xa0, locale/ctype
0xa8-0x138, res 0x130, dlerror 0x280). A second copy of libc.so.6 would share all of it with the
first. Options in design §11a item 1: (a) one libc per process, listed in each namespace like
ld.so (recommended); (b) second copy re-homes TB words at run time (costs primary hot paths);
(c) second build flavour with its own ELF TLS, forwarding process-wide calls to the first.
Facts measured: libc.so.6 text 5.2 MB, data 158 KB, bss 762 KB (`size`, build of 12-08).

## Exact next step (leg 2: code, after the ruling)

Under (a) (adjust the libc part for (c)):
1. libc: export `dlmopen` at `GLIBC_2.3.4` and `GLIBC_2.34` (default; both in
   `spec/abi/versions.tsv`). Entry in `csys/src/machine/dl.S` capturing the caller like `dlopen`,
   Rust `niji_dl_mopen(lmid, file, mode, caller)` in `crates/boundary/src/posix/s27_dynlink.rs`,
   a new `StartInfo` field `dlmopen` (`crates/rt/src/start.rs`, appended; stored in
   `runtime::early_init`). Static program: the static-program text.
2. Loader (`crates/boundary/src/ld/dlopen.rs`, one 3145-line module): `Node` gets its namespace
   (check the 176-byte assert; there is bool padding); a namespace table (global scope, unique
   table, chain head/tail, an `r_debug_extended`) made in the on-first-use mapping by the first
   `LM_ID_NEWLM`; namespace 0 stays the existing fields (zero start-up cost). `by_soname`,
   `by_given`, the `(dev, ino)` match filter by namespace, except ld.so and (option a) libc.so.6.
   `open_locked` takes the target namespace: the caller's for `dlopen` (N-11), the argument for
   `dlmopen`. `scope_of`/`RTLD_DEFAULT`/`RTLD_NEXT` in `dlopen/dlsym.rs` use the caller's namespace.
   `dlinfo(RTLD_DI_LMID)` in `dlopen/dladdr.rs` (line ~315, today `put(arg, 0)`).
   `dl_iterate_phdr` filters by the caller's namespace (readers table needs the namespace per entry,
   `crates/boundary/src/ld/readers.rs`); `_dl_find_object`/`dladdr` unchanged (all).
   `debug.rs`: `r_next` chain (line ~38 says it is never written until DL-22).
3. Refusal texts exactly as N-6 (design table).
4. Tests: extend `crates/ld/tests/dlopen.rs` / `dlsym.rs` / `rendezvous.rs` (two copies + counter,
   dlsym across namespaces, dlinfo LMID, backtrace through namespace 1, dl_iterate_phdr per caller,
   GDB batch through `r_next`), the libc-state table per the ruling; differences rows (no cap;
   option (a)'s shared libc state) in `docs/differences.d/`, COMPAT id via `ops reserve`.
5. Release note `docs/release-notes.d/DL-NAMESPACES.md`; drop "dlmopen is not provided" from the
   known limitations source (not `docs/RELEASE-NOTES.md` history entries).
6. Start-up checks (developer-flow §9): loader start-up code is touched.

## Do not redo

- The probe record (design §11a) is complete for the design; rerun only to compare libniji.
- Brief cites D-27.94 for "glibc.rtld.nns not read": D-27.94 is about dynamic TLS blocks and no
  record mentions `glibc.rtld.nns`; with no cap (R14-11 (a)) the tunable has nothing to set.
