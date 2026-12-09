//! SHADOW-PROBE-FROM-HASH: the initial thread's registry words move into its own block before
//! `main` (D-22.20), found by the same probe that placed the entry, from the thread pointer's
//! hashed slot. Each slot spans a page, so a search from slot 0 faulted in one page per slot
//! before the entry: with the entry at a high hashed slot and its pages present, the carry must
//! take no page fault of the registry, and `errno` must still move. Each case runs in a forked
//! child (its registry chunks stay mapped there).
#![allow(clippy::unwrap_used, missing_docs)]

use niji_boundary::selftest::{carry_faults, in_child, ChildEnd};
use niji_boundary::sys::CSys;

/// Faults the two carries may take (one expected: the empty slot after the entry; a search from
/// slot 0 takes about one per slot before the entry: 10 or more at slot 11, 62 or more at 63).
const SLACK: i64 = 3;

/// A forked child's body.
type Body = fn(&CSys) -> i32;

fn check(index: usize) -> i32 {
    match carry_faults(index) {
        None => 10,
        Some((false, _)) => 11,
        Some((true, f)) if f > SLACK => 12,
        Some(_) => 0,
    }
}

fn at_11(_: &CSys) -> i32 {
    check(11)
}

fn at_63(_: &CSys) -> i32 {
    check(63)
}

fn at_0(_: &CSys) -> i32 {
    check(0)
}

#[test]
fn carry_reads_only_the_slots_from_the_hashed_index() {
    // Trace: no spec clause (D-22.20 carry of the initial thread's words; SHADOW-PROBE-FROM-HASH,
    // ruling #9730: the lookup probes from the hashed slot as the claim did).
    let cases: [(usize, Body); 3] = [(11, at_11), (63, at_63), (0, at_0)];
    for (index, body) in cases {
        let end = in_child(body).unwrap();
        assert_eq!(
            end,
            ChildEnd::Exited(0),
            "entry at hashed slot {index}: 10 = no memory, 11 = errno did not move or the empty slot was claimed, 12 = the carries faulted in more than {SLACK} pages (a search from slot 0 reads one page per slot before the entry)"
        );
    }
}
