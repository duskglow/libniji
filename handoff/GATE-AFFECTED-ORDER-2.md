# GATE-AFFECTED-ORDER-2: the two blocking review items of CR-GATE-AFFECTED-ORDER-R1

Branch `task/gate-affected-order-2` (stacks on `task/gate-affected-order`, 35c28c33c; base next 458f0910e).
Decision D-X.257 updated (`records/decisions/D-X/D-X.257.toml`). The earlier record is `handoff/GATE-AFFECTED-ORDER.md`.

## What changed (xtask/src/affected/run.rs, output.rs, tests.rs)

1. **Blocking 1: the products waits are derived, not hand-wired.** Each `RunStep` declares what it does with the
   products (`ProductsUse`: `None`, `Reads`, `Writes`). `wire_products` adds the waits once all steps exist: every
   reader waits for every writer, and each writer waits for the earlier writers. A reader placed before a writer
   waits for a later step, and `run_steps` fails that step loudly. The hand-placed `after.extend(built)` edges are
   gone. Readers: test passes on products, the native set-up, conformance (`conformance_step`), xtask steps on the
   fresh products (`xtask_test_step(.., reads_built)`) and `static`. Writer: `products_step`.
   - `so` is now `CmdNeed::Builds`. It is the products build itself: selecting it makes `builds_products` true, so
     the products step runs it, and it gets no step of its own and no second run in the tail. Before this change, a
     run with products built and `so` selected ran `so` twice.
   - `command_steps` places the xtask commands. A reader (`static`) joins the serial tail, in its old order, when
     the tail holds any other command (`Tail` = not known to be safe, so it may write the products).
   - Test: `a_step_that_reads_the_products_waits_for_every_step_that_writes_them`. With `so` and `static` selected,
     the products are built in one step and `static` waits for it. The test also covers more than one writer, and
     `static` in the tail behind `layout-check`.
2. **Blocking 2: no elapsed bound.** `ready_steps_start_longest_recorded_chain_first` seeds 1e9 s for `long` and
   asserts that the recorded value differs (`assert_ne!`).
3. **A start race in the inherited test, fixed.** In `ready_steps_start_longest_recorded_chain_first`, `short`
   checked that `long` and `mid` had both marked their start once a slot freed. But `mid` could end before
   `long`'s thread had run its first command. Under load the test failed: plants-3 had two mutants that do not
   touch ordering, yet the test went red. Now each of the two ends only after the other's mark. Afterwards it
   failed in none of 10 loaded runs (baseline + 8 plants) except under its own plant.
4. **Health.** The `run_steps` and `run_selection` growth flagged by precheck's health notes was reduced by moving
   code into helpers (`recorded_order`, `record_step_times`, `run_timed`, `native_setup_step`), and new long lines
   were wrapped. Run `cargo xtask health --base origin/next` in a git checkout for the final numbers. The role copy
   is not a git repo, so `health --base` cannot unpack there.

## Evidence

- clippy clean; `cargo test -p xtask --bins -- affected::` 146 passed (mei s4).
- Plants `handoff/GATE-AFFECTED-ORDER-2-plants.txt` (8): reader wait removed, writer order removed, `so` back to
  the tail, `so` not building the products, `static` beside a tail command, products step not a writer, xtask step
  not a reader, times not recorded (now caught by the sentinel): **8 CAUGHT** (job `gate-affected-order-2-plants2`).
- Direct gate `gate-affected-order-2-gate2` on mei.

## Not done / open (review notes, non-blocking; not in this leg's scope)

- Note 1, partly done: the products edges now come from one place, which the plants cover. The other edges are
  still untested: native step after the set-up, and `prev` inside a crate.
- Note 2: times are recorded for failed and `--only` steps. A cheap fix is to record only `Outcome::Ok` steps of
  non-ONLY runs.
- Note 3: the inline step idiom (`inline: bool` with a placeholder `Command`). Replace it with an enum of the step's
  work, and print `{secs}s` for the set-up.
- Note 4: `fuzz-check` and `static` together run the fuzz check twice at once. Drop the standalone one when `static`
  is selected.
- Note 5: `step_text` stops at the first `\n== `. Stop at the next step's exact header instead.
- Note 6: the `run_conformance` test wrapper in output.rs. Move it to tests.rs.
- Note 7: a measured crate-test gate pair for the ordering. Impact stays `measured: false`.
- `symgap` and `layout-check` likely only read the products. Declaring them `Products` would let `static` leave the
  tail more often. Verify first.

Do not redo: the scheduler model and gap diagnosis (GATE-AFFECTED-ORDER.md), or the ProductsUse wiring.
Next step: the notes above, in the order 2, 4, 3.
