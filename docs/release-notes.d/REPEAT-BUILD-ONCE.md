---
section: changes
---
- **`cargo xtask affected --run --repeat N` builds once:** a flake check of a selection (or of `--only` targets) runs
  the prechecks, checks, clippy and the products build in run 1 only; runs 2 to N rerun the selected tests on those
  products. Each run's result is printed with its number, then `repeat: P of N runs passed` and the numbers of the
  failed runs; any failed run fails the command. Run 1 logs to `target/affected.log`, run k to
  `target/affected.run<k>.log`. A selection escalated to FULL is refused (name the targets with `--only`).
