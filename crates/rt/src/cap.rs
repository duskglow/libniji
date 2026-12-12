//! The right to call the heap's block entries, as a value (D-22.38).
//!
//! An [`Alloc`] is a zero-sized token that each heap entry handing out or moving a block takes
//! (`Heap::alloc`, `alloc_fast`, `alloc_group`, `alloc_slow`, `alloc_secure`, `resize`,
//! `resize_held`), and so does every function that calls one, including boundary's heap
//! functions (`c_malloc` and the rest of the malloc family, `rust_alloc`, `heap::ctx`). The
//! legacy allocation context (`Ctx`) carries one in a field private to its crate, so making one
//! takes a token; boundary's contexts are private statics of its heap module.
//!
//! The token is made only in `boundary/src/heap.rs`; outside it, only `heap::grant()` hands one
//! out, and the `alloc-grant` static check allows that call only in an exported entry whose C
//! contract lets it allocate (not an async-signal-safe entry, `fork`, `_Fork`, `vfork` or the
//! loader) and in the bodies of the listed sites of library-started threads and first-use
//! setup; `grant` named in any other form (an import, a rename, a function value) is red.
//! Code below an entry gets the token as a parameter, so a `fork` child's resets, a signal
//! handler's path and the loader, which no caller hands one, cannot call the heap entries: that
//! does not compile.
//!
//! Two paths still allocate without a token: the Rust global allocator (`Vec`, `Box`, `String`,
//! `TryVec`, `TryBox`; `GlobalAlloc` takes no argument for it), and boundary's
//! `caller_alloc::{malloc, calloc, realloc}`, which call the C symbol `malloc` so that a
//! replacement allocator is used. In the contexts that must not allocate these are not checked
//! statically; the async-signal-safe entries are checked at run time
//! (crates/core/tests/as_safety.rs). Every token made so far is `'static`.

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
