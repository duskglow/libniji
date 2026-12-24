//! Product crate for `ld.so` (D-27.13).
//!
//! It links `niji-boundary` with feature `ld` (the start `niji_ld_start`, the self-relocator
//! and the loader's arch seam) and names what a `no_std` product must name once: the global
//! allocator (the loader does not allocate) and the panic handler. `cargo xtask
//! so` links the archive with the `ld` variant of `machine/entry.S` into a shared object whose
//! entry point is `niji_machine_ld_entry`, then checks the loader link invariants over it.

#![no_std]
#![forbid(unsafe_code)]

pub use niji_boundary as _boundary;

#[global_allocator]
static ALLOCATOR: niji_boundary::ld::NoHeap = niji_boundary::ld::NoHeap;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    niji_boundary::ld::panicked(info)
}
