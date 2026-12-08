---
order: 130
---
area: glibc-internal `dlopen` mode bits `0x01000000`-`0x80000000` (§27, phase 14; probe P-1)
libniji: Reserved for libniji: `dlopen` with any of the eight bits set returns `NULL` and `dlerror()` gives `invalid mode parameter`, like every other bit outside `RTLD_LAZY`, `RTLD_NOW`, `RTLD_NOLOAD`, `RTLD_DEEPBIND`, `RTLD_GLOBAL`, `RTLD_NODELETE`. libniji owes glibc's internal meaning of these bits nothing; they stay available for a possible future libniji-defined use (none planned; any use is a new public-interface decision).
glibc: These bits are internal, undocumented flags in glibc (some used for profiling; confirmed by glibc's maintainers, 2026-11-13). No compatibility option: they are not a public interface (owner ruling DLOPEN INTERNAL MODE BITS, 2026-11-13).
decision: D-27.40; owner ruling DLOPEN INTERNAL MODE BITS
clauses: `s27_1_f_0`
