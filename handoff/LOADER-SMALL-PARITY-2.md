# LOADER-SMALL-PARITY-2: the CPU-vendor check costs nothing at static start-up

Branch `task/loader-small-parity-2`: next `d5ddf0e4d` + a merge of `task/loader-small-parity` (e8c174f9e, the parent;
its handoff `handoff/LOADER-SMALL-PARITY.md` still holds for the parity items) + two commits. Head and job results:
the hand-back and `handoff/reports/LOADER-SMALL-PARITY-2.json`. Role mei:~/w/s1; counts on keke (EPYC 7551, the CI
form) in `~/work/LOADER-SMALL-PARITY-2/{next,head}` (git-archive trees, `count.sh`).

## Decision in force: D-27.111 (amends D-27.106's mechanism, not its rule)

- `Features` and `Features::detect` are back to next's form exactly (crates/rt/src/cpu.rs, crates/boundary/src/cpu.rs
  are next's bytes apart from the new cold `niji_rt::cpu::intel`). The 5th FEATURES word is gone.
- `niji_rt::cpu::intel(m)`: one CPUID leaf-0 query, `GenuineIntel` from EBX, EDX, ECX; `#[cold] #[inline(never)]`.
- Loader seam: `Arch::intel(m)` (default false; x86-64 calls the rt function), `Arch::platform(f, intel: fn() -> bool)`
  asks the vendor only when hwcaps has v3 (so a CPU below v3 never asks).
- `search::Ctx::platform` is `PlatformRef`: `Name(&str)` or `Of(&Features, fn() -> bool)`, decided in `expand` only
  when a path has the token, and by `--list-diagnostics`. A plain fn, not `dyn Fn` (self-relocation cost, as
  `CacheRef::Lazy`). The boundary's vendor fn is `ld::state::intel` (no kept answer: a kept answer was untestable, so
  removed; each expansion is one CPUID).
- Why not fold it into the existing leaf-0 query (the parent's way): that is what cost the 15 instructions (compare +
  store + the cached-read path), paid by every static start for a loader-only fact.

## Evidence

- keke counts (`cargo xtask bench --counters-only --niji-only --runs 1 --only cbench_startup`, 3 rounds each):
  startup_instr_c next 2236/2236/2236, 7f12affc4 2236 x3, final code 011e23ac6 2236 x3 (parent: 2251). The other user
  rows move about 20 instructions between runs of next itself (printf 62379-62399); `cargo xtask startup-pair --runs 5`
  next against each: all rows ok (final: printf +4, setloc -1, wctype -5, instr_c +0). Jobs keke
  `loader-small-parity-2-counts` and `-counts-final`.
- `$PLATFORM` probes: not redone (brief: unchanged rule). The tree tests cover both CPU kinds:
  `search_cache::platform_is_haswell_only_for_intel_from_v3` (fixtures) and `ldso_program_options` (the host's real
  `--list-diagnostics`, Intel on mei).
- Plants: `handoff/LOADER-SMALL-PARITY-2-plants.txt` (8).

## Open

- Same as the parent's Open list (RTLD_GLOBAL on the vDSO handle, dlinfo on it, unprobed $PLATFORM CPU classes).

## Next step

Land with the parent (the parent is held and closes when this lands).
