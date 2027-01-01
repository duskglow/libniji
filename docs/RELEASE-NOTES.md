# libniji: release notes

libniji was called Liella until November 2026.

Each section's known limitations are those of its own snapshot; later sections say what was fixed. The newest
snapshot's list is in `snapshot-2027-01-01.1` below.

Changes on `next` since the newest snapshot are one file each in [release-notes.d/](release-notes.d/README.md);
`cargo xtask release-notes` prints them assembled. This file holds released sections only.

## libniji: eighty-first pre-release, 2027-01-01 (`snapshot-2027-01-01.1`)

This is the eighty-first public pre-release. `main` is promoted to commit `72788796`, tagged `snapshot-2027-01-01.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-31.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-31.2).

### Summary

- **Dynamic linker audit interface (`LD_AUDIT`, `DT_AUDIT`, `DT_DEPAUDIT`, `--audit`).**
  - Implemented the `rtld-audit` interface (`la_version`, `la_activity`, `la_objsearch`, `la_objopen`, `la_preinit`,
    `la_symbind64`, and `la_objclose`) in `ld.so`, loading audit modules into isolated namespaces with `AT_SECURE`
    filtering and preserving zero-overhead fast paths when auditing is inactive.
  - Added end-to-end integration tests covering version handshake, object search redirection and skipping,
    eager/lazy/`dlsym` symbol binding redirection and chaining, reentrant `dlopen`/`dlsym` from audit callbacks,
    namespace isolation, and secure-mode filtering (13/13 `ld_audit` tests, 12/12 plants caught).
- **Dynamic `libthread_db.so.1` under GDB and default dynamic symbol closure.**
  - Added a self-relocating bias word to `__niji_thread_db` so `libthread_db.so.1` works identically before and after
    `R_X86_64_RELATIVE` relocation, proving live and core-dump GDB thread listing, backtraces, and TLS inspection on
    both dynamic and static programs.
  - Exported `_dl_mcount`, `_dl_mcount_wrapper`, and `_dl_mcount_wrapper_check` (bringing missing default dynamic
    symbols across `libc.so.6`, `libm.so.6`, and `ld-linux-x86-64.so.2` to **0**).
- **Phase 15 `@GLIBC_2.x` compatibility symbol closure.**
  - Closed all 124 remaining public `@GLIBC_2.x` compat-only symbols across `libm.so.6` (22 symbols including
    `_LIB_VERSION@GLIBC_2.2.5`, `matherr@GLIBC_2.2.5`, and by-value `totalorder*`/`totalordermag*`) and `libc.so.6`
    (102 symbols including `nftw`/`regexec`/`posix_spawn{,p}`/`timer_*`/`lio_listio`/`sched_*affinity`/
    `pthread_*affinity_np`/`quick_exit`, `_res@GLIBC_2.2.5`, and legacy SunRPC/XDR stubs), leaving **0** missing
    public compat rows in `compat-missing.tsv` and `compat-missing-libm.tsv`.
  - Wired initial-thread resolver state through a hidden GOT-resolved `_res@GLIBC_2.2.5` accessor so `__res_state()`,
    `__res_init()`, and legacy `R_X86_64_COPY` relocations share the same 568-byte state, and padded `libc.so.6`'s
    leading read-only metadata segment up to 64 KiB-aligned `.text` (`.niji_hdr_pad`, `D-X.288`) so adding dynamic
    symbols never leaves an unmapped `PT_LOAD` gap.
- **Spec-test burn-down and docs refresh.**
  - Burned down 372 already-implemented pending spec-test stubs across `s02`, `s03`, `s10`, `s16`, `s22`, `s24`, `s27`,
    `s28`, and `s31` (`678` -> `306` pending out of `6,714` specified tests; only 7 non-`s29` pending tests remain).
  - Refreshed the website, `README.md`, benchmark, and release-note docs for `snapshot-2026-12-31.2`.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20270101.1+72788796974d`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20270101.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20270101.1-1.dsc`, with `niji_2.39+niji20270101.1.orig.tar.xz` and
  `niji_2.39+niji20270101.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation on the attached packages | **123/123 pass** (0 fail, 0 not run), total wall time **79.3 min** |
| Configure-probe & header checks | `cdiff` 435 packages / 182,877 probes / 0 noisy / 0 differing; `hdrdiff` 0 headers changed size / 0 removals / 0 added / 0 errors; `plants` 6/6 CAUGHT |
| Layout contracts (`layout/contracts.tsv`) | All 14 contracts hold (zero PT_LOAD gaps with `.niji_hdr_pad`) |
| Code health (`cargo xtask health`) | `ratchet::ENFORCED = true`, `LIBRARY huge_files = 0`, `validation/code-health-accepted.tsv` at 1 row |
| Package build | Clean offline Debian 13 `dpkg-buildpackage` build matching `tools/deb/build.sh` |

### Known limitations

Unchanged from [`snapshot-2026-12-23.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-23.1)
(when `/proc/self/uid_map` is readable, sandboxes that refuse only `/proc/sys/kernel/overflowuid` fall back to
`uid_map` and keep the local time zone; sandboxes that refuse both still fall back to UTC).

## libniji: eightieth pre-release, 2026-12-31 (`snapshot-2026-12-31.2`)

This is the eightieth public pre-release. `main` is promoted to commit `744dcaf4`, tagged `snapshot-2026-12-31.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-31.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-31.1).

### Summary

- **Last `libm` `f32`/`f64` parity holdouts (zero `f32`/`f64` functions left `>2.0×` glibc 2.39).**
  - Moved `expf`, `exp2f`, `exp10f`, `log1pf`, `sincosf`, `erff`, and `erfcf` to leaf FMA/SSE2 MXCSR-free one-pass
    entries and `lgammaf`/`lgamma` to leaf in-place entries storing `signgam` directly, while preventing constant
    folding on the `erff`/`erfcf` saturation paths so all four rounding modes and `FE_INEXACT` are preserved.
  - Tightened remaining `f64` holdouts (`exp2`/`exp10` parallel argument reduction, `log2` Fast2Sum folding, `tan`
    single overlapped reciprocal with direct Ziv test, branchless 33-entry Taylor `asin`/`acos`, and division-free
    residual `hypot`), verified with **0** `D-10.68` partial-write findings under both `rustc 1.99.1` and MSRV
    `rustc 1.95.0` full release builds and 13/13 plants caught.
  - Live idle Skylake-SP `cbench_libm` ratios vs `glibc 2.39`:
    - `erff`: **1.727× → 0.491×** | `log1pf`: **1.856× → 0.505×** | `erfcf`: **1.860× → 0.533×**
    - `lgammaf`: **2.392× → 0.601×** | `lgamma`: **1.969× → 1.197×**
    - Also `tanf` **0.423×**, `ynf` **0.478×**, `tgammaf` **0.515×**, `exp10f` **1.058×**, `expf` **1.313×**,
      `exp2f` **1.346×**, `sincosf` **1.632×**.
- **Thread lifecycle and `pthread` synchronization correctness.**
  - Held the thread list lock atomically across lookup, validation, join/detach state transitions, reclaim-token
    acquisition, and unlinking, closing concurrent `finish`/`join`/`detach` descriptor-leak and use-after-free races
    while preserving `D-22.26` timed-join semantics.
  - Implemented `pthread_cond_destroy` / `cnd_destroy` (`EBUSY` while un-signalled waiters remain; safe draining of
    woken waiters and active signallers after broadcast without changing `pthread_cond_t`/`cnd_t` ABI layout),
    clamped `Cond::wait` wakeup accounting on rollback/error paths so racing signals cannot strand subsequent waiters,
    upgraded `Sem::post`/`Sem::wait` to `SeqCst` Dekker ordering for weak memory models, and rejected
    `pthread_barrier_init` counts `>= 0x8000_0000` with `EINVAL` while keeping the outbound flag live across the final
    wake.
- **Dynamic loader search-list, TLS alignment, and `ldconfig` fixes.**
  - Refused CWD (`.`) expansion on empty search lists (`LD_LIBRARY_PATH=""`, `--library-path ""`, `DT_RPATH=""`,
    `DT_RUNPATH=""`) while preserving `":"` CWD search, non-empty `LD_LIBRARY_PATH` priority over pinned sonames, and
    all `AT_SECURE` protections.
  - Replaced Variant I static-TLS `off.checked_sub(r)` with modular alignment padding (`p_vaddr % p_align > off` no
    longer spuriously overflows), encoded alignment remainders in dynamic on-demand TLS blocks so allocation and free
    preserve `(block % align) == (p_vaddr % align)` and recover the exact page span, used `own_lib_in` for
    `RTLD_DI_SERINFO` under non-root prefixes, and added `O_EXCL` to `ldconfig`'s temporary replacement file creation.
- **Numeric formatting and parsing precision/fenv fixes.**
  - Bounded `strfrom*` precision to `i32::MAX`, replaced overflowing `i64` precision arithmetic in `format.rs` with
    checked/saturating `usize`/`i64` operations, and made `Bounded::repeat` `O(1)` once full so huge precisions into
    small buffers complete immediately without overflow or CPU spin.
  - Gated Clinger's hardware FP fast path in `parse_float_head` behind `token_complete`, preventing incomplete 64-byte
    heads from polluting `MXCSR` `FE_INEXACT` on exact values split across the head boundary.
- **Heap, `nscache`, DNS, `iconv`, signal, and charmap hardening.**
  - Re-verified `R_OWNER` after pinning `R_REMOTE` in `Heap::free_remote`, re-statted tracked files inside the
    `NsCache::validate` write locks before comparing identities, paired `Release`/`Acquire` ordering for NUMA topology
    publication, and capped DNS `name::unpack` compression-pointer hops at 128.
  - Mixed additional non-clock entropy into the resolver's `getrandom` fallback, capped parsed `resolv.conf`
    `nameserver`/`search`/`sortlist` entries, documented the allocation-free 64-byte per-character `//TRANSLIT`
    staging cap (`D-6.14`, new row in `docs/differences.d/`), enforced `len < 1 << 62` explicitly in `heap/large.rs`,
    documented the XDR caller-buffer ownership contract, fixed `psiginfo` inclusive `SIGRTMAX` range checking, and
    widened charmap range wrap checking to `u64`.
- **Website and documentation refresh.**
  - Rolled snapshots `2026-12-29.2` through `2026-12-31.1` into docs and `libniji.org`, and added `--check` and
    `--out=DIR` flags to `website/build.py`.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261231.2+744dcaf4c0b3`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261231.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261231.2-1.dsc`, with `niji_2.39+niji20261231.2.orig.tar.xz` and
  `niji_2.39+niji20261231.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation on the attached packages | **123/123 pass** (0 fail, 0 not run), total wall time **77.8 min** |
| Configure-probe & header checks | `cdiff` 437 packages / 183,016 probes / 0 noisy; `hdrdiff` 0 removals / 0 added / 0 errors; `plants` 6/6 CAUGHT |
| `D-10.68` `partial-write` audit | **0 findings** on both pinned `rustc 1.99.1` and MSRV `rustc 1.95.0` release builds |
| Code health (`cargo xtask health`) | `ratchet::ENFORCED = true`, `LIBRARY huge_files = 0`, `validation/code-health-accepted.tsv` at 1 row |
| Package build | Clean offline Debian 13 `dpkg-buildpackage` build matching `tools/deb/build.sh` |

### Known limitations

Unchanged from [`snapshot-2026-12-23.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-23.1)
(when `/proc/self/uid_map` is readable, sandboxes that refuse only `/proc/sys/kernel/overflowuid` fall back to
`uid_map` and keep the local time zone; sandboxes that refuse both still fall back to UTC).

## libniji: seventy-ninth pre-release, 2026-12-31 (`snapshot-2026-12-31.1`)

This is the seventy-ninth public pre-release. `main` is promoted to commit `881ee7f0`, tagged `snapshot-2026-12-31.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-30.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-30.1).

### Summary

- **`<sched.h>` unconditional `__CPU_SETSIZE` ([#64](https://github.com/duskglow/libniji/issues/64), `ucx`).**
  - Defined `__CPU_SETSIZE` unconditionally as `1024` in `<sched.h>` (guarded by `#ifndef __CPU_SETSIZE`, while keeping
    `CPU_SETSIZE` under `_GNU_SOURCE`).
- **Standalone `<bits/types/struct_iovec.h>` ([#65](https://github.com/duskglow/libniji/issues/65), `libfabric`).**
  - Added and shipped `<bits/types/struct_iovec.h>` (promoted under `D-X.189` / `R-H3`) in both `libc6-dev` and
    `niji6-dev` so code including `<bits/types/struct_iovec.h>` directly receives `struct iovec` and `__iovec_defined`
    cleanly standalone and in any include order alongside `<stddef.h>`, `<sys/uio.h>`, and `<sys/socket.h>`.
- **`__FDS_BITS(set)` across `<sys/select.h>` and sibling `fd_set` headers ([#66](https://github.com/duskglow/libniji/issues/66), `xterm` / `<X11/Xpoll.h>`).**
  - Defined `__FDS_BITS(set)` as `((set)->fds_bits)` inside the `fd_set` guard across `<sys/select.h>` and all six
    sibling `fd_set` headers (`<sys/types.h>`, `<sys/time.h>`, `<stdlib.h>`, `<sys/procfs.h>`, `<utmp.h>`,
    `<utmpx.h>`) so `<X11/Xpoll.h>` accesses `fds_bits` cleanly under `-D_DEFAULT_SOURCE -D_XOPEN_SOURCE=700`.
- **Leaf FMA tail-call dispatch, `D-10.68` partial-write cleanup, and `asin`/`acos` tightening (zero `f64` elementary
  functions left `>2.0×`).**
  - Refactored all 32 FMA-dispatched `libm` entries to tail-jump directly from the exported symbol into call-free
    `#[target_feature(enable = "fma")]` leaf kernels (eliminating the SSE2-to-FMA stack frame, XMM spills, call/ret
    round-trip, and `Option` discriminant check), switched `fpregs::mxcsr()` and `fpregs::x87_cw()` to `MaybeUninit` to
    drop redundant zero-initialization before `stmxcsr`/`fnstcw`, parallelized `invtrig::asin_r_eval`, and simplified
    `asin_s2l_fma` to a single `rcpss` residual step.
  - Eliminated all 18 `D-10.68` SSE/AVX partial-register write findings on `libm` hot paths via bit-bias
    integer-to-float conversion (`i64_to_f64_exact`) and input+output pinned `sqrtsd_packed` — **0 findings** on both
    pinned `rustc 1.99.1` and MSRV `rustc 1.95.0` release builds.
  - Skylake-SP `cbench_libm` ratios vs `glibc 2.39` (**zero `f64` elementary functions left `>2.0×`**):
    - `asin`: **2.47× → 1.742×**; `acos`: **2.25× → 1.858×**
    - `exp2`: **1.86× → 1.551×**; `log2`: **1.92× → 1.674×**; `powf`: **1.51× → 1.289×**
    - `cos`: **1.45× → 1.046×**; `sin`: **1.123×**; `atan`: **1.244×**
    - `exp`: **0.964×**; `log10`: **0.975×**; `atan2`: **0.935×**; `hypotf`: **0.928×** (all faster than glibc)
    - Complex and Bessel: `yn` **1.110×**, `cpow` **1.218×**, `cexp` **1.234×**, `csqrt` **1.285×**, `jn` **1.442×**
- **Final huge-file splits (`LIBRARY huge_files` 3 → 0).**
  - Split the last three `>2,000`-line library files (`crates/core/src/printf.rs`, `crates/rt/src/heap.rs`, and
    `crates/boundary/src/sys.rs`) into cohesive directory submodules (every resulting file under 810 code lines),
    bringing `LIBRARY huge_files` to **0** across the workspace with zero behaviour change.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261231.1+881ee7f091b4`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261231.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261231.1-1.dsc`, with `niji_2.39+niji20261231.1.orig.tar.xz` and
  `niji_2.39+niji20261231.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation on the attached packages | **123/123 pass** (0 fail, 0 not run), total wall time **77.2 min** |
| `D-10.68` `partial-write` audit | **0 findings** on both pinned `rustc 1.99.1` and MSRV `rustc 1.95.0` release builds |
| Code health (`cargo xtask health`) | `ratchet::ENFORCED = true`, `LIBRARY huge_files = 0`, `validation/code-health-accepted.tsv` at 1 row |
| Package build | Clean offline Debian 13 `dpkg-buildpackage` build matching `tools/deb/build.sh` |

### Known limitations

Unchanged from [`snapshot-2026-12-23.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-23.1)
(when `/proc/self/uid_map` is readable, sandboxes that refuse only `/proc/sys/kernel/overflowuid` fall back to
`uid_map` and keep the local time zone; sandboxes that refuse both still fall back to UTC).

## libniji: seventy-eighth pre-release, 2026-12-30 (`snapshot-2026-12-30.1`)

This is the seventy-eighth public pre-release. `main` is promoted to commit `324a3a8d`, tagged `snapshot-2026-12-30.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-29.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-29.2).

### Summary

- **`<termios.h>` unconditional `__MAX_BAUD` ([#62](https://github.com/duskglow/libniji/issues/62), `picocom`).**
  - Defined `__MAX_BAUD` unconditionally as `B4000000` (guarded by `#ifndef __MAX_BAUD`) so `<termios.h>`,
    `<sys/termios.h>`, `<termio.h>`, and `<pty.h>` expose it across all feature-test modes.
- **x86-64 `<signal.h>` XSAVE signal-frame structs ([#63](https://github.com/duskglow/libniji/issues/63), `sbcl`).**
  - Defined `struct _fpx_sw_bytes`, `struct _xsave_hdr`, `struct _ymmh_state`, and `struct _xstate` under
    `#if defined __USE_MISC` in `<signal.h>` matching the Linux x86-64 signal-frame ABI layout while staying hidden in
    strict ISO C, POSIX, and X/Open modes.
- **Built-in `SHIFT_JIS` `iconv` codec (`dolphin-emu`).**
  - Registered `SHIFT_JIS`, `SHIFT-JIS`, `SJIS`, `CSSHIFTJIS`, and `MS_KANJI` as built-in `iconv` names reusing the
    existing JIS X 0208 tables with **0 added `.rodata` bytes**, so `iconv_open("SJIS", "UTF-8")` works without an
    external charmap file.
  - Matches all **30,770** lines of the glibc 2.39 `iconv_codespace` suite (7,070 decoded sequences, 7,203 encodable
    code points including `0x5C` → `U+00A5` and `0x7E` → `U+203E`, invalid sequences, `//IGNORE` skip lengths, and
    `//TRANSLIT` block hashes) and added `SHIFT_JIS` to the codespace gate.
- **Remaining `libm` and Unicode case-mapping parity floor (`PERF-PARITY-FINAL-FLOOR`).**
  - Replaced branchy Latin-1 `to_upper`/`to_lower` fast paths with branchless const Latin-1 lookup tables
    (`towctrans_toupper_utf8` **1.42× → 0.796×** vs `glibc 2.39`).
  - Added MXCSR-free one-pass kernels for `hypotf` (**1.87–2.06× → 1.157×**), `sinf`, and `cosf`, FMA-dispatched `powf`
    (**1.83× → 1.507×**), a branched `|x| <= 0.5` / half-angle Chebyshev kernel for `asin`/`acos`, a direct 1-division
    `|x| > 1` phase for `atan`, and shorter critical paths in `exp2`, `log2`, and `sin`/`cos`.
- **Huge-file structural splits (`code-health-accepted.tsv` 4 → 1, `LIBRARY huge_files` 7 → 3).**
  - Split six `>2,000`-line library modules (`stdio_compat.rs`, `ld/elf.rs`, `ld/dlopen.rs`, `pattern/wordexp.rs`,
    `boundary/conv.rs`, and `boundary/stdio.rs`) into cohesive directory submodules with zero behaviour change.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261230.1+324a3a8d3a34`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261230.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261230.1-1.dsc`, with `niji_2.39+niji20261230.1.orig.tar.xz` and
  `niji_2.39+niji20261230.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

## libniji: seventy-seventh pre-release, 2026-12-29 (`snapshot-2026-12-29.2`)

This is the seventy-seventh public pre-release. `main` is promoted to commit `cb0dba74`, tagged `snapshot-2026-12-29.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-29.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-29.1).

### Summary

- **`<regex.h>` pre-defined `_REGEX_H` ([#58](https://github.com/duskglow/libniji/issues/58), `gtkwave`).**
  - Guarded `<regex.h>` with `#if !defined __NIJI_H_regex_h && !defined _REGEX_H` so translation units that pre-define
    `_REGEX_H` (such as bundled regex headers) skip libniji's `<regex.h>` declarations while preserving their own
    `_REGEX_H` definition; normal `<regex.h>` and `<re_comp.h>` inclusion still defines `_REGEX_H 1`.
- **`<stdlib.h>` `at_quick_exit` / `quick_exit` in C++11+ ([#59](https://github.com/duskglow/libniji/issues/59),
  `snapper`) and C++17+ `__USE_ISOC11`.**
  - Exposed `at_quick_exit` and `quick_exit` under `__USE_ISOC11 || __USE_ISOCXX11` so C++11/C++14 units compiling
    `<cstdlib>` with `_POSIX_C_SOURCE=200809L` and `#undef _GNU_SOURCE` see both declarations without over-exposing
    C11-only `aligned_alloc` in C++11/14.
  - Enabled `__USE_ISOC11` for C++17 and later (`__cplusplus >= 201703L`) in `<features.h>` without requiring
    `_GNU_SOURCE`, exposing `aligned_alloc`, `timespec_get`, and `TIME_UTC` in C++17/20/23 while leaving C++98/11/14
    unchanged.
- **Core Bessel and complex `libm` holdouts.**
  - Added plain-`f64` Ziv first tiers for `jnf`/`ynf`/`cpowf`, single-recurrence Tier-1 `jn`/`yn` with parallel
    double-double kernels, FMA-dispatched `csqrt` (with an aspect-ratio underflow window guard so extreme normal inputs
    never leak `FE_UNDERFLOW`), Tier-1 `cexp`, and FMA in-place `cpow`: `ynf` **0.48×**, `jnf` **0.58×**, `cpowf`
    **1.15×**, `yn` **1.33×**, `cexp` **1.56×**, `cpow` **1.57×**, `csqrt` **1.63×**, `jn` **1.88×** vs `glibc 2.39`.
- **Code-health ratchet enforced (`D-X.233`).**
  - Tagged all remaining library memo statics and tier-named functions (`MEMO(...)` / `TIER(...)`), cleared remaining
    restating comments and unreasoned `#[allow]` sites, burned `validation/code-health-accepted.tsv` down from **344 →
    4** rows, and flipped `xtask/src/health/ratchet.rs::ENFORCED = true` so per-site code-health regressions fail CI.
  - Kept COMDAT-grouped (`SHT_GROUP`) start-up `.data.rel.ro` sections in the single RELRO cluster archive member so
    thin-LTO builds keep `RELRO_HEAD` page-aligned.
- **6-shard cross-host snapshot `cdiff` rebalancing.**
  - Split snapshot configure-diff (`cdiff`) from 4 shards to 6 shards across Skylake-SP and Zen 1 with a gather step
    before merging, cutting snapshot validation wall time from **88.8 min → 80.0 min**.
- **Downstream Yohane Linux milestone.**
  - Validated across **31,144 binaries in 19,139/19,139 source packages** (**50.9%** of Devuan Excalibur sources,
    **44.8%** of total binaries, **96.9%** of compiled sources unpatched).

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261229.2+cb0dba742427`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261229.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261229.2-1.dsc`, with `niji_2.39+niji20261229.2.orig.tar.xz` and
  `niji_2.39+niji20261229.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

## libniji: seventy-sixth pre-release, 2026-12-29 (`snapshot-2026-12-29.1`)

This is the seventy-sixth public pre-release. `main` is promoted to commit `2c1dbc92`, tagged `snapshot-2026-12-29.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-28.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-28.1).

### Summary

- **`gencat` whitespace-only lines ([#55](https://github.com/duskglow/libniji/issues/55), `fluxbox`).**
  - `gencat` now ignores lines consisting solely of POSIX `<blank>` characters (`' '` and `'\t'`) without emitting
    `malformed line ignored` or exiting `1`, while preserving column-1 directive/message parsing, line numbers,
    malformed-line diagnostics, and `$ codeset=` handling across single-byte and multibyte encodings.
- **`<fnmatch.h>` `FNM_CASEFOLD` under `-std=c11 -pthread` ([#56](https://github.com/duskglow/libniji/issues/56), `labwc`).**
  - Made `<fnmatch.h>` standalone (no longer implicitly pulling in `<features.h>`'s internal macros, matching
    `glibc 2.39`) and tracked `__NIJI_POSIX_RT_BELOW2` in `<features.h>` so `FNM_FILE_NAME`, `FNM_LEADING_DIR`,
    `FNM_CASEFOLD`, and `FNM_EXTMATCH` stay visible under `-std=c11 -pthread` both standalone and after prior
    standard headers, while strict `-D_POSIX_C_SOURCE >= 2` continues to hide them.
- **`<link.h>` `_DYNAMIC` declaration ([#57](https://github.com/duskglow/libniji/issues/57), `gnome-shell`).**
  - Declared `extern ElfW(Dyn) _DYNAMIC[];` with C linkage in `<link.h>` after `ElfW(type)`.
- **Final non-`libm` performance tail (`strptime`, `strspn`, `memrchr`, `towctrans`, `wordexp`).**
  - Direct NUL-terminated cursor parser + 32-bit calendar arithmetic in `strptime`/`strptime_l`, SSE4.2 `pcmpistri`
    fast entry for `strspn` (lazily probed on first call), Latin-1 ALU fast paths for `unicode::to_upper`/`to_lower`
    (`towctrans`), AVX2 + `lzcnt` short head for `memrchr`, and direct single-`ParamSpec` emission in `wordexp`.
  - Zen 1 cycle ratios vs `glibc 2.39` (zero `INSTR-REGRESS`, all 14 layout contracts holding):
    - `cbench_time/strptime_iso`: **2.510× → 0.508×** (4.85× faster; **2.0× faster than glibc**)
    - `cbench_time/strptime_tail200`: **3.248× → 0.635×** (4.83× faster)
    - `cbench_opt/strptime_tail200`: **3.272× → 0.658×** (4.95× faster)
    - `cbench_opt/strspn_tail4000`: **1.729× → 0.891×** (1.94× faster)
    - `cbench_opt/wordexp_param_forms`: **1.214× → 0.912×** (1.31× faster)
    - `cbench_hot/memrchr_64`: **1.599× → 0.990×** (1.60× faster)
    - `cbench_hot/memrchr_64_hit`: **1.496× → 1.100×** (1.36× faster)
    - `cbench_locale/towctrans_tolower_utf8`: **1.694× → 1.135×** (1.48× faster)
- **Faster `cargo xtask static` (`M11`).**
  - Added a scoped read-only repository walk/read/derived cache, pure-Rust FIPS 180-4 SHA-256, targeted
    `machine-exports` checking, and heavy-first scheduling with deterministic failure order, cutting `cargo xtask
    static` by ~2× wall time (−56% user CPU, −76% kernel sys CPU).

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261229.1+2c1dbc9248e6`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261229.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261229.1-1.dsc`, with `niji_2.39+niji20261229.1.orig.tar.xz` and
  `niji_2.39+niji20261229.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation against `snapshot-2026-12-28.1` on the attached packages | 119/120 pass, 0 not run; 1 expected advisory `hdrdiff` (`<fnmatch.h>` no longer leaks internal `<features.h>` `__*` macros after `#56`; 0 public identifiers removed) |
| Configure comparison against stock (`cdiff`, 4-way sharded) | 436 packages, 182,504 probes, 0 noisy, **0 differing** — zero new differences vs `snapshot-2026-12-28.1` |
| Start-up counters (Zen 1 and Skylake-SP) | Identical page faults (`pie0` 37, `pie3` 50, `res0` 40); +28/+31 user instructions (+0.026%) from new `strspn`/`memrchr` dispatch metadata |
| Debian/Devuan package lint, coexist proof, binNMU, and `rustc-web` proofs | All pass (`bad=0`); `dpkg-buildpackage` matches `tools/deb/build.sh` byte-for-byte |
| `ystage2` (Perl + header/socket probes) | Matches stock (`sock ok=1`, `perl rc=0`, 7 perl debs, `mmdebstrap=0`) |

### Known limitations

Unchanged from [`snapshot-2026-12-23.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-23.1)
(when `/proc/self/uid_map` is readable, sandboxes that refuse only `/proc/sys/kernel/overflowuid` fall back to
`uid_map` and keep the local time zone; sandboxes that refuse both still fall back to UTC).

## libniji: seventy-fifth pre-release, 2026-12-28 (`snapshot-2026-12-28.1`)

This is the seventy-fifth public pre-release. `main` is promoted to commit `c06c9271`, tagged `snapshot-2026-12-28.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-27.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-27.1).

### Summary

- **192-bit fixed-point `_Float128` special functions (all 10 remaining `>2×` rows closed).**
  - Added clean-room, safe (`#![forbid(unsafe_code)]`), `no_std`, stack-only 192-bit fixed-point Ziv fast paths in
    `crates/math/src/special/f128*.rs` for `erff128`, `erfcf128`, `tgammaf128`, `lgammaf128` (shared with
    `lgammaf128_r`), `j0f128`, `j1f128`, `jnf128`, `y0f128`, `y1f128`, and `ynf128`, falling back to 384-bit
    multiprecision on boundary ties and special values across all four IEEE rounding modes.
  - Every `_Float128` special function now beats `glibc 2.39` on Zen 1 by **2.1×–6.8×**, leaving **zero `_Float128`
    functions above `2×` glibc** anywhere in the repository:
    - `erff128`: **12.11× → 0.148×** (63× faster; 6.8× faster than glibc)
    - `erfcf128`: **11.82× → 0.155×** (63× faster; 6.4× faster than glibc)
    - `lgammaf128`: **8.57× → 0.255×** (34× faster; 3.9× faster than glibc)
    - `jnf128`: **2.47× → 0.278×** (8.9× faster; 3.6× faster than glibc)
    - `j1f128`: **5.49× → 0.298×** (18× faster; 3.4× faster than glibc)
    - `j0f128`: **5.55× → 0.307×** (18× faster; 3.3× faster than glibc)
    - `tgammaf128`: **15.41× → 0.439×** (36× faster; 2.3× faster than glibc)
    - `ynf128`: **7.87× → 0.475×** (16× faster; 2.1× faster than glibc)
    - `y1f128`: **16.02× → 0.476×** (34× faster; 2.1× faster than glibc)
    - `y0f128`: **16.12× → 0.479×** (34× faster; 2.1× faster than glibc)
- **Density-based THP promotion and pre-discard demotion for heap segments ([#42](https://github.com/duskglow/libniji/issues/42) P4).**
  - Completed the final item (P4) of `docs/plans/MEM-FOOTPRINT.md`: heap segments continue to map with
    `MADV_NOHUGEPAGE` (preserving start-up and sparse-heap memory footprint with zero extra faults), promote an
    aligned 2 MiB 8-slab group via `MADV_HUGEPAGE` only once all 8 slabs are owned and at least 75% dense (checked
    strictly off the `malloc`/`free` hot paths), and demote (`MADV_NOHUGEPAGE`) strictly before any `MADV_DONTNEED`
    slab discard in both `release_slab` and `malloc_trim` so `khugepaged` never refills discarded ranges under THP
    `always`.
- **Full `XSAVE`/`XRSTOR` vector preservation on the dynamic TLSDESC slow path.**
  - Upgraded `niji_machine_ld_tlsdesc_dynamic` in `csys/src/machine/tlsdesc.S` to probe and cache OSXSAVE component
    mask (`0xe7`: x87, SSE, AVX `ymm0–15`, AVX-512 `zmm0–31` and `k0–k7`) and 64-byte-aligned save-area size,
    preserving full vector state across on-demand `-mtls-dialect=gnu2` TLS resolution while keeping clean
    `fxsave64`/`fxrstor64` fallback when OSXSAVE is disabled and CET `endbr64` prologues intact.
- **Proactive header `__USE_*` macro parity (98.5% burn-down: 4,033 → 61 known rows, 16 → 0 include errors).**
  - Added sound cross-column `__USE_*` nesting (`CROSS_IMPLIES`), automatic function-typedef guard conjunction
    (`fn_cond`), generalized `__USE_*` tie-breaking (`<fnmatch.h>` `FNM_NOSYS`, `<signal.h>` `ucontext_t`),
    full-domain target-visibility guards for conditional macro aliases (`<limits.h>` `_XOPEN_IOV_MAX`), and template
    cleanups (`<netinet/if_ether.h>`, `<sched.h>`, `<sys/time.h>`, `<netinet/in.h>`, `<uchar.h>`, `<pthread.h>`,
    `<stdio.h>`, `<sys/resource.h>`).
  - All 16 headers that previously failed to compile under standalone program `#define __USE_GNU`/`__USE_MISC` now
    compile cleanly, with zero unintended removals or additions across all regenerated public headers.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261228.1+c06c9271964f`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261228.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261228.1-1.dsc`, with `niji_2.39+niji20261228.1.orig.tar.xz` and
  `niji_2.39+niji20261228.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation against `snapshot-2026-12-27.1` on the attached packages | 120/120 steps pass (0 fail, 0 not run); `hdrdiff` rc=0 (0 removals, 0 unintended additions across 103 updated headers) |
| Configure comparison against stock (`cdiff`, 4-way sharded) | 437 packages, 183,016 probes, 0 noisy, 1 standing timing row (`A-66`) — zero new differences vs `snapshot-2026-12-27.1` |
| Start-up counters (Zen 1 and Skylake-SP) | Identical `instr_min` and page faults (`pie0` 37, `pie3` 50, `res0` 40) across both architectures |
| Debian/Devuan package lint, coexist proof, binNMU, and `rustc-web` proofs | All pass (`bad=0`); `dpkg-buildpackage` matches `tools/deb/build.sh` byte-for-byte |
| `ystage2` (Perl + header/socket probes) | Matches stock (`sock ok=1`, `perl rc=0`, 7 perl debs, `mmdebstrap=0`) |

## libniji: seventy-fourth pre-release, 2026-12-27 (`snapshot-2026-12-27.1`)

This is the seventy-fourth public pre-release. `main` is promoted to commit `7a0f68ed`, tagged `snapshot-2026-12-27.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-26.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-26.3).

It is published for Yohane Linux, which ships its own build of libniji from the source package. It fixes three
package-build compatibility issues ([`#52`](https://github.com/duskglow/libniji/issues/52) `gencat` legacy codesets
for `fluxbox`, [`#53`](https://github.com/duskglow/libniji/issues/53) `<wchar.h>` feature-test guard for `xaw3d`, and
[`#54`](https://github.com/duskglow/libniji/issues/54) `setvbuf` on unseekable pipe streams for `gcl27`), eliminates
the final two `snprintf` instruction budget regressions (**0 `INSTR-REGRESS`** across all 159 gated rows), and
extends 192-bit fixed-point Ziv kernels to 14 `_Float128` elementary math functions — delivering **30×–85× speedups**
and beating `glibc 2.39` by **6× to 13.5×** across every one of them.

### Summary

- **`gencat` legacy `$ codeset=` support (`#52`, `fluxbox`).**
  - `gencat` now parses `$ codeset=<name>` directives before the first message line and decodes input characters,
    escape sequences, quotes, octal escapes, and multibyte-safe line continuations (including `0x5c` trail bytes in
    CP932/BIG5) via `iconv` rather than assuming UTF-8 / host `LC_CTYPE`.
  - Declared codeset bytes are preserved in compiled catalogs regardless of `LC_ALL` (and transcoded cleanly across
    multi-input files with differing codesets), covering `CP1251`, `ISO-8859-1/2/15`, `KOI8-R`, `EUC-JP`, `CP932`,
    `BIG5`, `GB18030`, and `UTF-8`.
- **`<wchar.h>` legacy XPG4 `<wctype.h>` visibility guard (`#53`, `xaw3d`).**
  - Fixed a column-order tie-break in the header generator so `<wchar.h>` guards its legacy XPG4 `isw*`/`tow*`
    declarations with `&& !defined __USE_MISC`, matching glibc 2.39 when `_XOPEN_SOURCE` is combined with
    `_BSD_SOURCE`/`_SVID_SOURCE`/`_DEFAULT_SOURCE` while keeping pure X/Open and all `<wctype.h>` modes intact.
- **`setvbuf(fp, NULL, _IONBF, 0)` on unseekable read streams (`#54`, `gcl27`).**
  - When flushing a reading stream hits `ESPIPE` on a `popen()` pipe or unseekable cookie stream, `setvbuf` now purges
    unread buffered input and wide pushback and detaches the caller-owned buffer cleanly, returning `0` instead of
    `EINVAL` while preserving seekable-file repositioning and invalid-mode `EINVAL` checks.
- **Zero instruction-budget regressions across the repository (`snprintf` hot paths).**
  - Streamlined `render_simple`, `simple_conv`, `plan_long`, and `ToBuffer` (direct 1-byte `put_one`, 1- and 2-byte
    post-integer literal coalescing, inline 0..2-byte gap scanning before `memchr`), bringing the final two `snprintf`
    rows well below budget and beating `glibc 2.39` on both cycles and instructions: `snprintf_ls_line` **2,532 →
    2,259** instr (**0.721×** glibc cycles), `snprintf_s_d_colon` **1,016 → 851** instr (**0.841×** cycles),
    `fprintf_du_line` **832 → 820** instr (**0.926×** cycles), `fprintf_d` **579** instr (**0.734×** cycles).
- **192-bit fixed-point `_Float128` elementary math (`exp2f128`..`cbrtf128`, 14 functions).**
  - Extended the safe `no_std` 192-bit fixed-point Ziv kernels in `wide_int::quad` to all 14 remaining `_Float128`
    elementary functions (`log2f128`, `log10f128`, `log1pf128`, `exp2f128`, `exp10f128`, `expm1f128`, `powf128`,
    `sinhf128`, `coshf128`, `tanhf128`, `asinhf128`, `acoshf128`, `atanhf128`, `cbrtf128`), falling back to 384-bit
    multiprecision on special values, exact powers/cubes, or boundary ties.
  - Zen 1 speedups vs `glibc 2.39`: `log10f128` **13.07× → 0.155×** (84.5× faster; 6.5× faster than glibc), `log2f128`
    **14.45× → 0.172×** (84.3× faster), `log1pf128` **11.14× → 0.143×** (77.9× faster), `powf128` **7.06× → 0.099×**
    (71.9× faster; **10.1× faster than glibc**), `atanhf128` **9.17× → 0.137×** (66.9× faster), `acoshf128` **9.03× →
    0.144×**, `asinhf128` **8.12× → 0.152×**, `exp2f128` **5.79× → 0.132×**, `exp10f128` **3.22× → 0.074×** (**13.5×
    faster than glibc**), `expm1f128` **5.13× → 0.122×**, `tanhf128` **5.84× → 0.144×**, `coshf128` **6.75× → 0.167×**,
    `sinhf128` **5.23× → 0.154×**, `cbrtf128` **4.96× → 0.166×**.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261227.1+7a0f68ede0fd`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261227.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261227.1-1.dsc`, with `niji_2.39+niji20261227.1.orig.tar.xz` and
  `niji_2.39+niji20261227.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation against `snapshot-2026-12-26.3` on the attached packages | 120/120 steps pass (0 fail, 0 not run); `hdrdiff` rc=0 (0 removals, 1 header updated for `#53`) |
| Configure comparison against stock (`cdiff`, 4-way sharded) | 435 packages, 162,947 probes, 0 noisy, **0 differing** — zero new differences vs `snapshot-2026-12-26.3` |
| Start-up counters (Zen 1 and Skylake-SP) | Identical `instr_min` and page faults (`pie0` 37, `pie3` 50, `res0` 40) across both architectures |
| Debian/Devuan package lint, coexist proof, binNMU, and `rustc-web` proofs | All pass (`bad=0`); `dpkg-buildpackage` matches `tools/deb/build.sh` byte-for-byte |
| `ystage2` (Perl + header/socket probes) | Matches stock (`Failed 4 tests out of 2742, 99.85% okay`, identical non-root ICMP skips) |

## libniji: seventy-third pre-release, 2026-12-26 (`snapshot-2026-12-26.3`)

This is the seventy-third public pre-release. `main` is promoted to commit `77662ddc`, tagged `snapshot-2026-12-26.3`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-26.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-26.2).

It is published for Yohane Linux, which ships its own build of libniji from the source package. It fixes all three
`criu 4.1.1-1` header issues ([`#49`](https://github.com/duskglow/libniji/issues/49),
[`#50`](https://github.com/duskglow/libniji/issues/50), and [`#51`](https://github.com/duskglow/libniji/issues/51)),
eliminates the last five >10× non-`_Float128` `libm` cliffs (`cpowl`, `clogl`, `cexpl`, `csqrtl`, `hypotl`), and
delivers major instruction reductions in `printf` and `regex` while tightening release hot-text windows for
multi-threaded `fork`.

### Summary

- **CRIU header parity (`#49`, `#50`, `#51`).**
  - **`#49` (UAPI macro token spellings):** Updated `FP_XSTATE_MAGIC1` (`0x46505853U`), `FP_XSTATE_MAGIC2`
    (`0x46505845U`), `FP_XSTATE_MAGIC2_SIZE` (`sizeof(FP_XSTATE_MAGIC2)`), and `F_SEAL_SEAL`..`F_SEAL_EXEC`
    (`0x0001`..`0x0020`) in `spec/abi/macro-spellings.tsv` and regenerated `<signal.h>`, `<fcntl.h>`, `<sys/file.h>`,
    and `<sys/pidfd.h>` so re-definitions alongside kernel UAPI headers (`<asm/sigcontext.h>`, `<linux/fcntl.h>`) pass
    ISO C 6.10.3 under `-Werror`.
  - **`#50` (`<sys/ptrace.h>`):** Added the 24-byte `struct __ptrace_rseq_configuration` alongside
    `PTRACE_GET_RSEQ_CONFIGURATION` and added `enum __ptrace_peeksiginfo_flags` (`PTRACE_PEEKSIGINFO_SHARED = 1`).
  - **`#51` (`<sys/msg.h>`):** Added `struct msgbuf` (`long int mtype; char mtext[1];`) under `__USE_MISC`
    (`_GNU_SOURCE` / `_DEFAULT_SOURCE`) while keeping strict `_POSIX_C_SOURCE` / `_XOPEN_SOURCE` modes unpolluted.
- **x87 `long double` (`f80`) complex and `hypotl` fast paths (`cpowl`, `clogl`, `cexpl`, `csqrtl`, `hypotl`).**
  - Implemented a pure-integer `u64`/`u128` `f80_hypot_int` fast path with zero floating-point operations and zero
    MXCSR dependence, plus clean-room Ziv two-step double-double first tiers for `csqrtl`, `clogl` (with exact 256-bit
    integer `a^2 + b^2 - 1` cancellation elimination near `|z| = 1`), `cexpl`, and `cpowl`.
  - Zen 1 cycle ratios vs glibc 2.39: `cpowl` **111.84× → 2.70×** (41.4× faster), `cexpl` **65.02× → 1.71×** (38.2×
    faster), `clogl` **89.08× → 4.57×** (19.5× faster), `csqrtl` **55.71× → 3.76×** (14.8× faster), and `hypotl`
    **12.21× → 2.09×** (5.8× faster). Zero non-`_Float128` functions remain above 7× glibc across the entire suite.
- **`printf` and `regex` instruction reductions and release hot-text tightening.**
  - Narrowed signed integer formatting to branchless `i64` with 2-byte digit-pair stores, `width == 0` fast exit, and
    `Out::room` string coalescing; added one-pass DFA-scratch capture reuse and hoisted ASCII decoding in `regex`.
  - Zen 1 instruction counts: `fprintf_d` **651 → 579** (0.724× glibc cycles), `fprintf_du_line` **894 → 832**
    (0.956× cycles), `re_sed_kv` **2,734 → 2,166** (0.166× cycles), `re_sed_swap` **3,291 → 2,526** (0.066× cycles).
  - Tightened release `WINDOW-BIN-BYTES` contracts for `forkmt` and `forkmt-parent` from 2 windows down to 1.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261226.3+77662ddc7709`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261226.3-1`, **experimental**.
- **Source:** `niji_2.39+niji20261226.3-1.dsc`, with `niji_2.39+niji20261226.3.orig.tar.xz` and
  `niji_2.39+niji20261226.3-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation against `snapshot-2026-12-26.2` on the attached packages | 120/120 steps pass (0 fail, 0 not run); `hdrdiff` rc=0 (0 removals, 6 headers / +52 names for `#49`/`#50`/`#51`) |
| Configure comparison against stock (`cdiff`, 4-way sharded) | 435 packages, 181,923 probes, 0 noisy, **0 differing** — zero new differences vs `snapshot-2026-12-26.2` |
| Start-up counters (Zen 1 and Skylake-SP) | Identical `instr_min` and page faults (`pie0` 37, `pie3` 50, `res0` 40) across both architectures |
| Debian/Devuan package lint, coexist proof, binNMU, and `rustc-web` proofs | All pass (`bad=0`); `dpkg-buildpackage` matches `tools/deb/build.sh` byte-for-byte |
| `ystage2` (Perl + header/socket probes) | Matches stock (`Failed 4 tests out of 2742, 99.85% okay`, identical non-root ICMP skips) |

## libniji: seventy-second pre-release, 2026-12-26 (`snapshot-2026-12-26.2`)

This is the seventy-second public pre-release. `main` is promoted to commit `f51447a4`, tagged `snapshot-2026-12-26.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-26.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-26.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package. It delivers the second
major performance-parity wave across allocator hot paths, x87 `long double` special functions, core `f64`/`f32` `libm`
elementary paths, and remaining non-`libm` stragglers — bringing non-`libm` benchmarks to **92.9% parity**
(≤ 1.10× glibc 2.39 cycles across 408 Zen 1 rows, median **0.836×**, zero rows above 2.0×) and reaching **full
allocator parity** across all 17 `cbench_malloc` rows (median **0.995×** cycles at 0.80× instructions).

### Summary

- **Allocator single-pair IPC parity and start-up layout (`malloc`, `free`, `realloc`, `mtrace`).**
  - Redesigned per-class thread-cache state into a 32-byte 64-byte-aligned hot table (`HK_WORD`/`HK_WBASE`/`HK_REC`/
    `HK_FREE`) and expanded `C_SLABS` to 2-word packed entries carrying reciprocal/limit metadata in parallel on a
    single cache line, eliminating dependent table loads and branches on small `malloc`/`free` and `realloc` paths
    while preserving `D-3.38` page-0 packing (`128 + 3,968 = 4,096 B`).
  - Split cold `Caller::capture()` out of start-up text and fixed `mtrace` caller attribution for `Caller::capture` and
    `free_general`.
  - Zen 1 cycle ratios vs glibc 2.39: `malloc_free_64` **1.271× → 1.000×** (39.6 vs 39.6 cyc at 0.80× instructions),
    `malloc_free_16/256/1024` **1.008–1.021×**, `realloc_null_24` **0.938×**, `realloc_within_usable` **1.076×**,
    `calloc_free_64` **0.702×**, `lifo_batch64` **0.523×**, `heap_mix_real` **0.656×** (0/17 rows >1.20×).
- **x87 `long double` (`f80`) Ziv double-double fast tiers (`cbrtl`, `erfl`, `erfcl`, `lgammal`, `tgammal`, Bessel).**
  - Added clean-room, safe `no_std` Ziv two-step double-double (~106-bit) first tiers for 11 x87 `long double`
    functions (`cbrtl`, `erfl`, `erfcl`, `lgammal`, `tgammal`, `j0l`, `j1l`, `y0l`, `y1l`, `jnl`, `ynl`), falling back
    to the existing multiprecision accurate paths whenever special operands or the Ziv rounding test decline.
  - Zen 1 speedups vs glibc 2.39: `y1l` **140× → 1.98×** (71× faster), `y0l` **137× → 1.95×** (70× faster), `lgammal`
    **274× → 4.47×** (61× faster), `tgammal` **168× → 2.75×** (61× faster), `erfl` **335× → 5.84×** (57× faster),
    `erfcl` **335× → 6.88×** (49× faster), `ynl` **72× → 2.08×** (35× faster), `j0l`/`j1l` **45× → 1.62×/1.59×**
    (28× faster), `cbrtl` **57× → 2.12×** (27× faster).
- **Core `f64` and `f32` `libm` fast paths and runtime-dispatched `fast32` FMA trig.**
  - Optimized `asin`/`acos`/`atan` (parallel Estrin polynomial, branchless core overlapping `sqrtsd`+Newton), `cbrt`
    (128-entry seed table, Estrin Halley step, division-free cubic residual), `exp`/`exp_tiny`/`exp2`/`exp10`/`cosh`
    (in-place tiny normal & ±0 handling, direct base-2/base-10 polynomials, unnormalized two-sided tests), `log`/`log2`
    (compile-time base-2 table), `pow`/`powf` (direct base-2 `pow_onepass`), `hypotf` (inline MXCSR/`sqrtsd`), and
    added runtime-dispatched FMA kernels for `sinf`/`cosf`/`tanf`/`sincosf`.
  - Zen 1 cycle ratios vs glibc 2.39: `cbrt` **2.34× → 0.731×** (3.2× faster, beats glibc by 27%), `exp_tiny`
    **3.44× → 1.44×**, `asin`/`acos` **6.03×/5.69× → 3.36×/3.02×**, `powf` **2.22× → 1.76×**, `sinf`/`cosf`
    **1.53–1.60× → 1.29–1.35×**, `exp10` **2.81× → 2.27×**, `atan` **1.86× → 1.55×**, `cosh` **1.82× → 1.53×**,
    `pow` **1.51× → 1.41×**.
- **Non-`libm` stragglers (`time`, `strspn`, `wordexp`, `getline`, `a64l`, `nl_langinfo_l`, `wcslen`, `strcasecmp`).**
  - Direct assembly vDSO `time` entry, short-set specialization for `strspn`/`strcspn`/`strpbrk`, compact `wordexp`
    representation with lazy `IFS`/buffer reuse, direct buffered `getdelim_c`/`getline` window scan, 256-byte `a64l`
    lookup table, frameless `nl_langinfo_l`, aligned 128-byte AVX2 `vpminud` `wcsnlen`/`wcslen`, and 16-byte VEX.128
    page-end step in `strcasecmp`.
  - Zen 1 cycle ratios vs glibc 2.39: `a64l_tail200` **1.42× → 0.747×**, `wordexp_tilde_var` **1.48× → 1.033×**,
    `wordexp_arith` **1.30× → 1.029×**, `wordexp_quoted` **1.73× → 1.167×**, `getline_80` **1.47× → 1.081×**,
    `wcslen_4000` **1.15× → 1.048×** (instructions **1.79× → 0.943×**), `strcasecmp_c_256_pageend` **1.25× → 1.093×**,
    `nl_langinfo_l_en_us` **1.32× → 1.143×**, `strspn_tail4000` **1.73× → 1.440×**, `time`/`time_store`
    **2.16×/1.70× → 1.98×/1.44×**.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261226.2+f51447a4a5e1`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261226.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261226.2-1.dsc`, with `niji_2.39+niji20261226.2.orig.tar.xz` and
  `niji_2.39+niji20261226.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation against `snapshot-2026-12-26.1` on the attached packages | 120/120 steps pass (0 fail, 0 not run, 0 retries) in 89.5 min; `hdrdiff` rc=0 (0 headers changed) |
| Configure comparison against stock (`cdiff`, 4-way sharded) | 434 packages, 182,794 probes, 0 noisy, **0 differing** — zero new differences vs `snapshot-2026-12-26.1` |
| Start-up counters (Zen 1 and Skylake-SP) | Identical page faults (`pie0` 37, `pie3` 50, `res0` 40); instruction counts +3 on `time` and +12 on `pie0`/`pie3`/`res0` |
| Debian/Devuan package lint, coexist proof, binNMU, and `rustc-web` proofs | All pass (`bad=0`); `dpkg-buildpackage` matches `tools/deb/build.sh` byte-for-byte |
| `ystage2` (Perl + header/socket probes) | Matches stock (`Failed 4 tests out of 2742, 99.85% okay`, identical non-root ICMP skips) |

## libniji: seventy-first pre-release, 2026-12-26 (`snapshot-2026-12-26.1`)

This is the seventy-first public pre-release. `main` is promoted to commit `e70ede38`, tagged `snapshot-2026-12-26.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-24.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-24.2).

It is published for Yohane Linux, which ships its own build of libniji from the source package. It fixes
[`#48`](https://github.com/duskglow/libniji/issues/48) (`<assert.h>` re-inclusion inside
`#pragma GCC visibility push(hidden)`, affecting `tinygltf`), and delivers a broad wave of runtime performance
improvements across SIMD string/memory scanning, `libm` directed-rounding and inverse-trig paths, allocator hot paths,
and locale/time/wide-char/`printf` formatting.

### Summary

- **`<assert.h>` visibility guard (`#48`).**
  - Wrapped `<features.h>` and the `extern` declarations (`__assert_fail`, `__assert_perror_fail`, `__assert`) in
    `#ifndef __NIJI_H_ASSERT_H` while leaving `#undef assert` / `assert_perror` and the macro definitions unguarded per
    ISO C 7.2.
  - Re-including `<assert.h>` inside `#pragma GCC visibility push(hidden)` no longer marks `__assert_fail` hidden when
    `<assert.h>` was already included at default visibility, unblocking C/C++ shared library builds such as `tinygltf`.
- **SIMD string and memory scan IPC (`strlen`, `strnlen`, `rawmemchr`, `memchr`, `memrchr`, `strchr`, `strncmp`).**
  - Deferred `tzcnt`/`bsf`/`bsr` off the loop miss path using macro-fused `test; jcc` with compacted hit stubs.
  - Cuts Zen 1 runtime cycles by 27–35% across 64-byte scans (`strlen_64` 1.45× → 1.01×, `strlen_64_mix` 1.47× → 0.98×,
    `rawmemchr_64` 1.45× → 1.00×, `strnlen_64` 1.44× → 0.93×, `memchr_64` 1.22× → 0.80×, `strncmp_names64` 1.42× → 1.00×,
    `memrchr_64` 1.60× → 1.16×, and `strchr_16` 1.28× → 1.08× vs glibc 2.39).
- **`libm` directed-rounding fast tiers and division-free `asin`/`acos`.**
  - Added in-place directed-rounding fast paths for `pow`/`sin`/`cos`/`tan` and `sinf`/`cosf`/`tanf`, plus
    division-free quick tiers for `asin`/`acos`.
  - Cuts Zen 1 cycles on directed-rounding `pow` by 5.4× (8.36× → 1.56× vs glibc 2.39), `cos_upward` 2.79× → 1.21×,
    `sin_upward` 2.96× → 1.35×, `sinf_upward` 5.73× → 2.71×, `exp_upward` 2.08× → 1.68×, `log_upward` 2.28× → 1.94×,
    and `asin`/`acos` by ~18%.
- **Allocator fast-path IPC (`malloc`, `free`, `calloc`, `realloc`).**
  - Broke serialization dependency chains on slab/cache free and alloc fast paths and added dedicated `calloc`/`realloc`
    fast paths.
  - Cuts Zen 1 cycles on `calloc_free_64` (0.91× → 0.74× vs glibc 2.39), `realloc_null_24` (1.25× → 1.05×),
    `malloc_free_16..1024` (1.27× → 1.19–1.22×), and `lifo_batch64` (0.59× → 0.55×).
- **Locale, time, wide-char, and `printf` hot paths.**
  - Added a seqlocked `global_locale` query cache (`setlocale_query_en_us` 2.22× → 0.93× vs glibc 2.39), a prefix-only
    numeric/ISO `strptime` fast path (`strptime_tail200` 3.27× → 1.54×, `strptime_iso` 2.51× → 1.20×), direct
    `towctrans` builtins (1.67–1.69× → 1.45–1.59×), single-bound buffer formatting and bare `%s`/integer `vsnprintf`
    fast paths, and machine `memchr` scanning in `printf` (`fprintf_d` 0.84× cycles vs glibc 2.39).
- **Snapshot validation tooling.**
  - Expanded configure-diff sharding from 2-way to 4-way (`cdiff-0..3`), cutting peak shard wall-clock time from
    58.4 min to 40.5 min.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261226.1+e70ede383c72`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261226.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261226.1-1.dsc`, with `niji_2.39+niji20261226.1.orig.tar.xz` and
  `niji_2.39+niji20261226.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation against `snapshot-2026-12-24.2` on the attached packages | 120/120 steps pass (0 fail, 0 not run); `hdrdiff` rc=0 (0 removed names, 1 header updated for `#48`) |
| Configure comparison against stock (`cdiff`, 4-way sharded) | 434 packages, 181,339 probes, 0 noisy, 1 differing — zero new differences vs `snapshot-2026-12-24.2` |
| Start-up counters (Zen 1 and Skylake-SP) | Identical page faults (`pie0` 37, `pie3` 50, `res0` 40); instruction counts +2..+3 across both architectures |
| Debian/Devuan package lint, coexist proof, binNMU, and `rustc-web` proofs | All pass (`bad=0`); `dpkg-buildpackage` matches `tools/deb/build.sh` byte-for-byte |
| `ystage2` (Perl + header/socket probes) | Matches stock (`Failed 4 tests out of 2742, 99.85% okay`, identical non-root ICMP skips) |

## libniji: seventieth pre-release, 2026-12-24 (`snapshot-2026-12-24.2`)

This is the seventieth public pre-release. `main` is promoted to commit `d747f9f2`, tagged `snapshot-2026-12-24.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-24.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-24.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package. It fixes
[`#47`](https://github.com/duskglow/libniji/issues/47) (`<sys/mount.h>` standalone `struct mount_attr` and
`FSCONFIG_*` definitions when `_LINUX_MOUNT_H` is predefined, as in `lxc`), and delivers three performance-parity
improvements across `memset`, heap start-up metadata packing, and `long double` math entry paths.

### Summary

- **`<sys/mount.h>` standalone `struct mount_attr` and `enum fsconfig_command` (`#47`).**
  - `<sys/mount.h>` now provides fallback definitions of `enum fsconfig_command` (`FSCONFIG_*`, with self-defining
    macros) and `struct mount_attr` when `MOUNT_ATTR_SIZE_VER0` is not defined by `<linux/mount.h>` (such as when a
    translation unit defines `_LINUX_MOUNT_H` before `#include <sys/mount.h>`, as in `lxc`).
  - When `<linux/mount.h>` runs normally in either include order, `<sys/mount.h>` leaves the kernel UAPI definitions
    untouched.
- **CPU-class `memset` `rep stosb` windows (`D-4.14`).**
  - On Skylake-SP-class CPUs (ERMS, AVX2, AVX-512F, no FSRM), fills below 2,560 bytes and from 36 KiB up to 1 MiB
    now route through the AVX2 fill loop instead of `rep stosb` (0.61–0.82× wall time across 1.5–2 KiB and
    128 KiB–1 MiB on Skylake-SP, outperforming stock glibc 2.39 across 128 KiB–1 MiB); other CPUs keep `rep stosb`
    from 1,280 bytes.
  - `niji.cpu.rep_stosb_threshold` (and `glibc.cpu.x86_rep_stosb_threshold`) continues to override the start
    threshold with no vector gap above it.
- **Generation-0 heap start-up metadata packing (`D-3.38`).**
  - The allocator's generation-0 segment and cache registries now share page 0 of the first cache chunk directly ahead
    of the initial thread's cache (`128 + 3,968 = 4,096 B`), cutting first-allocation metadata faults from 4 to 3 and
    saving 4 KiB of resident memory on every process's first small allocation without touching the `malloc` or `free`
    fast paths.
- **`long double` math entries: inline `fnstcw` and directed-rounding fast tiers (`D-X.44`, `D-10.140`).**
  - x87 rounding-direction reads now use inline `fnstcw` instead of an out-of-line call, enforced by policy checks.
  - `powl`/`powf64x` and `atan2l`/`atan2f64x` now run their fast tiers in place under directed rounding modes and
    non-default MXCSR whenever exceptions are masked.
- **Snapshot validation & tooling.**
  - Deduplicated configure-diff package lists prior to sharding, added `--retry` to `tools/snapshot/validate.py run`,
    added synced-role fallback to `cargo xtask comment-only`, and cut full snapshot validation wall-clock time further
    to 95.4 min (down from 146.8 min at `snapshot-2026-12-23.1`).

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261224.2+d747f9f248de`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261224.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261224.2-1.dsc`, with `niji_2.39+niji20261224.2.orig.tar.xz` and
  `niji_2.39+niji20261224.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation against `snapshot-2026-12-24.1` on the attached packages | 117/118 steps pass (100% of blocking steps pass); 1 advisory step (`hdrdiff`) improved `rc 1 -> 0` (0 removed names, 1 header updated for `#47`) |
| Configure comparison against stock (`cdiff`, 2-way sharded) | 435 packages, 182,705 probes, 0 noisy, 2 differing — zero new differences vs `snapshot-2026-12-24.1` |
| Start-up counters (Zen 1 and Skylake-SP) | Identical page faults (`pie0` 37, `pie3` 50, `res0` 40); instruction counts −8..−20 on Zen 1 and within ±8 on Skylake-SP |
| Debian/Devuan package lint, coexist proof, binNMU, and `rustc-web` proofs | All pass (`bad=0`); `dpkg-buildpackage` matches `tools/deb/build.sh` byte-for-byte |
| `ystage2` (Perl + header/socket probes) | Matches stock (`Failed 4 tests out of 2742, 99.85% okay`, identical non-root ICMP skips) |

## libniji: sixty-ninth pre-release, 2026-12-24 (`snapshot-2026-12-24.1`)

This is the sixty-ninth public pre-release. `main` is promoted to commit `f760439c`, tagged `snapshot-2026-12-24.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-23.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-23.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package. It delivers
large-live-set heap churn optimizations (with a release start-up page-fault reduction across `pie0`, `pie3`, and
`res0`), unbounded dynamic-loader kept records past 64 start-time objects, truncation-safe catalog and preload file
loading, a full codebase comment-hygiene sweep (including all installed public headers), and a parallelized snapshot
validation pipeline.

### Summary

- **Heap churn optimization & start-up fault reduction (`D-3.37`).**
  - Packed slab free-group masks into the upper 32 bits of `R_USED` so retiring the current slab is O(1) without
    scanning bitmaps.
  - Added per-class direct reuse (`K_REUSE`) in the thread cache, generation-0 segment lookup fast paths,
    `Acquire`-guarded pending checks, `C_REMOTE`-gated remote sweeps, and cached `HeapCache` forwarding while
    outlining cold fallback paths out of the hot start-up text window.
  - Release `fork` start-up text dropped from 2 windows to 1, and dynamic start-up page faults dropped by 1 across
    `pie0` (38 → 37), `pie3` (51 → 50), and `res0` (41 → 40) on both Zen 1 and Skylake-SP.
- **Unbounded start-time kept records in `ld.so` (`D-27.113`).**
  - Lifted the 64-object kept-records cliff (`RecsTable` inline + overflow bitmaps with anonymous mapping fallback),
    spilled `read_headers` past the 32 KiB static scratch arena into the records chunk arena, replaced `keepable: u64`
    with overflow-capable `KeepSet`, and chunked start-order symbol lookups in `dlsym` and lazy PLT resolution.
  - Processes starting with >64 shared objects now keep their start-time records alive instead of re-reading every
    object on first `dlsym` or `dlopen`.
- **Truncation-safe catalog, preload, and locale file reads.**
  - Compiled `.mo`/`.cat` catalogs (≤ 4 MiB), `/etc/ld.so.preload`, and locale charmap/alias files are now read via
    `pread` into read-only private anonymous mappings (`PROT_READ`), eliminating `SIGBUS` when an underlying file is
    truncated while mapped, with zero startup regression.
- **Codebase-wide comment hygiene & `comment-lint` ratchet.**
  - Established the Comment Rule in `CONTRIBUTING.md`, added tokenizer-based `cargo xtask comment-lint` and
    `cargo xtask comment-only` checks, and scrubbed internal process metadata and stale notes across all hand-written
    crates, `csys/`, `xtask/`, `tools/`, and 117 installed public C headers (with zero declaration or macro changes).
- **Build tooling & snapshot pipeline.**
  - Pinned `LC_ALL=C.UTF-8` across product builds and static checks, parallelized `static_checks()`, hardened
    header-staging and `xtask` checks, and overhauled the snapshot validation DAG (parallel two-pass source build,
    split `debs`/`debs-nmu`/`debs-web`, 2-way sharded `cdiff`, and parallel `lint`/`ybuild`), cutting total snapshot
    validation wall-clock time from 146.8 min to 101.0 min.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261224.1+f760439c13be`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261224.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261224.1-1.dsc`, with `niji_2.39+niji20261224.1.orig.tar.xz` and
  `niji_2.39+niji20261224.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| Scripted validation against `snapshot-2026-12-23.1` on the attached packages | 117/118 steps pass (100% of blocking steps pass); 1 advisory step (`hdrdiff`) saw 117 comment-shortened headers with 0 removed/added declarations |
| Configure comparison against stock (`cdiff`, 2-way sharded) | 437 packages, 183,016 probes, 0 noisy, 1 differing — zero new differences vs `snapshot-2026-12-23.1` |
| Start-up counters (Zen 1 and Skylake-SP) | −1 page fault across `pie0` (38 → 37), `pie3` (51 → 50), and `res0` (41 → 40) on both architectures |
| Debian/Devuan package lint, coexist proof, binNMU, and `rustc-web` proofs | All pass (`bad=0`); `dpkg-buildpackage` matches `tools/deb/build.sh` byte-for-byte |
| `ystage2` (Perl + header/socket probes) | Matches stock (`Failed 4 tests out of 2742, 99.85% okay`, identical non-root ICMP skips) |

## libniji: sixty-eighth pre-release, 2026-12-23 (`snapshot-2026-12-23.1`)

This is the sixty-eighth public pre-release. `main` is promoted to commit `a3f0c4f5`, tagged `snapshot-2026-12-23.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-21.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-21.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package. It delivers full lazy
PLT (`R_X86_64_JUMP_SLOT`) binding, dynamic-loader scaling and lifetime fixes (including issues `#45` and `#46`),
scoped boundary soundness across `niji-boundary`, and a `struct tm` padding preservation fix caught during snapshot
validation.

### Summary

- **Full lazy `JUMP_SLOT` binding (`DL-20`).** Deferred `R_X86_64_JUMP_SLOT` binding is now enabled across both
  start-up and `dlopen` (respecting `DF_BIND_NOW`, `DF_1_NOW`, `RTLD_NOW`, `RTLD_DEEPBIND`, and `AT_SECURE`-filtered
  `LD_BIND_NOW` / `LD_BIND_NOT`). The x86-64 lazy trampoline caches its XSAVE state size once at start-up instead of
  running `cpuid` on every lazy call, avoiding per-call overhead while preserving full SSE/AVX/AVX-512 register state
  and variadic `%al` conventions.
- **Dynamic loader scaling and `dlclose` lifetime fixes (`#46`).**
  - Fixed a use-after-unmap segfault in `ld-linux-x86-64.so.2` (`check_versions_of` / `by_given`) when `dlopen` ran
    after `dlclose` unloaded a parent DSO while a dependency remained loaded (reported on Apache + `libapache2-mod-php8.4`
    in `#46`). `Obj::name` is now copied into the never-moved loader name arena alongside `path`, preserved across
    `reclaim` until slot reuse, and protected statically by non-`'static` slice lifetimes on `load_set`/`find`/`candidate`.
  - Eliminated quadratic hotspots in `ld`: replaced linear scans in `Unique`/`GrowTable` with open-addressed hash
    tables, replaced quadratic `dlsym` scope walks and `holder()` scans with `O(log N)` lookups, replaced `O(K²)`
    `lazy::add_bind` growth with geometric arena reservation, and replaced `O(M²)` sorting in `index::sort` with
    heapsort.
  - Guarded copy-relocatable objects (`COPYRELOC-ALIGN-GUARD`) in small-aligned sections and fixed `readelf -SW` flag
    parsing in the build check.
- **Header compatibility (`#45`).** Added the five missing `<arpa/nameser.h>` (and `<resolv.h>`) `enum __ns_*` typedefs
  — `ns_rcode`, `ns_cert_types`, `ns_flag`, `ns_opcode`, and `ns_update_operation` — matching `ns_class`, `ns_sect`,
  and `ns_type` across C and C++ configurations (unblocking unpatched `qt6-base`).
- **Rust boundary lifetime soundness and `struct tm` padding preservation.**
  - Eliminated unsound `&'static` / unbounded-lifetime borrows across `crates/boundary` (`strz`, `conv`, `tb`, `stdio`,
    `locale`, `catalog`, `nscache`, `heap`, `sync`, `timefmt`, `process`) using zero-cost invariant rank-2
    `Scope<'id>` / `Glue<'id>` witnesses while keeping hot `fwrite_unlocked` frameless and within instruction budgets.
  - Placed the user-namespace `OVERFLOW_UID` cache in the `first_use(localtime)` data cluster and replaced generic UTF-8
    integer parsing on `/proc` paths with byte-wise `trust::number`.
  - Switched `localtime_r`, `gmtime_r`, `mktime`, `timegm`, and `getdate_r` from aggregate `*out = tm` assignment to
    field-by-field writes (`zone::write_tm`) so the 4 alignment padding bytes between `tm_isdst` and `tm_gmtoff` are
    never overwritten with uninitialized stack bytes (fixing Perl's `d_localtime_r_needs_tzset` Configure probe and
    `t/op/time.t` under lazy PLT binding).

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261223.1+a3f0c4f51b47`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261223.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261223.1-1.dsc`, with `niji_2.39+niji20261223.1.orig.tar.xz` and
  `niji_2.39+niji20261223.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-21.1, run on the attached packages | 114 of 114 steps pass, 0 failures, 0 regressions |
| The configure comparison against stock (`cdiff`) | 0 new differences across 437 packages (183,029 probes) |
| Debian stage-2 rebuild & probes (`ystage2cmp`, including Perl test suite) | Pass; Perl `d_localtime_r_needs_tzset` and `t/op/time.t` match stock |
| Malloc interposition (`mint`) | `fail=0`, 0 foreign frees, 0 regressions vs 12-21.1 |
| Valgrind + `libc6-dbg` (`y13`) | Pass across all memcheck checks; 26 `.debug` files installed |
| Packages from `.dsc` vs `build.sh`, binNMU, reprepro, `libc6-dbg` | `DEBS bad=0`; 12/12 `SHA256SUMS` verified |
| Start-up counters (Zen 1 and Skylake-SP) | Page faults unchanged (38/51/42/41); minimal empty-binary user instructions +550 to +843 from one-time `DL-20` lazy-binding init |

### Known limitations

As in [`snapshot-2026-12-21.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-21.1): in a sandbox
that maps only the user's own ID into its user namespace and refuses reading `/proc/sys/kernel/overflowuid`,
root-owned files such as `/etc/localtime` appear owned by the overflow ID and are not trusted, so such a process falls
back to UTC for local time.

## libniji: sixty-seventh pre-release, 2026-12-21 (`snapshot-2026-12-21.1`)

This is the sixty-seventh public pre-release. `main` is promoted to commit `dee075f1`, tagged `snapshot-2026-12-21.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-17.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-17.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package. It carries a
comprehensive security, concurrency, dynamic-loader, Rust-boundary soundness, and static-verification hardening sweep
across 23 landed changes.

### Summary

- **Fortified `printf` and shared-library `.rodata` protection.** C23 `%wf8n`/`%wf16n`/`%wf32n`/`%wf64n` directives
  are now caught by `printf` skimming and enforced in `store_count`, closing a `_FORTIFY_SOURCE` `%n` writable-format
  bypass. Read-only format-string validation now also queries loaded shared objects' `.rodata` segments rather than
  only the main executable, preventing false aborts on fortified shared libraries.
- **Dynamic loader, TLS, and startup hardening.**
  - Eliminated concurrent `&mut` aliasing against lock-free `dladdr`/`dlinfo`/`dl_iterate_phdr` readers and dropped
    loader borrows/locks across `dlopen` Pass 2 IFUNC resolvers.
  - Fixed a lock-free race in dynamic TLS module publication (`__tls_get_addr`) that could corrupt TCB/DTV entries on
    module-ID reuse, protected `.tdata` copies under reader sections, and zeroed released static-surplus DTV slots.
  - Switched startup relocation to two-pass IFUNC execution so dependency resolvers see relocated GOT/PLT/copy
    relocations in earlier objects; validated `DT_INIT_ARRAY`/`DT_PREINIT_ARRAY`/`DT_FINI_ARRAY` alignment and segment
    containment; fixed static PIE shadow-stack startup when `PT_PHDR` is absent.
  - Hardened `AT_SECURE` path validation, guarded `dlopen` against blocking on FIFOs, bounded `DT_VERDEF`/`DT_VERNEED`
    validation against algorithmic DoS, and added `endbr64` (Intel CET IBT) to TLSDESC trampolines.
- **Concurrency, `fork()`, `setxid`, and allocator fixes.**
  - Resolved two AB-BA lock-order deadlocks in `fork()`, stopped walking unsynchronized vanished-thread heap caches in
    fork children, fixed child `StreamLock` TID/PID ownership resets, wired `GAI_CONF`/`RESOLV_CONF`/`printf_registry`
    into fork-child reset, and fixed torn multi-word state across lock resets (including `locale::perm_place`).
  - Synchronized `setxid` broadcasts against concurrent `clone()`, fixed stale `setgroups` replay on recycled thread
    descriptors, and eliminated lost-wakeup hangs.
  - Guarded `DEFAULT_ATTR` (`pthread_setattr_default_np` / `pthread_create`) with a lock to eliminate heap UAF and
    double-free; fixed lost-wakeup deadlocks in robust/priority-protect mutexes and timed-writer rwlocks; fixed heap
    UAF in `pthread_cond_signal@GLIBC_2.2.5`; fixed multi-wave barrier corruption and destroy UAF.
  - Fixed three allocator bugs: `free_large` cache-eviction underflow, `find_seg` acquire/relaxed ordering, and
    `remap_large` untracked blocks on table-growth OOM.
- **C/asm boundary and Rust soundness fixes.**
  - Fixed `setcontext`/`swapcontext` NULL `fpregs` dereference on kernel signal frames, FXSAVE/MXCSR corruption,
    `fnstenv`/`stmxcsr` overlap, and `REG_RAX` clobbering.
  - Eliminated re-entrant `&mut` aliasing across `fopencookie` and XDR callbacks; made `profil`/`sprofil` vs
    `on_sigprof` tear-free with an async-signal-safe seqlock and alignment checks; fixed `conv.rs` alignment,
    overlapping `move_regions`, and write-only `MaybeUninit` buffers; fixed `memccpy` over-slicing past the stop byte;
    fixed x87 `long double` uninitialized padding (`LdBits`), 7th-argument stack over-reads in `syscall()`/`clone()`,
    and 161 aliasing/`EFAULT`-capable C-ABI exports (`nanosleep`, `sigorset`, `setitimer`, `canonicalize*`, etc.).
  - Bounded `glob(..., GLOB_BRACE)` recursion, DNS `CNAME`/`PTR` RDATA reads, and revision-1 `.mo` sysdep expansion.
  - Removed unsound `safe fn` from all precondition-bearing FFI declarations across `niji-boundary` and `niji-native`,
    audited all FFI call sites, repaired `cargo xtask purity`, `fork-locks`, `unsafe-audit`, `opaque-audit`, `plants`,
    `affected`, and upgraded K5 header/FFI verification (fixing 8 Rust-vs-C signature mismatches and 7 missing
    prototypes in `niji_csys.h`).
- **Start-up and allocator improvements.** Dynamic start-up is about 1,650 to 2,000 user instructions faster than on
  `snapshot-2026-12-17.1` across Zen 1 and Skylake-SP with unchanged page faults (`pie0` 107,950 -> 106,304 on Zen 1;
  108,174 -> 106,455 on Skylake-SP; `res0` -1,988 / -1,971 instructions). `getaddrinfo` makes 2 fewer internal
  allocations (61 -> 59, balanced frees) across all five malloc-interposition modes.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261221.1+dee075f1d2e7`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261221.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261221.1-1.dsc`, with `niji_2.39+niji20261221.1.orig.tar.xz` and
  `niji_2.39+niji20261221.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-17.1, run on the attached packages | 113 steps pass, 0 regressions; `heapnode` improved from `rc=101` to `rc=0` (12/12 passed) |
| The configure comparison against stock (cdiff) | 0 new differences; 81 libniji-vs-both differing (437 packages, 183,029 probes) |
| Malloc interposition (`mint`) | `fail=0`, 0 foreign frees; `getaddrinfo` improved 61 -> 59 allocations across all 5 modes |
| Mutation plants (`cargo xtask plants`) | 6/6 caught, 0 survived, 0 mismatch, 0 build errors |
| Packages from `.dsc` vs `build.sh`, binNMU, reprepro, `libc6-dbg` | `DEBS bad=0`; 25 of 25 ELF objects resolve (26 `.debug` files) |
| Start-up counters (Zen 1 and Skylake-SP) | ~1,650 to 2,000 fewer user instructions on `pie0`, `time`, and `res0`; page faults unchanged |

### Known limitations

As in [`snapshot-2026-12-17.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-17.1): in a sandbox
that maps only the user's own ID into its user namespace and refuses reading `/proc/sys/kernel/overflowuid`,
root-owned files such as `/etc/localtime` appear owned by the overflow ID and are not trusted, so such a process falls
back to UTC for local time.

## libniji: sixty-sixth pre-release, 2026-12-17 (`snapshot-2026-12-17.1`)

This is the sixty-sixth public pre-release. `main` is promoted to commit `f21d6470`, tagged `snapshot-2026-12-17.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-16.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-16.2).

It is published for Yohane Linux, which ships its own build of libniji from the source package. It carries the rest
of [#44](https://github.com/duskglow/libniji/issues/44) (items 2, 3 and 4, Firefox's sandbox) and the second
memory fix for [#42](https://github.com/duskglow/libniji/issues/42).

### Summary

- **No `prctl` on the clock path ([#44](https://github.com/duskglow/libniji/issues/44) items 2 and 3).**
  `clock_gettime`, `time` and `gettimeofday`, and the time zone code that calls them, no longer call
  `prctl(PR_GET_TSC)`. Under a seccomp filter that refuses or kills on `prctl`, the realtime, monotonic, boottime and
  coarse clocks all work, as with glibc.
- **`/proc/sys/kernel/overflowuid` is read only when it can matter ([#44](https://github.com/duskglow/libniji/issues/44)
  item 4).** The check that decides whether a file such as a time zone, locale or loader file is trusted reads
  `overflowuid` only when the file's owner could be the overflow ID, at most once per process. A plain program start
  opens it no more. If a sandbox refuses it, or refuses `/proc/self/uid_map`, the refusal is remembered, so each file
  costs at most one refused open per process, with nothing printed.
- **A trust-check fix.** In a secure (setuid or similar) process whose loader is owned by the overflow ID, as seen
  under `unshare -r`, a failed read of `overflowuid` or `uid_map` was taken to mean "mapped". That let such a process
  trust every file owned by the overflow ID. A read that fails now trusts nothing through that rule. A `uid_map` that
  cannot be parsed counts the same way. This was libniji's own bug, introduced and fixed during this week's work on
  #44. It was never in a published snapshot.
- **Memory returned when threads exit ([#42](https://github.com/duskglow/libniji/issues/42)).** A thread's freed
  heap caches are released when it exits, keeping at most one warm cache per memory node. A program that starts 8
  threads, has each allocate and free a few MiB, and joins them now holds 3.2 MiB of private memory afterwards. On
  `snapshot-2026-12-16.2` it held 5.1 MiB, and with glibc 2.7 MiB (Zen 1).
- **Message catalogs.** The `LC_CTYPE` data a localized program needs is loaded when first used, so a localized start
  makes one fewer system call. If a message catalog cannot be memory-mapped, it is read into memory instead of
  reported as missing.
- **Faster program start.** A dynamic program starts with about 670 fewer user instructions than on
  `snapshot-2026-12-16.2`, and up to 3 fewer page faults (Zen 1 and Skylake-SP).

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261217.1+f21d64706d34`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261217.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261217.1-1.dsc`, with `niji_2.39+niji20261217.1.orig.tar.xz` and
  `niji_2.39+niji20261217.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-16.2, run on the attached packages | 113 steps pass, no new difference; one advisory step fails on a measurement artifact (below) |
| The configure comparison against stock (cdiff) | no new difference; 81 packages differ (437 compared), down from 85 |
| The #44 item 2 and 3 rows (the clocks under a seccomp filter that refuses or kills on `prctl`) | match stock; no `prctl` call |
| The #44 item 4 rows (`overflowuid` and `uid_map` opens on a plain start, and under refusal) | no open on a plain start; at most one refused open of each per process |
| The trust fix (a secure-mode judgement with an overflow-owned loader when the read fails) | trusts nothing, as intended (the story's own test at this commit) |
| The `.dsc` built in Yohane's stage 4 root with its rustc 1.95.0+dfsg1 (a proof build, not shipped) | builds; reports the RELRO guard as two warning lines and finishes |
| The #43, #41, #40, #39, #38, #37, #36, #35, #34, #33 and #32 rows | match stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the text smoke against stock | pass on these packages |

The advisory failure: a footprint test counts a just-built library's text as private dirty memory until the file is
written back to disk. After a `sync`, `snapshot-2026-12-16.2` and this snapshot both read 44 to 52 kB. The test
will be fixed to count only writable memory.

### Known limitations

As in [`snapshot-2026-12-16.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-16.2), plus one
worth naming. Consider a sandbox that maps only the user's own ID into its user namespace and refuses reading
`overflowuid`. There, root-owned files such as `/etc/localtime` show up as owned by the overflow ID, and libniji
cannot confirm that ID is unmapped. It does not trust them, so such a process uses UTC for local time, where glibc
uses the zone. This is not new in this snapshot. A follow-up will decide from `uid_map` alone when `overflowuid`
cannot be read, which fixes it wherever `uid_map` is readable.

## libniji: sixty-fifth pre-release, 2026-12-16 (`snapshot-2026-12-16.2`)

This is the sixty-fifth public pre-release. `main` is promoted to commit `73f10066`, tagged `snapshot-2026-12-16.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-16.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-16.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It fixes [#43](https://github.com/duskglow/libniji/issues/43): the
12-16.1 source package did not build with Yohane's rustc. It also carries
[#44](https://github.com/duskglow/libniji/issues/44) item 1, for Firefox's sandbox, and the first fix for
[#42](https://github.com/duskglow/libniji/issues/42), memory.

### Summary

- **The source package builds with any supported rustc ([#43](https://github.com/duskglow/libniji/issues/43)).**
  The build checks that keep libc's relocated start-up data small (D-X.1002) count words whose number depends on
  how the compiler lays out its tables. A package build (`debian/rules`, or `tools/deb/build.sh` called directly)
  now reports a count over its bound as a warning and finishes. libniji's own development gates still enforce the
  bounds with the pinned toolchain. Checked in Yohane's stage 4 root with its rustc 1.95.0+dfsg1: the build
  completes, with two warning lines (274 words against 262).
- **`pthread_getattr_np` in a sandbox ([#44](https://github.com/duskglow/libniji/issues/44) item 1).** When
  `sched_getaffinity` is answered `ENOSYS` (a seccomp filter), `pthread_getattr_np` returns 0 with the stack,
  guard and other attributes filled in and the affinity left unset, as on a fresh attribute object. A Firefox child
  process whose sandbox refuses that call no longer stops at start-up. Other errors are returned as before, as with
  glibc.
- **Less memory per process under transparent huge pages ([#42](https://github.com/duskglow/libniji/issues/42)).**
  On systems that set transparent huge pages to `always`, as Debian and Devuan do, a process no longer starts with
  a 2 MiB huge page, mostly zeros, in its heap. The heap's slab mappings are advised `MADV_NOHUGEPAGE`, which takes
  about 2 MiB of private memory off every process. Large blocks keep the system's huge page policy.
- **Faster program start.** A dynamic program starts with about 1,800 fewer user instructions and 2 fewer page
  faults than on `snapshot-2026-12-16.1` (Zen 1 and Skylake-SP). More of the C library's tables of strings are
  offsets into one read-only pool instead of pointers, so a start writes fewer pages of relocated data: libc's
  RELRO is now 4 pages, down from 6.
- **`log` in directed rounding modes.** On CPUs with FMA, `log` runs in the caller's rounding direction without
  switching MXCSR: upward, downward and toward zero now cost about as much as round to nearest (110 against 282
  instructions per call; about 42 against 220 cycles on Skylake-SP). Results, flags and `errno` are unchanged: still
  correctly rounded in every rounding direction.
- **`LD_DEBUG=libs`.** The loader's `LD_DEBUG=libs` (and `all`) now prints each library search: the lists it reads
  (`DT_RPATH`, `LD_LIBRARY_PATH`, `DT_RUNPATH`, the cache, the default directories), every path it tries, and the
  result. For `libc.so.6` and libniji's other own libraries it says that only `LD_LIBRARY_PATH` and libniji's own
  library directory are searched. Ignored in secure mode.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261216.2+73f10066a62c`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261216.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261216.2-1.dsc`, with `niji_2.39+niji20261216.2.orig.tar.xz` and
  `niji_2.39+niji20261216.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-16.1, run on the attached packages | 114 steps pass, no new difference |
| The configure comparison against stock (cdiff) | no new difference; 85 packages differ (437 compared) |
| The #43 rows: the package build in the trixie root, and the `.dsc` built in Yohane's stage 4 root with its rustc 1.95.0+dfsg1 (a proof build, not shipped) | both build; the second reports the RELRO guard as a warning and finishes |
| The #44 item 1 rows (`pthread_getattr_np` under a seccomp `ENOSYS` and `EPERM` for `sched_getaffinity`, two threads) | match stock |
| The #41, #40, #39, #38, #37, #36, #35, #34, #33 and #32 rows | match stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the text smoke against stock | pass on these packages |

### Known limitations

Unchanged from [`snapshot-2026-12-16.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-16.1).

## libniji: sixty-fourth pre-release, 2026-12-16 (`snapshot-2026-12-16.1`)

This is the sixty-fourth public pre-release. `main` is promoted to commit `9238849f`, tagged `snapshot-2026-12-16.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-15.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-15.3).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fixes for
[#41](https://github.com/duskglow/libniji/issues/41), which Firefox needs to render a page, and
[#40](https://github.com/duskglow/libniji/issues/40) (ipmitool).

### Summary

- **Firefox, Chromium and Electron sandboxes ([#41](https://github.com/duskglow/libniji/issues/41)).** The thread's
  kernel ID now sits at offset 720 from `pthread_self()` on x86-64. Chromium's namespace sandbox, also used by Firefox
  and Electron, reads and rewrites it there after starting a child with a raw `clone()`, and the sandbox's check now
  holds. Before, the check failed and every Firefox content process aborted at start.
- **A program's own `__USE_*` definitions are honoured ([#40](https://github.com/duskglow/libniji/issues/40)).** A
  program that defines one of the `__USE_*` feature names itself after its first libc header, such as ipmitool's
  `#define __USE_XOPEN` before `<time.h>` to get `strptime`, now gets the declarations that name gates in the headers
  it includes next. A name also brings what the lower levels of its family gate (`__USE_XOPEN2K` brings the POSIX 1993
  and 1995 declarations), as the levels nest. Programs that do not define these names see the same declarations as
  before.
- **Faster program start.** A dynamic program starts with about 4,000 fewer user instructions and 3 fewer page faults
  than on `snapshot-2026-12-15.3` (Zen 1 and Skylake-SP), and now takes fewer page faults at start than glibc on
  every row measured. The C library's pointer tables of error texts and errno names are now offsets into one
  read-only string pool. So a start writes two fewer of its pages, and a build check keeps new pointer tables out.
  The locale alias file is read once instead of mapped and then copied.
- **Long double math in the caller's mode.** The `long double` functions run in the caller's x87 and SSE
  environment behind one check, instead of saving and restoring the control words around every call. They are
  13-16% faster in the default rounding mode and about twice as fast in the directed modes (`expl` upward 167 to
  86 ns on Skylake-SP). `exp2l` and `exp10l` moved onto the integer kernel `expl` uses: about a third fewer
  instructions (758 to 509 per call). Results, flags and `errno` are unchanged: still correctly rounded in every
  rounding direction.
- **32-bit compiles against libniji's headers.** libniji still ships x86-64 only, and the x86-64 headers are
  unchanged. A `gcc -m32` or `clang -m32` compile that reaches libniji's headers now sees one consistent ILP32 model:
  - `size_t` and the other integer typedefs come from the compiler's predefined type macros;
  - `__WORDSIZE` is 32;
  - the `<stdint.h>` and `<limits.h>` limits are the compiler's;
  - `PRId64` and the other 64-bit formats are `"lld"`;
  - `RLIM_INFINITY` matches `rlim_t`;
  - the 64-bit file types are 8 bytes.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261216.1+9238849f6151`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261216.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261216.1-1.dsc`, with `niji_2.39+niji20261216.1.orig.tar.xz` and
  `niji_2.39+niji20261216.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-15.3, run on the attached packages | 114 steps pass, no new difference |
| The configure comparison against stock (cdiff) | no new difference; 82 packages differ (433 compared) |
| The #41 rows (the TID at `pthread_self() + 720` in two threads, and the sandbox's raw-clone repair sequence) | match stock; on 12-15.3's packages, every row differs |
| The #40 rows (ipmitool's probe and a program-defined `__USE_XOPEN2K` alone) | match stock; on 12-15.3's packages, every row differs |
| The #39 rows, widened to copies of `<linux/rseq.h>` and `<linux/in6.h>` | match stock |
| The #38, #37, #36, #35, #34, #33 and #32 rows | match stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the text smoke against stock | pass on these packages |

### Known limitations

Unchanged from [`snapshot-2026-12-15.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-15.3).

## libniji: sixty-third pre-release, 2026-12-15 (`snapshot-2026-12-15.3`)

This is the sixty-third public pre-release. `main` is promoted to commit `9999e41c`, tagged `snapshot-2026-12-15.3`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-15.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-15.2).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fix for
[#39](https://github.com/duskglow/libniji/issues/39): the kernel's own tools (perf, bpftool, and others built with
libbpf) need it.

### Summary

- **Kernel header copies ([#39](https://github.com/duskglow/libniji/issues/39)).** `<sys/stat.h>`, `<sys/rseq.h>`
  and `<netinet/in.h>` no longer redefine `struct statx`, the rseq structures and enumerations, or `struct in6_addr`
  and its companions after a copy of the kernel's `<linux/stat.h>`, `<linux/rseq.h>` or `<linux/in6.h>` that uses
  another include guard. The kernel source tree's `tools/include/uapi` is such a copy, and libbpf, bpftool and perf
  put it on the include path. `<sys/stat.h>` now checks for `STATX_TYPE`, `<sys/rseq.h>` uses the result of its own
  `__has_include` include, and `<netinet/in.h>` checks for `s6_addr`. A kernel `<linux/stat.h>` without
  `struct statx` (before Linux 4.11) now gets libniji's definition.

Start-up cost is unchanged from `snapshot-2026-12-15.2`.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261215.3+9999e41c5d6f`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261215.3-1`, **experimental**.
- **Source:** `niji_2.39+niji20261215.3-1.dsc`, with `niji_2.39+niji20261215.3.orig.tar.xz` and
  `niji_2.39+niji20261215.3-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-15.2, run on the attached packages | 114 steps pass, no new difference |
| The configure comparison against stock (cdiff) | no new difference; 85 packages differ (437 compared) |
| The #39 table (the owner's probe with the system `linux/stat.h` and with a copy under another guard, in 5 compiler modes each) | matches stock in every row and prints `ok 1`; on 12-15.2's packages, every copy row fails |
| The #38, #37, #36, #35, #34, #33 and #32 rows | match stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the text smoke against stock | pass on these packages |

### Known limitations

Unchanged from [`snapshot-2026-12-15.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-15.2).

## libniji: sixty-second pre-release, 2026-12-15 (`snapshot-2026-12-15.2`)

This is the sixty-second public pre-release. `main` is promoted to commit `39c94d11`, tagged `snapshot-2026-12-15.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-15.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-15.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fix for
[#38](https://github.com/duskglow/libniji/issues/38): a C library header included inside a C++ namespace no longer
hides a structure already defined at global scope. firefox-esr needs this.

### Summary

- **C++: a C library header included inside a namespace
  ([#38](https://github.com/duskglow/libniji/issues/38)).** A header included inside a C++ namespace no longer
  declares an incomplete structure there that hides the global one, for example `#include <time.h>` inside a
  namespace after `struct timespec` was defined, as firefox-esr does. C sees the headers unchanged.
- **Faster program start.** A dynamic program starts with 329 to 550 fewer instructions and 1 to 2 fewer page faults
  than on `snapshot-2026-12-15.1` (Zen 1 and Skylake-SP). Three changes contribute:
  - The C library and the dynamic loader are laid out with no unmapped page between their segments, so a program
    starts with up to two memory mappings fewer, and the count no longer depends on the size of the library's code.
  - The loader's start-up state shares the pages it already writes, and the C library's relocations write one
    read-only-after-relocation page fewer.
  - Two avoidable costs in the loader's start-up were removed.
- **The loader cache binds only the library it names.** A shared object the loader cache names for a library must
  now be that library: a cache entry whose object has another `DT_SONAME` is skipped, and the search goes on with the
  default directories. This also applies under `dlopen`, even when the object is already loaded under another name.
  A secure (set-user-ID or set-group-ID) program refuses a library that group or others can write when it comes from
  the cache or a default directory, libniji's own libraries included. `LD_DEBUG=trust` shows each skip.
- **Locale files are checked before use.** The locale archive and per-locale category files (including those found
  through `LOCPATH`) must be regular files that group and others cannot write, owned by one of:
  - root;
  - the real user, in a process that is not in secure mode (`AT_SECURE`: not setuid, setgid or given file
    capabilities);
  - the overflow user ID that no `uid_map` range covers, also only outside secure mode.
  A file that fails is treated as absent, so `setlocale` returns NULL for a locale only that file provided. A FIFO at
  such a path is refused by its type and never waited for. An archive or category file with a bad magic number,
  header offsets out of range or a bad category image is likewise ignored. Each refusal is reported once per file
  version to syslog (`LOG_AUTHPRIV|LOG_CRIT`, ident `niji-trust`). Outside secure mode, `LD_DEBUG=trust` also
  prints one line on standard error naming the file and the reason. The alias table (`locale.alias`) and the `iconv`
  charmaps are not checked. The check adds no system call for a root-owned file; a file owned by the real user costs
  one `getuid`.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261215.2+39c94d11738d`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261215.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261215.2-1.dsc`, with `niji_2.39+niji20261215.2.orig.tar.xz` and
  `niji_2.39+niji20261215.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-15.1, run on the attached packages | 114 steps pass, no new difference |
| The configure comparison against stock (cdiff) | no new difference; 85 packages differ (437 compared) |
| The #38 table (the owner's probe in 6 C++ standards, 9 structures inside a namespace in 3 standards each) | matches stock in every row; 6 rows compile with libniji where stock fails |
| Every installed header compiled alone in C with `-Wall -Werror` | 243 pass; 3 fail on both sides by design (`#error`) |
| The #37, #36, #35, #34, #33 and #32 rows | match stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the text smoke against stock | pass on these packages |

### Known limitations

Unchanged from [`snapshot-2026-12-15.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-15.1).

## libniji: sixty-first pre-release, 2026-12-15 (`snapshot-2026-12-15.1`)

This is the sixty-first public pre-release. `main` is promoted to commit `8d1577b2`, tagged `snapshot-2026-12-15.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-14.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-14.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fix for
[#37](https://github.com/duskglow/libniji/issues/37): C++ code that includes `<arpa/nameser.h>` and declares its own
`QUERY` compiles again. nodejs needs this, and firefox-esr through it.

### Summary

- **`<arpa/nameser.h>` and C++ programs with their own `QUERY`
  ([#37](https://github.com/duskglow/libniji/issues/37)).** The 111 BIND 4 names of `<arpa/nameser_compat.h>`
  (`QUERY`, `NOERROR`, `SERVFAIL`, `T_A`, `C_IN`, ...) now expand to the matching `ns_*` enumerators (`ns_o_query`,
  `ns_r_noerror`, ...) instead of integer literals. A C++ program that includes the header and then declares its own
  identifier with one of those names, such as `enum class state { QUERY, ... }` (nodejs through c-ares), compiles
  again. Values are unchanged. The names now need `<arpa/nameser.h>` (or `<resolv.h>`), which declares the
  enumerators, and in `#if` they evaluate as 0.
- **The start-up cost from the #36 fix is gone.** `snapshot-2026-12-14.1` listed about 200 to 300 more user
  instructions per dynamic start as a known limitation. On this commit, start-up takes 20 to 181 instructions fewer
  per program than on `snapshot-2026-12-14.1` (Zen 1 and Skylake-SP). Each start takes one more user page fault on two
  of the measured programs, and two more on `time`.
- **The loader ignores an untrusted `/etc/ld.so.cache` or `/etc/ld.so.preload`, and says so.** A file that is not a
  regular file, is writable by group or others, is too large, or is owned by someone other than root, the loader's
  owner, or (outside a secure process) the real user or an unmapped owner is treated as absent. One report goes to
  the system log.
- **A zone file that others can change is no longer read.** A zone file (`/etc/localtime`, `TZ=name`, `TZ=:file`)
  that group or others can write, or that is owned by someone other than root, is ignored. Only a process that is not
  secure admits other owners: the real user and, inside a user namespace, an owner outside the namespace (the file
  shows the overflow user ID). The program then runs in UTC, and a `LOG_AUTHPRIV|LOG_CRIT` system-log record names the
  file, once per version. A directory, a device or a file of an impossible size is ignored without a record. An
  execstack allowlist fragment or directory that is ignored now also writes a system-log record naming it.
- **A libniji loader started outside its install directory gives a clear error.** libniji's own sonames
  (`libc.so.6`, `libm.so.6`, ...) still resolve only to the directory the loader was built for, or to
  `LD_LIBRARY_PATH`. When the file there belongs to another C library, the start used to fail with
  ``version `GLIBC_PRIVATE' not found (required by libc.so.6)``. It now says which file is not libniji's C library,
  names the directory the loader takes its libraries from, and points to `LD_LIBRARY_PATH` set to the loader's
  directory. Installed loaders are not affected.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261215.1+8d1577b29689`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261215.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261215.1-1.dsc`, with `niji_2.39+niji20261215.1.orig.tar.xz` and
  `niji_2.39+niji20261215.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-14.1, run on the attached packages | 114 steps pass, no new difference |
| The configure comparison against stock (cdiff) | no new difference; 83 packages differ (437 compared) |
| The #37 table (a C++ `enum class` with the BIND names, and the names' values in C) | matches stock in every row; the C++ rows print `ok 8` |
| The #36 lazy-binding table, the #35 `gcc -aux-info` table, scipy's #34 sequence, mesa's `rtasm_execmem.c` (#33), aom's header probe (#32) | match stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Debian's `rustc-web` 1.96 built against these packages | builds |
| `h2ph` over every installed header, then `perl -c` on each `.ph`; Debian's perl header check | pass |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the text smoke against stock | pass on these packages |

### Known limitations

Unchanged from [`snapshot-2026-12-14.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-14.1),
except that its start-up cost entry is resolved (above).

## libniji: sixtieth pre-release, 2026-12-14 (`snapshot-2026-12-14.1`)

This is the sixtieth public pre-release. `main` is promoted to commit `40f3a29e`, tagged `snapshot-2026-12-14.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-13.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-13.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fix for
[#36](https://github.com/duskglow/libniji/issues/36): `dlopen` with `RTLD_LAZY` loads an object whose functions call
into another object that is not loaded yet. Xorg needs this to load its video drivers.

### Summary

- **`dlopen` with `RTLD_LAZY` binds unresolved functions at their first call
  ([#36](https://github.com/duskglow/libniji/issues/36)).** An object opened lazily (no `BIND_NOW`, no
  `LD_BIND_NOW`) whose functions call into an object that is not loaded yet now opens. Each such function is looked
  up at its first call, so an object opened later with `RTLD_GLOBAL` can define it. A call that still finds no
  definition ends the process with `symbol lookup error` and status 127, as with the reference, without running exit
  handlers or flushing stdio. Data references, `RTLD_NOW` and `LD_BIND_NOW` behave as before. Functions that can be
  resolved when the object loads are still bound at once. Start-time objects are still bound when the program
  starts; full lazy binding is later work. Xorg's video drivers, opened before the helper modules that define their
  calls, load again.
- **`getpass` reading standard input locks the stream once per line.** Another thread's read of standard input no
  longer takes bytes from the middle of a password line, and a long line is read faster.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261214.1+40f3a29e12ee`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261214.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261214.1-1.dsc`, with `niji_2.39+niji20261214.1.orig.tar.xz` and
  `niji_2.39+niji20261214.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-13.1, run on the attached packages | 113 steps pass, no new difference |
| The configure comparison against stock (cdiff) | no new difference; 83 packages differ, down from 85 (433 of 437 packages compared; four ended without data and differed in nothing last time) |
| The #36 lazy-binding table (lazy open, a later definition, a still-missing call, `RTLD_NOW`, `LD_BIND_NOW`) | matches stock in every row |
| The #35 `gcc -aux-info` table, scipy's #34 sequence, mesa's `rtasm_execmem.c` (#33), aom's header probe (#32) | match stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Debian's `rustc-web` 1.96 built against these packages | builds; its packages pass the product check |
| `h2ph` over every installed header, then `perl -c` on each `.ph`; Debian's perl header check | pass |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the text smoke against stock | pass on these packages |

### Known limitations

Unchanged from [`snapshot-2026-12-13.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-13.1).
In addition:
- Every dynamically linked program's start costs about 200 to 300 more user instructions than with
  `snapshot-2026-12-13.1`, from the relocation pass that handles lazy functions. System calls and page faults are
  unchanged. A fix is being worked on.
- A program whose `DT_RUNPATH` names the directory that holds the running libniji `ld.so` fails to start
  (`version GLIBC_PRIVATE not found`), where stock trixie runs it. System installs are not affected.

## libniji: fifty-ninth pre-release, 2026-12-13 (`snapshot-2026-12-13.1`)

This is the fifty-ninth public pre-release. `main` is promoted to commit `451aaee3`, tagged `snapshot-2026-12-13.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-12.4`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-12.4).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fix for
[#35](https://github.com/duskglow/libniji/issues/35): the headers declare functions with the typedef names, so
bindgen maps `size_t` to Rust's `usize` and mesa's OpenCL frontend (rusticl) builds. It also carries the
[#34](https://github.com/duskglow/libniji/issues/34) fix from `snapshot-2026-12-12.4`, which Yohane Linux gates
together with this one.

### Summary

- **Declarations spell the typedef names ([#35](https://github.com/duskglow/libniji/issues/35)).** The installed
  headers declare functions with the typedef names programs see with the reference (`void *malloc (size_t)`,
  `ssize_t read (int, void *, size_t)`, `__pid_t getpid (void)`, `time_t time (time_t *)`), not their base types.
  Tools that read type names see the right ones: bindgen maps `size_t` and `ssize_t` parameters to `usize` and
  `isize`, so mesa 25.0.7's rusticl builds. The types themselves are unchanged, so there is no ABI change. On this
  snapshot's headers, the issue's `gcc -aux-info` table matches stock in every row, and a header check now compares
  every installed declaration with the reference. A side effect: `<stdlib.h>`, `<string.h>`, `<strings.h>` and
  `<wchar.h>` now compile under `gcc -m32`.
- **`open_memstream` positions keep the data.** After `rewind`, `fseek(f, 0, SEEK_END)` goes to the end of what was
  written instead of 0, and a write there appends instead of replacing. A seek past the data extends it with zeros
  at once, or fails with `ENOMEM`, as the reference does. `__freadable`, `__freading` and `__fwriting` answer as
  with the reference on these streams, in every state.
- **Literal text in a `printf` format costs about an eighth of the instructions it did.** The `printf` family
  skips each run of literal text with one vector search for the next `%`, instead of reading it a byte at a time.
  `snprintf` with `"%d"` followed by 4000 bytes of text takes about 2,600 instructions per call, against about
  20,800 before. Output, return values and `%n` positions are unchanged. A format of 16 bytes or more with literal
  text takes fewer instructions than before; a shorter one takes up to 8 more.
- **Kernel UAPI headers beside libc headers.** `<linux/time.h>` or `<linux/timex.h>` now compiles together with
  `<sched.h>`, `<signal.h>`, `<sys/stat.h>`, `<fcntl.h>`, `<poll.h>`, `<sys/wait.h>` and the other headers that define
  `struct timespec`, in either order, and `<linux/kernel.h>` or `<linux/sysinfo.h>` with `<sys/sysinfo.h>`. Several
  macros (`IPTOS_*`, `IPOPT_*`, `IFNAMSIZ`, `FASYNC`, `SIGIOT`, `ELFOSABI_LINUX`, `PT_GNU_EH_FRAME`, `RUSAGE_THREAD`,
  `RUSAGE_LWP`, `IPV6_ADD_MEMBERSHIP`, `IPV6_DROP_MEMBERSHIP`) now have the replacement text programs see with the
  reference, so a program's own definition draws the same redefinition warnings.
- **`ld.so --list-diagnostics` lists every trusted system directory.** The `path.system_dirs` lines name each
  default directory the loader searches, in its search order, instead of only the first.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261213.1+451aaee3dc31`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261213.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261213.1-1.dsc`, with `niji_2.39+niji20261213.1.orig.tar.xz` and
  `niji_2.39+niji20261213.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-12.4, run on the attached packages | 113 steps pass, no new difference (the advisory header-comparison step reports one internal guard removed, recorded) |
| The configure comparison against stock (cdiff) | no new difference; 85 packages differ, down from 102 |
| The #35 `gcc -aux-info` table | matches stock in every row |
| scipy's #34 sequence and the memstream read-back table | match stock |
| mesa's `rtasm_execmem.c` (#33) and aom's header probe (#32) | compile; match stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Debian's `rustc-web` 1.96 built against these packages | builds; its packages pass the product check |
| `h2ph` over every installed header, then `perl -c` on each `.ph`; Debian's perl header check | pass |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the text smoke against stock | pass on these packages |

### Known limitations

Unchanged from [`snapshot-2026-12-11.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-11.1).
In addition: `<stdio.h>` and some other headers still define `size_t` as `unsigned long` unconditionally, so they do
not compile under `gcc -m32` (32-bit multilib builds against the shared `/usr/include`).

## libniji: fifty-eighth pre-release, 2026-12-12 (`snapshot-2026-12-12.4`)

This is the fifty-eighth public pre-release. `main` is promoted to commit `a9905c0e`, tagged `snapshot-2026-12-12.4`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-12.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-12.3).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fix for
[#34](https://github.com/duskglow/libniji/issues/34): `open_memstream` streams read back what was written, which
scipy's `MessageStream` relies on.

### Summary

- **`open_memstream` and `open_wmemstream` streams read back what was written
  ([#34](https://github.com/duskglow/libniji/issues/34)).** After `rewind`, `fseek` or `fsetpos`, `fread`, `fgetc`,
  `fgets`, `getline` and `fgetwc` return the data written instead of nothing, as scipy's `MessageStream` expects.
  `*ptr` and `*size` are set at `fflush` and `fclose` only, not at a seek. On this snapshot's packages the issue's
  sequence prints the same result as stock, and the read-back table matches stock on every line (both differed on
  12-12.3).
- **Every alias pair keeps its value whatever the program defined first.** A program that defines one name of an
  alias pair as the other before the header (for example `#define ADJ_OFFSET MOD_OFFSET` before `<sys/timex.h>`, or
  `#define SIGPOLL SIGIO` before `<signal.h>`) finds both names at their value after the header, in every order, as
  with the reference. This extends the 12-12.3 fix for `MAP_ANONYMOUS` and `MAP_ANON` to every pair of that shape.
  `<sys/mman.h>` and `<linux/mman.h>` in one unit, in either order, give the same redefinition warnings as the
  reference under `-Wsystem-headers`, and a program's own `F_GETLK` keeps `F_SETLK` and `F_SETLKW` out of
  `<fcntl.h>`. `PROT_NONE` is spelled `0x0` and `PT_HP_TLS` `(PT_LOOS + 0x0)`, so the `.ph` files `h2ph` makes of
  `<sys/mman.h>` and `<elf.h>` define neither, as with the reference's headers.
- **The loader cache written by `ldconfig` is sealed under fs-verity where the file system supports it.** A sealed
  cache cannot be rewritten in place; it is replaced by rename. Sealing never fails a write: where it is refused,
  the file is installed unsealed. `locale-archive` and the other files `localedef` writes are not sealed. A
  temporary file left by a run that died is removed before the next write.
- **`cargo xtask bench --compare` measures libniji's `libc.so.6`.** Each benchmark is also built dynamically against
  libniji's `libc.so.6` under libniji's own loader, shown as a `libniji (dynamic)` column with its ratio over glibc
  (dynamic), and with `--counters` its instructions per operation.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261212.4+a9905c0ed86b`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261212.4-1`, **experimental**.
- **Source:** `niji_2.39+niji20261212.4-1.dsc`, with `niji_2.39+niji20261212.4.orig.tar.xz` and
  `niji_2.39+niji20261212.4-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-12.3, run on the attached packages | 114 steps pass, no new difference |
| The configure comparison against stock (cdiff) | no new difference |
| scipy's #34 sequence and the memstream read-back table | match stock |
| mesa's `rtasm_execmem.c`, and the #33 probe matrix | compiles; no blocking difference from stock |
| aom's header probe and its flag table (#32) | every row matches stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Debian's `rustc-web` 1.96 built against these packages | builds; its packages pass the product check |
| `h2ph` over every installed header, then `perl -c` on each `.ph`; Debian's perl header check | pass |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the text smoke against stock | pass on these packages |

### Known limitations

Unchanged from [`snapshot-2026-12-11.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-11.1),
except that `open_memstream` read-back (#34) is fixed.

## libniji: fifty-seventh pre-release, 2026-12-12 (`snapshot-2026-12-12.3`)

This is the fifty-seventh public pre-release. `main` is promoted to commit `e7228f22`, tagged `snapshot-2026-12-12.3`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-12.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-12.2).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fix for
[#33](https://github.com/duskglow/libniji/issues/33): mesa's `rtasm_execmem.c`, which defines `MAP_ANONYMOUS` as
`MAP_ANON` before `<sys/mman.h>`, compiles.

### Summary

- **`MAP_ANONYMOUS` and `MAP_ANON` keep their value whatever the program defined first
  ([#33](https://github.com/duskglow/libniji/issues/33)).** A program that defines `MAP_ANONYMOUS` as `MAP_ANON`
  (or the reverse) before `<sys/mman.h>` finds both at the flag value after the header, as with the reference.
  `MAP_ANONYMOUS` is spelled `0x20`, as in the kernel's header. On this snapshot's headers, mesa 25.0.7's
  `rtasm_execmem.c` compiles (on 12-12.2: "MAP_ANONYMOUS undeclared"), and the issue's probe matrix, 146 cells,
  has no blocking difference from stock. A header check now covers alias pairs of the same shape.
- **`dlopen` with `RTLD_NOLOAD` sets a `dlerror` text when the file cannot be read as an object.** This covers a
  missing file, a directory, a file that is not ELF, and one with a bad ELF header. Each gets the same text as
  without the flag, so `dlerror()` after such a failure no longer returns NULL. For any other file that is not
  loaded (a valid object, an executable, an object asking for an executable stack), it still returns NULL with no
  text.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261212.3+e7228f2254ac`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261212.3-1`, **experimental**.
- **Source:** `niji_2.39+niji20261212.3-1.dsc`, with `niji_2.39+niji20261212.3.orig.tar.xz` and
  `niji_2.39+niji20261212.3-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-12.2, run on the attached packages | 113 steps pass, no new difference (one advisory header-comparison step reports attribute spellings only, recorded) |
| The configure comparison against stock (cdiff) | no new difference |
| mesa's `rtasm_execmem.c`, and the #33 probe matrix | compiles; no blocking difference from stock |
| aom's header probe and its flag table (#32) | every row matches stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Debian's `rustc-web` 1.96 built against these packages | builds; its packages pass the product check |
| `h2ph` over every installed header, then `perl -c` on each `.ph`; Debian's perl header check | pass |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the text smoke against stock | pass on these packages |

### Known limitations

Unchanged from [`snapshot-2026-12-11.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-11.1).
`open_memstream` read-back (#34, scipy) is not in this snapshot; it follows in the next one.

## libniji: fifty-sixth pre-release, 2026-12-12 (`snapshot-2026-12-12.2`)

This is the fifty-sixth public pre-release. `main` is promoted to commit `a9379f1d`, tagged `snapshot-2026-12-12.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-11.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-11.1). Snapshot 12-12.1
was not published: its validation found two build defects, which this snapshot fixes.

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fix for
[#32](https://github.com/duskglow/libniji/issues/32): `<stdio.h>` declares `fseeko` and `ftello` under
`-std=c99 -D_LARGEFILE_SOURCE`, which aom's build uses.

### Summary

- **`_LARGEFILE_SOURCE` declares `fseeko` and `ftello` in every language mode
  ([#32](https://github.com/duskglow/libniji/issues/32)).** `<stdio.h>` under `-std=c99 -D_LARGEFILE_SOURCE` declares
  both, as with the reference. Under a strict mode with `_LARGEFILE64_SOURCE` alone, the headers show the `*64`
  functions without `off64_t` and the other names the reference keeps for POSIX modes. Checked on this snapshot's
  headers with the issue's probe and its whole flag table: every row matches stock.
- **Reproducible builds.** Building one source twice now gives the same `libc.a` and `libc.so.6` layout. The build's
  trace of its threaded fork probe no longer depends on which thread the build host happened to schedule first. On
  this snapshot, the six product builds (the `.dsc` and the binNMU, each as system library and beside glibc, and
  `build.sh`'s two) are identical, and the packages from the `.dsc` equal `build.sh`'s byte for byte.
- **A static program takes only the parts of `libc.a` it uses.** `libc.a` carries libniji's Rust code as one archive
  member per section instead of one large member. An ordinary static link (no `--gc-sections`) therefore pulls only
  the functions and data its references reach, with the same generated code. `libc.so.6` is unchanged.
- **`libc.so.6`'s start-up code laid out for dynamic programs.** The build traces `libc.so.6` in dynamically linked
  programs started by libniji's loader, and groups the functions they run with the start-up code. Page faults per
  start, measured on a Haswell-EP host against the same build without this change:

  | Program | Before | After |
  |---|---|---|
  | Empty dynamic program | 50 | 48 |
  | `ls /usr` | 114 | 109 |
  | `gzip --version` | 72 | 69 |
  | `sort --version` | 221 | 217 |

  17 of 23 measured programs take fewer, 4 the same, and 2 one more each.
- **Wide string functions read only as far as their answer.** These functions no longer measure the whole string, or
  the set or delimiter string they are given, before they start:
  - `wcscmp`, `wcscoll`, `wcscasecmp`, `wcschr`, `wcsspn`, `wcscspn`, `wcspbrk` and `wcstok`;
  - every `wcsto*` conversion;
  - `strtok`, `strtok_r` and `strsep`.

  `wcslen`, `wcsnlen` and the functions that need the whole wide string measure it with a vector scanner. Results,
  end pointers and `errno` are unchanged.
- **Locale facts derived once.** Some facts are now derived once per locale, at the first call that needs them, not
  on every call:
  - `LC_TIME`'s string encoding, eras and alternative digits, as `strptime` and `strftime` read them;
  - `LC_NUMERIC`'s wide radix and thousands separator, as the wide `strtod`/`wcstol` family and the wide `scanf`
    read them.

  Results are unchanged.
- **`fork` children of threaded programs.**
  - A child never waits for a library lock that a vanished thread held, so `opendir`, `closedir`, `setlocale` and
    the like no longer hang there. A `DIR` another thread was reading at the fork is refused in the child.
  - A child forked while another thread was inside `system` keeps `SIGINT` and `SIGQUIT` ignored, as POSIX asks.
  - A child reuses the cached memory of ended threads for its first thread, instead of mapping a new stack.
- **A thread may end inside a `glob` call-out.** `pthread_exit`, cancellation or a C++ exception in `errfunc` or a
  `GLOB_ALTDIRFUNC` function now unwinds through `glob`: cleanup handlers run, `pthread_join` returns the value, and
  the directory `glob` had open is closed. The process used to abort.

Other changes:

- **Header attributes match the reference's declarations.**
  - `const` is no longer declared on functions that may set `errno` or depend on the rounding mode (`cos`, `sin`,
    `tanh`, `fma`, `rint` and others).
  - `pure` is no longer declared on the wide-character classifiers.
  - `warn_unused_result` follows the reference: `abs` and kin under `_FORTIFY_SOURCE`; `strdup` without it.

  This matters only to builds with `-fno-builtin`.
- **One notion of "single-threaded" for the library's own locks.** The library decides whether to skip a lock from
  its own private thread mode only. `__libc_single_threaded` stays exported and correct for programs, but writing it
  no longer changes any lock. After `clone` with `CLONE_VM`, the locks are taken.
- **Address space.**
  - The locale record table no longer reserves 112 KiB of `.bss` in every process.
  - Freed small blocks serve nearby smaller sizes before a new slab is mapped.
- **A static program that replaces `malloc`, `free`, `calloc` and `realloc`** gets the library's internal
  allocations through its own functions too, as a dynamic program already did.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261212.2+a9379f1d352a`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261212.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261212.2-1.dsc`, with `niji_2.39+niji20261212.2.orig.tar.xz` and
  `niji_2.39+niji20261212.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-11.1, run on the attached packages | 113 steps pass, no new difference (one advisory header-comparison step reports attribute spellings only, recorded) |
| The configure comparison against stock (cdiff) | no new difference |
| aom's header probe and its flag table (#32) | every row matches stock |
| Six product builds, and packages from the `.dsc` against `build.sh` | identical |
| Debian's `rustc-web` 1.96 built against these packages | builds; its packages pass the product check |
| `h2ph` over every installed header, then `perl -c` on each `.ph`; Debian's perl header check | pass |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, the wide-string text smoke against stock | pass on these packages |

### Known limitations

Unchanged from [`snapshot-2026-12-11.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-11.1).

## libniji: fifty-fifth pre-release, 2026-12-11 (`snapshot-2026-12-11.1`)

This is the fifty-fifth public pre-release. `main` is promoted to commit `a1f8db99`, tagged `snapshot-2026-12-11.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-10.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-10.2).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fix for
[#31](https://github.com/duskglow/libniji/issues/31): Perl's `h2ph` now writes `.ph` files that compile for every
installed header.

### Summary

- **Perl's `h2ph` translates every installed header ([#31](https://github.com/duskglow/libniji/issues/31)).**
  `<sys/socket.h>`, `<sys/stat.h>`, `<sys/prctl.h>` and `<sys/rseq.h>` now test for their kernel header in a form
  `h2ph` can turn into Perl, so `h2ph` over the installed headers writes `.ph` files that all compile; Debian's perl
  header check passes, including `sys/socket.ph`. On this snapshot's packages: 0 of 2,234 `.ph` files fail
  (12-10.2: 4). C and C++ programs see the same declarations as before.
- **`h2ph` sees the enumeration constants.** The `.ph` files now define the constants libniji's headers declare in an
  enumeration without a name, with the values C sees (`MSG_PEEK`, `SHUT_RDWR`, `SCM_RIGHTS`, the `si_code` values,
  `_SC_*` and others), so a Perl program that requires `sys/socket.ph` and uses `MSG_PEEK` runs. Known limitation:
  `h2ph` translates a character constant with an escape (`'\0'`) as the backslash's code, so `_POSIX_VDISABLE` and a
  few terminal and tar constants have a wrong value in the `.ph` files, as with stock.
- **Dynamic start-up 14 to 20 percent cheaper.** Measured in one run against 12-10.2's packages with the same kit, on
  two CPU classes (AMD Zen 1 and Intel Skylake-SP): 14.3 to 19.5 percent fewer user instructions on every start-up
  row, 4 or 5 fewer page faults, and one system call fewer. For example an empty position-independent program:
  133,978 to 114,837 instructions. The dynamic loader now reads each object's dynamic array and program headers once,
  hashes symbol names eight bytes at a time, and maps less at start; `dlopen` of 52 libraries takes about 4.5 percent
  fewer instructions.
- **The heap returns emptied memory on its own.** Each heap shard keeps at most 4 emptied slabs (1 MiB) resident;
  past that, the pages of the oldest are returned when another slab empties, so a long-running program's resident
  size falls after a peak without a `malloc_trim` call. Tunable: `niji.malloc.keep_empty_slabs` (0 to 256).

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261211.1+a1f8db99918a`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261211.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261211.1-1.dsc`, with `niji_2.39+niji20261211.1.orig.tar.xz` and
  `niji_2.39+niji20261211.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-10.2, run on the attached packages | 114 steps pass, no new difference |
| `h2ph` over every installed header, then `perl -c` on each `.ph` (#31) | 0 of 2,234 fail; Debian's perl header check passes |
| Go cgo programs with an empty TLS image (#30) | start, dynamically and statically linked |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing | pass on these packages |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical |

### Known limitations

- **x87 hyperbolic functions differ from stock in the last place.** `tanhl(0.5L)` differs from stock trixie by 2 ulp
  and six other inputs by 1 ulp; libniji's results are within 0.42 ulp of the exact value, stock's up to 1.58 ulp.
- **Restrictive sandboxes.** A program's first `pthread_create` still asks for the kernel release, and a sweep found
  wrappers that issue a different or an extra system call compared with stock. A filter that allows `clone` but
  kills `uname` would stop thread creation. Work to run the test suites under the seccomp profiles servers use is
  under way.

## libniji: fifty-fourth pre-release, 2026-12-10 (`snapshot-2026-12-10.2`)

This is the fifty-fourth public pre-release. `main` is promoted to commit `0f20730b`, tagged `snapshot-2026-12-10.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-10.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-10.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fix for
[#30](https://github.com/duskglow/libniji/issues/30): Go programs built with cgo now start.

### Summary

- **Go cgo programs start ([#30](https://github.com/duskglow/libniji/issues/30)).** Go's internal linker writes a
  `PT_TLS` segment with no initialisation image (only zero-initialised thread-local data) whose address lies outside
  the object's segments. The loader refused such a program with "the TLS image lies outside the object's segments".
  It now starts and opens it; a non-empty image outside every segment is still refused. Checked on this snapshot's
  packages with real cgo programs (Go 1.24.4), dynamically linked and statically linked against this `libc.a`; both
  failed on 12-10.1.
- **`powl` about 70 times cheaper.** It now builds on the `long double` logarithm and exponential kernels and uses
  384-bit arithmetic only for subnormal results and the rare argument those kernels cannot settle. Instructions per
  call: 100,751 to 1,442 (stock: 666). Results are unchanged: correctly rounded in every rounding mode.
- **Start-up:** every start-up row takes 2 to 8 fewer instructions, with the same page faults and system calls.

Other changes:

- `cargo xtask affected --run --repeat N` builds once and reruns the selected tests N times (development tooling).

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261210.2+0f20730baf07`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261210.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261210.2-1.dsc`, with `niji_2.39+niji20261210.2.orig.tar.xz` and
  `niji_2.39+niji20261210.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-10.1, run on the attached packages | 114 steps pass, no new difference |
| The configure comparison against stock (cdiff) | no new difference; the rows that moved are a timing-sensitive lock probe, as before |
| Go cgo programs with an empty TLS image (#30) | start, dynamically and statically linked |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, x87 hyperbolic functions | pass on these packages |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical |

### Known limitations

- **Perl's `h2ph`** ([#31](https://github.com/duskglow/libniji/issues/31)) turns `sys/socket.h`, `sys/stat.h`,
  `sys/prctl.h` and `sys/rseq.h` into `.ph` files that do not compile. Fixed on `next`; in the next snapshot.
- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the kernel
  release. A filter that allows `clone` but kills `uname` would stop thread creation.
- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- `dlopen` with `RTLD_NOLOAD` of a library that is not loaded returns `NULL` without a `dlerror` message.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: fifty-third pre-release, 2026-12-10 (`snapshot-2026-12-10.1`)

This is the fifty-third public pre-release. `main` is promoted to commit `ff1a0bf9`, tagged `snapshot-2026-12-10.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-09.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-09.2).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries a faster program start, a faster dynamic loader and faster
`scanf`. The fix for [#30](https://github.com/duskglow/libniji/issues/30) (Go programs with an empty TLS image) is
not in this snapshot; it follows in the next one.

### Summary

- **Every dynamically linked program starts with fewer instructions.** The loader walks its start-up tables once
  and keeps what it derived. On Zen 1 and Skylake-SP every libniji start-up row takes 21,300 to 26,700 fewer user
  instructions and 2 to 3 fewer page faults, with the same system calls. For example, a minimal position-independent
  program on Zen 1 goes from 155,637 to 134,332 instructions and from 51 to 48 page faults.
- **Faster `dlopen` and first `dlsym`.** The loader keeps what it derived about each start-time object (its headers,
  dynamic array, symbol tables and `DT_SONAME`) for the life of the process, so the first `dlsym` or `dlopen` no
  longer reads the loaded objects again, and a `dlopen` checks only the new objects' symbol versions. Opening 52
  common libraries one after another takes about half the instructions it did (29.8 to 16.0 million).
- **Faster `scanf`.** It reads its input a window at a time instead of one character per call: `fscanf` takes fields
  straight from the stream's buffer, `sscanf` no longer measures its whole string first, and integer and floating
  fields are parsed in place. `fscanf("%d")` and `sscanf("%lf")` take about 60% and 50% fewer instructions, with the
  same behaviour.

Other changes:

- `fopen` and `fclose` use no atomic instructions while the process has one thread; once a thread is created they go
  back to atomic instructions for good.
- `read`, `write`, `pread` and `pwrite` are the bare system call until the process makes its first cancellation
  request, and `fstat`, `stat`, `lstat`, `fstatat` (and their `64` names) and `statx` are always the bare system
  call. Every argument now goes to the kernel untested, so a NULL buffer gets the kernel's answer, as with the
  reference: `read(fd, NULL, n)` on a directory fails with `EISDIR`, and `write` of a NULL buffer to `/dev/null`
  returns the count. Cancellation, `errno` and `SA_RESTART` behaviour are unchanged.
- `asprintf` builds its result on the stack first and makes one allocation instead of two, as stock does.
- A `dlopen`ed object mapped between the segments of the program or of `ld.so` is now always taken for itself (for
  its `RUNPATH`, `$ORIGIN` and `RTLD_NODELETE` pin), never for the object around it.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261210.1+ff1a0bf92ee3`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261210.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261210.1-1.dsc`, with `niji_2.39+niji20261210.1.orig.tar.xz` and
  `niji_2.39+niji20261210.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-09.2, run on the attached packages | 114 steps pass, no new difference |
| The configure comparison against stock (cdiff) | no new difference; one timing-sensitive diffutils row changed class, as before |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, x87 hyperbolic functions | pass on these packages |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical |

### Known limitations

- **Go programs with an empty TLS image** ([#30](https://github.com/duskglow/libniji/issues/30)): fixed on `next`,
  in the next snapshot.
- **Perl's `h2ph`** ([#31](https://github.com/duskglow/libniji/issues/31)) turns `sys/socket.h`, `sys/stat.h`,
  `sys/prctl.h` and `sys/rseq.h` into `.ph` files that do not compile. A fix is in testing.
- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the kernel
  release. A filter that allows `clone` but kills `uname` would stop thread creation.
- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- `dlopen` with `RTLD_NOLOAD` of a library that is not loaded returns `NULL` without a `dlerror` message.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: fifty-second pre-release, 2026-12-09 (`snapshot-2026-12-09.2`)

This is the fifty-second public pre-release. `main` is promoted to commit `e0eb6cee`, tagged `snapshot-2026-12-09.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-09.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-09.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries much faster x87 hyperbolic functions and a smaller heap
footprint.

### Summary

- **x87 hyperbolic functions about 50 to 100 times cheaper.** `sinhl`, `coshl`, `tanhl`, `asinhl`, `acoshl` and
  `atanhl` are now built on the shared exponential and logarithm cores with one rounding test, instead of a slow
  general path. User instructions per call: `sinhl` 42,532 to 879, `coshl` 42,505 to 801, `tanhl` 49,376 to 843,
  `asinhl` 86,588 to 841, `acoshl` 82,256 to 1,054, `atanhl` 76,148 to 965. They were checked on 24 million calls
  across the 4 rounding modes with no mismatch. On this snapshot's smoke test they are correctly rounded on every
  line (at most 0.42 ulp from the exact value); stock trixie is up to 1.58 ulp off on the same inputs, so a few
  results differ from stock by up to 2 ulp, with libniji the closer one.
- **Smaller heap footprint.** The heap's per-class bookkeeping is sized by need and kept out of band. Static page
  faults on Skylake-SP: `ls -l` in `en_US.UTF-8` 3,004 to 2,764, `ls -lR` 2,784 to 2,554, `du` 2,934 to 2,884,
  `sed` 237 to 227, with no more instructions.

Other changes:

- A test of `regcomp` running out of memory now states its size bound instead of assuming one.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261209.2+e0eb6cee94f1`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261209.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261209.2-1.dsc`, with `niji_2.39+niji20261209.2.orig.tar.xz` and
  `niji_2.39+niji20261209.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-09.1, run on the attached packages | 114 steps pass, no new difference |
| The configure comparison against stock (cdiff) | same result as 12-09.1: no difference |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing, x87 hyperbolic functions | pass on these packages |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical |

### Known limitations

- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the kernel
  release. A filter that allows `clone` but kills `uname` would stop thread creation.
- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- `dlopen` with `RTLD_NOLOAD` of a library that is not loaded returns `NULL` without a `dlerror` message.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: fifty-first pre-release, 2026-12-09 (`snapshot-2026-12-09.1`)

This is the fifty-first public pre-release. `main` is promoted to commit `419a9314`, tagged `snapshot-2026-12-09.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-08.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-08.2).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries a new float parser, `dlmopen`, and faster start-up for programs
that embed large libraries.

### Summary

- **One float parser.** `strtof`, `strtod` and `strtold`, their wide and `_l` forms, `atof` and the `scanf` family
  now share one parser: an exact fast path for short inputs, a product-based path for every rounding mode and for
  the x87 `long double` format, and the arbitrary-precision path only as a fallback. User instructions per call in
  the benchmark rows: `strtof_pi` 3,837 to 272, `strtod_1e300` 6,213 to 743, `sscanf_lf` 3,925 to 3,342. It was
  cross-checked against the arbitrary-precision path on 10 million random inputs per format (`float`, `double`,
  x87 `long double`) in each of the 4 rounding modes, plus published hard cases.
- **`dlmopen` is provided.** A namespace loads its own copies of the libraries it opens, with their own data and
  lookup scope. There is one C library per process, shared by every namespace, so the heap, `stdio`, `errno`, the
  locale and `environ` are the process's. Namespaces are not limited to 16, and `dl_iterate_phdr` lists the objects
  of every namespace. These differences are listed in `docs/differences-from-glibc.md`.
- **Faster start for programs with many symbolic relocations.** Each symbol is looked up once per object, so
  `vim --version` starts in 7.9 million user instructions instead of 21.1 million. Small programs' start-up is
  unchanged (within 0.04%).
- **Leaner start-up.** The dynamic loader's stack at `main` shrank from 41,128 to 33,304 bytes: 2 fewer page faults
  and about 350 fewer user and 8,400 fewer kernel instructions per dynamic start.
- **Faster locale loading.** `setlocale(LC_ALL, "en_US.UTF-8")` from the locale archive takes 55.6k instructions
  instead of 122.5k, 28 page faults instead of 47, and 14 system calls instead of 21.
- **Faster `getaddrinfo_a`.** One request costs 46.9k user instructions instead of 57.8k.

Other changes:

- `zdump` warnings and `zic -t` with an absolute path now behave as stock's.
- A `$PLATFORM` expansion reads the CPU vendor only when a path uses it.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261209.1+419a9314d1c6`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261209.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261209.1-1.dsc`, with `niji_2.39+niji20261209.1.orig.tar.xz` and
  `niji_2.39+niji20261209.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-08.2, run on the attached packages | 113 steps pass, no new difference; one step recorded as a known failure now passes (the `zdump` fix) |
| The configure comparison against stock (cdiff) | 437 packages, 183,016 probes: no difference |
| Yohane Linux's probes, ISO-2022-JP and UTF-7 conversions, float parsing | 28 of 28 match stock trixie |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical, 9 of 9 |

### Known limitations

- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the kernel
  release. A filter that allows `clone` but kills `uname` would stop thread creation.
- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- `dlopen` with `RTLD_NOLOAD` of a library that is not loaded returns `NULL` without a `dlerror` message.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: fiftieth pre-release, 2026-12-08 (`snapshot-2026-12-08.2`)

This is the fiftieth public pre-release. `main` is promoted to commit `cd0fe254`, tagged `snapshot-2026-12-08.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-08.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-08.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the `<nss.h>` declaration rpcbind needs, the `iconv`
conversions Yohane Linux asked for, and two address-space reductions toward
[#21](https://github.com/duskglow/libniji/issues/21).

### Summary

For Yohane Linux:

- **`<nss.h>` declares `__nss_configure_lookup`.** `libc.so.6` already exported
  `int __nss_configure_lookup (const char *, const char *)`; the header now declares it, so rpcbind built with
  `HAVE_NSS_H` compiles without an implicit declaration.
- **`iconv` converts ISO-2022-JP, UTF-7 and UTF-7-IMAP.** `iconv_open` and the `iconv` utility accept `ISO-2022-JP`
  (also `CSISO2022JP`, `ISO2022JP`; Japanese mail and manual pages), `UTF-7` (also `UTF7`) and `UTF-7-IMAP` (IMAP
  mailbox names), in both directions, and `iconv -l` lists them. They carry their shift state across calls and return
  to the initial state when flushed. They match the reference conversion on 8,820 probed cases (invalid input,
  sequences split across calls, small output buffers, `//IGNORE`, `//TRANSLIT`). One deliberate difference keeps
  transliterated ISO-2022-JP output well-formed when the output buffer fills after an escape; it is listed in
  `docs/differences-from-glibc.md`. The rest of the ISO-2022 family and the stateful EBCDIC sets are still
  unsupported.
- **Less address space in a UTF-8 locale.** The first `setlocale` with a non-"C" `LC_CTYPE` no longer sets up the
  dynamic loader's `dlopen` state (528 KiB of address space) to find the compatibility ctype objects. `find` over 3
  files maps 76 KiB more in `C.UTF-8` than in `C` (was 592 KiB), and 3,068 KiB more in `en_US.UTF-8` (was 3,584 KiB).
- **Less address space under `ulimit -v` for a growing heap.** A heap segment whose next growth step is partly taken
  by another mapping (the locale archive, another segment's head) now grows by the slabs that fit instead of ending
  early. `find` over 200,000 files in `en_US.UTF-8` needs 768 KiB less `ulimit -v` at some layouts.

Other changes:

- **Faster thread exit in plain C programs.** A `pthread_exit`, or an acted-on cancellation, in a dynamic program with
  no unwinder loaded no longer walks the thread's stack when no loaded object has a function with unwind work: 31,278
  to 5,171 user instructions per thread life at call depth 0, and 52,555 to 5,227 at depth 10 (stock glibc: 9,542 and
  22,169). The answer is kept until a `dlopen` or `dlclose`; a library with unwind work loaded later turns the walk
  back on. A thread that exits or is cancelled inside a `glob` call-out (`errfunc`, the `GLOB_ALTDIRFUNC` functions)
  ends the process, as before; this is now listed in the differences from glibc.
- **`pthread_getattr_np` makes no scheduling system call.** It reports a thread's scheduling policy and priority from
  the record libniji keeps per thread, so a program whose seccomp filter forbids `sched_getscheduler` and
  `sched_getparam` can read its threads' attributes. `pthread_getschedparam` asks the kernel once per thread and keeps
  the answer, and the reported policy includes `SCHED_RESET_ON_FORK` when it was set.
- **An executable-stack allowlist.** An object that asks for an executable stack (`-z execstack`, or a GCC nested
  function taken by address) is still refused by default, and can now be accepted per object: list its resolved path
  (after symbolic links), one per line, in a fragment `/usr/lib/niji/execstack.d/*.conf` (vendor) or
  `/etc/niji/execstack.d/*.conf` (administrator; a file of the same name replaces the vendor's, and an empty one masks
  it). The fragment, the object and their directories must be owned by root and not writable by group or others.
  Lines are exact paths, not patterns, and a set-user-ID or set-group-ID process ignores the list.
  `LD_DEBUG=execstack` logs each acceptance on standard error. A normal start reads none of these files.
- **`L_SET`, `L_INCR` and `L_XTND`.** `<unistd.h>`, `<sys/file.h>` and `<signal.h>` can be included together in
  either order with `-Wsystem-headers -Werror`, in C and C++.
- **`<sys/syscall.h>` names every system call the kernel headers name.** `SYS_<name>` is defined for every
  `__NR_<name>`, including `SYS_uretprobe` (335) and `SYS_mseal` (462) with Linux 6.12 kernel headers.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261208.2+cd0fe2543762`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261208.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261208.2-1.dsc`, with `niji_2.39+niji20261208.2.orig.tar.xz` and
  `niji_2.39+niji20261208.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-08.1, run on the attached packages | 112 steps pass, no new difference |
| The configure comparison against stock (cdiff) | done before publication: no new difference |
| Yohane Linux's probes, plus ISO-2022-JP and UTF-7 conversions | pass on these packages |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical, 9 of 9; reprepro accepts the upload |

### Known limitations

- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the kernel
  release. A filter that allows `clone` but kills `uname` would stop thread creation.
- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- `dlmopen` is not provided yet.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: forty-ninth pre-release, 2026-12-08 (`snapshot-2026-12-08.1`)

This is the forty-ninth public pre-release. `main` is promoted to commit `eb631ebb`, tagged `snapshot-2026-12-08.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-03.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-03.2).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU). It carries the fixes for the five problems Yohane Linux reported on 12-06
and 12-08.

### Summary

Fixes for Yohane Linux's reports:

- **`__always_inline` and the rest of the `<sys/cdefs.h>` declaration vocabulary; `<bits/wordsize.h>` and
  `<bits/poll.h>` installed.** `<sys/cdefs.h>`, and every header that includes it, defines `__always_inline`,
  `__attribute_const__`, `__attribute_noinline__`, `__extern_inline`, `__flexarr`, `__glibc_has_attribute`, `__bos`
  and the other declaration helpers glibc 2.39 defines, in the same feature-macro configurations. btrfs-progs 6.14
  compiles. `<bits/poll.h>` exists, so rpcbind 1.2.7, which includes it after `<poll.h>`, compiles. As with glibc
  2.39, `<bits/poll.h>` included before `<poll.h>` or `<sys/poll.h>` is an error.
- **`struct statx` follows the installed kernel headers.** With `_GNU_SOURCE`, and in C++, `<sys/stat.h>` takes
  `struct statx` and the `STATX_*` names from the kernel's `<linux/stat.h>` when it is installed, so a newer
  linux-libc-dev's members come through. xfsprogs 6.13 builds with Debian's 6.12 kernel headers. Where `__USE_MISC`
  is defined, `<sys/prctl.h>` takes the kernel's `<linux/prctl.h>` and `<sys/socket.h>` takes the kernel's
  `<asm/socket.h>` in the same way. The kernel header may be included before or after libniji's.
- **`<sys/syscall.h>` replaces a program's own earlier `SYS_<name>`.** Each `SYS_<name>` is the kernel's number even
  when the program defined a fallback before the include. boost 1.83's fibers (`SYS_futex`) compile.
- **Creating threads makes no `prlimit64` call.** The start code reads the default thread stack size, the
  `RLIMIT_STACK` soft limit, once before `main`. A program that installs a seccomp filter after start-up without the
  rlimit calls can create threads; chrony's `-F 1` is one. A `setrlimit(RLIMIT_STACK)` after start-up no longer
  changes the default stack size of new threads; `pthread_attr_setstacksize` and `pthread_setattr_default_np` still
  do. Each process start costs about 22 more user instructions and one more system call.
- **A plain `ldconfig` run is quiet.** Without `-v`, `ldconfig` no longer prints its scan diagnostics: a missing or
  unreadable configured directory, a directory reached twice (on a merged-`/usr` system, `/usr/lib` after `/lib`), or
  the dynamic linker in a scanned directory. So `libc-bin`'s postinst no longer shows them on an upgrade. `-v` prints
  them as before, as stock does. A configuration file that exists but cannot be read is now reported with or without
  `-v`, as stock does. The cache written is unchanged.

Other changes:

- **`<signal.h>` and `<unistd.h>` define `TEMP_FAILURE_RETRY` identically.** A unit that includes both no longer
  gets a "redefined" diagnostic in `-I` builds or with `-Wsystem-headers`, in either order.
- **`_NL_LOCALE_NAME`, `static_assert` and `_STDIO_H`.** These are now defined, and `struct __locale_struct` is
  complete. A Perl XS module built against libniji's headers now has the handshake key of a perl built for the
  reference system, and loads into it. gnulib's localename module compiles: gettext's object is checked, and the full
  builds of the other packages that use it are not yet rerun.
- **`iconv -l` lists more names.** It also lists the names in the installed charmaps' headers: 1028 names instead of
  982 with the reference system's charmaps, and every listed name converts.
- **Threads cost fewer instructions.** A thread that is created, returns and is joined takes about 1,200 user
  instructions in a static program and 1,350 in a dynamic one (stock glibc: 2,285). In a dynamic program, a plain-C
  `pthread_exit` at call depth 0 takes 32,074 instead of 59,558. That is still above stock's 8,802, because the
  unwinder walks the thread's stack.
- **For contributors:** each difference from glibc is now a fragment under `docs/differences.d/`, and
  `docs/differences-from-glibc.md` is generated from them. `cargo xtask so` restores earlier products when none of
  their inputs changed (`NIJI_SO_CACHE=0` turns this off).

The `iconv`, `_NL_LOCALE_NAME`, thread-cost and `cargo xtask so` items landed before 12-03.2, but no earlier
snapshot's notes described them.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261208.1+eb631ebb95a7`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261208.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261208.1-1.dsc`, with `niji_2.39+niji20261208.1.orig.tar.xz` and
  `niji_2.39+niji20261208.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-03.2, run on the attached packages | 113 steps pass; 1 advisory difference (the header comparison lists 12 libniji-internal macros as removed). Recorded differences: the start-up cost of the thread-stack change above, and one-instruction median moves whose minimum is unchanged |
| The configure comparison against stock (cdiff) | done before publication: no new difference. One package (readline) was rerun once after a configure test was ended by a signal, and gave the same rows as 12-03.2 |
| Yohane Linux's own probes for the five reports | pass on these packages, dynamic and static; on 12-03.2's packages six of them failed and the sandboxed thread probe was killed |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical, 9 of 9 |
| The `.dsc` built as a binNMU (`+0yohane1`) in the same root | builds; 7 packages carry the suffix, `locales` and `libc-l10n` do not; all 18 packages of both builds carry the expected `Source` field; reprepro accepts both uploads |
| The `.dsc` built with Debian's `rustc-web` 1.96.0 in a second clean root | builds; all 9 packages pass the product check; every layout budget is met |

### Known limitations

- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` no longer asks for the stack
  limit, but it still asks for the kernel release at that point. A filter that allows `clone` but kills `uname` would
  stop thread creation.
- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- `dlmopen` is not provided yet.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: forty-eighth pre-release, 2026-12-03 (`snapshot-2026-12-03.2`)

This is the forty-eighth public pre-release. `main` is promoted to commit `c17149fb`, tagged `snapshot-2026-12-03.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-03.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-03.1).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU).

### Summary

- **Packages name their source version when their own version differs.** Debian policy asks for
  `Source: <name> (<source version>)` in a binary package whose version is not the source package's version. A
  binNMU build of 12-03.1 wrote only `Source: niji`, and an archive tool (reprepro) refused the packages. Now:
  - every package built as a binNMU carries `Source: niji (<source version>)`;
  - `niji6` and `niji6-dev`, whose version always differs from the source version, carry it in a plain build too;
  - `locales` and `libc-l10n`, and the other packages in a plain build, keep `Source: niji`.

  In throwaway repositories, reprepro accepts both the plain and the binNMU uploads.
- **Documentation:** `docs/RELEASE-NOTES.md` now carries the notes of the forty-sixth pre-release. The notes of
  12-03.1 said so already, but that change landed after 12-03.1's commit.

The configure comparison of `snapshot-2026-12-03.1`, still running when it was published, finished with no new
difference.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261203.2+c17149fb3d0d`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261203.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261203.2-1.dsc`, with `niji_2.39+niji20261203.2.orig.tar.xz` and
  `niji_2.39+niji20261203.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root with gcc
14.2 and upstream's rustc 1.95.0.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-03.1, run on the attached packages | 113 steps pass; 1 recorded difference (a start-up count 1 instruction lower with byte-identical libraries, back to 12-02.2's value). The configure comparison runs after publication (see below) |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical, 9 of 9 |
| The `.dsc` built as a binNMU (`+0yohane1`) in the same root | builds; 7 packages carry the suffix, `locales` and `libc-l10n` do not; all 18 packages of both builds carry the expected `Source` field; reprepro accepts both uploads |
| The `.dsc` built with Debian's `rustc-web` 1.96.0 in a second clean root | builds; all 9 packages pass the product check; every layout budget is met |

The configure comparison against stock (cdiff) takes about two and a half hours and is still running at publication.
For snapshots that carry a fix Yohane Linux is waiting for, it runs after publication. If it finds a new difference,
the fix goes into the next snapshot.

### Known limitations

Unchanged from 12-03.1:

- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the stack
  limit and the kernel release at that point. A filter that allows `clone` but refuses those calls would make thread
  creation fail.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- `dlmopen` is not provided yet.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: forty-seventh pre-release, 2026-12-03 (`snapshot-2026-12-03.1`)

This is the forty-seventh public pre-release. `main` is promoted to commit `9ee980d0`, tagged `snapshot-2026-12-03.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-02.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-02.2).

It is published for Yohane Linux, which ships its own build of libniji from the source package and builds every
package as a binary-only rebuild (binNMU).

### Summary

- **The source package builds as a binNMU.** A binNMU puts a binary-only entry on top of `debian/changelog` and adds a
  suffix to the binary version (for example `+0yohane1`). The build used to read only the top changelog entry and
  stopped. Now:
  - the libniji commit and the version's date, serial and revision come from the first entry that is not
    binary-only;
  - every Architecture: any package (`libc6`, `libc6-dev`, `libc6-dbg`, `libc-bin`, `libc-dev-bin`, `niji6`,
    `niji6-dev`) carries the binNMU version, which sorts above the plain one; `niji6` becomes
    `0.0~snapshot<date>.<n>+<commit>+0yohane1`;
  - `locales` and `libc-l10n` (Architecture: all, never rebuilt by a binNMU) keep the source version;
  - `(= ...)` relations among the Architecture: any packages use the binary version, and a relation on an
    Architecture: all package would use the source version;
  - the package checks take `--binnmu` and refuse a package missing the suffix, a suffix where none belongs, or
    packages from more than one source version.

  A plain build of the unchanged `.dsc` gives byte-identical packages before and after the change.
- **Documentation:** `docs/RELEASE-NOTES.md` now carries the notes of the forty-sixth pre-release.

The configure comparison of `snapshot-2026-12-02.2`, still running when it was published, finished with one
difference: a file-system timestamp-resolution probe in diffutils' configure, whose answer varies with timing on every
side, the reference C libraries included. It is recorded as timing noise.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261203.1+9ee980d0dcd9`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261203.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261203.1-1.dsc`, with `niji_2.39+niji20261203.1.orig.tar.xz` and
  `niji_2.39+niji20261203.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root with gcc
14.2 and upstream's rustc 1.95.0.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-02.2, run on the attached packages | 112 steps pass; 3 new differences, each explained and recorded (the binNMU checks' new output lines, a start-up count 1 instruction higher with byte-identical libraries, and a validation step that now passes). The configure comparison runs after publication (see below) |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical, 9 of 9 |
| The `.dsc` built as a binNMU (`+0yohane1`) in the same root | builds; 7 packages carry the suffix, `locales` and `libc-l10n` do not; the package checks pass with `--binnmu` |
| The `.dsc` built with Debian's `rustc-web` 1.96.0 in a second clean root | builds; all 9 packages pass the product check; every layout budget is met |

The configure comparison against stock (cdiff) takes about two and a half hours and is still running at publication.
For snapshots that carry a fix Yohane Linux is waiting for, it runs after publication. If it finds a new difference,
the fix goes into the next snapshot.

### Known limitations

Unchanged from 12-02.2:

- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the stack
  limit and the kernel release at that point. A filter that allows `clone` but refuses those calls would make thread
  creation fail.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- `dlmopen` is not provided yet.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: forty-sixth pre-release, 2026-12-02 (`snapshot-2026-12-02.2`)

This is the forty-sixth public pre-release. `main` is promoted to commit `12bd93dc`, tagged `snapshot-2026-12-02.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-02.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-02.1).

It is published for Yohane Linux, whose build of the source package with its own Rust compiler stopped at one of
libniji's start-up layout budgets.

### Summary

- **The source package builds with a compiler libniji is not pinned to.** The build checks how many 64 KiB windows
  the start-up code of each program mode needs. That count is a performance budget tuned to the pinned compiler's
  code generation, not a correctness check. A different compiler can lay out a little more code and need one more
  window. With a compiler other than the pinned one, a count over its budget is now printed in the build log as a
  report, naming the windows used against the budget, and the build continues. With the pinned compiler it still stops
  the build, the budgets are unchanged, and every other layout check still stops the build with any compiler. Builds
  with the pinned compiler give byte-identical products before and after the change.
- **Documentation:** the repository's `docs/RELEASE-NOTES.md` now carries the notes of every pre-release; those of the
  twenty-ninth to the forty-fifth had not been added. The repository also has the sources of the libniji.org website
  (`website/`).

The configure comparison of `snapshot-2026-12-02.1`, still running when it was published, finished with no new
difference.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261202.2+12bd93dcea43`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261202.2-1`, **experimental**.
- **Source:** `niji_2.39+niji20261202.2-1.dsc`, with `niji_2.39+niji20261202.2.orig.tar.xz` and
  `niji_2.39+niji20261202.2-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root with gcc
14.2 and upstream's rustc 1.95.0.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 12-02.1, run on the attached packages | 113 steps pass, 0 fail; 0 new differences. The configure comparison runs after publication (see below) |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical, 9 of 9 |
| The `.dsc` built with Debian's `rustc-web` 1.96.0 in a second clean root | builds; all 9 packages pass the product check; every layout budget is met with this compiler, so the new report does not appear |

The configure comparison against stock (cdiff) takes about two and a half hours and is still running at publication.
For snapshots that carry a fix Yohane Linux is waiting for, it runs after publication. If it finds a new difference,
the fix goes into the next snapshot.

### Known limitations

Unchanged from 12-02.1:

- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the stack
  limit and the kernel release at that point. A filter that allows `clone` but refuses those calls would make thread
  creation fail.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- `dlmopen` is not provided yet.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: forty-fifth pre-release, 2026-12-02 (`snapshot-2026-12-02.1`)

This is the forty-fifth public pre-release. `main` is promoted to commit `10d81ffb`, tagged `snapshot-2026-12-02.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-01.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-01.3).

It is published for Yohane Linux. Its source package now builds with Debian's own Rust compiler.

### Summary

- **The source package builds with a Debian-built rustc.** Debian builds Rust's `compiler_builtins` with
  compiler-rt's C objects. One of them, the x86 CPU model, holds a start-up constructor and some state. libniji's
  build linked it into `libc.so.6` and `libc.a`, and the build stopped later at a libresolv check. Toolchain objects
  with start-up or exit code that the library does not need are now left out of libc, libm and libresolv. Builds with
  upstream's rustc give byte-identical products before and after the change.
- **`sysinfo(NULL)`:** the kernel now gets the caller's pointer, so a trace shows the same call as stock's. The result
  for the caller is unchanged: -1 with `EFAULT`.
- **`mq_open`:** the flags reach the system call as the caller gave them. libniji used to add `O_CLOEXEC`, which the
  kernel sets on message queue descriptors anyway, so programs see no difference.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`, together with the source package. GitHub does not allow `~` in asset names, so the `niji6` files are
published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261202.1+10d81ffb2541`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261202.1-1`, **experimental**.
- **Source:** `niji_2.39+niji20261202.1-1.dsc`, with `niji_2.39+niji20261202.1.orig.tar.xz` and
  `niji_2.39+niji20261202.1-1.debian.tar.xz`.

The binary packages were built from the `.dsc` with `dpkg-buildpackage` in a clean, offline Debian 13 root with gcc
14.2 and upstream's rustc 1.95.0.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 1201.3, run on the attached packages | 113 steps pass, 0 fail; 0 new differences; 20 recorded. The configure comparison runs after publication (see below) |
| Packages from the `.dsc` against `build.sh` in the same root | byte-identical, 9 of 9 |
| The `.dsc` built with Debian's `rustc-web` 1.96.0 in a second clean root | builds; in all 9 packages, no CPU-model symbol or object, and start-up sections the same size as the upstream build's |

The configure comparison against stock (cdiff) takes about two hours and is still running at publication. For
snapshots that carry a fix Yohane Linux is waiting for, it now runs after publication. If it finds a new difference,
the fix goes into the next snapshot.

### Known limitations

Unchanged from 1201.3:

- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the stack
  limit and the kernel release at that point. A filter that allows `clone` but refuses those calls would make thread
  creation fail.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- `dlmopen` is not provided yet.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: forty-fourth pre-release, 2026-12-01 (`snapshot-2026-12-01.3`)

This is the forty-fourth public pre-release. `main` is promoted to commit `faad8ee9`, tagged `snapshot-2026-12-01.3`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-01.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-01.2).

It is published for Yohane Linux. It is the first snapshot that ships libniji's Debian source package.

### Summary

- **The source package is published.** The `.dsc`, the `.orig.tar.xz` and the `.debian.tar.xz` are attached, so the
  packages can be rebuilt with the usual Debian tools.
- **The binary packages are built from that source package.** They were built with `dpkg-buildpackage` in a clean,
  offline Debian 13 (trixie) root with gcc 14.2 and rustc 1.95.0. In the same root, `tools/deb/build.sh` gives
  byte-identical packages (9 of 9). Earlier snapshots were built on the build host with other compiler versions.
- **No library changes.** The code is the same as 1201.2's; the commits since then change only notes and the
  validation's records.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261201.3+faad8ee91495`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261201.3-1`, **experimental**.
- **Source:** `niji_2.39+niji20261201.3-1.dsc`, with `niji_2.39+niji20261201.3.orig.tar.xz` and
  `niji_2.39+niji20261201.3-1.debian.tar.xz`.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 1201.2, run on the attached packages | 114 steps pass; 0 new differences; 57 recorded |
| The source package, built twice | the same `.dsc` and tarballs both times |
| Packages from the `.dsc` against `build.sh` in the same trixie root | byte-identical, 9 of 9 |

The recorded differences new in this snapshot come from the build change. The loader's debug file is a little
smaller with the other compilers, and its build ID still resolves. In one run of the configure comparison,
libunistring's long-path `getcwd` test hit its own timer on the libniji side. Run again, it answered as stock did,
4 of 4 times. Twelve other packages running the same test agreed with stock. A direct `getcwd` probe on directory trees
up to 66,004 bytes deep gives the same results as stock.

### Known limitations

Unchanged from 1201.2:

- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. None is known to break a program on Yohane Linux's alpha
  image. The list is in `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the stack
  limit and the kernel release at that point. A filter that allows `clone` but refuses those calls would make thread
  creation fail.
- `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- Some macros still differ from stock's in strict feature configurations, for example through `<netinet/if_ether.h>`.
- gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
- `dlmopen` is not provided yet.
- en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
- `<resolv.h>` does not define `__RES`.
- `finclude/math-vector-fortran.h` is not shipped.
- `niji-cc` is not packaged.
- The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
  [#6](https://github.com/duskglow/libniji/issues/6) are still open.
- `$ORIGIN` in set-user-ID programs is limited on purpose.
- Thread debugging of dynamically linked programs waits for the loader's debugger interface.

Fixed on `next` since this commit, not in this snapshot: `sysinfo(NULL)` now fails with `EFAULT`, and `mq_open` passes
the caller's flags to the kernel unchanged.

## libniji: forty-third pre-release, 2026-12-01 (`snapshot-2026-12-01.2`)

This is the forty-third public pre-release. `main` is promoted to commit `915c1dde`, tagged `snapshot-2026-12-01.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-12-01.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-12-01.1).

It is published for Yohane Linux. It fixes dhcpcd's control commands and adds old symbol versions that Rust's
release binaries need.

### Summary

- **`accept()` issues the `accept` system call.** On x86_64 it used to issue `accept4` with no flags. A seccomp filter
  that allows `accept` but not `accept4` killed the caller. dhcpcd's control-socket helper has such a filter, so
  `dhcpcd -U`, `dhcpcd -n` and similar commands failed with "Connection reset by peer". `accept4()` is unchanged.
  aarch64 still issues `accept4`.
- **Old symbol versions.** `exp2`, `expf`, `exp2f`, `logf`, `log2f` and `powf` (in libm) and `pthread_getattr_np`
  (in libc) now also have their `GLIBC_2.2.5` versions. Programs linked against a glibc older than 2.27 to 2.32 load
  again; Rust's own release binaries are one example.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261201.2+915c1dde69be`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261201.2-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 1201.1 | 112 steps pass; 0 new differences; 37 recorded |
| dhcpcd control commands on Yohane Linux's alpha image, with this snapshot's packages | `dhcpcd -U` and `dhcpcd -n` pass with no seccomp kill; with 1201.1's, the helper is killed as reported |
| ssh login on the same image | passes |
| The seven `GLIBC_2.2.5` versions in the packaged libraries | present; absent from 1201.1's |
| `accept()` under a filter that refuses `accept4`, in the test suite | passes |
| Start-up cost | unchanged |

### Known limitations

- **Other system calls under restrictive sandboxes.** A sweep of 319 wrappers against stock found 21 that issue a
  different system call than stock does, or an extra one. Among them: `rename()` issues `renameat2` without a
  fallback; the first `localtime` makes a `prctl` call; the first growing `realloc` reads
  `/proc/sys/vm/mmap_min_addr`; `pthread_create` uses `clone` and a first-use `prlimit64`; `epoll_wait` and `poll`
  issue `epoll_pwait` and `ppoll`. None is known to break a program on Yohane Linux's alpha image. The list is in
  `handoff/SYSCALL-NR-SWEEP.md` on `next`.
- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the stack
  limit and the kernel release at that point. A filter that allows `clone` but refuses those calls would make thread
  creation fail.
- **Source package.** The binary packages of this snapshot are still built the earlier way, not from the `.dsc`.
- Unchanged from 1201.1:
  - `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
    "File name too long"; both refuse it.
  - Some macros still differ from stock's in strict feature configurations, for example through
    `<netinet/if_ether.h>`.
  - gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
  - `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
  - `dlmopen` is not provided yet.
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: forty-second pre-release, 2026-12-01 (`snapshot-2026-12-01.1`)

This is the forty-second public pre-release. `main` is promoted to commit `be422493`, tagged `snapshot-2026-12-01.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-30.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-30.1).

It is published for Yohane Linux's alpha image. It fixes a blocker that stopped ssh logins.

### Summary

- **`malloc` works inside OpenSSH's seccomp sandbox.** `sshd-auth` runs its pre-authentication child under a seccomp
  filter that allows only some `mmap` flags and refuses the rest with `EINVAL`. When that child's heap grew, the
  allocator asked for a mapping with a refused flag. `malloc` then returned NULL, and the login failed with "memory
  allocation failed [preauth]".
  - The allocator now retries such a mapping without the refused flag.
  - It no longer calls `mbind`, which such filters may kill on hosts with more than one memory node. First touch
    already places memory on the node of the thread that takes it.
  - It reads the address-space limit and the allowed memory nodes once at start-up, before any sandbox is in place,
    instead of on the first heap growth.
- **Source package.** libniji can now be built as a Debian source package (`.dsc`). It needs rustc 1.95.0 or later,
  which is now the documented minimum. The binary packages of this snapshot are still built the earlier way.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261201.1+be4224934428`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261201.1-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 30.1 | 113 steps pass; 0 new differences; 48 recorded |
| ssh login on Yohane Linux's alpha image, with this snapshot's packages | passes; with 30.1's, it fails as reported |
| OpenSSH's sandbox filter, in the test suite (pre-authentication, first allocation, threads) | passes |
| Start-up cost | +82 to +83 user-mode instructions per program (two system calls at start-up); page faults unchanged |

### Known limitations

- **Thread creation inside a restrictive sandbox.** A program's first `pthread_create` still asks for the stack
  limit and the kernel release at that point. A filter that allows `clone` but refuses those calls would make thread
  creation fail. sshd's sandboxed child creates no threads.
- **Old symbol versions.** Programs linked against a glibc older than 2.27 to 2.32 fail to load if they call `exp2`,
  `expf`, `exp2f`, `logf`, `log2f`, `powf` or `pthread_getattr_np`. Rust's own release binaries are one example. This
  snapshot has only those symbols' newer versions; their `GLIBC_2.2.5` versions are fixed on `next` and will ship in
  the next snapshot.
- Unchanged from 30.1:
  - `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
    "File name too long"; both refuse it.
  - Some macros still differ from stock's in strict feature configurations, for example through
    `<netinet/if_ether.h>`.
  - gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
  - `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
  - `dlmopen` is not provided yet.
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: forty-first pre-release, 2026-11-30 (`snapshot-2026-11-30.1`)

This is the forty-first public pre-release. `main` is promoted to commit `4695df00`, tagged `snapshot-2026-11-30.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-29.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-29.2).

It is published for Yohane Linux's distribution build, which has reached its stage 3 / stage 4 fixpoint on 29.2. It
changes headers only.

### Summary

- **Macros are defined in stock's order.** Within each header, `gcc -E -dD` now lists macros in the order stock does.
  Builds that turn that output into a table and take the first match depend on it: libapparmor's protocol table now
  names protocol 0 `ip`, as with stock, where 29.2 gave `hopopts`. A `-dD` order comparison against stock now runs on
  every public header in every snapshot.
- **C++ declarations in C headers keep C++ linkage inside a program's own `extern "C"`.** `<math.h>`'s `issignaling`
  and `iscanonical` overloads (and its `iszero` and `iseqsig` templates) failed to compile when a C++ program
  included `<math.h>` inside `extern "C" { }`, as jemalloc's `jemalloc_cpp.cpp` does. Every C++-only declaration in
  the public headers now has explicit C++ linkage. A check now compiles every public header in C++, bare and inside
  `extern "C"`, in every snapshot.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261130.1+4695df006246`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261130.1-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 29.2 | 112 steps pass; 0 new differences; 19 recorded |
| libapparmor's protocol table, built by its own `Makefile.am` rule | equal to stock's (35 lines, protocol 0 is `ip`) |
| jemalloc 5.3.0's `jemalloc_cpp.cpp`, and `<math.h>` inside `extern "C"` in C++98, C++17 and GNU C++23 | compile |
| `-dD` macro order and C++ linkage, every public header | as stock |
| Every header unit, C and C++, every configuration, on the packaged headers | 0 failed, both flavours |

### Known limitations

- **`malloc` can return NULL inside OpenSSH's seccomp sandbox** (`sshd-auth`) on a large enough pre-authentication
  heap, which stops ssh logins. Found by Yohane Linux's alpha image; the fix is in progress and will ship in its own
  snapshot.
- Unchanged from 29.2:
  - `dlopen` of a file name longer than the system's limit reports "No such file or directory" where stock reports
    "File name too long"; both refuse it.
  - Some macros still differ from stock's in strict feature configurations, for example through
    `<netinet/if_ether.h>`.
  - gcc's Go dump lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
  - `SLC_NAMES` in `<arpa/telnet.h>`: a program's own definition is replaced where stock keeps it.
  - `dlmopen` is not provided yet.
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: fortieth pre-release, 2026-11-29 (`snapshot-2026-11-29.2`)

This is the fortieth public pre-release. `main` is promoted to commit `d6277baf`, tagged `snapshot-2026-11-29.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-29.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-29.1).

It is published ahead of the usual schedule for Aqours' distribution build. It changes headers only.

### Summary

- **`<sys/rseq.h>` as with stock.** It declares `__rseq_offset`, `__rseq_size` and `__rseq_flags`, which libniji's
  loader already exports. When the kernel's `<linux/rseq.h>` is available, it takes `struct rseq`, `enum rseq_flags`
  and `enum rseq_cs_flags` from there, as stock does. llvm-19's `llvm-exegesis` needs both.
- **This snapshot was validated by the new scripted validation** (`tools/snapshot/validate.py`). It runs every check
  of the earlier hand-run validations as jobs and gives one verdict against the previous snapshot.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261129.2+d6277baf0214`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261129.2-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| The scripted validation against 29.1 | 109 steps pass; 0 new differences; 100 recorded (the configure probes' behaviour and 2.41-only rows) |
| `<sys/rseq.h>` with and without the kernel's `<linux/rseq.h>`, C and C++ | as stock |
| llvm-19's `BenchmarkRunner.cpp` | compiles |
| Every header unit, C and C++, every configuration, on the packaged headers | 0 failed, both flavours |
| `dlsym` with long names, gcc-14, systemd and every other check of 29.1 | unchanged |

### Known limitations

- **`dlopen` of a file name longer than the system's limit** reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- **Some macros still differ from stock's in strict feature configurations,** for example through
  `<netinet/if_ether.h>`.
- **gcc's Go dump** lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- **`SLC_NAMES` in `<arpa/telnet.h>`:** a program's own definition is replaced where stock keeps it.
- **`dlmopen`** is not provided yet.
- Unchanged from 29.1:
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: thirty-ninth pre-release, 2026-11-29 (`snapshot-2026-11-29.1`)

This is the thirty-ninth public pre-release. `main` is promoted to commit `545809de`, tagged `snapshot-2026-11-29.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-28.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-28.2).

It is published ahead of the usual schedule for Aqours' distribution build.

### Summary

- **`dlsym` finds symbol names of any length**, as stock does
  ([#29](https://github.com/duskglow/libniji/issues/29)). Before, names longer than about 4 KiB were not found, and
  three of gcc-14 libgccjit's tests failed. The same holds for `dlvsym`, lazy binding and relocations. An ordinary
  short lookup costs what it did; only longer names take a separate path.
- **More public macros and types as with stock:**
  - the wait-status macros (`WIFSIGNALED`, `WIFSTOPPED` and the others) through `<stdlib.h>`;
  - `W_EXITCODE` and `W_STOPCODE`;
  - `<sys/queue.h>`'s `SIMPLEQ_*`;
  - `<netinet/ip.h>`'s `IPTOS_*` and `IPOPT_*`;
  - `<gnu/lib-names.h>`'s `LD_SO` and `LIBGCC_S_SO`;
  - 21 public structure types (in `<elf.h>`, netatalk, token ring, `iucv`, `sockaddr_pkt`, `r_debug_extended`, the
    `ns_tsig` family and others), with stock's layouts;
  - `RT_ADD`, `RT_CONSISTENT` and `RT_DELETE`.
- Several headers no longer show names in strict feature configurations that stock's do not show there.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261129.1+545809dec818`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261129.1-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| `dlsym`/`dlvsym` with names of 4 KiB to 1 MiB; libgccjit's `test-long-names`, `test-threads`, `test-combination` | as stock; pass |
| Every header unit, C and C++, every configuration, on the packaged headers | 26,835 of 26,835 |
| gcc-14's fixincludes over the installed headers | 0 headers rewritten |
| Configure probes of 437 Debian packages against stock 2.39 and 2.41 | 100 rows differ, all recorded behaviour differences or 2.41-only; none new |
| Start-up of an empty program | 156,369 user-space instructions (+4), 52 page faults |
| gcc-14, systemd, llvm-19's libc units, util-linux, inetutils, perl 5.40.1, apt and every other check of 28.2 | unchanged |

### Known limitations

- **`<sys/rseq.h>`** does not declare `__rseq_offset`, `__rseq_size` and `__rseq_flags`, and does not take the kernel's
  rseq definitions as stock's does. llvm-19's `llvm-exegesis` stops on this. A fix is in progress.
- **`dlopen` of a file name longer than the system's limit** reports "No such file or directory" where stock reports
  "File name too long"; both refuse it.
- **Some macros still differ from stock's in strict feature configurations,** for example through
  `<netinet/if_ether.h>`.
- **gcc's Go dump** lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- **`SLC_NAMES` in `<arpa/telnet.h>`:** a program's own definition is replaced where stock keeps it.
- **`dlmopen`** is not provided yet.
- Unchanged from 28.2:
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: thirty-eighth pre-release, 2026-11-28 (`snapshot-2026-11-28.2`)

This is the thirty-eighth public pre-release. `main` is promoted to commit `1df64084`, tagged `snapshot-2026-11-28.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-28.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-28.1).

It is published ahead of the usual schedule for Aqours' distribution build. It changes headers only.

### Summary

- **Function-like macros over public function names match stock's in C and C++.** For example, `<stdio.h>` no longer
  defines `fwrite_unlocked(...)` as a macro in C++, so a C++ program can declare a function of that name, as llvm's
  libc does. `sigmask`, `isascii_l` and `toascii_l` are defined as with stock. Every public header was compared
  with stock's: 0 of 20,086 units differ.
- **`struct gaih_addrtuple`** is declared in `<nss.h>`, with stock's members and layout (used by systemd's NSS code).
- **Public names stock's headers define, added:** `<netinet/in.h>`'s `IPPORT_*`, `<net/route.h>`'s `RTCF_*`, `RTMSG_*`
  and `RT_CLASS_*`, `<netinet/icmp6.h>`'s `ICMPV6_EXT_ECHO_*` and `ND_OPT_RTR_ADV_INTERVAL`, `<netinet/ip.h>`'s
  `IPTOS_DSCP_VA`, and others.
- **`<sys/mount.h>` alone** defines `OPEN_TREE_CLOEXEC` after `O_CLOEXEC`, as stock does, so gcc's Go header dump
  sees it.
- `<sys/auxv.h>`, `<netinet/icmp6.h>` and `<netinet/ip6.h>` include `<elf.h>` and `<inttypes.h>` as stock's do,
  instead of repeating their definitions.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261128.2+1df640847f9f`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261128.2-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Every header unit, C and C++, every configuration, on the packaged headers | 0 failed, both flavours |
| Function-like macros of every public header, C and C++, against stock | 0 differ |
| gcc's Go header dump, every public header including the multiarch ones, against stock | 0 order-only drops |
| llvm-19's libc `vfprintf_internal.h`, systemd 257's `test-nss-hosts.c` | compile |
| Configure probes of 436 Debian packages against stock 2.39 and 2.41 | 100 rows differ, all recorded behaviour differences or 2.41-only; none new |
| gcc-14, util-linux, inetutils, perl 5.40.1, apt and every other check of 28.1 | unchanged |

### Known limitations

- **`dlsym` does not find symbol names longer than about 4 KiB**
  ([#29](https://github.com/duskglow/libniji/issues/29)). The fix has landed and is in the next snapshot.
- **gcc's Go dump** lacks the sizes of 19 stock-internal or kernel-shared types; libgo does not use them.
- **Some macros still differ from stock's in strict feature configurations** (headers that show names stock's do not,
  for example through `<netinet/if_ether.h>`). These are being fixed.
- **`SLC_NAMES` in `<arpa/telnet.h>`:** a program's own definition is replaced where stock keeps it.
- **`dlmopen`** is not provided yet.
- Unchanged from 28.1:
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: thirty-seventh pre-release, 2026-11-28 (`snapshot-2026-11-28.1`)

This is the thirty-seventh public pre-release. `main` is promoted to commit `051f93be`, tagged `snapshot-2026-11-28.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-27.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-27.3).

It is published ahead of the usual schedule for Aqours' distribution build.

### Summary

- **gcc's Go header dump (`-fdump-go-spec`) sees every macro that stock's shows.** A macro defined in terms of another
  is now defined after it, as with stock. Before, gcc's libgo saw no `AF_*` names and no `ENOTSUP`. 152 names were
  affected in all.
- **Configure probes answer as with stock.** A comparison of the configure step of 437 Debian packages found
  libniji-specific answers in 45 packages; every one of those header causes is fixed:
  - `__GNUC_PREREQ`, `_GNU_GLOB_INTERFACE_VERSION`, the `__stub_*` macros, `struct dirent`'s `d_fileno`,
    `<bits/types.h>`, `__UT_HOSTSIZE` and the `PTHREAD_MUTEX_*_NP` names;
  - `strtoll` and `strtoull` with `_REENTRANT` alone (that macro no longer turns the default feature set off);
  - the `_BSD_SOURCE` deprecation warning;
  - GNU `strerror_r`'s attributes;
  - perl's `d_bsd` answer.
- **Other header gaps closed:**
  - `<pthread.h>`'s cleanup functions in C++ built without exceptions;
  - `QCMD` in `<sys/quota.h>`;
  - `__cpu_mask` in `<sched.h>`.
- **`abort()` called again in one process ends it.** On stock 2.39 a SIGABRT handler that calls `abort()` again ran
  the next handler; libniji now ends the process by SIGABRT, as stock 2.41 does. This is recorded as a difference
  from 2.39.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261128.1+051f93be2103`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261128.1-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Every header unit, C and C++, every configuration, on the packaged headers | 25,760 of 25,760, both flavours |
| Every macro defined in more than one header | 0 differ from stock |
| gcc-14's fixincludes over the installed headers | 0 headers rewritten |
| gcc-14's libstdc++ configure | 0 rows differ from stock |
| gcc-14 libgo's `sysinfo.c` dump | has `AF_*` and `ENOTSUP`, as stock |
| llvm-19 tsan, systemd 257 `quota-util.h`, elogind 255 `test-sizeof.c` | compile |
| Configure probes of 437 Debian packages against stock 2.39 and 2.41 | 100 rows differ, all recorded behaviour differences or 2.41-only; none new |
| util-linux, inetutils, npth, gnupg2, libev, keyutils, perl 5.40.1, apt and every other check of 27.3 | unchanged |

### Known limitations

- **gcc's Go dump:**
  - `OPEN_TREE_CLOEXEC` is missing when `<sys/mount.h>` is included alone (libgo's dump has it);
  - libgo's dump lacks the `RTCF_*`, `RTMSG_*` and `RT_CLASS_*` names of `<net/route.h>`, and the sizes of 24
    stock-internal or kernel-shared types. libgo uses none of them; the route names are fixed for the next snapshot.
- **`SLC_NAMES` in `<arpa/telnet.h>`:** a program's own definition is replaced where stock keeps it.
- **`dlmopen`** is not provided yet.
- Unchanged from 27.3:
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: thirty-sixth pre-release, 2026-11-27 (`snapshot-2026-11-27.3`)

This is the thirty-sixth public pre-release. `main` is promoted to commit `af6f8aca`, tagged `snapshot-2026-11-27.3`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-27.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-27.2).

It is published ahead of the usual schedule for Aqours' distribution build. It changes headers only: `libc.so.6` and
`ld.so` are byte-identical to 27.2's.

### Summary

- **C++ sees `<math.h>`'s C99 macros, as with stock.** `fpclassify`, `isfinite`, `isnan`, `signbit` and the comparison
  macros, and the C2X ones, are macros in C++ as well. gcc-14's libstdc++ configure now finds C99 math support for
  C++98 and C++11, so its `<cmath>` builds.
- **Header gaps closed:**
  - the `<printf.h>` argument types `PA_INT` ... `PA_LAST`, with stock's values;
  - `__environ` in `<unistd.h>`;
  - `TTYDEF_*` with `<sys/ioctl.h>` alone, as stock;
  - the three `<netipx/ipx.h>` request macros llvm-19's sanitizer uses.
- **Fixed from 27.2's known limitations:**
  - `<protocols/timed.h>` no longer declares `struct osockaddr`;
  - `<termios.h>` and `<sys/ioctl.h>` in one file no longer redefine `TTYDEF_SPEED` and `TIOCSER_TEMT`;
  - in C++, the nested structure tags of `struct icmp` and `struct ip6_hdr` are named as with stock.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261127.3+af6f8acaf2fb`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261127.3-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| The header units this snapshot adds (218), C and C++, every configuration, on the packaged headers | 0 failed, both flavours |
| Every macro defined in more than one header | 0 differ from stock |
| gcc-14's fixincludes over the installed headers | 0 headers rewritten |
| gcc-14's libstdc++ configure: C99 `<math.h>` for C++98 and C++11 | yes, as on stock |
| llvm-19's `sanitizer_platform_limits_posix.cpp` | compiles with clang and g++ |
| Configure probes of 266 Debian packages, against stock 2.39 and 2.41 | no new difference; the 9 math and `__environ` rows of 27.2 gone |
| util-linux, inetutils, npth, gnupg2, libev, keyutils, perl 5.40.1, apt and every other check of 27.2 | unchanged |

### Start-up

Unchanged from 27.2 (156,365 user-space instructions and 52 page faults for an empty program).

### Known limitations

- **Configure probes that still answer differently from stock** (a header story is fixing them):
  - `__GNUC_PREREQ`, `_GNU_GLOB_INTERFACE_VERSION`, the `__stub_*` macros, `d_fileno`, `<bits/types.h>`,
    `__UT_HOSTSIZE` and the `PTHREAD_MUTEX_*_NP` names;
  - `strtoll` with `_REENTRANT` alone;
  - the `_BSD_SOURCE` deprecation warning;
  - GNU `strerror_r`'s unused-result warning.

  These change some packages' configuration without stopping their builds.
- **`SLC_NAMES` in `<arpa/telnet.h>`:** a program's own definition is replaced where stock keeps it.
- **`dlmopen`** is not provided yet.
- Unchanged from 27.2:
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: thirty-fifth pre-release, 2026-11-27 (`snapshot-2026-11-27.2`)

This is the thirty-fifth public pre-release. `main` is promoted to commit `16e03637`, tagged `snapshot-2026-11-27.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-26.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-26.3).
(`snapshot-2026-11-27.1` was built and checked but not published.)

It is published ahead of the usual schedule for Aqours' distribution build.

### Summary

- **util-linux and inetutils build from source** against libniji as with stock.
- **gcc's fixincludes step no longer rewrites libniji's headers.** `va_list`, `size_t` and `wchar_t` now come from the
  compiler's `<stdarg.h>` and `<stddef.h>`, so gcc's in-tree compiler sees them as it does with stock. gcc's
  libstdc++ locale code and libgomp compile with no libniji-specific error.
- **Two glibc 2.41 additions, taken whole:**
  - `struct sched_attr`, `sched_setattr` and `sched_getattr` are declared in `<sched.h>`. The functions were already
    exported.
  - `__USE_TIME_BITS64` is defined on x86-64 in every configuration. This lets packages such as util-linux build their
    64-bit time interfaces; libuuid then exports `uuid_time64`.

  Stock 2.39 has neither.
- **Header gaps closed:**
  - the `<arpa/ftp.h>` `FTP_NAMES` tables;
  - the `<protocols/*>` headers (talkd, rwhod, timed, routed), including `whod::whoent` in C++;
  - the `<langinfo.h>` item names and `_ISbit`;
  - `comparison_fn_t`, `struct termio`, and the members of `glob64_t`, `struct igmp`, `struct aiocb64` and `fpos64_t`;
  - `<netax25/ax25.h>`, `<netrom/netrom.h>` and `<net/if_ppp.h>`.
- **Macros defined in several headers** now carry each header's own value, as stock's do. Before, `<protocols/talkd.h>`
  `DELETE` and `<scsi/scsi.h>` `ABORT` and `NOP` had the values of other headers' macros of the same name.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261127.2+16e03637e78a`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261127.2-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Every header name this snapshot adds or checked for 26.3, C and C++, both flavours | 0 differ from stock 2.39, except the two 2.41 additions, which match 2.41 |
| Every macro defined in more than one header (6,532 name and header pairs) | 0 differ from stock |
| gcc-14's fixincludes over the installed headers | 0 headers rewritten |
| util-linux, inetutils, npth, gnupg2, libev, keyutils from source | build as with stock |
| gcc-14's libstdc++ locale files and libgomp, with the flags of a Debian gcc-14 build | 0 libniji-specific errors |
| perl 5.40.1, apt 3.0.4, the Debian packages and every other check of 26.3 | unchanged |

### Start-up

Unchanged from 26.3 (for example 156,365 user-space instructions and 52 page faults for an empty program).

### Known limitations

- **`<protocols/timed.h>` declares `struct osockaddr`**, which stock's does not, so a program that includes it and
  declares its own `struct osockaddr` fails to compile. None of the packages checked does this.
- **llvm-19's sanitizer** (`sanitizer_platform_limits_posix.cpp`) stops on three `<netipx/ipx.h>` request macros
  (`SIOCAIPXITFCRT`, `SIOCAIPXPRISLT`, `SIOCIPXCFGDATA`).
- **`<termios.h>` and `<sys/ioctl.h>` in one file** redefine `TTYDEF_SPEED` and `TIOCSER_TEMT` (a warning).
- **`SLC_NAMES` in `<arpa/telnet.h>`:** a program's own definition is replaced where stock keeps it.
- **`dlmopen`** is not provided yet.
- Unchanged from 26.3:
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: thirty-fourth pre-release, 2026-11-26 (`snapshot-2026-11-26.3`)

This is the thirty-fourth public pre-release. `main` is promoted to commit `0f7aa018`, tagged `snapshot-2026-11-26.3`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-26.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-26.2).

It is published ahead of the usual schedule for Aqours' distribution build.

### Summary

- **`getaddrinfo` with `AI_ADDRCONFIG`** now treats loopback and link-local IPv6 addresses as stock does: on a host
  whose only IPv6 addresses are those, a lookup of `::1` or `ip6-localhost` returns the address.
- **`bindresvport` and `__libc_sa_len`** are exported at their default version, `GLIBC_2.2.5`, as in stock.
- **Header gaps closed:**
  - the XSI form of `strerror_r`;
  - the `__BYTE_ORDER` family and `__bswap_16`, `__bswap_32` and `__bswap_64`;
  - `CTRL` through the terminal headers;
  - `n_time`, `n_short` and `n_long` in `<netinet/in_systm.h>`;
  - the kernel includes of `<sys/fanotify.h>` and `<net/ethernet.h>`;
  - `FTS64` and `FTSENT64`;
  - clang with `_FORTIFY_SOURCE`;
  - the obstack macros, ELF note names, IGMP and FDDI.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261126.3+0f7aa018052b`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261126.3-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Every name this snapshot adds, and every name checked for 26.2, C and C++, both flavours | 0 differ from stock |
| The `__USE_*` set across feature-test macro combinations | 0 differ from stock |
| 15 source files from systemd, elogind, eudev, openssh, liburing, iptables, fakechroot, libssh, glib and libunwind that failed with 26.1's headers | compile as with stock |
| `getaddrinfo` for `::1`, `ip6-localhost` and the IPv6 wildcard, with and without `AI_ADDRCONFIG` | equal to stock |
| perl 5.40.1, apt 3.0.4, the Debian packages and every other check of 26.2 | unchanged |

### Start-up

Every start costs 76 more user-space instructions than with 26.2 (for example 156,289 to 156,365 for an empty
program), with the same page faults.

### Known limitations

- **util-linux and inetutils still do not build from source**, though each gets further than with 26.2:
  - util-linux stops in `chrt`: libniji exports `sched_setattr` and `sched_getattr` (a glibc 2.41 addition), but its
    `<sched.h>` does not declare them or `struct sched_attr`;
  - inetutils stops in `ftpd`: `<arpa/ftp.h>` with `FTP_NAMES` lacks the `typenames`, `strunames`, `modenames` and
    `formnames` tables.
- **`SLC_NAMES` in `<arpa/telnet.h>`:** a program's own definition is replaced where stock keeps it.
- **`dlmopen`** is not provided yet.
- Unchanged from 26.2:
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: thirty-third pre-release, 2026-11-26 (`snapshot-2026-11-26.2`)

This is the thirty-third public pre-release. `main` is promoted to commit `dff0cc5c`, tagged `snapshot-2026-11-26.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-26.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-26.1).

It is published ahead of the usual schedule for Aqours' distribution build. It changes headers only: `libc.so.6` and
`ld.so` are byte-identical to 26.1's.

### Summary

- **Header gaps closed:** the port I/O functions of `<sys/io.h>` (`inb`, `outb` and the rest, including the string
  forms), the authentication and encryption name macros of `<arpa/telnet.h>` (`AUTHTYPE_NAME`, `ENCTYPE_NAME` and
  their `_OK` forms), and `__int8_t` to `__uint64_t` in `<sys/types.h>`.
- **Macro forms closer to stock:** `FD_SET`, `ifa_broadaddr`, `ifa_dstaddr` and `_PATH_RESCONF` now have stock's form,
  and most include-guard names are as stock keeps them.

### Packages

The same two flavours as before, built for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, attached with
`SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its place.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261126.2+dff0cc5c1c07`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261126.2-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Every name this snapshot adds, C and C++, both flavours (1,408 rows) | 0 differ from stock |
| The `__USE_*` set across feature-test macro combinations (3,217 rows) | 0 differ from stock |
| Headers changed since 26.1 | 143, none removes a name |
| perl 5.40.1, apt 3.0.4, the Debian packages and every other check of 26.1 | unchanged |

### Start-up

Unchanged: `libc.so.6` and `ld.so` are identical to 26.1's.

### Known limitations

- **util-linux and inetutils still do not build from source**, though each gets further than with 26.1:
  - util-linux stops on `CTRL`, which `<sys/ttydefaults.h>` and the terminal headers do not define;
  - inetutils stops on `n_time`, which `<netinet/in_systm.h>` lacks.
- **`getaddrinfo` with `AI_ADDRCONFIG`:** on a host whose only IPv6 addresses are loopback and link-local, a lookup of
  `::1` or `ip6-localhost` fails, where stock returns the address. This is fixed on the development branch, for a
  later snapshot.
- **`bindresvport` and `__libc_sa_len`** are not exported at their default versions. This is also fixed on the
  development branch, for a later snapshot.
- **`SLC_NAMES` in `<arpa/telnet.h>`:** a program's own definition is replaced where stock keeps it.
- **`dlmopen`** is not provided yet.
- Unchanged from 26.1:
  - en_US.UTF-8's identification metadata (`LC_IDENTIFICATION`) differs from stock's.
  - `<resolv.h>` does not define `__RES`.
  - `finclude/math-vector-fortran.h` is not shipped.
  - `niji-cc` is not packaged.
  - The rest of [#21](https://github.com/duskglow/libniji/issues/21) and of
    [#6](https://github.com/duskglow/libniji/issues/6) are still open.
  - Start-up costs as in 26.1.
  - `$ORIGIN` in set-user-ID programs is limited on purpose.
  - Thread debugging of dynamically linked programs waits for the loader's debugger interface.

## libniji: thirty-second pre-release, 2026-11-26 (`snapshot-2026-11-26.1`)

This is the thirty-second public pre-release. `main` is promoted to commit `cd31515d`, tagged `snapshot-2026-11-26.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-25.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-25.2).

It is published ahead of the usual schedule for Aqours' distribution build: it closes the header gaps their stage 2
found on 25.2.

### Summary

- **perl 5.40.1 builds from source** against the system flavour and produces the same 7 packages as with stock. Its
  test suite fails the same 8 tests as with stock (ICMP pings, which need raw sockets). Four IPv6 tests skip on hosts
  that have no global IPv6 address (see Known limitations).
- **A static busybox builds**, and its applets print the same as stock's.
- **gnupg2, npth, libev and keyutils build** from source (25.2: none of them did).
- **Feature-test macros:** `<features.h>` defines the whole `__USE_*` set with stock's meaning for every combination
  of feature-test macros. Third-party headers that test them (npth's, for example) now declare what they should.
- **Header gaps closed**, among them: `__priority_which_t` (`<sys/resource.h>`), `h_addr` (`<netdb.h>`),
  `struct ip_mreq_source` and `IPPROTO_MAX` (`<netinet/in.h>`), `IN_MULTICAST`, the member names of the
  `__SOCKADDR_ARG` unions, `struct tftphdr`'s member names (`<arpa/tftp.h>`), the `ns_msg_*` and `ns_rr_*` accessors
  (`<arpa/nameser.h>`), `fd_mask` and `NFDBITS`, the `__u_char` family, `<ftw.h>`'s `S_IS*`, `F_OWNER_*`,
  `TIMESPEC_TO_TIMEVAL`, `SUN_LEN`, the `SOL_*` levels, `__WALL`, `__timezone` and the procfs `pr*` types.

### Packages

The same two flavours as before, built by `tools/deb/build.sh` for Debian 13 (trixie) and Devuan 6 (excalibur), amd64,
attached with `SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its
place. `SHA256SUMS` lists the names as published, and the package versions inside the files are unchanged.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261126.1+cd31515dc8be`. It sorts above 25.2's.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261126.1-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Every item of Aqours' three stage-2 reports, C and C++, both flavours | 0 differ from stock |
| The `__USE_*` set across feature-test macro combinations (3,217 rows) | 0 differ from stock (25.2: 1,488) |
| perl 5.40.1 against the system flavour | builds, 7 packages as stock, same failing tests as stock |
| apt 3.0.4 and the 7 Debian packages of 25.2's checks | unchanged: build, tests pass |
| Every other check of 25.2 | equal |

### Start-up

`libc.so.6` has changed since 25.2, but start-up is unchanged: the same instructions and page faults per start in
every row.

### Known limitations

- **util-linux does not build from source:** `<sys/io.h>` lacks the port I/O functions (`inb`, `outb` and the rest;
  `ioperm` and `iopl` are present).
- **inetutils does not build from source:** `<arpa/telnet.h>` lacks `AUTHTYPE_NAME`, `AUTHTYPE_NAME_OK`,
  `ENCTYPE_NAME` and `ENCTYPE_NAME_OK`.
- **`<sys/types.h>` lacks `__int8_t` to `__uint64_t`.**
- **`getaddrinfo` with `AI_ADDRCONFIG`:** loopback and link-local IPv6 addresses do not count as configured, so on a
  host whose only IPv6 addresses are those, a lookup of `::1` or `ip6-localhost` with `AI_ADDRCONFIG` fails, where
  stock returns the address. This is a documented difference; it makes 4 of perl's IPv6 tests skip on such hosts.
- **en_US.UTF-8's identification metadata** (`LC_IDENTIFICATION`) differs from stock's.
- **`<resolv.h>` does not define `__RES`.** apt builds and passes its tests without it, using its other code path.
- **`finclude/math-vector-fortran.h` is not shipped.**
- **`niji-cc` is not packaged:** the flavour beside glibc ships `niji-gcc` and `niji-g++`.
- **[#21](https://github.com/duskglow/libniji/issues/21), the rest:** the address space at start-up is still larger
  than stock's. The issue's formula passes with the packages, but our own in-tree version of that test measures
  38,464 KiB against an allowance of 35,000 and fails, as in 25.2.
- **Start-up** is about 2,000 user instructions per start above 24.1, and about 12,100 above it with three
  libraries, as in 25.2. The cause is not yet known.
- **[#6](https://github.com/duskglow/libniji/issues/6), the rest:** some character-set names convert differently from
  stock, and some names stock lists have no libniji converter.
- **`$ORIGIN` in set-user-ID and set-group-ID programs:** expanded only for libraries in the default system library
  directories. This is deliberate.
- **Thread debugging of dynamically linked programs** waits for the loader's debugger interface (`_r_debug`).

## libniji: thirty-first pre-release, 2026-11-25 (`snapshot-2026-11-25.2`)

This is the thirty-first public pre-release. `main` is promoted to commit `5a0acbb3`, tagged `snapshot-2026-11-25.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-25.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-25.1).

It is published ahead of the usual schedule for Aqours' distribution build: **apt now builds** against the system
flavour.

### Summary

- **apt builds:** apt 3.0.4 builds against the system flavour, produces the same 10 packages as with stock, and its
  tests pass. The three gaps that stopped it are closed: `siginfo_t` has `si_syscall`, `si_arch` and `si_call_addr`;
  `<arpa/nameser.h>` provides `HEADER`; and in C++, a `struct sockaddr *` or a null pointer passed to `connect`,
  `bind`, `accept`, `getsockname`, `getpeername`, `recvfrom` or `sendto` converts as with stock. The last one fixes
  any C++ program that uses sockets this way.
- **`max_align_t`:** `<sys/un.h>` (and `<sys/rseq.h>`) no longer declare a `max_align_t` of their own, so including
  `<stddef.h>` before or after them works in C and C++. This stopped exim4, openssl, curl, dbus, dpkg and many others.
- **`<langinfo.h>`:** the `nl_item` constants of the address, identification, measurement, name and telephone
  categories, and `_NL_ITEM`/`_NL_ITEM_INDEX`. `nl_langinfo` returns stock's values for them in the C and
  en_US.UTF-8 locales, except en_US.UTF-8's identification metadata (below).
- **New headers:** `complex.h`, `tgmath.h`, `aio.h`, `mqueue.h`, `thread_db.h` and `proc_service.h` are shipped.
- **busybox's header gaps, part one:** `struct ifreq`'s member names (`ifr_name`, `ifr_ifindex`, ...),
  `<sys/mtio.h>`'s tape interface and the `PACKET_*` constants.
- **C++ types of enumerator macros** match stock's.

### Packages

The same two flavours as before, built by `tools/deb/build.sh` for Debian 13 (trixie) and Devuan 6 (excalibur), amd64,
attached with `SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its
place. `SHA256SUMS` lists the names as published, and the package versions inside the files are unchanged.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261125.2+5a0acbb35533`. It sorts above 25.1's.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261125.2-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Every check of 25.1 | equal (54 sets; the differences are the 6 new headers' rows) |
| apt 3.0.4 against the system flavour | builds, 10 packages as stock, tests pass (25.1: did not build) |
| apt's gaps, 24 probes in 4 feature modes, C and C++ | 0 differ from stock (25.1: 20) |
| 104 identifiers across feature-macro modes, C and C++ | 0 differ from stock |
| `<stddef.h>` and `<sys/un.h>` in both orders, 5 C and 6 C++ modes | 0 differ from stock |
| Debian packages built against the headers | 7 of 7 |

### Start-up

`libc.so.6` has changed since 25.1, but start-up is unchanged: the same instructions and page faults per start in
every row.

### Known limitations

- **Header gaps found by Aqours' distribution build** are being closed in three stories in progress. Among them:
  `<signal.h>` declares the `exec` functions (breaks openssh); `<sys/socket.h>` defines `AF_*` as numbers rather than
  as the `PF_*` names (systemd); `<netinet/tcp.h>` lacks the `TCP_*` options; `<netdb.h>` lacks `h_addr`;
  `<sys/resource.h>` lacks `__priority_which_t`; `<utime.h>` lacks `struct utimbuf`; `<ar.h>` is empty; programs that
  test stock's include-guard macros (such as `_STDIO_H`) do not find them; `<elf.h>` lacks some 32/64-bit pairs and
  the relocation macros; the gettext functions lack the `format_arg` attribute. Several other headers are incomplete.
- **perl 5.40.1 does not build from source** (`__priority_which_t`, `h_addr`), and **a static busybox does not build**
  (`struct ip6_hdr` member names, `IN_MULTICAST`, `TCP_NODELAY`).
- **`<resolv.h>` does not define `__RES`.** apt builds and passes its tests without it, using its other code path.
- **en_US.UTF-8's identification metadata** (`LC_IDENTIFICATION`: title, source, address, email, language, revision,
  date) differs from stock's. It will take stock's values.
- **`finclude/math-vector-fortran.h` is not shipped.**
- **`niji-cc` is not packaged:** the flavour beside glibc ships `niji-gcc` and `niji-g++`.
- **[#21](https://github.com/duskglow/libniji/issues/21), the rest:** the address space at start-up is still larger
  than stock's. The issue's formula passes with the packages, but our own in-tree version of that test measures
  38,464 KiB against an allowance of 35,000 and fails, as in 25.1.
- **Start-up** is about 2,000 user instructions per start above 24.1, and about 12,100 above it with three
  libraries, as in 25.1. The cause is not yet known.
- **[#6](https://github.com/duskglow/libniji/issues/6), the rest:** some character-set names convert differently from
  stock, and some names stock lists have no libniji converter.
- **`$ORIGIN` in set-user-ID and set-group-ID programs:** expanded only for libraries in the default system library
  directories. This is deliberate.
- **Thread debugging of dynamically linked programs** waits for the loader's debugger interface (`_r_debug`).

## libniji: thirtieth pre-release, 2026-11-25 (`snapshot-2026-11-25.1`)

This is the thirtieth public pre-release. `main` is promoted to commit `522900c6`, tagged `snapshot-2026-11-25.1`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-24.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-24.2).

It closes the header gaps found in 24.2 and is published ahead of the usual schedule for Aqours' distribution build.
apt does not build against it yet; the fix is in progress, and a following snapshot will carry it.

### Summary

- **Header gaps from 24.2 closed:** `<signal.h>` declares `sig_t` and `sighandler_t`, `<sys/types.h>` declares
  `u_long` in the default mode, `<regex.h>` declares `RE_TRANSLATE_TYPE`, `<paths.h>`, `<utmp.h>` and `<utmpx.h>`
  define the `wtmp`/`utmp` path macros, and `S_IFMT`/`S_ISDIR` and their family are visible in strict standard modes.
  A probe of 104 identifiers across the feature-macro modes, in C and C++, finds 0 differences from stock (24.2: 48).
- **Debian packages:** all seven packages we build as a check (lz4, dash, tree, libyaml, xxhash, tinyxml2,
  libjsoncpp) build against the system flavour. In 24.2, tree and xxhash failed.
- **C++ exception specifications** in `stdbit.h` and `math.h` match stock's, and `stdio_ext.h` declares its
  documented `__f*` functions.
- **Package descriptions** no longer say there are no C headers.

### Packages

The same two flavours as before, built by `tools/deb/build.sh` for Debian 13 (trixie) and Devuan 6 (excalibur), amd64,
attached with `SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its
place. `SHA256SUMS` lists the names as published, and the package versions inside the files are unchanged.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261125.1+522900c6fc20`. It sorts above 24.2's.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261125.1-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Every check of 24.2 | equal (45 of 45 sets) |
| 104 identifiers across feature-macro modes, C and C++ | 0 differ from stock (24.2: 48) |
| Debian packages built against the headers | 7 of 7 (24.2: 5 of 7) |
| Each of the 236 shipped headers included on its own, C and C++ | 234 compile, link and run; 2 refuse direct inclusion as Debian's do; 0 fail |
| apt 3.0.4 against the system flavour | configures; does not build (below) |

### Start-up

`libc.so.6` and the loader are byte-identical to 24.2's, so start-up is unchanged from 24.2.

### Known limitations

- **apt does not build yet.** Its configure step passes, but 15 files fail on three header gaps:
  `siginfo_t` lacks `si_syscall`, `si_arch` and `si_call_addr`; `<arpa/nameser.h>` lacks `HEADER`; and in C++, a
  `struct sockaddr *` passed to `connect`, `bind`, `accept`, `getsockname`, `getpeername`, `recvfrom` or `sendto` does
  not convert to the parameter type, nor does a null pointer. The last one breaks any C++ program that uses sockets
  through these functions; C is not affected. The fix is in progress.
- **A static busybox does not build:** `<net/if.h>` lacks the `struct ifreq` member names (`ifr_name`, `ifr_hwaddr`,
  `ifr_flags`, `ifr_ifindex`, `ifr_qlen`), `<sys/mtio.h>` lacks `struct mtop`/`mtpos` and the `MT*` codes, and
  `<netpacket/packet.h>` lacks the `PACKET_*` constants.
- **Headers not shipped yet:** among them `thread_db.h` and `proc_service.h` (needed by gdb), `aio.h`, `mqueue.h`,
  `complex.h`/`tgmath.h`, and `finclude/math-vector-fortran.h`.
- **`niji-cc` is not packaged:** the flavour beside glibc ships `niji-gcc` and `niji-g++`.
- **[#21](https://github.com/duskglow/libniji/issues/21), the rest:** the address space at start-up is still larger
  than stock's (8,656 KiB against 3,988 in the issue's probe). The issue's formula passes with the packages, but our
  own in-tree version of that test measures 36,672 to 38,464 KiB against an allowance of 35,000 and fails, as in 24.2.
- **Start-up** is about 2,000 user instructions per start above 24.1, and about 12,100 above it with three
  libraries, as in 24.2. The cause is not yet known.
- **[#6](https://github.com/duskglow/libniji/issues/6), the rest:** some character-set names convert differently from
  stock, and some names stock lists have no libniji converter.
- **`$ORIGIN` in set-user-ID and set-group-ID programs:** expanded only for libraries in the default system library
  directories. This is deliberate.
- **Thread debugging of dynamically linked programs** waits for the loader's debugger interface (`_r_debug`).

## libniji: twenty-ninth pre-release, 2026-11-24 (`snapshot-2026-11-24.2`)

This is the twenty-ninth public pre-release. `main` is promoted to commit `44304e70`, tagged `snapshot-2026-11-24.2`.
Like the earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not
be used in production. These notes cover the changes since
[`snapshot-2026-11-24.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-24.1).

It is published ahead of the usual schedule because Aqours' distribution build is waiting for C headers. It has known
gaps, listed below, and fixes for them come in a following snapshot.

### Summary

- **libniji's own C headers.** Both flavours now ship libniji's generated headers. In the system flavour, `libc6-dev`
  installs them in `/usr/include`. In the flavour beside glibc, they live under `/usr/lib/niji/usr/include`, and
  `niji-gcc`/`niji-g++` compile against them while the system's own headers are left unchanged. Of the 236 header
  names shipped, 234 compile, link and run when included on their own in C and in C++. The other two (`regexp.h`,
  `sys/elf.h`) refuse direct inclusion with an `#error`, as Debian's do. C++ programs that use `<iostream>`,
  `<locale>`, `<cwchar>` and `<thread>` behave as with stock, 4 of 4. Five of the seven Debian packages tried build
  against them.
- **Vector math:** with `-O3 -ffast-math`, `math.h` declares the SIMD variants of the functions libniji's `libmvec`
  provides, so vectorised calls still go to `libmvec` as with stock headers.
- **`MINSIGSTKSZ`/`SIGSTKSZ`** have the same form as glibc 2.34 and later: a run-time `sysconf` value, not a
  compile-time constant.
- **[#14](https://github.com/duskglow/libniji/issues/14), utilities:** the system flavour ships `tzselect`, `pldd`,
  `locale-gen`, `validlocale` and `update-locale`, plus the `/usr/bin/ld.so` link. `setlocale` honours
  `/etc/locale.conf`. `/etc/locale.alias` is installed as a configuration file but has no aliases yet.
- **[#21](https://github.com/duskglow/libniji/issues/21):** the loader reserves less address space at start-up. The
  issue's `find` formula passes 5 of 5. `find` over 200,000 entries needs 45,744 KiB in all (24.1: 45,728).

### Packages

The same two flavours as before, built by `tools/deb/build.sh` for Debian 13 (trixie) and Devuan 6 (excalibur), amd64,
attached with `SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its
place. `SHA256SUMS` lists the names as published, and the package versions inside the files are unchanged.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261124.2+44304e709fe9`. It sorts above 24.1's.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261124.2-1`, **experimental**. `libc6-dev` now ships the headers.

Checks on this commit:

| Check | Result |
|---|---|
| Every check of 24.1 | equal or better in 37 of 42 sets; the rest are listed here |
| Each of the 236 shipped headers included on its own, C and C++ | 234 compile, link and run; 2 refuse direct inclusion as Debian's do; 0 fail |
| Aqours' first sample program (cmocka) against the system flavour | passes (24.1: fails, no headers) |
| Debian packages built against the headers | 5 of 7; tree and xxhash fail (below) |
| Root checks of the system flavour | 31 pass, 0 fail (24.1: 21) |
| [#21](https://github.com/duskglow/libniji/issues/21): the issue's `find` formula | passes 5 of 5 |

### Start-up

Per dynamic program, ASLR off, median of 101 runs, user instructions / page faults:

| Program | CPU class | glibc 2.39 | 24.1 | this snapshot |
|---|---|---|---|---|
| empty `main` | Skylake-SP | 107,738 / 49 | 154,535 / 52 | 156,531 / 52 |
| three libraries | Skylake-SP | 143,080 / 65 | 229,676 / 67 | 241,821 / 67 |
| `clock_gettime` | Skylake-SP | 109,848 / 50 | 165,510 / 55 | 167,450 / 55 |
| empty `main` | Zen 1 | 101,533 / 48 | 154,296 / 52 | 156,289 / 52 |

Start-up rose by about 2,000 user instructions per start, and by about 12,100 (5%) for a program with three libraries,
on both CPU classes. Page faults are unchanged. The cause is not yet known.

### Known limitations

- **Header gaps that break real builds:** `<sys/types.h>` lacks `u_long` in the default mode; `<regex.h>` lacks
  `RE_TRANSLATE_TYPE` under `_GNU_SOURCE`; `<paths.h>`, `<utmp.h>` and `<utmpx.h>` lack the `wtmp`/`utmp` path macros
  (`_PATH_WTMP`, `WTMP_FILE`, `_PATH_UTMP`, `WTMPX_FILE`, `UTMPX_FILE`); and xxhash's build fails on the `S_IF*`
  file-type macros. tree, xxhash and a static busybox do not build yet.
- **Headers not shipped yet:** among them `thread_db.h` and `proc_service.h` (needed by gdb), `aio.h`, `mqueue.h`,
  `complex.h`/`tgmath.h`, and `finclude/math-vector-fortran.h`. Compared with Debian's `libc6-dev` 2.41, 242 of its
  478 header names are missing, 11 of them outside `bits/`.
- **`niji-cc` is not packaged:** the flavour beside glibc ships `niji-gcc` and `niji-g++`.
- **Package descriptions are stale:** `apt show libc6-dev` (system flavour) and the README still say there are no C
  headers.
- **[#21](https://github.com/duskglow/libniji/issues/21), the rest:** the address space at start-up is still larger
  than stock's (8,656 KiB against 3,988 in the issue's probe). The issue's formula passes with the packages (200,000
  entries need 33,200 KiB more than 3; allowance 35,000), but our own in-tree version of that test measures 36,672 to
  38,464 KiB and fails. The cause is being looked into.
- **[#6](https://github.com/duskglow/libniji/issues/6), the rest:** some character-set names convert differently from
  stock, and some names stock lists have no libniji converter.
- **`$ORIGIN` in set-user-ID and set-group-ID programs:** expanded only for libraries in the default system library
  directories. This is deliberate.
- **Thread debugging of dynamically linked programs** waits for the loader's debugger interface (`_r_debug`).

## libniji: twenty-eighth pre-release, 2026-11-24 (`snapshot-2026-11-24.1`)

`main` at commit `88c0518f`, tagged `snapshot-2026-11-24.1`. Changes since
[`snapshot-2026-11-23.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-23.1).

- **[#12](https://github.com/duskglow/libniji/issues/12), `gencat`:** `libc-dev-bin` now ships `/usr/bin/gencat`. The
  catalogs it writes are byte-identical to stock `gencat`'s for the same input, its exit status matches stock's for
  malformed and missing input, and `catopen`/`catgets` read catalogs back as stock does, by path and through
  `NLSPATH`.
- **[#21](https://github.com/duskglow/libniji/issues/21), address space of a long directory walk:** the heap's small
  size classes are finer, so the issue's `find` over 200,000 entries needs 23,584 KiB more than over 3 files, down from
  32,320 in 23.1 (stock: 26,976). The address space at start-up is not yet reduced in this snapshot; that change
  landed after this commit.
- **Shadow stack (Intel CET):** libniji's `libc.so.6`, `libm.so.6`, loader and start files now carry the shadow-stack
  property, so programs linked against them are marked. Turning the shadow stack on is opt-in through
  `GLIBC_TUNABLES`. Neither CPU class we test on has the feature, so these checks cover only the tunables' behaviour
  without it, which equals stock's in every row.
- **[#14](https://github.com/duskglow/libniji/issues/14), locales:** a locale compiled from the shipped `en_US` source
  now formats dates and times as stock's does; compiled-locale read-back differs from stock in 0 of 37 checked lines
  (23.1: 8).
- **Start-up** costs about 2,100 fewer user instructions per dynamic start than 23.1 (about 1%); page faults are
  unchanged.

### Packages

The same two flavours as before, built by `tools/deb/build.sh` for Debian 13 (trixie) and Devuan 6 (excalibur), amd64,
attached with `SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its
place. `SHA256SUMS` lists the names as published, and the package versions inside the files are unchanged.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261124.1+88c0518f6ba4`. It sorts above 23.1's.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261124.1-1`, **experimental**. `libc-dev-bin` adds `gencat`.

Checks on this commit:

| Check | Result |
|---|---|
| Every check of 23.1 | equal or better |
| [#12](https://github.com/duskglow/libniji/issues/12): stock `gencat` vs libniji's, three inputs | byte-identical; read-back equal to stock |
| [#21](https://github.com/duskglow/libniji/issues/21): the issue's `find` formula | passes 5 of 5; 23,584 KiB (23.1: 32,320; stock 26,976) |
| Shadow-stack tunables, dynamic and static, on CPUs without the feature | equal to stock |
| [#14](https://github.com/duskglow/libniji/issues/14): bash's command, and compiled-locale read-back | compiles; 0 of 37 lines differ from stock |

**The system flavour still has no C headers.** Its `libc6-dev` replaces Debian's, so after a system install no C
program that includes a C library header compiles. Use the flavour beside glibc (which keeps the system's headers) to
compile. The generated headers are in their last step and will come in a following snapshot.

### Start-up

Per dynamic program, ASLR off, median of 101 runs, user instructions / page faults:

| Program | CPU class | glibc 2.39 | 23.1 | this snapshot |
|---|---|---|---|---|
| empty `main` | Skylake-SP | 107,752 / 49 | 156,623 / 52 | 154,535 / 52 |
| three libraries | Skylake-SP | 143,094 / 65 | 231,770 / 67 | 229,676 / 67 |
| `clock_gettime` | Skylake-SP | 109,862 / 50 | 167,599 / 55 | 165,510 / 55 |
| empty `main` | Zen 1 | 101,533 / 48 | 156,382 / 52 | 154,296 / 52 |

### Known limitations

- **[#21](https://github.com/duskglow/libniji/issues/21), the rest:** the address space at start-up is still larger
  than stock's (8,640 KiB against 3,988 in the issue's probe); the reduction landed after this commit.
- **[#6](https://github.com/duskglow/libniji/issues/6), the rest:** some character-set names convert differently from
  stock, and some names stock lists have no libniji converter.
- **`$ORIGIN` in set-user-ID and set-group-ID programs:** expanded only for libraries in the default system library
  directories. This is deliberate.
- **Thread debugging of dynamically linked programs** waits for the loader's debugger interface (`_r_debug`).
- The system flavour ships no C headers, as above.

## libniji: twenty-seventh pre-release, 2026-11-23 (`snapshot-2026-11-23.1`)

`main` at commit `80d1f809`, tagged `snapshot-2026-11-23.1`. Changes since
[`snapshot-2026-11-22.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-22.3).

- **[#25](https://github.com/duskglow/libniji/issues/25), C++ thread exit:** C++ programs built with `niji-g++` now
  unwind a thread's stack on `pthread_exit` and on acting on a cancellation request, as with g++ and stock glibc:
  destructors run, and `catch (abi::__forced_unwind&)` with a rethrow works. A program linked `-static-libgcc` with no
  `libgcc_s.so.1` loaded no longer hangs at such an exit: it stops with a message naming the cause and the fix, with
  stock's exit status.
- **[#24](https://github.com/duskglow/libniji/issues/24):** every interface that reports where a loaded object came
  from (`dladdr`, `dl_iterate_phdr`, the link map) gives the same path as stock.
- **[#11](https://github.com/duskglow/libniji/issues/11):** the C, POSIX and C.UTF-8 locales answer `LC_IDENTIFICATION`
  queries as stock does; the issue's reproducer prints `[ISO]`. The contact fields stay empty by design.
- **[#14](https://github.com/duskglow/libniji/issues/14), locales:** `locales` now ships 287 locale sources, the
  `SUPPORTED` list and charmaps, generated by libniji rather than copied from glibc, so bash's own `localedef` command
  works on a system with only libniji's packages. `localedef` now accepts the POSIX symbolic character names, searches
  the current directory and `I18NPATH`, fills the categories a source leaves out with defaults, writes the locale
  archive, and transliterates strings the target charmap lacks.
- **Dynamic start-up costs about 40% less.** User instructions per dynamic start fall by 39% to 40% against 22.3 (an
  empty `main`: 260,857 -> 156,623; glibc 107,752), from handling each loaded object once, a faster relative-relocation
  loop and validating each symbol once. Every start-up row takes one more page fault than 22.3; that is being traced.
- **`ld.so` run as a program** now runs programs that need shared objects, and takes `--library-path`.
- **Thread debugging of static programs:** `libthread_db.so.1` lets debuggers list the threads of a statically linked
  libniji program, show each thread's backtrace and read its thread-local variables, live or from a core file (tested
  with gdb 15.1).
- **Under valgrind,** nothing is still reachable at exit ("All heap blocks were freed"), and stdio streams allocate
  through the program's `malloc`.
- **[#21](https://github.com/duskglow/libniji/issues/21):** the issue's probe and `find` formula give the same numbers
  as 22.3.

### Packages

The same two flavours as before, built by `tools/deb/build.sh` for Debian 13 (trixie) and Devuan 6 (excalibur), amd64,
attached with `SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its
place. `SHA256SUMS` lists the names as published, and the package versions inside the files are unchanged.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261123.1+80d1f809b2d1`. It sorts above 22.3's.
  `niji6` adds `libthread_db.so.1`; `niji6-dev` adds the `libthread_db.so` link and `niji-unwinder.o`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`,
  `libc6-dbg`), version `2.39+niji20261123.1-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Every check of 22.3 | equal or better |
| [#25](https://github.com/duskglow/libniji/issues/25): the issue's three cases built with `niji-g++` | unwind; output equal to g++ with stock |
| [#24](https://github.com/duskglow/libniji/issues/24), [#11](https://github.com/duskglow/libniji/issues/11), `ld.so --library-path` | equal to stock |
| [#14](https://github.com/duskglow/libniji/issues/14): bash's exact command on a system with only libniji's packages | compiles, as on stock |
| Dynamic start-up | **-39% to -40% user instructions**, one more page fault per start |

**The system flavour has no C headers yet.** Its `libc6-dev` replaces Debian's, so after a system install no C program
that includes a C library header compiles. Use the flavour beside glibc (which keeps the system's headers) to compile.

### Start-up

Per dynamic program, ASLR off, median of 101 runs, user instructions / page faults:

| Program | CPU class | glibc 2.39 | 22.3 | this snapshot |
|---|---|---|---|---|
| empty `main` | Skylake-SP | 107,752 / 49 | 260,857 / 51 | 156,623 / 52 |
| three libraries | Skylake-SP | 143,094 / 65 | 371,146 / 66 | 231,770 / 67 |
| `clock_gettime` | Skylake-SP | 109,862 / 50 | 274,330 / 54 | 167,599 / 55 |
| empty `main` | Zen 1 | 101,533 / 48 | 260,618 / 51 | 156,382 / 52 |

### Known limitations

- **Date and time formats of the shipped locale sources:** a locale compiled from the shipped `en_US` source formats
  `%c` in the form `Sun, Nov 22, 2026, 02:05:09 PM` where stock's `en_US.UTF-8` uses `Sun 22 Nov 2026 02:05:09 PM UTC`. The
  shipped sources' time, number and money formats are being compared with stock's.
- **[#6](https://github.com/duskglow/libniji/issues/6), the rest:** 35 character-set names convert differently from
  stock, and 222 names stock lists have no libniji converter.
- **`$ORIGIN` in set-user-ID and set-group-ID programs:** expanded only for libraries in the default system library
  directories. This is deliberate.
- **[#21](https://github.com/duskglow/libniji/issues/21), the rest:** the address space at start-up is larger than
  stock's.
- **Thread debugging of dynamically linked programs** waits for the loader's debugger interface (`_r_debug`).
- The system flavour ships no C headers, as above.

## libniji: twenty-sixth pre-release, 2026-11-22 (`snapshot-2026-11-22.3`)

`main` at commit `2a76723f`, tagged `snapshot-2026-11-22.3`. Changes since
[`snapshot-2026-11-22.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-22.2).

- **`localedef` ([#14](https://github.com/duskglow/libniji/issues/14)):** `libc-bin` ships `localedef`. It compiles a
  locale from a source and a charmap into the directory form, and the result reads back as stock glibc's locale of the
  same definition. The `locales` package ships no locale sources or charmaps yet, so they must be supplied.
- **Dynamic start-up costs another fifth less:** 18% to 23% fewer user instructions per dynamic start than 22.2 (an
  empty `main`: 320,731 -> 260,857; glibc 107,752), from reading each object's program headers once.
- **[#21](https://github.com/duskglow/libniji/issues/21), heap:** a thread that moves to another NUMA node costs at
  most 4,352 KiB more address space; under an address-space limit the worst case falls from 45,648 to 43,600 KiB.

Packages: beside glibc `0.0~snapshot20261122.3+2a76723f2ed4`. Known limitations: no locale sources or charmaps in
`locales`; `localedef` writes only the categories a source defines, takes only `<Uxxxx>` names, does not search the
current directory or `I18NPATH`, and has no locale archive; under valgrind stdout's buffer is still reachable at exit;
allocations the library keeps to itself do not go through a replaced `malloc`; [#6](https://github.com/duskglow/libniji/issues/6):
35 character-set names convert differently from stock and 222 have no converter; `$ORIGIN` in set-user-ID and
set-group-ID programs is expanded only for the default system library directories (deliberate); `ld.so` run as a
program runs only position-independent programs that need no shared objects; #21: the start-up address space is larger
than stock's; `-static-libgcc` without `libgcc_s`: a C++ thread exit hangs; the system flavour ships no C headers.

## libniji: twenty-fifth pre-release, 2026-11-22 (`snapshot-2026-11-22.2`)

`main` at commit `302dd7c3`, tagged `snapshot-2026-11-22.2`. Changes since
[`snapshot-2026-11-22.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-22.1).

- **The start-up page-fault regression is fixed:** 21.6 to 22.1 took 5 or 6 more page faults per dynamic program than
  21.5; this snapshot takes 5 fewer than 22.1 (a program with three libraries is still 1 above 21.5), because the
  character-set tables hold offsets instead of addresses. User instructions per start fall by another ~3,340.
- **valgrind leak records reach your code ([#13](https://github.com/duskglow/libniji/issues/13)):** with the whole
  `libc6-dbg`, a leak record's stack runs down to `main`, as on stock glibc; helgrind gives stock's results on threaded
  programs.
- **Timed waits with a deadline in the past** (`pthread_rwlock_timedwrlock`, `pthread_mutex_timedlock`, `sem_timedwait`
  and the others) return `ETIMEDOUT` when the deadline's seconds are negative, instead of never returning.
- **`strncmp`** on AVX2 machines no longer risks reading past the end of a string when another thread changes the
  strings during the call.

## libniji: twenty-fourth pre-release, 2026-11-22 (`snapshot-2026-11-22.1`)

`main` at commit `9548c734`, tagged `snapshot-2026-11-22.1`. Changes since
[`snapshot-2026-11-21.7`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-21.7).

- **Dynamic start-up costs about half what it did:** about 55% fewer user instructions than 21.7 (an empty `main`:
  324,068 instead of 726,461 on Skylake-SP), one page fault fewer. The C library binds its calls to its own functions
  at build time (symbolic relocations in `libc.so.6`: 288 down to 55). Still about three times glibc's start-up.
- **Replacing `malloc` still works:** the `malloc` family and the library's data (`stdin`, `environ`, `optarg`, ...)
  stay replaceable; a replacement gets every allocation of memory the C library hands to the caller. Allocations the
  library keeps to itself are a known limitation.
- **`dlopen` in set-user-ID programs:** the secure-mode `$ORIGIN` rule now has its own tests (behaviour unchanged).

## libniji: twenty-third pre-release, 2026-11-21 (`snapshot-2026-11-21.7`)

`main` at commit `2c64fde8`, tagged `snapshot-2026-11-21.7`. Changes since
[`snapshot-2026-11-21.6`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-21.6).

- **valgrind on everyday programs ([#13](https://github.com/duskglow/libniji/issues/13)):** `memcheck` replaces
  libniji's string functions with its own, as on stock glibc; `ls /`, `find`, `sort` and a program calling every
  replaced string function report 0 errors with the whole `libc6-dbg` installed (the last snapshot: 12, 71, 12 and
  others). A real read past the end of a string is still reported.
- **More character sets ([#6](https://github.com/duskglow/libniji/issues/6)):** `iconv` converts CP949 and UHC (built
  in) and opens `WINDOWS-1252`, `windows-1251`, `KOI8R` and `ISO885915`; `iconv -l` lists 984 names (stock 1,180).
- **`dlopen` and `$ORIGIN`:** a library that calls `dlopen` with a bare name has its own `DT_RUNPATH` searched,
  including `$ORIGIN` elements, as on stock glibc.
- **Start-up:** about 16,500 fewer user instructions per dynamic program.
- **Correction to 21.6's notes:** `getaddrinfo_a` does not lose requests under heavy load; the loss reported there was
  the test's fixed deadline running out on a loaded machine.

## libniji: twenty-second pre-release, 2026-11-21 (`snapshot-2026-11-21.6`)

`main` at commit `97bf3542`, tagged `snapshot-2026-11-21.6`. Changes since
[`snapshot-2026-11-21.5`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-21.5).

- **CJK character sets ([#6](https://github.com/duskglow/libniji/issues/6)):** `iconv` converts BIG5, EUC-KR, CP932,
  CP936 and GB18030, built into the C library, byte for byte as stock for each set's whole code space.
- **valgrind with the whole debug package ([#13](https://github.com/duskglow/libniji/issues/13)):** with `libc6-dbg`
  installed, `memcheck` runs programs and reports the same error summaries as stock for `/bin/true`, C, C++ and a
  leaking program. Leak records do not yet show the program's frames below the C library.
- **More shared objects per process:** 600 libraries load (the last snapshot stopped at 510).
- **Fewer fixed limits:** exit handlers, `addseverity` levels and `getaddrinfo_a`'s request queue are limited only by
  memory.

## libniji: twenty-first pre-release, 2026-11-21 (`snapshot-2026-11-21.5`)

`main` at commit `cd1bbabd`, tagged `snapshot-2026-11-21.5`. Changes since
[`snapshot-2026-11-21.4`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-21.4).

- **`zic` and `zdump` ([#14](https://github.com/duskglow/libniji/issues/14), partly):** `libc-bin` ships both; against
  glibc 2.39's `zic` the compiled files decode the same for 591 of 598 zones, the other seven give the same readings,
  and `zdump -v` over the installed zones is identical. `zic` refuses names that would write outside its output
  directory. Not yet: `localedef`.
- **Closing, flushing and seeking stdio streams ([#20](https://github.com/duskglow/libniji/issues/20)):** `fclose` of a
  partly read seekable stream gives the unread input back; a failed flush sets the error indicator; a custom stream
  without a seek function reports `ESPIPE`. These follow POSIX and are recorded as differences.
- **Faster wide-character reads:** `fgetwc_unlocked` of a 2-byte character takes about 120 instructions instead of 640.
- **The debugger interface:** `_r_debug` is now the extended 48-byte structure with `r_version` 2.

## libniji: twentieth pre-release, 2026-11-21 (`snapshot-2026-11-21.4`)

`main` at commit `e4d7011e`, tagged `snapshot-2026-11-21.4`. Changes since
[`snapshot-2026-11-21.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-21.3).

- **Start files ([#27](https://github.com/duskglow/libniji/issues/27)):** `crt1.o` and its variants, `crti.o` and
  `crtn.o` carry the CET properties (IBT and shadow stack) and no longer add a second executable segment or 64 KiB of
  padding to every program.
- **valgrind ([#13](https://github.com/duskglow/libniji/issues/13), partly):** the loader's debug file has the local
  `strcmp` and `strlen` symbols valgrind needs, so `memcheck` starts for C and C++ programs. Not yet with the whole
  `libc6-dbg` installed (fixed in the next snapshot but one).
- **Fewer kernel transitions at start-up:** 8 fewer system calls per start, 7% to 11% fewer kernel instructions.

## libniji: nineteenth pre-release, 2026-11-21 (`snapshot-2026-11-21.3`)

`main` at commit `fe0899b7`, tagged `snapshot-2026-11-21.3`. Changes since
[`snapshot-2026-11-21.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-21.2).

- **A character cut short by end of input ([#23](https://github.com/duskglow/libniji/issues/23)):** a wide read cut
  short by end of input fails with `EILSEQ` and consumes the pending bytes, as on stock glibc. The other two kinds in
  #23 stay as recorded differences (a byte read right after a wide read on a wide-oriented stream, and sequences above
  U+10FFFF, which libniji rejects as RFC 3629 requires).
- **More shared objects per process:** the loader's tables for object paths and dependency lists grow with use; a
  process opening 300 libraries with long paths now works as on stock glibc.

## libniji: eighteenth pre-release, 2026-11-21 (`snapshot-2026-11-21.2`)

`main` at commit `71597d2a`, tagged `snapshot-2026-11-21.2`. Changes since
[`snapshot-2026-11-21.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-21.1).

- **malloc under an address-space limit ([#21](https://github.com/duskglow/libniji/issues/21), partly):** the heap's
  reservations grow with use; 56,021 KiB of 100-byte blocks fit within a 65,536 KiB margin (stock 58,456; the last
  snapshot 43,575), and `find` over 200,000 entries passes the issue's `ulimit -v` test 5 times out of 5.
- **Faster dynamic start-up:** about 5,500 fewer user instructions, 5 fewer page faults, 6 fewer system calls.
- **libresolv carries its own code:** code only `libresolv.so.2` uses is no longer in `libc.so.6`.
- **Complete debug files:** `libc6-dbg` carries debug information for every object, `iconv` and `locale` included.

## libniji: seventeenth pre-release, 2026-11-21 (`snapshot-2026-11-21.1`)

`main` at commit `15a2d648`, tagged `snapshot-2026-11-21.1`. Changes since
[`snapshot-2026-11-20.5`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-20.5).

- **`libm.so` and `libmvec` ([#28](https://github.com/duskglow/libniji/issues/28)):** `libm.so` in `libc6-dev` is a
  linker script, as on stock glibc, so `-lm` links `libmvec.so.1` only when a program uses a vector math function.
- **Character set names ([#6](https://github.com/duskglow/libniji/issues/6)):** `iconv_open` and `iconv` accept and
  refuse the same spellings as stock for 79 of the 81 we check (20.5: 67).
- **Thread cancellation in static programs ([#25](https://github.com/duskglow/libniji/issues/25)):** a thread
  cancelled or exited in a `-static` program runs its cleanups and destructors in stock's order (the C++ case hung).
- **Cut-short multibyte sequences ([#23](https://github.com/duskglow/libniji/issues/23)):** all 13 cases of the issue's
  check match stock (20.5: 11).
- The `niji6` package version carries the snapshot's serial, so same-day snapshots sort in order.

## libniji: sixteenth pre-release, 2026-11-20 (`snapshot-2026-11-20.5`)

`main` at commit `305065b0`, tagged `snapshot-2026-11-20.5`. Changes since
[`snapshot-2026-11-20.4`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-20.4).

- **Full library paths ([#24](https://github.com/duskglow/libniji/issues/24)):** a library found at start through the
  program's `$ORIGIN` is named by its full path in `dl_iterate_phdr`, `dladdr`, `dlinfo(RTLD_DI_LINKMAP)` and
  `_r_debug`, as on stock glibc.
- **Faster dynamic start-up:** about 42,000 fewer instructions per start (about 5%), one system call fewer.
- **Secure-mode `$ORIGIN`:** in a setuid or otherwise secure process, `$ORIGIN` comes from `/proc/self/exe`; if that
  cannot be read, it expands to nothing.

## libniji: fifteenth pre-release, 2026-11-20 (`snapshot-2026-11-20.4`)

`main` at commit `0e5a87e9`, tagged `snapshot-2026-11-20.4`. Changes since
[`snapshot-2026-11-20.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-20.3).

- **Thread exit and cancellation unwind C++ frames ([#25](https://github.com/duskglow/libniji/issues/25)):** on
  `pthread_exit` or cancellation, destructors of C++ locals run, `catch (abi::__forced_unwind &)` and `catch (...)`
  handlers are entered, and a held `std::lock_guard` is released; all ten cases checked behave as on stock glibc.
- **Start-up:** one page fault fewer per program start.

## libniji: fourteenth pre-release, 2026-11-20 (`snapshot-2026-11-20.3`)

`main` at commit `b732d9b4`, tagged `snapshot-2026-11-20.3`. Changes since
[`snapshot-2026-11-20.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-20.2).

- **Byte reads on a wide-oriented stream ([#23](https://github.com/duskglow/libniji/issues/23)):** `getc`, `fread`,
  `fgets`, `getdelim`, `ungetc` and `fputc` on a stream used for wide characters work on its bytes in order; util-linux
  `col` passes the issue's input through byte for byte. A multibyte sequence cut short by a byte that cannot continue
  it still lost its bytes (fixed in 21.1).
- **Executable stacks can be allowed (COMPAT-19):** programs, start-up libraries and `dlopen`ed libraries that ask for
  an executable stack are still refused by default, now with a message naming the object and how to allow it.
  `GLIBC_TUNABLES=niji.compat.execstack=1` accepts them and makes the stacks executable (not honoured in a secure
  process). See `docs/tunables.md`. A per-object allowlist is planned.

## libniji: thirteenth pre-release, 2026-11-20 (`snapshot-2026-11-20.2`)

`main` at commit `3f2a8452`, tagged `snapshot-2026-11-20.2`. Changes since
[`snapshot-2026-11-20.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-20.1).

- **Complete AddressSanitizer reports ([#26](https://github.com/duskglow/libniji/issues/26)):** ASan reports the main
  thread as `thread T0` and prints the allocation stack and the `SUMMARY` line, with exit status 1; 20 of 20 sampled
  gcc 14 ASan tests pass (14 of 20 on 20.1). LSan, TSan (ASLR off) and UBSan behave as on stock glibc.
- A sanitizer stack shows one more C library frame between `main` and `__libc_start_main` than on glibc.

## libniji: twelfth pre-release, 2026-11-20 (`snapshot-2026-11-20.1`)

`main` at commit `50abc44e`, tagged `snapshot-2026-11-20.1`. Changes since
[`snapshot-2026-11-19.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-19.2).

- **Sanitizers start ([#26](https://github.com/duskglow/libniji/issues/26)):** `ld.so` provides the private loader
  function GCC's sanitizer runtimes look up (`_dl_get_tls_static_info@@NIJI_PRIVATE`); programs built with
  `-fsanitize=address`, `leak` or `thread` reach `main`. ASan's report was incomplete (fixed in 20.2).
- **Dynamic sections readable ([#22](https://github.com/duskglow/libniji/issues/22)):** the dynamic sections of the
  program's libraries and of `dlopen`'d libraries can be read through the addresses the loader reports.
- **Dynamic start-up much faster:** an empty dynamically linked `main` runs in about 0.78 million instructions and 59
  page faults, down from 8.15 million and 76 (glibc 2.39: about 0.11 million and 49).

## libniji: eleventh pre-release, 2026-11-19 (`snapshot-2026-11-19.2`)

`main` at commit `d496d4c2`, tagged `snapshot-2026-11-19.2`. Changes since
[`snapshot-2026-11-19.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-19.1).

- **Debugger rendezvous: `_r_debug` exported ([#19](https://github.com/duskglow/libniji/issues/19)):** `ld.so`
  exports `_r_debug@GLIBC_2.2.5` (40 bytes) and keeps a program's copy current. Programs that copy it, such as Debian's
  `gnat1`, start; `gdb` lists shared libraries at `main` and stops at a breakpoint in a `dlopen`'d library. Keeping the
  program's copy current is a recorded difference with a compatibility entry (`COMPAT-35`).
- **`dl_iterate_phdr` names, in part ([#24](https://github.com/duskglow/libniji/issues/24)):** the loader and the C
  library are reported by full path, and a start-time library found through `$ORIGIN` is reported.
- C headers in progress: the build's headers are generated from libniji's ABI tables (not yet shipped).

## libniji: tenth pre-release, 2026-11-19 (`snapshot-2026-11-19.1`)

`main` at commit `fb63eeec`, tagged `snapshot-2026-11-19.1`. Changes since
[`snapshot-2026-11-18.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-18.2).

- **Canonical PLT entries honoured ([#10](https://github.com/duskglow/libniji/issues/10)):** the loader binds every
  library's references to a non-PIE executable's canonical PLT entry, so `&f` is the same address everywhere, as on
  glibc.
- **`strptime` number conversions take no sign ([#18](https://github.com/duskglow/libniji/issues/18)):** `%F`, `%Y`,
  `%s` and the others no longer accept a leading `+` or `-`; `%z` keeps its sign.
- C headers in progress (build only).

## libniji: ninth pre-release, 2026-11-18 (`snapshot-2026-11-18.2`)

`main` at commit `557dfdaa`, tagged `snapshot-2026-11-18.2`. Changes since
[`snapshot-2026-11-18.1`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-18.1).

- **Dynamic-section addresses relocated ([#22](https://github.com/duskglow/libniji/issues/22)):** the `d_ptr` entries
  (`DT_STRTAB`, `DT_SYMTAB`, `DT_GNU_HASH` and others) hold run-time addresses, as on glibc, for the program read
  through `_DYNAMIC` and for every object reached through `dl_iterate_phdr`; a PIE reading `DT_RUNPATH` through
  `DT_STRTAB` finds `$ORIGIN/`.
- More generated C headers in `niji6-dev`, with fixes to which declarations a header makes visible.

## libniji: eighth pre-release, 2026-11-18 (`snapshot-2026-11-18.1`)

`main` at commit `923df67e`, tagged `snapshot-2026-11-18.1`. Changes since
[`snapshot-2026-11-17.3`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-17.3).

- **More than 63 shared libraries ([#9](https://github.com/duskglow/libniji/issues/9)):** the loader no longer stops at
  a fixed number of start-time objects; programs needing 70 and 200 libraries start and run, directly and through
  `dlopen`, with output identical to stock glibc.
- **`getsockopt` and `setsockopt` with a NULL buffer ([#17](https://github.com/duskglow/libniji/issues/17)):** a NULL
  option buffer is passed to the kernel, which decides the result.
- **Character sets for `iconv` ([#6](https://github.com/duskglow/libniji/issues/6)):** `libc6` ships 43 charmaps in
  `/usr/share/i18n/charmaps/`; charmaps load without a fixed cap.
- **`/usr/bin/locale`** is part of `libc-bin`; `ldconfig` no longer caps its inputs; the named-semaphore table grows
  with use.
- `sigprocmask` with a null set follows POSIX.

## libniji: seventh pre-release, 2026-11-17 (`snapshot-2026-11-17.3`)

The day's third snapshot: `main` at commit `20dbed16`, tagged `snapshot-2026-11-17.3`. A snapshot of a work in progress,
not an alpha or a release candidate, and not for production. Changes since
[`snapshot-2026-11-17.2`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-17.2):

- **`ldconfig` and development symlinks ([#16](https://github.com/duskglow/libniji/issues/16)):** when a library's `.so`
  development link is an alias of its soname (libcmocka's `libcmockery.so`), `ldconfig` leaves the soname link on the
  real file instead of creating a loop; its links and output match Debian's own `ldconfig` in a trixie root.
- **`ldd` and `ld.so --list`** print the same paths and interpreter line as the reference; `ldd -v` still differs in the
  version lists it prints, as documented.
- **Symbol-less version nodes** (`GLIBC_ABI_DT_RELR` and others) are exported, so programs whose binaries require them load.
- **`/usr/bin/iconv`** is part of `libc-bin`, with libniji's own converters; more character sets follow (#6).
- `pthread_rwlock_tryrdlock` and `pthread_rwlock_trywrlock` return `EBUSY` when the lock is held.

Packages: the same two flavours (beside glibc: `niji6`, `niji6-dev`, version `0.0~snapshot20261117+20dbed16c07e`; as the
system C library, experimental: `2.39+niji20261117.3-1`, including `libc6-dbg`). Checks: empty root 19 pass, none fail;
trixie root with libniji swapped in 65 commands, 63 identical to stock glibc, 2 known differences (`ldd -v`), none
unexpected; lintian 10 errors (unchanged) and 59 warnings per suite (both new ones on `/usr/bin/iconv`).

Known gaps specific to this snapshot: the system flavour has no C headers yet (its `libc6-dev` replaces Debian's, so
compile with the flavour beside glibc); `libc6-dbg` has no debug file for `/usr/bin/iconv` (17 of 18 objects resolve).
Other limitations are as in the previous snapshot (#9, #19, 512 objects per process, no `dlmopen`, lazy binding,
`LD_AUDIT` or `libthread_db`, no security audit, Linux x86-64 only). Next: more `iconv` character sets, the loader
queue (#9, #10, #19), fixes for Yohane Linux (#17, #20, #21, #18), and the generated C headers.

## libniji: sixth pre-release, 2026-11-17 (`snapshot-2026-11-17.2`)

The day's second snapshot: `main` at commit `e4010743`, tagged `snapshot-2026-11-17.2`. Changes since
[`snapshot-2026-11-17`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-17). Snapshots now follow the
fixes for [Yohane Linux](https://github.com/duskglow/aqours) as they land, so several may appear in a day; the later ones
carry a `.N` suffix.

- **The vector math library, `libmvec.so.1`**, ships in `libc6` and `niji6`, with `libmvec.a` and `libmvec.so` in the
  development packages, so programs built against glibc's vector math entry points (Debian's graphviz) load and run.
  Each lane is computed by libniji's scalar `libm` function, so results match the scalar functions exactly; the vector
  entry points are not yet faster than the scalar ones.
- **A debug package, `libc6-dbg`** (system flavour, optional): the debug files of the shared objects, which ship
  stripped. Debuggers find each by build-id (all 17 objects resolve); full debug information is present for some objects
  so far and completing the rest is queued.
- `pow` special cases follow IEEE 754 and C23: a signalling-NaN operand gives a quiet NaN and raises invalid, and
  `pow(-1, y)` for a huge even or odd integer `y` returns ±1.

Packages: beside glibc `0.0~snapshot20261117+e4010743214e`; system flavour `2.39+niji20261117.2-1` (experimental).
Checks: empty root 19 pass; trixie root with libniji swapped in 63 commands, 56 identical, 7 known differences (the
`ldd` output), none unexpected; lintian 10 errors and 57 warnings per suite. The system flavour has no C headers yet.
Known gaps: #9 (more than 63 shared libraries at start), #19 (no `_r_debug` rendezvous). The `ldconfig` fix (#16) and the
`ldd` trace output came in the next snapshot.

## libniji: fifth pre-release, 2026-11-17 (`snapshot-2026-11-17`)

This is the fifth public pre-release, and the first under the project's new name, **libniji**. `main` is promoted to
commit `30d07e74`, tagged `snapshot-2026-11-17`. Like the earlier ones, it is a snapshot of a work in progress, not an
alpha or a release candidate, and it should not be used in production. These notes cover the changes since
[`snapshot-2026-11-16`](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-16).

### The new name

Nothing had been released, so the old names have no compatibility aliases. The C library's own Debian package names
(`libc6`, `libc-bin`, ...), `libc.so.6` and the loader's name do not change. The table of old and new names (packages,
the version suffix, the install prefix, the native interface library, headers, version nodes, macros, variables,
tunables and run-time names) is in
[`docs/install-packages.md`](install-packages.md#names-before-libniji), and on the
[GitHub release](https://github.com/duskglow/libniji/releases/tag/snapshot-2026-11-17).

### Summary

Four issues found by [Yohane Linux](https://github.com/duskglow/aqours) (the distribution built on libniji, formerly
Aqours) in its first stage are fixed or partly fixed:

- **[#7](https://github.com/duskglow/libniji/issues/7):** binaries built against older C libraries, such as Debian's
  `gawk`, start: `libm.so.6` and `libc.so.6` now export the old `GLIBC_2.2.5` versions they bind (`fmod`, `fmodf`, `exp`,
  `exp10`, `pow`, `hypot`, `hypotf`, `log`, `log2`, `pthread_sigmask`).
- **[#5](https://github.com/duskglow/libniji/issues/5):** the system packages ship `libresolv.so.2` and `libresolv.so`,
  so Debian programs that need it (`libkrb5` and its users) load. `libresolv.a` stays an empty archive:
  its functions are in `libc.a`, so a static `-lresolv` link works.
- **[#8](https://github.com/duskglow/libniji/issues/8):** `getaddrinfo` returns `EAI_AGAIN` ("Temporary failure in name
  resolution") when no nameserver can be reached, as the reference does, instead of `EAI_SYSTEM`.
- **[#6](https://github.com/duskglow/libniji/issues/6), partly:** `iconv` converts EUC-JP (a round trip is byte for byte
  identical), and 58 of the 1180 character-set names the reference lists open. ISO-8859-15 and most of the others do
  not open yet, and Debian's own `iconv` program does not start on libniji yet. The issue stays open; the work to cover
  the rest is under way.

Also new: **`ldd`** ships in `libc-bin`; the development package carries the remaining development links and archives
(`libBrokenLocale`, `libg.a`, `libmcheck.a`, `libpthread_nonshared.a`); and `libc6-dev`'s control fields now pull in
`linux-libc-dev`, `libcrypt-dev` and `rpcsvc-proto` and provide a versioned `libc-dev`, as Debian's do.

### Packages

The same two flavours as before, built by `tools/deb/build.sh` for Debian 13 (trixie) and Devuan 6 (excalibur), amd64,
attached with `SHA256SUMS`. GitHub does not allow `~` in asset names, so the `niji6` files are published with `.` in its
place. `SHA256SUMS` lists the names as published, and the package versions inside the files are unchanged.

- **Beside glibc** (`niji6`, `niji6-dev`), version `0.0~snapshot20261117+30d07e74b559`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`), version
  `2.39+niji20261117.1-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Empty root | 19 checks pass, none fail |
| Trixie root with libniji swapped in | 63 commands: 56 identical to stock glibc, 7 known differences, none unexpected. The 7 are `ldd` output: library paths spelled `/usr/lib/...` where the reference prints `/lib/...`, the interpreter line, and `ldd -v`'s blocks. A fix is in progress |
| The Yohane issues | #7, #5 and #8 checked with Debian's own binaries in the trixie root; #6 as described above |
| Symbol check | Symbol sets as in the last snapshot, plus the new old-version exports and `libresolv.so.2` |
| Lintian | 10 errors and 40 warnings per suite (7 and 48 before). The 3 new errors flag the new empty archives (`libg.a`, `libmcheck.a`, `libpthread_nonshared.a`), which are empty on purpose. 8 warnings fewer because `libc6` now declares its self-provided `libc.so.6` prerequisite, 2 fewer with the added development links, and 2 new ones on `ldd` |

**The system flavour has no C headers yet.** Its `libc6-dev` replaces Debian's, so a root using the system packages
cannot compile C until libniji's own headers land. The flavour beside glibc keeps the system's headers.

Still true: swapping into a stock trixie root needs `--force-depends`, because some trixie packages require a C
library version of at least 2.41 and libniji presents 2.39.

### Known limitations

- **[#9](https://github.com/duskglow/libniji/issues/9):** a program that needs more than 63 shared libraries at start
  fails before `main` with "too many objects". A fix (no fixed limit) is queued at high priority.
- at most 512 loaded objects per process in all (start-time objects plus `dlopen`);
- no `dlmopen`, no lazy binding, no `LD_AUDIT`, and no debugger rendezvous (`_r_debug`; it landed in
  `snapshot-2026-11-19.2`, [#19](https://github.com/duskglow/libniji/issues/19)) or `libthread_db` yet, so
  debuggers cannot follow shared libraries or threads in a running program;
- no vector math library (`libmvec.so.1`) in this snapshot (it has landed since);
- no C headers of libniji's own yet;
- Rust `std` programs are not supported yet;
- no security audit yet;
- Linux x86-64 only.

### What's next

- **The loader:** issue #9 (no limit on start-time objects), the trace output of `ldd` and `ld.so --list`, a split of
  the loader into modules, and the debugger rendezvous.
- **`iconv`:** the remaining character sets (#6).
- **Packages:** `libmvec.so.1`, `libc6-dbg`, `libthread_db.so.1`.
- **The header generator** and the first generated C headers.

<!-- History: the entries below describe what was released under the project's earlier names and keep
     them. Add a new release above this line. -->

## Liella (now libniji): fourth pre-release, 2026-11-16 (`snapshot-2026-11-16`)

This is the fourth public pre-release: `main` promoted to commit `23b9dfdb`, tagged `snapshot-2026-11-16`. Like the
earlier ones, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not be used
in production. These notes cover the changes since
[`snapshot-2026-11-15`](https://github.com/duskglow/liella/releases/tag/snapshot-2026-11-15).

**A name change is coming.** Liella will be renamed **libniji** before its first versioned release. This is the last
snapshot under the old name. The next one is published as libniji, with a table mapping the old names to the new ones
(packages, paths, macros, version names). Nothing has been released yet, so the old names get no compatibility aliases.

### Summary

- **Dynamically linked C++ programs** built against the distribution's shared `libstdc++.so.6` now run with Liella as
  the system C library, including an exception thrown across a shared library.
- **`LD_PRELOAD` and the preload file** are honoured at program start. `fakeroot` works in a Debian root running on
  Liella.
- **`getconf` and `getent`** are part of Liella and ship in `libc-bin`.
- **`apt`** runs in a Debian 13 (trixie) root with Liella swapped in for glibc. That root now runs 52 commands with the
  same output and status as on stock glibc (47 before).
- **Start-up page-fault bounds** tightened again.

### Dynamic linking

- **C++ unique symbols.** `libstdc++` relies on `STB_GNU_UNIQUE` symbols (106 in Debian's build). The loader now binds
  them at start by the order of the global scope, with no fixed table. Before, a fixed 64-entry table overflowed, and the
  failure was reported as "malformed symbol tables". `dlopen`'s table of unique symbols now grows as needed, with no cap,
  and running out of memory is reported as such.
- **Preloading** works as ld.so(8) describes. The objects named in `LD_PRELOAD` (separated by spaces or colons) load
  first, then those named in the preload file: `/etc/ld.so.preload` for the system packages, and
  `/usr/lib/liella/etc/ld.so.preload` for the packages that sit beside glibc. They load after the program and before
  its libraries, so their symbols interpose, and `dlsym(RTLD_NEXT, ...)` reaches the next definition. A name without a
  slash is searched like a `DT_NEEDED` name. An object that cannot be preloaded prints the reference's message, and
  the program runs anyway. In a set-user-ID or set-group-ID
  program, `LD_PRELOAD` accepts only a name without a slash, from the trusted directories, and only for a library that
  is itself set-user-ID. See
  [`docs/install-packages.md`](https://github.com/duskglow/liella/blob/snapshot-2026-11-16/docs/install-packages.md).

### C library utilities

`libc-bin` now ships two more utilities beside `ldconfig`:

- **`getconf`**, with its table of names generated from Liella's ABI tables. Its output matches the reference in 25
  recorded transcripts.
- **`getent`**, dynamically linked and using Liella's own name services (`files` and `dns`).

Both are compared against the reference with the transcript harness, in private roots.

### Packages

The same two flavours as before, built by `tools/deb/build.sh` for Debian 13 (trixie) and Devuan 6 (excalibur), amd64,
attached with `SHA256SUMS`. GitHub does not allow `~` in asset names, so the `liella6` files are published with `.` in
its place. `SHA256SUMS` lists the names as published, and the package versions inside the files are unchanged.

- **Beside glibc** (`liella6`, `liella6-dev`), version `0.0~snapshot20261116+23b9dfdb5880`.
- **As the system C library** (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`), version
  `2.39+liella20261116.1-1`, **experimental**.

Checks on this commit:

| Check | Result |
|---|---|
| Empty root | 15 checks pass, including a C++ `iostream` program and an exception thrown across a shared library, both against the shared `libstdc++.so.6` |
| Trixie root with Liella swapped in | 52 of 52 commands identical to stock glibc. New: `apt-get check`, `apt-cache policy`, and two `fakeroot` cases |
| Symbol check | All symbol sets as in the last snapshot |
| Lintian | 7 errors and 48 warnings per suite. The errors are the same as in the last snapshot; the 3 new warnings are on the new utilities (no manual pages yet for `getconf` and `getent`) |

Still true: swapping into a stock trixie root needs `--force-depends`, and dpkg leaves glibc's `/var/cache/ldconfig`
behind.

**Known issue in the release check, not in the packages.** The package-layout check (`tools/deb/check-system.sh`) at
this commit does not yet list `/usr/bin/` and `/usr/bin/getent` for `libc-bin`, so it reports two problems on these
packages. The packages are as intended. The check is fixed on `next`.

### Start-up layout

The start-up page-fault bounds of each product profile (`true`, `locale`, the tools, `localtime`) were tightened to
the level the 64 KiB window bins reach, and two other CPU classes measure the same. Bounds only ever tighten.

### C headers

Liella's own C headers are being generated from its ABI tables. Since the last snapshot, the tables of which names
each header makes visible (by feature-test level), which calls each header declares, and which C++ declarations are
`noexcept` have landed. The generator and the first headers come next.

### Known limitations

Unchanged from [`snapshot-2026-11-15`](https://github.com/duskglow/liella/releases/tag/snapshot-2026-11-15), except
that `LD_PRELOAD` is now provided:

- at most 512 loaded objects per process;
- no `dlmopen`, no lazy binding, no `LD_AUDIT` and no `libthread_db` yet;
- no C headers of Liella's own yet;
- Rust `std` programs are not supported yet;
- no security audit yet;
- Linux x86-64 only.

### What's next

- **The rename to libniji.**
- **[Yohane Linux](https://github.com/duskglow/aqours)** (formerly Aqours), the Linux distribution built on Liella,
  starts its first stage from this snapshot.
- **More utilities:** `locale`, `localedef` and the time-zone tools.
- **The loader's trace output** (`ld.so --list`, `LD_TRACE_LOADED_OBJECTS`) is being made to match the reference
  exactly.
- **The header generator** and the first generated C headers.

## Liella: third pre-release, 2026-11-15 (`snapshot-2026-11-15`)

This is the third public pre-release: `main` promoted to commit `bade54e0`, tagged `snapshot-2026-11-15`. Like the
earlier two, it is a snapshot of a work in progress, not an alpha or a release candidate, and it should not be used
in production. These notes cover the changes since `snapshot-2026-11-07`.

Ratios are Liella/glibc 2.39 on the same machine: below 1.00 means Liella takes less, above 1.00 more.

### Summary

- **The dynamic loader is complete enough to run real programs.** Liella's `ld.so` loads shared objects, finds them
  by name at start-up, starts `libc.so.6`, runs constructors and destructors, creates threads with thread-local
  storage, and provides `dlopen`, `dlsym`, `dlvsym`, `dlclose`, `dladdr`, `dladdr1` and `dlinfo`.
- **Liella can be the system C library.** New experimental *system* packages (`libc6`, `libc-bin`, `libc6-dev` and
  friends) replace glibc's. In a Debian 13 (trixie) root with Liella swapped in for glibc, 47 commands of the
  distribution's own programs (`ls`, `sort`, `grep`, `sed`, `awk`, `bash`, `perl`, `python3`, `find`) produce the
  same output and status as on stock glibc.
- **`ldconfig`** is now part of Liella, along with its dpkg trigger.
- **Start-up layout**: the build traces what it has just built, and start-up code is placed in fixed 64 KiB windows,
  so unrelated changes no longer move start-up page-fault counts.
- **`libm`**: on an AMD Zen 3 host the median time ratio of the `libm` rows fell from 6.19 to 1.98.
- **`regcomp`** compiles patterns at any nesting depth and has no fixed size cap.
- **Reference packages are attached to this release**, with `SHA256SUMS`.

### Dynamic linking: what `ld.so` does now

`cargo xtask so` builds `target/liella/ld-linux-x86-64.so.2`. Since the 11-07 snapshot it:

- **maps every loadable object through one validated reservation** and accepts any number of writable `PT_LOAD`
  segments, keeping the bounds, no-W+X, RELRO and secure-mode checks;
- **finds `DT_NEEDED` libraries by name at program start** through the same search as `ld.so --list` and `dlopen`:
  `DT_RPATH`, `LD_LIBRARY_PATH` (ignored in secure mode), `DT_RUNPATH`, the loader cache (`/etc/ld.so.cache`), then
  the default directories. A program whose dependencies are all named by path does no extra work. Liella's own
  libraries (`libc.so.6`, `libm.so.6`, ...) resolve only from Liella's library directory, or from `LD_LIBRARY_PATH`
  for testing a build, never through `RPATH`/`RUNPATH` or the cache (a recorded difference);
- **starts `libc.so.6`**: runs libc's early initialisation from `ld.so`, refuses a `libc.so.6` from a different build,
  runs IFUNC resolvers once in a deferred pass, and runs constructors and destructors in the reference's order;
- **creates threads with TLS** in dynamically linked programs;
- **`dlopen`, `dlsym`, `dlvsym`**: the loader's readers are lock-free and safe against a concurrent `dlopen`;
  `dl_iterate_phdr` callbacks run with no loader lock held; the TLS blocks of `dlopen`ed objects are placed at `dlopen`;
- **`dlclose`** unloads objects. A C++ `thread_local` destructor that is still pending keeps its object loaded, and the
  object unloads after that destructor runs;
- **`dladdr`, `dladdr1` and `dlinfo`**.

**Smoke test with real programs.** Debian trixie sources built against Liella with their own test suites (zlib,
xz-utils, sqlite3, grep, sed, diffutils, findutils, coreutils, gawk, bash, perl, python3 and cppunit), plus programs that
load and unload plug-ins repeatedly (Lua modules, a C++ library with `thread_local` state). The three behaviour
findings of the first run (`readdir` on a removed directory, `regcomp` refusing deep nesting, `errno` after a failed
`setlocale`) are fixed, and so is a crash the second run found in `dlclose` with a pending `thread_local` destructor.

### Packages

Both flavours are built by `tools/deb/build.sh` for Debian 13 (trixie) and Devuan 6 (excalibur), amd64, and are
attached to this release with `SHA256SUMS`. Two builds of the same commit give byte-identical packages. GitHub does not allow `~` in asset names, so
the `liella6` files are published with `.` where their Debian version has `~` (`0.0.snapshot...` for
`0.0~snapshot...`); `SHA256SUMS` lists the names as published, and the package versions inside are unchanged. See
[`docs/install-packages.md`](install-packages.md).

**Beside glibc (`liella6`, `liella6-dev`)**, version `0.0~snapshot20261115+bade54e077b7`: everything under
`/usr/lib/liella`; glibc and every existing program are untouched, and purging the packages leaves the system as it
was. A program selects Liella through its interpreter: `liella-gcc` / `liella-g++` link with
`--dynamic-linker=/usr/lib/liella/lib64/ld-linux-x86-64.so.2`.

**As the system C library (`libc6`, `libc-bin`, `libc6-dev`, `libc-dev-bin`, `locales`, `libc-l10n`)**, version
`2.39+liella20261115.2-1`, **experimental**: these replace glibc's packages, for building a system on Liella (the
Aqours project (now Yohane Linux), below). They ship the loader at `/lib64/ld-linux-x86-64.so.2`, the multiarch library directory,
`ldconfig` and its dpkg trigger, dpkg `symbols` and `shlibs` files so packages built against Liella get correct
dependencies, and the start files, so plain `gcc` links against Liella. Validated on this commit in an empty root (C and
C++ programs start through the system loader) and in a trixie root with Liella swapped in (the 47 commands above).
- The version sorts above every `libc6 (>= 2.39)` dependency and below 2.40, so a package that needs a glibc 2.40 or
  2.41 symbol honestly does not install. Swapping into a stock trixie root therefore needs `--force-depends`
  (trixie's `util-linux` depends on `libc6 (>= 2.41)`).
- A swap leaves glibc's `/var/cache/ldconfig` behind (not owned by Liella's `libc-bin`).
- Liella has no C headers of its own yet: `libc6-dev` programs compile with the system's glibc headers.

### Start-up layout

The build traces the products it has just built (under `gdb`) and groups the code and data the trace touched; no
function-name list is committed any more. Start-up text is placed in 64 KiB windows planned per program mode, each
window ending on a window boundary, so a change outside a window cannot move that window's page faults. The start-up
page-fault bounds only tighten (the release `localtime` bound went from 42 to 40 in this snapshot).
- A product build needs a tracer; `LIELLA_LAYOUT_TRACE=ungrouped` builds an ungrouped product without one
  ([`docs/plants.md`](plants.md)).
- A per-change byte budget per window, replacing page-fault counts as the per-change check, is next.

### `libm`

Timing sweep of every `libm` row on AMD Zen 3 (Ryzen 5 5500 class), `next` at `bc146cce`, 2026-11-13, beside the
11-07 sweep on the same host ([`results/timing-sweep-zen3-libm-1113-table.md`](../results/timing-sweep-zen3-libm-1113-table.md)):
176 rows, 28 faster, 7 parity, 141 slower. The median time ratio fell from 6.19 to 1.98 and the geometric mean from
9.76 to 3.25; 21 rows moved from slower to faster or parity. Complex, `long double` and the error and gamma families
are still far slower than glibc.

- **Quick first phases** for the `exp`, `log`, trigonometric, inverse trigonometric and hyperbolic families and `pow`,
  and `float` functions computed in one pass in `double`.
- **Slow tails removed**: `hypot` has one correctly rounded path for every finite input (with an FMA build), and
  `lgamma`/`lgammaf` answer edge arguments without the slow path.
- **Hardware square root through a safe interface**: the math kernels stay free of `unsafe` at no cost.
- Correct rounding is kept; each family's accuracy contract is a recorded difference.

### Regular expressions

- **`regcomp` at any nesting depth**: the parse tree is an arena, the parser uses explicit stacks, and the compiler
  recurses natively for 64 levels and continues deeper patterns with an explicit frame stack.
- **No fixed size cap**: every compiler allocation is fallible and bounded by the process's own memory limits;
  exhaustion is `REG_ESPACE`, never an abort.
- **Cheaper repetition scopes**, and back-references at 22,913 instructions per call on the back-reference row
  (glibc 21,970).

### glibc 2.41 functions

`sched_getattr` and `sched_setattr` (glibc 2.41) are implemented. Liella's ABI level stays glibc 2.39 until the
2.40/2.41 additions are complete; in the dpkg `symbols` file these two depend on this Liella build or later.

### Compatibility flags and differences

- The decision, compatibility and saturation registers are one file per record under `records/`; the tables in `docs/`
  are generated from them (`cargo xtask records-gen`).
- **Compatibility flags**: 30 registered (COMPAT-1 to COMPAT-30). A row is a promise to design the flag, not an
  implemented flag.
- **Differences from glibc** ([`docs/differences-from-glibc.md`](differences-from-glibc.md)), new loader rows
  among them: a failing `dlopen` runs no IFUNC resolver of the new set; malformed objects are refused before anything
  is mapped; objects that ask for an executable stack are refused; `dlsym`, `dlvsym` and `dlclose` refuse a handle
  `dlopen` did not return or one already closed; `dlopen` in a statically linked program fails cleanly; Liella's own
  libraries resolve only from its own directory.

### Changes users may notice

- A failed `setlocale` sets `errno` (`ENOENT` for a name, `EINVAL` for an unknown category).
- `dlopen` with any of the eight high mode bits `0x01000000`-`0x80000000` fails with `invalid mode parameter`: they
  are reserved for Liella, and public loader features will come as functions, not through these bits.
- An opt-in link interface registers exit and fork handlers without `libc_nonshared.a`
  ([`docs/install-packages.md`](install-packages.md)); the default is unchanged.

### Known limitations

- **At most 512 loaded objects per process**, the start-time objects included; the `dlopen` that would load one more
  returns `NULL`. glibc has no fixed limit; growing the table is planned.
- **`dlmopen` and link-map namespaces are not provided yet.**
- **No lazy binding**: symbols are bound at load time.
- **Not available yet**: `LD_PRELOAD`, `LD_AUDIT`, `libthread_db` (debugger support), `libc_malloc_debug`; `dlopen`
  in statically linked programs (fails cleanly).
- **No C headers of Liella's own yet** (in progress, below).
- **Running unmodified glibc-linked binaries** that need compatibility-only symbol versions is not supported yet.
- **Rust `std` programs** are not supported yet.
- **No security audit yet.**
- **Platforms**: Linux x86-64 only.

### What's next

- **[Aqours](https://github.com/duskglow/aqours)**: a Linux distribution based on Devuan, built on Liella, under
  active development. The loader and the system packages in this snapshot are what its first stage needed.
- **Liella as the system C library**: Liella's own C headers (generated from its ABI tables and the standards; the
  first slices have landed), the remaining C library utilities (`ldd`, `getent`, `getconf`, `iconv`, `locale`,
  `localedef`) and the time-zone tools, and the glibc 2.40/2.41 additions programs need.
- **Start-up layout**: the per-window byte budget as the per-change check.
- **Loader**: growing the 512-object table, `dlopen` in static programs, lazy binding, `LD_PRELOAD`, `libthread_db`.
- **`libm`**: the remaining slow families.

## Second pre-release, 2026-11-07

This is the second public pre-release: the `next` branch promoted to `main` around 2026-11-07. Like
the first, it is a public work in progress, not an alpha or a release candidate, and it should not
be used in production. It is tagged `snapshot-2026-11-07`: a snapshot of the development tree, not a
version.

Every figure below says where it comes from and when it was measured. "The measured tree" is `next`
at commit `136b5246` (2026-11-07), the tree of this pre-release; timing figures name the tree they were
measured on. Work still on its way is named "in progress", without figures. Ratios are Liella/glibc 2.39 on the same
machine: below 1.00 means Liella takes less, above 1.00 more. A timing verdict is "faster" below
0.95, "slower" above 1.05 and "parity" between.

### Summary

- **Dynamic linking (phase 14) has started, and dynamically linked programs still do not run.**
  Liella now builds an `ld.so` that relocates itself and starts a program that needs no shared
  object. It does not load shared objects yet.
- **Static PIE** programs (`-static-pie`) are supported.
- **`libm`**: `exp` and `log` have a new quick first phase, the x87 `sinl` and `cosl` take about
  half of glibc's cycles, and the complex `_Float128` functions (milestone 5) are done. Most `libm`
  rows are still slower than glibc's, `long double` and complex ones by far.
- **Strings, memory and locale**: most timed rows are at parity with glibc or faster on the three
  classes of processor timed.
- **Symbols**: 557 of the 4,305 names of the glibc 2.39 ABI are not defined yet (716 on 2026-10-24).

### Landed late in this run

These landed on `next` on 2026-11-07, after the timing sweeps below were measured:

- **`expf`, `exp2f`**: a one-pass `float` path had left a dependency between consecutive calls
  (a conversion into a register it did not clear first). Fixed: booked timing on the N100, `expf`
  3.11 to 1.66 and `exp2f` 3.13 to 1.67 (Liella/glibc, before/after the fix); on Ivy Bridge `expf`
  2.51 to 1.24.
- **Quick first phases** for `exp2`, `exp10`, `log2`, `log10`, `log1p`, `sin`, `cos`, `tan` and
  `pow`. In progress: `expm1`, the inverse hyperbolic functions. No sweep figures for these yet.
- **Wide-character classification** in the built-in `C` and `C.UTF-8` locales reads one two-stage
  table of class words, and `towctrans` recognises the `toupper`/`tolower` descriptors directly.
- **Start-up page faults**: a statically linked coreutils `printf` (`printf '%s %d %x\n' a 1 1`,
  address randomisation off, one warm-up and five identical runs) takes 61 page faults on the
  measured tree and 62 on the 2026-10-24 tree, on the same host as the test figures below. Run-time
  start-up functions are kept in the hot text group again, and a build check now fails when a hot-text
  key matches no function.

### Tests and symbols on the measured tree

**Tests** (`cargo xtask status` on the measured tree, 2026-11-07, Intel Xeon Platinum 8151 (Skylake-SP),
Linux 6.8): 5,484 tests are specified and 577 of them are still pending (stubs for behaviour not yet
implemented): 85 belong to phase 14, 316 to phase 15, 173 to the mathematics track and 3 are
listed deferrals.

**Symbols** (`cargo xtask so && cargo xtask symcov` on the measured tree, 2026-11-07, the same
host): the glibc 2.39 ABI table (`spec/abi/versions.tsv`) has 4,305 names (4,600 version rows), and
557 of those names are not defined by any Liella product yet:

| Class | Names | Planned in |
|---|---:|---|
| dynamic linking: `ld.so` 33, the `dl*` functions of `libc.so.6` 11, `libthread_db` 40, `libc_malloc_debug` 26 | 110 | Phase 14 |
| compatibility-only versions in libraries Liella ships (`libc.so.6` 111, `libm.so.6` 37, `libresolv.so.2` 11) | 159 | Phase 15 |
| legacy tier, default version (`__libc_sa_len`, `bindresvport`) | 2 | Phase 15 |
| `GLIBC_PRIVATE` (internal to glibc's own libraries: `libc.so.6` 278, `libnsl.so.1` 6, `libresolv.so.2` 2) | 286 | out of scope |

Against the 2026-10-24 table: the 18 complex `_Float128` names are defined (`libm` milestone 5 is
closed); `libnsl.so.1` is now built (below), so its 121 public names are defined and its 6
`GLIBC_PRIVATE` names moved to the out-of-scope row; 17 ONC RPC names of `libc.so.6` are now
exported (below).

### Dynamic linking (phase 14): what `ld.so` does today

`cargo xtask so` now also builds `target/liella/ld-linux-x86-64.so.2`. Today it:

- **relocates itself** before it reads any word a relocation writes. The build checks this: it
  follows every function `ld.so`'s entry reaches before the relocation pass and refuses the product
  if one of them reads a relocated word (D-27.13);
- **is a product of its own**: it links, passes the build's link checks, and answers `--version`
  and `--help` (its own text; [`docs/differences-from-glibc.md`](differences-from-glibc.md));
- **starts a position-independent program that needs no shared object, both ways**: as the
  program's interpreter (`PT_INTERP`), and as `ld.so PROGRAM ARGS`. It applies the program's
  relative relocations (RELA and RELR) and its read-only-after-relocation segment, then enters it.
  The tests start such a program 100 times each way, half of them with address randomisation off
  (D-27.14);
- **clears the environment in secure mode**: it copies the auxiliary vector, decides secure mode
  once from `AT_SECURE`, removes the variables on its unsecure list in secure mode, and only then
  reads its own `LD_*` settings and tunables (D-27.14).

What it does not do yet: load shared objects (a program that names one in `DT_NEEDED` is refused,
with exit status 127), so `libc.so.6` itself is not loaded and **dynamically linked programs still
do not run against Liella**; `dlopen`, `dlsym` and the other `dl*` functions; lazy binding; TLS for
modules; `LD_PRELOAD`, `LD_LIBRARY_PATH` and `LD_AUDIT`; `libthread_db`; `libc_malloc_debug`.
The phase's story list is
[`plan/06-phases/17-phase-14-dynamic-linking.md`](../plan/06-phases/17-phase-14-dynamic-linking.md).

### Static PIE

Programs can be linked against `libc.a` as static position-independent executables, with the start
file `liella-rcrt1.o` (D-27.10). The start code relocates the program with the same self-relocator
as `ld.so`, then records the load bias once (D-27.12). `dl_iterate_phdr`, `_dl_find_object`,
`backtrace`, `backtrace_symbols` and the `%n` read-only check use that bias. One conformance
program starts a C++ static PIE at 100 random load addresses and checks these interfaces and an
exception thrown through three frames; another checks the `backtrace` addresses and text.

### `libm`

Since 2026-10-24:

- **Quick first phase for `exp` and `log`** (D-10.51; D-10.54 for `exp`, D-10.60 for `log`): a short
  computation that returns the correctly rounded result when its error test decides it, and
  otherwise hands the argument to the earlier fast path, in both builds (with and without FMA). Time ratios from the sweep
  tool on idle timing hosts, 2026-11-07, on the code that landed:

  | Function | Ivy Bridge (no FMA) | N100 | Before (11-07 sweep, Ivy Bridge / N100) |
  |---|---:|---:|---:|
  | `exp` | 1.89 | 2.17 | 2.90 / 3.35 |
  | `log` | 1.94 | 2.11 | 5.18 / 5.88 |

  The Ivy Bridge `exp` figure had a large round-to-round spread (0.68); read it as approximate.
  Both functions remain about twice as slow as glibc's on these two classes.
- **x87 `sinl`, `cosl` and `sincosl`**: a new tier in integer arithmetic (D-10.52, D-10.56). Cycles
  per call against glibc (`perf stat`, three interleaved rounds, idle hosts, 2026-11-07): Ivy Bridge
  `sinl` 0.48, `cosl` 0.48, `sincosl` 0.74; N100 `sinl` 0.55, `cosl` 0.56, `sincosl` 0.81. Large
  arguments (10^10, 10^300) measure the same. The 11-07 sweep, before this tier, timed `sinl` and
  `cosl` at 112 (Ivy Bridge) and 88 (N100).
- **`float` `expf` and `exp2f`**: a single pass in `double` arithmetic. Not yet timed on the timing
  hosts.
- **Fast tiers that landed on 2026-11-05 and 11-06**: `double` `sin`, `cos`, `tan` and `sincos`;
  FMA builds of `exp2`, `log2`, `log10` and `pow`; `expm1`, the hyperbolic functions and `cbrt`;
  inverse trigonometric functions and `hypot`; Bessel, gamma and error functions; `float`
  hyperbolic functions. Examples from the 11-07 sweep against the 11-05 snapshot on Ivy Bridge:
  `sin` 4.04 to 2.22, `cos` 3.92 to 2.13, `tan` 4.96 to 2.83, `sinhf` 11.8 to 0.66, `tgammaf`
  1,270 to 0.58.
- **Milestone 5**: the 18 complex `_Float128` functions are implemented.
- **In progress**: quick phases for `exp2`, `exp10`, `expm1`, `log2`, `log10`, `log1p`, `sin`, `cos`,
  `tan`, `pow` and `cexp`.

**Where `libm` stands** (timing sweep of every `libm` row, `next` at `66b8d3ba`, 2026-11-07, Intel
Xeon E3-1265L v2 (Ivy Bridge) and Intel N100; [`results/timing-sweep-libm-1107-table.md`](../results/timing-sweep-libm-1107-table.md)).
This sweep ran before the `exp`, `log`, `sinl`/`cosl` and `expf`/`exp2f` changes above. Of 166
rows, by time ratio:

| Time ratio | Ivy Bridge | N100 |
|---|---:|---:|
| 1.05 or less (faster or parity) | 6 | 6 |
| over 1.05 to 2 | 23 | 22 |
| over 2 to 5 | 39 | 49 |
| over 5 to 20 | 52 | 43 |
| over 20 to 100 | 9 | 18 |
| over 100 | 37 | 28 |
| median | 6.98 | 5.83 |

Median by precision (Ivy Bridge / N100): `float` 2.27 / 2.66, `double` 3.62 / 3.52, `_Float128`
10.4 / 7.5, `long double` 115 / 84. The complex functions have a median of 274 / 239. The rows
over 100 are mostly `long double` and complex functions.

### Strings, memory and locale

Timing sweep 1106E (`next` at `34c98f61`, 2026-11-06, every non-`libm` row; Ivy Bridge (Xeon
E3-1265L v2) and N100; [`results/timing-sweep-1106e-table.md`](../results/timing-sweep-1106e-table.md)):

| Rows | Ivy Bridge faster / parity / slower, median | N100 faster / parity / slower, median |
|---|---|---|
| all 407 judged rows | 252 / 99 / 56 | 313 / 74 / 20 |
| string and memory (`cbench_memref`, 117) | 62 / 33 / 22, 0.94 | 89 / 24 / 4, 0.73 |
| locale (`cbench_locale`, 33) | 19 / 9 / 5, 0.88 | 24 / 4 / 5, 0.80 |
| hot paths (`cbench_hot`, 58) | 32 / 17 / 9, 0.92 | 49 / 9 / 0, 0.67 |

The first sweep on an AMD Zen 3 (Ryzen 5 5500 class, `next` at `66b8d3ba`, 2026-11-07;
[`results/timing-sweep-zen3-1107-table.md`](../results/timing-sweep-zen3-1107-table.md)) judged 376
non-`libm` rows: 274 faster, 64 parity, 38 slower, median 0.75.

The work behind them: AVX2 and SSE2 kernels and short-length entries for `memcmp`, `__memcmpeq`,
`strcmp`, `strncmp`, `strcasecmp`, `memset`, `memchr`, `rawmemchr`, `strstr` and the copy
functions; `nl_langinfo` answered from a table per locale view; faster `wctype` lookups; lower
first-call cost for `setlocale`, `strcoll`, the time-zone load and `bindtextdomain`; directory walks
(`nftw`, `readdir`) and `glob` sorting. The per-row tables are in
[`docs/benchmarks.md`](benchmarks.md) and `results/`.

The workload count of real programs (the 2026-10-24 figure below) was not repeated on the measured
tree.

### Changes users may notice

- **`libnsl.so.1`** is built now, as a placeholder whose NIS/YP and NIS+ functions fail (121
  compatibility-only names, so only programs already linked against it bind them; D-29.6).
- **The ONC RPC client, port-mapper calls and server** are failing stubs; 17 of these names that
  were not exported before are exported now, at their compatibility versions (D-29.5).
- **Static C++ programs** that throw an exception without using threads run.
- **stdio**: a read function entered with the stream's error indicator already set leaves `errno`
  unchanged.

Deliberate differences from glibc are listed with their reasons in
[`docs/differences-from-glibc.md`](differences-from-glibc.md).

### For contributors: tests and CI

Every change must now prove its tests with plants (deliberately broken copies of the changed code)
run by `cargo xtask plants` ([`docs/plants.md`](plants.md)); `cargo xtask affected` selects the
tests a change can reach; the timing sweep tool (`xtask sweep`, [`docs/benchmarks.md`](benchmarks.md)
section 6) times every benchmark row against glibc with interleaved rounds on idle hosts.

### What does not work yet

- **Dynamic linking (phase 14)**: dynamically linked programs do not run (above).
- **Legacy tier and binary compatibility (phase 15)**: running unmodified glibc-linked binaries has
  not been demonstrated; 159 compatibility-only symbol versions and two legacy default symbols are
  not defined
  ([`plan/06-phases/18-phase-15-legacy-tier-and.md`](../plan/06-phases/18-phase-15-legacy-tier-and.md)).
- **Rust `std` programs** are not supported yet; Rust programs are `#![no_std]`
  ([`docs/toolchain.md`](toolchain.md) section 8).
- **Security audit**: the library has not had one; it is planned after phase 15.
- **Platforms**: Linux x86-64 only.

### Processors

The measured tree's status and symbol figures come from an AMD EPYC 7551 (Zen 1) with Linux 6.8.
Timing figures come from Intel Xeon E3 v2 (Ivy Bridge), Intel N100 and AMD Zen 3 hosts, as named
with each table. Tests run on the processor classes listed in
[`CONTRIBUTING.md`](../CONTRIBUTING.md) ("Tested processors").

## Previous release: soft release, 2026-10-24

This is a soft release: the current tree, published in a fresh repository. It is a public work
in progress, not an alpha or a release candidate, and it should not be used in production.

Released 2026-10-24 as the first commit of this repository, cut from the development tree; that
commit's message names the development commit it was cut from. It had no tag when it was published;
on 2026-11-07 it was tagged `snapshot-2026-10-24`. Every
figure below says where it comes from and when it was measured.

### What Liella is

Liella is a clean-room implementation of the GNU C library ABI, glibc 2.39, for x86-64 Linux,
written in Rust. It aims to export glibc's symbols with glibc's calling conventions, data
layouts and symbol versions, so that programs built against glibc's headers can use it. The
contract is [`glibc-functional-spec.md`](../glibc-functional-spec.md); the ABI data is in
`spec/abi/`; the design, phases and decision register are in
[`implementation-plan.md`](../implementation-plan.md) and `plan/`.

Licence: LGPL-2.1-or-later, the same as glibc ([`LICENSE`](../LICENSE)).

The clean-room record, including where it fell short in the early phases and what was
rewritten, is in [`docs/clean-room.md`](clean-room.md) and the README's "Clean-room record".

### What works

Phases 1 to 13 of the plan are implemented: the kernel boundary, strings, locale, math, stdio,
the file system, sockets, name services, processes, signals, threads, time and IPC. Programs
are linked **statically** against Liella's `libc.a` (`cargo xtask so` builds `libc.a`,
`libc.so.6` and `liella-crt1.o` into `target/liella/`). See [`README.md`](../README.md) and
[`docs/interfaces.md`](interfaces.md).

**Tests** (`cargo xtask status` on the release tree, 2026-10-24, AMD Zen 1): 5,020 tests are
specified and 591 of them are still pending (stubs for behaviour not yet implemented). Most of
the pending tests belong to phases 14 and 15 (below).

**Symbols** (`cargo xtask so && cargo xtask symcov` on the release tree, 2026-10-24, AMD Zen 1;
the per-name list is [`docs/spec-symbol-gaps.md`](spec-symbol-gaps.md)): the glibc 2.39 ABI table
(`spec/abi/versions.tsv`) has 4,305 names (4,600 version rows), and 716 of those names are not
defined by any Liella product yet:

| Class | Names | Planned in |
|---|---:|---|
| dynamic linking / `ld.so`, `libthread_db`, `libc_malloc_debug`, placeholder libraries | 113 | Phase 14 |
| compatibility-only versions in libraries Liella ships (`libc.so.6` 128, `libm.so.6` 37, `libresolv.so.2` 11) | 176 | Phase 15 |
| `libnsl.so.1`, which Liella does not replace yet | 127 | Phase 15 |
| legacy tier, default version (`__libc_sa_len`, `bindresvport`) | 2 | Phase 15 |
| `libm`: the complex `_Float128` functions | 18 | Track M milestone 5 |
| `GLIBC_PRIVATE` (internal to glibc's own libraries) | 280 | out of scope |

So "phases 1 to 13 implemented" has one stated exception: the 18 complex `_Float128` names of
`libm` milestone 5. Their `float`, `double`, `long double` and real `_Float128` counterparts, and
the other complex functions, are implemented.

### What does not work yet

- **Dynamic linking (phase 14): not done.** There is no working `ld.so` yet. No dynamically
  linked program has been run against Liella's `libc.so.6`; such programs are linked and
  checked, not executed. `LD_PRELOAD`, `LD_LIBRARY_PATH`, `LD_AUDIT`, `dlopen` and
  `libthread_db` are not available. The phase has a story list
  ([`plan/06-phases/17-phase-14-dynamic-linking.md`](../plan/06-phases/17-phase-14-dynamic-linking.md));
  by the plan's own record, its design (`plan/ph14/design.md`) is proposed with no open
  question ruled yet, and `crates/ld` and `crates/thread-db` are skeletons.
- **Legacy tier and binary compatibility (phase 15): not done.** Running unmodified
  glibc-linked binaries is the project's aim and has not been demonstrated. Not done yet: the
  NIS client library `libnsl.so.1` (§29.2), 176 compatibility-only symbol versions and two
  legacy default symbols (the symbol table above). The binary-compatibility corpus does not
  exist yet
  ([`plan/06-phases/18-phase-15-legacy-tier-and.md`](../plan/06-phases/18-phase-15-legacy-tier-and.md)).
- **`libm` milestone 5**: the 18 complex `_Float128` names above.
- **Rust `std` programs** are not supported yet; Rust programs are `#![no_std]`
  ([`docs/toolchain.md`](toolchain.md) section 8).
- **Security audit**: the library has not had one. A security pass is planned after phase 15
  ([`plan/06-phases/19-security-pass-after-phase-15.md`](../plan/06-phases/19-security-pass-after-phase-15.md)).
- **Platforms**: Linux x86-64 only. Building on Windows is not supported (use WSL or Linux).

### How it was validated

- **Differential tests against glibc.** Liella's behaviour is checked by black-box comparison
  with an installed glibc 2.39: oracle programs run on the host glibc and their results are
  compared with Liella's. The specified tests and their state are counted by
  `cargo xtask status` (above). Every change lands only after the full gate passes in CI. The
  landing gate on the release tree (2026-10-24, Intel Xeon Scalable 1st generation, Linux 6.8)
  ran 11,236 tests with 0 failures and 1,198 ignored, and 114 of 114
  conformance programs.
- **Real programs.** A workload set of real programs (coreutils, gawk, sed, grep, tar, gzip,
  ...) is built statically against Liella, and its output is compared with the same programs
  on glibc ([`validation/README.md`](../validation/README.md)). The workload gate
  (`validation/wl_gate.sh`) fails on deterministic counters (user instructions, page faults,
  system calls), never on wall time. **Preliminary** (2026-10-24, the release tree, AMD Zen 1):
  each of the 30 workloads ran no more user-space instructions as a Liella static build than
  with the host's glibc 2.39; the geometric mean ratio was 0.821. Outputs match glibc's except
  one documented difference (`ls -l` in `en_US.UTF-8`, POSIX punctuation collation, D-4.42).
  This is one host and one counter, not a release benchmark.
- **Fuzzing.** 20 libFuzzer targets cover the parsers of untrusted input (name-service files,
  DNS messages, regex, printf/scanf formats, locale and charmap sources, iconv, glob, wordexp
  and others; [`docs/fuzzing.md`](fuzzing.md)). The latest campaign (2026-10-23, AMD Zen 1)
  ran every target for up to 30 minutes, about 823 million executions in all: 16 targets ran
  the full time with no finding; `regex`, `regex_dfa`, `glob` and `locale` stopped early on
  slow inputs (time-outs), which are open work.
- **Plants (mutation checks).** Changes are checked by planting deliberate faults in the
  changed code and confirming the direct tests catch them, before the change lands. The tree
  does not keep a running total.
- **Kernels and CPUs.** Linux 6.8 on every test host, on the processor classes listed in
  [`CONTRIBUTING.md`](../CONTRIBUTING.md) ("Tested processors"): Intel Xeon Scalable 1st
  generation (AVX-512), AMD Zen 1, Intel Haswell-EP and Broadwell-EP (AVX2), Intel Ivy Bridge
  (AVX without AVX2) and Intel N100.

### Deliberate differences from glibc and compatibility flags

Where Liella deliberately behaves differently from glibc, the difference and the reason for it
(correctness, performance, memory or security) are listed in
[`docs/differences-from-glibc.md`](differences-from-glibc.md), by area (behaviour,
mathematics, character sets).

Behaviour that a user could notice is listed first, in the section
[Deliberate user-facing incompatibilities](differences-from-glibc.md#deliberate-user-facing-incompatibilities).

[`docs/compat-flags.md`](compat-flags.md) registers the differences that a program might
depend on, and how a flag would restore glibc's behaviour (COMPAT-1 to COMPAT-12). Most are
registered designs, not implemented flags; COMPAT-12 (UDP RPC replies from another address) is
implemented as the tunable `liella.compat.rpc_reply_any_source`. COMPAT-3 (the
binding of WEAK exports) is resolved for `libc.so.6` and still registered for `libc.a`.

### Reporting a security issue

Please report privately, not in a public issue or pull request. Use GitHub private
vulnerability reporting on this repository. See [`SECURITY.md`](../SECURITY.md) for what to
include and what to expect.

### Contributing

See [`CONTRIBUTING.md`](../CONTRIBUTING.md), the code map in
[`docs/codemap/README.md`](codemap/README.md), [`AI_POLICY.md`](../AI_POLICY.md) (Liella was
written with Claude Code under the direction of a human maintainer) and
[`CODE_OF_CONDUCT.md`](../CODE_OF_CONDUCT.md). Contributions are accepted under
LGPL-2.1-or-later. Please do not paste glibc source into a security report (`SECURITY.md`).

### History

The project's full development history is kept in a separate historical repository.
References of the form `liella-historic:<path>` in this tree point into it.
