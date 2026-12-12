//! The memory primitives behind `memcpy`, `memmove`, `memset`, `memcmp` and `bcmp` (and their
//! `wmem*` forms), as plain loops in a `#![no_builtins]` crate (decision D-4.11).
//!
//! Rust lowers `copy_from_slice`, `fill`, `copy_within` and slice comparison to calls to the C
//! runtime symbols `memcpy`, `memset`, `memmove`, `memcmp` and `bcmp`. In the shipped library
//! those symbols are libniji's own exports, so the code *implementing* them must not lower to
//! them, or `memcpy` would call itself. `#![no_builtins]` stops LLVM from recognising these
//! loops as the C idioms; the functions are not generic, so they are compiled here, under that
//! attribute, and never instantiated in another crate. Everything else in the library may use
//! the standard slice operations freely: they resolve to these loops through the exports.

#![no_std]
#![no_builtins]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::disallowed_methods))] // S8: fallible allocation only

/// Bytes moved per step of the copy loops (64: the measured best on SSE2 and AVX2 builds).
const BLOCK: usize = 64;


macro_rules! unit_fns {
    ($t:ty, $copy:ident, $back:ident, $mv:ident, $fill:ident) => {
        /// Copy `src` into the start of `dst`; returns the units copied (the shorter length).
        /// Whole blocks of [`BLOCK`] bytes move as fixed-size arrays, which the compiler turns
        /// into vector loads and stores (never a call: their size is constant). The tail is one
        /// more block ending at the end, overlapping the last whole one; below one block, two
        /// overlapping blocks of the largest power of two that fits. No unit is copied one at a
        /// time unless the region is a single unit.
        pub fn $copy(dst: &mut [$t], src: &[$t]) -> usize {
            const UNITS: usize = BLOCK / size_of::<$t>();
            /// `K` units at `at`.
            fn put<const K: usize>(d: &mut [$t], s: &[$t], at: usize) {
                let end = at.wrapping_add(K);
                if let (Some(a), Some(b)) = (d.get_mut(at..end), s.get(at..end)) {
                    if let (Ok(a), Ok(b)) = (<&mut [$t; K]>::try_from(a), <&[$t; K]>::try_from(b)) {
                        *a = *b;
                    }
                }
            }
            let n = dst.len().min(src.len());
            let (Some(d), Some(s)) = (dst.get_mut(..n), src.get(..n)) else { return 0 };
            if n >= UNITS && n < UNITS.wrapping_mul(2) {
                // One to two blocks: two overlapping blocks, no loop (the most frequent large
                // size, 64 bytes, stays straight-line code, PJ-7).
                put::<UNITS>(d, s, 0);
                put::<UNITS>(d, s, n.wrapping_sub(UNITS));
                return n;
            }
            if n >= UNITS {
                // From two blocks on, the first block is copied alone and the whole blocks start
                // at the first block boundary of the destination after it, so no store crosses a
                // cache line (measured on Zen 1: 4 KiB to a destination 7 bytes past a line took
                // 368 ns unaligned, D-4.14, PJ-7).
                let head = if n >= UNITS.wrapping_mul(2) {
                    put::<UNITS>(d, s, 0);
                    (d.as_ptr().addr().wrapping_neg() & (BLOCK - 1)).checked_div(size_of::<$t>()).unwrap_or(0)
                } else {
                    0
                };
                let (Some(dh), Some(sh)) = (d.get_mut(head..), s.get(head..)) else { return n };
                for (a, b) in dh.chunks_exact_mut(UNITS).zip(sh.chunks_exact(UNITS)) {
                    if let (Ok(a), Ok(b)) = (<&mut [$t; UNITS]>::try_from(a), <&[$t; UNITS]>::try_from(b)) {
                        *a = *b;
                    }
                }
                if n.wrapping_sub(head) % UNITS != 0 {
                    put::<UNITS>(d, s, n.wrapping_sub(UNITS));
                }
                return n;
            }
            macro_rules! pair {
                ($k:expr) => {
                    if n >= $k {
                        put::<{ $k }>(d, s, 0);
                        put::<{ $k }>(d, s, n.wrapping_sub($k));
                        return n;
                    }
                };
            }
            pair!(32);
            pair!(16);
            pair!(8);
            pair!(4);
            pair!(2);
            pair!(1);
            n
        }

        /// As the copy, with the whole blocks taken from the end towards the start (the first
        /// block then overlaps the lowest whole one): a destination a short distance above the
        /// source modulo 4 KiB makes each forward load wait on a store whose address it shares
        /// in the low 12 bits, which this order avoids (D-4.14, PJ-7).
        pub fn $back(dst: &mut [$t], src: &[$t]) -> usize {
            const UNITS: usize = BLOCK / size_of::<$t>();
            let n = dst.len().min(src.len());
            if n < UNITS {
                return $copy(dst, src);
            }
            let (Some(d), Some(s)) = (dst.get_mut(..n), src.get(..n)) else { return 0 };
            // As in the forward copy: the last block alone, then whole blocks ending at the
            // destination's last block boundary before it.
            let tail = if n >= UNITS.wrapping_mul(2) {
                if let (Some(a), Some(b)) = (d.get_mut(n.wrapping_sub(UNITS)..), s.get(n.wrapping_sub(UNITS)..)) {
                    if let (Ok(a), Ok(b)) = (<&mut [$t; UNITS]>::try_from(a), <&[$t; UNITS]>::try_from(b)) {
                        *a = *b;
                    }
                }
                (d.as_ptr().addr().wrapping_add(n.wrapping_mul(size_of::<$t>())) & (BLOCK - 1)).checked_div(size_of::<$t>()).unwrap_or(0)
            } else {
                0
            };
            let m = n.wrapping_sub(tail);
            let (Some(d), Some(s)) = (d.get_mut(..m), s.get(..m)) else { return n };
            for (a, b) in d.rchunks_exact_mut(UNITS).zip(s.rchunks_exact(UNITS)) {
                if let (Ok(a), Ok(b)) = (<&mut [$t; UNITS]>::try_from(a), <&[$t; UNITS]>::try_from(b)) {
                    *a = *b;
                }
            }
            if m % UNITS != 0 {
                if let (Some(a), Some(b)) = (d.get_mut(..UNITS), s.get(..UNITS)) {
                    if let (Ok(a), Ok(b)) = (<&mut [$t; UNITS]>::try_from(a), <&[$t; UNITS]>::try_from(b)) {
                        *a = *b;
                    }
                }
            }
            n
        }

        /// Move `len` units from offset `src` to offset `dst` within `buf`, correct under
        /// overlap. Returns `false` (and moves nothing) if either range leaves the buffer.
        /// Blocks are read whole before they are written: forward when `dst <= src` (the
        /// tail in decreasing powers of two, at increasing addresses), backward otherwise
        /// (whole blocks from the end, then the head in increasing powers of two, at decreasing
        /// addresses), so no unit is read after it was overwritten.
        pub fn $mv(buf: &mut [$t], src: usize, dst: usize, len: usize) -> bool {
            const UNITS: usize = BLOCK / size_of::<$t>();
            /// `K` units from `from` to `to`.
            fn mv<const K: usize>(buf: &mut [$t], from: usize, to: usize) {
                let tmp = buf.get(from..from.wrapping_add(K)).and_then(|x| <[$t; K]>::try_from(x).ok());
                if let (Some(tmp), Some(d)) = (tmp, buf.get_mut(to..to.wrapping_add(K))) {
                    if let Ok(d) = <&mut [$t; K]>::try_from(d) {
                        *d = tmp;
                    }
                }
            }
            let fits = |o: usize| o.checked_add(len).is_some_and(|e| e <= buf.len());
            if !(fits(src) && fits(dst)) {
                return false;
            }
            if dst == src || len == 0 {
                return true;
            }
            macro_rules! piece {
                ($k:expr, $at:expr) => {
                    mv::<{ $k }>(buf, src.wrapping_add($at), dst.wrapping_add($at))
                };
            }
            if dst < src {
                let mut i = 0usize;
                while len.wrapping_sub(i) >= UNITS {
                    piece!(UNITS, i);
                    i = i.wrapping_add(UNITS);
                }
                for k in [32usize, 16, 8, 4, 2, 1] {
                    if k < UNITS && len.wrapping_sub(i) >= k {
                        match k {
                            32 => piece!(32, i),
                            16 => piece!(16, i),
                            8 => piece!(8, i),
                            4 => piece!(4, i),
                            2 => piece!(2, i),
                            _ => piece!(1, i),
                        }
                        i = i.wrapping_add(k);
                    }
                }
            } else {
                let mut i = len;
                while i >= UNITS {
                    i = i.wrapping_sub(UNITS);
                    piece!(UNITS, i);
                }
                for k in [1usize, 2, 4, 8, 16, 32] {
                    if i & k != 0 {
                        i = i.wrapping_sub(k);
                        match k {
                            32 => piece!(32, i),
                            16 => piece!(16, i),
                            8 => piece!(8, i),
                            4 => piece!(4, i),
                            2 => piece!(2, i),
                            _ => piece!(1, i),
                        }
                    }
                }
            }
            true
        }

        /// Set every unit of `dst` to `v`, a block at a time; the tail as in the copy.
        pub fn $fill(dst: &mut [$t], v: $t) {
            const UNITS: usize = BLOCK / size_of::<$t>();
            fn set<const K: usize>(d: &mut [$t], at: usize, v: $t) {
                if let Some(a) = d.get_mut(at..at.wrapping_add(K)) {
                    if let Ok(a) = <&mut [$t; K]>::try_from(a) {
                        *a = [v; K];
                    }
                }
            }
            let n = dst.len();
            if n >= UNITS {
                let block = [v; UNITS];
                for c in dst.chunks_exact_mut(UNITS) {
                    if let Ok(c) = <&mut [$t; UNITS]>::try_from(c) {
                        *c = block;
                    }
                }
                if n % UNITS != 0 {
                    set::<UNITS>(dst, n.wrapping_sub(UNITS), v);
                }
                return;
            }
            macro_rules! pair {
                ($k:expr) => {
                    if n >= $k {
                        set::<{ $k }>(dst, 0, v);
                        set::<{ $k }>(dst, n.wrapping_sub($k), v);
                        return;
                    }
                };
            }
            pair!(32);
            pair!(16);
            pair!(8);
            pair!(4);
            pair!(2);
            pair!(1);
        }

    };
}

unit_fns!(u8, copy_u8, copy_back_u8, move_u8, fill_u8);
unit_fns!(i32, copy_i32, copy_back_i32, move_i32, fill_i32);
