# LDSO-PANIC-RELOC: closed as a findings-only no-op (premise false for the shipped ld.so)

**State:** branch `task/ldso-panic-reloc` from origin/next 913761575. No product code changed. The coordinator
closed the story after challenge #9285 (note of 2026-12-08T12:01Z): "close it ... findings-only NO-OP ... no
fat-LTO-for-fast story either".

## Findings (keke, Zen 1, release products: `NIJI_FULL_PROFILE=1 cargo xtask so` on next 913761575)

* `ld-linux-x86-64.so.2` (release): `.relr.dyn` 11 words, **240 offsets** (not 415); `.rela.dyn` empty.
* Every relocated word was classified by its target (script below): **173** are `(ptr, len)` string slices in
  `.data.rel.ro` pointing into `.rodata` (loader error messages such as "ld.so: the TLS area is too large",
  "dlclose: invalid handle", and the errno-name table EPERM, ENOENT, ...), **55** are `.got` entries, **12** are
  other `.data.rel.ro` words (vtable or function-pointer words). **0** point at a panic `Location`: no
  relocated word's target is a `.rs` file name (the `.rs` names in the file are line-table file names in debug
  sections, not loaded data).
* Why there are none: ld.so's `#[panic_handler]` (`niji_boundary::ld::panicked`) ignores `PanicInfo` and writes
  a fixed "ld.so: internal error" and status 127, so fat LTO removes every `Location` as dead. So there is
  nothing to remove from the shipped loader, and a forced panic shows no location today (it never did).
* The 415 / 113 figures were not reproduced. They presumably describe the `fast` profile (thin LTO: the
  handler is not inlined across crates, so the `Location` arguments stay). That profile is for tests only and
  never ships. A fast build to confirm was started and then killed on the coordinator's note (not measured).
* The premise's bounds cannot move with this change: `cbench_startup/startup_instr_c` counts a **static** program
  (`bench/c/cbench_startup.c`; the `instr_limits.tsv` note compares libniji static with glibc dynamic), so ld.so
  never runs in it. `EMPTY_CALLS` / `THREE_CALLS` / `CLOCK_CALLS` (25/52/25) are system-call counts. The only
  bound loader self-relocation can move is `DYN_START_RATIO` (hot_text_bounds.tsv), and with release ld.so
  having no `Location` words, only that bound's fast column could gain.
* Cost per RELR offset: an estimate from reading `crates/ld/src/boot.rs` (`relr` -> `Writer::add_bits` ->
  in-place `Memory::add_bits`: per set bit about tzcnt, load-add-store, clear lowest bit, branch), about 4-5
  user instructions, not ~50. **Not measured.**

## Tools (scratch, not in the tree)

`relr_classes.py` / `targets.py`: decode `.relr.dyn`, read each relocated record, classify the target
(Location = (ptr to a `.rs` name, len, u32 line, u32 col); string slice; other). Rebuilding them is a
15-minute job if a later story needs the per-class counts again.

## Do not redo

* Looking for panic-`Location` relocations in the release loader: there are none.
* A fat-LTO (or inlined-handler) change for the fast ld.so only: refused by the coordinator (it only helps a
  test metric; users gain nothing).

## Next step

None for this story. If start-up headroom is still wanted: `startup_instr_c` is the static start
(runtime::start: D-3.27's two reads and D-22.31's `prlimit64` are its recent growth), and the release loader's
RELR is only 240 offsets (~1k instructions by the estimate above).
