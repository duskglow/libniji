# EBC-DERIVE-ONCE: locale and CPU facts reachable only through a record built once

Id: EBC-DERIVE-ONCE
Kind: code
Priority: 75
Size: L
Host: -
Model: opus
Effort: high
BUDGET: 180 tool calls / 350k
Premise: EFFICIENT-BY-CONSTRUCTION pillar 3 (design analysis section 5). Facts derived from stable inputs are derived again per call, with a memo added after the fact: 14 `*Memo`/`*Cache` types and 10 memo statics; `locale::current()` is followed by a derivation at 83 call sites; strptime rebuilds its name tables per call (inventory #9: 4870 instructions, reference 465). The loader already has its record: LOADER-OBJECT-RECORD's counts were first `dlsym` 491,766 -> 445,873, `dlopen` of 52 libraries 29.78M -> 15.99M.

## The change
1. **`LocaleFacts`**, built where a locale is made (`setlocale`, `newlocale`, the C locale at build time). It holds what the hot paths derive today: radix and separators (strtod, printf), grouping, class tables, and strptime's and strftime's name tables. STRPTIME-SETUP-ONCE is the first adopter; coordinate so its fix lands as a field of this record, not as a new memo.
2. **`CpuFacts`**, decided at start (it is already start-up state). The per-scan `cpu::ready()` then has nothing left to check: remove it from `byte_len` and the other 8 sites, or show it is free.
3. **Visibility.** Readers of raw inputs (locale data parsing, CPUID) are `pub(in <record module>)`.

## Enforcement (acceptance criterion: show that the wrong way fails to compile or fails precheck)
- Reading a raw locale item outside the record module fails to compile (show the error).
- A new `*Memo`/`*Cache` type, `OnceLock` or memo static outside a record module fails precheck without an allow-list row naming its key (PRECHECK-WASTE-CHECKS's list). Baseline the 14 types and 10 statics. Plant both.

## Acceptance
- strptime's inventory rows: from 4870 toward the reference's 465. Report the measured result and the remaining gap.
- No `bench/instr_limits.tsv` row slower. setlocale and newlocale rows: report the cost of building the record. It must not move work to start-up: setlocale is not on the start-up path, and the C locale's record is a constant.
- Start-up pair rows unchanged (§9 of the developer flow reference: start-up code).

**JOBS:** gate, plants, counts.
