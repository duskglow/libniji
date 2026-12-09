---
order: 3270
---
area: `SCHED_NORMAL`, `SCHED_EXT` and the nine `SCHED_FLAG_*` names in `<sched.h>` (`_GNU_SOURCE`, C++)
libniji: Defined with the `sched_setattr`/`sched_getattr` declarations (D-24.12, owner ruling R3), with the kernel's values (`SCHED_NORMAL` 0, `SCHED_EXT` 7, `SCHED_FLAG_RESET_ON_FORK` 0x01 to `SCHED_FLAG_UTIL_CLAMP_MAX` 0x40, `SCHED_FLAG_KEEP_ALL`, `SCHED_FLAG_UTIL_CLAMP`), spelled as `<linux/sched.h>` spells them so the two headers can be included in either order; `SCHED_FLAG_ALL` is not defined. Each is usable in `#if` and as an integer constant expression.
glibc: Undefined on the 2.39 reference in every configuration probed; defined where libniji defines them, with the same values and the same `#if` and constant-expression use, on Debian trixie's 2.41 (black-box probe, HEADERS-FORMS-FOLLOWUPS-2).
decision: D-24.12; owner ruling R3. No compat option: the names are in the GNU namespace only, a program that tests `#ifdef SCHED_EXT` takes its fallback only where the name is absent, and the values are the kernel's.
clauses: no clause ID
