# PLANTS-REBUILD-ONLY-NEEDED: handoff (end of shift 2)

Branch `task/plants-rebuild-only-needed`, base `origin/next` c356487b9, head 55361da38 (pushed). Role build tree: mei
`~/w/s3` (synced to 55361da38). No claim needed: so.rs and main.rs are untouched.

## Done (do not redo)

- Shift 1: survey of 30 plants files and the design (kept below in short; full table in git history of this file,
  commit 340c508ef).
- Shift 2: levers 1 and 2 implemented and unit-tested (commits 4f8c69583, 8ac94f651, 55361da38):
  - `xtask/src/plants/reach.rs` (new): lexer + module walk; `selected_tests_read(root, read, crate_dir, target,
    support, filters, exact) -> Result<Option<where>, why-unsure>`; 4 unit tests.
  - `xtask/src/plants.rs`: `Judge { target, units, file }` replaces the lookup/units closures of `cmd_uses_products` /
    `cmd_reads_products`; `judge_plants` judges each plant on the tree AND on the tree with its mutant (mutant may change
    what tests reach) and prints `plants: <id>: products: --test <t>: ...` per narrowed target (why reads / unsure:
    whole-target rule, full build). `transcripts_read_none`: `cargo xtask transcript check <file.transcript>...` with
    every file's `command:` in `TRANSCRIPTS_RUN_XTASK` (ldconfig) and no products named reads none. Tests:
    `transcript_checks_of_ldconfig_read_no_products`, `selected_tests_of_a_products_target_are_judged_by_what_they_reach`
    (toy workspace end to end, incl. the mutant overlay and a macro-made test).
  - `xtask/src/affected.rs`: `pub(crate)` on `files_under`, `filter_may_select`; `Repo::test_target_dirs`;
    `plants/reach.rs` added to `XTASK_AUDITS` (else affected escalated to FULL).
  - `xtask/src/transcript/mod.rs`: `command_of(text)`.
- Checked on mei: `cargo test -p xtask --bin xtask plants::` 47 passed; `cargo xtask clippy` clean (on 8ac94f651; the
  last commit only adds a table row). First precheck (on 4f8c69583) was red (clippy, unsafe-audit word in a list):
  both fixed; precheck NOT yet re-run on 55361da38.
- RUNNING: `mei:plants-rebuild-only-needed-gate` (gate, `cargo xtask affected --run`, direct tier, on 55361da38),
  started ~01:35Z. Wait: `ssh mei '~/bin/jobwait plants-rebuild-only-needed-gate'`.

## Decisions in force

- Narrow only where today's whole-target rule says "uses"; final = today AND narrowed. Unsure => today's verdict.
- Unsure triggers: test-ish attribute not `#[test]` on a module-level fn (counts of test-ish attrs vs recorded tests
  must match), `include!`, `mod x;` inside an inline mod, module not found, `#[path]` leaving the tree, unbalanced
  lexing, directory target, no test selected, a `.c`/`.h` file of a named support dir naming the products.
- Undeclared `.rs` files of support dirs are ignored (cargo compiles only declared modules). `use` items without `as`
  are not item text (a rename stays item text). Comments are blanked (doc comments naming target/niji no longer count).

## Next steps (exact)

1. `jobwait` the gate; fix any red (read `team known-red` first).
2. Precheck on the synced final head: `cargo xtask precheck` (then at hand-back `--jobs <labels> --head <sha>`).
3. Plants on the change: a plants file `handoff/PLANTS-REBUILD-ONLY-NEEDED.plants` (cmd `cargo test -p xtask --bin
   xtask plants::`): break the closure loop (e.g. `idents.contains(&f.name)` -> `false`), drop the mutant overlay
   (`&with_mutant as Reader` -> `&disk as Reader`), drop the test-attr count check (`tests != testish`), drop the
   `include!` check, accept a directory operand in `transcripts_read_none`, drop `names_products(&text)` there, make
   `use ... as` dropped. Run via jobrun on mei, `--dir /mnt/zram/claude/PLANTS-REBUILD-ONLY-NEEDED/plants-1` (mei is
   the zram host; s3 lives on /mnt/zram).
4. Before/after measurement (one `jobrun --script` job, runs strictly serial, same jobrun kind `plants`): trees by
   `git archive` (no worktree) to `/mnt/zram/claude/PLANTS-REBUILD-ONLY-NEEDED/trees/<name>` with distinct names (warm
   copy = `/mnt/zram/claude/plants-warm/<tree name>`): `prb-nb` = c356487b9, `prb-na` = final head, `prb-lb` =
   origin/task/ld-symbol-validate-once, `prb-la` = that + this branch (`git merge-tree --write-tree` + `commit-tree`).
   Files: handoff/LDCONFIG-QUIET.plants, DSC-BINNMU-plants.txt, SYSINFO-NULL-EFAULT-plants.txt on nb/na;
   LD-SYMBOL-VALIDATE-ONCE-plants.txt on lb/la. Per tree: one priming warm run (discarded), then warm runs, then
   `--cold` runs. Record wall s, `plants: products:` line, every verdict; verdicts must match before/after.
5. Docs: `docs/plants.md` section "Which commands rebuild the products" (the narrowing, the transcript rule, the
   per-plant note line, the unsure list); D-row in `plan/07-decisions/` (reserve via `ops reserve --story
   PLANTS-REBUILD-ONLY-NEEDED <series>`); release note not needed (tooling only) unless docs say otherwise.
6. Report json + hand-back; JOBS: gate, plants, the measure job.

## Shift-1 measurement summary (for the report)

Of the 30 last landed plants files, every "rebuilt with mutant" crate plant cost 190-560 s per plant, a tools/ plant
53-100 s; LDCONFIG-QUIET's 2 transcript plants and #215's reloc_quick plants read no products at all.
