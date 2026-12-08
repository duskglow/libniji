---
order: 110
---
area: Objects whose `e_ehsize` is not 64, the ELF64 header size (§27; probe of ruling #5266)
libniji: Refused as malformed: `dlopen` fails with `<file>: malformed ELF object` and maps nothing; such a program or startup dependency is refused at startup (one ELF reader). Gain: security (malformed input is refused before anything is mapped). Registered flag: pending record `records/compat/COMPAT-25.toml` (ignored in a secure process)
glibc: An object with `e_ehsize` 0 loads; other values not probed (black-box gaps probe, `tools/probe/dl/gaps`)
decision: D-27.7 (reader rule); ruling #5294
clauses: `s27_1_f_0`
