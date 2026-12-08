---
order: 3050
---
area: `getumask` declaration (`<sys/stat.h>` under `_GNU_SOURCE`; slice 7; ruling #6377)
libniji: Not declared: libniji declares only what it exports and exports no `getumask`, so a call fails at compile time. Gain: no declaration whose call cannot link. Compatibility option COMPAT-32, not implemented.
glibc: Declared as `extern __mode_t getumask (void)`; no library version defines it.
decision: D-X.117 (extends D-X.113)
clauses: no clause ID (header content)
