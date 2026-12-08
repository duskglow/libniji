# LOADER-SMALL-PARITY: spin-up items #54, #63, #105, #181

Branch `task/loader-small-parity`, one code commit on next `c0f69df49` (head and job results: the hand-back and
handoff/reports/LOADER-SMALL-PARITY.json). Role keke:~/w/n2 (Zen 1). Decisions D-27.106, D-27.107, D-27.108 (reserved
with `ops reserve`; records in records/decisions/D-27/).

## Per item: probe (reference = installed glibc 2.39, black box), libniji before and after

Probe corpus (scratch, not in the tree): keke/mei/shiki `~/work/LOADER-SMALL-PARITY/probe/` (`run.sh`, `run2.sh`,
`run3.sh` and the C files). Hosts: keke AMD EPYC 7551 (Zen 1, v3), mei Xeon Platinum 8151 (Skylake-SP, v4), shiki
Xeon E5-2697 v3 (Haswell-EP, v3).

| item | reference | libniji before (next c0f69df49) | after |
|---|---|---|---|
| #105(a) `$PLATFORM` (dlopen `$ORIGIN/$PLATFORM/...`, RUNPATH token, `--list-diagnostics`) | `haswell` on mei and shiki (Intel, v4 and v3), `x86_64` on keke (AMD, v3) | `haswell` on keke | `x86_64` on keke; the rule is Intel and v3 or above (D-27.106) |
| #105(b) `dlsym` through the NOLOAD handle of a start-time library needing an object without DT_SONAME | found (all 3 hosts) | NULL | found |
| #181 `dlopen("linux-vdso.so.1", RTLD_NOLOAD)`, plain dlopen, `dlsym`/`dlvsym`, `dlclose` | one handle both ways; `__vdso_*` and `clock_gettime` found in the vDSO; `nosuch` gives `linux-vdso.so.1: undefined symbol: nosuch`; `LINUX_2.6` NULL, no error; `dlvsym` LINUX_2.6 found, LINUX_9.9 `..., version LINUX_9.9`; `dlclose` 0, still loaded; RTLD_DEFAULT does not find `__vdso_clock_gettime` | NULL (`cannot open shared object file` for the plain dlopen) | the 31 probe lines (vdso, nosoname, plat) identical to the reference on keke |
| #54 `ldd -v`: the version block of libc.so.6 | `libc.so.6` lists `ld-linux-x86-64.so.2 (GLIBC_2.2.5)`, `(GLIBC_2.3)`, `(GLIBC_PRIVATE)` | libniji's `libc.so.6` has no DT_NEEDED and no DT_VERNEED (`readelf -d`/`-V`), so no block | no change: already the documented row (D-31.15, docs/differences.d/utilities/ldd-v-on-a-program-linked-with-libniji-s-c-library.md). Printing a block would need libc.so.6 to record needs it does not have |
| #63 `--dynamic-linker=<libniji ld.so>` plus DT_RUNPATH or DT_RPATH to the products | n/a (libniji only) | `libc.so.6: cannot open shared object file`; with LD_LIBRARY_PATH it runs | no change: the soname pin, ruling #7280, done in 5a71e6d0b (differences row and COMPAT-37 registered) |

Further reference findings (keke, `run2.sh`): a path ending in `linux-vdso.so.1` never names the vDSO; `dlinfo(h,
RTLD_DI_LINKMAP)` gives the handle itself (the link map after the program's); `RTLD_GLOBAL` on the vDSO makes
`dlsym(RTLD_DEFAULT, "__vdso_clock_gettime")` find it.

## What changed

- `niji_rt::cpu::Features` has `vendor` (`VENDOR_INTEL` for `GenuineIntel` from leaf 0 EBX, EDX, ECX, which `detect`
  already queried); the boundary's cached copy keeps it. `Arch::platform` (arch.rs) needs `intel()`.
- dlopen.rs: `vdso_handle` (cold) before `load_set` returns `debug::vdso_map()` for the bare name; `close_begin`
  accepts that handle (no-op). dlsym.rs: `vdso_find` (cold) looks up in the vDSO's dynamic symbols from the kernel's
  image, as `vdso_dladdr` reads it.
- dlopen.rs: `adopt_deps` runs after `keep_start_paths` (the loader's construction) and matches `by_given`.
- Tests: `search_cache::platform_is_haswell_only_for_intel_from_v3`, `core_contracts::cpu_vendor_is_read_from_leaf_zero`
  (FakeCpu gains a vendor), `runpath_search::handle_scopes_hold_start_objects_without_soname_and_the_vdso` (new `h:` op).
- Start-up: nothing new runs at start; the vendor costs no extra CPUID (the test still checks at most five queries);
  the vDSO and dependency changes run only when the dlopen loader is built or called.

## Open (not done, recorded in D-27.107)

- `RTLD_GLOBAL` on the vDSO handle does not add it to the global scope (the reference does). It needs the vDSO as a
  loader object, which touches the object tables, readers and exit order; a follow-up if a program needs it.
- `dlinfo` on the vDSO handle says invalid handle (the reference answers RTLD_DI_LINKMAP).
- A DT_NEEDED entry naming `linux-vdso.so.1` in a dlopened library was not probed (no patchelf on the hosts).
- `$PLATFORM` unprobed classes: Intel below v3, AMD at v4, Hygon, Zhaoxin (they take `x86_64`).

## Next step

Land. Do not redo the probes; the scratch corpus above reproduces each row.
