# CODE-HEALTH-BASELINE -> EFFICIENT-BY-CONSTRUCTION: hot spots and the pillar that retires each

Not a brief. Evidence for EFFICIENT-BY-CONSTRUCTION's migration order ("by how many piecemeal shortcuts each pillar
retires"), from measure.py on next 7a52806b3 (docs/plans/CODE-HEALTH-BASELINE.md section 4). Counts are call sites
or definitions in non-test library code. "Retires" means the pillar's enforced design makes the site unnecessary,
not that the site is wrong today.

## Pillar 1: NUL-bounded cursor interfaces (retires the most shortcuts)

| site | count | what the pillar removes |
|---|---|---|
| `strz` (boundary/src/strz.rs) | 325 call sites | becomes the exception with a reason per site |
| `strz_n` fixed-head shortcut | 22 | gone: the cursor stops where the engine stops |
| `strz_opt` | 67 | folds into the cursor (an absent pointer is a cursor state) |
| `wcsz` / `wcsz_n` (wide strings) | 120 / 21 | the same, for `wchar_t` |
| `num_compat::strtol_short` + `STRTOL_HEAD` cap (boundary/src/posix/s08_numeric.rs:310) | 1 + cap | the head copy and its cap go; one pass reads to the end of the number |
| `strtod_head`, `strtof_head`, `strto_float_head`, `parse_float_head` | 4 functions | same |
| `rfind_n`, `find_n`, `read_head` | 3 | candidates; check each against the cursor |

Measured shortcut pairs total 15; pillar 1 covers 7 of them (`strz_n`, `strz_opt`, `wcsz_n`, `strtol_short`,
`strtod_head`, `rfind_n`, `parse_i64_short` jointly with pillar 2).

## Pillar 2: one engine per job (entry points are thin adapters)

| site | evidence |
|---|---|
| integer grammar twice: `core/num/parse.rs` `parse_i64` beside `parse_i64_short` | `parse_i64_short` re-implements the decimal common case. Its stated reason is one program's pattern ("bash's `legal_number` probes names") |
| `strftime` twice: `core/time/fast.rs` (the "fast lane", `directive` 64 decisions) beside `core/time/format.rs` (`convert` 69, `direct` 65) | 7 shared exact 8-line windows; the fast lane's contract is "the same bytes as the general engine" |
| libm entry wrappers in `boundary/src/mathret.rs`: `elem`, `elem_fast`, `elem_fast_cold`, `elem32_onepass`, `elem32_onepass2`, `elem32_onepass_cold`, `cplx`, `cplx2`, `cplx_fast`, `cplx_fast_cold`, `sincos_fast` | 15 tier-named functions in one file. One generic adapter with the unit and mode as type parameters (pillar 6) would replace the family |
| logic in the boundary: `boundary/src/netaddr.rs::digits_dots` (64 lines) beside `legacy/src/inet_compat.rs::digits_dots` (15) | pillar 2's rule "boundary crates cannot loop over input" would refuse the boundary body |
| export families repeated by hand: `boundary/src/posix/s17_users.rs` (42 renamed-copy windows: `*pwent`/`*grent`/`*spent`), `s05_ctype.rs` (12 classes x 3 entries), `s16_nameservices.rs` (26), `s04_strings.rs` (19), `netdb.rs` (18) | 1 183 of boundary's renamed-copy lines. Generate the adapters from a table (pillar 4) or one macro per family |
| libm tiers: `math/src/fast64/quick.rs` (26 tier functions), `quick_log.rs` (16), `trig/quick.rs` (8), `fast_special.rs` (8), `fast32.rs` (7); 106 tier functions in math | the "tiers in front of structures" of the premise. Leave to the libm rework (LIBM-DESIGN-ANALYSIS); a pillar-2 rule only stops new tiers that re-implement a kernel |

## Pillar 3: derive once, by construction

| site | evidence |
|---|---|
| memo statics in boundary: `conv.rs` LAST, `options.rs` LAST, `report.rs` LAST_NAME/LAST_MORE/LAST_LEN/LAST_LINE/LAST_LOCK, `thread.rs` CACHE/CACHE_BYTES, `fork.rs` LAST, `ld/tls.rs` DYNAMIC_SEEN, `gai_async.rs` GROUP_HINT | 16 memo statics, each remembering an earlier answer beside the structure that owns it |
| legacy `intl.rs` MEMO/MEMO_NAME and R_LAST/R_PREV | 4 more (gettext's last-lookup memos) |
| loader lookup tiers: `ld/src/symbols.rs` (12 tier-named functions) | the loader record (LOADER-OBJECT-RECORD precedent) is where these facts belong |
| `boundary/src/cpu.rs::features_cached`, `legacy/src/global_locale.rs::query_cached` | memo-named functions beside their base |

## Pillar 4: build time by default

| site | evidence |
|---|---|
| the hand-written export families (pillar 2 row) | a table plus a generator, like `s10_math_gen.rs` already is |
| `core/printf.rs` (2 396 lines; `parse_from` 169 lines / 67 decisions, `field` 119 / 60, `render_simple` 130) | the directive parse could be a generated table; reviewer call |

## Pillar 5: phase attribute

Not visible in these signals (they read code shape, not placement lists). No evidence from this story.

## Pillar 6: mode and capability as types

| site | evidence |
|---|---|
| stdio fast/slow pairs: `getc_slow`, `getc_slow_general`, `putc_slow`, `fgets_slow`, `fputs_slow`, `fread_slow`, `fwrite_slow`, `getwc_slow`, `getwc_c_slow`, `front_lock_fast`, `lock_fast`/`lock_slow` | a sound split today (inline path, cold refill). Single-thread mode as a type would remove the run-time lock-mode checks that pick between them |
| `mathret.rs` `Unit::Sse` value and `const HW: u8` parameters across the wrapper family | already half a type. Finishing it lets one wrapper serve every unit |

## Not retired by any pillar (route separately)

- **xtask size** (tooling, 42 k lines, read by agents every run): `affected.rs` 7 199 code lines; `so.rs` 4 331;
  `bench.rs::run` 329 lines / 134 decisions; `headers/rows.rs::build` 319 / 141; `plants.rs::run_copy` 276 / 113;
  `main.rs` lines of 2 498 and 1 824 characters (the static-check list on one line); 4 100 lines over 120
  characters; 1 210 comment lines of history narration (`affected.rs` 302). Suggest an XTASK-SPLIT story after the
  ratchet lands (it stops growth; a split is the cleanup). It serves goals E1 and E3.
- **Long library functions not tied to a shortcut**: `ld/link.rs::link` (179 / 73), `ld/dlopen.rs::load_set` (170),
  `locale/collate.rs::parse` (153, depth 9), `core/charmap/mod.rs::parse` (150), `core/names/dns/text.rs::rdata_text`
  (137), `collate-root::source` (136). Leave each to the next story that touches its code: the ratchet forbids
  growth, so the touch is the time to split.
- **Reviewer question**: `core/pattern/regex_oracle/`, a frozen verbatim copy of the regex engine (about 540 lines
  shared with `pattern/regex/`) kept as a test oracle. Is a frozen copy the right oracle, or should differential
  tests compare against the reference probes?
