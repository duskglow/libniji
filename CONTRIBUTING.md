# Contributing

Thanks for helping. A libc is only as good as the corner cases it has been checked against.
The principles behind these rules are in [docs/PRINCIPLES.md](docs/PRINCIPLES.md).

## Project status

libniji is public as a work in progress, not an alpha or a release candidate (see the status
table in [README.md](README.md)). The maintainer
reviews pull requests and answers issues. Well-tested fixes, new probes and tests, parity
improvements and documentation are the most likely to be merged. Phase 15 (binary-compatibility
acceptance), the rest of phase 14 (the dynamic loader: `dlmopen`, lazy binding, `LD_AUDIT`,
`libthread_db`), libniji's own C headers ([plan/headers.md](plan/headers.md)) and the remaining
C library utilities are the largest open areas; talk to us in an issue
before starting one, because the design is recorded in
[plan/06-phases](plan/06-phases/00-overview.md) and in owner rulings.

## Clean-room design (read first)

libniji was written as a clean room: from a specification and from observing glibc's behaviour,
not from glibc's code. Licensing was never the main reason (libniji is LGPL-2.1-or-later, the same
licence as glibc). The reason is design: every decision in libniji should be its own, made for a
reason we can state, for current hardware and with current techniques, rather than inherited from
decades of another library's choices. The history and the record are in
[docs/clean-room.md](docs/clean-room.md) and [plan section 1.4](plan/01-ground-rules.md).

What that asks of every contributor, human or AI:

* **Do not build on glibc's implementation in any form.** Do not copy its code, tables, comments
  or structure, and do not write libniji code from memory of how glibc (or another C library)
  does something. Work from the specification and from observed behaviour.
* **glibc is a specification, not a foundation.** Its observable behaviour is what programs
  depend on, so libniji matches it by default ([docs/PRINCIPLES.md](docs/PRINCIPLES.md) section
  2). But nothing glibc does, now or in the future, is settled for libniji: any behaviour,
  interface or design choice is open to discussion and to a different implementation, as long as
  the change states what it gains.
* **Say where an idea came from.** If you have studied how glibc or another C library implements
  the area you are working on, mention it in your pull request, so reviewers can check that the
  design stands on the specification.

**Sources to work from:**

* [`glibc-functional-spec.md`](glibc-functional-spec.md) and `spec/`: the contract;
* the Linux man-pages, POSIX, the GNU C Library manual, and other official documentation that
  describes behaviour rather than implementation;
* the Linux kernel's UAPI and documentation, the x86-64 psABI, ELF gABI, IEEE 754, RFCs,
  the Unicode Character Database;
* **black-box probes** of the installed glibc: write a small C program, run it against glibc
  and against libniji, compare outputs (`tools/probe/`); what glibc does is the question, not
  how it does it.

The complete table is in [plan section 1.2](plan/01-ground-rules.md).

If the specification and probes are not enough to decide a behaviour, that is a spec gap: raise
it in an issue, and the decision is made and recorded for libniji's own reasons.

## Legacy interfaces

libniji generally does not implement interfaces that are deprecated, removed upstream, or
insecure by design, or it provides them only in a reduced form (a compatibility-only symbol or
a failing stub). [plan/scope-review-legacy.md](plan/scope-review-legacy.md) lists the decisions
made so far. Use your judgement about whether an interface falls into this category; if you're
unsure, go ahead and contribute. Maintainers may ask for changes or decline an implementation on
these grounds.

## Setup

Linux x86-64 or WSL, Rust 1.99.1 (pinned in `rust-toolchain.toml`; 1.95.0 is the minimum that builds), `cc`, `ar`. The reference system and
every build command are in [docs/toolchain.md](docs/toolchain.md).

```bash
cargo xtask stubs     # regenerate test stubs and spec/clauses.tsv from the spec
cargo xtask so        # build libc.a, libc.so.6, ld.so, crt files, utilities into target/niji/
cargo xtask so --products libc,ld   # only those groups (libc, ld, libs, libm, tools); the rest kept from the last full build (plants, docs/plants.md)
cargo xtask test      # the full test gate (long); math sweep shards with unchanged inputs print
                      # `verdict cached` and skip (D-10.57); NIJI_NO_VERDICT_CACHE=1 runs them all
                      # and recomputes the oracle's stored values (D-10.131; NIJI_NO_ORACLE_VALUES=1: only that)
cargo xtask affected --list   # only the tests your change can reach (--tier direct, the default)
cargo xtask affected --run    # run them (--list or --run is required: without either, exit 2)
cargo xtask affected --run --repeat 20 [--only <target>]   # a flake check: builds once, runs the tests
                      # 20 times, prints each run's result and `repeat: P of 20 runs passed` (FULL: refused)
cargo xtask clippy            # must be clean (workspace, all targets, -D warnings)
cargo xtask static            # static policy checks
```

`cargo xtask help` (or `cargo xtask` alone) lists the rest (`status`, `symgap`, `trace`, `unsafe-audit`, `purity`,
`bench`, `fuzz`, ...). The code map, [docs/codemap/README.md](docs/codemap/README.md), says
for each spec section which files hold its code, tests and decisions. For a symbol:
`grep -P '^strlen\t' docs/codemap/symbols.tsv`.

Before opening a pull request run the affected tests after your last code change. Say which
you ran. Tests that need a kernel feature skip or reduce on older kernels; say so if your
change touches one.

## How a change gets to `main`

The flow below is how the maintainers work today. Outside contributors open a pull request
against `next`; the maintainers run the lab steps (counts, the merge queue) for you.

1. **Branch** from `origin/next` (the integration branch), one story per branch.
2. **Direct-tier gate.** `cargo xtask clippy`, `cargo xtask static`, then
   `cargo xtask affected --run` (default `--tier direct`: the changed module, its one-hop users, the
   test targets naming either and the spec sections of those modules). A file that would need the
   whole gate (xtask code, generated tables, `csys/`, `crates/abi`, product crates and linker
   inputs, build configuration, unknown paths) never makes a developer's run FULL: the run takes
   that file's bounded set instead and prints `FULL: the train's (<file>: <reason>)`, since the
   CI train runs the FULL gate on the merged tree. Pass `--base origin/next` when the branch was cut from
   `next`. `--tier wide` and `--tier full` exist; the header of `xtask/src/affected.rs` has the
   rules. A developer proves their own change; whole-tree runs are the merge queue's job.
3. **Plants** (mutation checks). For a code change, deliberately break the new code in a
   scratch copy and show that the direct tests fail with the expected message; a plant that
   survives means a missing test, or is written up as equivalent with a reason. Plants run only
   through `cargo xtask plants` (required, owner 2026-11-05; format and the 600 s per-plant limit
   in [docs/plants.md](docs/plants.md)); do not write a plants script.
4. **Counts** for performance work: `validation/wl_count.sh` (instructions, page faults and
   system calls of whole workloads, new versus base versus glibc, with an output check) and
   `validation/wl_percall.sh` (instructions per call of single functions). Counts are
   deterministic; wall time is advisory. See [validation/README.md](validation/README.md).
5. **Precheck before you hand back.** On the tree you synced from your final commit, run
   `cargo xtask precheck --jobs <the labels you will name> --head <sha>` (about 75 s on a warm
   Skylake-SP build host). It runs the seconds-long steps of the FULL gate (`stubs`, the
   policy audits, `trace`, every `*-gen --check`, the validation self-tests), the rest of
   `cargo xtask static`, the hand-back's record checks (placeholder ids, train-owned views),
   checks that each named job ended rc 0 on the content you hand back, and clippy. It prints one line
   per check and exits 0 (green), 1 (a red: the hand-back is NOT READY; the line names the fix)
   or 3 (a named job is still queued or running: wait for it, or hand back with the jobs
   pending). The module doc of `xtask/src/precheck.rs` lists each rule and where it comes from.
   The direct-tier gate runs the generator checks of the files you changed first, and every
   cheap FULL step first when a file is left to the train, so a stale generated file stops the gate in seconds.
6. **Merge queue.** A green, pushed branch is queued. A dedicated CI host composes queued
   branches onto `next`, runs the FULL gate (`cargo xtask test` with the conformance programs),
   bisects a red train and lands the green branches on `next`.
7. **Promotion.** The release manager promotes `next` to `main`; release candidates get one
   timing run of old versus new `main` per host.

**Owner ruling 2026-10-11, partly implemented:** a change to a `.S` kernel selects the tests
that reach its exported labels directly (rule 6 in `xtask/src/affected.rs`), and the interposed
re-run runs only for a change in `mem`, `rt`, `kernel`, `abi` or `boundary` (`--with-exports`
forces it). Still planned: the direct tier will drop the serialized `*_products` tests and map
the hot-text grouping to the tests that reach it. The CI FULL gate stays the exhaustive run.

## Style notes

* **Enum niches: prefer `u8` to `bool` in an enum's fields.** The compiler stores an enum's tag in
  the spare bit patterns ("niche") of one of its fields. A `bool` field offers only the values 2..=255
  and takes that niche, so adding or moving a `bool` field changes which field carries the tag and can
  change the enum's size and layout. A plain `u8` field has no niche, so the tag stays where the code
  puts it. Where a type's layout or size matters (a hot path, a table, a type read by assembly or the C
  layer), use `u8` (0 or 1) for the flag and check the size with `size_of` in a test.

### Comments

**Comments describe the code as it is today—never how it got here.**

* **Belongs in comments:**
  1. **Why & invariants:** non-obvious intent, concurrency/lifetime/ABI/alignment invariants, and
     cold/inline/layout reasons.
  2. **Mandatory policy tags:** `// UNSAFE(<cat>) SAFETY:`, `// ARCH(x86_64):`, `// LAYOUT(<id>)`,
     `// TIER(<engine>):`, `// MEMO(<keys>):`, `// contain: probe|inside(...)`, `LAB-ONLY`,
     `kernel-index` tags (`bound:`, `domain:`, `declines:`), and test traceability (`s<N>_<M>_...`
     or `no spec clause` / `no clause ID`).
  3. **Durable references:** specification clauses (`spec §x.y`, `C 7.x`, `XSH`, `psABI §x.y`,
     `RFC NNNN`), committed record IDs (`D-<sec>.<n>`, `D-X.<n>`, `D-C0.<n>`, `D-H<n>`,
     `COMPAT-<n>`, `SR-<n>`), layout contract IDs (`layout/contracts.tsv`), and black-box probe
     IDs (`P-<n>`).
* **Never belongs in comments:**
  1. **Story, phase, or plan IDs** (`OPAQUE-AUDIT`, `DL-17`, `OD-6`, `HEADERS-STAGE2-GAPS-M`,
     `XTASK-*`). Put history in commit messages and `records/decisions/`.
  2. **Internal ruling, finding, or escalation numbers** (`#4888`, `ruling #6981`, `owe #830`).
     Cite the committed `D-*` record instead.
  3. **Calendar dates or process-actor narration** (`2026-11-04`, `(11-18)`, `owner ruling`,
     `(coordinator, ...)`, AI model names).
  4. **Past-tense changelog narration** (`used to ...`, `before STORY-X ...`,
     `in both profiles on next`, `until phase 7`).
* **Installed public headers (`headers/*.h.in`, `headers/*.h.d/*.frag` -> `libc-include/`):**
  Only concise user-facing C/POSIX/RFC/UAPI rationale. No internal record IDs (`D-*`), no repo
  table filenames (`*.tsv`), no `"black-box probe"`, no story IDs, and no ruling numbers.

`cargo xtask comment-lint` (and `cargo xtask precheck`, check `comment-lint`) enforces these rules
on added and changed comment lines against the merge base (`--all` scans full files). For a
comment-only cleanup branch, `cargo xtask comment-only --base origin/next` proves mechanically that
no non-comment Rust, C, assembly, or header token changed.

## Tests and how decisions are recorded

* Tests are generated from the spec. A function is complete when every edge case and failure
  clause of its spec entry has an active test. Add a regression test for each bug; it must
  fail without your fix.
* Decisions go in the decision register as records, one file per decision:
  `records/decisions/D-<section>/D-<section>.<n>.toml` (`ops reserve --story <story> D-12` issues a
  number to your story, then `cargo xtask records new decision <that id>` writes the skeleton; a number
  is valid only for the story it was issued to; fill it, then `cargo xtask records check`). Compat flags are
  `records/compat/COMPAT-<n>.toml` and the classified saturation rows `records/saturation/SR-<n>.toml`.
  The tables `plan/07-decisions/*.md`, `docs/compat-flags.md`, `docs/saturation-register.md`,
  `docs/saturation/01..07-*.md` and `spec/abi/PROVENANCE` (a story that changes a `spec/abi` table adds a
  fragment, `spec/abi/provenance.d/README.md`) are **generated** (`cargo xtask records-gen`, first line
  `@generated`): never edit them, and do not commit them in a change that adds records; the
  maintainers' merge train regenerates them (D-X.55). To see a view with your records in it, run
  `cargo xtask records-gen` and read it under `target/records-views/<same path>`; the tracked
  views stay untouched, so there is nothing to restore (`crates/math/KERNELS.md` and
  `cargo xtask kernel-index` work the same way; only the train writes in place, D-X.59). The start-up
  lists (`hot-text.list`, `startup-text.keys`, `probe-text.keys`, `startup-data.keys`) are never committed:
  every `cargo xtask so` traces the probes linked against the archive it built and writes them into
  `target/product/<profile>` (trace-at-build, D-X.88 / D-X.92; needs gdb with Python, or
  `NIJI_LAYOUT_TRACE=ungrouped` for an ungrouped product), and `cargo xtask static` refuses one in the tree
  (LT-5, LAYOUT-DELETE-LISTS). Nothing needs regenerating on your branch. Start-up data is placed by phase on the code
  (`niji_kernel::phase!`, D-X.243; the text layout comes from the window bins, D-X.103), edited and
  committed on your branch; the fault bounds and the layout contracts fail everywhere. A decision that replaces an earlier one is
  a new record with `supersedes = ["D-..."]`, a partial change uses `amends`; edit an existing
  record only to correct it or add a test reference. Find a decision with
  `grep -rn "D-12.18" records/` (or in the generated tables). Local details you can decide
  yourself with a one-line record; trust boundaries, spec deviations, public interfaces and
  anything costly to unwind need a maintainer's ruling first.
* **The three-way rule** (plan section 1.4) applies when an implementation, test or probe
  disagrees with the spec. Compare the spec clause, a glibc probe and official documentation:
  if the spec is contradicted by both, correct the spec and `spec/clauses.tsv` with the
  evidence; if the spec agrees with the documentation and glibc differs, follow the spec and
  add a row to [docs/differences-from-glibc.md](docs/differences-from-glibc.md) (each row is a
  fragment in `docs/differences.d/`, from which the train generates the document: see
  [docs/differences.d/README.md](docs/differences.d/README.md)); in any other
  case change nothing and ask. The kernel's behaviour wins over all three.
* **Don't break the ABI without a very good reason.** libniji's userspace interface stays
  identical to glibc's unless there is a very good reason to differ, and an accepted difference
  comes with a compatibility option that restores glibc's behaviour
  ([docs/compat-flags.md](docs/compat-flags.md)), unless there is a very good reason not to
  offer one ([docs/PRINCIPLES.md](docs/PRINCIPLES.md) section 2).
* **Release notes are one file per change.** A change users may notice adds
  `docs/release-notes.d/<STORY-ID>.md` (format and sections in that directory's README.md), never
  a line in `docs/RELEASE-NOTES.md`, which holds released sections only; `cargo xtask static`
  checks the fragments, and `cargo xtask release-notes release` assembles them at a snapshot.
* **Elapsed-time bounds in tests go through `spectest::elapsed`.** Prefer an instruction or iteration
  budget. Where a clock is unavoidable, a test asserts one of two things, each with its own form:
  *not too early* (a timeout or sleep must not end before its time) on the wall clock, with
  `elapsed::assert_not_before(what, start, min)`; *not too late* (the work finished within its
  allowance) on counted time, with `let s = elapsed::Span::start(); ...; s.end().assert_within(what, max)`,
  which leaves out the time the calling thread waited for a CPU, so a busy host does not fail it and a
  hang still does. A Span follows the calling thread only. Never compare a raw `Instant` difference with a
  bound: `cargo xtask static` (check `time-bounds`) refuses it outside its allow-list. For polling loops and
  `recv_timeout` (hang guards, not pass/fail bounds), `crates/core/tests/support/timeout.rs`'s
  `timeout::deadline(d)` / `timeout::limit(d)` remain.
* `unsafe` is permitted only in `niji-boundary` and the C layer, within the documented
  categories, each use commented `// UNSAFE(<category>) SAFETY:`.

## Code health

`cargo xtask health --base origin/next` measures how readable the code is, per crate, against a base, and the
ratchet refuses a branch that makes it worse without a written reason (D-X.233; `xtask/src/health.rs`). The base is
the merge base, so an improvement that lands binds the next branch by itself: there is no bound file to edit.

Gated against the merge base (`cargo xtask precheck`, check `health`):

* a crate's count rises: functions over 80 code lines, over 25 decision points, nested 6 braces deep; lines in
  renamed copies (12 lines equal after names and constants are abstracted); lines over 120 characters;
* a function already over one of those bounds grows in lines or decisions (matched by its path and name);
* a file crosses 2 000 code lines, or one already over grows;
* a new shortcut pair beside an idiom, or new calls to its rare side (`strz_n`, `wcsz_n`, `strz_opt`, ...: call the
  idiom).

Gated per site, with or without a base (also `cargo xtask static`, clause `health-sites`):

* every `#[allow]`/`#[expect]` carries `reason = "..."` (or a comment on the two lines above it);
* a library function named for a second path to one job (`_fast`, `_short`, `_head`, `_cold`, `_cached`, ...)
  carries `// TIER(<engine it fronts>): <why; the measured row>`;
* a library memo static (`*CACHE*`, `*MEMO*`, `*LAST*`, `*PREV*`, `*SEEN*`, `*HINT*`) carries
  `// MEMO(<inputs it is keyed on>): <why>`.

Each finding names its site and its fix. When the worse number is right, add a row to
`validation/code-health-accepted.tsv` (signal, fingerprint, reason, story; the fingerprint is the one the finding
prints). That row is the written reason, and reviewers read it in the diff. A row accepts a per-site rule for good;
it accepts a change against the base only in the branch that adds or edits it, so a site that grows again needs a new
reason. The tier and memo sites that existed before the ratchet are rows with the reason `baseline`.

What a reviewer judges instead of a tool: whether a TIER or MEMO reason holds (the engine named, the measured row
real, the memo keyed on every input it depends on); name twins (one name with a body in two crates,
`cargo xtask health --list name_twins`); a second implementation of a grammar that already has one; a special case
justified by one program, processor or size.

`validation/code-health.tsv` (`cargo xtask health --tsv`) is the per-crate trend the status panel reads. The train
regenerates it at each landing; branches never edit it.

## Tested processors

libniji is tested on these classes of x86_64 processor. Each class covers an instruction-set level the
library selects code for at start-up, so every level has a machine that runs it.

| Processor class | Instruction-set level it covers |
|---|---|
| Intel Xeon Scalable 1st generation (Skylake-SP) | AVX-512 |
| AMD EPYC 1st generation (Zen 1) | AVX2 on an AMD core |
| Intel Xeon E5 v3 (Haswell-EP) | AVX2 |
| Intel Xeon E5 v4 (Broadwell-EP) | AVX2; used for timing and workload runs before 2026-10-20 |
| Intel Xeon E3 v2 (Ivy Bridge) | AVX without AVX2 (the fallback kernels) |
| Intel N100 (Alder Lake-N efficiency cores) | AVX2 without AVX-512 |
| AMD Ryzen 5000 series (Zen 3) | AVX2 on a newer AMD core; used for timing sweeps |

Instruction counters (`instr/call`) are measured on AMD Zen 1; timing comparisons run on the Ivy Bridge,
N100 and Zen 3 machines (and, in the early tables of [docs/benchmarks.md](docs/benchmarks.md), on Haswell-EP and
Broadwell-EP). Figures from different processors are not comparable with each other: compare a figure only
with the glibc figure measured beside it on the same processor.

## Performance

Glibc parity is the upper bound: for each benchmarked row libniji's median time should be at or
below glibc's (ratio 1.00). A row above parity needs either a plan to reach it or measured
evidence that it cannot. Host limits in the benchmark files are regression guards, not
targets. Benchmarks and the method are in [docs/benchmarks.md](docs/benchmarks.md) and
`benchmarks/`; run them with `cargo xtask bench`. Timing needs a quiet machine; instruction
counts are steadier. Do not claim a speedup without the before and after numbers and the
machine. A performance row (what was tried, measured, negative results) goes in the section file it belongs to under
`docs/saturation/`, never in the index `docs/saturation-register.md`; add a new section as a new file and let
`cargo xtask register --check` (part of `cargo xtask static`) validate the numbering.

## Conduct

Be professional, keep discussions technical, and keep politics out of the project entirely.
See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## Using AI tools

AI-assisted contributions are welcome, and the clean-room design applies to them as to any other. You
remain responsible for everything you submit. See [AI_POLICY.md](AI_POLICY.md).

## Commits

Imperative subject line; a body that says why, not just what. State only what was done and
tested. Stage files by name, one commit per logical change. For substantial AI help, end the
message with a `Co-Authored-By: <model or tool>` trailer, as [AI_POLICY.md](AI_POLICY.md)
describes.

## Licence

libniji is licensed under LGPL-2.1-or-later ([LICENSE](LICENSE)). Contributions are accepted under
the same licence: by submitting a contribution you license it under LGPL-2.1-or-later.

## Reporting a problem

Include the libniji commit, the function and input, what glibc does (a probe's output is best),
and what libniji does. For security issues use [SECURITY.md](SECURITY.md), not a public issue.
