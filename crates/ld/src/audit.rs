//! rtld-audit interface (`LD_AUDIT`, `DT_AUDIT`, `DT_DEPAUDIT`, `--audit`; spec §27.2).
//!
//! Pure logic and ABI constants matching `<link.h>` (`LAV_CURRENT`, `LA_ACT_*`, `LA_SER_*`,
//! `LA_FLG_*`, `LA_SYMB_*`, `Elf64_Sym`). The runtime driver lives in `niji-boundary::ld::audit`.

/// Highest audit interface version supported by this dynamic linker (`LAV_CURRENT` in `<link.h>`).
pub const LAV_CURRENT: u32 = 2;

/// `la_activity`: link map is consistent (`LA_ACT_CONSISTENT`).
pub const LA_ACT_CONSISTENT: u32 = 0;
/// `la_activity`: objects are being added (`LA_ACT_ADD`).
pub const LA_ACT_ADD: u32 = 1;
/// `la_activity`: objects are being removed (`LA_ACT_DELETE`).
pub const LA_ACT_DELETE: u32 = 2;

/// `la_objopen`: audit symbol bindings to this object (`LA_FLG_BINDTO`).
pub const LA_FLG_BINDTO: u32 = 1;
/// `la_objopen`: audit symbol bindings from this object (`LA_FLG_BINDFROM`).
pub const LA_FLG_BINDFROM: u32 = 2;

/// `la_objsearch`: original requested name (`LA_SER_ORIG`).
pub const LA_SER_ORIG: u32 = 1;
/// `la_objsearch`: directory from `LD_LIBRARY_PATH` (`LA_SER_LIBPATH`).
pub const LA_SER_LIBPATH: u32 = 2;
/// `la_objsearch`: directory from `DT_RPATH` or `DT_RUNPATH` (`LA_SER_RUNPATH`).
pub const LA_SER_RUNPATH: u32 = 4;
/// `la_objsearch`: path from `ld.so.cache` (`LA_SER_CONFIG`).
pub const LA_SER_CONFIG: u32 = 8;
/// `la_objsearch`: default system directory (`LA_SER_DEFAULT`).
pub const LA_SER_DEFAULT: u32 = 64;
/// `la_objsearch`: secure-mode search (`LA_SER_SECURE`).
pub const LA_SER_SECURE: u32 = 128;

/// `la_symbind64`: do not call `la_*_gnu_pltenter` for this symbol (`LA_SYMB_NOPLTENTER`).
pub const LA_SYMB_NOPLTENTER: u32 = 1;
/// `la_symbind64`: do not call `la_*_gnu_pltexit` for this symbol (`LA_SYMB_NOPLTEXIT`).
pub const LA_SYMB_NOPLTEXIT: u32 = 2;
/// `la_symbind64`: function returns a structure (`LA_SYMB_STRUCTCALL`).
pub const LA_SYMB_STRUCTCALL: u32 = 4;
/// `la_symbind64`: binding resulted from `dlsym` (`LA_SYMB_DLSYM`).
pub const LA_SYMB_DLSYM: u32 = 8;
/// `la_symbind64`: a previous auditor modified the symbol value (`LA_SYMB_ALTVALUE`).
pub const LA_SYMB_ALTVALUE: u32 = 16;

/// Required handshake hook name in an audit library.
pub const SYM_VERSION: &[u8] = b"la_version";
/// Link-map activity notification hook name.
pub const SYM_ACTIVITY: &[u8] = b"la_activity";
/// Shared-object search interception hook name.
pub const SYM_OBJSEARCH: &[u8] = b"la_objsearch";
/// Shared-object load notification hook name.
pub const SYM_OBJOPEN: &[u8] = b"la_objopen";
/// Pre-constructor notification hook name.
pub const SYM_PREINIT: &[u8] = b"la_preinit";
/// 64-bit symbol binding interception hook name.
pub const SYM_SYMBIND64: &[u8] = b"la_symbind64";
/// Shared-object unload notification hook name.
pub const SYM_OBJCLOSE: &[u8] = b"la_objclose";

/// Reason text when an audit library file cannot be opened.
pub const MISSING_REASON: &[u8] = b"cannot open shared object file";
/// Reason text when an audit library does not export `la_version`.
pub const NO_VERSION_REASON: &[u8] = b"undefined symbol: la_version";
/// Reason text when `la_version` returns a version greater than [`LAV_CURRENT`].
pub const BAD_VERSION_REASON: &[u8] = b"unsupported audit interface version";

/// ABI-layout `Elf64_Sym` passed to `la_symbind64`, with `st_value` holding the resolved run-time
/// target address.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Elf64Sym {
    /// String table offset (`st_name`).
    pub st_name: u32,
    /// Binding and type (`st_info`).
    pub st_info: u8,
    /// Visibility (`st_other`).
    pub st_other: u8,
    /// Section index (`st_shndx`).
    pub st_shndx: u16,
    /// Resolved run-time target address (`st_value`).
    pub st_value: u64,
    /// Symbol size (`st_size`).
    pub st_size: u64,
}

const _: () = assert!(core::mem::size_of::<Elf64Sym>() == 24 && core::mem::align_of::<Elf64Sym>() == 8);

impl Elf64Sym {
    /// Construct an `Elf64_Sym` from a decoded ELF symbol and its resolved run-time address.
    #[must_use]
    pub const fn from_sym(st: &crate::elf::Sym, value: u64) -> Self {
        Self {
            st_name: st.name,
            st_info: st.info,
            st_other: st.other,
            st_shndx: st.shndx,
            st_value: value,
            st_size: st.size,
        }
    }
}

/// How an audit library name is searched under normal vs secure (`AT_SECURE`) execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditRule {
    /// Normal mode: open directly if the name contains `/`, else run the standard library search.
    Search,
    /// Secure mode, bare filename without `/`: search only trusted default directories and require
    /// the set-user-ID bit and non-writable permissions; missing/untrusted files are skipped
    /// silently.
    TrustedSetUid,
    /// Secure mode, name containing `/`: skipped silently.
    Skip,
}

/// Decide the search rule for an audit module `name` (threat model rules 1 and 6).
#[must_use]
pub fn rule(name: &[u8], secure: bool) -> AuditRule {
    match (secure, name.contains(&b'/')) {
        (false, _) => AuditRule::Search,
        (true, true) => AuditRule::Skip,
        (true, false) => AuditRule::TrustedSetUid,
    }
}

/// Split a colon-separated `LD_AUDIT`, `DT_AUDIT`, or `DT_DEPAUDIT` list into non-empty entries.
pub fn env_names(value: &[u8]) -> impl Iterator<Item = &[u8]> {
    value.split(|&b| b == b':').filter(|n| !n.is_empty())
}

/// Whether `la_version`'s return value activates the audit module (`1..=LAV_CURRENT`).
/// Returning `0` silently ignores the module; returning above `LAV_CURRENT` rejects it.
#[must_use]
pub const fn version_accepted(returned: u32) -> bool {
    returned != 0 && returned <= LAV_CURRENT
}

/// Whether `la_symbind64` should be invoked for a binding from an object with `ref_flags` to a
/// defining object with `def_flags`.
#[must_use]
pub const fn should_symbind(ref_flags: u32, def_flags: u32) -> bool {
    (ref_flags & LA_FLG_BINDFROM) != 0 && (def_flags & LA_FLG_BINDTO) != 0
}

/// Diagnostic parts written to standard error when an audit object cannot be loaded outside secure
/// mode.
#[must_use]
pub fn load_ignored<'a>(name: &'a [u8], reason: &'a [u8]) -> [&'a [u8]; 5] {
    [b"ERROR: ld.so: object '", name, b"' cannot be loaded as audit interface: ", reason, b"; ignored.\n"]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, reason = "unit tests assert directly")]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// s27_2_c_0: `<link.h>` rtld-audit constants, `Elf64_Sym` layout, colon-list parsing,
    /// `la_version` acceptance, `LA_FLG_BINDFROM`/`LA_FLG_BINDTO` gating, and `AT_SECURE` rules.
    #[test]
    fn audit_constants_parsing_and_rules() {
        assert_eq!(LAV_CURRENT, 2);
        assert_eq!((crate::elf::dt::DEPAUDIT, crate::elf::dt::AUDIT), (1_879_047_931, 1_879_047_932));
        assert_eq!((LA_ACT_CONSISTENT, LA_ACT_ADD, LA_ACT_DELETE), (0, 1, 2));
        assert_eq!((LA_FLG_BINDTO, LA_FLG_BINDFROM), (1, 2));
        assert_eq!((LA_SER_ORIG, LA_SER_LIBPATH, LA_SER_RUNPATH, LA_SER_CONFIG, LA_SER_DEFAULT, LA_SER_SECURE), (1, 2, 4, 8, 64, 128));
        assert_eq!((LA_SYMB_NOPLTENTER, LA_SYMB_NOPLTEXIT, LA_SYMB_STRUCTCALL, LA_SYMB_DLSYM, LA_SYMB_ALTVALUE), (1, 2, 4, 8, 16));

        let names: Vec<&[u8]> = env_names(b":a.so::/tmp/b.so:c.so:").collect();
        assert_eq!(names, [&b"a.so"[..], b"/tmp/b.so", b"c.so"]);
        assert_eq!(env_names(b"").count(), 0);

        assert_eq!(rule(b"libaud.so", false), AuditRule::Search);
        assert_eq!(rule(b"/tmp/libaud.so", false), AuditRule::Search);
        assert_eq!(rule(b"libaud.so", true), AuditRule::TrustedSetUid);
        assert_eq!(rule(b"/tmp/libaud.so", true), AuditRule::Skip);
        assert_eq!(rule(b"./libaud.so", true), AuditRule::Skip);

        assert!(!version_accepted(0));
        assert!(version_accepted(1));
        assert!(version_accepted(LAV_CURRENT));
        assert!(!version_accepted(LAV_CURRENT.wrapping_add(1)));

        assert!(!should_symbind(0, LA_FLG_BINDTO));
        assert!(!should_symbind(LA_FLG_BINDFROM, 0));
        assert!(!should_symbind(LA_FLG_BINDTO, LA_FLG_BINDFROM));
        assert!(should_symbind(LA_FLG_BINDFROM, LA_FLG_BINDTO));
        assert!(should_symbind(LA_FLG_BINDTO | LA_FLG_BINDFROM, LA_FLG_BINDTO | LA_FLG_BINDFROM));

        let sym = crate::elf::Sym { name: 7, info: 0x12, other: 0, shndx: 11, value: 0x100, size: 32 };
        let es = Elf64Sym::from_sym(&sym, 0x7fff_1100);
        assert_eq!(es.st_name, 7);
        assert_eq!(es.st_info, 0x12);
        assert_eq!(es.st_shndx, 11);
        assert_eq!(es.st_value, 0x7fff_1100);
        assert_eq!(es.st_size, 32);

        let parts = load_ignored(b"x.so", NO_VERSION_REASON);
        let msg: Vec<u8> = parts.into_iter().flat_map(<[u8]>::iter).copied().collect();
        assert_eq!(msg, b"ERROR: ld.so: object 'x.so' cannot be loaded as audit interface: undefined symbol: la_version; ignored.\n");
    }
}
