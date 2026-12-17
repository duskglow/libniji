//! The generated collation root (`niji_collate_root`, D-31.32) against the reference's en_US.UTF-8.
//! A child module of `reference.rs` (its helpers: `reference`, `leak`, `diff_collate`, the generated
//! charmaps), kept in its own file so cases added to either file do not collide.

use std::path::Path;

use niji::locale::file::Category;
use niji_locale::{Files, Kind, TryVec};

use super::{diff_collate, leak, reference, Generated};

/// The root locale source of `niji_collate_root` as the locale file, with the generated charmaps.
struct Root(Vec<u8>);

impl Files for Root {
    fn read(&mut self, kind: Kind, name: &[u8]) -> niji_locale::Result<TryVec<u8>> {
        match kind {
            Kind::Locale => TryVec::from_slice(&self.0).map_err(Into::into),
            Kind::Charmap => Generated.read(kind, name),
        }
    }
}

/// no spec clause: part 0 of [`root_collation_against_en_us`], with the corpus.
#[test]
fn generated_root_collation_is_the_references_en_us_shard_0() {
    root_collation_against_en_us(0);
}

/// no spec clause: part 1 of [`root_collation_against_en_us`].
#[test]
fn generated_root_collation_is_the_references_en_us_shard_1() {
    root_collation_against_en_us(1);
}

/// no spec clause: part 2 of [`root_collation_against_en_us`].
#[test]
fn generated_root_collation_is_the_references_en_us_shard_2() {
    root_collation_against_en_us(2);
}

/// The parts the adjacent pairs of the reference's order are cut into, one test each; part 0 also compares the corpus.
const ROOT_SHARDS: usize = 3;

/// The most bytes the packed sort keys of [`root_collation_against_en_us`] may take: every shard
/// holds them and the gate runs the shards at once (the reference's: 12047892 bytes).
const ORDER_KEY_BYTES: usize = 16 << 20;

/// No spec clause (generated locale data by probe: owner ruling #7791, decision #7958). The
/// generated root collation (`niji_collate_root`: the DUCET and spec/locale/collate-root.txt)
/// compiled by libniji's localedef orders as the reference's en_US.UTF-8 does (the root order: 206
/// of the reference's 327 UTF-8 locales order as en_US; results/locale-collate-2026-11-23.md).
/// Every code point U+0001-U+10FFFF but the surrogates, in the reference's `strxfrm` order: for
/// each adjacent pair the order and the level at which the two differ (the filler test of
/// tools/probe/collate/collorder.c) must be the same; then the corpus and `wcscoll`
/// as [`super::diff_collate`] compares them (bracket ranges aside: see the comment there).
/// Part `shard` of ROOT_SHARDS compares the pairs of the `shard`-th of ROOT_SHARDS equal stretches of
/// the order (each pair in exactly one part: a stretch's last code point starts the next one's first
/// pair), and part 0 the corpus.
fn root_collation_against_en_us(shard: usize) {
    use niji::locale::collate::{compare, key_bytes, Collate, Collation};
    use std::cmp::Ordering;
    let Some(dir) = reference("en_US", "UTF-8") else { return };
    let theirs = leak(std::fs::read(dir.join("out").join("LC_COLLATE")).expect("the reference's LC_COLLATE"));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = niji_collate_root::source(&repo).expect("the root source");
    let out = niji_locale::compile_output(b"root", b"UTF-8", &mut Root(src.into_bytes())).expect("compiling the root");
    assert!(out.errors.is_empty(), "the root source: {:?}", out.errors.first());
    let ours = leak(out.files[3].as_ref().expect("the root's LC_COLLATE").as_slice().to_vec());
    drop(out);
    let cat = |b: &'static [u8]| Category::parse(b).expect("a category header");
    let (Some(Collation::Rules(t)), Some(Collation::Rules(o))) = (Collate::parse(cat(theirs)), Collate::parse(cat(ours))) else {
        panic!("both collations have rules");
    };
    // The reference's sort key of every code point, packed at its length in one buffer (`ends[i]`:
    // the end of code point `i`'s key); ORDER_KEY_BYTES bounds it.
    let cps: Vec<char> = (1u32..0x11_0000).filter_map(char::from_u32).collect();
    let (mut keys, mut ends) = (Vec::new(), Vec::with_capacity(cps.len()));
    let (mut k, mut utf8) = ([0u8; 4096], [0u8; 4]);
    for c in &cps {
        let n = key_bytes(&t, c.encode_utf8(&mut utf8).as_bytes(), &mut k).unwrap_or(0);
        keys.extend_from_slice(&k[..n]);
        assert!(keys.len() <= ORDER_KEY_BYTES, "the sort keys pass {ORDER_KEY_BYTES} bytes at {c:?}");
        ends.push(keys.len() as u32);
    }
    let key = |i: u32| &keys[if i == 0 { 0 } else { ends[i as usize - 1] as usize }..ends[i as usize] as usize];
    // Code point indexes in key order, equal keys in code point order.
    let mut sorted: Vec<u32> = (0..cps.len() as u32).collect();
    sorted.sort_by(|&a, &b| key(a).cmp(key(b)));
    // 0: equal; 1-3: the first level the fillers show; 4: beyond level 3; 9: the other way round.
    let level = |c: &Collate, a: &[u8], b: &[u8]| -> u8 {
        match compare(c, a, b) {
            Ordering::Equal => return 0,
            Ordering::Greater => return 9,
            Ordering::Less => {}
        }
        for (l, (f1, f2)) in [("a", "b"), ("a", "\u{e1}"), ("a", "A")].into_iter().enumerate() {
            if compare(c, [a, f2.as_bytes()].concat().as_slice(), [b, f1.as_bytes()].concat().as_slice()) == Ordering::Less {
                return l as u8 + 1;
            }
        }
        4
    };
    let mut diffs = Vec::new();
    let mut count = 0usize;
    let pairs = sorted.len() - 1;
    let part = pairs * shard / ROOT_SHARDS..pairs * (shard + 1) / ROOT_SHARDS;
    for w in sorted[part.start..part.end + 1].windows(2) {
        let (mut ua, mut ub) = ([0u8; 4], [0u8; 4]);
        let (a, b) = (cps[w[0] as usize].encode_utf8(&mut ua).as_bytes(), cps[w[1] as usize].encode_utf8(&mut ub).as_bytes());
        let (lt, lo) = (level(&t, a, b), level(&o, a, b));
        if lt != lo {
            count += 1;
            if diffs.len() < 12 {
                diffs.push(format!("{:?} {:?}: ref level {lt}, ours {lo}", String::from_utf8_lossy(a), String::from_utf8_lossy(b)));
            }
        }
    }
    println!("{} code points ordered ({} key bytes), adjacent pairs {part:?} of {pairs} compared, {count} differ", cps.len(), keys.len());
    let mut corpus = Vec::new();
    if shard == 0 {
        diff_collate(cat(theirs), cat(ours), true, &mut corpus);
    }
    // Bracket-range order (collation sequence numbers) is not part of the probed order: the
    // reference's differs from its strcoll order (U+03B1 before U+0041). Open, not asserted here
    // (handoff/LOCALE-COLLATE-TAILORINGS.md).
    let (collseq, corpus): (Vec<String>, Vec<String>) = corpus.into_iter().partition(|d| d.starts_with("LC_COLLATE collseq"));
    println!("collseq differences (open): {}", collseq.len());
    assert!(count == 0 && corpus.is_empty(), "{count} pairs differ from the reference:\n{}\ncorpus:\n{}", diffs.join("\n"), corpus.join("\n"));
}
