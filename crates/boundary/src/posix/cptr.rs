//! Raw-pointer helpers for C-ABI exports (category *slice*).
//!
//! C/POSIX functions may alias input and output pointers (`nanosleep(&ts, &ts)`,
//! `sigorset(&s, &s, &o)`, `canonicalize(&x, &x)`) or pass unaligned/invalid addresses expecting
//! `EFAULT`. Reading and writing values through raw pointers avoids asserting Rust `noalias`,
//! dereferenceability, or alignment at the C-ABI boundary.

use niji_kernel::errno::{Errno, KResult};

/// Read a required `Copy` value from a C pointer.
///
/// Crate-private contract: when non-NULL and aligned, `p` points to a readable, initialised `T`.
/// NULL or misaligned returns `Err(EFAULT)`.
#[inline]
pub(crate) fn read<T: Copy>(p: *const T) -> KResult<T> {
    if p.is_null() || !p.is_aligned() {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): C-ABI input pointer read by value without creating an aliasing reference.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL and aligned (checked); validity is the C caller's contract.
    Ok(unsafe { p.read() })
}

/// Read an optional `Copy` value from a C pointer: `Ok(None)` for NULL, `Err(EFAULT)` if misaligned.
///
/// Crate-private contract: when non-NULL and aligned, `p` points to a readable, initialised `T`.
#[inline]
pub(crate) fn read_opt<T: Copy>(p: *const T) -> KResult<Option<T>> {
    if p.is_null() {
        return Ok(None);
    }
    if !p.is_aligned() {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): C-ABI optional input pointer read by value without creating an aliasing reference.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL and aligned (checked); validity is the C caller's contract.
    Ok(Some(unsafe { p.read() }))
}

/// Write a `Copy` value through a required C pointer.
///
/// Crate-private contract: when non-NULL and aligned, `p` points to writable storage for `T`.
/// NULL or misaligned returns `Err(EFAULT)`.
#[inline]
pub(crate) fn write<T: Copy>(p: *mut T, v: T) -> KResult<()> {
    if p.is_null() || !p.is_aligned() {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): C-ABI output pointer written without creating an aliasing `&mut T`.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL and aligned (checked); validity is the C caller's contract.
    unsafe {
        p.write(v);
    }
    Ok(())
}

/// Write a `Copy` value through an optional C pointer: no-op for NULL, `Err(EFAULT)` if misaligned.
///
/// Crate-private contract: when non-NULL and aligned, `p` points to writable storage for `T`.
#[inline]
pub(crate) fn write_opt<T: Copy>(p: *mut T, v: T) -> KResult<()> {
    if p.is_null() {
        return Ok(());
    }
    if !p.is_aligned() {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): C-ABI optional output pointer written without creating an aliasing `&mut T`.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL and aligned (checked); validity is the C caller's contract.
    unsafe {
        p.write(v);
    }
    Ok(())
}

/// Check that a required output pointer is non-NULL and aligned.
#[inline]
pub(crate) fn check_mut<T>(p: *mut T) -> KResult<*mut T> {
    if p.is_null() || !p.is_aligned() {
        return Err(Errno::EFAULT);
    }
    Ok(p)
}

/// Check that an optional output pointer is either NULL or aligned.
#[inline]
pub(crate) fn check_opt_mut<T>(p: *mut T) -> KResult<*mut T> {
    if !p.is_null() && !p.is_aligned() {
        return Err(Errno::EFAULT);
    }
    Ok(p)
}
