//! Process primitives every part of the loader uses: writes to a descriptor, `exit_group`, reads
//! of the initial stack and of C strings, and the fatal start-up diagnostics.

use core::ffi::c_void;
use niji_ld::program;
use crate::conv;
use crate::ffi_sys::{niji_sys_exit_group, niji_sys_write};

/// Write all of `bytes` to `fd` (short writes continued; errors give up: there is nowhere to report them).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn write_all(fd: i64, mut bytes: &[u8]) {
    while !bytes.is_empty() {
        let n =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `write(2)`.
            unsafe { niji_sys_write(fd, bytes.as_ptr().cast::<c_void>(), i64::try_from(bytes.len()).unwrap_or(i64::MAX)) };
        match usize::try_from(n) {
            Ok(n) if n > 0 => bytes = bytes.get(n..).unwrap_or(&[]),
            _ => return,
        }
    }
}

/// The search's `LD_DEBUG=libs` writer ([`niji_ld::search::LibsLog`]) when `debug` (the
/// `LD_DEBUG` value) asks for `libs` or `all` outside secure mode, else none.
pub(super) fn libs_log(secure: bool, debug: Option<&[u8]>) -> Option<niji_ld::search::LibsLog> {
    let log: niji_ld::search::LibsLog = write_libs_line;
    niji_ld::search::libs_asked(secure, debug).then_some(log)
}

/// One `LD_DEBUG=libs` line on standard error.
#[cold]
fn write_libs_line(parts: &[&[u8]]) {
    write_all(2, niji_ld::search::LIBS_PREFIX);
    parts.iter().for_each(|p| write_all(2, p));
    write_all(2, b"\n");
}

/// End the process with `status`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn exit(status: i32) -> ! {
    loop {
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `exit_group(2)`.
        unsafe { niji_sys_exit_group(i64::from(status)) };
    }
}

/// The word at `addr` on the initial stack.
pub(crate) fn stack_word(addr: usize) -> u64 {
    // UNSAFE(slice): one word of the initial stack (argc, argv[], envp[], auxv).
    #[allow(unsafe_code)]
    // SAFETY: the kernel laid out argc, argv[] and NULL, envp[] and NULL and the auxiliary vector
    // ending in AT_NULL contiguously from the entry stack pointer (⚑ KERN, execve); callers walk
    // that layout in order and never past its terminators.
    let w = unsafe { conv::words_at(addr, 1) };
    w.first().copied().unwrap_or(0)
}

/// The NUL-terminated string at `addr`, without its NUL, whatever its length: an argv, envp or
/// `AT_EXECFN` string, a `dlsym`/`dlvsym` name or version, a `dlopen` file name, an object's name.
/// No length cap: a cut string would name another symbol or file (issue #29: a `dlsym` name
/// longer than 4096 bytes was cut and so never found). The first [`SCAN_INLINE`] bytes are
/// measured here; a longer string's rest in [`c_string_rest`], off the common path.
pub(crate) fn c_string(addr: usize) -> &'static [u8] {
    let mut len = 0usize;
    while len < SCAN_INLINE {
        // UNSAFE(slice): one byte of a C string.
        #[allow(unsafe_code)]
        // SAFETY: every caller passes a NUL-terminated string: the kernel's copies on the initial
        // stack (⚑ KERN) or a string the C contract of the calling `dl*` function makes readable
        // through its NUL (dlsym(3), dlopen(3)); bytes are read one at a time up to and excluding
        // the NUL, so never past it.
        let b = unsafe { conv::bytes_at(addr.wrapping_add(len), 1) };
        if b.first().is_none_or(|&b| b == 0) {
            return measured(addr, len);
        }
        len = len.wrapping_add(1);
    }
    measured(addr, c_string_rest(addr, len))
}

/// The `len` bytes at `addr` that [`c_string`] measured.
fn measured(addr: usize, len: usize) -> &'static [u8] {
    // UNSAFE(slice): the string measured by `c_string`.
    #[allow(unsafe_code)]
    // SAFETY: the `len` bytes `c_string` just read one by one are mapped; they stay unchanged while
    // the caller uses them (the kernel's copies for the process, a `dl*` argument for the call).
    unsafe { conv::bytes_at(addr, len) }
}

/// Bytes of a C string [`c_string`] measures inline, the loop a short name or argument takes as it
/// did before #29. Not a cap: a longer string goes on in [`c_string_rest`].
const SCAN_INLINE: usize = 4096;

/// [`c_string`]'s rare half: the length of the NUL-terminated string at `addr`, whose first `n`
/// bytes hold no NUL.
#[cold]
#[inline(never)]
fn c_string_rest(addr: usize, mut n: usize) -> usize {
    loop {
        // UNSAFE(slice): one byte of a C string past its first `SCAN_INLINE` bytes.
        #[allow(unsafe_code)]
        // SAFETY: as in `c_string` (a NUL-terminated string, readable through its NUL); the first
        // `n` bytes were read and hold no NUL, so byte `n` is still part of the string or its NUL.
        let b = unsafe { conv::bytes_at(addr.wrapping_add(n), 1) };
        if b.first().is_none_or(|&b| b == 0) {
            return n;
        }
        n = n.wrapping_add(1);
    }
}

/// Whether the NUL-terminated string at `addr` (an argv or envp element) starts with `prefix`
/// (which holds no NUL): its bytes are read one at a time up to the first that differs, so never
/// past the string's NUL, and the rest of the string is not measured.
pub(crate) fn starts_with(addr: usize, prefix: &[u8]) -> bool {
    prefix.iter().enumerate().all(|(k, &want)| {
        // UNSAFE(slice): one byte of an argument or environment string.
        #[allow(unsafe_code)]
        // SAFETY: the strings are NUL-terminated in the kernel's copy on the initial stack
        // (⚑ KERN); byte `k` is read only after bytes 0..k matched `prefix`, none of which is NUL,
        // so it is at most the string's NUL.
        let b = unsafe { conv::bytes_at(addr.wrapping_add(k), 1) };
        b.first() == Some(&want)
    })
}

/// End the process with `msg` on standard error and status 127 (design §1 "Failure").
pub(super) fn refuse(msg: &[u8]) -> ! {
    write_all(2, msg);
    exit(program::FAILURE)
}

/// The low 32 bits of `w`.
pub(super) fn lo32(w: u64) -> u32 {
    u32::try_from(w & 0xffff_ffff).unwrap_or(0)
}

/// End the start for a table that cannot grow (the only limit on the number of objects, DL-STARTUP-OBJECTS):
/// `name` (the object being loaded, or what needed the table), then the reason, status 127.
pub(super) fn no_memory(name: &[u8]) -> ! {
    fail_with(&[name, b": cannot allocate memory\n"], program::FAILURE)
}

/// Print `parts` after `ld.so: ` on standard error and end with `status`.
pub(super) fn fail_with(parts: &[&[u8]], status: i32) -> ! {
    write_all(2, b"ld.so: ");
    parts.iter().for_each(|p| write_all(2, p));
    exit(status)
}

/// End the start for an object that cannot be loaded, as the reference does (DL-START-SEARCH
/// probe): `<prog>: error while loading shared libraries: <what>: <text>`, status 127.
pub(super) fn fail_loading(prog: &[u8], what: &[u8], text: &[u8]) -> ! {
    for part in [prog, &b": error while loading shared libraries: "[..], what, b": ", text, b"\n"] {
        write_all(2, part);
    }
    exit(program::FAILURE)
}
