# safe-statics (SAFE-STATIC-CHECK)

Branch `task/safe-static-check-2` (continues `task/safe-static-check`), merged with `origin/next` (head: see the hand-back).

## What is in force

- D-X.230: a `safe` extern static must name an object of the declared type's size; an address marker (label,
  `--defsym`, linker-script symbol) is declared without `safe` and used only through `&raw const`.
- `cargo xtask safe-statics` (`xtask/src/safe_statics.rs`): a `static` check, so precheck runs it. It compiles the
  csys sources (machine `.S`, adapter `.c`) that mention a declared symbol, plus the tag object (`so::tag_object`),
  and reads `readelf -sW`. `cargo xtask so` runs the same rule on the built `libc.a`, `libc.so.6` and `ld.so`
  (after `check_products_tag`). `cargo xtask safe-statics <file>...` checks the files you name.
- `niji_classed_page0` is no longer `safe`, and `classed::page0_addr` uses `&raw const`.

## The 29 declarations on next 1ff4cfa16 (step 1)

| Declaration | Defined by | Type and size | Verdict |
|---|---|---|---|
| `LOADER_BUILD_TAG` (`__niji_build_tag`), arch/mod.rs:60 | `so::tag_object` (ld.so, libc.so.6) | OBJECT 64 = `[u8; TAG_LEN]` | object |
| `niji_machine_fold_limit`, `chr_limit`, `fill_erms_from`, `set_mid`, `cmp_wide`, `cmp_low`, `cmp_mid`, `cmp_long`, `cmp_sse`, `cmp_sse_null`, `move_long`, `move_span` (12) | fold.S | OBJECT 8 = AtomicUsize | object |
| `niji_machine_avx2` | fold.S | OBJECT 1 = AtomicBool | object |
| `niji_classed_page0` | fold.S, a `.text` label | NOTYPE 0 | **marker**: `safe` dropped |
| `niji_machine_aio_used`, `owned`, `cancel_live` (3) | points.S | OBJECT 1 = AtomicBool | object |
| `environ`, `program_invocation_name`, `program_invocation_short_name`, `__libc_stack_end` (4) | adapter/runtime.c | pointer, 8 | object |
| `__tzname` | runtime.c | `char *[2]`, 16 | object |
| `__timezone`, `__daylight` | runtime.c | `long` 8, `int` 4 | object |
| `argp_program_version`, `argp_program_version_hook`, `argp_program_bug_address`, `argp_err_exit_status` (4) | runtime.c | 8, 8, 8, `int` 4 | object |

In test builds, `environ`, the program names and argp still reach the host C library's objects (D-2.1). The check
reads libniji's objects only.

## Open questions and limits

- The static reader compiles only csys sources. An object that Rust defines and a `safe static` names would be
  reported as "no object defines" until its source is added to `safe_statics::sources`. No such declaration exists
  today.
- No plant covers the removal of the `so` hook (`crate::safe_statics::check_products`). It would need a product
  build per plant, and the `static` reader enforces the same rule before any build.
- STATIC-MALLOC-REALLOC-KEY-4 (`REALLOC_OWN`, an absolute symbol): once it lands without `safe`, this check passes.
  If it lands with `safe`, the static reader fails it ("names a symbol no object defines"), and so does `so`
  ("absolute symbol").

## State (end of refresh leg 2: hand-back)

- Code is final at 1da5039bf. Later commits touch only `handoff/`: the plants file (a31a29c87, 252562cf2) and these notes.
- Gate `shiki:safe-static-check-gate` (direct tier) on 1da5039bf: rc 0, `affected: ok`. Its one WARN is a near-edge
  COUNT row this branch does not touch (`init_short_programs_stay_within_their_page_fault_bounds`, 345 of 345).
- Plants `shiki:safe-static-check-plants5` on 252562cf2: 7 CAUGHT, 0 SURVIVED, 0 WARN. Earlier plants runs are
  superseded: plants4 had `defsym-marker-safe` WARN-NO-MSG because the mutant line ended in a trailing `//` comment,
  and the reader requires a declaration line to end in `;` ("must fit on one line"). 252562cf2 drops that comment.
  The plant is caught by the `so` hook in the plants' product build, with the same message the static reader gives.
- Labels `SAFE-STATIC-CHECK-gate`/`-plants` (refused: upper case) and `safe-static-check-plants3` (unsynced tree,
  killed) are not evidence.
- Next: none. Hand-back COMPLETE with JOBS: safe-static-check-gate, safe-static-check-plants5.

## SAFE-STATIC-CHECK-2 (CI merge conflict)

- Merged `origin/next` (merge commit b69b760c7). The one conflict was `static_list()` in `xtask/src/main.rs`: next
  added `measure-sites`, this branch `safe-statics`, each growing the array to 48. Both kept, array now 49. No
  other code changed; the plants above still describe the story's code.
- On the merged head: `cargo xtask static` and `cargo xtask clippy` clean (`safe-statics: 28 ... of their size`).
- Gate `keke:safe-static-check-2-gate` (direct tier) on b69b760c7: rc 0, `affected: ok`; two near-edge COUNT WARNs on
  page-fault rows this branch does not touch (fork child 715 of 715, short programs 345 of 345).
- Next: none.

## SO-CACHE-SAFE-STATICS (the products cache is stored again)

- Branch `task/so-cache-safe-statics` from origin/next 4a90a3e8e; code commit 19492bcf0, later commits only `handoff/`.
- `safe_statics::decls` reads only the `crates/` Rust sources `so_cache::in_key` accepts (the same function, not a
  copy), so the `so` hook no longer opens `tests/` sources and the build may store its product cache entry.
  Declarations found: 28 before and after (no `safe static` lives outside `crates/*/src`).
- Test `safe_statics::tests::declarations_outside_the_product_cache_key_are_not_read`; plant `unfiltered-walk`
  (`mei:so-cache-safe-statics-plants`) CAUGHT.
- `mei:so-cache-safe-statics-counts` on 19492bcf0: run 1 was not stored, because the plants job copied the role tree
  while run 1's read watcher (which sees every process) was running (11622 reads, README.md and so on). Run 2 (no other
  job) stored the entry: `product cache stored 75a2de83... (1693 products)`, 135 s. Hit: `mei:so-cache-safe-statics-counts2` on 149ba5bbd, `product cache hit 75a2de83...` in 2 s. Gate `mei:so-cache-safe-statics-gate`: `affected: ok`.
- Do not redo: never run a plants job, or any other job that reads the tree, on the role during a products build that
  must store; the watcher records the reads of every process.

## SO-CACHE-SAFE-STATICS-2 (review CR-SO-CACHE-SAFE-STATICS-R1, two blocking items)

- Branch `task/so-cache-safe-statics-2` (stacked on `task/so-cache-safe-statics` 9fab4770c); code commit cae28c935,
  later commits only `handoff/`.
- Scope (coordinator ruling: the narrower scope is correct): the module doc, the `safe-statics` row of xtask's
  command table and D-X.230 (`records/decisions/D-X/D-X.230.toml`; the train regenerates the view) now say the check
  covers the product sources, the `crates/` Rust files `so_cache::in_key` accepts. The one shared walk is kept.
- Test `declarations_outside_the_product_cache_key_are_not_read`: each excluded file ends in an invalid UTF-8 byte, so
  opening one makes `decls` fail ("a file outside the key was read"). Its doc comment now says crate `a` is no product
  crate (a product crate's `src/tests/` is in the key and is read).
- Plants `shiki:so-cache-safe-statics-2-plants` (`handoff/SO-CACHE-SAFE-STATICS-2-plants.txt`): `unfiltered-walk` and
  `read-before-filter` (reads each file, then filters) both CAUGHT by that message.
- Gate `shiki:so-cache-safe-statics-2-gate` on cae28c935: rc 0, `affected: ok`, 918 passed; one near-edge WARN on
  layout window bin 0 (64492 of 64512 bytes), not touched here. Its products build was not stored: the plants job
  copied the tree during it (2160 reads outside the key, README.md, bench/...). This is the watcher effect noted above.
- Counts `shiki:so-cache-safe-statics-2-counts` (alone on the role, `NIJI_SO_READS=strict`, so a read outside the key
  would be a build error): `product cache stored 828c11b1... (1693 products)`, so/total 220.3 s; then
  `product cache hit 828c11b1...`, so/total 2.5 s. 28 declarations in the products.
- Not done (non-blocking review notes): the walk still lists `tests/`/`target/` directories before it filters file by
  file and follows symlinks (`is_dir`); `compat::defined_names` keeps its own copy of the tests/target rule.
- Next: none.
