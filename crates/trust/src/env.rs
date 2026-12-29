//! The `LD_DEBUG` value of the environment a process started with: the pure scanner the loader
//! and the libc readers share (a refused file is reported on standard error only under
//! `LD_DEBUG=trust`).

/// The value of the variable `name` (no `=`) in an environment block read in pieces (entries
/// `NAME=value`, each ended by a NUL byte, as `/proc/self/environ` holds them): the first entry
/// of that name, its first `N` bytes kept.
pub struct EnvValue<'a, const N: usize> {
    name: &'a [u8],
    /// Bytes of the current entry seen so far.
    at: usize,
    /// The current entry is not the one looked for.
    other: bool,
    value: [u8; N],
    len: usize,
    done: bool,
}

impl<'a, const N: usize> EnvValue<'a, N> {
    /// A search for the variable `name`.
    pub fn new(name: &'a [u8]) -> Self {
        EnvValue { name, at: 0, other: false, value: [0; N], len: 0, done: false }
    }

    /// The next bytes of the block.
    pub fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.done {
                return;
            }
            if b == 0 {
                if !self.other && self.at > self.name.len() {
                    self.done = true;
                    return;
                }
                self.at = 0;
                self.other = false;
                self.len = 0;
                continue;
            }
            if !self.other {
                let k = self.at;
                if k < self.name.len() {
                    self.other = self.name.get(k) != Some(&b);
                } else if k == self.name.len() {
                    self.other = b != b'=';
                } else if let Some(slot) = self.value.get_mut(self.len) {
                    *slot = b;
                    self.len = self.len.saturating_add(1);
                }
            }
            self.at = self.at.saturating_add(1);
        }
    }

    /// The value found (also when the block ended without a NUL after it), else `None`.
    pub fn value(&self) -> Option<&[u8]> {
        let found = self.done || (!self.other && self.at > self.name.len());
        found.then(|| self.value.get(..self.len).unwrap_or(&[]))
    }
}

/// Check whether a colon/comma-delimited loader trace flag enables one topic.
pub fn debug_asks_for(value: &[u8], category: &[u8]) -> bool {
    value.split(|&b| b == b',' || b == b':' || b == b' ').any(|w| w == category || w == b"all")
}
