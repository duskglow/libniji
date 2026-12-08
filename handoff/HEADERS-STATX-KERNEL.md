# HEADERS-STATX-KERNEL: `struct statx` from <sys/stat.h> follows the kernel headers (xfsprogs)

**State (shift 1 end):** branch task/headers-statx-kernel, cut from origin/next c356487b9; no code change yet (this
note only). Role keke:~/w/n2. Probe scripts and outputs: keke:~/work/HEADERS-STATX-KERNEL/ (local copies of the
scripts in the run's scratch dir `.scratch/HEADERS-STATX-KERNEL/`). Team channel: claim #3 posted (files below).

## Premise: confirmed on c356487b9
Probe run p0 (probe.py: compile-only units, exit status only; every ftm-configs.tsv config except time64only):
* kernel 6.8 (host): stock includes `<linux/stat.h>` (and with it linux/types.h, `__u32` etc.) in **gnu and every C++
  config only**; libniji does not. Both include orders with linux/stat.h fail on libniji there (redefinition), pass on
  stock. 98 DIFF, all of that kind.
* kernel 6.12 (Debian linux-libc-dev 6.12.117, `-isystem kern/k612` first): stock has stx_subvol,
  stx_atomic_write_unit_min/max, stx_atomic_write_segments_max, __spare1, __spare3[9], STATX_SUBVOL,
  STATX_WRITE_ATOMIC, STATX_ATTR_WRITE_ATOMIC; Yohane's repro compiles on stock, fails on libniji. 449 DIFF.
* hidden (host 6.8 with linux/stat.h removed, `unshare -r -m` bind mount): stock's own fallback (p1) = members up to
  stx_dev_minor only (no stx_mnt_id, no stx_dio_*), u64 members `unsigned long`, statx_timestamp.tv_sec `long`,
  size 256 align 8, C++ aggregate init takes 42 scalars (=> a u16 spare after stx_mode + 14 u64 spares) and 3 for
  statx_timestamp (tv_sec, tv_nsec, one int spare); no STATX_MNT_ID_UNIQUE; other STATX_* as libniji.
  libniji's fallback today = the 6.8 kernel layout (spec/abi/layouts.tsv rows 676-715).
* gcc 13 detail (not libc text): after `__has_include(<x>)` was false, a later `#include <x>` is silently skipped
  (rc 0). On stock, hidden mode, `sys/stat.h` then `#include <linux/stat.h>` compiles: evidence that stock uses
  `__has_include(<linux/stat.h>)`. libniji gets the same row once it does the same.

## Sweep (item 2), run s0 + kdiff
sweep.py: `gcc -H` include tree (file names and depth only) of every libniji public header (242) in c17, gnu17, gnu,
cxx17, stock vs libniji: stock pulls many kernel headers directly that libniji does not (errno, limits, param,
asm/socket, close_range, falloc, prctl, quota, if_slip, ppp-comp, linux/kernel (sys/sysinfo.h), asm/types
(netatalk/at.h), linux/stat (sys/stat.h, ftw.h)); libniji alone pulls linux/sched/types.h (pthread.h, sched.h, spawn.h,
thread_db.h; cxx17,gnu) - INFORMATIONAL, not this story. kdiff.py (kernel text, followed transitively): between 6.8
and 6.12 only these change public names:
* linux/stat.h (this story);
* linux/prctl.h: +17 PR_PPC_DEXCR_*, PR_PPC_GET/SET_DEXCR, PR_RISCV_* (stock's sys/prctl.h includes it in c17, gnu17,
  gnu, cxx17 - all four sweep configs); libniji's sys/prctl.h writes 165 PR_* itself (`# ifndef` guarded) and includes
  no kernel header. **To fix.**
* asm-generic/socket.h (via asm/socket.h; guard `__ASM_GENERIC_SOCKET_H`): +SO_DEVMEM_LINEAR/DMABUF/DONTNEED,
  SCM_DEVMEM_LINEAR/DMABUF; stock's sys/socket.h (and ~25 network headers through it) includes asm/socket.h in gnu17,
  gnu, cxx17, not strict c17. **To fix.**
* reserved names only (INFORMATIONAL, nothing to do): __BITS_PER_LONG_LONG, __counted_by_le/be, _BIT128.

## Decisions in force (record as an extension of D-X.117; reserve no id, it extends D-X.117's row)
* sys/stat.h: under `__USE_GNU`, `#ifdef __has_include` / `# if __has_include (<linux/stat.h>)` include it (before
  `__NIJI_BEGIN_C`, as sys/rseq.h.in does). The fallback, only `#if defined __USE_GNU && !defined _LINUX_STAT_H`,
  is hand-written stock-shaped (above; spare names `__niji_`-style so no probe row differs). Match stock's fallback
  (CLAUDE.md rule 2, sys/rseq.h precedent), not the fuller 6.8 layout.
* Generator (xtask/src/headers.rs `emit`, line ~743): skip a row also when `owned` contains `"{kind}:{name}"`, so the
  template says `@@owns struct:statx struct:statx_timestamp` (bare `@@owns statx` would drop the function too) and
  `@@owns-macro STATX_MNT_ID_UNIQUE` (stock's fallback lacks it; the kernel header defines it). Keep the other STATX_*
  `#ifndef` macros. Presetting a generator guard is the HEADERS-UAPI-COMPAT precedent if `@@owns` turns out awkward.
* sys/prctl.h: include `<linux/prctl.h>` when `__has_include` finds it (stock: every config; first check stock's
  per-config behaviour and whether stock's sys/prctl.h compiles with linux/prctl.h hidden). sys/socket.h: include
  `<asm/socket.h>` the same way under the condition stock shows (gnu17/gnu/cxx17 yes, c17 no: probe all 45 configs for
  `__ASM_GENERIC_SOCKET_H` to pin __USE_MISC or other). Both keep their own `#ifndef` definitions as the fallback.
* Tests: P8 uapi cells (headers/slices/s07.tsv sys/stat.h: `linux/stat.h`; the slice rows of sys/prctl.h and
  sys/socket.h: linux/prctl.h, asm/socket.h); a header_checks unit that the 6.12-only members/macros come through
  (needs a kernel tree with them: none on hosts; consider a stub UAPI dir in the unit, as uapi.py does) and the
  hidden-kernel fallback shape. Plants for each. Release note docs/release-notes.d/HEADERS-STATX-KERNEL.md.

## Next steps (exact)
1. Write probe2 (generic per-header): for sys/prctl.h and sys/socket.h across all ftm configs: guard macro defined
   (_LINUX_PRCTL_H, __ASM_GENERIC_SOCKET_H), the 6.12-new names, bare include with the kernel header hidden (hidden
   dirs: add linux/ minus prctl.h; an asm/ copy minus socket.h), both orders. Stock vs libniji, k68/k612/hidden.
2. Implement (generator change, three templates), `cargo xtask headers-gen`, sync role, rerun runprobe.sh (all modes,
   label headers-statx-kernel-p2+) and probe2: target 0 DIFF k68 and k612 (C and C++), hidden 0 DIFF for statx.
3. xfsprogs io/stat.c: source at keke:~/work/HEADERS-STATX-KERNEL/fetch/out/xfs/src (xfsprogs 6.13.0-2+deb13u1);
   compile io/stat.c with libniji headers + kern/k612 (needs xfsprogs' configure-generated defs: run its configure or
   a stub platform_defs.h; HAVE_* for statx). Yohane's repro both ways.
4. header_check whole, precheck, gate (`cargo xtask affected --run`), plants via `cargo xtask plants`.
5. D-X.117 extension, release note, report json, hand-back.

Job labels so far (probes, not proof): hsk-fetch (fetch, ok), headers-statx-kernel-p0, -s0, -p1 (all rc 0).
Labels must start `headers-statx-kernel-`.
