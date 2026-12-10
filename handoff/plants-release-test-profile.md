# PLANTS-RELEASE-TEST-PROFILE handoff

Branch `task/plants-release-test-profile`; head: see the report (`handoff/reports/PLANTS-RELEASE-TEST-PROFILE.json`).

## Done
- Step 0, measured on shiki (role sh3; job `plants-release-test-profile-measure`; Haswell-EP, loaded host, so CPU
  seconds are the stable figure). `cargo test -p niji-math <profile> --lib -- wide_core::tests`, one mutant rebuild
  plus the filtered tests, two LIBM-LD-HEADS plants (sinh-half, add-align):

  | profile | CPU s per mutant (user+sys) | cargo `Finished in` | wall | unmutated | both caught, msg |
  |---|---|---|---|---|---|
  | (a) `--release` (fat LTO, 1 CGU) | 218.6 / 219.3 | 223 / 221 s | 223 / 222 s | pass | yes |
  | (b) dev (niji-math opt-level 2, debug assertions) | 17.7 / 18.1 | 9.9 / 10.2 s | 10.0 / 10.3 s | pass | yes |
  | (c) release, `lto = false`, 16 CGU, incremental | 81.6 / 94.2 | 25.5 / 35.3 s | 25.6 / 35.4 s | pass | yes |

  Cold builds: (a) 285 CPU s, (b) 338, (c) 391. Rule (stated first): the cheapest that passes unmutated and catches
  the plants: (b). No new profile.
- Replay: all 13 LIBM-LD-HEADS-ON-CORES plants caught in the dev profile through `cargo xtask plants` (with the 6
  warning plants: 19/19 CAUGHT in 4.8 min wall, job `plants-release-test-profile-plants-3`; the same 13 took 37-42
  min with `--release`). `one-minus` fails the same test through an overflow check (`attempt to shift left with
  overflow`) before its assertion; its replay msg names both.
- `docs/plants.md`: a plant command should not use `--release`; use the dev profile (numbers, overflow-msg note).
- `cargo xtask plants` prints `plants: WARN-RELEASE: <id>: ...` for `--release`, cargo `-r`, `--profile release`
  (also inside `sh -c`), and repeats `<id> WARN-RELEASE` in the hand-back WARN list. Unit test
  `plants::tests::a_release_plant_command_is_warned_about`, 6 plants.
- Decision record `records/decisions/D-X/D-X.211.toml`.

## Open / not done
- 61 committed plants files under handoff/ still name `--release` (mostly older `liella-math`/`liella-boundary`
  package names); they are history, not rerun. A rerun of one will print WARN-RELEASE.
- The tool only warns; making `--release` a refusal would be a policy change (owner's call).

## Do not redo
- The measurement; the replay.
