//! Error texts (spec §2.2; D-2.2): the name and description of each error number, as the
//! reference library gives them in the C locale (recorded in `spec/abi/errmsgs.tsv`).

use niji_kernel::Errno;
use niji_kernel::strpool::Pool;

/// The description of each error number 0..=133, `""` where the number has none; read only at build
/// time, the program holds [`Descriptions`] (D-X.1001). The names are the kernel's (D-2.16).
const DESCRIPTION_SRC: [&str; 134] = [
    "Success",
    "Operation not permitted",
    "No such file or directory",
    "No such process",
    "Interrupted system call",
    "Input/output error",
    "No such device or address",
    "Argument list too long",
    "Exec format error",
    "Bad file descriptor",
    "No child processes",
    "Resource temporarily unavailable",
    "Cannot allocate memory",
    "Permission denied",
    "Bad address",
    "Block device required",
    "Device or resource busy",
    "File exists",
    "Invalid cross-device link",
    "No such device",
    "Not a directory",
    "Is a directory",
    "Invalid argument",
    "Too many open files in system",
    "Too many open files",
    "Inappropriate ioctl for device",
    "Text file busy",
    "File too large",
    "No space left on device",
    "Illegal seek",
    "Read-only file system",
    "Too many links",
    "Broken pipe",
    "Numerical argument out of domain",
    "Numerical result out of range",
    "Resource deadlock avoided",
    "File name too long",
    "No locks available",
    "Function not implemented",
    "Directory not empty",
    "Too many levels of symbolic links",
    "",
    "No message of desired type",
    "Identifier removed",
    "Channel number out of range",
    "Level 2 not synchronized",
    "Level 3 halted",
    "Level 3 reset",
    "Link number out of range",
    "Protocol driver not attached",
    "No CSI structure available",
    "Level 2 halted",
    "Invalid exchange",
    "Invalid request descriptor",
    "Exchange full",
    "No anode",
    "Invalid request code",
    "Invalid slot",
    "",
    "Bad font file format",
    "Device not a stream",
    "No data available",
    "Timer expired",
    "Out of streams resources",
    "Machine is not on the network",
    "Package not installed",
    "Object is remote",
    "Link has been severed",
    "Advertise error",
    "Srmount error",
    "Communication error on send",
    "Protocol error",
    "Multihop attempted",
    "RFS specific error",
    "Bad message",
    "Value too large for defined data type",
    "Name not unique on network",
    "File descriptor in bad state",
    "Remote address changed",
    "Can not access a needed shared library",
    "Accessing a corrupted shared library",
    ".lib section in a.out corrupted",
    "Attempting to link in too many shared libraries",
    "Cannot exec a shared library directly",
    "Invalid or incomplete multibyte or wide character",
    "Interrupted system call should be restarted",
    "Streams pipe error",
    "Too many users",
    "Socket operation on non-socket",
    "Destination address required",
    "Message too long",
    "Protocol wrong type for socket",
    "Protocol not available",
    "Protocol not supported",
    "Socket type not supported",
    "Operation not supported",
    "Protocol family not supported",
    "Address family not supported by protocol",
    "Address already in use",
    "Cannot assign requested address",
    "Network is down",
    "Network is unreachable",
    "Network dropped connection on reset",
    "Software caused connection abort",
    "Connection reset by peer",
    "No buffer space available",
    "Transport endpoint is already connected",
    "Transport endpoint is not connected",
    "Cannot send after transport endpoint shutdown",
    "Too many references: cannot splice",
    "Connection timed out",
    "Connection refused",
    "Host is down",
    "No route to host",
    "Operation already in progress",
    "Operation now in progress",
    "Stale file handle",
    "Structure needs cleaning",
    "Not a XENIX named type file",
    "No XENIX semaphores available",
    "Is a named type file",
    "Remote I/O error",
    "Disk quota exceeded",
    "No medium found",
    "Wrong medium type",
    "Operation canceled",
    "Required key not available",
    "Key has expired",
    "Key has been revoked",
    "Key was rejected by service",
    "Owner died",
    "State not recoverable",
    "Operation not possible due to RF-kill",
    "Memory page has hardware error",
];

niji_kernel::str_pool!(
    /// The descriptions of [`DESCRIPTION_SRC`] by error number, as a string pool.
    Descriptions = DESCRIPTION_SRC
);

/// Error number `e` as a row of [`Descriptions`].
/// A negative `e` becomes a row past the end, so one compare rejects both.
fn row(e: i32) -> Option<usize> {
    usize::try_from(e.cast_unsigned()).ok()
}

/// The description of error number `e` (`strerror` in the C locale), `None` for a number
/// without one (the caller writes `Unknown error N`).
pub fn description(e: i32) -> Option<&'static str> {
    Descriptions::get(row(e)?)
}

/// The symbolic name of error number `e` (`strerrorname_np`): `"0"` for 0.
pub fn name(e: i32) -> Option<&'static str> {
    if e == 0 { Some("0") } else { Errno::new(e)?.name() }
}

/// [`description`] with its terminating NUL (for a C caller).
pub fn description_c(e: i32) -> Option<&'static [u8]> {
    Descriptions::get_c(row(e)?)
}

/// [`name`] with its terminating NUL (for a C caller).
pub fn name_c(e: i32) -> Option<&'static [u8]> {
    if e == 0 { Some(b"0\0") } else { Errno::new(e)?.name_c() }
}

/// The address of [`description_c`]'s text, 0 for none (for a C caller).
pub fn description_addr(e: i32) -> usize {
    row(e).and_then(Descriptions::addr).unwrap_or(0)
}

/// The address of [`name_c`]'s text, 0 for none (for a C caller).
pub fn name_addr(e: i32) -> usize {
    if e == 0 { b"0\0".as_ptr().expose_provenance() } else { Errno::new(e).and_then(Errno::name_addr).unwrap_or(0) }
}

/// The text for an error number without a description: `Unknown error N`, into `buf`; the
/// length.
pub fn unknown(e: i32, buf: &mut [u8; 32]) -> usize {
    const HEAD: &[u8] = b"Unknown error ";
    let mut n = 0usize;
    for &b in HEAD {
        if let Some(slot) = buf.get_mut(n) {
            *slot = b;
            n = n.saturating_add(1);
        }
    }
    if e < 0
        && let Some(slot) = buf.get_mut(n) {
            *slot = b'-';
            n = n.saturating_add(1);
        }
    let mut digits = [0u8; 10];
    let mut d = 0usize;
    let mut v = e.unsigned_abs();
    loop {
        if let Some(slot) = digits.get_mut(d) {
            *slot = b'0'.saturating_add(u8::try_from(v % 10).unwrap_or(0));
        }
        d = d.saturating_add(1);
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for &b in digits.get(..d).unwrap_or(&[]).iter().rev() {
        if let Some(slot) = buf.get_mut(n) {
            *slot = b;
            n = n.saturating_add(1);
        }
    }
    n
}

/// One frame's text as `backtrace_symbols` and `backtrace_symbols_fd` give it (spec §2.7;
/// D-2.7): the object's name, then `(+0xOFFSET) [0xADDRESS]`, where the offset is the address
/// less the object's load bias (its address in the object's own file layout); or only
/// `[0xADDRESS]` for an address in no known object. No symbol name is ever shown: names are
/// available only for dynamic symbols, and a frame's object is a static executable or carries
/// no symbol table the library reads. The `_fd` form has no space before `[` and ends with a
/// newline. Hexadecimal digits are lower case, without leading zeros.
#[derive(Clone, Copy, Debug)]
pub struct FrameText<'a> {
    name: &'a [u8],
    tail: [u8; 48],
    len: usize,
}

impl<'a> FrameText<'a> {
    /// The text for `address`, inside the object `object` (its name and the address's offset
    /// from its load bias) or in none; `fd` selects the `backtrace_symbols_fd` form.
    pub fn new(address: usize, object: Option<(&'a [u8], usize)>, fd: bool) -> Self {
        let mut t = FrameText { name: &[], tail: [0; 48], len: 0 };
        if let Some((name, offset)) = object {
            t.name = name;
            t.put(b"(+");
            t.hex(offset);
            t.put(if fd { b")" } else { b") " });
        }
        t.put(b"[");
        t.hex(address);
        t.put(if fd { b"]\n" } else { b"]" });
        t
    }

    /// The text in two parts: the object's name and the rest.
    pub fn parts(&self) -> [&[u8]; 2] {
        [self.name, self.tail.get(..self.len).unwrap_or(&[])]
    }

    /// The length of the whole text.
    pub fn len(&self) -> usize {
        self.name.len().saturating_add(self.len)
    }

    /// Whether the text is empty (it never is).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn put(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if let Some(slot) = self.tail.get_mut(self.len) {
                *slot = b;
                self.len = self.len.saturating_add(1);
            }
        }
    }

    fn hex(&mut self, v: usize) {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        self.put(b"0x");
        let mut started = false;
        for shift in (0..usize::BITS).step_by(4).rev() {
            let d = v.checked_shr(shift).unwrap_or(0) & 0xf;
            if d != 0 || started || shift == 0 {
                started = true;
                self.put(DIGITS.get(d..=d).unwrap_or(b"0"));
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod frame_tests {
    use super::FrameText;

    fn whole(t: &FrameText<'_>) -> Vec<u8> {
        t.parts().concat()
    }

    #[test]
    fn frame_texts() {
        assert_eq!(whole(&FrameText::new(0x40_1234, Some((b"./prog", 0x40_1234)), false)), b"./prog(+0x401234) [0x401234]");
        assert_eq!(whole(&FrameText::new(0x5555_0000_122c, Some((b"/a/b", 0x122c)), true)), b"/a/b(+0x122c)[0x55550000122c]\n");
        assert_eq!(whole(&FrameText::new(0, None, false)), b"[0x0]");
        assert_eq!(whole(&FrameText::new(usize::MAX, None, true)), b"[0xffffffffffffffff]\n");
        assert_eq!(FrameText::new(1, Some((b"", 0)), false).len(), b"(+0x0) [0x1]".len());
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
mod pool_tests {
    use super::{description, description_addr, description_c, name, name_addr, name_c, Descriptions, DESCRIPTION_SRC};
    use niji_kernel::strpool::mismatch;

    // no spec clause: every pooled description reads back as its build-time source, for all 134 rows, and a
    // number has a name (the kernel's, D-2.16) exactly when it has a description.
    #[test]
    fn descriptions_read_back_and_pair_with_names() {
        assert_eq!(mismatch::<Descriptions>(&DESCRIPTION_SRC), None);
        for e in -1..=135 {
            assert_eq!(name(e).is_some(), description(e).is_some(), "{e}");
            assert_eq!(name_c(e).map(|c| &c[..c.len() - 1]), name(e).map(str::as_bytes), "{e}");
            assert_eq!(description_c(e).map(|c| c.last()), description(e).map(|_| Some(&0)), "{e}");
            assert_eq!(description_addr(e), description_c(e).map_or(0, |c| c.as_ptr().expose_provenance()), "{e}");
            if e != 0 {
                assert_eq!(name_addr(e), name_c(e).map_or(0, |c| c.as_ptr().expose_provenance()), "{e}");
            }
        }
        assert_eq!((name(0), name_c(0), description(0)), (Some("0"), Some(&b"0\0"[..]), Some("Success")));
        assert_ne!(name_addr(0), 0);
        assert_eq!((name(133), description(133)), (Some("EHWPOISON"), Some("Memory page has hardware error")));
    }
}
