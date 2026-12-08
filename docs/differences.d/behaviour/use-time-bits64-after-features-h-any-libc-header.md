---
order: 10
---
area: `__USE_TIME_BITS64` after `<features.h>` (any libc header)
libniji: Defined to 1 in every configuration (a program's own earlier definition replaced), as the reference's 2.41 headers define it on x86-64, where `time_t` is 64 bits in every configuration. Gain: software that tests it for 64-bit time (util-linux's libuuid exports `uuid_time64@UUID_2.40` only where it is defined) builds as on a current distribution. No compatibility option: a program that needs the 2.39 state writes `#undef __USE_TIME_BITS64` after its first libc header (features.h is read once).
glibc: Not defined in any configuration (black-box probe of 67 configurations, HEADERS-STAGE2-GAPS-I).
decision: D-X.178; owner ruling #8776
clauses: no clause ID (features.h has no spec clause for it)
