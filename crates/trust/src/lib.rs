//! The trust policy and the digest of its report keys: pure code, no system call. A crate of
//! its own so the loader, the boundary and the core library share one verdict without the core
//! library depending on the loader (a loader change would otherwise select every suite above core).

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::disallowed_methods))] // S8: fallible allocation only

pub mod env;
pub mod sha256;
pub mod trust;
