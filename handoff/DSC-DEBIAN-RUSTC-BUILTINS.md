# DSC-DEBIAN-RUSTC-BUILTINS: the .dsc builds with Debian's rustc (compiler_builtins with compiler-rt's x86 CPU model)

Branch `task/dsc-debian-rustc-builtins`, code head `631d2ce4c` (handoff commit on top). Role keke:~/w/n1 (Zen 1).
Scratch: keke `~/work/DSC-DEBIAN-RUSTC-BUILTINS/` (scripts, tables), `/dev/shm/claude/DSC-DEBIAN-RUSTC-BUILTINS/`
(cmp/ products, root/out/ logs, .debs and product tars).

## Change (D-X.186)
`xtask/src/so.rs`: `drop_unneeded_builtins_c` takes the toolchain's compiler_builtins C objects (named by the
toolchain's own `libcompiler_builtins-*.rlib`: members that are not `lib.rmeta*` or `*.rcgu.o`) that hold a
start-up/exit section out of libc's processed archive (so libc.a and libc.so.6), libm's staged copy and a new
staged copy of libresolv's archive, when no other member needs them (symbol closure over `nm -P`). A needed one is a
build error naming the member and section. The other C objects stay: rustup's 1.95.0/1.99.1 rlibs carry about 45
(`45c91108d938afe8-*.o`, no start-up code), so pruning every unneeded C object would have changed rustup products.
I measured that before choosing the narrower rule. libresolv's own-code check is unchanged. Tests: 3 in
`so::tests` (`builtins_c_*`, `needed_candidates_*`); plants `handoff/DSC-DEBIAN-RUSTC-BUILTINS-plants.txt`.

## Proof
* Debian's own rustc: trixie on the LAN mirror has `rustc-web`/`cargo-web` 1.96.0+dfsg1-1~deb13u1+b1 (LLVM 22),
  installed as /usr/bin/rustc; its compiler_builtins rlib has 173 compiler-rt C objects, only `x86.c.o` with start-up
  code (`.init_array.90`; `__cpu_model`, `__cpu_features2` B, `__cpu_indicator_init` T), the same shape Yohane reported.
  (sid/experimental/trixie-backports are not on the mirror.)
* One offline (`unshare -n`, uid 1000) trixie buildd root (gcc 14.2.0, binutils 2.44, rustc-web 1.96.0):
  snapshot 1201.3's .dsc fails at so/cargo-libresolv with Yohane's two messages (rc 2); this head's .dsc
  (`niji_2.39+niji20261201.91-1.dsc`, serial 91 only to tell it apart) builds all 9 .debs; each `xtask so` logs
  `x86.c.o left out: it holds .init_array.90` for libc, libm and libresolv.
* Per product (Debian rustc): before, libc.so.6 already had the constructor (`.init_array` 8 bytes, 3 CPU-model
  symbols) and libc.a the `x86.c.o` member (the build stopped later, at libresolv). After: 0 of 42 products in
  either flavour has a CPU-model symbol or `x86.c.o`; the `.init_array` size of every one of the 27 linked ELF products
  equals the rustup build's (libm.so.6 has its own 8 bytes in both).
* Rustup: `cargo xtask so` with `NIJI_PLANTS_BUILD_TAG` fixed, before (e03153daf) and after (631d2ce4c), pin 1.99.1 and
  1.95.0: 1687 of 1688 files byte-identical; the other is `.products-manifest`, whose `head` line is the commit id.
* Gate dsc-debian-rustc-builtins-gate (direct tier, 797 passed); plants dsc-debian-rustc-builtins-plants (7 CAUGHT,
  1 EQUIVALENT: the libresolv call site is a no-op under rustup, proved by the root build).

## Open / not redone
* Not done: comparing Yohane's debs with ours, a new snapshot, and changing the snapshot root's toolchain (all out of scope).
* Next step: none for this story. The next snapshot carries the fix; a snapshot root with rustc-web could be an
  option for the kit (coordinator's call).
