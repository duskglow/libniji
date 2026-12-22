//! The name-service cache's glue (D-16.10): the memory its tables live in
//! (`niji_legacy::nscache::Memory`), its start-up configuration, and the contexts the lookups
//! use. The cache's logic is `niji_legacy::nscache`; the table format `niji::names::cache`.
//!
//! **Where the shared regions are.** The products (whose start-up is `crate::runtime`) put them
//! in `/dev/shm/`. A process the library did not start (the test programs) has no region
//! location, so its cache is private, unless a test sets one through `selftest` (feature
//! `selftest` only): the tests never touch a user's real region.

use core::sync::atomic::AtomicU64;

use niji::names::cache::Category;
use niji_kernel::errno::{Errno, KResult};
use niji_kernel::fd::Fd;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{MAP_ANONYMOUS, MAP_NORESERVE, MAP_PRIVATE, MAP_SHARED, PROT_READ, PROT_WRITE};
use niji_legacy::nscache::{self, NSCACHE};
use niji_legacy::nss::Ctx;

use crate::sys::CSys;
use crate::{conv, process, raw, strz};

/// The cache's memory: mappings made here, viewed as atomic words by `conv::shared_words`,
/// anchored to a rank-2 borrow scope so `&Memory` cannot promote to `'static`.
#[derive(Debug)]
pub struct Memory<'id>(crate::heap::KernelPages<'id>);

impl Memory<'_> {
    /// Run `f` with a scoped `Memory` witness that cannot escape or coerce to `'static`.
    #[inline(always)]
    pub fn with<R>(f: impl for<'id> FnOnce(&Memory<'id>) -> R) -> R {
        crate::heap::KernelPages::with_owned(|pages| {
            let mem = Memory(pages);
            f(&mem)
        })
    }
}

impl nscache::Memory for Memory<'_> {
    fn map_shared(&self, fd: Fd, len: usize) -> Option<usize> {
        // The `Region` is dropped, which leaks the mapping on purpose: the cache owns it by
        // address and unmaps it through `unmap`.
        CSys.mmap(0, len, PROT_READ | PROT_WRITE, MAP_SHARED, Some(fd), 0).ok().map(|r| r.addr())
    }
    fn map_private(&self, len: usize) -> Option<usize> {
        // Without `MAP_NORESERVE` where a policy refuses the flag (D-3.27).
        CSys.mmap(0, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, None, 0)
            .map_or_else(|e| raw::map_plain(e, 0, len, i32::try_from(PROT_READ | PROT_WRITE).unwrap_or(3), 0).ok(), |r| Some(r.addr()))
    }
    fn unmap(&self, addr: usize, len: usize) {
        let _ = raw::munmap(addr, len);
    }
    fn words(&self, addr: usize, n: usize) -> &[AtomicU64] {
        conv::shared_words(self, addr, n)
    }
    fn pages(&self) -> &dyn niji_rt::chunks::ChunkPages {
        &self.0
    }
}

/// At process start (`crate::runtime`): `NIJI_NSCACHE=0` disables the cache, except in
/// secure-execution mode; the regions are in `/dev/shm/`. Inlined into both instances of
/// `runtime::start` (D-27.10: the non-PIE start costs what it did before the static-PIE one).
#[inline(always)]
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
pub(crate) fn start(secure: bool) {
    let off = !secure && process::getenv(crate::startup_names::NIJI_NSCACHE).is_some_and(|a| strz::with_env_value(a, |v| v == b"0"));
    NSCACHE.start(off, secure, Some(b"/dev/shm/"));
}

// ------------------------------------------------------------------------------ the native interface

/// A category's number (`NIJI_NSCACHE_*`): `EINVAL` for another.
fn category(n: u32) -> KResult<Category> {
    usize::try_from(n).ok().and_then(Category::from_index).ok_or(Errno::EINVAL)
}

/// `niji_nscache_enable`: whether it was enabled (1 or 0).
pub(crate) fn enable(on: u32) -> usize {
    Memory::with(|mem| usize::from(NSCACHE.enable(&CSys, mem, on != 0)))
}

/// `niji_nscache_category`.
pub(crate) fn set_category(n: u32, on: u32) -> KResult<usize> {
    category(n).map(|c| usize::from(NSCACHE.set_category(c, on != 0)))
}

/// `niji_nscache_invalidate` (`u32::MAX`: every category).
pub(crate) fn invalidate(n: u32) -> KResult<()> {
    let which = if n == u32::MAX { None } else { Some(category(n)?) };
    Memory::with(|mem| NSCACHE.invalidate(&CSys, mem, which));
    Ok(())
}

/// `niji_nscache_status`.
pub(crate) fn status() -> nscache::Status {
    Memory::with(|mem| NSCACHE.status(mem))
}

/// The process's lookup context with the cache, borrowed from `mem` (serves only the system's files).
pub fn ctx_with<'a>(mem: &'a Memory<'_>) -> Ctx<'a, CSys> {
    use nscache::Memory as _;
    Ctx::system(&CSys, mem.pages()).cached(mem)
}

/// Run `f` with the process's lookup context (with the cache; serves only the system's files).
pub fn with_ctx<R>(f: impl FnOnce(Ctx<'_, CSys>) -> R) -> R {
    Memory::with(|mem| f(ctx_with(mem)))
}

// ------------------------------------------------------------------------------ namespaces

/// `unshare(flags)`: a new user namespace changes the credentials as the kernel and the
/// process see them, and a new mount namespace may change what the region's path names, so the
/// name-service cache drops its mapping and re-keys after any successful call (D-16.10).
pub(crate) fn unshare(flags: u64) -> KResult<()> {
    CSys.unshare(flags).inspect(|()| NSCACHE.credentials_changed())
}

/// `setns(fd, nstype)`: as [`unshare`], after any successful call (a user namespace changes the
/// credentials; a mount namespace what `/dev/shm/` names).
pub(crate) fn setns(fd: Fd, nstype: u32) -> KResult<()> {
    CSys.setns(fd, nstype).inspect(|()| NSCACHE.credentials_changed())
}
