---
order: 1320
---
area: A login record's time after 2038-01-19 03:14:07 UTC (the 32-bit `ut_tv`, F38; owner ruling 2026-10-22, #415)
libniji: The seconds are unsigned: times to 2106-02-07 06:28:15 UTC are written and read back correctly (`logwtmp` and `logout` stamp them); a time outside `[0, 2^32)` is written as no time, `(0, 0)`, never wrapped. The bytes of every time before 2038 and the layout are glibc's; the C member stays signed, so C programs read it as `(uint32_t)ut_tv.tv_sec` after 2038. Gain: correct login times until 2106. Existing readers (`who`, `last`, `utmpdump`) read the member as signed and show 1901-1969 dates for such records. Compat placeholder COMPAT-9.
glibc: Not observable without changing the clock; its documentation does not say. A caller's 32 bits are written as given (byte-identical to libniji's).
decision: D-17.5
clauses: `s17_6_c_3`, `s17_6_c_5`, `users_products`
