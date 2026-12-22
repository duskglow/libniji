//! The `STB_GNU_UNIQUE` table `dlopen` keeps (`niji_ld::reloc::GrowTable`, DL-LIBSTDCXX): no limit
//! on entries or name bytes but memory, a rollback to a mark, a failed record that leaves the table
//! as it was, and a diagnostic for that failure that names what ran out (never "malformed": the
//! object's tables are sound). The loader backs the table with its own mappings; here a `Vec`, and
//! one capped at a known size stands in for memory running out.
//!
//! Trace: s27_1_g_0 (one definition per unique name for the namespace); the out-of-memory
//! diagnostic: no spec clause (spec/security/threat-model.md rule 4, failures say what failed).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation)]

use niji_ld::elf::Sym;
use niji_ld::reloc::{unique_key_hash, GrowTable, RelocError, Stack, UniqueEntry};
use niji_ld::symbols::{Def, Found, LookupError, UniqueRegistry, UNIQUE_NO_MEMORY};

/// A `Vec` that refuses to hold more than `cap` items.
struct Capped<T> {
    v: Vec<T>,
    cap: usize,
}

impl<T: Copy> Stack<T> for Capped<T> {
    fn items(&self) -> &[T] {
        &self.v
    }
    fn try_extend(&mut self, more: &[T]) -> bool {
        if self.v.len() + more.len() > self.cap {
            return false;
        }
        self.v.extend_from_slice(more);
        true
    }
    fn truncate(&mut self, n: usize) {
        self.v.truncate(n);
    }
}

fn found(obj: usize, k: u64) -> Found {
    let st = Sym { name: 0, info: 0x1a, other: 0, shndx: 1, value: k, size: 4 };
    Found { obj, def: Def { sym: k as u32, st, version: 1, hidden: false } }
}

fn version(k: usize) -> &'static [u8] {
    if k.is_multiple_of(2) { b"" } else { b"GLIBCXX_3.4" }
}

/// s27_1_g_0: 5000 names (about 90 KiB of keys) are all kept, each under its own version only; a
/// rollback forgets exactly the entries after its mark.
#[test]
fn s27_1_g_0_unique_table_keeps_every_name_and_rolls_back() {
    let mut t: GrowTable<Vec<UniqueEntry>, Vec<u8>> = GrowTable::new(Vec::new(), Vec::new());
    let names: Vec<Vec<u8>> = (0..5000).map(|k| format!("_ZN11unique_name{k}E").into_bytes()).collect();
    for (k, n) in names.iter().enumerate() {
        assert_eq!(t.find(n, version(k)), None, "entry {k} before it is recorded");
        t.record(n, version(k), found(k % 7, k as u64)).unwrap();
    }
    assert_eq!(t.len(), 5000);
    for (k, n) in names.iter().enumerate() {
        assert_eq!(t.find(n, version(k)), Some(found(k % 7, k as u64)), "entry {k}");
        assert_eq!(t.find(n, version(k + 1)), None, "entry {k} under the other version");
    }
    t.truncate(1000);
    assert_eq!(t.len(), 1000);
    assert_eq!(t.find(&names[999], version(999)), Some(found(999 % 7, 999)), "an entry before the mark stays");
    assert_eq!(t.find(&names[1000], version(1000)), None, "an entry after the mark is gone");
    t.record(&names[1000], version(1000), found(3, 77)).unwrap();
    assert_eq!(t.find(&names[1000], version(1000)), Some(found(3, 77)), "a name after the mark binds anew");
    assert_eq!(t.owners(999).collect::<Vec<_>>(), [999 % 7, 3]);
}

/// no spec clause: when either stack cannot grow, `record` answers `NoMemory`, the table keeps only
/// what it had (a later record that fits still succeeds), and the text says memory ran out.
#[test]
fn unique_table_out_of_memory_keeps_the_table_and_says_what_ran_out() {
    // Key bytes run out: 6 of 10 used, then a name that fits with a version that does not.
    let mut t = GrowTable::new(Capped { v: Vec::new(), cap: 100 }, Capped { v: Vec::new(), cap: 10 });
    t.record(b"abcdef", b"", found(1, 1)).unwrap();
    assert_eq!(t.record(b"ghij", b"V1", found(2, 2)), Err(LookupError::NoMemory));
    assert_eq!((t.len(), t.find(b"ghij", b"V1"), t.find(b"ghij", b"")), (1, None, None), "the failed key left no entry");
    t.record(b"xyz", b"", found(3, 3)).expect("the failed key's bytes were taken back: 9 of 10 fit");
    assert_eq!(t.find(b"abcdef", b""), Some(found(1, 1)));
    // Entries run out: two fit, the third fails and leaves no key bytes behind.
    let mut t = GrowTable::new(Capped { v: Vec::new(), cap: 2 }, Capped { v: Vec::new(), cap: 100 });
    t.record(b"a", b"", found(1, 1)).unwrap();
    t.record(b"b", b"", found(1, 2)).unwrap();
    assert_eq!(t.record(b"c", b"", found(1, 3)), Err(LookupError::NoMemory));
    assert_eq!((t.len(), t.find(b"c", b""), t.find(b"b", b"")), (2, None, Some(found(1, 2))));
    t.truncate(1);
    t.record(b"c", b"", found(1, 3)).expect("after a rollback the freed entry is usable");
    // A rollback hands back the key bytes of the entries it forgets: 3 of 3 used, cut to 1, then 2 more fit.
    let mut t = GrowTable::new(Capped { v: Vec::new(), cap: 10 }, Capped { v: Vec::new(), cap: 3 });
    for n in [b"a", b"b", b"c"] {
        t.record(n, b"", found(1, 1)).unwrap();
    }
    t.truncate(1);
    t.record(b"d", b"", found(1, 4)).expect("a rollback returns its key bytes");
    t.record(b"e", b"", found(1, 5)).expect("a rollback returns its key bytes");
    assert_eq!((t.find(b"a", b""), t.find(b"b", b""), t.find(b"e", b"")), (Some(found(1, 1)), None, Some(found(1, 5))));
    // The text a failed relocation or dlsym prints after `<object>: `.
    let text = RelocError::Lookup(LookupError::NoMemory).message();
    assert_eq!(text, UNIQUE_NO_MEMORY);
    let s = String::from_utf8_lossy(text);
    assert!(s.contains("cannot allocate memory") && s.contains("unique symbol table") && !s.contains("malformed"), "{s}");
    assert_eq!(RelocError::Lookup(LookupError::NoSymtab).message(), b"malformed symbol tables\n", "a real table fault still says so");
}

/// s27_1_g_0: colliding bucket indices, duplicate `(name, version)` entries across namespaces via
/// `find_where`, and `truncate` rollback preserve exact insertion order and probe chains.
#[test]
fn s27_1_g_0_unique_table_collisions_find_where_order_and_truncate_chains() {
    let mut t: GrowTable<Vec<UniqueEntry>, Vec<u8>> = GrowTable::new(Vec::new(), Vec::new());
    // Find 8 distinct names that map to the exact same low 5 bits (bucket 0 mod 32) to force a
    // long linear-probe cluster.
    let mut cluster: Vec<Vec<u8>> = Vec::new();
    for k in 0..10_000usize {
        let cand = format!("sym_cluster_{k}").into_bytes();
        if (unique_key_hash(&cand, b"") & 31) == 0 {
            cluster.push(cand);
            if cluster.len() == 8 {
                break;
            }
        }
    }
    assert_eq!(cluster.len(), 8);
    for (i, name) in cluster.iter().enumerate() {
        t.record(name, b"", found(i + 1, i as u64)).unwrap();
    }
    // Duplicate key for cluster[0] in a second namespace (obj 100 and obj 200).
    let mark = t.len();
    t.record(&cluster[0], b"", found(100, 100)).unwrap();
    t.record(&cluster[0], b"", found(200, 200)).unwrap();
    // Same name, distinct versions must not collide into each other's result.
    t.record(&cluster[0], b"VER_A", found(101, 101)).unwrap();
    t.record(&cluster[0], b"VER_B", found(102, 102)).unwrap();

    // `find_where` returns the FIRST matching entry in insertion order.
    assert_eq!(t.find_where(&cluster[0], b"", |f| f.obj >= 100), Some(found(100, 100)));
    assert_eq!(t.find_where(&cluster[0], b"", |f| f.obj == 200), Some(found(200, 200)));
    assert_eq!(t.find(&cluster[0], b""), Some(found(1, 0)));
    assert_eq!(t.find(&cluster[0], b"VER_A"), Some(found(101, 101)));
    assert_eq!(t.find(&cluster[0], b"VER_B"), Some(found(102, 102)));

    // Truncating removes the tail of the probe cluster without breaking lookups of earlier entries.
    t.truncate(mark);
    assert_eq!(t.find_where(&cluster[0], b"", |f| f.obj >= 100), None);
    assert_eq!(t.find(&cluster[0], b"VER_A"), None);
    for (i, name) in cluster.iter().enumerate() {
        assert_eq!(t.find(name, b""), Some(found(i + 1, i as u64)), "cluster entry {i} intact after truncate");
    }

    // Truncating into the middle of the cluster and re-inserting keeps remaining entries reachable.
    t.truncate(4);
    for (i, name) in cluster[..4].iter().enumerate() {
        assert_eq!(t.find(name, b""), Some(found(i + 1, i as u64)));
    }
    for name in &cluster[4..8] {
        assert_eq!(t.find(name, b""), None);
    }
    t.record(&cluster[7], b"", found(77, 77)).unwrap();
    assert_eq!(t.find(&cluster[7], b""), Some(found(77, 77)));
}

/// s27_1_g_0: repeated `record` and `truncate` rollback cycles (as from failed `dlopen` attempts)
/// reclaim bucket slots so later unique symbols at fresh indices are never dropped when the table
/// stays small.
#[test]
fn s27_1_g_0_unique_table_repeated_truncate_reclaims_buckets() {
    let mut t: GrowTable<Vec<UniqueEntry>, Vec<u8>> = GrowTable::new(Vec::new(), Vec::new());
    t.record(b"anchor_sym", b"", found(1, 1)).unwrap();
    let mark = t.len();
    for round in 0..64usize {
        let name = format!("rolled_back_sym_{round}").into_bytes();
        t.record(&name, b"", found(2, round as u64)).unwrap();
        assert_eq!(t.find(&name, b""), Some(found(2, round as u64)), "round {round} visible before rollback");
        t.truncate(mark);
        assert_eq!(t.find(&name, b""), None, "round {round} gone after rollback");
    }
    t.record(b"final_sym", b"", found(3, 99)).unwrap();
    t.record(b"final_sym_2", b"", found(4, 100)).unwrap();
    assert_eq!(t.find(b"anchor_sym", b""), Some(found(1, 1)));
    assert_eq!(t.find(b"rolled_back_sym_0", b""), None);
    assert_eq!(t.find(b"final_sym", b""), Some(found(3, 99)), "first new key after rollbacks must be indexed");
    assert_eq!(t.find(b"final_sym_2", b""), Some(found(4, 100)), "second new key at fresh index must not be dropped by stale buckets");
}

/// s27_1_g_0: `truncate` clears stale bucket slots so re-inserting duplicate keys after a rollback
/// preserves first-recorded lookup order instead of aliasing a later entry.
#[test]
fn s27_1_g_0_unique_table_truncate_clears_stale_probe_order() {
    let mut t: GrowTable<Vec<UniqueEntry>, Vec<u8>> = GrowTable::new(Vec::new(), Vec::new());
    let mut bucket0: Vec<Vec<u8>> = Vec::new();
    let mut away: Option<Vec<u8>> = None;
    for k in 0..10_000usize {
        let cand = format!("stale_probe_{k}").into_bytes();
        let b = unique_key_hash(&cand, b"") & 15;
        if b == 0 && bucket0.len() < 2 {
            bucket0.push(cand);
        } else if b == 8 && away.is_none() {
            away = Some(cand);
        }
        if bucket0.len() == 2 && away.is_some() {
            break;
        }
    }
    assert_eq!(bucket0.len(), 2);
    let away = away.unwrap();
    let (anchor, dup_key) = (&bucket0[0], &bucket0[1]);

    // Entry 0 occupies bucket 0, entry 1 occupies bucket 8, entry 2 probes into bucket 1.
    t.record(anchor, b"", found(1, 1)).unwrap();
    let mark = t.len();
    t.record(&away, b"", found(2, 2)).unwrap();
    t.record(dup_key, b"", found(3, 3)).unwrap();
    t.truncate(mark);
    assert_eq!(t.find(anchor, b""), Some(found(1, 1)));
    assert_eq!(t.find(&away, b""), None);
    assert_eq!(t.find(dup_key, b""), None);

    // Re-insert `dup_key` twice: if bucket 1 kept stale slot 3, `find` would hit entry 2 (obj 20)
    // before entry 1 (obj 10).
    t.record(dup_key, b"", found(10, 10)).unwrap();
    t.record(dup_key, b"", found(20, 20)).unwrap();
    assert_eq!(t.find(dup_key, b""), Some(found(10, 10)), "first definition after rollback must win");
    assert_eq!(t.find_where(dup_key, b"", |f| f.obj == 20), Some(found(20, 20)));
    assert_eq!(t.find(anchor, b""), Some(found(1, 1)));
    assert_eq!(t.find(&away, b""), None);
}
