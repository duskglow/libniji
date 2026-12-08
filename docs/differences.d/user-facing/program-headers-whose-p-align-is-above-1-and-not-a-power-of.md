---
order: 120
---
area: Program headers whose `p_align` is above 1 and not a power of two (§27; probe of ruling #5266)
libniji: Refused as malformed: `dlopen` fails with `<file>: malformed ELF object` and maps nothing; such a program or startup dependency is refused at startup (one ELF reader). Gain: security (malformed input is refused before anything is mapped). Registered flag: pending record `records/compat/COMPAT-26.toml` (ignored in a secure process)
glibc: An object with a `PT_LOAD` whose `p_align` is 3 loads; other values and segment types not probed (black-box gaps probe, `tools/probe/dl/gaps`)
decision: D-27.7 (reader rule); ruling #5294
clauses: `s27_1_f_0`
