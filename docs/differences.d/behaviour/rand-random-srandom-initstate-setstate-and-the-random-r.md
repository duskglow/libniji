---
order: 3270
---
area: `rand`, `random`, `srandom`, `initstate`, `setstate` and the `random_r` family: the value sequences (§9.2, §9.3)
libniji: libniji's own documented additive-feedback generator (`niji::random::AdditiveFeedback`; OD-13 option (b), spec/ERRATA.md E5). Deterministic: for a given seed and state size (8, 32, 64, 128 or 256 bytes) the sequence is fixed across libniji versions, the default state is seeded with 1, seed 0 gives seed 1's sequence, and values are in `[0, 2^31-1]`. The state buffers' contents and `struct random_data`'s fields are libniji's own layout (D-9.4). Not the reference's: a program that expects the reference's values for a seed (unseeded `rand()` is 1804289383, 846930886, ... there) gets different values. The same as the reference: `rand_r` (black-box probe of seeds 0, 1, 7, 42, 127773, 2^31-1, 2^31 and 2^32-1, 1,000 values each) and the `drand48` family (bit-exact, §9.4).
glibc: Its own sequence for each seed and state size.
decision: OD-13; D-9.3 (owner ruling 2026-12-08 keeps OD-13; no compat option: a flag giving the reference's sequence is the change that ruling declined)
clauses: `s9_2_c_0`, `s9_3_c_0`, `s9_3_g_0`
