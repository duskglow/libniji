//! Kernel error numbers (spec C0.1: the numbering is kernel ABI, ⚑ KERN).
//!
//! The constants in `errno_list.rs` are generated from the Linux UAPI headers
//! `asm-generic/errno-base.h` and `asm-generic/errno.h`, a normative reference (OD-2), by
//! `cargo xtask errno-gen`. They are not typed by hand; the names are a string pool (D-X.1001).

use core::num::NonZeroU16;

use crate::strpool::Pool;

#[path = "errno_list.rs"]
mod list;
pub use list::MAX_ERRNO;

/// A kernel error number, 1..=[`MAX_ERRNO`].
///
/// The single error value of the whole library (rule X1). It is never 0.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Errno(NonZeroU16);

#[allow(clippy::as_conversions, clippy::arithmetic_side_effects)] // const fns: range-checked casts
impl Errno {
    /// Build a constant (only used with literal kernel numbers).
    const fn lit(n: u16) -> Errno {
        match NonZeroU16::new(n) {
            Some(v) => Errno(v),
            None => Errno::lit(22),
        }
    }

    /// The error number `n`, if it is a kernel error number.
    pub const fn new(n: i32) -> Option<Errno> {
        if n >= 1 && n <= MAX_ERRNO as i32 {
            match NonZeroU16::new(n as u16) {
                Some(v) => Some(Errno(v)),
                None => None,
            }
        } else {
            None
        }
    }

    /// The numeric value, as C `errno` holds it.
    pub const fn get(self) -> i32 {
        self.0.get() as i32
    }

    /// The symbolic name (`"ENOENT"`), or `None` for a number the kernel does not define.
    pub fn name(self) -> Option<&'static str> {
        list::Names::get(usize::from(self.0.get()))
    }

    /// [`Errno::name`] with its terminating NUL (for a C caller).
    pub fn name_c(self) -> Option<&'static [u8]> {
        list::Names::get_c(usize::from(self.0.get()))
    }

    /// The address of [`Errno::name_c`]'s text.
    pub fn name_addr(self) -> Option<usize> {
        list::Names::addr(usize::from(self.0.get()))
    }

    /// Decode a raw kernel system-call result (rule X3). Values in [-4095, -1] are `-errno`
    /// (⚑ KERN); everything else is a successful result, returned as the unsigned register
    /// value. An error number above `MAX_ERRNO` (a future kernel's) still decodes as an error,
    /// reported as `EINVAL`, never as success.
    pub const fn decode(raw: i64) -> Result<u64, Errno> {
        if raw < 0 && raw >= -4095 {
            match Errno::new((-raw) as i32) {
                Some(e) => Err(e),
                None => Err(Errno::EINVAL),
            }
        } else {
            Ok(raw as u64)
        }
    }
}

impl core::fmt::Debug for Errno {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.name() {
            Some(n) => write!(f, "{n}({})", self.get()),
            None => write!(f, "Errno({})", self.get()),
        }
    }
}

impl core::fmt::Display for Errno {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self, f)
    }
}

/// Result of a kernel operation.
pub type KResult<T> = Result<T, Errno>;

#[cfg(test)]
mod tests {
    use super::{list, Errno, MAX_ERRNO};
    use crate::strpool::{mismatch, Pool};

    // no spec clause: every pooled name reads back as its generated source, with and without its NUL (D-X.1001).
    #[test]
    fn names_read_back_as_their_source() {
        assert_eq!(list::Names::rows(), usize::from(MAX_ERRNO) + 1);
        assert_eq!(mismatch::<list::Names>(&list::NAME_SRC), None);
        assert_eq!((Errno::EPERM.name(), Errno::EHWPOISON.name_c()), (Some("EPERM"), Some(&b"EHWPOISON\0"[..])));
        assert_eq!((Errno::new(41).and_then(Errno::name), Errno::new(58).and_then(Errno::name_c)), (None, None));
    }
}
