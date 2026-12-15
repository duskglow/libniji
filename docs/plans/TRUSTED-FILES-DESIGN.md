# TRUSTED-FILES-DESIGN: every file libniji trusts, and how each is checked before use

Planning report (no code change; story TRUSTED-FILES-DESIGN, owe #347). The owner asked (12-09) for hardening of
the files libniji reads and acts on by itself: "common sense, first principles, as long as updates still work",
mostly free and drop-in. A file that fails is ignored, the process keeps running correctly, and the event is reported
through syslog (`/dev/log`) at high severity, once per file version, never blocking the program; privileged
processes only log. The standing rule is thread_common's "FILE TRUST BOUNDARIES". The decision row proposed for the
owner is in section 7 (D-X.253).

**Recommendation in one paragraph.** Build one primitive, and route every reader through it: open, one `fstat`, a
verdict from a pure policy function, then map. The verdict is: a regular file; owner root, the process's real user
(not in a secure process), or the owner of libniji's own loader; not writable by group or others; and the kind's
size and magic. A file that fails is ignored and reported, never trusted. That covers the threat (a party less
privileged than the file's writer choosing its contents) from first principles, with no path walk and no new file
format. The cost is zero system calls where a reader already calls `fstat` (the locale files, the zone file, the
execstack allowlist). Where it does not (the loader's cache and preload file), the `fstat` replaces the `lseek` the
reader calls today: +720 kernel instructions per dynamic start (kernel 6.8; 0.12% of the kernel side of a
`/usr/bin/true` start). Add one cheap guard against a swapped or stale cache: a cache entry whose object's
`DT_SONAME` does not match the name looked up is skipped. On this build host it matches 976 of 977 entries; the
remaining one has no `DT_SONAME`, so it passes. fs-verity goes on the writer side only: our ldconfig, localedef and
locale-gen turn it on before the rename when the file system offers it, so a reader pays nothing. mseal and PKU are
not part of this feature (section 4). Eight small stories, TF-1 to TF-8, in section 6.

## 1. Method and evidence

* Inventory from the code at 4e12df252 (next): every fixed system path in `crates/` and `csys/`, followed to the
  site that opens it, then to how the bytes are held (mapped or copied) and checked.
* Black-box facts and costs from the build host (Ubuntu 24.04, kernel 6.8, ext4 root). The probes are in
  `handoff/TRUSTED-FILES-DESIGN/probe/`: `run.sh` (file facts, and per-call costs with `perf stat -e
  instructions:u,instructions:k`, 100,000 calls per variant), `soname.sh` (each cache key against its object's
  `DT_SONAME`), `verity.py` (whether an unprivileged writer can turn on fs-verity). Kernel interfaces are taken
  from their documentation: statx(2), ioctl_fsverity / `Documentation/filesystems/fsverity.rst`, mseal(2),
  pkeys(7), acl(5), syslog(3), RFC 3164.

Per-call cost, kernel instructions (loop overhead, 7 per call, subtracted):

| call on an open descriptor | kernel instructions | note |
|---|---|---|
| `lseek(fd, 0, SEEK_END)` (today's cache and preload readers) | 464 | |
| `fstat(fd)` | 1,184 | +720 over `lseek`; gives type, owner, mode, size, identity |
| `statx(fd, "", AT_EMPTY_PATH, STATX_BASIC_STATS)` | 3,280 | the only call that also shows `STATX_ATTR_VERITY` |
| `ioctl(FS_IOC_MEASURE_VERITY)` on a file without verity | 515 | fails `ENODATA`/`EOPNOTSUPP` |
| `mmap` + `munmap`, 61 KB `ld.so.cache` | 10,111 | for scale |
| `mseal` | n/a | `ENOSYS` on 6.8 (1000 of 1000 calls); the call exists from Linux 6.10 |

A whole start of `/usr/bin/true` under the reference: 135,428 user and 596,296 kernel instructions (median of 9).

Installed facts: `/etc/ld.so.cache` 61,455 bytes, `/usr/lib/locale/locale-archive` 3,055,776 bytes, `C.utf8/LC_CTYPE`
360,460, `locale.alias` 2,996, `/etc/localtime` 114: all root, mode 644, regular, on ext4. No `/etc/ld.so.preload`,
no execstack directories. The kernel offers ext4 verity, but the root file system was made without the feature:
`FS_IOC_ENABLE_VERITY` by the file's owner fails `EOPNOTSUPP`. A default Ubuntu install therefore has no fs-verity,
and no design can depend on it.

## 2. Inventory: what libniji reads and acts on without the program naming the file

"Code" means the file chooses what code runs, "misbind" means it chooses which object or data a name resolves to,
"data" means it changes results only. "Today" is the check the reader makes now.

| # | file | reader (open site) | held as | writer, as installed | what a hostile copy could do | today |
|---|---|---|---|---|---|---|
| F1 | `<prefix>/etc/ld.so.preload` | loader, every dynamic start, secure ones included (`boundary/src/ld/entry.rs`, `open_whole`) | mapped | root, by hand or packages | **code**: an object loaded into every process | open+`lseek`+map; no type, owner or mode check |
| F2 | `<prefix>/etc/ld.so.cache` | loader at start and `dlopen` (`image.rs` `read_cache`, `open_whole`); parser `ld/src/cache.rs` | mapped, kept | our ldconfig (temp, fsync, rename; `ldconfig/sysfs.rs` `replace_file`) | **misbind**: any name to any object, in any directory, for secure programs too (threat model rule 5) | bounds-checked parse, inconsistent = no cache; no `fstat`, no owner or mode check |
| F3 | execstack allowlist `/etc/niji/execstack.d/*.conf`, `/usr/lib/niji/execstack.d/*.conf` | loader, only on the executable-stack branch, never in a secure process (`ld/exec_list.rs`, `boundary/src/ld/exec_stack.rs`) | read | root, admin and vendor | **code policy**: an object allowed an executable stack | owner root and no group/other write on fragment, object and directories; ignored silently |
| F4 | `/usr/lib/locale/locale-archive` | `setlocale`/`newlocale` (`boundary/src/locale.rs` `Glue::map`; parser `core/src/locale/archive.rs`) | mapped, never unmapped (D-7.7) | our localedef/locale-gen (same `replace_file`) | data: wrong classification, collation, formats; a parser defect would be a crash | `fstat` (size, identity); bounds-checked parse; no owner or mode check |
| F5 | `/usr/lib/locale/<name>/LC_*`, `C.utf8` | as F4 | mapped | as F4 | as F4 | as F4 |
| F6 | `$LOCPATH/<name>/LC_*` | as F4; `LOCPATH` cleared in a secure process | mapped | the user | data, the user's own | as F4 |
| F7 | `/usr/share/locale/locale.alias` | locale name resolution (`Glue::read_prefix`) | read, bounded | root | data: one locale name for another (names stay under the name rules, D-7.7) | open+read; parse bounded |
| F8 | `/etc/localtime`, `$TZDIR`/zoneinfo files | `tzset` (`core/src/time.rs` `read_zone`) | copied, `FILE_LIMIT` | root (zic writes temp+rename) | data: wrong local time | `fstat`: regular, size cap; parse bounded |
| F9 | `/usr/share/i18n/charmaps/*` | charmap lookups (D-6.8, `legacy/src/global_locale.rs`) | parsed once | root | data | parse bounded |
| F10 | `/etc/nsswitch.conf`, `hosts`, `passwd`, `group`, `services`, `resolv.conf`, `gai.conf`, `host.conf`, ... | name services (`legacy/src/nss.rs`, `nss_files.rs`, `core/src/names/`) | read | root | `nsswitch.conf` picks modules, but only `libnss_<service>.so.2` from the trusted directories (threat model rule 7); the rest is data | parsers bounded; a security-pass boundary of its own |
| F11 | name-service cache region `/dev/shm/niji-nscache-<euid>` | `legacy/src/nscache.rs` | mapped shared | the same user | data for the same user | created `O_EXCL\|O_NOFOLLOW` 0600; owner, mode, size, boot ID, account stamp, checksums (validation T12/T13); private table in secure processes |
| F12 | the loader symbol cache (not built; `docs/plans/LOADER-SYMBOL-CACHE.md` O4) | loader | (mapped) | (a root tool) | **misbind** | design constraint only (section 6, TF-8) |

Read but out of scope: files the program names (`fopen`, `dlopen` paths, `catopen`, `bindtextdomain` catalogs,
`setmntent`), the objects themselves (ELF objects are checked by the loader's own rules 4 and 10), `ld.so.conf`
(read only by ldconfig, a root tool), and `/proc` and `/sys` (the kernel's). **The gconv modules list is not read:**
iconv is built in (D-6.4), so the premise's fourth file is not in libniji.

## 3. The threat, from first principles

Root cannot be protected from itself, so the question for each file is narrow: **can a party less privileged than
the intended writer choose the bytes libniji acts on?** A party can choose a file's bytes only if it owns the file
or the file's mode lets it write. Both facts sit in the inode that was opened, and one `fstat` on the open descriptor
reads them, with no race against a rename. The path does not need walking. A party that controls a directory on the
path can only substitute a file it owns, which the owner check catches, or one owned by someone else whose contents
it cannot choose. Such a file is the same as corruption, and the bounds-checked parsers already have to handle
corruption. Two corners close this argument:

* **ACLs.** With an access ACL the group mode bits show the ACL mask (acl(5)), so any named user or group with write
  permission makes `mode & 0o020` non-zero. One test, `mode & 0o022 == 0`, covers ACL grants.
* **Hard links.** A hard link to a root-owned file is still root's file. Its bytes stay root's choice.

**Who counts as trusted.** Root (UID 0). Also the owner of libniji's own loader file: whoever can replace the loader
already runs code in every process, so trusting their files adds nothing. This rule keeps a co-install under a user's
prefix working for every user who runs it. In a process that is not secure, the real user is also trusted, because a
user's own files can only hurt that user (`LOCPATH`, `TZ=:file`, a private prefix). In a secure process (`AT_SECURE`),
only root and the loader's owner count. That is the "privileged processes stricter" rule.
The loader's owner is looked up only when a file's owner is neither root nor the real user, so the common path pays
nothing for it.

**What the checks do not cover, by design.** (a) Root, or a root tool, that writes a trusted file in place: the
mapped bytes change under a running reader, and a truncation raises `SIGBUS` on the next touch of a lost page. Our
writers never do this; they write a temporary file and rename it over, so running processes keep the old inode. fs-verity, where
available, makes the file immutable (section 4). Open question Q2: do the distribution tools that also write these
files (the reference's `localedef --add-to-archive`, `ldconfig`) replace or rewrite in place? That is a black-box
inode probe in a user namespace. (b) A same-user truncation of the name-service cache region (documented in F11; the
same user can already `ptrace`).

## 4. Options per mechanism, with cost

**Plain checks (adopted).** Type, owner, mode and size come from the one `fstat`. Magic and bounds checks are in
every parser today, and stay. The cost per reader:

| reader | system calls today | with the check | added cost |
|---|---|---|---|
| F1 preload (present) / absent | openat+lseek+mmap+close / one failing openat | openat+**fstat**+mmap+close / unchanged | +720 kernel instr. when present; 0 when absent |
| F2 cache | openat+lseek+mmap+close | openat+**fstat**+mmap+close | +720 kernel instr. per dynamic start and per first `dlopen` cache use |
| F3 allowlist | already `fstat`s each file and directory | unchanged | 0 |
| F4-F6 locale files | openat+fstat+mmap+close | unchanged | a few user instructions |
| F8 zone | openat+fstat+read+close | unchanged | a few user instructions |
| F7, F9, F10 | open+read | no change proposed (data only, bounded parsers; an `fstat` would cost +1,184 for no new protection of code or binding) | 0 |

The +720 is 0.12% of the kernel side of a `true` start (596,296) and 0.10% of the whole process. User instructions
are unchanged to within the few compares. TF-3 must measure it on the start-up rows before and after (owner rule:
no real workload slower). The ratchet case for accepting it is the binding guard: the cache decides which code a
name loads. If the owner rules that the start rows must stay flat, the fallback is to check F2 only in secure
processes (where `fstat`'s 720 is paid) and accept a "plain" process's own cache as-is. That is weaker, and I do not
recommend it.

**Binding guard for F2 (adopted, cheap).** Even a root-owned, well-formed cache can be stale or swapped (copied from
another machine, left over after packages moved). The loader already parses each object's dynamic section. On a
cache hit, it compares the object's `DT_SONAME` with the name looked up: equal, or the name followed by `.` and more
(the development link `libz.so` -> `libz.so.1`), or no `DT_SONAME` at all. Anything else means the entry is skipped,
the search goes on, and the event is reported. On the build host's 977 entries: 880 equal, 96 development links,
1 without `DT_SONAME`, 0 others. The cost is one string compare per object found through the cache. A cache built
by our ldconfig satisfies the rule by construction.

**fs-verity (writer side only).** Once enabled, the file cannot be opened for writing and every page is checked
against the Merkle tree on read. That gives exactly the immutability a mapped `&[u8]` needs. Turning it on costs
nothing at read time. Checking it at read time is not free: `statx` (3,280, so +2,096 over `fstat`) or a further
ioctl (515). It also proves nothing against replacement unless the expected digest comes from somewhere trusted
(signatures and a kernel keyring: a policy, not drop-in). Two caveats: on a verity file a corrupted block becomes
`EIO`, which arrives as `SIGBUS` through a mapping, where today it would be garbage that the parser rejects; and
most installs cannot turn verity on (section 1). So the writers (`replace_file`, shared by ldconfig, localedef and
locale-gen) enable it on the temporary file before the rename, when the file system accepts it, and ignore
`EOPNOTSUPP`/`ENOTTY`. Readers stay as they are. Updates keep working: the new file is complete, sealed, then renamed.

**mseal (not adopted here).** mseal stops code in the process from unmapping, remapping or `mprotect`ing a mapping.
That is exploit hardening against an attacker who already runs inside the process; it is not about the file. The
premise's "new processes see a renamed new file, and running ones keep the old mapping" holds without it: it comes
from rename plus a private mapping. Missing before Linux 6.10 (`ENOSYS` here). A sealed mapping can never be
unmapped, so it fits only mappings kept for life (F4/F5 per D-7.7, F2 after a successful parse). It would be a
separate, optional exploit-hardening story, measured on a 6.10+ host.

**mseal, as adopted (D-X.286; threat model G2).** Sealed: the locale archive and locale category files the trust
verdict accepted, once the locale reader records the mapping for the rest of the process (`global_locale`
`Mapper::kept`, at the two places a new mapping is recorded). A view that fails its parse stays recorded and mapped
too (so the same version is not mapped again), so sealing it unmaps nothing libniji would. Not sealed, because libniji
unmaps them: the loader's `/etc/ld.so.cache` and `/etc/ld.so.preload` views (unmapped when start-up ends, `link.rs`
`finish`), each `dlopen`'s cache view (`dlopen.rs` `Env`, unmapped in `Drop`), a just-made locale mapping that could
not be recorded or that repeats the bytes already in use (unmapped at once, `Mapper::unmap`), and every view a reader
`discard`s. Also not sealed: the alias table and charmaps (mapped as they are, not judged). The first seal reads the
kernel version from the vDSO's `Linux` ELF note (memory only, no system call, so no filter sees it); below 6.10, or
without a vDSO or the note, sealing is off for the process and nothing is asked, called or reported (a backported
`mseal` stays unused, the safe side). From 6.10, before every `mseal` the shared seccomp check runs
(`niji::system::seccomp_filtered`, as aio uses it) and a filter turns sealing off; only the off answer is kept, since a
filter can be installed after a seal: a filter that does not list `mseal` (systemd's `@system-service` under
`SystemCallFilter=`, a browser-style sandbox the program installs itself) kills the process at the call. `ENOSYS`
(silent) and `EPERM` also turn it off. A filter or an `EPERM` is reported once per process through the trust report
(`niji::trust_report::report_not_sealed`: `not sealed FILE (REASON)`; under a filter only the `LD_DEBUG=trust` line, as
for every trust report). Cost below 6.10: one read of the vDSO's headers and notes, made by the first `setlocale`
that loads a file, never at start-up. From 6.10: the seccomp check and one `mseal` per newly mapped locale file. A
`fork` child inherits the sealed mappings and the off switch; `execve` replaces the address space (mseal(2)). Not
probed on a 6.10+ kernel: no lab build host runs one (the tests' sealed halves skip there with their reason).
**PKU (not adopted).** Protection keys restrict which threads may read or write pages. These mappings are already
read-only, and their contents are not secret, so a key protects nothing here. Keys are also scarce (15) and the
program allocates from the same set (pkeys(7)).

**Copying instead of mapping (not adopted).** A copy makes a later in-place change harmless, but it reads the whole
file (61 KB per start for F2, 3 MB for F4) where a mapping touches a few pages. The threat it covers is (a) in
section 3: root writing in place.

## 5. The detection path

One verdict type, three outcomes: **use**, **absent** (no file, which is normal and never reported), **ignored(reason)**.
Ignored means the reader goes on exactly as if the file were absent, which is already its tested fallback:

| file | where the reader takes "ignored" | what the program sees |
|---|---|---|
| F1 | `entry.rs`, the preload file read: `file = &[]` | no preloads from the file (the environment's still apply) |
| F2 | `read_cache` returns `None` (today's "inconsistent" path); a binding-guard miss skips one entry in the search | default directories, as with no cache |
| F3 | `exec_stack.rs` `open_dir`/`scan` already return false | the object is refused, as today: ignoring a permission-granting file denies |
| F4/F5 | `Glue::map` returns an error, taking the locale loader's existing "not installed" path | what an absent archive or file gives today (TF-5 states it and tests it) |
| F6 | as F4 (the real user is trusted, so only mode or type failures apply) | as F4 |
| F8 | `read_open` returns `(None, id)` | what an unreadable zone file gives today (TF-6 states it and tests it) |

**The report.** It is one RFC 3164 datagram to `/dev/log`: `<PRI>niji-trust[PID]: ignored FILE (REASON) for PROGRAM`.
FILE and PROGRAM are capped, and the text holds no file contents. The datagram is sent with `MSG_DONTWAIT |
MSG_NOSIGNAL` from a private socket (`SOCK_DGRAM|SOCK_CLOEXEC`), with no `connect`, no retry and no wait: if the
logger is full or absent, the record is dropped. It never touches the program's `openlog` state or descriptors. The
loader sends it with its own raw calls (libc is not up yet), and libc through the same small function; it does not
go through `core::log`'s 'wait up to `WAIT_NS`' delivery. It is skipped when a seccomp filter is active (the
`Seccomp:` line of `/proc/thread-self/status`, the primitive D-11.11 already uses), because a filter that kills on
`socket` would turn a report into a crash. The proposed priority is `LOG_AUTHPRIV | LOG_CRIT`: security events go to
the restricted log, at high severity. That choice needs the owner's ruling (section 8). An `LD_DEBUG` category
`trust` also prints the line on standard error, in processes that are not secure only.

**Rate limit, once per file version.** A version is the identity `(dev, ino, size, mtime, ctime)` the `fstat`
already gave.

* In-process: one bit per kind and identity, so a process reports a file once.
* Across processes, unprivileged ones only: before sending, create the marker `/dev/shm/niji-trust-<euid>-<kind>-<hash of identity>`
  with `O_CREAT|O_EXCL|O_NOFOLLOW|O_CLOEXEC`, 0600, and no content. `EEXIST` with a marker of this euid, mode 0600,
  means the file was reported already. A marker of another owner (a squat) is no reason to stay silent: report.
  tmpfs clears the markers at boot, and a new file version has a new name.
* Privileged (secure) processes write nothing: they log once per process, and the logger's own rate limit bounds
  the rest. That is the "privileged processes only log" rule.

Every path above runs only after a file has failed, so the common path pays nothing for the reporting.

## 6. Build plan

Each story has a brief in `handoff/TRUSTED-FILES-DESIGN/<BRIEF-ID>.md` (the id after the TF number). Each is small, lands on its own, and proves itself with a corrupted-file test per file, plants, and counts
on the start-up rows. Order: TF-1 and TF-2 first; TF-3 to TF-7 in any order after them.

1. **TF-1 TRUST-VERDICT** (S). A pure policy in a crate that makes no system calls (next to `ld/src/exec_list.rs`,
   whose `trusted` it absorbs): `verdict(facts, who) -> Use | Ignored(Reason)`. `facts` is type, owner, mode,
   size and identity; `who` is secure or not, real UID, and a lazy loader-owner query. Plus one boundary
   helper, `open_trusted(kind, path) -> Absent | Ignored(reason, id) | Mapped(view, id)` (openat, fstat, verdict,
   map). This is the only way a reader in the loader or locale code gets a view of a system file; an `xtask static`
   check forbids `open_whole` or `Mapper::map` on a constant path outside it. Proof: a unit table over owner, mode
   and type, ACL-mask mode included; plants on each clause. Cost: none (nothing switched yet).
2. **TF-2 TRUST-REPORT** (S). The sender, the markers and the seccomp skip of section 5, plus a `selftest`-only hook
   that redirects the socket path. Proof: 20 processes reading one bad file give exactly one record; a new version
   gives one more; a marker squatted by another user does not silence the report; under a seccomp filter that kills on
   `socket`, the program exits 0 and sends no record; a secure (set-group-ID, as `tests/secure_env.rs` builds it)
   program leaves no marker. Cost: none on the common path.
3. **TF-3 LOADER-FILES-TRUST** (S). F1 and F2 through `open_trusted`, with `fstat` in place of `lseek`. Proof:
   the cache corpus of threat model rule 5, extended with a cache of mode 0666, a FIFO and a directory at the path,
   and a cache owned by the user run under a secure program: the program starts from the default directories and
   logs one record. A preload file of mode 0666: nothing is preloaded, and a record is sent. Counts: start-up rows
   before and after (expected +720 kernel and ±0 user instructions per dynamic start); `dlopen` rows.
4. **TF-4 LOADER-CACHE-SONAME** (S). The binding guard (section 4). Proof: a cache from our ldconfig with two entries
   swapped: each name binds the right object through the default directories and a record is sent; the
   development-link and no-`DT_SONAME` shapes still resolve through the cache. It needs a differences row (a stale
   or hostile cache entry is skipped; RULING, section 8). Counts: start-up rows (expected: one compare per cached object).
5. **TF-5 LOCALE-FILES-TRUST** (S). F4 to F6 through `open_trusted` (the `fstat` is already there). Proof: an
   archive of mode 0666, one with bad magic, one with out-of-range offsets, and an `LC_CTYPE` owned by another user
   under `LOCPATH`: `setlocale` behaves as with the file absent, and each case sends one record. Counts: the
   `setlocale` rows (user instructions only).
6. **TF-6 EXECSTACK-AND-ZONE-REPORT** (XS). F3 keeps its rule (now TF-1's) and reports an ignored fragment or
   directory. F8 takes the owner rule for `/etc/localtime` and the default zone directory. Proof: a fragment of mode
   0666 still refuses the object, with one record; a world-writable zone file at the default path gives
   the unreadable-zone result and one record.
7. **TF-7 WRITERS-VERITY** (XS). `replace_file` turns on fs-verity before the rename when the file system accepts it.
   Proof: on a file system without verity (the default), writes behave exactly as before (existing ldconfig and
   localedef tests). On one with verity, the new file has `STATX_ATTR_VERITY` and cannot be opened for writing.
   That half needs an ext4 image made with `-O verity` and mounted, which is a root action: RULING for the host
   setup, or the test is skipped with a printed reason.
8. **TF-8** (constraint, not a story now). Whenever the loader symbol cache (F12) is built, it comes from its first
   commit through `open_trusted` and TF-4's binding rule (an entry is checked against the objects' build IDs before
   use), written through `replace_file`.

## 7. Decision row proposed for the owner

| D-X.253 | **Files libniji trusts are verified before use; failures are ignored and reported once per version
(TRUSTED-FILES-DESIGN, owe #347; proposed).** A file libniji reads and acts on unasked (the loader's preload file
and cache, the execstack allowlist, the locale archive and locale files, the default zone file, and any future
cache) is used only when one `fstat` of the opened descriptor shows a regular file, owned by root or by the
owner of libniji's loader (in a process that is not secure, also by its real user), not writable by group or others
(ACL masks included), and within its kind's size and magic. Otherwise it is ignored exactly as if absent, the
process continues, and one `LOG_AUTHPRIV\|LOG_CRIT` datagram goes to `/dev/log` (non-blocking, skipped under a
seccomp filter), once per file identity per process. Unprivileged processes also dedupe across processes with an
`O_EXCL` marker in `/dev/shm`; secure processes write nothing. A loader cache entry whose object's `DT_SONAME` is
neither the name looked up nor that name plus a `.` suffix is skipped. libniji's writers turn on fs-verity before
the rename where the file system allows it; readers do not depend on it. mseal and PKU are not used for this.
Cost: +720 kernel instructions per dynamic start (one `fstat` for one `lseek`, kernel 6.8), 0 elsewhere.
Evidence: docs/plans/TRUSTED-FILES-DESIGN.md. |

## 8. Rulings needed and open questions

* **R1 (the row above).** Recommend: adopt as written.
* **R2: the cost of F2/F1.** +720 kernel instructions per dynamic start. Recommend: accept, measured in TF-3; the
  alternative (secure processes only) leaves the binding decision of ordinary processes unchecked.
* **R3: the binding guard is a behaviour difference** for a cache whose entry names an object with another
  `DT_SONAME`. Recommend: a differences row, and no compat option, because restoring the old behaviour re-opens
  misbinding. That is the "very good reason" the row must state. Zero real entries are affected on the build host.
* **R4: priority.** Recommend `LOG_AUTHPRIV | LOG_CRIT`, identifier `niji-trust`.
* **R5: the cross-process marker in `/dev/shm`** (section 5). Recommend yes. The alternative is to rely on the
  logger's own rate limit, which still lets a bad system file produce one record per process start.
* **R6: a root host setup for TF-7's verity half** (an ext4 image with `-O verity`, loop-mounted). Recommend:
  only if the owner wants verity proven; otherwise skipped with a printed reason.
* **Q1 (owner's words).** "Privileged processes only log" is read here as: no standard-error output, and no files
  written; the file is still ignored. Confirm.
* **Q2.** Whether other tools that write these files (the reference's localedef and ldconfig, distribution
  scripts) rewrite in place. Probe: inode before and after, in `unshare -r -m` on a copied prefix. If they do, the
  mapped readers inherit the root-only `SIGBUS` case of section 3 (a).
