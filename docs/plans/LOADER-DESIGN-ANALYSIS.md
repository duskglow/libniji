# LOADER-DESIGN-ANALYSIS: is there an underlying loader design we missed?

Research report. It changes no product code (story LOADER-DESIGN-ANALYSIS). The premise is the owner's 12-09
discussion: libm's foundational error may have been building each function to its specification and never designing
across all the operations. Does the loader have the same gap? The loader is one engine behind program start, `dlopen`,
`dlsym`, lazy binding and TLS. This report accounts for the stories already queued or running (LD-SYMBOL-INDEX-MEMO,
LD-START-TABLE-WALKS, DYN-START-FAULTS-REST) and does not replace them. Sources: file:line at base `ced4ee145`, the
measurements of section 2 (commands and scripts in `handoff/LOADER-DESIGN-ANALYSIS.md`), and the earlier reports
`docs/plans/LOADER-SYMBOL-CACHE.md` and `docs/plans/WL-KITS-RED-CAUSES.md` (G1).

**Answer in one paragraph.** Yes, a partial gap, with a different shape from libm's. The loader already has one
lookup engine and one relocation engine, shared by start and `dlopen`: `symbols::lookup`/`quick_target` and
`reloc::relocate_first`/`relocate_deferred`. No kernel is duplicated. What it lacks is an **object model**: a
per-object record derived once and kept for the object's lifetime. Every entry point derives the same facts from the
raw ELF bytes again. Each speed fix so far added its own short-lived memo: the version memo and `Wants` per relocation
pass, `StartScope` for an early `dlsym`, the readers' and the address index's lazy fills, and now the per-index memo.
That is the hydra pattern in this subsystem. Measured, the repeated derivations are:
* about 100k of a bare dynamic start's 192k instructions (table validation and ELF parsing, against the reference's
  whole 113k start);
* 47k instructions and 11 faults at the first `dlsym` (the reference: 0.9k and none);
* about 30-40% of a process that `dlopen`s 52 libraries (version checks and name scans repeated over the objects
  already loaded).

The queued stories fix the kernels' leftovers and should go ahead. The proposal (section 4, design A) is the frame
they and later stories (DL-20 lazy binding) should write into, so that the next fixes stop adding more memos.

## 1. Map: entry points onto phases and data structures

Phases: **M** map/search, **P** ELF parse and checks, **V** table validation and version check, **B** symbol binding
(lookup), **R** relocation writes, **T** TLS, **I** init. "Kept" means what survives the call.

| entry point | M | P | V | B | R | T | I | per-object state it builds; what is kept |
|---|---|---|---|---|---|---|---|---|
| program start (`niji_ld_start` -> `run` -> `link`, boundary/src/ld/entry.rs:163, link.rs:44) | `open_start`, cache, `map_planned` (link.rs:154-299) | `image_view`/`parse` per object (link.rs:65, 286) | `check_versions` (link.rs:342), `symbols::Object::new` whole-table walks per object (link.rs:351-360; symbols.rs:384-401) | `quick_target`/exact walk per reference (reloc.rs:577-624, 458-484) | `pass1` (reloc.rs:941-986) | `ltls::layout`, `install_tls` (link.rs:309-340, 408) | `run_init` (link.rs:449) | `Obj`, `symbols::Object` (0x128 bytes each, symbols.rs:331) in stack tables; **kept: 5 words per object** (phdr, phnum, bias, dev, ino; link.rs:423-439, state.rs:18-20) |
| first `dlsym(RTLD_DEFAULT)` before any `dlopen` (D-27.109) | - | `image_view` again per start object (dlopen.rs:1240-1256) | `Object::new` again, the same whole-table walks (dlopen.rs:1257) | `symbols::lookup` (dlsym.rs:202) | - | - | - | `StartScope`: `Obj` + `Object` per start object, in its own mapping (dlopen.rs:1268-1316) |
| first `dlopen` | - | as above unless `StartScope` exists (`adopt_start`, dlopen.rs:1336-1349) | as above | - | - | `adopt_tls` (dlopen.rs:1389) | - | `Loader` (528 KiB NORESERVE): `objs`, `syms`, nodes, names, deps, global, unique, log |
| every `dlopen` (`load_set`, dlopen.rs:2936-3157) | `find` -> `candidate`, whole-file view (dlopen.rs:2300-2410) | per new object | **`check_versions_live` over every loaded object** (dlopen.rs:3036; reloc.rs:1111-1179), provider by linear scan reading `DT_SONAME` from the dynamic array each time (reloc.rs:1089-1091) | `relocate_first` per new object (dlopen.rs:3082-3091) | pass 2 (dlopen.rs:3093-3099) | `place_tls`, `publish_tls` | constructors | new records appended to `Loader`; name matching by linear scans (`by_soname`/`by_given`, dlopen.rs:1184-1194) |
| `dlsym` after a `dlopen` | - | - | - | `symbols::lookup` over kept `l.syms` (dlsym.rs:200-202) | - | `thread_address` for TLS | - | none |
| lazy binding | not built: every `JUMP_SLOT` is bound at start (DL-20, plan/06-phases/17-phase-14-dynamic-linking.md:201) | | | | | | | |
| `dl_iterate_phdr`, `_dl_find_object`, `dladdr` | - | readers' table filled from the 5 start words at first use (readers.rs module doc); address index built at first use (index.rs:189-224) | - | `dladdr` symbol by `containing` | - | - | - | readers' table, address index |
| `__tls_get_addr`, TLSDESC | - | - | - | - | - | `tls_slow`, `thread_address` (boundary/src/ld/tls.rs:829, 914) | - | dtv, module table |

**Duplicated work and one-off paths found:**
1. **Start-object views are derived twice per process when any `dl*` call is made.** `link` builds `Obj` and
   `symbols::Object` per object on the stack and keeps 5 words (link.rs:423-439). The first `dlsym` or `dlopen`
   reads every start object's image again and repeats `Object::new`'s whole-table walks (dlopen.rs:1240-1263).
   Measured: +47.0k instructions and +11 faults for one `dlsym` (section 2).
2. **Every `dlopen` re-checks the version requirements of every object already loaded** (dlopen.rs:3036 passes
   `l.objs_upto(end)`; the loop at reloc.rs:1112 has no "new objects only" bound). For each `vn_file` it finds the
   provider with a linear scan that re-reads `DT_SONAME` from each object's dynamic array (reloc.rs:1089-1091,
   `Dynamic::once`). An old object's providers cannot change while it stays loaded, so the re-check can only repeat
   the earlier answer.
3. **Name matching scans every object** (`by_soname`, `by_given` at dlopen.rs:1184-1194, `scope_of`; at start,
   `objs[..n].iter().position(...)` with `dyn_string(SONAME)` per `DT_NEEDED` name, link.rs:106).
4. **The version check's answer is thrown away.** `check_versions` finds, for each requirement, the provider and the
   definition (by hash, then name; reloc.rs:1143). The binding pass then derives the version again by name: `Wants`
   and `fill_wants` (reloc.rs:498-568), capped at 64 indices (reloc.rs:487), compare names until the first hit. A
   second memo (`VersionMemo`) is made per pass for the exact path (reloc.rs:948-949, 847-848). Both are discarded
   after each pass.
5. **Pass 2 re-resolves every symbolic reference of an object that has any deferred entry** (reloc.rs:843-864: it
   walks RELA and JMPREL again and calls `quick_target`/`one` per entry to find the IFUNC-bound ones). An
   `IRELATIVE` entry alone sets `deferred` (reloc.rs:704). This is latent on the rows measured: libniji's libc.so.6
   and libm.so.6 have no `IRELATIVE` entries and export no IFUNC symbols, and no other object in the `ls`, vim,
   python3 or gdb closures has one. A third-party library with IFUNCs would pay its binding twice.
6. **Work per start that is a function of the file only.** `GnuHash::symbol_count` (all 2,053 buckets of libc.so.6
   plus a chain), `versym_versions`/`check_verdefs` (44 definitions) and the ELF view checks (`check_table`,
   `image_span_kind_with`, `image_spans`, `image_tables`, `Dynamic::once`) give the same answer for the same
   libc.so.6 in every process. `niji_ld` forbids `unsafe` (crates/ld/src/lib.rs:5), so these walks guard the
   correctness of the answers, not memory safety: every read stays bounds-checked.

What is sound: one scope model (`Scope`, symbols.rs:933-975), one lookup (quick walk with an exact fallback, D-27.96)
and one relocation driver used by both start and `dlopen`. The IFUNC ordering differs on purpose (start: per object,
`relocate` = pass 1 then pass 2, reloc.rs:807-812; `dlopen`: pass 1 of the whole set, then pass 2, ruling #5125).
libc.so.6 already binds its own function references at link time (D-27.76): it has 3 `R_X86_64_64` and 47
`GLOB_DAT` relocations (TLS entries not counted).

## 2. Measurements

Skylake-SP host (Xeon Platinum 8151, Ubuntu 24.04, reference C library 2.39), release products of base
`ced4ee145` (`cargo xtask so`). Each program is run by its loader explicitly (`<loader> [--library-path <products>]
PROGRAM`), the same way for both loaders, with `env -i LC_ALL=C`. `perf stat -e instructions:u,page-faults -r 5`;
the spread is under 0.1% for instructions. A program linked with libniji's loader as `PT_INTERP` could not be used
(see INFORMATIONAL in the handoff note).

### 2.1 Totals (perf started under `env -i`, no launcher in the count)

| row | reference lazy | reference `LD_BIND_NOW` | libniji | libniji / ref | faults ref / libniji |
|---|---|---|---|---|---|
| bare dynamic start (probe, `main` returns) | 113,065 | 113,575 | 192,435 | 1.70 | 53 / 71 |
| same + one `dlsym(RTLD_DEFAULT, "strtod")` | 113,926 (+861) | 114,444 | 239,461 (**+47,026**) | 2.10 | 53 / 82 (+11) |
| same + one `dlopen("libz.so.1")` | 140,939 (+27,874) | 141,735 | 352,857 (**+160,422**) | 2.50 | 62 / 107 |
| `ls --version` | 353,265 | 369,311 | 652,331 | 1.85 | 80 / 130 |
| `vim --version` (13 objects) | 4,403,611 | 4,890,446 | 21,089,794 | 4.79 | 599 / 663 |
| `python3 -I -S -c pass` | 25,222,527 | 25,552,007 | 25,949,998 | 1.03 | 780 / 901 |

`dlopen` of N host libraries in sequence (`RTLD_NOW`, a fixed list of 52 that load under both loaders). These rows
were counted with `env -i` inside the measured command, so each includes the same launcher; the figures are increments
over that loader's bare start:

| N | 1 | 8 | 16 | 32 | 52 |
|---|---|---|---|---|---|
| reference | 28.2k | 291.9k | 743.9k | 2.40M | 9.37M |
| libniji | 160.4k | 1.14M | 3.08M | 10.63M | 31.28M |

The cost per added library grows for both loaders, because the later libraries are larger (gnutls, crypto,
libstdc++). libniji stays 3.3-5.7 times the reference throughout.

The reference's `LD_DEBUG=statistics` (ld.so(8)): bare start 102 relocations, 7 "from cache"; `ls` 358 and 7; vim
1,126 and 15,301; python3 145 and 7. Symbolic references over each closure (`readelf -rW`): `ls` (5 objects) 378 in
total, 371 distinct per object, 314 distinct `name@version` over all objects; vim (13) 16,946, 1,644 and 1,113;
python3 (6) 678, 670 and 621.

### 2.2 Where libniji's loader spends it

`perf record -e instructions:u -c 2003` over repeated starts, libniji's own code by function, grouped into the phases
of section 1 by function name (`phases.sh` in the handoff note). perf throttled the sampling, so only the shares are
used. The instruction column is share × the total of 2.1. The reference is not profiled by function (black box).

| phase | bare start (share; ~instr) | `ls --version` | vim `--version` | 52 `dlopen`s |
|---|---|---|---|---|
| V: table validation + version check (`symbol_count`, `versym_versions`, `Verdefs`, `has_hashed`, `check_versions`) | 27.7%; ~53k | 11.3%; ~74k | 2.4% | 27.1% |
| P: ELF parse and checks (`Dynamic::once`, `check_table`, `image_span_kind_with`, `image_spans`, `image_tables`, ...) | 24.6%; ~47k | 24.5%; ~160k | 5.5% | 16.2% |
| B: binding (`pass1`, `quick_target`, `fill_wants`, `hashed_string`, exact walk) | 23.0%; ~44k | 11.4%; ~74k | 60.5%; ~12.8M | 22.3% |
| M: map and search (ld.so.cache `entry`/`compare`, `map_planned`, views) | 3.5% | 13.3%; ~87k | 4.4% | 3.0% |
| `link` orchestration, rendezvous | 6.6% | 10.4%; ~68k | 3.5% | - |
| `dlopen` state (`load_set`, `by_soname`, `by_given`, `scope_of`, index update) | 0.2% | 1.1% | 0.3% | 20.8% |
| memory fill and copy (loader's own) | 6.9% | 7.9% | 1.8% | 3.3% |
| self-relocation of ld.so | 2.4% | 1.6% | 0.3% | - |
| program and libc.so.6 (not the loader) | 0.2% | 13.8% | 17.0% | ~2% |

Top functions of the 52-`dlopen` process (share of the loader's samples): `Verdefs::has_hashed` 14.6%,
`Dynamic::once` 9.3%, `quick_target` 8.8%, `load_set` 7.1%, `pass1` 5.5%, `Vernauxes::next` 4.7%,
`hashed_string` 4.3%, `by_soname` 2.7%, `scope_of` 2.3%, `index::update` 1.9%, `symbol_count` 1.5%, `by_given`
1.2%. The functions of findings 2 and 3 add up to about 35% of it. That is an upper bound for the re-checks, since
some of their calls serve the new objects.

Faults: libniji's +18 (bare) and +50 (`ls`) agree with the map in WL-KITS-RED-CAUSES G1b. The touchers are
relocation stores through `ProcImage` into relocated data, `link`'s stack, `fill_sse2`, and the C library's early
start. DYN-START-FAULTS-REST owns them. The first `dlsym`'s +11 faults fit finding 1, a new `StartScope` mapping
plus the views read again, but were not profiled separately.

### 2.3 What the numbers say

* **Small starts.** V and P together (~100k) exceed libniji's whole gap to the reference (+79k) on the bare start.
  They are the per-start re-derivations of finding 6. LD-START-TABLE-WALKS covers V. **No queued story covers P**,
  which is the largest phase of `ls --version` (~160k of the 299k gap).
* **Large C++ and Python-embedding starts.** B dominates (vim 60%, ~12.8M) and is duplicates. LD-SYMBOL-INDEX-MEMO
  (running) is the right fix; LOADER-SYMBOL-CACHE estimates vim at ~10M after it.
* **`dlopen`-heavy processes.** Findings 2 and 3 (re-checks and scans over the objects already loaded) are about a
  third of the loader. They are absent from every queued story.
* **Cross-object duplicates are small.** The same `name@version` named by several objects makes 15% of the
  per-object-distinct references for `ls`, 32% for vim and 7% for python3. After the per-index memo, a cross-object
  memo would save at most that share of the remaining distinct lookups. For vim that is ~530 references × ~1,000
  instructions ≈ 0.5M of 21M (2.5%).

## 3. The design question

Is there one structure under the entry points that would close the gaps together, as a shared reduction and kernel
set would for libm? Candidates examined:

* **One lookup engine.** Already there (D-27.77, D-27.96): start, `dlopen` and `dlsym` call the same walk. Nothing
  to unify.
* **A different relocation order** (all references to one name bound together across objects). The cross-object
  duplicate counts in 2.3 cap the gain at ~2.5% of vim and less elsewhere. It would also need a name-keyed table,
  which D-27.77 and D-27.96 rejected on cost. Rejected.
* **A per-start index of every export** (D-27.77 (B), D-27.96 (B), LOADER-SYMBOL-CACHE O3). Rejected again; nothing
  new changes the arithmetic.
* **A persistent cross-process resolution cache** (LOADER-SYMBOL-CACHE O4). Unchanged: a later, optional experiment
  per the owner's 12-09 words, to be justified by measurement after the in-process steps.
* **A per-object record derived once** (design A below). This is the structure the evidence points at: findings 1-6
  are all "the same fact derived again", and the memos that exist are partial records with short lifetimes.

## 4. Proposed design

### A. The loaded-object record (in-process; no new input, no new trust boundary)

One record per loaded object, built once when the object is mapped (at start or by `dlopen`) and kept until it is
unloaded. Every entry point reads it.

1. **The views.** `Obj` and `symbols::Object` are written by `link` straight into persistent records, not stack
   tables. `adopt_start`/`start_scope` then take them over without reading the image again (finding 1). The address
   space stays bounded as D-27.109 requires: start records are sized for `n` objects, not for `CAP`.
2. **Identity.** Each record keeps the object's `DT_SONAME` and given name (slices into its mapped string table) and
   its file id, so `by_soname`, `by_given`, `provider` and the start's `DT_NEEDED` match compare stored slices
   instead of re-reading the dynamic array (finding 3, and part of finding 2's `Dynamic::once`).
3. **Version bindings.** The version check runs once per **new** object (finding 2). It records, for each version
   index the object's `versym` uses, the provider object and that provider's definition index. Binding then
   compares integers from the record. This replaces `Wants`/`fill_wants` and `VersionMemo` with a table that has no
   64-index cap and is filled once (finding 4). The stored indices stay valid only if a `dlclose` can never unload
   a provider of an object that stays loaded. The unload's live set (`live_set`, dlopen.rs:1866) is meant to keep
   an object's dependencies, but this report did not verify it. The story must prove it with a test.
4. **Validation facts.** The symbol count, the quick-walk flag and the highest version index are computed once per
   object per process into the record (finding 6). LD-START-TABLE-WALKS decides how cheaply (see decision 2).
5. **Deferred entries.** Pass 1 records the positions of the entries it deferred, so pass 2 visits only those
   (finding 5).
6. **Room for later.** The per-symbol-index memo of LD-SYMBOL-INDEX-MEMO can later move from the pass into the
   record when DL-20 needs it: a lazy `JUMP_SLOT` fixup then reads the record by symbol index. That decision belongs
   to DL-20 (decision 3).

**Expected effect** (estimates from 2.1-2.2; a story measures them):
* first `dlsym` or `dlopen`: -47k instructions and -11 faults, back to the reference's +0.9k order;
* each `dlopen`: the old-object re-checks and scans removed, up to about a third of a `dlopen`-heavy process's
  loader time (up to ~10M of the 52-library row's 31.3M);
* the start: small, mainly from points 2 and 3. Most of the start's V and P gains belong to LD-START-TABLE-WALKS and
  decision 4.

**Cost and risk.** Memory: a few hundred bytes per object, plus one version entry per required version. Most of the
change is in dlopen.rs (`adopt_start`, `load_set`) and in reloc.rs's version path. Every answer stays the exact
walk's, so the existing loader tests and the D-27.96 equivalence tests apply unchanged. The plants are a stale
record entry (a wrong provider index, a stale `DT_SONAME` slice after an unload) that the tests must catch.

### B. Build-time facts for libniji's own objects (option inside LD-START-TABLE-WALKS)

libc.so.6 and ld.so come from the same build, and ld.so already refuses a libc.so.6 whose build tag differs
(link.rs:361-366, D-27.22). `cargo xtask so` could write libc.so.6's validation facts (point A.4) into a note. ld.so
would take them on a tag match and keep every read bounds-checked (safe code). Gain: libc.so.6's share of V, most of
the bare start's ~53k. Trust: the file is already trusted to run code in every process, and the tag is a key, not an
integrity check. Under the owner's file-trust rule, the facts must stay cheap to check against the bytes they
describe (for example: the note gives the chain end, and the loader checks one bucket and one chain word instead of
all 2,053 buckets). Prefer the per-process computation if it gets within a few thousand instructions.

### C. ELF view parse and checks (new; measurement first)

P is ~47k of a bare start and ~160k of `ls --version`. No story owns it. The functions are the image view's
per-segment span checks and the dynamic-array readers (`Dynamic::once` scans the array per tag). A story should
count, per object, how many times each table is located and checked during one start, then parse each object once
into the record (A.1) with the tags read in one scan (`Tags`, already used by `Object::new`).

## 5. How this sits with the queued stories

| story | status | relation to this design |
|---|---|---|
| LD-SYMBOL-INDEX-MEMO | running | Unchanged; per pass as briefed. Its slots are the seed of A.6. |
| LD-START-TABLE-WALKS | queued | Should put its facts in the record (A.4) and weigh option B. Its target, V, is ~53k of the bare start. |
| DYN-START-FAULTS-REST | queued (after table walks) | Independent (stack depth, relocated pages). A.1 moves the views off `link`'s stack, which may help its stack faults; it should measure that. |
| DL-20 lazy binding | phase plan | Builds on A.3 and A.6; decision 3. |
| LOADER-SYMBOL-CACHE-EXPERIMENT (O4) | later, optional | Unchanged; its gain estimate is taken after A and the queued stories. |

Proposed new stories (not written as briefs here):
* **LOADER-OBJECT-RECORD** (M-L): A.1-A.3 and A.5. Proof: the bare start + `dlsym` row at most +2k over the bare
  start; `dlopen` rows 1/8/16/32/52 against today; no start row slower.
* **LD-ELF-VIEW-ONCE** (M): C. Proof: the bare start and `ls --version` P share halved; no row slower.

## 6. Decisions for the owner

1. **Adopt the per-object record as the loader's model?** (a) Yes, as LOADER-OBJECT-RECORD after LD-SYMBOL-INDEX-MEMO
   lands; (b) only the `dlopen` part (version check per new object, stored names), with no handover of the start's
   views; (c) no. **Recommend (a).** (b) leaves finding 1, the 47k first-`dlsym` cost. A program that `dlopen`s
   once pays that cost on every run.
2. **libc.so.6's table facts: per process, or written at build time?** (a) Per process, once per object, as cheaply
   as LD-START-TABLE-WALKS can make it; (b) a build-time note taken under the build-tag match, with a cheap check of
   what is used; (c) both. **Recommend (a) first; (b) only if (a) leaves more than ~10k per start.** (b) is a small
   new trust input in a file that is already trusted.
3. **How long the per-symbol-index memo lives.** (a) One relocation pass (as briefed); (b) the object's lifetime,
   serving DL-20's lazy fixups (8 bytes per dynamic symbol per object kept). **Recommend (a) now; decide (b) with
   DL-20.**
4. **Brief LD-ELF-VIEW-ONCE** (design C, measurement first)? **Recommend yes.** It is the largest phase of a small
   start that no story owns.
5. **A cross-object name memo or a by-name relocation order?** **Recommend no.** At most 2.5% of vim is measured to
   be at stake.
6. **The persistent cache (O4).** No change to the 12-09 position: later and optional, measured after 1-4.
