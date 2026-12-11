//! The right to call the heap's block entries, as a value (D-22.38).
//!
//! An [`Alloc`] is a zero-sized token that each heap entry handing out or moving a block takes
//! (`Heap::alloc`, `alloc_fast`, `alloc_group`, `alloc_slow`, `alloc_secure`, `resize`,
//! `resize_held`), and so does every function that calls one. The compiler guarantees only this:
//! code holding neither an `Alloc` nor a legacy allocation context (`Ctx`) cannot call those
//! entries. It does not keep code from allocating. The global allocator (`TryVec`, `TryBox`)
//! needs no token, and neither do boundary's public `heap::CTX` (its token field is public)
//! or `rust_alloc`. Nothing static keeps library code in a `fork` child from allocating: the
//! `fork-child-alloc` static check reads only test children (crates/*/tests). The
//! async-signal-safe entries are checked at run time (crates/core/tests/as_safety.rs).
//! The token is made only in `boundary/src/heap.rs`: the `alloc-grant` static check rejects
//! [`Alloc::assume`] anywhere else in the library sources. Every token made so far is `'static`.

use core::marker::PhantomData;

/// The right to call the heap's block entries (see the module text). Zero-sized; costs nothing
/// to pass.
#[derive(Clone, Copy, Debug)]
pub struct Alloc<'a> {
    _scope: PhantomData<&'a ()>,
}

impl Alloc<'_> {
    /// A token, asserting that the caller may allocate. Only the allocator's entries call this
    /// (the `alloc-grant` static check), and tests.
    #[doc(hidden)]
    #[inline(always)]
    pub const fn assume() -> Alloc<'static> {
        Alloc { _scope: PhantomData }
    }
}
