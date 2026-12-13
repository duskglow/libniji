# HEADERS-TYPEDEF-SPELLING-2 (libniji#35): review round 1 fixed

Branch `task/headers-typedef-spelling-2` (on `task/headers-typedef-spelling`, not merged with next: 41 commits behind
origin/next at hand-back, no merge named by the brief). Jobs proven on head b16e29a15 (later commits: handoff
only). Role shiki:~/w/sh3. Jobs: `headers-typedef-spelling-2-gate-2`, `headers-typedef-spelling-2-plants-2` (6 of 6
caught; plants file `handoff/HEADERS-TYPEDEF-SPELLING-2-plants.txt`). Superseded: `-gate` (stopped, older head),
`-plants` (tsp-shows survived: the test took shows_typedef's missing-row return; the test now narrows ssize_t's
configurations so the mask decides). The first run's record: `handoff/HEADERS-TYPEDEF-SPELLING.md`.

## Blocking finding (CR-HEADERS-TYPEDEF-SPELLING-R1): fixed

Building a declaration wrote into the header. `Gen::spell` now takes `&self` and returns `Spelled { text, needs }`
(needs: reserved typedefs, struct/union tags, problems); `twin_declaration` is a pure query; `array_params` writes
its problems to a sink. `Gen::function` collects the needs of the declarations its branches actually use
(`Needs::take`, `branch_lines`, `fob_twin`, the one test of whether the `__NIJI_FOB64` arm uses the twin), each once,
and writes them before its block (`emit_needs`). `Gen::declaration` (s18 wrappers) is spell + emit. The type system now
keeps spelling side-effect free, so the review's bug class cannot come back through another caller.

Also: a reserved twin substituted for a standard name the header does not show (`off64_t` -> `__off64_t`) now writes
its own typedef (fcntl.h, sys/file.h, sys/pidfd.h gain a guarded `__off64_t` block, 8 lines each). Before, those
declarations relied on another include defining `__off64_t`.

libc-include (scratch counter, scripts not in the tree):

| tree | forward decls | adjacent repeated | repeated `__NIJI_D_` guards |
|---|---|---|---|
| origin/next | 630 | 93 | 399 |
| inherited head (2fd0968d6) | 766 | 147 | 418 |
| this head | 536 | 0 | 409 |

The 10 repeated guards over next are newly spelled reserved typedefs (`__rlimit_resource_t` x3, `__off64_t` x6,
`__itimer_which_t`, `__gwchar_t`; `__sigset_t` one fewer), one guarded block per function using them: the generator's
existing per-function pattern, a no-op at compile time. Twin-only names are gone where the twin is rejected: no
`struct dirent64;` before readdir, no `__ftw64_func_t` before ftw; `struct aiocb64;` 8 (= next), `struct rlimit64;` 3.

Correction to the first handoff: libc-include changed beyond spellings in that run (forward declarations and typedef
blocks). With this head, besides spellings, it changes only by fewer repeated blocks and the three `__off64_t`
typedefs above. The products' symbol tables were not compared (headers only; no library code changed).

## Review notes (non-blocking)

Done: extern_lines' doc comment moved back; `(libniji#35)` dropped from the spelled() doc and the check's docstring;
the docstring reflowed; the redundant `m` regex in typedef_spelling.py removed; unit tests for spelled/shows_typedef
(`a_declaration_spells_the_typedef_names_its_header_shows`: read, getpid, the reserved twin with its typedef, the base
type) and the twin query (`a_large_file_twin_declaration_writes_only_what_it_uses`: lseek, readdir, getrlimit);
plants break shows_typedef, the twin rule, the twin typedef, dedupe, emission and rejection.
Open (not done, next story candidates): typedef_spelling.py has no unit_cache.memo / problems_part (about 8100 gcc
runs per gate in one shard); a failed compile or an unparsed declaration is skipped silently; `__gwchar_t` is still a
hard-coded name in spelled(); get/setpriority `id_t` (sys/resource.h visibility gap, `scope:` rows); bindgen run.

## Next step

Land after gate and plants are green; ask Yohane to rebuild mesa 25.0.7 (rusticl) against the snapshot.
