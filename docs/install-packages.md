# Installing the reference packages

libniji has reference Debian packages for Debian 13 (trixie) and Devuan 6 (excalibur), amd64.
They install libniji **beside** the system's C library: glibc (`libc6`, `libc6-dev`) and every
existing program are left as they are, and purging the packages leaves the system as it was.
Replacing `libc6` (libniji as the system's C library) is the separate system flavour at the end of
this page, for Yohane Linux.

## Names before libniji

libniji was called Liella until November 2026. `snapshot-2026-11-17` is the first snapshot under the new name.
Nothing had been released, so the old names have no compatibility aliases: a program, build script or package
that uses an old name needs the new one. The system flavour's Debian package names (`libc6`, `libc-bin`, ...),
`libc.so.6` and the loader's name do not change. The decision is D-X.114 (`records/decisions/D-X/D-X.114.toml`).

| Old | New |
|---|---|
| packages `liella6`, `liella6-dev`, `liella-gcc`, `liella-g++`, `liella-native-abi`, `liella-owner-abi` | `niji6`, `niji6-dev`, `niji-gcc`, `niji-g++`, `niji-native-abi`, `niji-owner-abi` |
| version suffix `+liella` | `+niji` |
| install prefix `/usr/lib/liella` (`liella-crt1.o`, `liella-cc`) | `/usr/lib/niji` (`niji-crt1.o`, `niji-cc`) |
| native interface library `libliella_native.so` (`-lliella_native`) | `libniji.so` (`-lniji`) |
| headers `include/liella/` | `include/niji/` |
| version nodes `LIELLA_NATIVE_1`, `LIELLA_OWNER_1`, `LIELLA_PRIVATE` | `NIJI_NATIVE_1`, `NIJI_OWNER_1`, `NIJI_PRIVATE` |
| macros, constants, compatibility flags and environment variables `LIELLA_*` | `NIJI_*` |
| `__LIELLA__` (still always defined) | `__NIJI__` |
| tunables `liella.*`, run-time names `/dev/shm/liella-nscache-*`, `sem.liella-*`, notes `.note.liella.*` | `niji.*`, `/dev/shm/niji-nscache-*`, `sem.niji-*`, `.note.niji.*` |
| Rust crates `liella`, `liella-*` (modules `liella_*`) | `niji`, `niji-*` (modules `niji_*`) |

The release notes of that snapshot ([docs/RELEASE-NOTES.md](RELEASE-NOTES.md)) carry the same table.

## What they are

| Package | Like Debian's | Contents |
|---|---|---|
| `niji6` | `libc6` | the loader `ld-linux-x86-64.so.2` and the shared libraries (`libc.so.6`, `libm.so.6`, `libmvec.so.1`, `libpthread.so.0`, `libdl.so.2`, `librt.so.1`, `libutil.so.1`, `libanl.so.1`, `libnsl.so.1`, `libc_malloc_debug.so.0`, `libresolv.so.2`, `libBrokenLocale.so.1`) |
| `niji6-dev` | `libc6-dev` | start files (`crt1.o`, `Scrt1.o`, `rcrt1.o`, `gcrt1.o`, `grcrt1.o`, `crti.o`, `crtn.o`, `Mcrt1.o`), `niji-unwinder.o` (coexist only: the program's unwinder offered to libniji, linked by `niji-gcc`), the `libc.so` linker script, `libc_nonshared.a`, the static archives (`libc.a`, `libm.a`, `libmvec.a`, and the empty `libpthread.a`, `libdl.a`, `librt.a`, `libutil.a`, `libanl.a`, `libresolv.a`, `libg.a`, `libmcheck.a`, `libpthread_nonshared.a`, and `libBrokenLocale.a` with the library's override), the `libm.so` linker script (`libm.so.6`, and `libmvec.so.1` only when a program calls a vector variant), the development links `libmvec.so`, `libresolv.so`, `libBrokenLocale.so`, `libanl.so`, `libc_malloc_debug.so`, and the `niji-gcc` / `niji-g++` compiler wrapper |

Everything is inside the sysroot `/usr/lib/niji`, laid out as Debian lays out `/` (merged
`/usr`, multiarch): the libraries in `/usr/lib/niji/usr/lib/x86_64-linux-gnu/`, the loader also
at `/usr/lib/niji/lib64/ld-linux-x86-64.so.2`. The only files outside it are
`/usr/bin/niji-gcc`, `/usr/bin/niji-g++`, their manual page and `/usr/share/doc/niji6*`.
The packages have no maintainer scripts: installing them does not touch `/etc/ld.so.conf`, the
system's loader cache or any other file.

Versions of snapshots are `0.0~snapshotYYYYMMDD.<n>+<commit>` (the commit's date, the serial `<n>` of
the day's snapshot, and the commit's first 12 hex digits), for example
`0.0~snapshot20261120.2+3f2a84520118`. `NIJI_DEB_SERIAL` sets `<n>` (default 1), as for the system
packages below. Two snapshots of one day order by serial, whatever their commits. Earlier snapshots
(`0.0~snapshotYYYYMMDD+<commit>`, no serial) sort below every serial version, so apt upgrades from them.

## Installing

```sh
sudo apt install ./niji6_<version>_amd64.deb ./niji6-dev_<version>_amd64.deb
```

To verify the downloads, run `sha256sum -c SHA256SUMS` in the directory that holds them: GitHub does not
allow `~` in asset names, so the published names use `.` where the Debian version has `~`
(`niji6_0.0.snapshot...` for `0.0~snapshot...`), and `SHA256SUMS` lists the published names.

`niji6-dev` ships libniji's own C headers in the sysroot (`/usr/lib/niji/usr/include`, the
machine-specific ones in its `x86_64-linux-gnu` directory, as Debian lays out `/usr/include`), with
links to the kernel headers of `linux-libc-dev`. `niji-gcc` and `niji-g++` compile against them by
default (`-nostdinc`, then the C++ library's directories for C++, libniji's headers and the
compiler's own directory); `NIJI_SYSTEM_HEADERS=1` compiles with the system's glibc headers
instead (libniji implements the glibc 2.39 ABI they describe). `niji6-dev` depends on `gcc`,
`binutils`, `libc6-dev` and `linux-libc-dev`; `g++` is recommended for `niji-g++`.
Not shipped yet: only `finclude/x86_64-linux-gnu/math-vector-fortran.h`
(`validation/headers_unshipped.tsv`); all C headers (including `aio.h`, `complex.h`, `mqueue.h`,
`proc_service.h`, `tgmath.h` and `thread_db.h`) ship in `niji6-dev` and `libc6-dev`. Build a
package that needs the unshipped Fortran vector header with `NIJI_SYSTEM_HEADERS=1`.

## Building a program against libniji

```sh
niji-gcc -O2 hello.c -o hello          # dynamic: runs on libniji's loader
niji-gcc -O2 -static hello.c -o hello  # static: libniji's libc.a
niji-g++ -O2 prog.cc -o prog           # C++: libstdc++ and the unwinder linked statically
niji-gcc -shared -fPIC plugin.c -o plugin.so
```

A program selects libniji through its program interpreter: `niji-gcc` links with
`--dynamic-linker=/usr/lib/niji/lib64/ld-linux-x86-64.so.2`, libniji's start files and libniji's
`libc.so`, so `readelf -l hello` shows that interpreter and the program never starts on the
system's loader. libniji's loader resolves its own libraries (`libc.so.6`, `libm.so.6`, ...) only in
`/usr/lib/niji/usr/lib/x86_64-linux-gnu`, and its default search for other libraries is that
directory too (its cache would be `/usr/lib/niji/etc/ld.so.cache`; none is installed). A program
that needs a system library (`-lz`, ...) names its directory, for example
`-Wl,-rpath,/usr/lib/x86_64-linux-gnu`; libniji's own libraries still come from the sysroot.
`-static-pie` and `-pg` are not supported by the wrapper. See `man niji-gcc`.

`niji-g++` links libstdc++ and the compiler's unwinder (libgcc_eh) into the program, so it needs no
`libgcc_s.so.1`. A dynamic program built by `niji-gcc` or `niji-g++` also links `niji-unwinder.o`
(in `niji6-dev`), which offers that unwinder to libniji: a thread that calls `pthread_exit` or is
cancelled with C++ destructors, `catch` handlers or `-fexceptions` cleanups on its stack unwinds
with it (destructors run, `catch (abi::__forced_unwind &)` is entered and rethrows, a cancelled
thread joins with `PTHREAD_CANCELED`). A program built by another driver with `-static-libgcc` and
no `libgcc_s.so.1` loaded has no unwinder libniji can find; such a thread ends the process with a
FATAL message naming the cause (D-22.23, D-22.24).

The loader finds a program's `DT_NEEDED` libraries named by soname at start-up with the same
search `ld.so --list` and `dlopen` use (`DT_RPATH`, `LD_LIBRARY_PATH`, `DT_RUNPATH`, the cache,
then the default directories); a library that cannot be found ends the start with
`<program>: error while loading shared libraries: <name>: cannot open shared object file: No such
file or directory`, status 127.

Preloading works as ld.so(8) describes: the objects named in `LD_PRELOAD` (separated by spaces or
colons), then those in the preload file `<prefix>/etc/ld.so.preload` (`/usr/lib/niji/etc/ld.so.preload`
for the coexisting packages, `/etc/ld.so.preload` for the system ones), load after the program and
before its libraries, so their symbols interpose; `fakeroot` works this way. A name without a slash is
searched like a `DT_NEEDED` name. An object that cannot be preloaded prints `ERROR: ld.so: object
'<name>' from LD_PRELOAD cannot be preloaded (<reason>): ignored.` and the program runs. A set-user-ID
or set-group-ID program takes an `LD_PRELOAD` name only without a slash, only from the trusted
directories and only when the library is set-user-ID (spec/behaviour/dynlink-preload.md,
spec/behaviour/dynlink-secure.md).

### Registering exit and fork handlers without libc_nonshared.a (opt-in)

By default a module takes `atexit`, `at_quick_exit` and `pthread_atfork` from `libc_nonshared.a`,
as with glibc, and the result also runs on glibc. Nothing about that default is deprecated. A
module may opt in to registering through `libc.so.6` itself: link it with the link-stub directory
`niji-owner/` of the build products (`target/niji/niji-owner/`) ahead of the products
directory, for example `-L target/niji/niji-owner -L target/niji -lc`. The module then needs
the version `NIJI_OWNER_1` and runs only on libniji; glibc's loader refuses it with
"version `NIJI_OWNER_1' not found". libniji attributes each such registration to the calling
module, and runs or drops its handlers before the module is unmapped by `dlclose`
(decision D-27.29).

Migrating a distribution, step by step: build libniji with `NIJI_NONSHARED_NOTICE=1 cargo xtask so`
(the archive's registration members then make the link editor warn, and mark the linked module),
run programs with `NIJI_LD_REPORT_NONSHARED=1` to have libniji's loader name each loaded module
that still registers through the archive, and relink those modules with `niji-owner/` once
two-way compatibility with glibc is no longer needed for them. Both settings are off by default.

## Building the packages

```sh
tools/deb/build.sh            # from a git tree: exports HEAD, builds, writes target/deb/*.deb
tools/deb/check.sh target/deb # paths, no maintainer scripts, the wrapper's interpreter, static smoke
tools/deb/proof.sh target/deb trixie      # unprivileged chroot (mmdebstrap --mode=unshare)
tools/deb/proof.sh target/deb excalibur   # needs Devuan's keyring (KEYRING=...)
```

`proof.sh` takes the suite from its official mirror (`deb.debian.org`, `deb.devuan.org/merged`);
`MIRROR=<url>` names a mirror of that archive instead. Trust comes from the keyring, not the
transport: apt accepts only an index signed by a key in `KEYRING`, so a plain-HTTP mirror is fine.
The packages' `Maintainer` is `Liella Maintainers <liella@koiren.ai>`; `DEB_MAINTAINER` overrides
it for a rebuild.

`build.sh` builds the release profile with the packages' loader layout (`NIJI_PREFIX=/usr/lib/niji`,
`NIJI_LIBDIR=usr/lib/x86_64-linux-gnu`); it needs `cargo`, `dpkg-deb` and `strip`. The build is
reproducible: building the same commit twice gives byte-identical packages (times from
`SOURCE_DATE_EPOCH`, root:root owners, fixed modes, sorted members). The design is decision
D-X.94 (`records/decisions/D-X/D-X.94.toml`).

## The system flavour (Yohane Linux)

Built from the same tree, `tools/deb/build.sh --flavour system` makes the packages that install libniji as
the system C library of Yohane Linux, under Debian's binary package names (owner ruling R1) with `Source: niji`.
Do not install them on a Debian or Devuan system that keeps glibc: they replace `libc6`.

| Package | Contents |
|---|---|
| `libc6` | the loader `/usr/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2` (`/usr/lib64/ld-linux-x86-64.so.2` links to it; the program interpreter is `/lib64/ld-linux-x86-64.so.2`, reached through base-files' `/lib64 -> usr/lib64`), the shared libraries as in `niji6` (`libmvec.so.1` included), the conffile `/etc/ld.so.conf.d/x86_64-linux-gnu.conf`; activates the `ldconfig` trigger |
| `libc-bin` | `Essential: yes`. Conffiles `/etc/ld.so.conf`, `/etc/ld.so.conf.d/libc.conf`, `/etc/gai.conf`; the template `/usr/share/libc-bin/nsswitch.conf`, which its postinst copies to `/etc/nsswitch.conf` when there is none. `/usr/sbin/ldconfig` (static), `/usr/bin/getconf` (static), `/usr/bin/getent` and `/usr/bin/iconv` (both dynamic, through the system loader) and `/usr/bin/ldd` (static). Also `/usr/bin/locale`, `/usr/bin/localedef`, `/usr/sbin/zic`, `/usr/bin/zdump`, `/usr/bin/tzselect` (a program, not a script) and `/usr/bin/pldd`, and the link `/usr/bin/ld.so` to the loader (`ld.so --help`; the coexist flavour has it as `/usr/lib/niji/usr/bin/ld.so`). Handles the `ldconfig` trigger by running `ldconfig`; purging removes `/etc/ld.so.cache` |
| `libc6-dev` | `Provides: libc-dev (= <version>)`; `Depends` also on `linux-libc-dev`, `libcrypt-dev` and `rpcsvc-proto` (kernel headers, `<crypt.h>`, `rpcgen`), as builds expect of `libc6-dev`. Start files (as in `niji6-dev`, `crti.o` and `crtn.o` included), the `libc.so` script, `libc_nonshared.a`, the static archives (with `libmvec.a`, `libBrokenLocale.a` and the empty `libg.a`, `libmcheck.a`, `libpthread_nonshared.a`), `libm.so`, `libmvec.so`, `libresolv.so`, the development links `libanl.so`, `libBrokenLocale.so`, `libc_malloc_debug.so` (`libnss_compat.so`, `libnss_hesiod.so` wait for their libraries). libniji's own C headers ([plan/headers.md](../plan/headers.md) slice 20) in `/usr/include`, the machine-specific ones (`fpu_control.h`, `ieee754.h`, `gnu/`, `sys/`) in `/usr/include/x86_64-linux-gnu`, at the paths Debian's `libc6-dev` uses, so replacing one with the other leaves no stray header. The same rows give `niji6-dev` its headers under the sysroot |
| `libc-dev-bin` | `/usr/bin/gencat` (dynamic, through the system loader): message-catalog sources to the catalogs `catopen` reads, byte-identical to the reference's output for the same source (UTIL-14) |
| `locales` | The locale sources under `/usr/share/i18n/locales` (355 locales and the `C` source for `C.UTF-8`), the `SUPPORTED` list, the character maps under `/usr/share/i18n/charmaps`, and the `locale-gen`, `update-locale` and `validlocale` links to `localedef`, so `localedef` and `locale-gen` compile locales on a system with only libniji's packages (`Priority: standard`) |
| `libc-l10n` | a placeholder (documentation only): no message translations are built yet (`Priority: standard`, `Multi-Arch: foreign`) |
| `libc6-dbg` | `Section: debug`, `Depends: libc6 (= version)`, `Provides: libc-dbg, libc6-dbgsym`. Optional: it is needed only for debugging. The detached debugging information of the objects of `libc6` and the programs of `libc-bin` and `libc-dev-bin`, as `/usr/lib/debug/.build-id/xx/yyyy.debug` named by each file's GNU build-id: with it installed, every object resolves by its build-id, and full debug information (source files and lines) for some objects is pending SYS-DBG-DWARF; until then it covers every `libc-bin` program except `/usr/bin/iconv`, and `libc-dev-bin`'s `/usr/bin/gencat`. The packaged objects stay stripped |

Versions are `<abi>+niji<YYYYMMDD>.<n>-<rev>` (owner ruling R2), for example `2.39+niji20261114.1-1`:
no epoch, so they sort above glibc 2.39 and below 2.40, and a binary that needs a later ABI is not
installed against them. `NIJI_DEB_SERIAL` sets `<n>` and `NIJI_DEB_REVISION` sets `<rev>` (default 1).

```sh
tools/deb/build.sh --flavour system          # prefix /, writes target/deb-system/*.deb
tools/deb/check-system.sh target/deb-system   # names, fields, layout, conffiles, triggers, prefix, link
tools/deb/root-system.sh target/deb-system    # dpkg --root into an empty root (unshare -r); dynamic hello,
                                              # threads, except, iostream run inside
tools/deb/swap-system.sh target/deb-system trixie  # libc6 + libc-bin swapped into a trixie root; the
                                              # distribution's ls, sort, grep, sed, awk, bash, perl, python3,
                                              # find, fakeroot compared with a stock root (MIRROR, KEYRING)
tools/deb/lint.sh target/deb-system excalibur # lintian in an unprivileged chroot (MIRROR, KEYRING)
```

The products are built with `NIJI_PREFIX=/` and `NIJI_LIBDIR=usr/lib/x86_64-linux-gnu`: libniji's
own sonames resolve to `/usr/lib/x86_64-linux-gnu`, the cache is `/etc/ld.so.cache`, and the default
directories are the system ones. The design is decision D-X.106 (`records/decisions/D-X/D-X.106.toml`).

### The source package

`tools/deb/source.sh` makes libniji's Debian source package for a commit: `niji_<version>.dsc`, the orig tarball
`niji_<upstream>.orig.tar.xz` (the exported tree without `debian/`) and `niji_<version>.debian.tar.xz`, source
format `3.0 (quilt)`, unsigned. `<version>` is the system flavour's (`2.39+niji<YYYYMMDD>.<n>-<rev>`, the same
`NIJI_DEB_SERIAL` and `NIJI_DEB_REVISION`), and the changelog entry it writes names the commit and has the
commit's time as its date. The same commit gives the same three files (the orig tarball's names are sorted, every
time is the commit's, the owners are 0 and the modes are normalised). Like `build.sh`, it exports `HEAD` from a git
tree, or packages a copy without `.git` when you set `NIJI_DEB_COMMIT` and `SOURCE_DATE_EPOCH`.

```sh
tools/deb/source.sh                   # writes target/deb-source/niji_*.dsc and its two tarballs
dpkg-source -x niji_<version>.dsc     # then, offline, in a build root with the Build-Depends:
cd niji-<upstream> && dpkg-buildpackage -us -uc -b   # the nine packages, in ..
```

`debian/rules` runs `tools/deb/build.sh` twice: once for the system flavour (seven packages) and once for
the coexisting flavour (`niji6`, `niji6-dev`). What each package ships still comes only from `tools/deb/`.
The build needs no network, because the workspace has no crates.io dependencies. `Build-Depends` names
`cargo (>= 1.95.0)` and `rustc (>= 1.95.0)`, the workspace's `rust-version`: the oldest release that
builds the tree. The gate tests with the toolchain pinned in `rust-toolchain.toml` (1.99.1), so that is
the compiler of record. It also names `gdb`, which the build uses to trace start-up and lay out the
library; `locales`, whose en_US source and UTF-8 charmap that trace compiles with the build root's
`localedef`; and `python3`, which runs the packaging scripts. Build-essential covers everything else.
Rust 1.85 cannot build the tree. `tools/deb/manifest.py lint` keeps `Build-Depends` at `rust-version`,
and `cargo xtask precheck` builds the tree with that release. The start-up data list is declared by rule.
Its proof traces page faults with `perf`, which a build root cannot run, so `debian/rules` skips that
trace (`NIJI_STARTUP_DATA_TRACE=skip`). The gate still runs it. The two RELRO layout ratchets
(D-X.1002) count what the pinned rustc lays out, and another supported rustc counts differently, so
`tools/deb/build.sh` (run by `debian/rules` and by the snapshot) sets `NIJI_LAYOUT_RATCHETS=report`
unless the caller set it (`enforce` enforces): a finding is printed as a line starting
`so: WARNING: layout ratchet not enforced` and the build goes on. The gate and CI still enforce them.

What a Debian binary can expect of these packages (see the [release notes](RELEASE-NOTES.md) for the
per-snapshot history through `snapshot-2027-01-01.1`):

- `libm.so.6` and `libc.so.6` export all public `@GLIBC_2.x` compatibility versions that binaries built against older C
  libraries bind (including `fmod`, `exp`, `exp10`, `pow`, `hypot`, `log`, `log2`, `totalorder*`, `matherr`,
  `_LIB_VERSION`, `pthread_sigmask`, `nftw`, `regexec`, `posix_spawn`, `timer_*`, `lio_listio`, `sched_*affinity`,
  `_res`, and legacy SunRPC/XDR stubs), leaving zero missing public compat rows.
- A program or library that asks for an executable stack (linked with `-z execstack`, or by GCC for a nested
  function taken by address) is refused (COMPAT-19). A package that needs one lists the object's resolved path,
  one per line, in `/usr/lib/niji/execstack.d/<package>.conf`; an administrator's file of the same name in
  `/etc/niji/execstack.d/` replaces it (an empty one masks it). Files and directories must be owned by root and not
  writable by group or others; a set-user-ID or set-group-ID program ignores the list; `LD_DEBUG=execstack` logs
  each acceptance. `GLIBC_TUNABLES=niji.compat.execstack=1` accepts every such object for one process.
- `libc6` ships `libresolv.so.2` (and `libc6-dev` `libresolv.so`), so programs that need it (`libkrb5` and its
  users) load. `libresolv.a` is an empty archive: the functions are in `libc.a`, so a static `-lresolv` link works.
- `getaddrinfo` returns `EAI_AGAIN` ("Temporary failure in name resolution") when no nameserver can be reached.
- `libc-bin` ships libniji's own `iconv` utility alongside `libc6`'s character maps under `/usr/share/i18n/charmaps`
  (covering UTF-8/UTF-7/UTF-16/UTF-32, ISO-8859-1..16, CP1250..1257, IBM code pages, KOI8-R/U, EUC-JP, ISO-2022-JP,
  built-in `SHIFT_JIS`/`SJIS`/`MS_KANJI` plus CP932, BIG5, EUC-KR/CP949, GBK/GB18030 and over 1,000 `iconv -l`
  aliases; `SHIFT_JIS` works without an external charmap and matches all 30,770 lines of the glibc 2.39
  `iconv_codespace` suite).
