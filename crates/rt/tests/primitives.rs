//! Runtime mechanism tests.
//!
//! Hand-written, not generated: these verify internal runtime primitives, which
//! have no spec clause of their own. Each test names the primitive and the spec clauses whose
//! guarantees depend on it, for example `ip3_rawmutex_zero_init_is_unlocked` (spec §22.4 static
//! initializer, decision D-22.1).
