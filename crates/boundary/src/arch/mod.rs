//! The loader's architecture seam in the boundary (plan/ph14/design.md §0a, L14-13): the
//! thread-pointer write and the declarations of the loader's machine primitives and its linked-in build
//! tag and installation prefix record. Feature `ld`.
//! Nothing else in the loader's boundary code names an architecture.

/// Make `tb` the calling thread's thread pointer (design §0a "Thread pointer"). The loader's
/// provisional block (L14-2) is installed with this before any `%fs`-relative access can happen.
///
/// # Errors
///
/// The kernel's error when it refuses the address.
pub(crate) fn set_thread_pointer(tb: usize) -> niji_kernel::errno::KResult<()> {
    // ARCH(x86_64): arch_prctl(ARCH_SET_FS); aarch64 writes TPIDR_EL0 through a primitive (A-4)
    crate::raw::set_fs(tb)
}

/// Hand the process to the program entry point `entry` with the initial stack `sp` (design §0a
/// "Machine primitives", program entry transfer). The caller has mapped and relocated the program
/// and laid out argc, argv, envp and the auxiliary vector from `sp` as the kernel does. `fini` is
/// the termination function the program registers with `atexit` (psABI process initialisation;
/// 0 = none): the loader's destructor pass (DL-11, D-27.19).
pub(crate) fn enter(sp: usize, entry: usize, fini: usize) -> ! {
    niji_machine_ld_enter(sp, entry, fini)
}

// UNSAFE(extern): the loader's machine primitives (R14-8), one declaration each.
#[allow(unsafe_code)]
unsafe extern "C" {
    /// `csys/src/machine/entry.S` assembled with `-DNIJI_LD`: the entry point of `ld.so`. The
    /// kernel enters it with `%rsp` at `argc`; it passes that address to `ld::niji_ld_start`.
    /// Never called from Rust: its address is compared with `AT_ENTRY` (run as a program or not).
    // ARCH(x86_64): the primitive's register convention is x86-64's (entry.S); aarch64 has its own (A-4).
    pub(crate) safe fn niji_machine_ld_entry();
    /// `csys/src/machine/entry.S` assembled with `-DNIJI_LD`: hand the process to a program's
    /// entry point `entry` with the initial stack `sp` (argc at it) and the termination function
    /// `fini` (0 = none). Never returns.
    // ARCH(x86_64): x86-64 psABI process entry (%rsp, %rdx = fini); aarch64 has its own (A-4).
    pub(crate) safe fn niji_machine_ld_enter(sp: usize, entry: usize, fini: usize) -> !;
    /// `csys/src/machine/entry.S` assembled with `-DNIJI_LD`: turn on the calling thread's shadow
    /// stack and lock its features with mask `lock` (0: no lock); 0 or -errno (D-21.6). Returns by a
    /// jump: the caller is a frame that never returns (the loader's start, `link`).
    // ARCH(x86_64): arch_prctl(ARCH_SHSTK_*); aarch64's guarded control stack is another interface (A-12).
    pub(crate) safe fn niji_machine_ld_shstk_enter(lock: u64) -> i64;
    /// `csys/src/machine/tlsdesc.S`: the TLS descriptor function of a block in the static area
    /// (DL-15, R14-8). Never called from Rust: its address goes in a descriptor's first word.
    // ARCH(x86_64): the %rax-only descriptor convention (tlsdesc.S header); aarch64's is AAELF64's (A-12).
    pub(crate) safe fn niji_machine_ld_tlsdesc_static();
    /// `csys/src/machine/tlsdesc.S`: the TLS descriptor function of a block made per thread on
    /// first access (DL-19): the thread's vector slot when it has the block, else the
    /// state-saving fallback that calls the resolver its argument's record names. Never called
    /// from Rust.
    // ARCH(x86_64): the %rax-only descriptor convention (tlsdesc.S header); aarch64's is AAELF64's (A-12).
    pub(crate) safe fn niji_machine_ld_tlsdesc_ondemand();
    /// The loader's own build tag (L14-10, D-27.22, D-27.100): `__niji_build_tag`, the
    /// `TAG_LEN`-byte read-only object `cargo xtask so` assembles from the build's tag and links
    /// into `ld.so` (as into `libc.so.6`); never written. `ld::link` compares the C library's tag
    /// with it. Not declared in unit tests, whose builds link no tag object.
    #[cfg(not(test))]
    #[link_name = "__niji_build_tag"]
    pub(crate) safe static LOADER_BUILD_TAG: [u8; niji_rt::start::private::TAG_LEN];
    /// The loader's installation prefix record (R14-3 (a), D-27.121): `__niji_ld_prefix`
    /// (`niji_ld::search::PREFIX_SYMBOL`), the read-only object `cargo xtask so` assembles from the
    /// build's prefix (`niji_ld::search::prefix_record`) and links into `ld.so`; never written. Not
    /// declared in unit tests, whose builds link no record.
    #[cfg(not(test))]
    #[link_name = "__niji_ld_prefix"]
    pub(crate) safe static LOADER_PREFIX: [u8; niji_ld::search::PREFIX_RECORD];
}

/// The address the relocator stores in a TLS descriptor's function word for a block that has no
/// static place (DL-19): [`niji_machine_ld_tlsdesc_ondemand`].
#[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
pub(crate) fn tlsdesc_dynamic() -> u64 {
    let f: extern "C" fn() = niji_machine_ld_tlsdesc_ondemand;
    u64::try_from((f as *const ()).expose_provenance()).unwrap_or(0)
}

/// The address the relocator stores in a TLS descriptor's function word for a block in the static
/// area (DL-15, design §7): [`niji_machine_ld_tlsdesc_static`].
#[allow(clippy::as_conversions)] // a function's address has no conversion other than `as`
pub(crate) fn tlsdesc_static() -> u64 {
    let f: extern "C" fn() = niji_machine_ld_tlsdesc_static;
    u64::try_from((f as *const ()).expose_provenance()).unwrap_or(0)
}
