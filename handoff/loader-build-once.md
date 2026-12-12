# LOADER-BUILD-ONCE: handoff

Branch `task/loader-build-once` (base next a9379f1d3). Role keke:~/w/n1. Result: no code change. Every niji-boundary
compile in a products build has its own feature set, so none is a duplicate (brief step 3). The 11-28 premise (#8870,
"about three more times") was already met by PRODUCT-BUILD-BOUNDARY-ONCE (D-27.101: 6 -> 5 compiles). Coordinator
agreed (#11768).

## Measurement (job `loader-build-once-counts-1`, keke, 60 CPUs, `NIJI_SO_CACHE=0`)

Script `~/work/LOADER-BUILD-ONCE/run.sh` on keke. For each profile it removes `target/product`, runs `cargo xtask so`
(clean), appends one comment line to `crates/boundary/src/lib.rs` and runs it again (edit). Each unit compiled is
read from the cargo fingerprints newer than a marker. The per-case unit lists and product sha256 lists are in
`~/work/LOADER-BUILD-ONCE/{units,hashes}-<case>.txt`.

niji-boundary compiles per products build (the same in all four cases):

| target directory | flags | features | needed because |
|---|---|---|---|
| target/product | product flags | export, runtime | libc's exports |
| target/product | product flags | libm | libm's names only (no libc names in libm.a) |
| target/product | product flags | libresolv | libresolv's names only |
| target/product/ld-pie | LD_RUSTFLAGS (pie, 1 CGU) | ld | ld.so's bytes and start-up pages (LAYOUT-LDSO-WINDOW) |
| target/product/ld-pie | LD_RUSTFLAGS (pie, 1 CGU) | ld, ldconfig, localedef | ldconfig and localedef, shared (D-27.101) |

D-27.101 measured why the sets stay apart. The other library crates (niji, niji-abi, niji-kernel, niji-ld,
niji-legacy, niji-math, niji-mem, niji-rt) build once in each directory. Their metadata hash is the same in both
directories, but their rustflags differ (pie, one codegen unit), so their objects differ and are needed.

| case | units compiled | boundary compiles | so/total s | wall s | CPU (user+sys) s | early-cargo ld / ldconfig / localedef s | early-builds-wait s |
|---|---|---|---|---|---|---|---|
| fast clean | 28 | 5 | 490.7 | 657.5 | 1633.9 | 195.4 / 145.1 / 18.4 | 0.0 |
| fast one-file edit | 11 | 5 | 414.3 | 414.5 | 954.9 | 133.3 / 137.5 / 19.7 | 0.0 |
| release clean | 28 | 5 | 774.8 | 774.9 | 1350.6 | 188.6 / 164.9 / 29.7 | 0.0 |
| release one-file edit | 11 | 5 | 728.5 | 728.6 | 1145.3 | 138.7 / 152.4 / 28.2 | 0.0 |

The "wall s" column is the whole `cargo xtask so` command. The 167 s by which fast clean exceeds its so/total were
spent outside the so phases; they were not broken down. In all four cases the loader builds end before the main
thread needs them (early-builds-wait 0.0 s). They cost CPU (about 290-320 s per edit, mostly on one thread) but no
so/total wall time.

## Where a build-time story should aim next

The critical path, from the so/ phases:
- fast edit: cargo-libc 75.6 s, trace-at-build 64.9 s, libc-archive 232.6 s, cargo-libresolv 46.6 s,
  placeholders 54.2 s, cargo-libm 49.0 s, libm 61.6 s.
- release edit: cargo-libc 190.4 s, trace-at-build 57.5 s, libc-archive 324.8 s, cargo-libresolv 120.2 s,
  cargo-libm 170.5 s.

**libc-archive** is the largest phase on both profiles.

## Do not redo

- Merging the ld-pie feature sets, or the libc/libm/libresolv sets (D-27.101 measured both as changing products).
- Running the ld and ldconfig early builds in parallel. They are off the critical path, and cargo's lock on the shared
  target directory serializes them anyway. Splitting the directory would compile the shared crates twice.

## Lesson for measurement scripts

The role is a synced copy, not a git repository. A script that reverts its own edit with `git checkout` fails
there. Keep a copy of the file and restore it instead, or re-sync the role afterwards (done here).

Exact next step: none for this story.
