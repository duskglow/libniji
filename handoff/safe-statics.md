# safe-statics (SAFE-STATIC-CHECK)

Branch `task/safe-static-check`, single commit on `origin/next` 1ff4cfa16 (head: see the hand-back).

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

## Next step

None for this story once the gate and plants are green.
