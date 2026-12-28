//! `cargo xtask <command>`: project tooling.
//!
//! | Command        | What it does |
//! |----------------|--------------|
//! | `stubs`        | Parse `glibc-functional-spec.md`; (re)generate pending test stubs per clause, per exported symbol and per kernel primitive; write `spec/clauses.tsv`, `spec/symbols.tsv`, `spec/primitives.tsv`. Files that already contain specified tests are never overwritten; instead their coverage of the spec is checked. |
//! | `trace`        | Clause traceability: every test, every row of `docs/differences-from-glibc.md` and every behaviour document names the clause IDs it bears on (or says why it has none), and every clause ID named exists in `spec/clauses.tsv`. Also run by `stubs` and `test`. `trace --untested [--out F]` is report only (never fails): every clause no test names, by section, with counts. |
//! | `symgap`       | Report the ABI names glibc's installed `libc.a` defines and libniji's does not, apart from those phases 14 and 15 own (report only). Also run by `test`. |
//! | `register`     | Check the saturation register layout (`docs/saturation-register.md` index, one file per section in `docs/saturation/`: section numbers unique (gaps allowed), headings, row ids unique across the SR records and the hand-written sections; the index is a generated view); also part of `static`. |
//! | `records-gen`  | Render the generated views of `records/views.toml` (decision tables, `docs/compat-flags.md`, the saturation index and sections 1-7) from the records, and `spec/abi/PROVENANCE` from `spec/abi/provenance.d/` and the tables' counts (D-X.172), into `target/records-views/<view path>` (read them there: the tracked views are train-owned and stay untouched, D-X.59); `NIJI_TRAIN=1` or `--in-place` writes in place (the train); `--check` names each stale tracked view. Also part of `static` (advisory on a story branch, fatal under `NIJI_TRAIN=1`). |
//! | `records`      | `records check` validates every record (also part of `static`); `records fmt [--check]` rewrites them canonically; `records new <kind> <id>` writes a skeleton under an id `ops reserve` issued to your story (listed in the role's `.issued`; D-X.55). |
//! | `compat-plan`  | Check that `spec/abi/compat-plan.tsv` (the phase-15 dispatch table: kind, owning story and D-row of every compat version) matches the `compat` rows of `spec/abi/versions.tsv` row for row; also part of `static`. |
//! | `symcov`       | Report every name and version of `spec/abi/versions.tsv` (all libraries) that `target/niji` does not define, grouped by library, version class and owning phase or milestone; `--tsv <file>` writes the per-name table (report only). |
//! | `status`       | Pending versus specified tests, per spec section, then the schedule report (`spec/schedule.tsv`: the owner of the pending tests). `--schedule` lists each pending test with its owner and fails when one belongs to a finished phase, a track not started or past its join point, or nobody. |
//! | `purity`       | Reject logic in the POSIX translation layer (implementation-plan.md §8.2). |
//! | `unsafe-audit` | Enforce the unsafe policy: none outside niji-boundary; five documented categories inside it, inline assembly only in the tb-field site (plan §2.1). |
//! | `csys-gen`     | Generate the C layer's syscall wrappers and their Rust declarations from `csys/syscalls.tsv` (K5); `--check` fails if stale. |
//! | `abi-gen`      | Generate `niji_abi::layout` and the Appendix C layout tests from `spec/abi/layouts.tsv`; `--check` fails if stale. |
//! | `locale-sources <dir>` | Write the locale sources generated from Unicode CLDR (`spec/cldr`) and the probe of the reference's locales (`spec/locale-probe`: every category after `LC_COLLATE`, `LC_CTYPE`'s differences from en_US's, and the names CLDR lacks), their shared files and `SUPPORTED` into `<dir>` (D-31.27). |
//! | `unicode-gen`  | Generate the Unicode tables (`crates/core/src/unicode/tables.rs`) from `spec/unicode/15.1.0` (D-5.4); `--check` fails if stale. |
//! | `encodings-gen` | Generate the built-in multi-byte `iconv` codecs' tables (`crates/core/src/iconv/jis_tables.rs`) from the WHATWG Encoding Standard indexes in `spec/encoding/whatwg`; `--check` fails if stale. |
//! | `errno-gen`   | Generate the kernel error numbers and their pooled names (`crates/kernel/src/errno_list.rs`) from the Linux UAPI headers under `--uapi <dir>` (default: their pinned copies in `spec/errno`); `--check` fails if stale. |
//! | `headers-gen`  | Generate libniji's C headers (`libc-include/`) from the templates `headers/*.h.in` and the `spec/abi` tables (plan/headers.md 2.4; `--check` runs in `static`); `--check` fails if stale or a table fact does not fit. `--out DIR` writes the headers below DIR only (no `libc-include/`, no abi-gen), for probing the templates as they are.
//! | `native-gen`   | Generate the native C ABI's header (`include/niji/native.h`) from `spec/abi/native.tsv` (D-X.10); `--check` fails if stale or if the exports differ from the table. |
//! | `compat-gen`   | Generate `csys/src/machine/compat_aliases.S` and `crates/libm-so/compat_aliases.S`, the `.symver` stubs of libc.so.6's and libm.so.6's compat versions, from `spec/abi/versions.tsv` and `spec/abi/compat-plan.tsv`; `--check` fails if stale. |
//! | `locale-gen`   | Generate the built-in locales' `nl_langinfo` items (`crates/core/src/locale/builtin_items.rs`) from `spec/abi/langinfo.tsv` (D-7.10); `--check` fails if stale. |
//! | `math-gen`     | Generate the math exports (`crates/boundary/src/posix/s10_math_gen.rs`) and their C forwarders (`csys/src/adapter/math_*.c`) from `crates/boundary/src/posix/s10_math.tsv` and spec Appendix C (D-10.7); `--check` fails if stale. |
//! | `mathcmp`      | Compare glibc and libniji on one math function and format, bit for bit, and classify each result against the test oracle (D-10.3; `crates/mathtools`). |
//! | `remez`        | The minimax (Remez) fitting tool: generate or `--check` the coefficient files of `crates/math/fits/*.fit` (D-10.3). |
//! | `tables`       | Generate or `--check` the elementary functions' constant tables, one `@generated` file per family in `crates/math/src/coeffs/` (D-10.3); also regenerates or checks `crates/math/KERNELS.md` (`kernel-index`, which writes it the same way). |
//! | `kernel-index` | Generate or `--check` `crates/math/KERNELS.md`, the one-page index of the libm fast-tier kernels (file:line, signature, doc tags). Train-owned: written to `target/records-views/crates/math/KERNELS.md` unless `NIJI_TRAIN=1` or `--in-place` (D-X.59). |

//! | `bench`        | Run the release-mode benchmarks and check `bench/budgets.tsv` (rule P6); `ratio_host` rows are gated on the median libniji/glibc ratio against the limit for this CPU model in `bench/host_limits.tsv` (`--runs N`, default 5 rounds; `--build-only` builds everything and stops, `--no-build` measures only and fails on a missing or stale program (the timing-lock split of `vm_bench.sh`), `BENCH_SETTLE_SECS` (default 12) idles before the first round; `--only a,b` runs just those benchmarks and says PARTIAL BENCH, not a merge bench); a CPU without entries is reported, not gated. Counted runs (`--counters`, `--count-runs N`; made whenever a selected row has an instruction limit in `bench/instr_limits.tsv`): `--counters-only` runs no timing round and checks the instruction limits, count spread, and a non-empty table as a timed run does; `--time-only a,b` (implies `--counters-only`) times those selected benchmarks alone and judges their rows; `--niji-only` counts libniji only (no glibc counted run, ratio columns `-`; refused on a cycles CPU with timed ratio_host rows). With `--compare [--runs N] [<cbench>...]` (rule P10 (9); names are checked against `bench/c/*.c` before anything is built; `--compare` has no row filter: `--rows`/`--affected` are plain-`bench` only): build each C benchmark (default `cbench_opt`) against the products and against the host C library (dynamic and static), run them alternately N times after a discarded warm-up run (default 5), and print medians with min and max and the same-run ratio; no budgets are checked. Measurement columns: `--v3` (archive built with `-Ctarget-cpu=x86-64-v3`), `--sorted` (libniji linked with `--sort-section=name`: layout effect), `--counters` (per-row aggregate perf counters, `CBENCH_COUNTERS=1`; the summary table shows instr/op for libniji and glibc and the ratio); all columns in `target/niji/bench/measure.tsv`. `--stress env,path,fds,names,locale,deep,threads` (or `all`): advisory runs of the C benchmarks in a large environment (2,000 extra variables, a 200-directory `PATH`, 10,000 open descriptors; `names`: 50,000 users and groups, `locale`: 500 more names in the locale archive, both through an unprivileged user and mount namespace; `deep`: the fstree rows 64 directories down; `threads`: 64 idle threads), normally with `--counters-only`, compared with the same command without `--stress` to find costs that grow with the environment; limits are not set for it. |
//! | `csys-audit`   | Enforce the C syscall layer's rules: single-statement wrappers, freestanding, assembly only in machine/ (plan §2.5). |
//! | `env-audit`    | Reject an in-process `setenv`/`putenv`/`unsetenv`/`clearenv` in a test binary that also starts processes, unless it runs in `in_child`/`alone` or carries `// env-ok: <why>` (the library's `environ` is the process's). |
//! | `opaque-audit` | Reject a direct call to an exported allocator-family name (`malloc`, `free`, ...) in a test file unless it goes through `selftest::opaque` or the file says `// opaque-ok: <why>` (LLVM folds those names at opt-level >= 1); and a test file linking `niji_boundary` that calls any LLVM-builtin libc name (`labs`, `strlen`, `fabs`, ...) directly unless it is `#![no_builtins]`. |
//! | `crash-audit`  | Reject a test that expects a core-dumping signal (`.signal(), Some(6)`, `Signaled(SIGABRT)`, C expected-signal markers, `WTERMSIG(st) == SIGSEGV`) without as many `expect_crash` helper calls (`selftest::expect_crash`/`in_child_quiet`, `conformance/c/expect_crash.h`) unless the file says `dump-ok: <why>` (no core handler per deliberate crash). |
//! | `test`         | policy checks, the workspace tests (internal + translation suites; under cargo-nextest when installed, `NIJI_NO_NEXTEST=1` for `cargo test`, see `nextest.rs`), then the C conformance suite, `native` and `rust-dylib`. The math accuracy sweeps skip a shard whose complete input key matches its last green run (prints `verdict cached: <name> <key>`; records in `target/test-verdicts/`, D-10.57); `NIJI_NO_VERDICT_CACHE=1` runs every shard (the nightly and release runs). Each step prints `step: <name> <seconds>s` as it ends and the run ends with `step-summary:` lines, slowest first, and `step-total:` (`steptime.rs`; `affected --run` does the same when it escalates to FULL). |
//! | `ctest`        | Only the C conformance suite (`conformance/run.sh`). |
//! | `nextest`      | `cargo nextest run <args>` with the summary lines of a `cargo test` log added (`nextest.rs`); `affected --run` runs its tests through it. |
//! | `affected`     | Run only the tests a change can affect (conservative selection; see `affected.rs`): `--list` prints the selection with a reason per item, `--run` runs it and prints a summary; one of the two is required (without either: the one-line usage, exit 2); `--base <ref>` (default `origin/main`), `--files <path>...` instead of the git query. Escalates to the full gate for `csys/`, `crates/abi`, build and generated files. The full gate still runs once at merge. |
//! | `so`           | Build the products: `libc.a`, `libc.so.6` (version script from Appendix C.3 and the native C ABI's nodes, D-X.10) and `niji-crt1.o` in `target/niji` (never on Cargo's library path). Built with `[profile.fast]` (thin LTO, 16 codegen units) for tests and iteration; `NIJI_FULL_PROFILE=1` uses the shipped `release` profile (fat LTO). `bench` always builds `release` and refuses fast products (`target/niji/.profile` records which). |
//! | `repro`        | The products must not depend on the build directory: builds them in two fresh source copies under `target/repro` (`--dir <base>` elsewhere; not `/dev/shm` under `~/bin/gate`) with the `fast` profile (`--release`: the shipped one) and compares every file of `target/niji`: whole files, then ELF sections (archive members too), accepting differences in `.symtab`/`.strtab` only. Fails naming the first differing file, member and section (`repro.rs`). A nightly job, not part of the gate. |
//! | `native`       | The native Rust interface (D-X.10): `niji-native` with each feature on its own (clippy, unit tests); its static example built against `libc.a` and run, its dynamic example built against `libc.so.6` and checked with `readelf`. |
//! | `fuzz`         | The fuzz harnesses of `fuzz/` (a workspace of its own, nightly, libFuzzer through `cargo fuzz`): `--list`; `<target> --time <minutes>` (or `--all`) runs in chunks resuming from the corpus outside the repository (`~/niji-fuzz-corpus`); `--repro`, `--tmin <file>`, `--cmin` for triage (implementation-plan.md §4.5). |
//! | `bench-rows`   | The bench rows a change can move plus the sentinel rows (`bench/sentinels.tsv`), for a TARGETED bench (`benchrows.rs`): `--base <ref>` / `--range <a>..<b>` / `--files <p>,...`, `--out <file>` for `bench --rows-file`. `bench --affected <base>` selects and times only those rows (`bench/c/cbench_rows.h`). FULL for build, link, allocator, startup and harness changes. The full bench on main stays the safety net. |
//! | `startup-pair` | The static start-up rows of `cbench_startup`, base tree against head tree, judged at one read-only layout (`startpair.rs`, D-X.148): `--base <tree> [--head <tree>] [--runs N] [--rows a,b]`; when the two programs' read-only PT_LOAD counts differ it relinks both with the smallest text pad that makes them agree, notes the layout flip, reports the unpadded pair and judges the padded one. |
//! | `sweep`        | The timing sweep (`sweep.rs`): `run --out <dir> [--only a,b]` in a staged tree runs `bench --no-build --staged --counters` and exits 0 when every selected row was measured and `<dir>/sweep.tsv` written, flagged rows or not (nonzero: the measurement did not finish); `compare --new <class>=<sweep.tsv>... (--old <class>=<sweep.tsv>... \| --old-table <results.md>)` prints the report sections against the previous sweep. |
//! | `long-sweeps`  | The long accuracy sweeps of the workspace, `#[ignore]`d or sized by an environment variable (`longsweeps.rs`): `[--group long\|exhaustive\|count\|all] [--only <test>]... [--list\|--table]` (default `long`) runs each once in release, in its crate's package, by its exact name with its row's environment (the full size), and fails naming each that failed or ran no test. `test` runs the `long` and `count` groups when `NIJI_NO_VERDICT_CACHE=1` (nightly and release); `exhaustive` is a weekly job of its own. `static` checks that every ignored or environment-scaled test under `crates/*/{src,tests}` is a row of the runner (setting every variable its size reads) or of its `NOT_SWEEPS` list. |
//! | `fuzz-check`  | Type-check every fuzz target on the pinned nightly (`cargo check --bins` in `fuzz/`; no fuzzer runtime). Part of `test` and of `affected` when `crates/` or `fuzz/` sources change: the harnesses are a workspace of their own and a library signature change breaks them silently. |
//! | `locks`        | The tracked lock files (`Cargo.lock`, `crates/Cargo.lock`, `fuzz/Cargo.lock`) against their manifests (`locks.rs`): `--check` runs `cargo metadata --locked` per workspace and fails naming each lock cargo would rewrite (a `static` check, `lock-fresh`, preventing stale lock rewrites from escalating `affected --base` to FULL); `--update` lets cargo rewrite them, to commit. |
//! | `rust-dylib`   | The Rust dylib `libniji_rust.so.<abi>` (D-X.10) of a version in `spec/abi/rust-abi.toml` (default: the current one): builds it with that version's pinned rustup toolchain (failing if it is absent), after checking that toolchain's `rustc -vV` against the definition; builds it and a program against it in `target/niji/rust/<abi>`, checks soname, note, `NIJI_RUST_ABI` and `DT_NEEDED` with `readelf`; builds a synthetic second version beside it and checks that both coexist. |
//! | `classed-xref` | The classed pages' XREF bias rule (D-4.53, D-X.34): every out-of-page reference of page 1 addresses page 0's target + 4096, paired in order (an unpaired reference is an error). No file: assemble `csys/src/machine/fold.S` (also a `static` check); `<file>...`: check those archives, objects or linked objects (`so` checks `libc.a` and `libc.so.6`). |
//! | `safe-statics` | Every `safe static` in the product sources (the `crates/` Rust files the product cache key covers) names an object of its declared size (D-X.230): defined, `OBJECT`, not `ABS`, size equal; an address marker (label, `--defsym`) must not be `safe`. No file: compile the csys sources naming a declared symbol and the tag object (also a `static` check); `<file>...`: check those (`so` checks `libc.a`, `libc.so.6`, `ld.so`). |
//! | `jcc-check` | The hot machine assembly keeps every jump off 32-byte boundaries (D-4.67, JCC erratum): no jump or fused compare-and-jump crosses or ends on one, and each section holding one is 32-byte aligned. No file: assemble the files of `crates/boundary/jcc_pad.rs` with its flags (also a `static` check); `<file>...`: check those archives or objects (`so` checks `libc.a`). |
//! | `partial-write` | No libm export's hot path (entry to the first call or return, both builds' branches) merges into an `xmm` register it has not written (D-10.68): `cvtss2sd`, `sqrtsd`, `cvtsi2sd`, register `movss`, ... into an unowned destination chains back-to-back calls. No file: `target/niji/libm.so.6` (also a `static` check when it is built; `so` checks the `libm.so.6` it builds); `<file>...`: those `libm.so.6` files. Prints `function+offset: instruction (why)`. |
//! | `mutants`      | cargo-mutants on the branch's diff of Rust library and xtask sources (`plants/mutants.rs`, `docs/plants.md`): `--dir <new dir> [--base <ref>] [--diff <file>] [--shard k/n] [--timeout <secs>] [--warm <dir>\|--cold] [--list]`; per changed crate, the direct tier's tests that run without the products, in a copy made as the plants make theirs; writes the MISSED and TIMEOUT mutants to `<dir>/survivors.txt` (advice, never a red). |
//! | `plants`       | Run a story's plants from a plants file (`plants.rs`, `docs/plants.md`): `<file> --dir <new RAM dir>` copies the tree there without `target/` (an existing `--dir` is refused), runs `cargo xtask so` and the baseline (failed: exit 2), applies each plant (exactly one site; `.S` plants name their `niji_machine_<fn>:` label), runs its command, restores by writing, and prints CAUGHT / SURVIVED / EQUIVALENT or exit-only / missing-message warnings; any SURVIVED exits 1. `--copies <n>|auto` runs the plants in n tree copies at once (auto: two when the job's RAM holds two), results in the file's order. |
//! | `health`       | Code-health signals per crate (long, branchy and deep functions, copied code, long lines, huge files, allow sites without a reason, untagged tier functions and memo statics, shortcut pairs; reported: unreferenced functions, comment signals, name twins) from the source in seconds (`health.rs`): `--list <signal>` prints the sites, `--json`/`--tsv <file>` write them (`--tsv <file> --check` compares), `--base <ref>` measures `<ref>` too (from `git archive`), prints the per-crate changes and the new or grown sites, then the ratchet's findings (exit 1 when any). Gated by `precheck` (`health`) and `static` (`health-sites`), notes until D-X.233. |
//! | `comment-lint` | Tokenizer-based Comment Rule linter (`comment_lint.rs`); gated by `precheck`. |
//! | `comment-only` | Verify changed Rust, C, asm, and header files differ only in comments (`comment_lint.rs`). |
#![allow(clippy::disallowed_methods)] // a host tool: S8 governs the library crates only

#![forbid(unsafe_code)]

// Every module of xtask, one per file, and their `STATIC_CHECKS` (xtask/build.rs): adding a module or a check edits no
// shared line.
include!(concat!(env!("OUT_DIR"), "/xtask_modules.rs"));
// `COMMANDS`: every command the dispatch in `main` names, read by xtask/build.rs from its arms.
include!(concat!(env!("OUT_DIR"), "/xtask_commands.rs"));

/// Does `cargo xtask <c>` reach a dispatch arm? `c` may carry its arguments (`math-gen --check`): the first word
/// decides. Every table or file that names a command to run checks it here.
pub(crate) fn is_command(c: &str) -> bool {
    c.split_whitespace().next().is_some_and(|w| COMMANDS.contains(&w))
}

/// `cargo xtask help`: the commands and their arguments.
const USAGE: &str = "usage: cargo xtask <stubs [--force] | precheck [--jobs <label>,...] [--head <sha>] [--only <check>,...] | trace [--untested [--out F]] | static | website | clippy | status [--schedule] | symgap | symcov [--tsv <file | compat-plan | register [--check]>] | arch-audit [--list] | health [--json F] [--tsv F [--check]] [--base <ref>] [--list <signal>] | comment-lint [--base <ref>] [--all] [<path>...] | comment-only [--base <ref>] | arch-check | purity | unsafe-audit | csys-audit | env-audit | opaque-audit | crash-audit | csys-gen [--check] | abi-gen [--check] | unicode-gen [--check] | locale-sources <dir> | encodings-gen [--check] | errno-gen [--check] [--uapi <dir>] | locale-gen [--check] | native-gen [--check] | compat-gen [--check] | math-gen [--check] | mathcmp FUNC FMT [opts] (FMT: f32|float|f, f64|double|d, f80|ld|long-double|l, f128|_Float128|q; whole names only) | remez [--check] FIT... | tables [--check] [--in-place] | kernel-index [--check] [--in-place] | codemap [--check] [--in-place] | records-gen [--check [<view path>...]] [--in-place] | records (check | fmt [--check] | new <decision|compat|saturation> <id> [--section S] [--series S] [--story S]) | bench [--runs N] [--only <bench>,...] [--rows <bench>/<row>,... | --rows-file F | --affected <base>] [--build-only | --no-build] [--counters | --counters-only [--time-only <bench>,...]] [--niji-only] [--count-runs N] | bench-rows [--base <ref> | --range <a>..<b> | --files <p>,...] [--out F] | startup-pair --base <tree> [--head <tree>] [--runs N] [--rows a,b] | sweep (run --out <dir> [--only a,b] | compare --new <class>=<tsv>... (--old <class>=<tsv>... | --old-table <md>) [--label L]) [--compare [--runs N] [--v3] [--sorted] [--counters] [--tunables V] [--only a,b | <cbench>...]] (flags may stand anywhere after bench; an unknown --flag is an error; --tunables V, or else a non-empty GLIBC_TUNABLES in the caller's environment, sets it for both sides; the two differing is an error) | fuzz <target> --time <minutes> | fuzz-check | so | ldso-trace --prefix <dir> | test | ctest | nextest <args> | affected (--list | --run) [--base <ref>] [--files <path>...] [--only <names>] [--tier direct|wide|full] [--with-exports] | native | rust-dylib [<abi>] | repro [--release] [--dir <base>] | release-notes [show | check | release --heading <text> [--intro F] [--outro F] [--dry-run]] | transcript (check | record) <file | dir>... [--reference C=PATH] [--niji C=PATH]>";

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// The tree to work on, found at run time: the nearest ancestor of the current directory holding
/// `Cargo.toml` and `xtask/Cargo.toml`. The build-time `CARGO_MANIFEST_DIR` is only the fallback: a
/// binary reused by a copied tree (plant.sh's `<role>-plant`) would otherwise act on the original
/// tree. A staged tree (`bench-stage.manifest`) is a root too; no root at all is an error
/// (`benchstage::find_root`), never the build host's path on another machine.
fn root() -> Result<PathBuf, String> {
    let here = std::env::current_dir().ok();
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(Path::to_path_buf).unwrap_or_default();
    benchstage::find_root(here.as_deref(), &built)
}

fn main() -> ExitCode {
    // ldconfig (argv[0] `ldconfig`) and the namespace helper run in a private root, outside any tree.
    if let Some(code) = transcript::early() {
        return code;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    // No command, or one the dispatch has no arm for: the usage on stderr and a failure, never success, so a gate step
    // or table naming a command xtask does not have is red. `help` asks for the usage: exit 0.
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!("xtask: no command given\n{USAGE}");
        return ExitCode::from(2);
    };
    if matches!(cmd, "help" | "--help" | "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    // The native pass's test runner: a copy of this binary outside any tree,
    // run in each test's directory; it needs no tree.
    if cmd == pass2::EXEC_CMD {
        eprintln!("{}", pass2::exec(&args[1..]));
        return ExitCode::from(2);
    }
    if !is_command(cmd) {
        eprintln!("xtask: unknown command `{cmd}`\n{USAGE}");
        return ExitCode::from(2);
    }
    let root = match root() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("xtask {cmd}: {e}");
            return ExitCode::from(2);
        }
    };
    let result = match cmd {
        "stubs" => spec::stubs(&root, args.iter().any(|a| a == "--force")),
        "status" => status::run(&root, args.iter().any(|a| a == "--schedule")),
        "symgap" => symgap::run(&root),
        "symcov" => symcov::run(&root, &args[1..]),
        "trace" if args.iter().any(|a| a == "--untested") => trace::untested(&root, args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).map(Path::new)),
        "trace" => trace::run(&root),
        "static" => static_checks(&root),
        "compat-plan" => compat_plan::check(&root),
        "compat-ids" => compat_ids::check(&root),
        "table-keys" => table_keys::check(&root),
        "visibility" => visibility::check(&root),
        "abi-types" => abi_types::check(&root),
        "abi-versions" => abi_versions::check(&root),
        "abi-prototypes" => abi_prototypes::check(&root),
        "abi-additions" => abi_additions::check(&root),
        "callsites" => callsites::check(&root),
        "mode-reads" => mode_reads::static_check(&root),
        "alloc-grant" => mode_reads::alloc_grant(&root),
        "fork-locks" => forkalloc::fork_locks(&root),
        "register" => register::check(&root),
        "records-gen" if args[1..].iter().any(|a| a == "--check") && args[1..].iter().any(|a| !a.starts_with("--")) => {
            records::check_paths(&root, &args[1..].iter().filter(|a| !a.starts_with("--")).cloned().collect::<Vec<_>>())
        }
        "records-gen" => records::gen_cmd(&root, args[1..].iter().any(|a| a == "--check"), records::in_place_env(&args[1..])),
        "records" => records::cmd(&root, &args[1..]),
        "machine-exports" if args.iter().any(|a| a == "--list") => affected::machine_exports_list(args.iter().skip(1).find(|a| !a.starts_with("--")).map_or(root.as_path(), |d| Path::new(d.as_str()))),
        "machine-exports" => affected::machine_exports_check(&root),
        "clippy" => clippy_gate(&root),
        "arch-audit" => arch::audit(&root, args.iter().any(|a| a == "--list"), &arch_tools()),
        "arch-check" => arch_check(&root),
        "health" => health::run(&root, &args[1..], &health_tools()),
        "comment-lint" => comment_lint::run(&root, &args[1..]),
        "comment-only" => comment_lint::run_only(&root, &args[1..]),
        "purity" => policy::purity(&root),
        "float-casts" => float_casts::static_check(&root),
        "memo-sites" if args.iter().any(|a| a == "--list") => memos::print_rows(&root),
        "memo-sites" => memos::check(&root),
        "measure-sites" => waste::static_check(&root),
        "time-bounds" => time_bounds::check(&root),
        "waste-counts" => waste::main(&root, &args[1..]),
        "unsafe-audit" => policy::unsafe_audit(&root),
        "csys-audit" => policy::csys_audit(&root),
        "env-audit" => policy::env_audit(&root),
        "opaque-audit" => policy::opaque_audit(&root),
        "crash-audit" => policy::crash_audit(&root),
        "reexec-audit" => policy::reexec_audit(&root),
        "lab-names" => labnames::check(&root),
        "website" => website_check(&root),
        "hottext-check" => hottext::static_check(&root),
        "private-paths" => privpaths::check(&root),
        "old-name" => oldname::check(&root),
        "csys-gen" => csys::run(&root, args.iter().any(|a| a == "--check")),
        "abi-gen" => abi::run(&root, args.iter().any(|a| a == "--check")),
        "unicode-gen" => unicode::run(&root, args.iter().any(|a| a == "--check")),
        "encodings-gen" => encodings::run(&root, args.iter().any(|a| a == "--check")),
        "errno-gen" => errno_gen::run(&root, &args[1..]),
        "locale-gen" => langinfo::run(&root, args.iter().any(|a| a == "--check")),
        "native-gen" => native::run(&root, args.iter().any(|a| a == "--check")),
        "headers-gen" => headers::run_args(&root, &args[1..]),
        "locale-sources" => locales::run(&root, &args[1..]),
        "compat-gen" => compat::run(&root, args.iter().any(|a| a == "--check")),
        "math-gen" => math::run(&root, args.iter().any(|a| a == "--check")),
        "mathcmp" => math::run_mathcmp(&root, &args[1..]),
        "remez" => math::run_remez(&root, &args[1..]),
        "tables" => math::run_tables(&root, &args[1..]),
        "kernel-index" => kernel_index::run(&root, args[1..].iter().any(|a| a == "--check"), records::in_place_env(&args[1..])),
        "bench" if args.iter().any(|a| a == "--compare") => bench::compare(&root, &args[1..]),
        "bench" => bench::run(&root, &args[1..]),
        "fuzz" => fuzz::run(&root, &args[1..]),
        "fuzz-check" => fuzz::check(&root),
        "locks" => locks::run(&root, &args[1..]),
        "test" => test_all(&root, &args[1..]),
        "test-pass2" => test_pass2(&root, &args[1..]),
        "test-step" => test_step(&root, &args[1..]),
        "ctest" => ctest(&root),
        "nextest" => products_area::resolve_test_args(&args[1..]).and_then(|a| nextest::run(&std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()), &root, &a)),
        "affected" => return affected::main(&root, &args[1..]),
        "bench-rows" => benchrows::run(&root, &args[1..]),
        "startup-pair" => startpair::run(&root, &args[1..]),
        "sweep" => sweep::run(&root, &args[1..]),
        "long-sweeps" => longsweeps::run(&root, &args[1..]),
        "so" => match (args.get(1).map(String::as_str), args.get(2), args.get(3)) {
            (None, _, _) => so::run_so(&root),
            // Rebuild only these product groups; the others are kept from the finished full build.
            (Some("--products"), Some(set), None) => so::Products::parse(set).and_then(|set| so::run_so_products(&root, &set)),
            _ => Err(format!("so: unexpected arguments {:?} (usage: cargo xtask so [--products <group>,...]; NIJI_FULL_PROFILE=1 for the release profile, NIJI_LAYOUT_TRACE=ungrouped without a tracer)", &args[1..])),
        },
        "ldso-trace" => so::run_ldso_trace(&root, &args[1..]),
        "repro" => repro::run(&root, &args[1..]),
        "native" => native_examples::run_native(&root),
        "rust-dylib" => rust_dylib::run_rust_dylib(&root, args.get(1).map(String::as_str)),
        "mutants" => return plants::mutants::main(&root, &args[1..]),
        "plants" => return plants::main(&root, &args[1..]),
        "precheck" => return precheck::main(&root, &args[1..]),
        "release-notes" => release_notes::run(&root, &args[1..]),
        "transcript" => return transcript::main(&root, &args[1..]),
        "classed-xref" => classed::run(&root, &args[1..]),
        "safe-statics" => safe_statics::run(&root, &args[1..]),
        "codemap" | "codemap-asm" => codemap::run(&root, args.iter().any(|a| a == "--check"), records::in_place_env(&args[1..])),
        "jcc-check" => jcc::run(&root, &args[1..]),
        "partial-write" => partial_write::run(&root, &args[1..]),
        "layout-check" => layout::run(&root, &args[1..]),
        "startup-ro-plan" => startup_ro::dump(&root, &args[1..]),
        // Unreachable: `COMMANDS` is read from these arms and an unlisted command stops above. Kept an error, never
        // success, so a command that reached it could never pass as run.
        _ => Err(format!("no dispatch arm for `{cmd}` (COMMANDS is read from the arms by build.rs)")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask {cmd}: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("cannot run {cmd:?}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{cmd:?} failed: {status}")) }
}

/// `cargo xtask arch-check` (A-2): `cargo check` for aarch64 over the crates that build without
/// csys (the check set in xtask/src/arch.rs).
fn arch_check(root: &Path) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    for args in arch::cross_check_args() {
        run(Command::new(&cargo).current_dir(root).args(&args))?;
    }
    println!("arch-check: ok ({} check-set crates, {})", arch::CHECK_ALL_TARGETS.len() + arch::CHECK_LIB_ONLY.len(), arch::CROSS_TARGET);
    Ok(())
}

/// precheck's `health` check (precheck names no tool module): the base is a git ref, a source directory, or neither
/// (the per-site rules only).
pub(crate) fn health_gate(
    root: &Path,
    base_ref: Option<&str>,
    base_dir: Option<&Path>,
) -> Result<health::Gate, String> {
    let base = base_ref.map(health::Base::Git).or(base_dir.map(health::Base::Dir));
    health::gate(root, base, &health_tools())
}

/// Precheck's `comment-lint` check (precheck names no tool module): base-relative comment linting against a git ref
/// or a synced merge-base source directory.
pub(crate) fn comment_lint_gate(
    root: &Path,
    base_ref: Option<&str>,
    base_dir: Option<&Path>,
) -> Result<comment_lint::Gate, String> {
    comment_lint::gate(root, base_ref, base_dir)
}

/// The policy audits' walker and marked stripper for `health` (audit modules stay leaves).
fn health_tools() -> health::Tools {
    health::Tools { source_files: policy::source_files, strip: policy::strip_marked }
}

fn arch_tools() -> arch::Tools {
    arch::Tools { rust_files: policy::rust_files, strip: policy::strip }
}

/// `cargo xtask static`: the gate's static checks (the first steps of `test`: arch-audit, purity, unsafe-audit,
/// csys-audit, env-audit, opaque-audit, crash-audit, k5 (ffi.rs against niji_csys.h), align, trace, lock-fresh,
/// fuzz-check, compat-probes) in one command; all run (a failure does not hide the next). `~/bin/static-checks` is
/// the same list.
/// `cargo xtask website` (D-X.187): the site's own check. The generator's suite builds the whole
/// site from the tree into a scratch directory, checks every page's title and every internal link and anchor, and
/// tests the checker and the renderer. `affected` selects it, and only it, for a change under the site's directory.
/// The path is joined from parts so this source does not read as a reader of the suite (`names_path`).
fn website_check(root: &Path) -> Result<(), String> {
    let suite = root.join("website").join("test_build.py");
    let st = Command::new("python3").arg("-I").arg(&suite).current_dir(root).status().map_err(|e| format!("python3: {e}"))?;
    if st.success() { Ok(()) } else { Err(format!("{} failed ({st})", suite.display())) }
}

/// Heavy static checks dispatched first so long-running checks do not leave workers idle at the tail.
const HEAVY_STATIC_CHECKS: &[&str] = &[
    "fuzz-check",
    "tables-fresh",
    "lock-fresh",
    "safe-statics",
    "jcc-check",
    "classed-xref",
    "partial-write",
    "health-sites",
    "trace",
    "unsafe-audit",
    "fork-locks",
    "records-gen",
    "records",
    "codemap",
    "lab-names",
    "old-name",
    "private-paths",
    "purity",
    "opaque-audit",
    "measure-sites",
];

fn schedule_order<F>(checks: &[(&str, F)]) -> Vec<usize> {
    let mut order = Vec::with_capacity(checks.len());
    for &heavy in HEAVY_STATIC_CHECKS {
        for (i, (name, _)) in checks.iter().enumerate() {
            if *name == heavy {
                order.push(i);
            }
        }
    }
    for (i, (name, _)) in checks.iter().enumerate() {
        if !HEAVY_STATIC_CHECKS.contains(name) {
            order.push(i);
        }
    }
    order
}

fn static_checks(root: &Path) -> Result<(), String> {
    let checks = static_list();
    let workers = std::thread::available_parallelism().map_or(1, usize::from).min(16);
    repo_cache::with_static_cache(root, || run_static_checks(root, &checks, workers))
}

/// Runs `checks` on `root` across up to `max_workers` threads, scheduling heavy checks first and
/// reporting failures in `checks`'s input order.
fn run_static_checks<F: Fn(&Path) -> Result<(), String> + Sync>(
    root: &Path,
    checks: &[(&str, F)],
    max_workers: usize,
) -> Result<(), String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    if checks.is_empty() {
        return Ok(());
    }
    let order = schedule_order(checks);
    let next = AtomicUsize::new(0);
    let failed: Mutex<Vec<(usize, &str, String)>> = Mutex::new(Vec::new());
    let workers = max_workers.max(1).min(checks.len());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let pos = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&i) = order.get(pos) else { break };
                    let (name, f) = &checks[i];
                    if let Err(e) = f(root) {
                        failed.lock().unwrap_or_else(|p| p.into_inner()).push((i, *name, e));
                    }
                }
            });
        }
    });
    let mut failed = failed.into_inner().unwrap_or_else(|p| p.into_inner());
    failed.sort_by_key(|(i, _, _)| *i);
    for (_, name, e) in &failed {
        eprintln!("static: {name} FAILED: {e}");
    }
    if failed.is_empty() {
        Ok(())
    } else {
        let names: Vec<&str> = failed.iter().map(|(_, n, _)| *n).collect();
        Err(format!("failed: {}", names.join(", ")))
    }
}

/// A check of `cargo xtask static`. A module registers its checks in its own `STATIC_CHECKS` list, which
/// xtask/build.rs collects: adding a check edits no shared line.
pub(crate) type StaticCheck = fn(&Path) -> Result<(), String>;

/// The checks of `cargo xtask static` (`precheck` runs them by name too), run in this order: every module's
/// `STATIC_CHECKS`, sorted by name (`static_checks_are_collected_and_unique` holds the form).
pub(crate) fn static_list() -> Vec<(&'static str, StaticCheck)> {
    let mut all: Vec<(&'static str, StaticCheck)> = STATIC_CHECKS.iter().flat_map(|m| m.iter().copied()).collect();
    all.sort_by_key(|(name, _)| *name);
    all
}

/// `cargo xtask clippy`: clippy with exactly the flags the gate and `affected` use (the whole workspace, all targets,
/// all features, warnings denied). Plain `cargo clippy` without `--all-features` misses (or invents) lints, e.g. on
/// boundary: per-package feature unification differs. Incremental, so cheap after the first run.
fn clippy_gate(root: &Path) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    run(Command::new(&cargo).current_dir(root).args(["clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"]))
}

/// `cargo xtask test`, the full gate. Every step prints `step: <name> <seconds>s` when it ends and the run ends with
/// the summary, slowest first, also when a step failed (`steptime.rs`).
///
/// A first argument [`precheck::CHEAP_DONE`] (only the escalated `affected` run passes it, right after it ran every
/// cheap step on this tree green) skips the cheap steps; every other argument goes to the workspace tests.
fn test_all(root: &Path, extra: &[String]) -> Result<(), String> {
    let mut t = steptime::Steps::default();
    let (cheap, extra) = match extra.split_first() {
        Some((first, rest)) if first == precheck::CHEAP_DONE => (false, rest),
        _ => (true, extra),
    };
    let r = test_steps(root, cheap, extra, &mut t);
    t.print_summary();
    r
}

/// `cargo xtask test-pass2 [extra]`: the second pass of `cargo xtask test` alone (the native pass and the
/// interposed suite), on the built products and the first pass's build (built here if missing), with its step times.
fn test_pass2(root: &Path, extra: &[String]) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut t = steptime::Steps::default();
    let r = native_tests(root, &cargo, extra, &mut t, "tests-native").and(interposed_suite(root, &cargo, extra, &mut t, "tests-interposed"));
    t.print_summary();
    r
}

/// One [`precheck::CHEAP_STEPS`] step, in process (`test_steps`, `cargo xtask precheck` and the escalated `affected`
/// run call it). It lives here, not in precheck.rs: main.rs is the one module that may name the audit and tool
/// modules for a gate step (`affected`'s `audit_modules_are_leaves`, `tool_modules_stay_off_the_product_path`).
pub(crate) fn cheap_step(root: &Path, name: &str) -> Result<(), String> {
    match name {
        "stubs" => spec::stubs(root, false),
        "purity" => policy::purity(root),
        "unsafe-audit" => policy::unsafe_audit(root),
        "csys-audit" => policy::csys_audit(root),
        "env-audit" => policy::env_audit(root),
        "opaque-audit" => policy::opaque_audit(root),
        "crash-audit" => policy::crash_audit(root),
        "reexec-audit" => policy::reexec_audit(root),
        "trace" => trace::run(root),
        "fuzz-check" => fuzz::check(root),
        "csys-gen-check" => csys::run(root, true),
        "abi-gen-check" => abi::run(root, true),
        "unicode-gen-check" => unicode::run(root, true),
        "encodings-gen-check" => encodings::run(root, true),
        "locale-gen-check" => langinfo::run(root, true),
        "native-gen-check" => native::run(root, true),
        "headers-gen-check" => headers::run(root, true),
        "compat-gen-check" => compat::run(root, true),
        "math-gen-check" => math::run(root, true),
        "remez-check" => {
            // The generated coefficients still follow from their fit files (D-10.12), every fit.
            let mut fits: Vec<String> = std::fs::read_dir(root.join("crates/math/fits")).map_err(|e| e.to_string())?.flatten().map(|e| e.path().display().to_string()).filter(|p| p.ends_with(".fit")).collect();
            fits.sort();
            fits.insert(0, "--check".into());
            math::run_remez(root, &fits)
        }
        "tables-check" => math::run_tables(root, &["--check".to_string()]),
        _ => Err(format!("unknown cheap step `{name}`")),
    }
}

/// The steps of `cargo xtask test` after the cheap steps, in the order the serial run takes them. Each runs alone
/// as `cargo xtask test-step <name>` ([`gate_step`]): the escalated FULL run (`affected`'s `full_plan`) runs them
/// side by side by what each needs, the serial run here one after the other; the step code is the same.
pub(crate) const GATE_STEPS: &[&str] = &["products", "tests", "tests-doc", "tests-native", "test-sets", "tests-interposed", "long-sweeps", "conformance", "native-examples", "rust-dylib", "symgap", "status"];

/// The steps `cargo xtask test-step` runs besides [`GATE_STEPS`]: the cheap steps as one, the workspace test build
/// alone (the FULL run builds it beside the products) and the workspace clippy.
pub(crate) const PLAN_STEPS: &[&str] = &["cheap", "tests-build", "clippy-workspace"];

/// The steps that run no libniji test and start no libniji process, off the critical path: the only steps a run may
/// start at a lower priority (`affected`'s `full_plan`), with every validation self-test. Any other step runs under
/// its gate's conditions ([`affected::same_conditions_as_parent`], D-X.267).
pub(crate) const LOW_PRIORITY_STEPS: &[&str] = &["clippy-workspace", "status"];

/// Whether step `name` may run at a lower priority than its gate ([`LOW_PRIORITY_STEPS`]).
pub(crate) fn low_priority_step(name: &str) -> bool {
    LOW_PRIORITY_STEPS.contains(&name) || affected::VALIDATION_SELF_TESTS.contains(&name)
}

fn test_steps(root: &Path, cheap: bool, extra: &[String], t: &mut steptime::Steps) -> Result<(), String> {
    affected::same_conditions_as_parent("test")?;
    if cheap {
        gate_step(root, "cheap", extra, t, None)?;
    } else {
        println!("cheap steps: not run again (the escalated `affected` run ran every one as a precheck, green)");
    }
    // The later steps' variant builds start at nice 19 once the first pass's build has
    // ended, beside its tests. Each later step still runs its own command, so a prebuild that fails or used other
    // features changes only the time, never the result.
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut ahead = overlap::Prebuild::new(root, &cargo);
    run_serial(GATE_STEPS, |name| {
        if name == "symgap" {
            ahead.finish();
        }
        if name == "tests" {
            let mut start = || ahead.start();
            return gate_step(root, name, extra, t, Some(&mut start));
        }
        gate_step(root, name, extra, t, None)
    })
}

/// `names` one after the other through `run`: every failure of the first pass (`tests`) and of its doctests (the
/// next step) is reported before the run stops; any other red step stops it at once.
fn run_serial(names: &[&str], mut run: impl FnMut(&str) -> Result<(), String>) -> Result<(), String> {
    let mut held = Ok(());
    for name in names {
        let r = run(name);
        if *name == "tests" {
            held = r;
            continue;
        }
        std::mem::replace(&mut held, Ok(())).and(r)?;
    }
    held
}

/// `cargo xtask test-step <name> [extra]`: one step of [`GATE_STEPS`] or [`PLAN_STEPS`], or one validation
/// self-test, with its `step:` line.
pub(crate) fn test_step(root: &Path, args: &[String]) -> Result<(), String> {
    // Tests that set or read their priority or cgroup see what the serial gate gave them.
    let name = args.first().map_or("", String::as_str);
    if !low_priority_step(name) {
        affected::same_conditions_as_parent(name)?;
    }
    let known = |n: &str| GATE_STEPS.contains(&n) || PLAN_STEPS.contains(&n) || affected::VALIDATION_SELF_TESTS.contains(&n);
    let Some((name, extra)) = args.split_first().filter(|(n, _)| known(n)) else {
        return Err(format!("usage: cargo xtask test-step <step> [extra]; a step is one of {}, {} or a validation self-test", GATE_STEPS.join(", "), PLAN_STEPS.join(", ")));
    };
    gate_step(root, name, extra, &mut steptime::Steps::default(), None)
}

/// One step of `cargo xtask test` (or of the escalated FULL run: [`PLAN_STEPS`], a validation self-test), timed as
/// step `name` (the native and interposed passes time their parts). `on_start` runs when the first pass's tests start.
fn gate_step(root: &Path, name: &str, extra: &[String], t: &mut steptime::Steps, on_start: Option<&mut dyn FnMut()>) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let cargo = cargo.as_str();
    let nextest = || nextest::available(cargo);
    // The workspace's tests run after the products build, so they carry [`nextest::PRODUCTS_BUILT`].
    let built = nextest::PRODUCTS_BUILT;
    match name {
        // The steps that take seconds (precheck::CHEAP_STEPS, shared with `cargo xtask precheck` and the escalated
        // `affected` run, so the three cannot drift apart), without `stubs` (the gate runs it before `test`). The
        // remez binary prints a `step: remez/<fit>` line per fit, run in parallel, so those times overlap.
        "cheap" => precheck::CHEAP_STEPS.iter().filter(|s| **s != "stubs").try_for_each(|s| t.time(s, || cheap_step(root, s))),
        "clippy-workspace" => t.time(name, || clippy_gate(root)),
        // What the first pass's nextest builds (`cargo test --no-run` of the workspace), so that build can run beside
        // the products' builds, which use target directories of their own.
        "tests-build" => t.time(name, || run(Command::new(cargo).current_dir(root).args(["test", "--workspace", "--no-run"]).args(extra))),
        // Products first: tests of what only a process libniji started can show run C conformance programs on them.
        "products" => t.time(name, || so::run_so(root)),
        // The workspace's tests under nextest when it is available (`nextest.rs`), else one `cargo test` (which also
        // runs the doctests); `extra` goes to whichever runs them.
        "tests" if !nextest() => t.time("tests-cargo-test", || run(nextest::poison(&mut Command::new(cargo)).env(built.0, built.1).current_dir(root).args(["test", "--workspace"]).args(extra))),
        "tests" => {
            let args: Vec<String> = std::iter::once("--workspace".to_string()).chain(extra.iter().cloned()).collect();
            t.time("tests-nextest", || nextest::run_adding_hooked(cargo, root, &args, &[built], on_start))
        }
        // nextest does not run doctests; `cargo test --doc` does.
        "tests-doc" if !nextest() => Ok(()),
        "tests-doc" => t.time(name, || run(nextest::poison(&mut Command::new(cargo)).current_dir(root).args(["test", "--workspace", "--doc"]))),
        // Again as libniji processes (`pass2.rs`): the same binaries started by libniji's loader
        // on libniji's `libc.so.6`, so the harness runs on libniji's start-up, heap, string functions and threads, and
        // a recursion in their paths crashes the run. No second build.
        "tests-native" => native_tests(root, cargo, extra, t, name),
        // The test sets none of these passes builds (crate features only a product enables, the fuzz workspace's
        // library): `coverage::RUNS`.
        "test-sets" => t.time(name, || coverage::run_all(root, cargo)),
        // The interposed suite (D-4.13): the targets that reach code `export` compiles differently, with
        // libniji's exports in the host-started test process (the foreign path). Not with `runtime`: a test process
        // must keep the host C library's start and exit.
        "tests-interposed" => interposed_suite(root, cargo, extra, t, name),
        // The nightly and release runs (`NIJI_NO_VERDICT_CACHE=1`, every accuracy shard) also run the ignored long
        // sweeps in release (`longsweeps.rs`); the ordinary gate leaves them out.
        "long-sweeps" if std::env::var("NIJI_NO_VERDICT_CACHE").as_deref() != Ok("1") => Ok(()),
        "long-sweeps" => t.time(name, || longsweeps::run_groups(root, &[longsweeps::Group::Long, longsweeps::Group::Count])),
        "conformance" => t.time(name, || ctest(root)),
        // The native Rust interface's examples, on the products built above (D-X.10).
        "native-examples" => t.time(name, || native_examples::run_native(root)),
        // The Rust dylib of the current Rust ABI version and its program (D-X.10).
        "rust-dylib" => t.time(name, || rust_dylib::run_rust_dylib(root, None)),
        "symgap" => t.time(name, || symgap::run(root)),
        // The status table and the schedule report: a report only, not failing the gate, until the owners of the
        // flagged work are settled (implementation-plan.md §4.3).
        "status" => t.time(name, || status::run(root, false)),
        s if affected::VALIDATION_SELF_TESTS.contains(&s) => t.time(s, || run(Command::new("bash").current_dir(root).arg(s))),
        _ => Err(format!("unknown gate step `{name}`")),
    }
}

/// The second pass: the first pass's test binaries as libniji processes
/// (`pass2.rs`: the prefixed loader, the patched copies, the runner). Steps `<name>-setup`,
/// `<name>-copies`, then `<name>-nextest` (`<name>-cargo-test` without nextest). Doctests do not
/// go through a runner; the first pass ran them.
fn native_tests(root: &Path, cargo: &str, extra: &[String], t: &mut steptime::Steps, name: &str) -> Result<(), String> {
    // Held to the end of this pass (`pass2::lock`): another native pass in this tree waits.
    let _held = pass2::lock(root)?;
    let runner = t.time(&format!("{name}-setup"), || pass2::prepare(root))?;
    t.time(&format!("{name}-copies"), || pass2::patch_listed(cargo, root, &["--workspace".to_string()]).map(|_| ()))?;
    let env = [(pass2::RUNNER_VAR, runner.as_str()), pass2::PASS_VAR];
    if !nextest::available(cargo) {
        return t.time(&format!("{name}-cargo-test"), || run(nextest::poison(&mut Command::new(cargo)).current_dir(root).args(["test", "--workspace"]).args(extra).envs(env)));
    }
    let mut args = vec!["--workspace".to_string()];
    // The pure-Rust sweeps (`nextest::PASS0_ONLY`), the products targets outside
    // `nextest::PASS2_PRODUCTS` (D-X.161), and binaries without niji-boundary code run in the
    // first pass only.
    let once = if nextest::pass1_filter(extra, &[]).is_some() { t.time(&format!("{name}-unchanged-scan"), || nextest::unchanged_binaries(cargo, root, &[])) } else { Vec::new() };
    args.extend(nextest::pass1_filter(extra, &once).unwrap_or_default());
    args.extend(extra.iter().cloned());
    t.time(&format!("{name}-nextest"), || nextest::run_with(cargo, root, &args, &env))
}

/// The interposed suite (`nextest::interposed`): its targets built with
/// `nextest::INTERPOSED_FEATURES`, one run per package, then niji-boundary's doctests so built.
/// Every failure is reported before the gate stops.
fn interposed_suite(root: &Path, cargo: &str, extra: &[String], t: &mut steptime::Steps, name: &str) -> Result<(), String> {
    let feat = ["--features".to_string(), nextest::INTERPOSED_FEATURES.to_string()];
    let use_nextest = nextest::available(cargo);
    let mut result = Ok(());
    for sel in nextest::interposed_runs(root)? {
        let step = format!("{name}-{}", sel.get(1).map_or("", String::as_str));
        let r = if use_nextest {
            let args: Vec<String> = sel.iter().chain(&feat).chain(extra).cloned().collect();
            t.time(&step, || nextest::run(cargo, root, &args))
        } else {
            t.time(&step, || run(nextest::poison(&mut Command::new(cargo)).current_dir(root).arg("test").args(&sel).args(&feat).args(extra)))
        };
        result = result.and(r);
    }
    let docs = t.time(&format!("{name}-doc"), || run(nextest::poison(&mut Command::new(cargo)).current_dir(root).args(["test", "-p", "niji-boundary", "--doc"]).args(&feat)));
    result.and(docs)
}

fn ctest(root: &Path) -> Result<(), String> {
    run(Command::new("sh").current_dir(root).arg("conformance/run.sh"))
}

/// The counted waste rows for `cargo xtask precheck`: here, not in precheck.rs, because main.rs
/// is the module that may name the tool modules (`tool_modules_stay_off_the_product_path`).
pub(crate) fn waste_counts(root: &Path) -> Result<(Vec<String>, Vec<String>, String), String> {
    waste::counts_check(root).map(|v| (v.red, v.notes, v.ok))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_serial_gate_stops_at_a_red_step_but_reports_the_first_pass_and_its_doctests() {
        // no spec clause: `cargo xtask test`'s serial order: a red first pass still runs
        // its doctests, then stops; any other red step stops the run before the next; green runs every step.
        let walk = |red: &[&str]| {
            let mut ran = Vec::new();
            let r = super::run_serial(super::GATE_STEPS, |n| {
                ran.push(n.to_string());
                if red.contains(&n) { Err(format!("{n} red")) } else { Ok(()) }
            });
            (r, ran)
        };
        let (r, ran) = walk(&[]);
        assert_eq!((r, ran.len()), (Ok(()), super::GATE_STEPS.len()));
        let (r, ran) = walk(&["tests"]);
        assert_eq!((r, ran), (Err("tests red".to_string()), vec!["products".to_string(), "tests".into(), "tests-doc".into()]));
        let (r, ran) = walk(&["tests", "tests-doc"]);
        assert_eq!((r, ran.len()), (Err("tests red".to_string()), 3));
        let (r, ran) = walk(&["products"]);
        assert_eq!((r, ran), (Err("products red".to_string()), vec!["products".to_string()]));
        let (r, ran) = walk(&["conformance"]);
        assert_eq!((r, ran.last().map(String::as_str)), (Err("conformance red".to_string()), Some("conformance")));
    }

    #[test]
    fn static_checks_run_in_parallel_with_deterministic_failure_order() {
        // no spec clause (tooling): `run_static_checks` executes across up to `max_workers` threads and returns failed
        // names in input order regardless of completion order.
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Condvar, Mutex};
        use std::time::Duration;

        let state = Mutex::new(false);
        let cvar = Condvar::new();
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let bump = || {
            let cur = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(cur, Ordering::SeqCst);
        };
        let root = std::path::Path::new(".");
        // With 2 workers: worker A starts `first` and waits until `third` runs on worker B (which only happens after
        // `second` has already pushed its failure), proving concurrency and guaranteeing `second` fails before `first`.
        type CheckFn<'a> = Box<dyn Fn(&std::path::Path) -> Result<(), String> + Sync + 'a>;
        let checks: Vec<(&str, CheckFn<'_>)> = vec![
            (
                "first",
                Box::new(|_| {
                    bump();
                    let guard = state.lock().unwrap();
                    let (g, _) = cvar.wait_timeout_while(guard, Duration::from_secs(2), |done| !*done).unwrap();
                    let ran_concurrently = *g;
                    drop(g);
                    active.fetch_sub(1, Ordering::SeqCst);
                    assert!(ran_concurrently, "static checks did not run concurrently across workers");
                    Err("e0".into())
                }),
            ),
            (
                "second",
                Box::new(|_| {
                    bump();
                    active.fetch_sub(1, Ordering::SeqCst);
                    Err("e1".into())
                }),
            ),
            (
                "third",
                Box::new(|_| {
                    bump();
                    *state.lock().unwrap() = true;
                    cvar.notify_all();
                    active.fetch_sub(1, Ordering::SeqCst);
                    Err("e2".into())
                }),
            ),
            (
                "ok-check",
                Box::new(|_| {
                    bump();
                    active.fetch_sub(1, Ordering::SeqCst);
                    Ok(())
                }),
            ),
        ];
        let err = super::run_static_checks(root, &checks, 2).unwrap_err();
        assert_eq!(err, "failed: first, second, third");
        assert!(peak.load(Ordering::SeqCst) <= 2, "worker bound exceeded: {}", peak.load(Ordering::SeqCst));
        assert!(super::run_static_checks::<super::StaticCheck>(root, &[], 4).is_ok());
    }

    #[test]
    fn static_checks_schedule_heavy_first_with_deterministic_failure_order() {
        // no spec clause (tooling): heavy checks run before lighter ones, yet failures report in input order.
        use std::sync::Mutex;
        let ran = Mutex::new(Vec::<&'static str>::new());
        let ran_ref = &ran;
        type BoxedCheck<'a> = (&'static str, Box<dyn Fn(&std::path::Path) -> Result<(), String> + Sync + 'a>);
        let mk = |name: &'static str| -> BoxedCheck<'_> {
            (
                name,
                Box::new(move |_| {
                    ran_ref.lock().unwrap().push(name);
                    Err(format!("err-{name}"))
                }),
            )
        };
        let checks = [mk("alpha"), mk("trace"), mk("unsafe-audit"), mk("zebra")];
        let err = super::run_static_checks(std::path::Path::new("."), &checks, 1).unwrap_err();
        assert_eq!(*ran.lock().unwrap(), ["trace", "unsafe-audit", "alpha", "zebra"]);
        assert_eq!(err, "failed: alpha, trace, unsafe-audit, zebra");
    }

    #[test]
    fn static_checks_are_collected_and_unique() {
        // no spec clause: every module that declares `STATIC_CHECKS` is one build.rs collects (read here from the
        // sources on their own, so a module build.rs misses is red, not a check `static` silently skips), and no
        // two checks share a name (two branches adding the same check in different modules).
        let names: Vec<&str> = super::static_list().iter().map(|(n, _)| *n).collect();
        for w in names.windows(2) {
            assert!(w[0] != w[1], "static checks: `{}` is registered twice", w[0]);
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        crate::affected::files_under(&src, &["rs"], &mut files);
        let decl = ["const ", "STATIC_CHECKS:"].concat();
        let mut declaring: Vec<String> = files
            .iter()
            .filter(|f| !f.ends_with("main.rs") && std::fs::read_to_string(f).is_ok_and(|t| t.contains(&decl)))
            .filter_map(|f| Some(f.strip_prefix(&src).ok()?.components().next()?.as_os_str().to_str()?.trim_end_matches(".rs").to_string()))
            .collect();
        declaring.sort();
        assert_eq!(declaring, super::MODULES_WITH_CHECKS, "the modules declaring STATIC_CHECKS (left) are those build.rs collects (right)");
    }

    #[test]
    fn nextest_filters_name_xtask_tests_by_their_own_path() {
        // no spec clause: every `.config/nextest.toml` filter on an xtask module's tests matches one test. Those
        // tests sit under `modules::` (build.rs), so `test(=m::...)` or `test(/^m::/)` would match nothing, silently.
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--list", "--format", "terse"]).output().unwrap();
        let listed: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.strip_suffix(": test")).map(String::from).collect();
        let mods: std::collections::BTreeSet<&str> = listed.iter().filter_map(|n| n.strip_prefix("modules::")?.split("::").next()).collect();
        assert!(!mods.is_empty(), "this binary lists its tests under `modules::`: {:?}", &listed[..listed.len().min(3)]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let cfg = std::fs::read_to_string(root.join(".config/nextest.toml")).unwrap();
        let plain = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':');
        for line in cfg.lines().filter(|l| !l.trim_start().starts_with('#')) {
            let mut rest = line;
            while let Some(i) = rest.find("test(") {
                rest = &rest[i + 5..];
                let end = match rest.strip_prefix('/') {
                    Some(r) => r.find("/)").map(|e| e + 2),
                    None => rest.find(')'),
                };
                let body = &rest[..end.unwrap_or(rest.len())];
                let term = format!("test({body})");
                // `(^|::)<path>$` survives a module move; `=` and `^` do not.
                let (path, ok_form) = if let Some(p) = body.strip_prefix('=') {
                    (p, false)
                } else if let Some(p) = body.strip_prefix("/(^|::)").and_then(|p| p.strip_suffix("$/")).filter(|p| plain(p)) {
                    (p, true)
                } else if let Some(p) = body.strip_prefix("/^") {
                    (&p[..p.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':')).unwrap_or(p.len())], false)
                } else {
                    continue;
                };
                if !path.split("::").next().is_some_and(|m| mods.contains(m)) {
                    continue;
                }
                assert!(ok_form, "nextest.toml: `{term}` names an xtask test by a path it does not have (its tests sit under `modules::`): write `test(/(^|::){path}$/)`");
                let hits = listed.iter().filter(|n| *n == path || n.ends_with(&format!("::{path}"))).count();
                assert_eq!(hits, 1, "nextest.toml: `{term}` matches {hits} xtask tests, not one");
            }
        }
    }
}
