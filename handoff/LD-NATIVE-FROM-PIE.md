# LD-NATIVE-FROM-PIE: handoff

Branch `task/ld-native-from-pie` (base next 2411de3c4). Role mei:~/w/s2. Scratch (chisato):
~/w/.scratch/LD-NATIVE-FROM-PIE/ (measure.sh, patch_main.py: a measurement-only `cargo xtask native-ld <out>` and
`native-ld-prefix <prefix> <out>` hook, never committed; eq.sh, eq2.sh; job copies in mei:~/work/LD-NATIVE-FROM-PIE/).

## What changed (D-27.121)

`NIJI_PREFIX` is link-time data. `niji_ld::search::prefix_record` makes a 256-byte record (trimmed prefix length u16
LE, `<prefix>/etc/ld.so.preload`, NUL, zero pad); `xtask so::prefix_object` assembles it as `__niji_ld_prefix`
(.rodata) and `LdLink` links it into every interpreter. Boundary: `arch::LOADER_PREFIX` (extern, beside the tag),
`ld::prefix()` (refuses a malformed record, status 127); the search takes `Ctx::prefix` and `Prefix::{join,
own_lib, trusted, trusted_dirs, preload_path, is_root}`. `build_native_ld` and `run_ldso_trace` link the ld-pie
archive (running LD_BUILD's cargo command first: a no-op after `cargo xtask so`) with their prefix's record, in
`target/product/ld-native-link` / `ld-prefix-link`; `check_interp_prefix` after every interpreter link. Overlap's
prebuild no longer builds an interpreter. `search::dirs` now lists `<prefix>/<libdir>` (was `<prefix>/lib`).
safe-statics knows `PREFIX_RECORD`, and its static reader (`cargo xtask static`) assembles the default prefix's
record beside the tag object. Coordinator #11859 accepted the equality reading below.

## Measured (mei, role s2, `CARGO_INCREMENTAL=0 NIJI_SO_CACHE=0`, fast profile; CPU = user+sys; one run each)

| row | before (base 2411de3c4, job mbefore) | after (job mafter2) |
|---|---|---|
| clean native interpreter | 72.86 s wall, 97.22 CPU-s | 0.45 s, 0.44 CPU-s |
| one-file edit (crates/core/src/lib.rs comment), native interpreter | 69.56 s, 82.04 CPU-s | 0.46 s, 0.45 CPU-s |
| clean `cargo xtask so` | 229.58 s, 583.81 CPU-s | 238.15 s, 561.83 CPU-s |
| one-file edit `cargo xtask so` | 224.42 s, 555.62 CPU-s | 226.29 s, 557.87 CPU-s |

`so` does the same work plus one 256-byte object: its rows move within one-run noise (CPU -22 / +2 s). The native
build's saving is 82-97 CPU-s and 69-73 s wall per change under the loader's crates; the premise's 1500-1800 CPU-s
was a contended per-unit estimate (INFORMATIONAL in the hand-back).

Start-up cost (job ld-native-from-pie-startcount, RAM copies of base and branch, fast profile, `/bin/true` through
each tree's interpreter with `--library-path` at its products, `perf stat -e instructions:u -r 50`, two rounds):
base 182051 / 182052, branch 182320 / 182320: +268 instructions per dynamic process start (+0.15%). Likely causes
(unmeasured split, no valgrind on mei): `Prefix::of_record` runs at four start-up call sites (entry preload path,
entry Ctx, image cache open, link trusted dirs) and the cache path is joined at run time. Fix-forward: parse once
per process, store the cache path whole in the record as the preload path is. Ruling asked in the hand-back.

## Equality

(a) job ld-native-from-pie-eq3 (on eq's interpreters): two native interpreters of the new path (pass2 root prefix
and `/`), 657144 bytes each, record at file offset 503672 in both: 36 differing bytes inside the 256-byte record,
20 in the `.note.gnu.build-id` descriptor (file offsets 728-747; the linker's hash of the output), 0 elsewhere.
(The products' interpreter is not a pair for it: it is linked with the traced layout, the native one is not, before
and after this change.)
(b) the 7 crates below niji-ld: ld-native and ld-pie rlibs byte-identical (same file names/hashes) on base.

## Jobs (head e9c2aeccc)

precheck GREEN (static, clippy); gate ld-native-from-pie-gate (17 suites, 1384 passed, 0 failed), plants
ld-native-from-pie-plants2 (7 of 7 CAUGHT), start-up ld-native-from-pie-startup2 (`cargo xtask test`, then the
full-profile `so` and `hot_text_products`; PENDING at hand-back). Its first run, ld-native-from-pie-startup, ended
rc 0 with both checks green (hot_text_products 48 passed), but as a `--script` job, so jobrun kept no
tested-content record (a script job's command line names no `w/<role>`: pass the role path to the script).
Evidence jobs (scripts, not judged): mbefore, mafter2 (rows complete; a later extra step failed), eq3, startcount.
SUPERSEDED: mafter (safe-statics red), plants (plants-1: ran on a copy holding the measurement hook; ended),
eq (its strict check counted the build-id), eq2 (a parsing error in the script).

Next (if startup2 is red): read ~/logs/ld-native-from-pie-startup2.log on mei; nothing else is left.

## Open

- report.rs `trusted_dirs` closure returns true (stops after the first directory) for `path.system_dirs`: pre-existing,
  not changed here; INFORMATIONAL.
- `NIJI_LIBDIR` stays compile-time (no second build sets another one).
