//! `VaSource` over the C layer's `va_arg` accessors (class *adapter*, IP-14). Safe code: the
//! accessors' obligation (read no more arguments, and of no other types, than the C caller
//! passed) is the format's, which the formatted-I/O engines read the arguments by.
//!
//! Every value crosses as its bits, never converted: an integer argument as the register's 64
//! bits (the engine narrows it by the conversion's length), a `double` as its IEEE bits, a
//! `long double` as the 16 bytes the x87 store wrote (80 significant bits, low word first).
//! (D-12.25, V1.)

use niji_abi::va::VaSource;

use crate::ffi;

/// A `long double` slot for the accessor (16 bytes, 16-aligned, as the x87 store needs).
/// Padding bytes 10..16 are `MaybeUninit` so uninitialized x87 padding never violates Rust's
/// initialization invariant.
#[repr(C, align(16))]
pub struct LongDouble {
    /// Significand.
    pub mant: u64,
    /// Sign (bit 15) and biased exponent.
    pub se: u16,
    /// Padding to the 16 bytes of x87 `long double`.
    pub pad: [core::mem::MaybeUninit<u16>; 3],
}

impl Default for LongDouble {
    fn default() -> Self {
        Self { mant: 0, se: 0, pad: [core::mem::MaybeUninit::new(0); 3] }
    }
}

/// The arguments of the `va_list` at `ap` (the address of the C caller's `va_list` object).
pub struct CVa(pub usize);

impl VaSource for CVa {
    // UNSAFE(extern): reads the next integer argument from the C adapter's live `va_list`.
    #[allow(unsafe_code)]
    fn int(&mut self) -> u64 {
        // UNSAFE(extern) SAFETY: `self.0` is a live `va_list *` from the C variadic adapter and the format expects an integer argument.
        u64::from_ne_bytes(unsafe { ffi::niji_va_long(core::ptr::with_exposed_provenance_mut(self.0)) }.to_ne_bytes())
    }

    // UNSAFE(extern): reads the next `double` argument from the C adapter's live `va_list`.
    #[allow(unsafe_code)]
    fn double(&mut self) -> u64 {
        // UNSAFE(extern) SAFETY: `self.0` is a live `va_list *` from the C variadic adapter and the format expects a `double` argument.
        unsafe { ffi::niji_va_double(core::ptr::with_exposed_provenance_mut(self.0)) }.to_bits()
    }

    // UNSAFE(extern): reads the next `long double` argument from the C adapter's live `va_list`.
    #[allow(unsafe_code)]
    fn long_double(&mut self) -> u128 {
        let mut slot = LongDouble::default();
        // UNSAFE(extern) SAFETY: `self.0` is a live `va_list *` from the C variadic adapter and `slot` is 16-byte aligned for x87 store.
        unsafe { ffi::niji_va_ldouble(core::ptr::with_exposed_provenance_mut(self.0), &mut slot) };
        (u128::from(slot.se) << 64) | u128::from(slot.mant)
    }
}

#[cfg(test)]
mod tests {
    use core::mem::{align_of, offset_of, size_of};

    use super::LongDouble;

    // no spec clause (x86-64 psABI long double alignment): LongDouble preserves 16-byte size and
    // alignment for x87 stores while keeping trailing padding MaybeUninit.
    #[test]
    fn long_double_slot_layout() {
        assert_eq!(size_of::<LongDouble>(), 16);
        assert_eq!(align_of::<LongDouble>(), 16);
        assert_eq!(offset_of!(LongDouble, mant), 0);
        assert_eq!(offset_of!(LongDouble, se), 8);
        assert_eq!(offset_of!(LongDouble, pad), 10);
    }
}
