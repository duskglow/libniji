//! The right to allocate as a value (EBC-MODE-TYPES; pillar 6).
//!
//! An [`Alloc`] is a zero-sized token that each heap entry handing out or moving a block takes
//! (`Heap::alloc`, `alloc_fast`, `alloc_group`, `alloc_slow`, `alloc_secure`, `resize`,
//! `resize_held`), and so does every function that calls one: a function without a token cannot
//! allocate from the heap, and the compiler says so. Contexts that must never allocate hold none:
//! the async-signal-safe entries, a `fork` child before it executes or exits, the loader before
//! its relocation. The token is made in one place, the allocator's own entries in the boundary
//! (`malloc` and its family, the Rust global allocator, the legacy allocation context): the
//! `alloc-grant` static check rejects [`Alloc::assume`] anywhere else in the library sources.
//! The lifetime lets a holder lend a token for a scope only.

use core::marker::PhantomData;

/// The right to allocate (see the module text). Zero-sized; costs nothing to pass.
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

    /// The same right for a shorter scope.
    #[inline(always)]
    pub fn lend(&self) -> Alloc<'_> {
        Alloc { _scope: PhantomData }
    }
}
