---
order: 3150
---
area: `localedef --big-endian`
libniji: Refused: `[error] big-endian output is not supported`, status 4 (libniji currently supports only little-endian x86-64, and no libniji program reads big-endian locale files yet; big-endian output is on the roadmap). No compat option: there is no reader for the output (ruling requested).
glibc: Writes the locale files big-endian, status 0.
decision: D-31.26
clauses: `s31_8_i_1`
