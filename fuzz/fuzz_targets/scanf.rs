//! scanf formats (spec §12.7, D-12.6): the scanning engine over a string, byte and wide, under
//! each symbol set (`%a` as GNU allocation, C99, C23), with simulated destination objects. The
//! engine must never read past the input, nor push back more than the unit it just read, and
//! the assignment count must not exceed the pointers the format names.
//!
//! Input: a header byte (bit 0: wide; bit 1: `C.UTF-8`; bits 2-3: symbol set; bit 4: every
//! pointer NULL after the third), then `format NUL input`.
#![no_main]
#![allow(clippy::disallowed_methods)] // a test tool: S8 (fallible allocation) governs the library crates only

use libfuzzer_sys::fuzz_target;
use niji::error::Result;
use niji::num::float::Rounding;
use niji::scanf::{self, Ctx, FmtUnit, Outcome, Set, Sink};
use niji::text::Encoding;
use niji_fuzz::Input;

/// The text being scanned, lent 2 units at a time (fields straddle refills); the scan is
/// checked to take no more than it was lent.
struct Text<'a, F> {
    units: &'a [F],
    pos: usize,
    lent: usize,
}

impl<'a, F: FmtUnit> scanf::Input<'a> for Text<'a, F> {
    type Unit = F;
    fn lend(&mut self, used: usize) -> Result<scanf::Lent<'a, F>> {
        assert!(used == self.lent, "refilled before taking everything lent");
        self.pos += used;
        let end = self.units.len().min(self.pos + 2);
        self.lent = end - self.pos;
        Ok(if self.lent == 0 { scanf::Lent::End } else { scanf::Lent::Units(&self.units[self.pos..end], end == self.units.len()) })
    }
    fn finish(&mut self, used: usize) {
        assert!(used <= self.lent, "took more than was lent");
        self.pos += used;
    }
}

/// A unit from its value.
trait FromCode: FmtUnit {
    fn from_code(c: u32) -> Self;
}

impl FromCode for u8 {
    fn from_code(c: u32) -> u8 {
        u8::try_from(c).unwrap_or(0)
    }
}

impl FromCode for i32 {
    fn from_code(c: u32) -> i32 {
        i32::from_ne_bytes(c.to_ne_bytes())
    }
}

struct Objects {
    null_after: Option<usize>,
    stores: usize,
}

impl Sink for Objects {
    fn pointer(&mut self, n: usize) -> usize {
        // As `legacy::scanf_va::Pointers`: positions beyond NL_ARGMAX (4096) have no pointer.
        match self.null_after {
            Some(k) if n > k => 0,
            _ if n > 4096 => 0,
            _ => 0x1000 * n,
        }
    }
    fn int(&mut self, addr: usize, size: usize, _value: u64) {
        let _ = addr;
        assert!((1..=16).contains(&size), "int store of size {size}");
        self.stores += 1;
    }
    fn bytes(&mut self, _addr: usize, _data: &[u8]) {
        self.stores += 1;
    }
    fn wide(&mut self, _addr: usize, _data: &[u32]) {
        self.stores += 1;
    }
    fn alloc_bytes(&mut self, _addr: usize, _data: &[u8]) -> Result<()> {
        Ok(())
    }
    fn alloc_wide(&mut self, _addr: usize, _data: &[u32]) -> Result<()> {
        Ok(())
    }
    fn null(&mut self, _addr: usize) {}
}

fn run<F: FromCode>(fmt: &[F], units: &[u32], ctx: Ctx<'_>, null_after: Option<usize>) {
    let units: Vec<F> = units.iter().map(|&c| F::from_code(c)).collect();
    let units = units.as_slice();
    let mut text = Text { units, pos: 0, lent: 0 };
    let mut objects = Objects { null_after, stores: 0 };
    if let Ok(s) = scanf::scan(fmt, &mut text, &mut objects, ctx) {
        assert!(text.pos <= units.len());
        if let Outcome::Assigned(n) = s.outcome {
            let conversions = fmt.iter().filter(|u| u.code() == u32::from(b'%')).count();
            assert!(n <= conversions, "{n} assignments from {conversions} conversion specifications");
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let mut input = Input::new(data);
    let header = input.byte();
    let fmt = input.part();
    let text = input.rest();
    let loc = niji_fuzz::locale(header & 2 != 0);
    let set = [Set::Gnu, Set::C99, Set::C23, Set::C99][usize::from((header >> 2) & 3)];
    let ctx = Ctx { loc: &loc, enc: Encoding::of(&loc), rounding: Rounding::Nearest, set };
    let null_after = (header & 0x10 != 0).then_some(3);
    if header & 1 == 0 {
        let units: Vec<u32> = text.iter().map(|&b| u32::from(b)).collect();
        run::<u8>(fmt, &units, ctx, null_after);
    } else {
        // Wide format and input: each byte a unit, with a few wide characters mixed in.
        let widen = |b: u8| -> u32 { if b >= 0xf8 { 0x100 + u32::from(b) * 0x1000 } else { u32::from(b) } };
        let wfmt: Vec<i32> = fmt.iter().map(|&b| i32::try_from(widen(b)).unwrap_or(0)).collect();
        let units: Vec<u32> = text.iter().map(|&b| widen(b)).collect();
        run::<i32>(&wfmt, &units, ctx, null_after);
    }
});
