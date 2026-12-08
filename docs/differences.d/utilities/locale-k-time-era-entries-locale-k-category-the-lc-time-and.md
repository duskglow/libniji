---
order: 60
---
area: `locale -k time-era-entries`, `locale -k category` (the `LC_TIME` and `LC_IDENTIFICATION` keywords of a locale loaded from a file)
libniji: Prints exactly the item's own data: its string up to the first NUL byte. No compatibility option (ruling #6247).
glibc: Prints other text for these two keywords.
decision: ruling #6247; record `records/decisions/D-31/D-31.17.toml`
clauses: `s31_7_g_4`
