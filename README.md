# libniji

libniji was called Liella until November 2026. The old package, path, library, macro and variable names
have no compatibility aliases; the table of old and new names is in
[docs/install-packages.md](docs/install-packages.md#names-before-libniji).

libniji is a clean-room implementation of the GNU C library (glibc) 2.39 ABI for x86-64 Linux,
written in Rust. The goal is a library that exports glibc's symbols with glibc's calling
conventions, data layouts and symbol versions (3,943 names; see
[plan section 1.1](plan/01-ground-rules.md)), so that programs built against glibc can run
against it. It is written from a functional specification, [`glibc-functional-spec.md`](glibc-functional-spec.md),
and checked by black-box comparison with an installed glibc. It is also an experiment: what
does the code look like when it is rewritten from documentation, with modern techniques?

## Status: public work in progress

libniji is public as a work in progress. It is not an alpha or a release candidate, and nothing
here should be used in production. In particular:

* **The dynamic loader and compatibility symbol tables are substantially complete, while full unmodified-binary
  corpus verification is still ahead.** `ld-linux` loads shared objects, performs lazy PLT (`R_X86_64_JUMP_SLOT`)
  binding, honours `LD_PRELOAD`, implements the `rtld-audit` interface (`LD_AUDIT`, `DT_AUDIT`, `DT_DEPAUDIT`,
  `--audit`), exports the debugger interface (`_r_debug` / `r_debug_extended`) and `libthread_db.so.1` (proven under
  GDB for both dynamic and static programs and core dumps), and provides `dlopen`, `dlmopen`, `dlsym`, `dlvsym`,
  `dlclose`, `dladdr`, `dladdr1` and `dlinfo`. C++ programs linked against the shared `libstdc++.so.6` run: the loader
  binds C++ unique symbols (`STB_GNU_UNIQUE`) by the order of the global scope, and its object, TLS, kept-record and
  unique-symbol tables grow as needed. All default dynamic symbols and all public `@GLIBC_2.x` compatibility symbol
  versions across `libc.so.6`, `libm.so.6` and `ld-linux-x86-64.so.2` are defined; full phase 15 binary-compatibility
  corpus acceptance is still in progress.
* **libniji as the system C library is experimental.** The system packages (`libc6`, `libc-bin`, `libc6-dev` and
  friends) replace glibc's, for building a system on libniji, with libniji's own C headers
  ([plan/headers.md](plan/headers.md); all C headers ship, with only `math-vector-fortran.h` remaining in
  `validation/headers_unshipped.tsv`). Yohane Linux runs libniji as its system C library across 32,390 Debian/Devuan
  amd64 binary packages (19,491/19,491 source packages — 51.8% of Devuan Excalibur sources, 30.5% compiled amd64,
  97.0% of compiled sources unpatched), including KDE Plasma 6.3, GNOME 48, Xfce 4.20, LibreOffice, Firefox,
  Thunderbird and self-hosted GHC/Haskell/Pandoc and SBCL. The packages that sit
  beside glibc (`niji6`, `niji6-dev`) leave glibc untouched. See
  [docs/RELEASE-NOTES.md](docs/RELEASE-NOTES.md) and [docs/install-packages.md](docs/install-packages.md).
* **Internal security audits are complete, but no third-party human security audit has been performed yet.** Multi-pass
  internal security and correctness audits across the allocator, dynamic loader/TLS, threads/sync, numeric
  formatting/parsing, DNS/NSS/nscache, iconv/charmaps, signals and FFI boundaries have been completed with all
  actionable findings fixed (`snapshot-2026-12-31.2`). A sustained 28-target pre-Beta fuzzing campaign and an
  independent third-party human security audit are still pending.
* **It is under active development.** Interfaces, behaviour, file layout and the build change
  without notice, and there are no release branches or compatibility promises between commits.

What changed in the latest pre-release (2027-01-01, tagged `snapshot-2027-01-01.1`, `main` at `72788796974d`, the
eighty-first pre-release) is in [docs/RELEASE-NOTES.md](docs/RELEASE-NOTES.md). In short: full `LD_AUDIT` /
`DT_AUDIT` / `DT_DEPAUDIT` / `--audit` dynamic-linker auditing; proven live and core-dump dynamic `libthread_db.so.1`
debugging under GDB; closure of the last 3 default dynamic symbols (`_dl_mcount*`, **0 missing default dynamic symbols**)
and all 124 remaining public `@GLIBC_2.x` compatibility symbols across `libm.so.6` and `libc.so.6` (**0 missing public
compat symbols**, GOT-aliased `_res@GLIBC_2.2.5`, and `.niji_hdr_pad` closing leading PT_LOAD gaps); and 372 pending
spec-test stubs burned down (`678 -> 306` pending out of `6,714` specified tests; only 7 non-`s29` pending tests
remain). That builds directly on `snapshot-2026-12-31.2` (full resolution of two multi-pass internal security and
correctness audits across the loader/TLS, threads/sync, heap concurrency, `nscache`, DNS, numeric precision/fenv,
signals and charmaps; closing the last `f32`/`f64` `libm` holdouts so **zero `f32`/`f64` functions >2.0× glibc remain**),
alongside earlier package-build header fixes (`#58`–`#66`), built-in `SHIFT_JIS` `iconv`, an enforced code-health
ratchet (`LIBRARY huge_files` **0**, `validation/code-health-accepted.tsv` **1 row**), leaf FMA tail-call dispatch
with 0 `D-10.68` partial-write findings on both `rustc 1.99.1` and MSRV `1.95.0`, verified density-based THP desktop
memory footprint (`#42`), >93% Zen 1 non-`libm` parity with 0 `INSTR-REGRESS`, and all `_Float128` functions beating
glibc 2.39 by 2.1×–13.5×.

Its full development history is kept in a separate historical repository; references of the
form `liella-historic:<path>` point into it.

| Area | State | Where it is recorded |
|---|---|---|
| Phases 1 to 13 (kernel boundary through remaining services: strings, locale, math, stdio, file system, sockets, name services, processes, signals, threads, time, IPC, ...) | Implemented on `main` and covered by the test gate; see [docs/spec-symbol-gaps.md](docs/spec-symbol-gaps.md) (`cargo xtask symcov`) for every name not yet defined. Every change lands on `main` only after the full test gate (unit and integration tests, conformance programs, static checks and an instruction-count check) passes in CI. | [plan/06-phases](plan/06-phases/00-overview.md), [docs/spec-symbol-gaps.md](docs/spec-symbol-gaps.md) |
| Phase 14, the dynamic loader (`ld-linux`, `dlopen`, `dlmopen`, lazy PLT, TLS descriptors, IFUNC, `LD_AUDIT`, `libthread_db`, ...) | **Substantially complete.** `ld-linux-x86-64.so.2` loads shared objects, finds them by name at start-up, performs lazy PLT (`R_X86_64_JUMP_SLOT`) binding with full `XSAVE`/`XRSTOR` vector state preservation, starts `libc.so.6`, runs constructors and destructors, creates threads with thread-local storage (including `XSAVE`/`XRSTOR` on the dynamic TLSDESC slow path), exports `_r_debug` (`r_debug_extended`), provides `LD_AUDIT` / `DT_AUDIT` / `DT_DEPAUDIT` / `--audit` auditing in isolated namespaces, and implements `dlopen`, `dlmopen`, `dlsym`, `dlvsym`, `dlclose`, `dladdr`, `dladdr1` and `dlinfo`. `LD_PRELOAD` is honoured. Programs linked against the shared `libstdc++.so.6` run, and object, TLS, kept-record and unique-symbol tables scale beyond initial fixed limits. `libthread_db.so.1` lets GDB list threads, inspect backtraces and read TLS on both dynamic and static programs and their core dumps. Zero default dynamic symbols remain missing across `libc.so.6`, `libm.so.6` and `ld-linux-x86-64.so.2`. | [docs/RELEASE-NOTES.md](docs/RELEASE-NOTES.md), [docs/toolchain.md section 8](docs/toolchain.md), [plan phase 14](plan/06-phases/17-phase-14-dynamic-linking.md) |
| Phase 15, legacy tier and binary-compatibility acceptance | **In progress.** All 124 remaining public `@GLIBC_2.x` compatibility symbol versions across `libc.so.6` and `libm.so.6` are closed (`compat-missing-libm.tsv` and public `compat-missing.tsv` are empty); full unmodified-binary corpus acceptance and remaining `s29` legacy stub tests are next. | [plan phase 15](plan/06-phases/18-phase-15-legacy-tier-and.md) |
| Security pass | **Internal audits complete; fuzzing campaign & external review pending.** Multi-pass internal security and correctness audits across the allocator, loader/TLS, threads/sync, numeric formatting/parsing, DNS/NSS, iconv/charmaps, signals and FFI boundaries are complete with all actionable findings fixed (`snapshot-2026-12-31.2`). A 28-target pre-Beta fuzzing campaign and an independent third-party human security audit are still planned. | [plan](plan/06-phases/19-security-pass-after-phase-15.md) |
| Rust `std` programs | **Run under libniji when built with the host toolchain.** Started by libniji's loader on libniji's `libc.so.6`, they run threads, unwind and catch panics, fork, re-execute themselves, do file and environment I/O and exit (the gate's native pass runs every Rust test binary this way; `crates/boundary/tests/std_smoke.rs`). They need the GCC unwinder `libgcc_s.so.1`, which libniji does not ship. Linking a `std` program against libniji itself has not been tried; libniji's own Rust programs are `#![no_std]`. | [docs/toolchain.md section 8](docs/toolchain.md) |
| Performance | Measured against glibc with a micro-benchmark suite (parity per row is the target) and a workload set of real programs. As of `snapshot-2026-12-31.2`: on Skylake-SP `cbench_libm`, leaf FMA tail-call dispatch and MXCSR-free one-pass `f32`/in-place `lgamma` kernels (0 `D-10.68` partial-write findings on `rustc 1.99.1` and MSRV `1.95.0`) leave **zero `f32`/`f64` functions >2.0× glibc** (`erff` **0.491×**, `log1pf` **0.505×**, `erfcf` **0.533×**, `lgammaf` **0.601×**, `hypotf` **0.928×**, `atan2` **0.935×**, `exp` **0.964×**, `log10` **0.975×**, `cos` **1.046×**, `exp10f` **1.058×**, `sin` **1.123×**, `lgamma` **1.197×**, `atan` **1.244×**, `powf` **1.289×**, `expf` **1.313×**, `exp2f` **1.346×**, `exp2` **1.551×**, `sincosf` **1.632×**, `log2` **1.674×**, `asin` **1.742×**, `acos` **1.858×**; complex/Bessel `yn` **1.110×**, `cpow` **1.218×**, `cexp` **1.234×**, `csqrt` **1.285×**, `jn` **1.442×**); on Zen 1 (AVX2/FMA), **>93%** of non-`libm` rows are at parity or faster (median ~0.83× cycles, 0 `INSTR-REGRESS` across 159 gated rows, `towctrans_toupper_utf8` **0.796×**), `malloc_free_16..1024` is at **1.00×** cycles (`0.80–0.82×` instructions, 0/17 `cbench_malloc` rows >1.20×), `strptime_iso` is **0.508×** (2.0× faster than glibc), `long double` special/complex kernels improved 27×–71× (zero non-`_Float128` rows >7× glibc), and all 24 `_Float128` elementary and special functions beat glibc 2.39 by **2.1×–13.5×** in safe `no_std` Rust. Density-based THP heap footprint is verified on a live Xfce 4.20 desktop (`#42` closed). Merge decisions use deterministic counters (instructions, page faults, system calls), never wall time alone. | [benchmarks/progress.md](benchmarks/progress.md), [docs/benchmarks.md](docs/benchmarks.md), [validation/README.md](validation/README.md) (workload gate) |
| Platforms | Linux x86-64 only. Building on Windows is not supported (use WSL or Linux). | [docs/toolchain.md](docs/toolchain.md) |

For exact numbers, run `cargo xtask status` (specified versus implemented tests) and
`cargo xtask symgap` (exported symbols versus the glibc symbol list). Do not read the table
above as a symbol-coverage figure; it is a phase list.

libniji's userspace interface is meant to stay identical to glibc's: it differs only where there
is a very good reason, each difference is listed with its reason in
[docs/differences-from-glibc.md](docs/differences-from-glibc.md), and each comes with a
compatibility option to restore glibc's behaviour unless there is a very good reason not to
([docs/compat-flags.md](docs/compat-flags.md); most options are registered designs, not yet
implemented).

## What is in the repository

* `glibc-functional-spec.md` and `spec/`: the contract, and the ABI data in Appendix C. It is the
  source of truth.
* `csys/`: the C syscall layer, system-call wrappers and the few machine primitives that need
  assembly. No logic.
* `crates/`: the Rust library. Every crate is `#![forbid(unsafe_code)]` except `niji-boundary`,
  which permits `unsafe` only in documented, audited categories (`cargo xtask unsafe-audit`).
* `crates/boundary/src/posix`: the translation layer between C conventions and the Rust library.
* `crates/ld`: the dynamic loader (`ld-linux-x86-64.so.2`) and the `ldconfig` engine; `csys/util/`,
  `crates/ldconfig-bin` and `crates/localedef-bin`: the shipped C library utilities (`gencat`, `getconf`, `getent`,
  `iconv`, `ldconfig`, `ldd`, `locale`, `localedef` — also invoked as `locale-gen`, `update-locale` and
  `validlocale` — `pldd`, `tzselect`, `zdump` and `zic`, plus the `ld.so` command link).
* `implementation-plan.md` and `plan/`: architecture, phases and the decision register.

## Quick start

Linux x86-64 (or WSL), Rust 1.99.1 (the pin; 1.95.0 or newer builds), `cc` and `ar`. From the repository root:

```bash
cargo xtask stubs             # regenerate the test stubs from the spec
cargo xtask so                # build libc.a, libc.so.6, ld.so, the start files and utilities into target/niji/
cargo xtask test              # the full test gate (long; see docs/toolchain.md)
cargo xtask affected --list   # the tests a change can reach (direct tier by default)
cargo xtask affected --run    # run them (one of --list and --run is required)
```

`scripts/dev.sh xtask test` runs the same through a helper script. Every build parameter is in
[docs/toolchain.md](docs/toolchain.md); the ways a program can use libniji are in
[docs/interfaces.md](docs/interfaces.md). To work on the code, start with
[CONTRIBUTING.md](CONTRIBUTING.md) and the code map in [docs/codemap/README.md](docs/codemap/README.md).

## Clean-room record

libniji is developed as a clean room on a best-effort basis, and it was not a perfect one. The
specification was derived from glibc's source and documentation in a session that then went on
to begin the implementation, so no wall separated the two halves for the early phases. On
2026-10-02 the implementing session also read six glibc source files for the printf
registry and, in phase 8, wrote parts of the code from recollection. Nine items were
identified, removed and rewritten in separate sessions from the specification and black-box
observations; phases 1 to 7 were not individually remediated. Since 2026-10-02 glibc source
is not consulted in any form. The full account, the inventory and the remediation are in
[docs/clean-room.md](docs/clean-room.md) and
[plan section 1.4](plan/01-ground-rules.md). The full development history is kept, unscrubbed,
in the historical repository (see Status): the record of what happened is part of the project.
The project makes no claim of purity beyond what that record supports.

## Documentation

* [docs/architecture.md](docs/architecture.md): how the pieces fit together
* [docs/clean-room.md](docs/clean-room.md): the clean-room rules and record
* [docs/benchmarks.md](docs/benchmarks.md): how performance is measured against glibc
* [docs/differences-from-glibc.md](docs/differences-from-glibc.md): deliberate differences
* [docs/interfaces.md](docs/interfaces.md): the four ways into libniji
* [docs/toolchain.md](docs/toolchain.md): build parameters and commands
* [docs/PRINCIPLES.md](docs/PRINCIPLES.md): the design principles and why
* [CONTRIBUTING.md](CONTRIBUTING.md), [AI_POLICY.md](AI_POLICY.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), [SECURITY.md](SECURITY.md)

## AI use

libniji was built using Claude Code and Gemini Neon under the direction of a human maintainer. See
[AI_POLICY.md](AI_POLICY.md).

## License

libniji is licensed under the GNU Lesser General Public License, version 2.1 or (at your option)
any later version (SPDX `LGPL-2.1-or-later`), the same licence as glibc. The full text is in
[LICENSE](LICENSE).

Contributions are accepted under the same licence: by submitting a contribution you license it
under LGPL-2.1-or-later.
