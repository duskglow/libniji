//! Test support (prog.rs, reference.rs): a compiled category file's items by number, read from
//! its bytes (Appendix D.1), to compare `localedef`'s output with the reference's item by item.
//! Test code only: the library reads items through typed keys (`niji::locale::key`, D-7.26).
#![allow(dead_code)] // each test target that includes this module uses a part of it

use niji::locale::file::Category;

/// Item access by number on a compiled category file.
pub(crate) trait Items {
    /// The data of item `i` (empty if there is no such item).
    fn item(&self, i: usize) -> &'static [u8];
    /// Item `i` as a `u32` word (0 if it is shorter).
    fn word(&self, i: usize) -> u32;
    /// Item `i` as a string, without its terminator.
    fn string(&self, i: usize) -> &'static [u8];
}

/// The little-endian `u32` at `at`, if the file has it.
fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    let w = b.get(at..)?.first_chunk::<4>()?;
    usize::try_from(u32::from_le_bytes(*w)).ok()
}

impl Items for Category {
    fn item(&self, i: usize) -> &'static [u8] {
        let data = self.bytes();
        if i >= self.len() {
            return &[];
        }
        // The header: magic, item count, then one offset per item; an item ends where the next begins.
        let at = i.saturating_mul(4).saturating_add(8);
        let start = u32_at(data, at).unwrap_or(0);
        let end = if i.saturating_add(1) < self.len() { u32_at(data, at.saturating_add(4)).unwrap_or(start) } else { data.len() };
        data.get(start..end).unwrap_or(&[])
    }

    fn word(&self, i: usize) -> u32 {
        self.item(i).first_chunk::<4>().map_or(0, |w| u32::from_le_bytes(*w))
    }

    fn string(&self, i: usize) -> &'static [u8] {
        let s = self.item(i);
        s.get(..s.iter().position(|&b| b == 0).unwrap_or(s.len())).unwrap_or(&[])
    }
}
