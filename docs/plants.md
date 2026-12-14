# Plants: `cargo xtask plants`

A plant is a deliberate mutation of the code (or test) a story adds. The story's tests must catch it. `cargo xtask
plants` runs a list of plants in the way the project rules ask for, so a story does not need a hand-written plants
script (XTASK-PLANTS, plan/next-batch-1024-2.md).

**The tool is the required way to run plants (owner, 2026-11-05).** Do not write your own plants script: hand-written
scripts printed CAUGHT next to passing tests, hung for 150 minutes and silently skipped plants. The project's
per-plant limit is `--timeout 600` (the default); a plant whose command runs into it is CAUGHT (timeout), a verdict of its own so that a run caught mostly by timeouts is visible. Both limits charge the command only for the time it could run (D-X.232, D-X.238). Every 200 ms the clock adds the wall time less the time the command lost waiting for a CPU held by other work: read from a cgroup made for the command, `cpu.pressure` "full" (combined per CPU by the kernel, so the command's own tasks queuing for each other are charged), or, when no such cgroup can be made, from its process group's threads, the lesser of their summed `schedstat` run delay and the share of the poll their CPU demand (capped at the CPUs its processes may use) went unserved. Run delay is booked when a wait ends, so that source carries the part of a thread's booked delay a poll cannot hold (over the poll's wall time less the thread's run time) to the next poll. Measured: four processes, each sharing its own CPU with two spinners and needing 1.5 s of CPU, were charged 1.7 to 2.0 s in 4.6 to 12.9 s (two runs of each source) and finished under a 3 s limit. So a busy host does not turn a surviving plant into a timeout catch unless the command's own CPU need, at the share it gets, exceeds the limit. A hang that sleeps is charged in full; one that spins is charged for the CPU share it gets and is ended once that reaches the limit. The process-group source does not see threads that start and end between two polls. A command charged so little that it reaches ten times the limit in wall time is not judged: the run reports an error. A command that exits 124 itself is judged on its exit status and log, not as a timeout; a step ended at its limit prints the wall time it took and the time it lost. The product build (`cargo xtask so`, the baseline and one per plant that uses the products)
has its own limit, `--prepare-timeout <secs>` (default 3600), because a cold traced build can exceed 600 s. A baseline
build that runs into it ends `BASELINE FAILED: so timed out after N s (prepare timeout)`; a mutant's build that does
is reported `BUILD-TIMEOUT` (not CAUGHT: the mutant was not tested) and fails the run.

```
cargo xtask plants <plants-file> --dir <new-directory> [--timeout <secs>] [--prepare-timeout <secs>] [--copies <n>|auto] [--warm <dir>|--cold]   # test limit 600 (project rule); build limit 3600
```

**Copies (PLANTS-COPIES).** `--copies <n>` (1 to 8) runs the plants in `n` copies of the tree at the same time: plant
`i` of the file goes to copy `i % n`. Each copy does steps 2 to 4 below for its own plants (the baselines of its own
plants' commands, and each plant's own product build), in `<dir>/src` and `<dir>/logs` (the first copy, the same paths
as a serial run) or `<dir>/src-<k>` and `<dir>/logs-<k>`.

**One baseline product build per run (PLANTS-ONE-BASELINE).** When two copies or more need the baseline products of
one layout, the first of them (the provider) builds them and keeps its finished set in `<dir>/baseline-products/<layout>`
(`baseline products: kept for the other copies`); each other copy waits for it and restores it instead of building the
same set at the same time: every product and side file is checked against its sha256, the products directory must
then hold exactly the listed products, and the manifest written from the restored files must equal the provider's
byte for byte. Its `so.log` and console say `baseline products: restored from copy 1 (...)`. The copies are content
copies of one tree with one build tag (below), one environment and one layout, and the products do not depend on the
directory that builds them (D-X.159), so the set is the one the copy would build. A copy whose tag differs from the
provider's (one warm, one cold) or whose restore fails builds its own, as before
(`baseline products: not restored from copy 1 (<why>); built here`). Every plant's own product build (with its
mutant, or the unmutated rebuild after one) stays in its copy; a partial one (`--products`, SO-MUTANT-PRODUCTS) starts
on a restored set as on a built one (the same profile marker and manifest). Lines from a copy after the first start `plants[copy <k>]:`. The
verdicts, the summary and `results.txt` come out in the plants file's order and read as a serial run's, each plant
judged as a serial run judges it; a copy that stops (refused, baseline failed) stops the run with the exit status a
serial run gives. The default, `auto`, prints its choice: two copies when the RAM this job may use holds two copies
at the measured per-copy peak (`COPY_PEAK_BYTES` in xtask plants, 14 GiB), the file has two plants or more, and the
job may use 8 CPUs or more (`SPLIT_CPUS`) or the file has more than 5 plants (`SPLIT_PLANTS`: two copies share a
small slot's CPUs, so the split pays only over enough plants); else one. Where two qualify, auto runs more when each
copy gets 4 CPUs (`CPUS_PER_COPY`) and 3 plants (`PLANTS_PER_COPY`) and the RAM holds them all, up to three
(`AUTO_MAX_COPIES`), unless a plant reads the products: a 12-CPU slot runs three copies of a file of 9 plants or more
that reads none (PLANTS-COPIES-WIDE: there three copies took 19% and 43% less wall time than two, four took 14% and
25% more than three; with one product-reading plant the copy that builds the products was the longest and three
copies took 6% more than two; `handoff/PLANTS-COPIES-WIDE.md`). "The RAM this job may use" is
the smallest of `NIJI_PLANTS_RAM_GB` (GiB: a role's RAM budget, set by whoever starts the job), the `memory.max` of
the job's cgroup and every cgroup above it, and `MemAvailable`; none known means one copy. Measured wall time and peak
RAM, serial against two copies: `handoff/PLANTS-COPIES.md`.

Run it from the role tree on the build host, under plain `jobrun` (not `~/bin/gate`, which gives the job a private
`/dev/shm`). Use a directory that is NEW for every run and that is in RAM: `/dev/shm/claude/<story>/plants-<n>` on Zen 1 host,
`/mnt/zram/claude/<story>/plants-<n>` on Skylake-SP host (the RAM-disk host). Do not delete it: ram-sweep removes it later.

**Warm copies (PLANTS-WARM-COPY).** A cold copy has no `target/`, so its baseline `cargo xtask so` builds everything
from nothing (median 7 to 15 minutes a job, about 45% of a plants job, handoff/PIPELINE-TEST-TIME-1127-report.md). So
copy `k` of a run uses the role's **warm copy** `<warm>/copy-<k>` instead, kept from run to run with its cargo cache:

- `<warm>` is `--warm <dir>`, else `plants-warm/<tree name>` beside the story directories (`--dir`
  `/dev/shm/claude/<story>/plants-<n>` in the role `~/w/<role>` gives `/dev/shm/claude/plants-warm/<role>`).
  `--cold` uses none (every copy cold, in `--dir`, as before).
- One run at a time: a run holds `<warm>/copy-<k>.lock` (an exclusive `flock`, released when the run ends however it
  ends). When another run holds it, the copy is cold, in `--dir`, and the run says so (`warm copy ... is busy`).
  Taking a copy sets its lock file's mtime: the copy's last use.
- A size budget (PLANTS-WARM-BUDGET, D-X.246): every role's warm copies on the host, `<warm>/../*/copy-<n>`, share
  one budget, the number of GiB in `<warm>/../budget-gib` where the host's operator writes one, else a third of the
  file system they are on. A copy being taken counts at the larger of its size and the largest copy's. Over the
  budget the other copies that are free are locked, least recently used first, each by its own lock taken without
  waiting (a copy another run holds is never removed), and removed only when they make room. When even all of them
  cannot, the run's copy is removed, the free copies go only as far as the pool without it exceeds the budget, and
  the run copies cold, saying so in one line (`warm copy ... does not fit the warm copies' budget`); an eviction prints
  `warm copies' budget ...; removed, least recently used first: ...`.
- Before use the warm copy is brought to the tree **by content**: its `target/` and `fuzz/target/` are pruned to
  cargo's build cache (the profile directories' `.fingerprint`, `build`, `deps`, `examples`, `incremental`, nested
  target directories such as `target/product` pruned alike, `CACHEDIR.TAG`; everything else goes, among it the
  products in `target/niji`, `target/tmp`, test caches, logs and the uplifted binaries, which cargo links again for
  every unit a build uses); then `rsync -rlpDc --delete` compares every file by content and keeps no times, so a file
  that differs (such as a mutant a killed run left) is written with a fresh mtime, newer than any build made from its
  old text, and a path the tree lacks is deleted. A second `rsync --dry-run` must then find nothing to change. Any
  failure here makes the copy cold instead. The run prints `warm copy <tree> -> <copy> (synced by content ...)`.
- So a warm copy holds what a cold copy holds plus what cargo itself judges fresh by its mtime checks; the verdicts
  are those of a cold run (measured: handoff/PLANTS-WARM-COPY.md, handoff/PLANTS-WARM-COPY-2.md). Its build tag is
  fixed (step 4), so the products' tagged crates are part of what cargo judges fresh.

### Incremental builds in a copy (D-X.279)

A plant edits one file and rebuilds its crate, which incremental compilation makes cheap; a host may turn it off for
its disk (`[build] incremental = false`), and only `CARGO_INCREMENTAL` overrides that, for every profile of a cargo run.
So in a copy in RAM:

- A command that builds in the dev profile only gets `CARGO_INCREMENTAL=1` (with `NIJI_PLANTS_INCREMENTAL=1`): every
  part of it is `cargo test|build|check|nextest|clippy` without `--release`, `-r` or a named profile, or
  `cargo xtask so`. The product builds (`cargo xtask so` run by the tool) and any other command get nothing, and the
  run says once per command why not (`incremental: not set for ...`). A product build started under the switch
  (`cargo xtask so && cargo test ...`) removes it (`ProductBuild::command`), so the products never build incrementally.
- A cap: the incremental data of every copy on one RAM file system is at most 17 GiB, in 7 slots (fewer when 44% of
  the file system holds fewer), each an exclusive `flock` in `plants-incremental/` of the topmost directory the user owns on it (`/dev/shm/claude/`). A copy without
  a free slot, or whose data passes its share (17 GiB / 7) after a command, builds with `CARGO_INCREMENTAL=0` from
  then on and says so (`incremental: off ...`).
- The copy's incremental data (`target/*/incremental`, `target/*/*/incremental`) is removed when the copy ends, and
  any a killed run left in a warm copy when the next run takes it; the run prints the copy's peak.
- Untouched: a copy not in RAM, or a run whose caller set `CARGO_INCREMENTAL` (CI sets 0), builds as the host does.

## What it does

1. It refuses the run (exit 3, nothing created) when `--dir` exists, when the plants file is malformed, or when any
   plant does not change exactly one site of its file in the current tree. It warns (`WARN-NOT-RAM`) when `--dir` is
   not on tmpfs or zram.
2. It copies the tree to `<dir>/src` with `rsync -a --exclude /target --exclude /fuzz/target` (the source only), or
   syncs it into the role's warm copy (above). Then it carries the tree's test caches into the copy's `target/`:
   the `target/test-locales*` directories, the locales the tests compile with `localedef` (without builders'
   `*.lock` files and temporaries), equal to the tree's. They are the test outputs whose absence in a copy is not a
   missing tool or capability (the products are built in the copy). A test still compiles any locale they lack. The run prints `test caches carried from the tree: ...`.
3. In the copy it runs `cargo xtask so` (the products) when one of the copy's plants reads them (below), then each
   distinct plant command once on the unmutated copy. If one of them fails, it prints the last lines of its log and
   exits 2 before any plant is applied.
4. For each plant: it writes the mutated file (a fresh mtime, so cargo rebuilds), runs the command with `sh -c` in the
   copy (under `timeout`, default 600 s, the project's per-plant limit), then restores the file by writing it again (again a fresh mtime).
   Then it **resets the copy** to the state it had just before the plant (PLANTS-COPY-RESET-OUTPUTS, D-X.200), so a
   later plant never sees a file this plant's build or command wrote (say a header `cargo xtask headers-gen` made
   from the mutant), whether the command passed, failed half-way or was killed by the timeout. Before the plant it
   records every path of the copy; outside `target/` and `fuzz/target/` it keeps the text of every file written
   since the copy was made (outputs of the baseline commands), and in them it takes a hard link of every file
   (in `target/.plants-pre-plant`) except cargo's own cache entries of each profile directory, which cargo judges by
   their mtimes. After the plant a path it added is removed; outside the target directories a file it changed or
   removed is written again with its earlier text (a fresh mtime); inside them it is put back from its link (the
   same bytes and times). A target file the plant rewrote in place cannot be put back: it is removed (`rewritten in
   place`), and the products are rebuilt before the next plant that reads them; when nothing was lost the products
   are exactly as before the plant and are not rebuilt. The run prints `copy reset to its pre-plant state` with the
   counts and seconds for each plant; a reset that fails stops the copy's run. A tree file changed after the run
   started makes the reset fail rather than copy it.
   Every command it runs in the copy (the product build, the baseline commands, each plant's command) has
   `NIJI_PLANTS_BUILD_TAG` in its environment, one value for the copy: `plants-<pid>` in a cold copy (one value for
   the whole run), `plants-warm` in every warm copy (the same in every run, so the crates that carry the tag and
   the loader-side builds stay in its cargo cache from run to run and rebuild only when cargo's freshness check says
   so; PLANTS-WARM-COPY-2; and the same in every copy, so one copy's baseline products serve the others,
   PLANTS-ONE-BASELINE). The run prints `build tag <tag>`. `cargo xtask so` uses it as the
   products' build tag instead of the hash of the sources, so a mutant outside `niji-boundary` and `niji-ld` does not
   rebuild them in every product target directory (the hash changes with every mutant). Products built outside a
   plants run keep the hash tag. `cargo xtask so` also prints a `step: so/<phase> <seconds>s` line per phase.
5. It prints one verdict per plant and a summary line. It exits 1 if any plant SURVIVED (or a step failed), else 0.
   With more than one copy it prints the verdicts again in the file's order before the summary (the copies' lines interleave).

**Which commands rebuild the products** (XTASK-PLANTS-PRODUCTS-REBUILD). A test that links `libc.a` or
`niji-crt1.o` (a `*_products` test, a conformance program) sees a plant only if the products are rebuilt with
it, so for each plant whose command may use the products the tool runs `cargo xtask so` in the copy after
applying the plant and before the command (log `<id>.so.log`; if the mutant does not build, the plant is judged
on that log and the command is not run). A command is known not to use them only when it is one plain
`cargo test` whose targets are all named (`--lib`, `--bin <name>`, `--test <name>`) and no named test target
uses the products by the rule `cargo xtask affected` builds them for (its source or support files name
`target/niji`, `join("niji")` (the ld tests' path to the built `ld.so`), `libc.a`, `niji-crt1` or
`conformance`; xtask's own test targets, which `affected` does not list, by the same text rule, and unsure
when the file names a directory of `xtask/tests/`). Such a plant reuses the baseline build; anything
else (shell syntax, `cargo xtask affected`, all targets of a package, an unknown target or option) rebuilds.
A list of simple commands (`a && b`, `a; b`, `a || b`, bare or as `sh -c '...'`, words plainly quoted) is judged
command by command; a pipe, redirection, expansion, glob, subshell, variable assignment or nested shell counts as
shell syntax. Besides `cargo test`, `cargo xtask headers-gen`, `python3 spec/tools/header_check.py` and
`python3 spec/tools/header_checks/<file>` are known not to use the products (unless an argument names them).

`cargo xtask static`, an audit command (`XTASK_AUDITS`) and one check of `static` run by its name with no other
argument (main.rs dispatches the name to the function its module registers under it in `STATIC_CHECKS`) are judged by
the rule `cargo xtask affected` uses for its steps: they build no products (D-X.269). A check that reads products
when they exist (`align`, `partial-write`) then passes without them and prints a skip line, so a plant only such a
check could catch is SURVIVED (skipped) in that copy, never CAUGHT. There is no field to ask for products for a
command judged to read none: name a product path in the command. When such a copy's baseline fails, the line says so.

**Narrowed to the selected tests** (PLANTS-REBUILD-ONLY-NEEDED). A named test target the whole-target rule says uses
the products is judged again by the tests the command's name filters select (libtest's rule, `--exact` included; no
filter: all). The tool reads the target's source and the modules it declares (`mod x;`, `#[path]` within the tree)
and walks from each selected `#[test]` fn through every module-level fn whose name the reached code mentions; the
target uses the products only if a reached fn, or the text outside the fns (constants, statics, a renaming
`use ... as`), names them by the same text rule, and it is unsure when a C source or header of a support directory the
target names does. The judgement runs on the tree and on the tree with the plant's mutant (a mutant may change what
its tests reach); either saying "uses" is enough. When the walk is unsure the target keeps the whole-target verdict
(a full product build): a test-making attribute other than `#[test]` on a module-level fn (`#[tokio::test]`,
`#[rstest]`, `#[cfg_attr(unix, test)]`), a `#[test]` that is not on a module-level fn (in an `impl`, made by a
macro), `include!`, `mod x;` inside an inline module, a module file not found or a `#[path]` leaving the tree,
unbalanced braces, a target that is a directory, or filters that select no test. Each plant prints one line per
narrowed target, `plants: <id>: products: --test <t>: <why>` (its selected tests reach no code naming the products;
reach `<fn or item text>`, which names them; or `whole-target rule, a full product build (unsure: <why>)`).
`cargo xtask transcript check <file>...` reads no products when every operand is a relative path of an existing
`*.transcript` file whose `command:` is `ldconfig` (its libniji side is the xtask binary itself, which the plant's
own `cargo xtask` builds with the mutant) and whose text names no products; a directory operand, an option
(`--niji`, `--reference`), another command or `record` may.
A plant on a file no product build reads (under a crate's `tests/`, `benches/` or `examples/`, or `xtask/tests/`:
the build tag check fails a build that reads one) reuses the baseline build even when its command uses the products.
After a plant that rebuilt the products, the next plant whose command reads them first rebuilds them unmutated
(`<id>.so-restore.log`), so no command sees an earlier plant's mutant. The verdict line names the build
used and its layout (`build: the baseline products (layout ungrouped), not rebuilt`, `rebuilt with the mutant,
layout ungrouped, in <n>s`, or `none (its command reads no products)`).

**Only the products the command reads** (SO-MUTANT-PRODUCTS, D-X.214). A plant rebuilt with its mutant on an ungrouped
layout rebuilds only the product groups its command reads (`cargo xtask so --products <set>`; the groups are `libc`,
`ld`, `libs` (the placeholder libraries and libresolv.so.2), `libm` and `tools`): when the command is made of `cargo
test`s of named `--test` targets only, the tool reads each target and the files it includes (its support directories,
`#[path]` modules) and takes `libc` and every group the text names (the interpreter, libm, a placeholder library, a
tool); a unit test, another command or a target that names `conformance` is unsure, and unsure is the full build. The
other products stay as the baseline built them; the partial set lists them in `target/niji/.products-baseline` and
its manifest's profile line names the set, so it is never imported or cached. The command runs under a read watcher
on `target/niji` (`tools/so_reads.py`): a command that opens a product the partial build left (or a file the watcher
could not place), or that could not be watched, is not judged on that run. The plant's line says so (`its command (rc N) read 1 product(s) left from the
baseline (libm.so.6): the products rebuilt in full with the mutant ... and the command run again`), and its verdict
is the second run's. A traced plant, a copy whose products hold an earlier mutant and a baseline that is not a
finished full set of this build always rebuild in full.

**Which copies build the products** (PLANTS-PRODUCTS-ONCE). A command *reads* the products when it may use them
(above), measures the layout, or is a `cargo test` of unit tests (`--lib`, `--bin`, `--bins`) that may read them by
the rule `cargo xtask affected` orders the gate's steps with (an xtask unit test whose text joins a products path,
matched against libtest's name filters over the whole test path; another package's when a source under its `src/`
names them). A copy builds the products only when one of its plants reads them, so plants are dealt to copies by
need: plants that rebuild with their mutant in turn over as many copies as there are such plants (at most
`--copies`); plants that only read the unmutated build join those copies (one copy when none rebuilds); plants that
read nothing fill the copies that build nothing, or are spread over all when every copy builds. The run prints
`products: <r> of <n> plants read them, <m> rebuilt with their mutant; built in <b> of <c> copies`. A plant that
reads nothing runs in a copy that may hold no products at all: a command that fails without them fails its
baseline there (exit 2), so such a wrong "reads nothing" shows before any plant is applied.

**The layout of each build** (PLANTS-UNGROUPED-MUTANTS). A mutant's behaviour does not depend on the start-up layout,
and a traced product build costs minutes per mutant, so the tool builds the products of an ordinary plant (and its
baseline) **ungrouped**: it sets `NIJI_LAYOUT_TRACE=ungrouped` for the build and for the plant's command (a command
such as `cargo xtask affected ... --run` that builds the products itself builds them the same way). A plant that
measures the start-up layout is built **traced** (`NIJI_LAYOUT_TRACE=1`, the build and its command): a plant whose
command names a start-up layout test (`hot_text_products`, `heap_meta_products`, `cold_bss_products`: `cargo xtask
affected`'s layout tests, modules of the products tests' `image` area, so `--test image` too) or `layout-check`, or runs `cargo xtask affected ... --run` without `--only` (which selects
the layout tests for a change that reaches `libc.a`), or that is marked `layout:traced` (below). Such a plant
rebuilds the products with its mutant, unless its file reaches no product (next paragraph).

**A mutant that reaches no product** (PLANTS-NO-PRODUCTS-REBUILD). The build is decided by what the mutant touches,
not by the command alone. A plant whose file reaches no product of `cargo xtask so` by `cargo xtask affected`'s own
file map (a record or view input under `records/`; an xtask tool module (`XTASK_TOOLS`) or audit module
(`XTASK_AUDITS`), which `affected`'s unit tests keep off the product path; xtask's integration tests) is never
rebuilt with its mutant: its command runs on the baseline build, or on none when it reads none. Its layout: a
`cargo xtask affected ... --run` without `--only` is traced only when the selection that command makes (the tree's
changes against its base, `--files`, `--tier`, plus the plant's file) selects a layout test or `layout-check`; when it
selects none, the plant (and its baseline) builds ungrouped, and when the tool cannot tell (an argument it does not
take, shell syntax, no base) traced. A plant naming a layout test or marked `layout:traced` stays traced. A mutant in a
product input (a source of a crate the products link, `csys/`, `include/`, a build script or manifest, an xtask
module on the product path such as `so.rs`, `hottext.rs`, `layout.rs` or `affected.rs` itself, or any path the map
does not know) keeps the full rebuild above. The run prints, per such plant, `plants: <id>: products: not rebuilt with
the mutant: <path> reaches no product (<why>); layout <traced|ungrouped>`, and every verdict line ends with the plant's
time (`plant in <n>s`). A command that builds the products itself (`cargo xtask affected --run` whose selection needs
them) still does so, in the plant's layout. The baseline builds once per layout the file uses (`so.log` ungrouped first, then
`so-traced.log` when the file has both) and runs each command in its plants' layout. The tool sets the variable
itself, so a value in the caller's environment does not matter. A baseline command that fails on the ungrouped
build says so: if it measures the layout, mark its plants `layout:traced`.

**xtask's tests unoptimised** (XTASK-PLANT-BUILD-OPT, D-X.212). A plant command that is one `cargo test -p xtask`
with a test name filter (or of `--test` targets only) runs as `cargo --config profile.dev.package.xtask.opt-level=0
test ...`, its baseline too; the workspace profile (opt-level 2, which the gate uses) is unchanged, and the
unoptimised build gets its own artefacts in the copy's `target/`. Each mutant recompiles xtask, and a filtered run's
tests are short, so the build dominates: on 6 mutants (Haswell-EP, 12 CPUs) build plus tests took a median 20.4 s wall and
19 CPU s against 56.0 s and 226 CPU s at opt-level 2 (handoff/XTASK-PLANT-BUILD-OPT.md). Some xtask tests run up to
7 times slower unoptimised (739 s against 98 s), so the unoptimised baseline (`baseline-<n>-unoptimised.log`, limit
150 s) is kept only when it passes and its tests (libtest's `finished in`, summed) took at most 20 s; otherwise the
run says why and the baseline and the plants run the command as written. The run names the commands in one line
(`plants: xtask tests: ...`) and each baseline line says which way it ran. A whole unit-test run, several commands
or another package run as written.

Logs go to `<dir>/logs/` (`so.log`, `baseline-<n>.log`, `baseline-<n>-unoptimised.log`, `<id>.log`, `<id>.so.log`, `<id>.so-restore.log`). The tool writes nothing outside `--dir` but the warm copies (above); the kept baseline sets are in
`<dir>/baseline-products/`.
`CARGO_TARGET_DIR` is removed from the commands' environment, so the copy builds into its own `target/`.

## The plants file

One plant per line. Blank lines and lines starting with `#` are skipped. Fields are separated by ` | ` (space, bar,
space):

```
id | path | pattern | cmd | msg:<regex>
id | path | pattern | cmd | equivalent:<reason>
id | path | pattern | cmd
```

- `id`: letters, digits, `-`, `_`, `.`; unique in the file. It names the log file.
- `path`: relative to the tree root, without `..`.
- `pattern`, one of:
  - `lit:<old> ==> <new>`: `<old>` must occur exactly once in the file (one line, no escapes). `lit:<old> ==>` deletes it.
  - `perl:s/<re>/<replacement>/<flags>`: one perl substitution (any delimiter). The same expression with `/g` must match
    exactly once. The `/g` and `/r` flags are refused. Use this form for multi-line patterns, or when the text contains
    ` | ` (write `\|` in the regex).
  - On a `.S` file, the pattern must name its function's label, for example
    `perl:s/(niji_machine_strchr:.*?)<pattern>/$1<replacement>/s`. An unanchored pattern mutates the first match in the
    file, which is often another function.
- `cmd`: the direct tests of the planted file, for example `cargo test -p niji --test stdio_short_io` (crates/core is package `niji`). For code
  reached only from C programs: `cargo xtask affected --only conformance:<prog> --with-exports --run`; a failed program's
  status and the last 40 lines of its stdout and stderr are on the console (D-X.27), so `msg:` can name the program's own
  failure message. A `cmd` may contain ` | `, but a job's output should not be piped.
  **A plant's command should not use `--release`; use the dev profile (no profile flag)** (PLANTS-RELEASE-TEST-PROFILE,
  D-X.211). The release profile links with fat LTO in one codegen unit, so every mutant recompiles and fat-links its
  test binary: one `niji-math` plant (`cargo test -p niji-math --lib -- wide_core::tests`) measured 219 CPU s and 222 s
  of build per mutant (two plants each, Haswell-EP) with `--release`, 18 CPU s and 10 s in the dev profile (which builds `niji`, `niji-boundary` and
  `niji-math` at opt-level 2 with debug assertions), and 82 to 94 CPU s and 26 to 35 s in a release profile without LTO, with 16
  codegen units and incremental builds; all three caught the mutant. The tool prints `WARN-RELEASE` for a plant whose
  command uses `--release`, `-r` or `--profile release`, and repeats it in the hand-back WARN list. The dev profile keeps overflow checks on, so a mutant may fail its test
  earlier with `attempt to ... with overflow` instead of the assertion a `--release` run showed: name both in `msg:`
  (one of the 13 replayed LIBM-LD-HEADS-ON-CORES plants did this).
- The last field:
  - `msg:<regex>` (a `grep -E` regular expression): the failing test or message the plant must produce. Name the
    failure, not just the test, because a passing run prints the test's name too (for example `msg:my_test.*FAILED|panicked`).
  - `equivalent:<reason>`: the mutant behaves like the original by design. If its command passes, it is EQUIVALENT.
  - none: the plant is judged by exit status alone.
- An optional field after all of them, `skips:<set>[,<set>...]`: the test sets (the word after `SKIPPED` in a skip
  line, no white space) whose skip under the mutant is expected on some hosts, say a CPU feature the host lacks; a
  plant not caught whose skipped sets are all listed is WARN-SKIP, not SURVIVED. Listed in the hand-back WARN list.
- An optional field after all of them, `layout:traced`: the plant's products are built with the traced start-up
  layout (see "The layout of each build"). Use it for a command that measures the layout without naming a layout test,
  for example `id | path | pattern | cmd | msg:<regex> | layout:traced`. Any other `layout:` value is refused.

## Verdicts

| Verdict | Meaning | Exit |
|---|---|---|
| `CAUGHT` | the command failed and its log matches `msg:` (or a plant declared equivalent was caught anyway) | 0 |
| `CAUGHT (timeout)` | the command was charged its `--timeout` (time lost waiting for a CPU not counted) | 0 |
| `WARN-NO-MSG` | the command failed, but its log does not match `msg:` | 0 |
| `WARN-RC-ONLY` | the command failed, and the plant has no `msg:` | 0 |
| `EQUIVALENT` | the command passed, and the plant is declared `equivalent:` | 0 |
| `WARN-SKIP` | not caught only because tests the plants file expects to skip (`skips:`) skipped under the mutant | 0 |
| `SURVIVED` | the command passed on the mutant, or a test skipped under it and nothing that ran failed | 1 |

Every plant whose command failed (CAUGHT, WARN-NO-MSG, WARN-RC-ONLY) gets a second line,
`plants: <id>: caught by <test binary> <test name>`: the first failing test of its log (`cargo test`'s
`test <name> ... FAILED` under the binary of the last `Running` line, or nextest's `FAIL [..] <crate>::<target> <name>`).
Without a failing test line it names a panic's thread, a panic outside a named test with its binary, the binary cargo
asks to rerun, `the build (the mutant does not compile)`, or `no test the log names`; a timeout is `caught by timeout`.
EQUIVALENT and SURVIVED lines are unchanged (XTASK-PLANTS-CATCHER).

**A skip is not a catch** (D-X.250). A test that cannot run its checks prints `SKIPPED <test set>: <reason>` and
passes; under a mutant it did not test the mutant. The skip lines are the ones `cargo xtask affected` counts (one
parser, `xtask/src/skip_line.rs`: the set is one word, a fold count ` (xN)` is dropped). Every such line of a plant's
log is printed (`plants: <id>: skipped under the mutant: <set>: <reason>`) and kept in its `results.txt` line. A
plant with skip lines is caught only by a failure of something that ran (a failing test, a panic, a failing binary,
the build, or its `msg:` matching a line that is not a skip line, such as a transcript's `MISMATCH`) or by its limit.
A pass, or a failure the log names nothing for (`no test the log names`) whose `msg:` does not match outside the
skip lines, is SURVIVED with the skipped sets named, or WARN-SKIP when every one of them is listed in the plant's
`skips:` field. EQUIVALENT is unchanged (its skip lines are printed).

At the end the tool writes `<dir>/results.txt`: the plants file with a `# cargo xtask plants results (...)` comment
block, one line per plant (`# <id>: CAUGHT, caught by <binary> <test>`). Commit that file as
`handoff/<STORY>-plants.txt`, so which test caught each plant stays on record after the logs are gone; a later run from
it replaces the block.

List every WARN line in your hand-back. Exit codes: 0 all caught or equivalent; 1 a plant SURVIVED or a step failed;
2 the products or a baseline command failed; 3 refused input.

## Generated mutants: `cargo xtask mutants` (advice beside the plants)

`cargo xtask mutants --dir <new RAM dir> [--base origin/next] [--diff <file>] [--shard k/n] [--timeout 600]
[--warm <dir>|--cold] [--list]` runs cargo-mutants (the release pinned in `docs/toolchain.md`; another is refused) on
the branch's diff of Rust library and xtask sources: `crates/<crate>/src/**.rs` and `xtask/src/**.rs`, not generated
(no csys, tests, build scripts or generated files; each dropped file is named with why). In a work tree the diff is
`git diff` against the merge base with `--base`; a synced role has no history, so pass the diff with `--diff`. Per
crate, the tests are those the direct tier of `cargo xtask affected` selects for the crate's files, less those that
read the products (cargo-mutants rebuilds the crate's tests, never the products): each left-out target is named. The
mutants run `--in-place` in a copy made as the plants make theirs (the role's warm copy when free, else a cold copy in
`--dir`), with the plants' `--timeout`.

The MISSED and TIMEOUT mutants go to `<dir>/survivors.txt`, one per line with file:line and operator. Answer each in
the hand-back: a new test, a plant, or `equivalent:<reason>`. **Survivors are advice, never a red**: the command exits
0 when every crate ran, 2 when a baseline or cargo-mutants failed, 3 on refused input. Run it off the gate path: each
mutant rebuilds the crate's tests and runs the test set above, so the cost is per crate. Measured on a Zen 1 build
host with this command's test sets:

| crate | tests per mutant | per mutant | baseline (once per run) | mutants in an hour's shard |
|---|---|---|---|---|
| niji-rt | `--lib --test unwind` (for `unwind.rs`) | about 110 s (mean 108 s over 42, 2 of them timeouts at 600 s; median 95 s) | 97 s | about 30 |
| xtask | its whole no-products suite | about 9 min (526 to 559 s over 11: about 200 s build, 340 s test) | 581 s | about 6 |

Other crates are not measured yet: size their shards from a first run's `ended in` time per mutant. A
story's diff costs several times its plants job. `--list` counts the mutants per crate in 2 to 32 s. By default the
whole diff runs as one shard: over the last 20 landed stories (measured with `--list`), 9 diffs had no mutant, the
median was 3.5 and 15 of 20 had 40 or fewer (the others 66, 85, 182, 478, and 5,385 for a file move). Shard by time,
about an hour a shard: n = ceil(the per-mutant costs of all the diff's mutants, summed, / 3600 s), so above about 30 niji-rt
or 6 xtask mutants pass `--shard k/n` and run the shards as separate jobs (each runs the k-th slice of every crate's
mutants and its baselines, and takes the warm copy of its own number).

The plants stay required: a product-level command (`cargo xtask so`, the conformance programs, the layout checks)
and a data-flow mutation (a wrong offset, a stale row) have no cargo-mutants form. A plants file line whose mutation
equals a generated mutant (same file, same line, same operator) may be dropped when `survivors.txt`'s run shows that
mutant CAUGHT (its `mutants.out/caught.txt` under `--dir`); say which line and which run in the hand-back.

## Example

```
# STDIO-SHORT-IO plants
retry | crates/boundary/src/stdio.rs | lit:while done < len { ==> if done < len { | cargo test -p niji --test stdio_short_io | msg:short_write.*(FAILED|panicked)
memchr-tail | csys/src/machine/scan.S | perl:s/(niji_machine_memchr:.*?)jb\s+\.Ltail/$1jmp .Ltail/s | cargo test -p niji-boundary --test small_copy | msg:memchr
```

```
~/bin/jobrun short-io-plants plants -- sh -c '. ~/.cargo/env; cd ~/w/<role> && cargo xtask plants ~/work/<story>/plants.txt --dir /dev/shm/claude/<story>/plants-1'
```
