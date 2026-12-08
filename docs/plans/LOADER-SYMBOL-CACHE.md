# LOADER-SYMBOL-CACHE: is a loader symbol cache worth it, and which one

Planning report (no code change; story LOADER-SYMBOL-CACHE-PLAN, spin-up item #216). The owner asked (11-23) for a
design-only look at a symbol cache for the loader: the prelink lessons, build-id keys, secure-exec ignoring it, and
whether it is worth it, measured. Precondition met: LD-SYMBOL-VALIDATE-ONCE (D-27.96) has landed. Decisions on record
that bound this plan: D-27.77 (a per-start name index over the scope, rejected), D-27.96 (the quick walk; options (C)
"persistent resolution cache keyed by build ids" and (D) "resolve each symbol index once per object" not taken),
design §20 ("a persistent per-machine prelink-like resolution cache: a trust and invalidation problem, experiment row
only") and R14-7 / DL-20 (lazy binding, planned, not built: libniji binds every reference at start).

**Recommendation in one paragraph.** Desktop programs spend most of their start in libniji's loader binding
symbols: inkscape `--version` 589.6M user instructions against the reference's 249.2M, kcalc 221.3M against 141.9M,
gtk3-demo 35.4M against 24.8M (section 2). In that order, without a new trust boundary: (1) a per-object
symbol-index memo in the relocation pass (D-27.96's (D) reopened: its premise "few duplicate references" is false;
inkscape has 238k duplicate references; briefed as LD-SYMBOL-INDEX-MEMO), (2) the quick walk's own leftovers
(D-27.96: ~1,000 -> ~300 per distinct reference), (3) lazy binding (DL-20). A persistent build-id-keyed cache (O4)
would then still save about 220 instructions per distinct reference bound at start, an estimated 9-14% of these
desktop starts and 0.4-3% of the command-line ones (section 4). That is worth a measured experiment once (1) and
(2) have landed, not a build now. It needs the owner's ruling on the trust boundary first (section 5).

## 1. Method

* Skylake-SP host (Ubuntu 24.04, the reference C library 2.39 installed), user instructions (`perf stat -e
  instructions:u`, median of 3 or 5 runs; spread under 0.3%). Each program is run by its loader explicitly
  (`ld-linux-x86-64.so.2 --library-path ... PROGRAM`), the reference's and libniji's (release products).
* Where the instructions go: `perf record -e instructions:u -c 2003` (fixed period). libniji's loader is attributed
  by function (its own code). The reference's loader is attributed only as a whole file, plus its documented
  `LD_DEBUG=statistics` output (ld.so(8)): black box, no function names.
* Static counts per object of the process (every ELF file it mapped, from perf's mmap records): symbolic `RELA`
  entries (`DT_RELASZ`/24 minus `DT_RELACOUNT`), `JMPREL` entries, `RELATIVE` entries, `DF_BIND_NOW`/`DF_1_NOW`;
  and per object the number of symbolic relocations against the number of distinct symbols they name (`readelf -rW`).
* Scripts and raw logs: the handoff note (`handoff/LOADER-SYMBOL-CACHE-PLAN.md`).
* Categories of libniji's loader samples: "walk" (quick walk, exact walk, `symbols::*`), "hash"
  (`Dynamic::hashed_string`), "versions" (`check_versions`, `Verdefs`, `Vernauxes`, version names), "reloc pass"
  (`pass1` and the rest of `reloc::*`: it also applies `RELATIVE` entries, so binding's share is an upper bound),
  "map/search" and "other".

## 2. Measurements

Release products of this branch's base (70c0bf170). "Host" rows: the host's own programs (reference 2.39). "Trixie"
rows: a Debian trixie root built from the local mirror, its programs run without chroot. Its reference is trixie's
own loader and C library (2.41), so those reference columns are near-reference. User instructions, median of 5:

| program | ref lazy | ref `LD_BIND_NOW` | libniji | libniji / ref | libniji loader share | binding share (upper bound) | objects (`NOW`) | symbolic RELA + JMPREL | duplicates |
|---|---|---|---|---|---|---|---|---|---|
| inkscape `--version` (trixie) | 249.2M | 272.1M | 589.6M | 2.37 | 84.2% | 68.3% | 148 (92) | 275,407 + 62,447 | 238,302 |
| kcalc `--version`, Qt offscreen (trixie) | 141.9M | 148.0M | 221.3M | 1.56 | 83.3% | 64.1% | 80 (52) | 53,287 + 37,843 | 35,424 |
| gtk3-demo `--help` (trixie) | 24.8M | 27.3M | 35.4M | 1.42 | 85.8% | 40.6% | 63 (35) | 4,995 + 12,812 | 248 |
| gdb `--version` (host) | 302.5M | 307.7M | 359.9M | 1.19 | 21.8% | 10.2% | 54 (32) | 21,430 + 6,719 | 17,766 |
| vim `--version` (host) | 4.94M | 5.43M | 21.09M | 4.27 | 86.3% | 61.3% | 12 (8) | 15,740 + 1,258 | 15,317 |
| python3, 13 C-extension modules (host) | 146.4M | 146.7M | 150.8M | 1.03 | 8.9% | 5.7% | 24 (9) | 807 + 3,063 | small |

Reference `LD_DEBUG=statistics` (lazy): inkscape 92,666 relocations plus 236,489 "from cache"; kcalc 53,296 plus
33,679; gdb 6,525 plus 17,637; vim 1,126 plus 15,301; gtk3-demo 15,969 plus 218. The "from cache" counts match the
duplicate counts of the static table (vim 15,301 against 15,317), so the reference does not repeat a lookup for a
repeated reference. "Binding share": libniji loader samples in walk, hash, versions and the relocation pass, as a share
of the whole process. "Duplicates": symbolic relocations minus distinct symbols named, summed per object.

Not measured, and why: a numpy import (trixie's python3 run outside its root took its own directory for numpy's
source tree and refused the import under both loaders: rows not usable), and a dlopen-heavy plugin scan (with
`GST_REGISTRY_UPDATE=yes` only the first run rescanned the 105 gstreamer plugins, reference 174.2M; the medians are
the registry-cached path, 16.2M reference and 16.9M libniji). Both are rows for the follow-up's proof. The python3 row
covers "a C extension import" with the host's own modules.

### 2.1 What the numbers say

* **Where the gap is.** For the desktop programs libniji's loader is 83-86% of the process, and binding is most of it
  (walk 45%, hash 12-14% of inkscape and kcalc). The cost per symbolic reference is about 800-1,500 instructions
  (binding instructions / symbolic relocations: inkscape ~1,190, kcalc ~1,560, gtk3-demo ~810).
* **Duplicates dominate the C++ programs.** libinkscape_base alone has 200,989 symbolic relocations naming 34,359
  distinct symbols; libgtkmm 67,037 naming 9,804; libQt6Widgets 22,760 naming 9,641; libpython3.12 16,020 naming 725.
  C libraries (GTK, GLib) have almost none (gtk3-demo: 248).
* **Lazy binding matters less than expected.** Most objects in both distributions are linked `-z now` (92 of
  inkscape's 148). The reference's lazy runs save 2-8% against its own `LD_BIND_NOW` runs.
* **The command-line programs** (python3 imports, gdb) spend 6-10% binding. vim is the exception only through
  libpython.

## 3. Design options

### O1. Per-object symbol-index memo in the relocation pass (in-process; recommended first)

While one object's relocation tables are applied, keep for each of its dynamic symbol indices the answer of the
first lookup: (defining object, its symbol index), or "not found / weak undefined". Later relocations naming the same
index read the slot (about 10-20 instructions) instead of hashing the name and walking the scope (~1,000 today).
* **Key.** (symbol index, lookup class). Within one pass the scope, the requesting object and the version (`versym`
  is per symbol index) are fixed, so the answer depends only on the index and on the class: a `JUMP_SLOT` lookup and a
  data lookup differ for a program's canonical PLT entry, and `COPY` skips the program itself. Two slots per index, or
  memoise only the data class and `JUMP_SLOT` separately; canonical-PLT, `STB_GNU_UNIQUE` and every `Probe::Slow`
  answer are not memoised (they keep today's path).
* **Memory.** 8 bytes per dynamic symbol of the object being relocated, from the loader's own arena, freed after its
  pass (libpython3.12: ~0.7k symbols named, a few thousand defined; under 64 KiB for any object measured).
* **Invalidation.** None: the memo lives for one object's pass. `dlopen` relocates new objects with a new memo.
* **Security.** No new input. Answers are the exact walk's by construction (the memo stores what the walk returned).
* **Proof a story needs.** A test per class with a duplicate reference (data `64`, `GLOB_DAT`, `JUMP_SLOT`, canonical
  PLT, `COPY`, unique, weak undefined, version-hidden) answering as without the memo; plants that return a stale slot
  for a different class or index; counts: vim and gdb rows above, the nine distribution binaries of D-27.96 (no
  row slower), empty dynamic main.
* **Gain (estimate from the counts).** Duplicates x (cost per reference - ~20): inkscape ~279M (589.6M -> ~311M),
  kcalc ~55M (-> ~167M), gdb ~23M (-> ~337M), vim ~11M (-> ~10M), gtk3-demo ~0.2M. The memo's own story measures it.

### O2. Lazy binding of `JUMP_SLOT` (DL-20; planned for correctness, also a start-up gain)

The reference binds a function reference at its first call unless `BIND_NOW` (flag or `LD_BIND_NOW`). libniji binds
every one at start. The measured difference between the reference's lazy and `LD_BIND_NOW` runs is the work lazy
binding saves: the reference binds 534 (vim) to 8,680 (inkscape) fewer references lazily, and its lazy start is 2-8%
cheaper than its `LD_BIND_NOW` start (table above). For libniji at ~1,000 per reference that is ~0.5M (vim), ~1.3M
(gtk3-demo), ~5M (gdb, kcalc), ~10M (inkscape). Objects built with `-z now` (Ubuntu builds many: 29 of the 51 objects gdb maps) do not
benefit. DL-20 is already on the phase plan (trampoline, `LD_BIND_NOW`/`LD_BIND_NOT`, `RTLD_LAZY` late
definitions); this plan only adds its start-up rows as proof and raises its priority for desktop programs.

### O3. Per-start index of every exported name (rejected twice; stays rejected)

D-27.77 (B) and D-27.96 (B): ~30 instructions per export to build (the C library alone exports ~3,000), plus memory
and `dlopen` invalidation. The new measurements do not change that: the libraries with the most references
(libpython, libstdc++) also export the most names.

### O4. Persistent per-machine resolution cache keyed by build ids (the owner's question)

What it would be: a file written by a privileged tool (as `ldconfig` writes the library cache, run by the same package
triggers) that records, for a start-time scope, each object's resolved references as (requesting object's build id,
symbol index) -> (defining object's position in the scope, its symbol index). At start the loader would compute the
scope as today (the search does not change), read each object's `NT_GNU_BUILD_ID`, find the entry whose ordered
build-id list equals the scope's, and use the recorded answers instead of walking.

**Keys and invalidation.**
* The ordered list of build ids of the whole scope (program, preloads, `DT_NEEDED` closure in scope order), plus every
  input that changes the scope or the answer without changing a file: `LD_PRELOAD`, `LD_LIBRARY_PATH` and `--library-path`
  results (already folded into which files were found), `LD_BIND_NOT`, audit modules (`LD_AUDIT`/`DT_AUDIT`:
  never cached), the hwcaps subdirectory chosen. A build id names file content, so a library update changes the key and
  the entry misses (falls back to the walk) until the tool runs again; no timestamps, no cron (prelink's lesson 3).
* `dlopen`: each opened object's local scope differs (its own dependencies first), so entries would be per
  (global scope, opened object); a plugin host like the gstreamer scan would need one entry per plugin. The gain there
  is per plugin, small, and the hit rate depends on the tool having seen the plugin set.

**Trust (the reason it is an experiment row today).**
* The file decides which function every call reaches: an entry that maps `strcpy` to `system` is code execution in
  every process that trusts it. So it must be owned by root, not group- or world-writable, on the same file system
  rules as the library cache, and every entry bounds-checked (indices below the symbol counts the view validated).
* **Build ids are not authenticators.** Any file can carry any build id (the linker writes it; `objcopy` edits keep
  it). A cache entry must therefore be checked against the object actually mapped: at least the defining symbol's
  name equals the reference's name (an in-place compare, ~20-40 instructions), it is defined, not local, and its
  version index matches the request's. A mismatch drops the whole entry (fall back to the walk), never a partial use.
  With that check, a wrong answer needs two files with equal build ids, equal names at the recorded indices and a
  different interposition order, which the ordered key excludes.
* **Secure-exec ignores it.** With `AT_SECURE` (D-27 secure mode: `AT_SECURE` only, owner #2661) the loader never
  opens the file, as it ignores `LD_LIBRARY_PATH` and `LD_PRELOAD` there: a set-id program must not depend on a file
  the invoking user can influence, and the cache's saving does not justify any exception.
* Never written by the loader (no writes at start, no per-user cache in the user's home: a user-writable cache would
  be trusted by every process of that user and read by none of the others, which is all risk for one user's gain).

**Cost per reference with a hit.** The name compare and version check above plus the address computation: about
60-100 instructions against ~1,000 today (D-27.96: 996) and 643 for the reference's eager binding. That is the only
thing O4 buys that O1, O2 and a faster walk do not: the distinct references that are actually bound at start.

**What prelink taught (public history of the prelink tool, Jakub Jelinek, "Prelink", 2004, and its distribution
use).** (1) Do not rewrite installed objects: prelink edited every library in place, which broke package
verification and needed an undo mode; a cache is a separate file. (2) Do not fix addresses: prelink chose a base
address per library, which defeats address-space layout randomization; the cache records symbol indices, so every
address is still computed from this run's bias. (3) Invalidation must be checked at every load, not by a periodic
job: a prelinked object whose dependencies had changed fell back to full relocation silently and the speed-up was
lost until the next run of the tool. (4) The gain shrank as lookups got cheaper and as more objects were linked with
`-z now` and position-independent executables; distributions stopped shipping it. The same pressure applies here:
O1 and O2 remove most of what a cache would save.

### O5. Prelink proper (fixed bases, rewritten objects)

Rejected: lessons (1) and (2) above; it also conflicts with libniji's W^X and RELRO handling (design §6).

## 4. Expected gain, side by side

Estimates from section 2's counts, applied in order (each on what the previous left). "Distinct" = distinct symbols
per object, summed (inkscape 99,555, kcalc 55,250, gtk3-demo 17,525, gdb 10,129, vim 1,646).

| step | per reference | inkscape | kcalc | gtk3-demo | gdb | vim |
|---|---|---|---|---|---|---|
| today (libniji / reference lazy) | ~800-1,500 | 589.6M / 249.2M | 221.3M / 141.9M | 35.4M / 24.8M | 359.9M / 302.5M | 21.1M / 4.9M |
| O1 memo (duplicates -> ~20) | | ~311M | ~167M | ~35M | ~337M | ~10M |
| walk leftovers (distinct -> ~300) | | ~222M | ~98M | ~26M | ~327M | ~9M |
| O2 lazy (DL-20) | | ~219M | ~97M | ~26M | ~326M | ~9M |
| O4 cache (remaining distinct ~300 -> ~80) | ~80 | ~200M (-9%) | ~86M (-11%) | ~22M (-14%) | ~325M (-0.4%) | ~8.8M (-3%) |

The last row is the only one a persistent file buys. The estimate is rough (the per-reference cost is the process
average, and `--version` starts stop before a window is drawn, so a real first frame has a larger denominator). Its
order of magnitude still holds: 10-15% of a desktop program's bare start, 0.4-3% of a command-line one. For
comparison, the reference's own loader is 68-85% of its desktop rows (perf, by file), so after the steps above
libniji would start these programs in fewer instructions than the reference with or without the cache.

## 5. Recommendation and rulings

* **Adopted already (coordinator, 12-08):** O1, briefed as LD-SYMBOL-INDEX-MEMO.
* **Recommend:** the D-27.96 walk leftovers as the next loader-cost story after O1 (no new interface; largest
  remaining gain); DL-20 keeps its place on the phase plan (correctness first, start-up gain a few per cent).
* **RULING NEEDED (owner): may libniji ever trust a root-written resolution cache file?** It is a new trust boundary
  (a file that chooses every call's target) and a new public interface (file, format, writer tool or `ldconfig`
  option, its trigger). Recommendation: yes in principle, as an experiment only after O1 and the walk leftovers have
  landed and been measured, with these rules fixed now: build-id-ordered scope key; per-entry name, definition and
  version check against the mapped object, with any mismatch dropping the whole entry; root-owned and not writable by
  group or others; never read in secure mode (`AT_SECURE`), with audit modules, or with `LD_BIND_NOT`; never written
  by the loader; no addresses stored. The experiment keeps the file only if its last row measures at least 5% of a
  desktop start after the steps above. Without the ruling it stays an experiment row (design §20) and nothing is built.
* No recorded decision changes in this story. D-27.96's (D) reason is superseded by the memo story's own decision row.

## 6. Follow-up briefs (proposed, not written as briefs here)

* **LD-SYMBOL-INDEX-MEMO** (O1; size S-M; reopens D-27.96 (D) with the counts above).
* **DL-20 `DL-LAZY`** (O2; existing phase item): add the start-up rows of section 2 to its proof.
* **LOADER-SYMBOL-CACHE-EXPERIMENT** (O4): only if the condition in the recommendation holds after the two above;
  an experiment row in the optimization register until then.
