# TRUSTED-FILES-THREAT-MODEL: the threat model the remaining trusted-files stories are reviewed against

Planning report (no code change; story TRUSTED-FILES-THREAT-MODEL, ruling #12355 of REVIEW-20261214-1). It covers
the four held stories that finish docs/plans/TRUSTED-FILES-DESIGN.md (D-X.253, adopted as records D-X.254 and
D-X.271; owner rulings R1 to R6 of 2026-12-12):

* **TF-3 LOADER-FILES-TRUST**: the loader's preload file and cache through `open_trusted`.
* **TF-4 LOADER-CACHE-SONAME**: the cache binding guard (`DT_SONAME` against the name looked up).
* **TF-5 LOCALE-FILES-TRUST**: the locale archive and per-locale files through the verdict.
* **TRUST-MSEAL**: seal the read-only mappings of trusted files where the kernel has `mseal` (Linux 6.10+).

**Reviewed** by TRUSTED-FILES-THREAT-MODEL-REVIEW (docs/plans/TRUSTED-FILES-THREAT-MODEL-REVIEW.md, findings RV1 to
RV19). Its text-only fixes are applied here; its blocking findings are open until the coordinator settles them.

**How to use it.** Each story's code review is judged against section 5 (the checklist), which is derived from
sections 2 and 3. A review finding outside this document is first a question about the document: amend the
capability list or a residual here, with its stake, before anyone asks for a new continuation. TRUST-REPORT took
8 legs because every round found a new attack on a design that had no written list (REVIEW-TRUST-REPORT section 2).
The owner's frame (12-09) sets the scope: "what we're really trying to protect against is malicious file alteration
or replacement".

Two findings change other stories' briefs before they start. They are in section 6. **G1:** in a user namespace
that does not map root (`unshare -r`, rootless sandboxes), every host root-owned file shows owner 65534 (decided:
one overflow rule, trusted only when `uid_map` leaves that ID unmapped and never when secure). **G2:** the loader unmaps
its cache and preload file after use, so TRUST-MSEAL can seal only the locale mappings, and only after the reader
has accepted them.

## 0. Evidence

* **Code, at next d16b678de.** `crates/ld/src/trust.rs` (the pure verdict: type, owner, `mode & 0o022`, size per
  kind; `Reason` has `NotRegular`, `Owner`, `Writable`, `TooSmall`, `TooLarge`; `Identity::key` is 128 bits of
  SHA-256). `crates/boundary/src/ld/trusted.rs` (`open_trusted`, `report_ignored` and `discard`, all with no caller
  yet; the open is `O_RDONLY|O_NONBLOCK|O_NOCTTY|O_CLOEXEC`). `crates/core/src/trust_report.rs` (the datagram and
  the private marker directory of D-X.271). `xtask/src/trust_open.tsv` (allow-list rows: `entry.rs` preload,
  `image.rs` `read_cache`, `locale.rs` `Mapper`). Reader lifetimes: `link.rs` `finish` unmaps the start's cache
  and preload views when start-up ends. `dlopen.rs` `Env` maps the cache per call and unmaps it in `Drop`.
  `locale.rs` `Glue::map` opens without `O_NONBLOCK`, calls `fstat` and maps; D-7.7 keeps a locale mapping until
  exit, and `Glue::unmap` only gives back a mapping that nothing has seen yet. `exec_stack.rs` builds
  `Who { secure: true, real_uid: 0, loader_owner: || None }` (root only). No caller supplies a loader owner today.
* **Spec.** `spec/security/threat-model.md`: the loader's attackers, and rules 1, 4, 5, 7 and 10 (a cache is
  root-owned but untrusted input; a cache naming a library outside the default directories is used by a secure
  program too).
* **Kernel documentation.** user_namespaces(7): an ID with no mapping in the namespace is shown as the overflow ID
  (`/proc/sys/kernel/overflowuid`), and "if either the user or the group ID of the file has no mapping inside the
  namespace, the set-user-ID (set-group-ID) bit is silently ignored". mmap(2), `MAP_PRIVATE`: "It is unspecified
  whether changes made to the file after the mmap() call are visible in the mapped region." mseal(2): a sealed
  range cannot be unmapped, remapped or `mprotect`ed. acl(5): with an ACL, the group bits show the mask.
  proc(5)/`Documentation/admin-guide/sysctl/fs.rst`: `protected_hardlinks`, `protected_symlinks`.
* **Probe** (`handoff/TRUSTED-FILES-THREAT-MODEL/ns-owner-probe.sh`, `stat -L` of the trusted paths, run directly and
  under `unshare -r`). On a lab host (kernel 7.0, itself in a user namespace that maps 65,536 IDs) `/etc/ld.so.cache`,
  `C.utf8/LC_CTYPE`, `/etc/localtime` and `/dev/shm` show uid 0 directly and uid **65534** under `unshare -r`
  (map `0 1001 1`). The build host runs kernel 6.8 in the initial namespace, with `protected_hardlinks=1` and
  `protected_symlinks=1`. That is the default; the model does not rely on it.

## 1. Assets and boundaries

**Parties.** *Root*: UID 0 as seen in the process's user namespace (in a container, the container's root).
*The file's owner.* *The loader owner*: the owner of libniji's own loader file. Whoever can replace that file
already runs code in every process, so trusting their files adds nothing. *The real user* of a process that is
not secure. *Another local user*: no privilege over the file or its directory. *The caller of a secure program*:
controls the environment, arguments, descriptors, resource limits and its own files (spec, loader attackers).
*A namespace creator*: chooses the user, mount and other namespaces of the processes it starts. *An outside owner*:
the owner of a file whose UID is not mapped in the process's namespace (shown as 65534).

**Stakes**, used in sections 3 and 5: **S1** code chosen in a secure (`AT_SECURE`) process, which is privilege
escalation. **S2** code or binding chosen in another user's ordinary process. **S3** data: wrong results, in
locale or time. **S4** availability: a crash, hang or `SIGBUS` caused by the file. **S5** evidence: a record lost,
duplicated, flooded or misleading. **S6** compatibility: a program that works with the reference stops working
(the floor, thread_common principle 1).

| asset | path | read by | written by, as installed | trusted about it today | after the stories | stake if a hostile copy is used |
|---|---|---|---|---|---|---|
| F1 preload file | `<prefix>/etc/ld.so.preload` | the loader, every dynamic start, secure ones included; unmapped when start-up ends | root (or the loader owner for a co-install) | everything; open+`lseek`+map | verdict (TF-3) | S1, S2 |
| F2 loader cache | `<prefix>/etc/ld.so.cache` | the loader at start (lazily, on the first search) and on each `dlopen` that searches; unmapped after each use | our ldconfig (temp, fsync, rename) or a distribution's | bounds-checked parse | verdict (TF-3), binding guard (TF-4) | S1, S2 (misbinding) |
| F4 locale archive | `/usr/lib/locale/locale-archive` (`<prefix>/lib/locale` for a co-install) | libc's `setlocale`/`newlocale`, any process; mapped until exit (D-7.7) | our localedef/locale-gen, or the distribution's | `fstat` for identity, bounds-checked parse | verdict (TF-5), seal (TRUST-MSEAL) | S3, S4 |
| F5 locale files | `/usr/lib/locale/<name>/LC_*` | as F4 | as F4 | as F4 | as F4 | S3, S4 |
| F6 user locale files | `$LOCPATH/<name>/LC_*` (cleared in a secure process) | as F4, plain processes only | the user | as F4 | verdict (TF-5), real user trusted | S3, S4 (to the user's own process) |
| T1 the loader file | `PT_INTERP`, or the `ld.so` run as a command | the kernel, at exec | root, or the co-installer | trust anchor (its owner is trusted) | the source of the loader owner (section 4, M2) | out of scope: its writer controls all code |
| T2 report channel | `/dev/log` (datagram); standard error for `LD_DEBUG=trust` | the logger; the user | the logger's owner | nothing is read back | unchanged (D-X.271) | S5 |
| T3 marker directory | `/dev/shm/niji-trust-<euid>` | `trust_report` in plain processes | the user; created 0700 | counts only when it is a directory of the euid with no group or other bits | unchanged (D-X.271) | S5 |
| T4 auxiliary vector | `AT_SECURE`, `AT_UID`, `AT_EUID`, `AT_BASE` | the loader and libc start | the kernel | trusted | the source of `Who` (M2) | out of scope (kernel) |

The execstack allowlist (F3) and the zone file (F8) are TF-6's. They share the verdict and M3 to M5; F8 follows
rulings #12440 (default path, and a `TZ=:file` owned by the real user) and #12447 (the overflow owner in a non-initial
user namespace, plain processes only) and builds its own `Who` until it moves to M2 (review RV12). The locale alias
file (F7), the charmaps (F9) and the name-service files (F10) stay outside the verdict by the design's section 4
(bounded parsers, R1); `Glue::read_prefix` and `Glue::list_dir` serve them. Files a program names (`fopen`, `dlopen`
paths, catalogs) are outside this model, as in the design (section 2).

**What the verdict asserts.** For the opened inode, at the moment of the `fstat`: a regular file; its owner is root,
the loader owner, or (in a plain process) the real user; no group or other write bit (ACL mask included); its size
within the kind's bounds. It asserts nothing about the path, the directories on it, hard links, or the bytes after
the `fstat`. Section 2 says which of those gaps matter.

## 2. Attacker capabilities

Each story is reviewed against this list. "In" means the stories must hold against it. "Out" means it is not
defended, and the line says why.

| # | capability | in or out | why, and what holds against it |
|---|---|---|---|
| A1 | **Replace a file** at a trusted path (rename, or create after an unlink) | in | Only a writer of the directory can. For the default paths that is root (out, A15). For a co-install, the prefix owner is the loader owner. A replacement by anyone else carries their ownership, and the owner clause refuses it. |
| A2 | **Alter a file in place** (write, truncate) | in | Needs write permission: the owner, or a group or other bit (the mode clause refuses it, ACL masks included). A trusted owner who does it is their own choice (residual X1). |
| A3 | **Rename and link games in a shared directory** (hard link, symbolic link, rename over, squat a name first) | in | The verdict judges the inode that was opened, so a link or rename can only present a file whose owner passes. In a directory others can write on a trusted path (a misconfigured co-install), they can present a *root-owned* file of their choosing, reaching root files through a symbolic link, or through a hard link when `protected_hardlinks=0` (residual X2). Markers live in a private directory (D-X.271), so none of these touch them; a squat of the directory's name gives more records, never fewer. |
| A4 | **Race between check and use** | in | One `fstat` on the descriptor that is then mapped: there is no second lookup to race. The bytes can still change after the check, through A2 by a trusted owner (X1), so every parser must re-check bounds on each access (checklist C7). |
| A5 | **A different user namespace** | in | Inside a namespace, "root" is the namespace's root, which is correct: that is who the process trusts. An owner that is not mapped shows as the overflow uid (`/proc/sys/kernel/overflowuid`, 65534 by default; probe), covering both outside root and outside users (finding G1, residual X3). When the namespace's `uid_map` maps the overflow uid itself (a rootless container mapping 0 to 65535), a file of that mapped user shows the same uid and that user can rewrite it (review RV2). libniji therefore admits the overflow uid only when no `uid_map` range covers it, and never in a secure process (G1, D-X.281). A set-user-ID file whose owner is not mapped grants nothing (user_namespaces(7)), so a namespace's mounts can only affect processes its creator already controls. |
| A6 | **A kernel without fs-verity or mseal** | in | Nothing depends on them. Verity is enabled on the writer side only (TF-7), and mseal is optional hardening that is skipped silently (TRUST-MSEAL). Behaviour must be identical without them. |
| A7 | **`protected_hardlinks` / `protected_symlinks` off** | in | Assumed off. It widens A3 only in directories others can write (X2), and markers do not depend on it (D-X.271). |
| A8 | **A crafted file that parses** (hostile but well formed) | in, for what an untrusted party can place | A file that passes the verdict was chosen by a trusted owner, so its well-formed contents are that owner's choice. The exceptions are a stale or swapped root-owned cache (TF-4's guard) and root-owned files whose bytes others influenced (X2). A crafted file that is malformed must never crash, hang or misbind (rule 4, and C7). |
| A9 | **The caller of a secure program** controls the environment, `argv[0]`, descriptors 0-2, resource limits and the seccomp filter | in | `LOCPATH` and `LD_*` are cleared. A failed map means the file is treated as absent (closed, as today). The report's PROGRAM field is the caller's `argv[0]`, so it is not authoritative (C9). A descriptor a report opens is private and closed. |
| A10 | **Flood or block the report channel** (fill `/dev/log`, remove the logger) | in | The send is non-blocking and the record is dropped. A dropped record leaves no marker (D-X.271). The stake is S5 only: the file is ignored whether or not a record is sent. |
| A11 | **Forge a report or a marker** | in | Any user can send a `niji-trust` datagram, so records are evidence and never a decision input (C9). Log readers rely on the logger's peer credentials, not on the text. Only the user can create markers (D-X.271), and a marker can only suppress that user's duplicate records. |
| A12 | **A seccomp filter that kills on a call the report makes** | in | No send while a filter is active, and none when procfs says nothing. The probe's own `openat`/`fstatfs`/`read` runs only after a file was ignored (residual X6). |
| A13 | **Exhaust resources through files** (huge, sparse, many versions) | in | Size bounds per kind. Mapping is lazy. Markers are bounded per name, but not in count (R5 as built; D-X.271). A user who can create markers can already fill `/dev/shm` with ordinary files. |
| A14 | **Code already running in the process** (a memory-corruption exploit) | out of the file model | This is TRUST-MSEAL's target. Sealing hardens that case but is not part of the file-alteration threat (section 3.4). |
| A15 | **Root** of the process's namespace (and holders of `CAP_DAC_OVERRIDE` or `CAP_FOWNER`) | out | Root cannot be protected from itself (FILE TRUST BOUNDARIES). The parsers still treat its files as untrusted input. |
| A16 | **Kernel compromise**, firmware, offline disk edits, a hostile file server mounted by root | out | Below libniji. Verity (TF-7) narrows offline edits where the file system has it. A mount is root's choice. |
| A17 | **The writer of the program or of the loader** | out | They already choose the code. This is also why the loader owner is trusted. |

## 3. The stories

### 3.1 TF-3 LOADER-FILES-TRUST (F1, F2)

* **Closes:** a preload file or cache that is not a regular file (FIFO, directory, device), is owned by an untrusted
  party, is writable by group or others, or is out of bounds. Each is used today. A1 and A2 against F1 are S1 (code
  in every process, secure ones included). Against F2 they are S1 and S2 (misbinding).
* **Mechanism:** `read_cache` and the preload read call `open_trusted(kind, path, Who::for_process(..))`; `fstat`
  replaces `lseek`; `Ignored` takes today's absent path (no preloads from the file; `read_cache` returns `None`),
  then `report_ignored`; a cache that fails `Cache::parse` is reported as `Malformed` and discarded; the
  `trust-open` rows for `entry.rs` line 538 and `image.rs` are removed.
* **Must never:** use any byte of an ignored file; turn an ignored file into a start-up failure (the program starts
  from the default directories, exit status as with no file); write a marker or standard error in a secure process;
  leave a descriptor open; read the environment to decide `Who`; cost more on the normal start than +720 kernel
  instructions per file read (the cache, and the preload file when it exists; none when neither is read), ±0 user
  instructions and ±0 page faults against the exact start-up bounds (the report code is cold and off the start-up
  pages), and +720 per `dlopen` that maps the cache (`dlopen.rs` `Env` maps it per call; the `dlopen` rows).
* **Proof beyond the brief:** under `unshare -r`, with the host's cache and loader (owner 65534 inside), the program
  uses the cache and no record is sent (A5, G1); a symbolic link at the cache path to a file of another owner is
  refused (A3); a cache that changes size after the `fstat` (truncated by its owner while mapped) gives the
  default-directory result or a clean refusal, never an out-of-bounds read (C7; a test may truncate before the map
  and assert the parse's checks, since `SIGBUS` on a lost page is residual X1).
* **Residuals:**
  * **X1**: a trusted owner rewrites or truncates in place while mapped (S4, own owner's choice; our writers rename).
  * **X2**: a directory others can write on the path of a co-install lets them present a file of any owner the
    verdict admits: root, the loader owner, or (in a plain process) the real user (S1 for F1 if any such file of
    attacker-influenced text exists on that file system; the default paths are root-only). The same holds for a
    directory the user names that others can write (`LOCPATH`, a `TZ=:file` path of ruling #12440): S3 or S4 to that
    user's process. Symbolic links reach any such file; hard links do when `protected_hardlinks=0`, and symbolic links
    in a sticky world-writable directory when `protected_symlinks=0`.
  * **X3**: under the overflow rule (G1), the overflow ID, when no range of `uid_map` covers it and the process is
    not secure, trusts every outside owner (S2 in a namespace whose creator mounted an outsider's writable directory
    at a trusted path; the creator's choice). A namespace that maps the overflow ID to a user gets no such trust
    (review RV2).
  * **X4**: `RLIMIT_AS` set by the caller makes the map fail, so the file counts as absent (no cache: a library known
    only through the cache is not found; S6 for that one caller's run, never a misbinding).
  * **X8**: a device node at the path is refused only after `openat`, so the driver's open runs first; what
    `O_NONBLOCK` means there is the driver's (S4; reachable only through X2 or a directory the user names).
  * **X9**: an administrator may use F1 for hardening (a preloaded allocator or audit library). A preload file the
    verdict ignores (a mode or owner mistake) removes it from every process, signalled only by the `LOG_CRIT` record
    (S1 weakening by mistake, accepted with ignore-as-absent in R1; C4's "grants" holds for the file, not for what
    the administrator meant by it).

### 3.2 TF-4 LOADER-CACHE-SONAME (binding guard)

* **Closes:** a root-owned, well-formed but stale or swapped cache (copied from another machine or image, entries
  exchanged, left over after packages moved) that binds a name to an object built under another name (S1/S2
  misbinding; the A8 case that the verdict cannot see).
* **Mechanism:** on a cache hit, the object's `DT_SONAME`, already parsed from its dynamic section, must equal the
  name looked up, or that name followed by `.` and more, or be absent. Otherwise the entry is skipped, the search
  goes on, and a `Binding` record is sent, keyed by the cache's identity and the name. The change gets a differences
  row with no compat flag, the reason being that restoring the old behaviour re-opens misbinding (R3).
* **Must never:** let a skipped entry end the search (the default directories still apply); report through a key that
  merges two different names of one cache version (each bad entry is reported once, not only the first); add a
  system call (the candidate is already opened and `fstat`ed by `open_candidate`); cost more than one bounded compare
  per object found through the cache.
* **Residuals:**
  * **X5**: the guard checks names, not authorship. An entry whose object has no `DT_SONAME` (1 of 977 entries on the
    build host), or whose `DT_SONAME` is the name plus a `.` suffix of another ABI (`libfoo.so.1` to
    `libfoo.so.1.5`), still binds (S6 or S4: an ABI mismatch, between two root-installed objects).
  * **X5b**: a cache entry may point outside the default directories, and a secure program uses it (spec rule 5).
    The guard does not check the object's owner. The loader's `fstat` of the candidate gives `object_trusted` for
    free, so a secure-process owner check is a zero-cost option (ruling G4).

### 3.3 TF-5 LOCALE-FILES-TRUST (F4 to F6)

* **Closes:** a locale archive or category file that is not regular, owned by an untrusted party, or writable by group
  or others; under `LOCPATH`, a file of another user in a directory the user named (S3, and S4 through a parser
  defect). A FIFO under `LOCPATH` blocks `Glue::map` today, because it opens without `O_NONBLOCK`; `open_trusted`
  refuses it without waiting (S4).
* **Mechanism:** `Glue::map` calls `open_trusted(kind, path, Who::for_process(..))`; `Ignored` and a parse failure
  take the locale loader's existing "not installed" path, then the report;
  the real user is trusted only in a plain process;
  the `Mapper` row of `trust-open` is removed.
* **Must never:** use a different result than an absent file would give (state `setlocale`'s return per case, as the
  brief asks); cost a system call on the normal path (the `fstat` is already there; the real user comes from the
  auxiliary vector, not `getuid`); unmap a mapping after it was handed out (D-7.7); refuse the system locales of a
  program that is not secure in a namespace where they show as the unmapped overflow ID (G1).
* **Residuals:** X1 (in-place rewrite by root: `SIGBUS` on a lost page, S4); X3 (65534); and for a static
  co-installed program, the installer's locale files (a static program has no loader owner, G1).

### 3.4 TRUST-MSEAL

* **Closes:** nothing in the file threat. `mseal` stops code *in the process* from unmapping, remapping or
  `mprotect`ing a mapping (A14). It does not stop the file's owner from changing the bytes: under `MAP_PRIVATE`,
  whether later file changes show in the mapping is unspecified (mmap(2)), so a page not yet copied may change, and
  a truncation still raises `SIGBUS`. Its stake is exploit hardening of read-only data that the parsers already bound.
* **Mechanism, corrected by the code (G2):** seal only the mappings libniji keeps until exit, which are the accepted
  locale archive and category files (D-7.7). Seal them *after* the reader has accepted them, never inside
  `open_trusted`, whose callers `discard` a view that fails its parse. The cache and preload views are unmapped when
  start-up ends (`link.rs` `finish`), and each `dlopen` maps and unmaps its own cache view (`dlopen.rs` `Env`).
  Sealing those would make every one of those unmaps fail with `EPERM` and leak one cache mapping per `dlopen`.
  Support is detected once per process: the first `ENOSYS` or `EPERM` turns sealing off.
* **Must never:** report an error to the program; change behaviour where the call is absent; seal a mapping libniji
  later unmaps; add a call to program start (the locale mappings are made by `setlocale`, so the cost belongs in the
  `setlocale` rows, not the start-up rows).
* **Residuals:** X1 (unchanged by sealing); **X7**: a tool that unmaps or rebuilds a process's mappings (checkpoint
  and restore, unexec-style dumpers) gets `EPERM` on the sealed locale ranges (S6, to probe with one such tool on a
  6.10+ kernel before landing). What sealing does across `fork` and `exec` is for TRUST-MSEAL to state from mseal(2)
  and check by probe.

## 4. Shared mechanisms (named once; the stories reuse them)

* **M1 `open_trusted` and `verdict`** (D-X.254; `crates/boundary/src/ld/trusted.rs`, `crates/ld/src/trust.rs`). This
  is the only way the loader or libc gets a view of a trusted file. The `trust-open` static check fails any other
  `open_whole` or `Mapper` on a constant path. Libc's locale code reaches it either by moving `open_trusted` (the
  syscalls through `Sys`) next to `Glue`, or through one shared function. Two copies of the open-fstat-verdict-map
  sequence are not acceptable.
* **M2 `Who::for_process`** (new, the first of TF-3 and TF-5 to land builds it; the other reuses it). One constructor
  for the loader and libc. `secure` is `AT_SECURE`. `real_uid` is `AT_UID`, admitted only when it equals `AT_EUID`;
  this is free from the auxiliary vector and no stricter in a normal process (ruling G3). `loader_owner` is lazy and
  computed at most once per process, from the file the kernel ran as the loader (the `PT_INTERP` path of the
  program, or the loader itself when run as a command), never from the environment, and `None` on any failure or
  when it equals the overflow ID (`/proc/sys/kernel/overflowuid`). "The file the kernel ran" means `PT_INTERP` as
  written in the program, or `/proc/self/exe`; never `AT_EXECFN`, `argv[0]` or another name the caller chose, which
  can be made to resolve to a different file after the exec. The loader computes it, and libc reuses the loader's
  value. A static program has none. An owner shown as the overflow ID is admitted only by niji-trust's one
  overflow rule (G1, D-X.281): `Who::unmapped_owner`, which only `UidMapScan` makes, when no range of
  `/proc/self/uid_map` covers that ID, and never in a secure process. `uid_map` is read only on that path (the file's
  owner is the overflow ID and neither root nor the real user).
* **M3 `Reason` and the key.** New reasons are added once in `niji_ld::trust::Reason`: `Malformed` (TF-3 and TF-5:
  a trusted file that fails its parse) and `Binding` (TF-4). Keys come from `Identity::key`. TF-4 extends it once
  with the name (`key_with(kind, extra)`, the same SHA-256), and builds no second hash or table.
* **M4 The report:** `niji::trust_report::report` (D-X.271), called by `trusted::report_ignored` in the loader and by
  one libc wrapper. It is cold and runs only after an ignored verdict. The priority is `LOG_AUTHPRIV|LOG_CRIT` with
  identifier `niji-trust` (R4). FILE is the constant path, or the user's own `LOCPATH` path. PROGRAM is capped and
  untrusted.
* **M5 The private marker directory** `/dev/shm/niji-trust-<euid>` (D-X.271). It is used only through M4. No story
  creates, opens, names or deletes a marker itself.
* **M6 `LD_DEBUG=trust`** (`exec_list::debug_asks_for`, no caller yet). It applies only in a plain process: TF-3
  wires it in the loader, and TF-5 passes the same flag from libc's copy of the loader's settings. Neither reads
  `LD_DEBUG` a second way.
* **M7 Keep for life** (TRUST-MSEAL). This is the one step a reader calls after it accepts a mapping it will never
  unmap: today the locale archive and files. Sealing lives there, not in M1.

## 5. Review checklist (each story's code review uses it; a finding outside it amends sections 2-3 first)

| # | check | from |
|---|---|---|
| C1 | Every read of F1, F2, F4-F6 goes through M1; the story's `trust-open` rows are gone; no new `open_whole`, `Mapper` or raw `openat`+`mmap` of a constant system path. | M1 |
| C2 | The verdict uses the `fstat` of the descriptor that is mapped; there is no path `stat` before or a re-open after. The one path `stat` kept is `Glue::identity` in `global_locale` `revisit` (D-X.13): an unchanged identity reuses a mapping already accepted, and a changed one goes through M1. | A4 |
| C3 | "Ignored" behaves exactly like "absent": a test runs the absent case and the ignored case and compares what the program sees (exit status, output, `setlocale` result, which object was bound). | design section 5 |
| C4 | Ignoring never grants more than absence. Each kind here grants (code, bindings, data); a future kind that denies must not use this path unchanged. | A1, A2 |
| C5 | The open is `O_RDONLY\|O_NONBLOCK\|O_NOCTTY\|O_CLOEXEC`; the descriptor is closed on every path; a FIFO, directory and device at the path are each refused without waiting. | A3, A9 |
| C6 | `Who` comes from M2 only: the auxiliary vector, no environment, the loader owner lazy and `None` on failure, and identified from `PT_INTERP` or `/proc/self/exe`, never `AT_EXECFN` or `argv[0]`; secure processes admit only root and the loader owner. | A5, A9 |
| C7 | The parsers check bounds on every access to the mapped bytes (checked `get` against the mapping's length, no unchecked indexing); each field is read from the mapping once and the copy is used (no second read of a field already checked); every value a consumer later uses as a size, count, index or limit is range-checked at parse (for example `MB_CUR_MAX` within `MB_LEN_MAX`), and out of range is `Malformed`. Tests run the pure parser over a slice shorter than its header claims and over in-range-but-hostile values. | A2, A4, A8 |
| C8 | Reports go through M4 only, with reasons and keys from M3; empty and missing files are never reported; one record per version per process (two loads, one record), and a new version gives one more. | A10, M3-M5 |
| C9 | No decision reads a marker, a record or the log. PROGRAM and FILE text never authorise anything; tests check that control bytes and caps are applied to `argv[0]`. | A11 |
| C10 | A secure process (the set-group-ID fixture of `crates/core/tests/secure_env.rs`) ignores the file, sends at most one record, and writes no marker and nothing to standard error. | A9, R5 |
| C11 | Cost: start-up rows against origin/next's release products. TF-3 adds at most +720 kernel instructions per file read at start (cache; preload file when present), ±0 user instructions and ±0 page faults (exact bounds), and +720 per `dlopen` that maps the cache (`dlopen` rows). TF-4 adds one compare per cached object. TF-5 and TRUST-MSEAL change only the `setlocale` rows. The report code is cold. The rare path (owner neither root nor the real user: the loader-owner `fstat`, the `/proc` reads of #12447) is counted once under `unshare -r` and stated, not hidden in the +720. | D-X.254 R2 |
| C12 | `unshare -r` with host files (owners 65534): the cache and system locales are used and no record is sent, for a dynamic program (TF-3, TF-5) and a static one (TF-5). | A5, G1 |
| C13 | A symbolic link and (where the test can make one) a hard link at a trusted path in a directory the test owns: the verdict judges the target's owner and mode. | A3, A7 |
| C14 | A group-write ACL grant (named user via `setfacl`; skipped with a printed reason when `setfacl` or ACL support is absent) is refused as `Writable`. | acl(5) |
| C15 | Under a seccomp filter that kills on `socket`, the program with an ignored file exits as with an absent file and sends nothing (the TRUST-REPORT test, rerun from the reader). | A12 |
| C16 | Without mseal or verity, behaviour and counts are identical except for the one failed `mseal` per process (TRUST-MSEAL). Sealing happens only after acceptance, and only for mappings kept until exit. | A6, G2 |
| C17 | Records: D-X.254 is extended (not a new rule) for `Malformed`, `Binding` and M2. TF-4 adds its differences fragment, with the no-flag reason. Comments describe libniji only and point to the D-records. | CLAUDE.md 2 |

## 6. Rulings and open questions

* **G1 (DECIDED, threat-model review K1: one overflow rule for every program).** In a user namespace that does not
  map root (probe: `unshare -r`), every host file shows owner 65534, the overflow ID. A namespace can also map the
  overflow ID to a real user, and a file "owned by 65534" is then that user's. So the overflow ID is a trusted owner
  only when no range of `/proc/self/uid_map` covers it, and never in a secure process: one rule in niji-trust
  (`UidMapScan` makes the only `Unmapped`; `Who::unmapped_owner`), the same for a dynamic and a static program. M2's
  loader owner is `None` when it equals the overflow ID, so no second, wider path admits it (the loader-owner rule
  admitted it with no namespace check, also when secure), and a static program needs no owner of its own. The cost
  is lazy: `/proc/sys/kernel/overflowuid` and `uid_map` are read only when a file's owner is neither root nor the
  real user. C12 tests both kinds of program. The cost of the overflow ID standing for every outside owner is
  residual X3.
* **G2 (CHALLENGE to TRUST-MSEAL's brief).** The brief seals "the cache, the locale archive and locale files,
  preload" in `open_trusted`. The code unmaps the cache and preload views (start-up end, each `dlopen`), and
  `open_trusted`'s callers discard views that fail their parse. **Recommend:** scope it to M7, the accepted locale
  mappings only; count it on the `setlocale` rows; and state that its gain is exploit hardening (A14), not file
  protection. A kernel of 6.10 or later exists in the lab (7.0), so the "with mseal" half of the tests need not be
  skipped there.
* **G3 (decision for the coordinator; tightens D-X.254).** The real user is admitted only when `AT_UID == AT_EUID`,
  taken from the auxiliary vector. That costs nothing, removes a `getuid` from libc's path, and keeps the decision
  fixed for the process. A plain process that later changes its IDs keeps its start-time answer, which is the
  stricter one for a root daemon that drops privilege. **Recommend:** yes, recorded in TF-3's extension of D-X.254.
* **G4 (RULING, optional extension of TF-4).** In a secure process, also require the object found through the cache
  to pass `object_trusted` (regular, owner root or the loader owner, no group or other write). The facts come from the
  existing `fstat`, so it costs no system call. It is a behaviour difference from the reference's "cache entries
  outside the default directories are used by secure programs" (spec rule 5) only for objects others could write.
  **Recommend:** yes as a separate decision row after TF-4. It is not part of TF-4's brief.
* **Q1.** Do the readers parse the cache format a distribution's own ldconfig writes on Yohane? If they do not,
  `Malformed` fires once per secure-process start at `LOG_CRIT` for a file nobody tampered with (S5 noise, which
  makes security reports harder to act on). TF-3 should check this with a cache from the distribution's tool before
  it lands. TF-4 should count, on the same cache, the entries whose object's `DT_SONAME` fails its guard: each would be
  skipped and reported at every start that looks it up.
* **Q2 (from the design, still open).** Whether other tools rewrite these files in place (X1's exposure).
* **Q3 (from REVIEW-TRUST-REPORT).** R5's "with a size bound and cleanup" is met by bounded names and the boot-time
  clear of tmpfs. There is no count bound. No record shows that the owner confirmed that reading.
* **Not adopted, with reason:** `st_nlink == 1` for F1 and F2 (it is free from the same `fstat` and blocks the
  hard-link half of X2). Deployments that hard-link files from a content store would be refused, which is S6, and the
  default paths are root-only. Revisit it if a co-install with a shared `etc` is supported. A path walk of the
  directories is not adopted either: it costs a call per component on every start, for X2 only.
