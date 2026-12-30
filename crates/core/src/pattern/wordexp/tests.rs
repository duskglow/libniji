#![allow(clippy::unwrap_used)]

use super::*;

/// A text that opens no `${...}` word and no arithmetic text is parsed without making the
/// nesting stacks (their inline storage is made on first use, not filled on every call); one
/// that opens them makes them.
// no spec clause: lazy allocation of nesting stacks; XCU 2.6 defines the words.
#[test]
fn the_nesting_stacks_are_made_only_when_a_text_nests() {
    let parse = |s: &[u8]| {
        let mut p = Parser {
            s,
            i: 0,
            nocmd: true,
            frames: LazyInlineVec::new(),
            nest: LazyInlineVec::new(),
            text: LazyInlineVec::new(),
            word_seg_start: 0,
            ends: InlineVec::new(),
            arena: LazyInlineVec::new(),
            params: LazyInlineVec::new(),
        };
        let mut segs = Segs::new();
        p.words(&mut segs).unwrap();
        (p.frames.is_made(), p.nest.is_made(), p.arena.is_made())
    };
    for s in [&b"cc -O2 -Wall -o prog main.c util.c -lm"[..], b"'a b' \"c $HOME\" d\\ e", b"$WORDS", b"~/a $HOME b", b"x=~/y \"$1\" $#"] {
        assert_eq!(parse(s), (false, false, false), "{:?}", core::str::from_utf8(s));
    }
    for s in [&b"${HOME:-/x}"[..], b"${HOME:-$x}", b"\"${HOME:-a b}\"", b"$((1+2))", b"$(($x+2))"] {
        assert_ne!(parse(s), (false, false, false), "{:?}", core::str::from_utf8(s));
    }
    assert!(parse(b"${HOME:-$x}").0, "an expansion inside a ${{...}} word opens a frame");
}

#[test]
fn lazy_ifs_and_direct_paths_match_posix_semantics() {
    // Clauses: s14_10_c_0 (XCU 2.6: lazy IFS avoids lookups on quoted/tilde words, direct
    // expansion preserves splitting, globbing, empty quoted words, and WRDE_UNDEF).
    assert!(core::mem::size_of::<Seg>() <= 24, "Seg grew past 24 bytes: {}", core::mem::size_of::<Seg>());

    struct MockShell {
        home: Vec<u8>,
        ifs: Option<Vec<u8>>,
        vars: Vec<(&'static [u8], Vec<u8>)>,
        args: Vec<Vec<u8>>,
        ifs_queries: usize,
        glob_queries: Vec<Vec<u8>>,
    }
    impl Shell for MockShell {
        fn var(&mut self, name: &[u8], out: &mut ValBuf) -> Result<bool> {
            out.clear();
            if name == b"IFS" {
                self.ifs_queries = self.ifs_queries.saturating_add(1);
                if let Some(ref v) = self.ifs {
                    out.extend_from_slice(v)?;
                    return Ok(true);
                }
                return Ok(false);
            }
            if name == b"HOME" {
                out.extend_from_slice(&self.home)?;
                return Ok(true);
            }
            for (k, v) in &self.vars {
                if *k == name {
                    out.extend_from_slice(v)?;
                    return Ok(true);
                }
            }
            Ok(false)
        }
        fn set_var(&mut self, _: &[u8], _: &[u8]) -> Result<()> { Ok(()) }
        fn arg_count(&mut self) -> usize { self.args.len() }
        fn arg(&mut self, i: usize, out: &mut ValBuf) -> Result<bool> {
            out.clear();
            if let Some(a) = i.checked_sub(1).and_then(|k| self.args.get(k)) {
                out.extend_from_slice(a)?;
                return Ok(true);
            }
            Ok(false)
        }
        fn pid(&mut self) -> i32 { 1234 }
        fn home(&mut self, user: Option<&[u8]>, out: &mut ValBuf) -> Result<bool> {
            out.clear();
            if user.is_none() {
                out.extend_from_slice(&self.home)?;
                return Ok(true);
            }
            Ok(false)
        }
        fn run(&mut self, _: &[u8], _: bool, _: &mut TryVec<u8>) -> Result<()> { Ok(()) }
        fn stderr(&mut self, _: &[u8]) {}
        fn glob(&mut self, pat: &[u8], out: &mut TryVec<TryVec<u8>>) -> Result<()> {
            self.glob_queries.push(pat.to_vec());
            let mut m = TryVec::new();
            m.extend_from_slice(b"matched")?;
            out.push(m)?;
            Ok(())
        }
    }
    struct Collect(Vec<Vec<u8>>);
    impl Words for Collect {
        fn push(&mut self, w: &[u8]) -> Result<()> {
            self.0.push(w.to_vec());
            Ok(())
        }
    }

    let loc = Locale::C;
    let run = |input: &[u8], flags: i32, sh: &mut MockShell| -> core::result::Result<Vec<Vec<u8>>, WordError> {
        let mut out = Collect(Vec::new());
        wordexp(input, flags, &loc, sh, &mut out)?;
        Ok(out.0)
    };

    // Quoted and tilde words never query IFS.
    let mut sh = MockShell {
        home: b"/u/me".to_vec(),
        ifs: None,
        vars: vec![(b"EMPTY", b"".to_vec()), (b"MULTI", b"a:b".to_vec()), (b"PAT", b"*.rs".to_vec())],
        args: vec![b"one".to_vec(), b"two".to_vec()],
        ifs_queries: 0,
        glob_queries: Vec::new(),
    };
    assert_eq!(run(b"'a b' \"c $HOME\" d\\ e", NOCMD, &mut sh).unwrap(), vec![b"a b".to_vec(), b"c /u/me".to_vec(), b"d e".to_vec()]);
    assert_eq!(sh.ifs_queries, 0, "quoted/escaped words must not query IFS");
    assert_eq!(run(b"~/a \"$(($((1+2))*3))\" \"$((1 + 2 * 3))\"", NOCMD, &mut sh).unwrap(), vec![b"/u/me/a".to_vec(), b"9".to_vec(), b"7".to_vec()]);
    assert_eq!(sh.ifs_queries, 0, "tilde and quoted arith must not query IFS");

    // Unset / empty quoted and unquoted variables.
    assert_eq!(run(b"$UNSET $EMPTY \"$UNSET\"", NOCMD, &mut sh).unwrap(), vec![b"".to_vec()]);
    assert_eq!(run(b"$UNSET", NOCMD | UNDEF, &mut sh), Err(WordError::BadVal));
    assert_eq!(run(b"\"$UNSET\"", NOCMD | UNDEF, &mut sh), Err(WordError::BadVal));

    // Unquoted $VAR with IFS splitting and glob magic.
    sh.ifs = Some(b":".to_vec());
    assert_eq!(run(b"$MULTI", NOCMD, &mut sh).unwrap(), vec![b"a".to_vec(), b"b".to_vec()]);
    assert_eq!(run(b"$PAT", NOCMD, &mut sh).unwrap(), vec![b"matched".to_vec()]);
    assert_eq!(sh.glob_queries.last().map(Vec::as_slice), Some(&b"*.rs"[..]));

    // Arithmetic split when IFS contains a digit.
    sh.ifs = Some(b"2".to_vec());
    assert_eq!(run(b"$((100 + 23))", NOCMD, &mut sh).unwrap(), vec![b"1".to_vec(), b"3".to_vec()]);

    // Quoted "$*" uses first byte of IFS.
    sh.ifs = Some(b":".to_vec());
    assert_eq!(run(b"\"$*\"", NOCMD, &mut sh).unwrap(), vec![b"one:two".to_vec()]);

    // Unknown tilde user without/with glob magic, and empty HOME.
    assert_eq!(run(b"~nosuch ~nosuch*", NOCMD, &mut sh).unwrap(), vec![b"~nosuch".to_vec(), b"matched".to_vec()]);
    sh.home.clear();
    assert_eq!(run(b"~", NOCMD, &mut sh).unwrap(), vec![b"".to_vec()]);

    // s14_10_c_3: direct single-ParamSpec fast paths (${VAR:-w}, ${VAR-w}, ${VAR:+w}, ${VAR+w}, ${#VAR}).
    sh.home = b"/u/cbench/dir".to_vec();
    sh.ifs = None;
    assert_eq!(
        run(b"${HOME:-/} ${UNSET:-x} ${#HOME} ${#UNSET}", NOCMD, &mut sh).unwrap(),
        vec![b"/u/cbench/dir".to_vec(), b"x".to_vec(), b"13".to_vec(), b"0".to_vec()]
    );
    assert_eq!(
        run(b"${EMPTY:-def} ${EMPTY-def} \"${EMPTY-def}\" ${EMPTY:+alt} ${EMPTY+alt} ${HOME:+yes}", NOCMD, &mut sh).unwrap(),
        vec![b"def".to_vec(), b"".to_vec(), b"alt".to_vec(), b"yes".to_vec()]
    );
    assert_eq!(run(b"\"${UNSET:+x}\" \"${UNSET:-}\"", NOCMD, &mut sh).unwrap(), vec![b"".to_vec(), b"".to_vec()]);
    assert_eq!(run(b"${UNSET:-'a b'}", NOCMD, &mut sh).unwrap(), vec![b"a b".to_vec()]);
    assert_eq!(run(b"${UNSET:-x}", NOCMD | UNDEF, &mut sh), Err(WordError::BadVal));
    assert_eq!(run(b"${#UNSET}", NOCMD | UNDEF, &mut sh), Err(WordError::BadVal));
    // IFS splitting and globbing on default/alt values and digit-in-IFS on ${#VAR}.
    sh.ifs = Some(b":".to_vec());
    assert_eq!(
        run(b"${MULTI:-x} ${UNSET:-p:q} ${PAT:-x} ${UNSET:-*.rs}", NOCMD, &mut sh).unwrap(),
        vec![b"a".to_vec(), b"b".to_vec(), b"p".to_vec(), b"q".to_vec(), b"matched".to_vec(), b"matched".to_vec()]
    );
    sh.ifs = Some(b"3".to_vec());
    assert_eq!(run(b"${#HOME}", NOCMD, &mut sh).unwrap(), vec![b"1".to_vec()]);
}
