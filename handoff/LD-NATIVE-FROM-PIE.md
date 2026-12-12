# LD-NATIVE-FROM-PIE: handoff

Branch `task/ld-native-from-pie` (base next 2411de3c4). Role mei:~/w/s2. Scratch (chisato):
~/w/.scratch/LD-NATIVE-FROM-PIE/ (measure.sh, patch_main.py: a measurement-only `cargo xtask native-ld <out>` and
`native-ld-prefix <prefix> <out>` hook, never committed; job copies in mei:~/work/LD-NATIVE-FROM-PIE/).

## What changed (D-27.121)

`NIJI_PREFIX` is link-time data. `niji_ld::search::prefix_record` makes a 256-byte record (trimmed prefix length u16
LE, `<prefix>/etc/ld.so.preload`, NUL, zero pad); `xtask so::prefix_object` assembles it as `__niji_ld_prefix`
(.rodata) and `LdLink` links it into every interpreter. Boundary: `arch::LOADER_PREFIX` (extern, beside the tag),
`ld::prefix()` (refuses a malformed record, status 127); the search takes `Ctx::prefix` and `Prefix::{join,
own_lib, trusted, trusted_dirs, preload_path, is_root}`. `build_native_ld` and `run_ldso_trace` link the ld-pie
archive (running LD_BUILD's cargo command first: a no-op after `cargo xtask so`) with their prefix's record, in
`target/product/ld-native-link` / `ld-prefix-link`; `check_interp_prefix` after every interpreter link. Overlap's
prebuild no longer builds an interpreter. `search::dirs` now lists `<prefix>/<libdir>` (was `<prefix>/lib`).
safe-statics knows `PREFIX_RECORD`. Coordinator #11859 accepted the equality reading below.

## Measured (mei, role s2, `CARGO_INCREMENTAL=0 NIJI_SO_CACHE=0`, fast profile; CPU = user+sys)

| row | before (base 2411de3c4) | after |
|---|---|---|
| clean `cargo xtask so` | 229.6 s wall, 583.8 CPU-s | 221.4 s, 575.1 CPU-s (run 1, failed later at safe-statics, fixed) |
| clean native interpreter | 72.9 s wall, 97.2 CPU-s | job ld-native-from-pie-mafter2 |
| one-file edit (crates/core/src/lib.rs comment) so | 224.4 s, 555.6 CPU-s | mafter2 |
| one-file edit native interpreter | 69.6 s, 82.0 CPU-s | mafter2 |

Note: the GATE-HALF estimate (1500-1800 unit-s) was contended per-unit wall; the measured CPU of the old native build
is 82-97 CPU-s and 70-73 s wall on an idle-ish 48-CPU host.
Equality (b): the 7 crates below niji-ld: ld-native and ld-pie rlibs byte-identical (same file names/hashes) on base.

## Next (exact)

1. `ssh mei '~/bin/jobwait ld-native-from-pie-mafter2'`; read `~/work/LD-NATIVE-FROM-PIE/m-after.txt`.
2. Equality (a): `cd ~/work/LD-NATIVE-FROM-PIE; cmp -l ld-native-after.so ld-root-after.so` must differ only inside
   the 256-byte record (find it: offset of `<len><prefix>/etc/ld.so.preload\0` in each; readelf -sW for
   `__niji_ld_prefix`). Put the result in this file.
3. Role is clean after mafter2 (it restores main.rs and lib.rs); re-sync anyway, then `cargo xtask precheck`, then
   jobs: `ld-native-from-pie-gate` (affected --run), `ld-native-from-pie-plants` (handoff/LD-NATIVE-FROM-PIE-plants.txt,
   `--dir /mnt/zram/claude/LD-NATIVE-FROM-PIE/plants-2 --timeout 900`; plants-1 was killed at start: the role then
   held the measurement hook), and §9's start-up checks (loader code changed): `ld-native-from-pie-startup`
   (`cargo xtask test`) and `ld-native-from-pie-hottext` (`NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1
   cargo xtask nextest --test hot_text_products`). Gate and start-up jobs share the role: one after another.
4. Report json, precheck with the job labels, handback-check, hand-back (JOBS: gate, plants, startup, hottext,
   mafter2 as counts). SUPERSEDED: ld-native-from-pie-mafter (safe-statics red), ld-native-from-pie-plants (killed).

## Open

- report.rs `trusted_dirs` closure returns true (stops after the first directory) for `path.system_dirs`: pre-existing,
  not changed here; INFORMATIONAL.
- `NIJI_LIBDIR` stays compile-time (no second build sets another one).
