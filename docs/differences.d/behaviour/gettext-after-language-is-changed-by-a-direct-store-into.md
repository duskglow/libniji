---
order: 2510
---
area: gettext after `LANGUAGE` is changed by a direct store into `environ` (no library call)
libniji: Where `LANGUAGE` was found is remembered between lookups (ruling #504, GETTEXT-ENV-SCAN): a new pointer stored into `LANGUAGE`'s own slot, a `putenv` string edited in place, a new `environ` and every `setenv`/`putenv`/`unsetenv`/`clearenv` are seen at the next lookup; `LANGUAGE` made to appear by a store into another slot (or by renaming a `putenv` string in place), and a `LANGUAGE` entry stored before the remembered one, are seen only after the next of those calls. Gain (performance): with a 2,000-variable environment the lookup no longer scans the environment per call (STRESS-ENV-AUDIT 2026-10-21: `gettext_found` 638 -> 11,767 instructions per call before, glibc 444 -> 455).
glibc: Sees every such store at once for a message not yet translated (probed 2026-10-21, a development machine, glibc 2.39, `spec/behaviour/env-cache-direct.probe.c`); a message already translated keeps its translation (row "gettext after `LANGUAGE` changes").
decision: D-7.5, ruling #504
clauses: `s7_7_c_4_env_memo`
