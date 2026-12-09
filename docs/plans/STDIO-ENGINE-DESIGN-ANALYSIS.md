# STDIO-ENGINE-DESIGN-ANALYSIS: is there an underlying design we missed?

Story STDIO-ENGINE-DESIGN-ANALYSIS (research, no product code). Base: `next` at `b2af8d87f`. Every line
reference below is at that base.

**Question.** printf, scanf, strtod and strfmon share their formatting and parsing code. Are their gaps
against the reference library local fixes (allocations, `%If`, the fopen/fclose atomics), or are they the
cost of a design that was never made across the family?

**Answer: not local.** The family has sound shared cores: number to text (`num::format`) and the output
sink and buffer window (`Out`, `sc::Window`). But every engine in the family has the same shape: a fast
tier for the common inputs, layered over a general engine that was never made fast. The gaps against the
reference line up with the tier boundary, not with the features. Output that gives the same bytes costs
about 1,000 more instructions per call when it misses the printf fast tier (`%02d` 451 vs `%.2d` 1,482;
the reference takes 549 and 528). The paths with no fast tier at all are the ones furthest behind: wide
printf (3.8-5.6x), scanf (1.2-3.8x), strtof (4.2x), strtod on the general path (4.4x). The items already
known (`%If`, allocations, fopen/fclose) are real but are not the main cost. The missing design is **one
directive interpreter for output, one windowed input model for parsing, and one fast float-parse core**.
Section 4 describes them.

## 1. The map: entry points onto engines

| Engine (shared code) | Entry points | Where |
|---|---|---|
| printf format language: parse, read arguments, render | printf, fprintf, sprintf, snprintf, dprintf, asprintf, obstack_printf, the `_chk` forms, wprintf, fwprintf, swprintf (all from the C shims `csys/src/adapter/variadic.c:156-178`) | `crates/core/src/printf.rs` (parse `parse_from` :512, render `render_from` :1148, conversion `field` :1251) |
| printf **simple tier** (a second parser and renderer for byte output only) | the byte entry points above; never the wide ones | `printf.rs` :1502-2450 (`simple_conv` :1659, `SimpleFormat` :1813, `render_simple` :2124); boundary dispatch `crates/boundary/src/printf.rs` `format_routed` :295, `format_planned` :328, `render_lone` :352, `render_pair_s` :413, per-stream plan cache `PlanCache` (`printf.rs` :1974, D-12.21) |
| Output sink (one model for every destination) | stream (`ToStream`, boundary `printf.rs` :684, over `sc::Window`, `crates/legacy/src/stdio_compat.rs` :1802, D-12.19), caller buffer (`ToBuffer` :970), descriptor (`ToFd`, 4 KiB stack buffer), heap (`Collect` :654), wide buffer (`ToWideBuffer` :1055, one unit at a time :1063) | `Out` trait, core `printf.rs` :906 |
| Number to text: exact decimal expansion, rounding, `%e %f %g %a` | printf (general and simple tiers), strfromd, ecvt/fcvt/gcvt family (`crates/legacy/src/num_compat.rs` :14), strfmon (`crates/core/src/monetary.rs` :426) | `crates/core/src/num/format.rs` (`format_float` :404) |
| Text to number | strtol family (`num::parse::parse_i64` :126, bounded-head tier `parse_i64_short` :149, boundary `strtol_narrow` `s08_numeric.rs` :306, head 20 bytes :35); strtod (short tier `parse_f64_short` :370, then the general `parse_float` :299; `num_compat.rs` :246-256); strtof (general only, `num_compat.rs` :240-243); scanf floats (general only, `scanf.rs` :1064) | `crates/core/src/num/parse.rs` |
| scanf format language | scanf, fscanf, sscanf and the wide forms, three symbol sets (`variadic.c` :184-198) | `crates/core/src/scanf.rs` (`scan` :969, one directive at a time, D-12.24); integer fields have their own parser `read_int` :530, not `num::parse`; float fields are copied to a `TryVec` (:610), then `parse_float` (:1064) |
| scanf input | a string (`Text`, boundary `crates/boundary/src/scanf.rs` :103), a byte stream (`Bytes` :123, `sc::getc` per unit), a wide stream (`Wide` :141) | `Input` trait, `scanf.rs` :70: one unit per dynamic call, one unit of pushback |
| Locale access | printf `Env::new` reads the locale, `errno` and MXCSR on each general call (boundary `printf.rs` :43-47; the simple tier skips it, :52-55); scanf `run` reads them on each call (`scanf.rs` boundary :78-80) | `crate::locale::current` |

So "one number-formatting core" and "one output buffering model" **already exist** and measure well
(section 2.3). There is **no** shared core for format interpretation: printf has two parsers and two
renderers (general and simple), and wide output reaches only the general one. There is no shared input
model either: strtol reads a bounded head of the string (`s08_numeric.rs` :306-314), strtod and sscanf
measure the whole string first (`strz::strz`, `crates/boundary/src/strz.rs` :576-578), and scanf pulls one
unit at a time through a dynamic call.

## 2. The gaps, measured

**Method.** `docs/plans/STDIO-ENGINE-DESIGN-ANALYSIS/` holds the probe (`stdio_family.c`), the runner
(`run_counts.sh`), the stock-side allocation counter (`allocshim.c`, LD_PRELOAD, counts
malloc/calloc/realloc calls; the host build only) and the summariser (`summary.py`). The runner builds the
probe as `cargo xtask bench` does: libniji static over `niji-crt1.o` and `libc.a` with `-O2 -fno-builtin`;
the reference dynamic. It then runs each build 3 times with `CBENCH_COUNTERS=1` (the counters of
`bench/c/cbench_counters.h`). Each function is called through a volatile pointer. Figures are the median
instructions per call of the 3 runs, column 3 of the `ctr` line (the user-only column reads 0 in the
static libniji build; on the host build columns 3 and 7 agree within 0.2%, for example 589.1 and 588.2).
Spread between runs: at most 0.08% on every row except fopen+fclose (8.3%, system calls). The
host was the Haswell-EP build host (Xeon E5-2697 v3), reference glibc 2.39 (Ubuntu 2.39-0ubuntu8.9),
gcc 13.3. Products: `cargo xtask so` at `b2af8d87f`, `libc.a` sha256 `84b7abe1...`. The 11 result texts
the probe prints agree between the two libraries. The C locale throughout.

### 2.1 printf: the cost follows the tier, not the work

Each pair gives the same output. The left row is taken by the simple tier, the right row by the general
engine.

| Simple tier | libniji | ref | General engine | libniji | ref | libniji step | ref step |
|---|---:|---:|---|---:|---:|---:|---:|
| `%d` | 475.8 | 589.2 | `%1$d` | 1491.9 | 1070.9 | +1016 | +482 |
| `%02d` | 450.8 | 549.3 | `%.2d` | 1481.8 | 527.5 | +1031 | -22 |
| `%x` | 452.0 | 529.5 | `%o` | 1522.4 | 552.8 | +1070 | +23 |
| `%s` | 177.3 | 377.5 | `%.100s` | 1346.3 | 443.7 | +1169 | +66 |
| `%.2f` | 1095.2 | 1522.5 | `%1$.2f` | 1841.3 | 1969.2 | +746 | +447 |
| fprintf `%d\n` | 666.5 | 697.6 | fprintf `%1$d\n` | 1719.4 | 1179.4 | +1053 | +482 |

Other general-engine rows: `%.*s` 1421.3 vs 423.6 (3.36x), fprintf `%.*s\n` 1622.4 vs 532.5 (3.05x), `%p`
1473.4 vs 587.8 (2.51x), `%a` 2364.0 vs 926.8 (2.55x), `%-30s` 598.0 vs 507.7 (1.18x). Simple-tier rows
are ahead: `%lld` 0.90x, 8 or 9 `%d` 0.87x/0.88x, `%.3f` 0.67x, `%g` 0.79x.

The reference has no comparable cliff except for positional arguments. libniji pays about 1,000
instructions whenever the simple tier declines, whatever the conversion. `%.Ns`, `%.*s`, `%o`, `%p` and
`%.Nd` are ordinary in real programs.

**Where the 1,000 go.** Profile: `perf record -e instructions:u` of `gen.c` case 0 (2,000,000 ×
`snprintf("%.2d")`, libniji static; `run_profile.sh`, the same directory). `parse_from` 24.6%,
`render_from` 21.8%, `format_at` 13.3% (the inline `Parsed` and the arguments array set up), the failed
simple-tier attempt (`simple_conv` 7.8% + `format_planned` 5.8%), zero-fills of those inline buffers
(`machine_fill_avx2` 2.8% + `conv::fill` 2.7%), `printf_va::read` 3.6%. The integer conversion itself
(`u64_digits`) is 1.4%. The cost is the engine's frame: it parses the whole format into a 16-piece
structure (core `printf.rs` :148, :505), reads every argument into an array, then renders in a second
pass (boundary `printf.rs` :534-596). That frame is paid after a first parse by the other tier has
already failed.

### 2.2 Paths with no fast tier

| Row | libniji | ref | ratio | Engine path |
|---|---:|---:|---:|---|
| swprintf `L"%d"` | 2107.6 | 548.8 | 3.84 | general only; per-unit `ToWideBuffer` |
| swprintf `L"%ls"` | 2230.3 | 400.6 | 5.57 | same |
| fwprintf `L"%d\n"` | 3710.6 | 967.5 | 3.84 | same, through the stream codec |
| sscanf `"%d"` | 1191.9 | 993.6 | 1.20 | scanf engine, `Text` input |
| sscanf `"%d %d"` | 1919.1 | 1403.1 | 1.37 | |
| sscanf `"%x"` | 1192.9 | 996.6 | 1.20 | |
| sscanf `"%lf"` (16 digits) | 3922.5 | 2252.6 | 1.74 | field copied, general `parse_float` |
| sscanf `"%lf"` (`2.5`) | 2083.3 | 1459.5 | 1.43 | the same; strtod takes 226.3 for this text |
| sscanf `"%63s"` | 1866.8 | 681.1 | 2.74 | per-unit text copy |
| sscanf `"%63[^=]"` | 1532.5 | 663.2 | 2.31 | |
| fscanf `"%d"` (memory stream) | 3168.0 | 836.0 | 3.79 | per-unit `sc::getc` |
| strtof `"3.14159"` | 3834.7 | 903.6 | 4.24 | general `parse_float` only |
| strtod `"1e300"` | 6207.5 | 1400.1 | 4.43 | misses the short tier |
| strfmon `"%n"` | 3262.8 | 2280.0 | 1.43 | `format_float` + monetary layout |
| strfmon `"%=*#10.2i"` | 4141.0 | 2613.5 | 1.58 | |

Profiles (same method). In swprintf `L"%d"`, `render_from` takes 37.7%, `parse_from` 17.5%, and
`text::decode` 8.4%: the narrow digit text is decoded back into wide units (core `printf.rs` :819, :884).
In fscanf `"%d"`, the per-character stream access takes about 60% (`getc_raw` 19.4%, `store_read` 10.5%,
`State::getc` 7.4%, `Input::next` 7.1%, `load` 6.0%, `ungetc_raw` 5.5%); the output side has a held
window (D-12.19), the input side none. In sscanf `"%d"`, `read_int` takes 27.1%, `scan` 23.6% and the
dynamic `Text::next` 12.5%; `strlen` of the input is 3.2%.

The strtod short tier shows what a fast core is worth: `"3.14159265358979"` 408.4 vs 1159.0 (0.35x),
`"2.5"` 226.3 vs 691.3 (0.33x). The same function on the general path is 4.4x behind.

### 2.3 What is sound

- **Number to text.** `%f` of 1e300: 17,944 vs 108,897 (0.16x). `%.17g` 0.59x. strfromd `%g` 0.60x,
  `%.17g` 0.48x. `%e` 0.89x. `%Lf` 0.97x. One core serves printf, strfromd, the ecvt family and strfmon.
  Only `%a` (2.55x) is behind, and it runs on the general printf engine.
- **Output sink and window.** The simple-tier rows above are ahead of the reference on every
  destination: buffer, stream (fprintf `%d` 0.96x, `%.2f` 0.72x), descriptor (dprintf 1.06x, which
  includes the system call's user-side cost).
- **Integer parse.** strtol 0.86x, also with a 4 KiB tail (0.84x: the bounded head avoids measuring the
  string). strtoul hex 1.30x is a local gap.
- **Stream lifecycle.** fopen+fclose 9,834.5 vs 9,498.3 (1.04x; instructions do not show the cost of
  atomic operations, so this does not settle the atomics item of STDIO-PERF-FOLLOWUPS). fmemopen+fclose
  0.69x (the reference: 2 allocation calls per call).

### 2.4 The known items, placed

- `%If` and grouped floats past 128 bytes, and output with a registered conversion, allocate where the
  reference does not (STDIO-PERF-FOLLOWUPS). These are all general-engine paths.
- asprintf `%d`: 822.9 vs 720.6 (1.14x). The reference made 1 allocation call per call. libniji collects
  into a `TryVec` and then copies into a fresh `malloc` block (boundary `printf.rs` :1101-1124): at least
  two allocations (the libniji side was not counted).
- sscanf `%lf` collects the field in a `TryVec` (`scanf.rs` :610). The reference made 0 allocation calls
  for it.
- fopen/fclose atomics: see 2.3.

These are local, but together they are small next to sections 2.1 and 2.2.

### 2.5 The cost of fixing one tier at a time

The brief store holds 8 briefs for one `ls` row family (PERF-SPRINTF-CHK, -LS, PARITY-SPRINTF-CHK-LS-2,
PERF-SPRINTF-CHK-NLINK 1-5), 4 for PRINTF-NO-HEAP and 4 for STDIO-WIDE-BYTE-READS. The PRINTF-NO-HEAP
chain began because removing allocations from the general engine made `%f` of 1e300 186% slower
(18,444 to 52,845; "three format passes", PRINTF-NO-HEAP-2's premise). D-12.23 records a plan cache for
the buffer path that did not pay. The decision comments in the dispatcher (boundary `printf.rs` :283-294,
:1035-1037) record 2 to 15 instructions won or lost as the tiers moved each other's registers. A fix to one
row's tier does not move the rows on other tiers, so the work repeats per workload.

## 3. Decision rule and verdict

Rule, stated before the measurements: a missing design is indicated if the gaps cluster on a structural
boundary shared across entry points (a tier, an input model) rather than on individual conversions or
items. They do. The same conversion is ahead on one tier and 2.5-3.4x behind on the other (2.1). Every
path without a fast tier is behind by 1.2-5.6x (2.2). The shared cores that do exist are ahead (2.3).
**Verdict: a design is missing for format interpretation and for input. Number formatting and output
buffering are sound.**

## 4. Candidate designs

### A. One directive interpreter for printf (narrow and wide, every destination)

The design:

- Walk the format once. Each directive is decoded into a register-sized spec, its argument is read
  from the `va_list` in order, converted into a stack scratch, padded and written to the `Out`.
- No whole-format parse, no argument array, no second pass.
- Positional formats (the first `$` seen) take a types pre-pass that records only the argument classes,
  then the same loop with indexed reads. The reference also pays more for positional formats (+482).
- The fortified `%n` rule needs a pre-scan only for a `_chk` call whose format is in writable memory.
  That case is rare and is checked by address first (boundary `printf.rs` :555).
- Generic over the output unit. Numbers are produced as ASCII bytes and widened when written, so there
  is no `text::decode` per conversion. Wide output gets the same speed as narrow.

The simple tier's own numbers show what the loop costs: about 450-475 instructions for a `%d`-class
format (2.1). This design would be the one engine. The simple tier, `render_lone`/`render_pair_s`, the
bare `%s` case and probably the plan cache (D-12.21) would be removed only after measurement shows the
new loop matches their rows. The ratchet stays: no `bench/instr_limits.tsv` row may get slower.
Registered conversions (D-12.8) stay a branch inside the loop.

### B. One windowed input model for scanf and the strto family

The design:

- `Input` lends a slice of what is available (a stream's read buffer, or the string read in bounded
  chunks, as strtol's head does) plus a consume count. It replaces the per-unit dynamic `next`/`back`.
- Field state machines run over the slice and refill at its end, mirroring the output window (D-12.19).
- Integer fields use the `num::parse` integer core, so strtol and scanf share one parser.
- Float fields pass the slice in place to the float core (C). They copy only when a field straddles a
  refill.
- sscanf and strtod no longer measure the whole string first.

### C. One fast float-parse core

Make the general `parse_float` fast for the ordinary inputs instead of keeping a separate short tier:

- The Eisel-Lemire method (D. Lemire, "Number Parsing at a Gigabyte per Second", Software: Practice and
  Experience 51(8), 2021), with Clinger's exact fast path (W. D. Clinger, "How to Read Floating Point
  Numbers Accurately", PLDI 1990) for small exponents.
- The big-number path only for the rare inputs these methods cannot settle.
- One core for F32, F64 and F80 callers: strtof, strtod, strtold, scanf and the wide forms.

Both are published papers, which count as specifications under the clean-room rule. Target rows:
strtof 4.24x, strtod `1e300` 4.43x, sscanf `%lf` 1.74x.

### What stays local

strfmon (1.4-1.6x; cause not profiled), strtoul hex (1.30x), asprintf's copy (1.14x), the
STDIO-PERF-FOLLOWUPS items.

## 5. Decisions needed (the owner's)

1. **printf: one engine (A), or widen the simple tier?**
   - (a) Prototype A as a measured story, with a gate: every `bench/instr_limits.tsv` printf row no
     slower, and the general-engine rows of 2.1 within 10% of their simple-tier twins.
   - (b) Widen the simple tier to `%.Ns`, `%.*s`, `%o`, `%p`, `%.Nd` and wide output.
   - (c) Status quo.

   **Recommend (a).** (b) is cheaper now, but it is the pattern section 2.5 measures.
2. **Input: windowed model (B), one story covering scanf and the strto entry points?**
   - (a) Yes.
   - (b) Only fscanf's stream access (the 3.79x row).

   **Recommend (a)**, after C, because B hands its float fields to C.
3. **Float parse core (C) from the cited papers?**
   - (a) Yes, replacing the separate short tier.
   - (b) Add an F32 short tier only.

   **Recommend (a).**
4. **STDIO-PERF-FOLLOWUPS, queued:**
   - (a) Run it as briefed.
   - (b) Run only its fopen/fclose atomics item now, and fold the printf allocation item into A, which
     rewrites the code it touches.

   **Recommend (b)** if decision 1 is (a); otherwise (a).
5. **Order.** Recommend C, then A, then B. C is the smallest and has the largest ratios. A covers the
   most entry points. B depends on C.
