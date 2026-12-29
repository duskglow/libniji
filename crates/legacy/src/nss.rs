//! The Name Service Switch of the process (spec §16.1; D-16.1, D-16.2): the configuration from
//! `/etc/nsswitch.conf` (re-read when the file changes, as the contract says, and overridden per
//! database by `__nss_configure_lookup`), `host.conf`'s `multi`, and the lookups of the user,
//! group, `ethers`, netgroup and `aliases` databases through the engine (`niji::names::nss`).
//! The netdb databases are in `crate::netdb_compat`, `getaddrinfo` in `crate::gai`.
//!
//! **The sources** (D-16.1). A lookup asks the sources of its database's line in order, through
//! [`niji::names::nss::run`]: `files` (and `compat` for `passwd`, `group` and `shadow`) is
//! `crate::nss_files`; `dns` answers the `hosts` database (`crate::resolv_compat`, phase 10
//! part 4) when the lookup's [`Ctx`] carries a resolver, and is unavailable otherwise (and for
//! every other database); any other source is a module of the NSS module ABI (F27, phase 14)
//! and unavailable until then.
//!
//! **Reloading.** Every lookup checks the configuration file's identity (device, inode, size and
//! change times); a different file, or one that appeared or disappeared, is read again. Without
//! the file every database uses its default (the manual). `host.conf` is checked the same way,
//! by the host lookups ([`Ctx::with_multi`]); calls that consult no database (numeric
//! `getaddrinfo` and `getnameinfo`) check neither file ([`Ctx::bare`]).
//! `__nss_configure_lookup` replaces one database's line until the process ends, whatever the
//! file says later (observed).
//!
//! **Enumerations** (`getpwent`, `gethostent`, ...) read the `files` source when the database's
//! line names it (`files` or `compat`), and are empty otherwise: the other built-in source
//! cannot enumerate.
//!
//! **Testability.** Every lookup takes a [`Ctx`]: the files to read ([`Paths`], fixtures in the
//! tests) and the configuration to use ([`Config`], built from text in the tests).

use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicU8, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use niji::names::hostconf::{self, Domains, Env, Settings};

use niji::error::{Errno, Result};
use niji::mem::TryVec;
use niji::names::cache::Category;
use niji::names::db;
use niji::names::nss::{self, Answer, Config, Database, LookupError, Service, Spec, Step, DATABASES, INLINE_STEPS, STEP_BYTES};
use niji::users::{self, Group, Gshadow, Passwd, Shadow};
use niji_kernel::fd::Fd;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_rt::chunks::{ChunkPages, Chunks};
use niji_rt::sync::GroupMutex;

use crate::nss_files::{self as files, Key};
use crate::result_slots::Buf;

/// The files the switch and its `files` source read (NUL-terminated paths).
#[derive(Clone, Copy, Debug)]
pub struct Paths<'a> {
    /// `nsswitch.conf`.
    pub nsswitch: &'a [u8],
    /// Path to the resolver host-ordering configuration file.
    pub host_conf: &'a [u8],
    /// Path to the RFC 6724 address-precedence policy file.
    pub gai_conf: &'a [u8],
    /// `hosts`.
    pub hosts: &'a [u8],
    /// `networks`.
    pub networks: &'a [u8],
    /// `services`.
    pub services: &'a [u8],
    /// `protocols`.
    pub protocols: &'a [u8],
    /// `rpc`.
    pub rpc: &'a [u8],
    /// `ethers`.
    pub ethers: &'a [u8],
    /// `netgroup`.
    pub netgroup: &'a [u8],
    /// `aliases`.
    pub aliases: &'a [u8],
    /// `passwd`.
    pub passwd: &'a [u8],
    /// `group`.
    pub group: &'a [u8],
    /// `shadow`.
    pub shadow: &'a [u8],
    /// `gshadow`.
    pub gshadow: &'a [u8],
}

/// The system's files.
pub const SYSTEM: Paths<'static> = Paths {
    nsswitch: b"/etc/nsswitch.conf\0",
    host_conf: b"/etc/host.conf\0",
    gai_conf: b"/etc/gai.conf\0",
    hosts: b"/etc/hosts\0",
    networks: b"/etc/networks\0",
    services: b"/etc/services\0",
    protocols: b"/etc/protocols\0",
    rpc: b"/etc/rpc\0",
    ethers: files::ETHERS,
    netgroup: b"/etc/netgroup\0",
    aliases: b"/etc/aliases\0",
    passwd: files::PASSWD,
    group: files::GROUP,
    shadow: files::SHADOW,
    gshadow: files::GSHADOW,
};

// ------------------------------------------------------------------------------ watched files

/// A configuration file read once and again when it changes: its identity when last read.
///
/// While the name-service cache is in use and validated less than a second ago (D-16.10), the
/// system's `nsswitch.conf`, `host.conf` and `gai.conf` are not `stat`ed again until its next
/// validation (`crate::nscache::NsCache::config_epoch`): the cache's window is theirs too, so
/// that an answer it serves and the configuration a lookup uses agree.
#[derive(Debug)]
pub struct Watched {
    lock: GroupMutex<{ niji_rt::sync::group::NSS }>,
    loaded: AtomicBool,
    /// Present (1) or missing (2), device, inode, size, change and modification times.
    stamp: [AtomicU64; 8],
    /// The cache's validation epoch when the file was last checked (`u64::MAX`: none).
    epoch: AtomicU64,
}

impl Default for Watched {
    fn default() -> Watched {
        Watched::new()
    }
}

impl Watched {
    /// Never read.
    pub const fn new() -> Watched {
        Watched { lock: GroupMutex::new(), loaded: AtomicBool::new(false), stamp: [const { AtomicU64::new(0) }; 8], epoch: AtomicU64::new(u64::MAX) }
    }

    /// Free the lock whoever held it if the process took a lock of its group (`used`).
    /// If a vanished thread held the lock, clear `loaded` so the next call reloads whole state.
    pub fn reset_lock_if_used(&self, used: u32) {
        if used & niji_rt::sync::group::NSS != 0 {
            if self.lock.is_locked() {
                self.loaded.store(false, Release);
            }
            self.lock.reset();
        }
    }

    /// True while some thread holds the watched file's lock.
    pub fn is_locked(&self) -> bool {
        self.lock.is_locked()
    }

    /// Take the watched file's lock.
    pub fn lock<'a, S: Sys>(&'a self, sys: &'a S) -> niji_rt::sync::MutexGuard<'a, S> {
        self.lock.lock(sys)
    }

    /// Make the next [`Watched::with`] load the file again.
    pub fn forget(&self) {
        self.loaded.store(false, Relaxed);
    }

    /// Under the lock: when `path` was never read, or (`recheck`) changed since, `load` with its
    /// text (`None` when it cannot be read); then `read`.
    pub fn with<S: Sys, T>(&self, sys: &S, path: &[u8], recheck: bool, load: impl FnOnce(Option<&[u8]>), read: impl FnOnce() -> T) -> T {
        let _g = self.lock.lock(sys);
        let loaded = self.loaded.load(Relaxed);
        let epoch = if loaded && recheck && crate::nscache::covers(path) { crate::nscache::NSCACHE.config_epoch(sys) } else { None };
        let skip = epoch.is_some_and(|e| e == self.epoch.load(Relaxed));
        if !loaded || (recheck && !skip) {
            self.epoch.store(epoch.unwrap_or(u64::MAX), Relaxed);
            let st = KStr::from_nul_terminated(path).and_then(|p| sys.fstatat(Fd::CWD, p, 0));
            let u = |v: i64| u64::from_ne_bytes(v.to_ne_bytes());
            let now = match st {
                Ok(s) => [1, s.dev, s.ino, u(s.size), u(s.ctime.sec), u(s.ctime.nsec), u(s.mtime.sec), u(s.mtime.nsec)],
                Err(_) => [2, 0, 0, 0, 0, 0, 0, 0],
            };
            if !loaded || self.stamp.iter().zip(now).any(|(a, b)| a.load(Relaxed) != b) {
                let text = niji::system::read_file(sys, path).ok();
                load(text.as_deref());
                for (a, b) in self.stamp.iter().zip(now) {
                    a.store(b, Relaxed);
                }
                self.loaded.store(true, Relaxed);
            }
        }
        read()
    }
}

// ------------------------------------------------------------------------------ the switch

/// A database's slot in a [`Lines`] table: whether it has a line (1) or not (0), how many of
/// its sources the slot holds (at most [`INLINE_STEPS`]), then those sources.
const SLOT: usize = 2 + INLINE_STEPS * STEP_BYTES;
const TABLE: usize = DATABASES * SLOT;

/// One configuration's lines in atomics (S9), read and written under their owner's lock. The
/// common line (at most [`INLINE_STEPS`] sources) is all in `inline`; the sources past those
/// are one word each in `more`, database after database, so a line has no limit but memory. The
/// chunks only grow and never move.
struct Lines {
    inline: Buf<TABLE>,
    /// Per database, its sources in `more`.
    extra: [AtomicUsize; DATABASES],
    more: Chunks,
}

/// The longest line `c` has past the inline sources: the words it needs in [`Lines::more`].
fn extra_of(c: &Config) -> usize {
    Database::ALL.iter().map(|&db| c.line(db).map_or(0, |s| s.steps().len().saturating_sub(INLINE_STEPS))).fold(0, usize::saturating_add)
}

/// `c` with every line past the inline sources taken as a line that does not parse (no
/// source): what a line memory cannot hold gives.
#[cold]
#[inline(never)]
fn without_long(mut c: Config) -> Config {
    for db in Database::ALL {
        if c.line(db).is_some_and(|s| s.steps().len() > INLINE_STEPS) {
            c.set(db, Some(Spec::EMPTY));
        }
    }
    c
}

impl Lines {
    const fn new() -> Lines {
        Lines { inline: Buf::new(), extra: [const { AtomicUsize::new(0) }; DATABASES], more: Chunks::new() }
    }

    /// Hold `c`. `ENOMEM` (nothing changed) when its long lines need memory that is out.
    fn store(&self, pages: &dyn ChunkPages, c: &Config) -> Result<()> {
        let total = extra_of(c);
        if total > 0 && !self.more.reserve_first(pages, total, 1) {
            return Err(Errno::ENOMEM);
        }
        let mut at = 0usize;
        for ((k, db), extra) in Database::ALL.into_iter().enumerate().zip(&self.extra) {
            let mut slot = [0u8; SLOT];
            let steps = c.line(db).map_or(&[][..], Spec::steps);
            let (head, tail) = steps.split_at_checked(INLINE_STEPS).unwrap_or((steps, &[]));
            let [flag, n, rest @ ..] = &mut slot;
            *flag = u8::from(c.line(db).is_some());
            *n = u8::try_from(head.len()).unwrap_or(0);
            for (chunk, s) in rest.as_chunks_mut::<STEP_BYTES>().0.iter_mut().zip(head) {
                chunk.copy_from_slice(&s.encode());
            }
            self.inline.store_at(k.saturating_mul(SLOT), &slot);
            for s in tail {
                let mut w = [0u8; 8];
                for (d, b) in w.iter_mut().zip(s.encode()) {
                    *d = b;
                }
                if let Some(word) = self.more.get(pages, at, 1).and_then(<[_]>::first) {
                    word.store(u64::from_le_bytes(w), Relaxed);
                }
                at = at.saturating_add(1);
            }
            extra.store(tail.len(), Relaxed);
        }
        Ok(())
    }

    /// Set each database `into` that has a line here to that line. `ENOMEM` when a long line
    /// could not be held: it is then given as a line that does not parse (no source).
    fn load(&self, pages: &dyn ChunkPages, into: &mut Config) -> Result<()> {
        let mut r = Ok(());
        let mut at = 0usize;
        for ((k, db), extra) in Database::ALL.into_iter().enumerate().zip(&self.extra) {
            let base = k.saturating_mul(SLOT);
            let extra = extra.load(Relaxed);
            let first = at;
            at = at.saturating_add(extra);
            let mut head = [0u8; 2];
            self.inline.load_at(base, &mut head);
            let [1, n] = head else { continue };
            // Only the sources the line has: a lookup reads a few bytes, not the whole table.
            let mut bytes = [0u8; INLINE_STEPS * STEP_BYTES];
            let body = bytes.get_mut(..usize::from(n).min(INLINE_STEPS).saturating_mul(STEP_BYTES)).unwrap_or(&mut []);
            self.inline.load_at(base.saturating_add(2), body);
            let mut spec = Spec::EMPTY;
            let mut ok = true;
            for chunk in body.as_chunks::<STEP_BYTES>().0.iter() {
                // In place: cannot fail.
                ok &= Step::decode(chunk).is_some_and(|s| spec.push(s).is_ok());
            }
            if extra > 0 {
                match self.load_more(pages, &mut spec, first, extra) {
                    Ok(true) => {}
                    Ok(false) => ok = false,
                    Err(e) => {
                        r = Err(e);
                        spec = Spec::EMPTY;
                    }
                }
            }
            into.set(db, ok.then_some(spec));
        }
        r
    }

    /// The `n` sources from word `first` of `more`, onto `spec`: `Ok(false)` when they do not
    /// decode, `ENOMEM` when memory is out.
    #[cold]
    #[inline(never)]
    fn load_more(&self, pages: &dyn ChunkPages, spec: &mut Spec, first: usize, n: usize) -> Result<bool> {
        for i in first..first.saturating_add(n) {
            let Some(w) = self.more.get(pages, i, 1).and_then(<[_]>::first) else { return Ok(false) };
            let Some(s) = Step::decode(&w.load(Relaxed).to_le_bytes()) else { return Ok(false) };
            spec.push(s)?;
        }
        Ok(true)
    }
}

/// The process's switch configuration: the file's lines and `__nss_configure_lookup`'s
/// overrides, each in a [`Lines`] table.
pub struct Switch {
    file: Watched,
    lines: Lines,
    overrides: Lines,
    override_lock: niji_rt::sync::GroupMutex<{ niji_rt::sync::group::NSS }>,
    /// Whether `__nss_configure_lookup` was ever called (until then the overrides are empty and
    /// are not decoded per lookup).
    overridden: AtomicBool,
}

impl Default for Switch {
    fn default() -> Switch {
        Switch::new()
    }
}

impl Switch {
    /// Free the lock whoever held it, if the process took a lock of its group (`used`,
    /// `niji_rt::sync::groups_used`): in a `fork` child, for a holder that does not exist there
    /// (`fork::free_gone_holders`, D-22.38).
    pub fn reset_lock_if_used(&self, used: u32) {
        self.file.reset_lock_if_used(used);
        self.override_lock.reset_if_used(used);
    }

    /// Nothing read, nothing overridden.
    pub const fn new() -> Switch {
        Switch { file: Watched::new(), lines: Lines::new(), overrides: Lines::new(), override_lock: niji_rt::sync::GroupMutex::new(), overridden: AtomicBool::new(false) }
    }

    /// The configuration now: the file `path` (re-read when it changed), then the overrides.
    /// `pages`: the memory the long lines live in.
    pub fn config<S: Sys>(&self, sys: &S, pages: &dyn ChunkPages, path: &[u8]) -> Config {
        self.config_checked(sys, pages, path, true)
    }

    /// The configuration as last read (read now if it never was), without checking the file
    /// (the name-service cache's account stamp, whose own record covers the file's identity).
    pub fn config_as_read<S: Sys>(&self, sys: &S, pages: &dyn ChunkPages, path: &[u8]) -> Config {
        self.config_checked(sys, pages, path, false)
    }

    fn config_checked<S: Sys>(&self, sys: &S, pages: &dyn ChunkPages, path: &[u8], recheck: bool) -> Config {
        let mut c = self.file.with(
            sys,
            path,
            recheck,
            |text| {
                let c = text.map(Config::parse).unwrap_or(Config::EMPTY);
                if self.lines.store(pages, &c).is_err() {
                    // Without the short lines nothing needs memory.
                    let _ = self.lines.store(pages, &without_long(c));
                }
            },
            || {
                let mut c = Config::EMPTY;
                let _ = self.lines.load(pages, &mut c);
                c
            },
        );
        if self.overridden.load(Acquire) {
            let _g = self.override_lock.lock(sys);
            let _ = self.overrides.load(pages, &mut c);
        }
        c
    }

    /// Whether `__nss_configure_lookup` was ever called (the name-service cache then stays out
    /// of every lookup, D-16.10: the overrides are this process's alone).
    pub fn overridden(&self) -> bool {
        self.overridden.load(Acquire)
    }

    /// `__nss_configure_lookup(db, text)`: `db`'s sources are `text` from now on. `EINVAL` for
    /// an unknown database or a source list that does not parse (D-16.1); `ENOMEM` when a list
    /// past the inline sources cannot be held (the overrides are then unchanged).
    pub fn configure<S: Sys>(&self, sys: &S, pages: &dyn ChunkPages, db: &[u8], text: &[u8]) -> Result<()> {
        let db = Database::from_name(db).ok_or(Errno::EINVAL)?;
        let spec = Spec::try_parse(text)?;
        let _g = self.override_lock.lock(sys);
        let mut c = Config::EMPTY;
        self.overrides.load(pages, &mut c)?;
        c.set(db, Some(spec));
        self.overrides.store(pages, &c)?;
        self.overridden.store(true, Release);
        Ok(())
    }
}

/// The process's switch.
pub static SWITCH: Switch = Switch::new();

/// Domains in atomics (read and written under [`HostConf`]'s locks).
#[derive(Debug)]
struct AtomicDomains {
    n: AtomicU8,
    lens: [AtomicU8; hostconf::MAX_TRIM],
    text: [AtomicU8; hostconf::MAX_TRIM * hostconf::MAX_DOMAIN],
}

impl AtomicDomains {
    const fn new() -> AtomicDomains {
        AtomicDomains { n: AtomicU8::new(0), lens: [const { AtomicU8::new(0) }; hostconf::MAX_TRIM], text: [const { AtomicU8::new(0) }; hostconf::MAX_TRIM * hostconf::MAX_DOMAIN] }
    }

    fn store(&self, d: &Domains) {
        let mut n = 0u8;
        for ((x, len), chunk) in d.iter().zip(&self.lens).zip(self.text.chunks(hostconf::MAX_DOMAIN)) {
            len.store(u8::try_from(x.len()).unwrap_or(0), Relaxed);
            for (a, &b) in chunk.iter().zip(x) {
                a.store(b, Relaxed);
            }
            n = n.saturating_add(1);
        }
        self.n.store(n, Relaxed);
    }

    fn load(&self) -> Domains {
        let mut d = Domains::EMPTY;
        let mut buf = [0u8; hostconf::MAX_DOMAIN];
        for (len, chunk) in self.lens.iter().zip(self.text.chunks(hostconf::MAX_DOMAIN)).take(usize::from(self.n.load(Relaxed))) {
            let l = usize::from(len.load(Relaxed));
            for (b, a) in buf.iter_mut().zip(chunk).take(l) {
                *b = a.load(Relaxed);
            }
            d.add_list(buf.get(..l).unwrap_or(&[]));
        }
        d
    }
}

/// The longest `RESOLV_HOST_CONF` kept, with its NUL (the kernel's `PATH_MAX`: a longer path
/// cannot be opened, so it is kept as the empty path, which cannot be opened either).
const HOST_CONF_PATH_MAX: usize = 4096;

/// A path in atomics, NUL-terminated (written once under [`HostConf`]'s environment lock,
/// before the `Release` store that publishes it).
#[derive(Debug)]
struct AtomicPath {
    /// Bytes before the NUL; `u16::MAX`: no path.
    len: AtomicU16,
    text: [AtomicU8; HOST_CONF_PATH_MAX],
}

impl AtomicPath {
    const fn new() -> AtomicPath {
        AtomicPath { len: AtomicU16::new(u16::MAX), text: [const { AtomicU8::new(0) }; HOST_CONF_PATH_MAX] }
    }

    fn store(&self, p: &[u8]) {
        let p = if p.len() < HOST_CONF_PATH_MAX { p } else { &[] };
        for (a, &b) in self.text.iter().zip(p.iter().chain(&[0])) {
            a.store(b, Relaxed);
        }
        self.len.store(u16::try_from(p.len()).unwrap_or(0), Relaxed);
    }

    /// The path with its NUL into `buf` (`None`: no path).
    fn load<'b>(&self, buf: &'b mut [u8; HOST_CONF_PATH_MAX]) -> Option<&'b [u8]> {
        let l = usize::from(self.len.load(Relaxed));
        if l >= HOST_CONF_PATH_MAX {
            return None;
        }
        for (b, a) in buf.iter_mut().zip(&self.text).take(l.saturating_add(1)) {
            *b = a.load(Relaxed);
        }
        buf.get(..=l)
    }
}

/// `host.conf`'s settings (`niji::names::hostconf`, D-16.13): the file's, re-read when it
/// changes, with the `RESOLV_*` environment the process gave once ([`HostConf::env_once`]).
#[derive(Debug)]
pub struct HostConf {
    file: Watched,
    /// `RESOLV_HOST_CONF`: the file read in place of the system's `host.conf`.
    env_path: AtomicPath,
    multi: AtomicBool,
    reorder: AtomicBool,
    trim: AtomicDomains,
    env_lock: niji_rt::sync::GroupMutex<{ niji_rt::sync::group::NSS }>,
    env_read: AtomicBool,
    /// 0 unset (or neither `on` nor `off`), 1 off, 2 on: `RESOLV_MULTI`, `RESOLV_REORDER`.
    env_flags: [AtomicU8; 2],
    env_override: AtomicBool,
    env_override_trim: AtomicDomains,
    env_add_trim: AtomicDomains,
    /// Bit 0: the file read last has a problem to report; bits 1 and 2: `RESOLV_MULTI`,
    /// `RESOLV_REORDER` hold a bad value ([`hostconf::BAD_MULTI`], [`hostconf::BAD_REORDER`], shifted by one).
    diag_flags: AtomicU8,
    /// The diagnostics' one chance has passed (the first host lookup).
    diag_done: AtomicBool,
}

impl Default for HostConf {
    fn default() -> HostConf {
        HostConf::new()
    }
}

/// `multi on` in a `host.conf` text (no environment).
pub fn multi_of(text: &[u8]) -> bool {
    hostconf::parse(Some(text), &Env::default()).multi
}

impl HostConf {
    /// Free the lock whoever held it, if the process took a lock of its group (`used`,
    /// `niji_rt::sync::groups_used`): in a `fork` child, for a holder that does not exist there
    /// (`fork::free_gone_holders`, D-22.38).
    pub fn reset_lock_if_used(&self, used: u32) {
        self.file.reset_lock_if_used(used);
        self.env_lock.reset_if_used(used);
    }

    /// Never read.
    pub const fn new() -> HostConf {
        HostConf {
            file: Watched::new(),
            env_path: AtomicPath::new(),
            multi: AtomicBool::new(false),
            reorder: AtomicBool::new(false),
            trim: AtomicDomains::new(),
            env_lock: niji_rt::sync::GroupMutex::new(),
            env_read: AtomicBool::new(false),
            env_flags: [const { AtomicU8::new(0) }; 2],
            env_override: AtomicBool::new(false),
            env_override_trim: AtomicDomains::new(),
            env_add_trim: AtomicDomains::new(),
            diag_flags: AtomicU8::new(0),
            diag_done: AtomicBool::new(false),
        }
    }

    /// Record the environment `read` gives, the first time only (one load per lookup after it:
    /// no lookup walks the environment): the `RESOLV_*` values and the `RESOLV_HOST_CONF` path.
    /// A file loaded before it is loaded again.
    pub fn env_once<'p, S: Sys>(&self, sys: &S, read: impl FnOnce() -> (Env, Option<&'p [u8]>)) {
        if self.env_read.load(Acquire) {
            return;
        }
        let _g = self.env_lock.lock(sys);
        if self.env_read.load(Relaxed) {
            return;
        }
        let (e, path) = read();
        if let Some(p) = path {
            self.env_path.store(p);
        }
        let code = |v: Option<Option<bool>>| match v {
            Some(Some(true)) => 2,
            Some(Some(false)) => 1,
            _ => 0,
        };
        let [m, r] = &self.env_flags;
        m.store(code(e.multi), Relaxed);
        r.store(code(e.reorder), Relaxed);
        self.env_override.store(e.override_trim.is_some(), Relaxed);
        self.env_override_trim.store(&e.override_trim.unwrap_or_default());
        self.env_add_trim.store(&e.add_trim.unwrap_or_default());
        self.diag_flags.fetch_or(e.bad().wrapping_shl(1), Relaxed);
        self.file.forget();
        self.env_read.store(true, Release);
    }

    fn env(&self) -> Env {
        let [m, r] = &self.env_flags;
        let flag = |f: &AtomicU8| match f.load(Relaxed) {
            2 => Some(Some(true)),
            1 => Some(Some(false)),
            _ => None,
        };
        let add = self.env_add_trim.load();
        Env {
            multi: flag(m),
            reorder: flag(r),
            override_trim: self.env_override.load(Relaxed).then(|| self.env_override_trim.load()),
            add_trim: (!add.is_empty()).then_some(add),
        }
    }

    /// The settings now (the file `path` re-read when it changed; `RESOLV_HOST_CONF`'s file in
    /// place of the system's).
    pub fn settings<S: Sys>(&self, sys: &S, path: &[u8]) -> Settings {
        // One load in the common case (no `RESOLV_HOST_CONF`): the buffer only when it is set.
        if self.env_read.load(Acquire) && self.env_path.len.load(Relaxed) != u16::MAX && path == SYSTEM.host_conf {
            let mut buf = [0u8; HOST_CONF_PATH_MAX];
            if let Some(p) = self.env_path.load(&mut buf) {
                return self.settings_of(sys, p);
            }
        }
        self.settings_of(sys, path)
    }

    fn settings_of<S: Sys>(&self, sys: &S, path: &[u8]) -> Settings {
        self.file.with(
            sys,
            path,
            true,
            |t| {
                let s = hostconf::parse(t, &self.env());
                if !self.diag_done.load(Relaxed) {
                    let bad = t.is_some_and(hostconf::has_problem);
                    self.diag_flags.fetch_and(!1, Relaxed);
                    self.diag_flags.fetch_or(u8::from(bad), Relaxed);
                }
                self.multi.store(s.multi, Relaxed);
                self.reorder.store(s.reorder, Relaxed);
                self.trim.store(&s.trim);
            },
            || Settings { multi: self.multi.load(Relaxed), reorder: self.reorder.load(Relaxed), trim: self.trim.load() },
        )
    }

    /// Print the reference's diagnostics for a bad `host.conf` line or `RESOLV_*` value on
    /// standard error: once per process, at the first host lookup (`get` gives the environment
    /// value of a name). The normal path is one load.
    pub fn diagnose<'e, S: Sys>(&self, sys: &S, path: &[u8], get: impl Fn(&[u8]) -> Option<&'e [u8]>) {
        if self.diag_done.load(Acquire) || self.diag_done.swap(true, Acquire) {
            return;
        }
        let flags = self.diag_flags.load(Relaxed);
        if flags == 0 {
            return;
        }
        let mut out = Diag { sys, buf: [0; 512], len: 0 };
        if flags & 1 != 0 {
            let mut pbuf = [0u8; HOST_CONF_PATH_MAX];
            let env_p = if self.env_path.len.load(Relaxed) != u16::MAX && path == SYSTEM.host_conf { self.env_path.load(&mut pbuf) } else { None };
            let p = env_p.unwrap_or(path);
            if let Ok(text) = niji::system::read_file(sys, p) {
                let name = p.strip_suffix(&[0]).unwrap_or(p);
                hostconf::problems(&text, |n, prob| {
                    out.put(name);
                    out.put(b": line ");
                    out.num(n);
                    out.put(b": ");
                    out.message(&prob.pieces());
                });
            }
        }
        for (bit, var) in [(hostconf::BAD_MULTI, &b"RESOLV_MULTI"[..]), (hostconf::BAD_REORDER, &b"RESOLV_REORDER"[..])] {
            if (flags >> 1) & bit != 0 {
                out.put(var);
                out.put(b": line 1: ");
                out.message(&[b"expected `on' or `off', found `", get(var).unwrap_or(&[]), b"'"]);
            }
        }
        out.flush();
    }

    /// `multi` now (the file `path` re-read when it changed).
    pub fn multi<S: Sys>(&self, sys: &S, path: &[u8]) -> bool {
        self.settings(sys, path).multi
    }
}

/// Standard error output of the diagnostics, in a small buffer (flushed when full).
struct Diag<'s, S: Sys> {
    sys: &'s S,
    buf: [u8; 512],
    len: usize,
}

impl<S: Sys> Diag<'_, S> {
    fn put(&mut self, data: &[u8]) {
        for &b in data {
            if self.len == self.buf.len() {
                self.flush();
            }
            if let Some(c) = self.buf.get_mut(self.len) {
                *c = b;
                self.len = self.len.saturating_add(1);
            }
        }
    }

    fn num(&mut self, mut n: usize) {
        let mut d = [0u8; 20];
        let mut i = d.len();
        loop {
            i = i.saturating_sub(1);
            if let Some(c) = d.get_mut(i) {
                *c = b'0'.saturating_add(u8::try_from(n.checked_rem(10).unwrap_or(0)).unwrap_or(0));
            }
            n = n.checked_div(10).unwrap_or(0);
            if n == 0 || i == 0 {
                break;
            }
        }
        self.put(d.get(i..).unwrap_or(&[]));
    }

    /// The pieces of a message and the newline.
    fn message(&mut self, pieces: &[&[u8]]) {
        for p in pieces {
            self.put(p);
        }
        self.put(b"\n");
    }

    fn flush(&mut self) {
        let mut data = self.buf.get(..self.len).unwrap_or(&[]);
        while !data.is_empty() {
            match self.sys.write(Fd::STDERR, data) {
                Ok(n) if n > 0 => data = data.get(n..).unwrap_or(&[]),
                _ => break,
            }
        }
        self.len = 0;
    }
}

/// The process's `host.conf`.
pub static HOST_CONF: HostConf = HostConf::new();

// ------------------------------------------------------------------------------ lookups

/// What one lookup needs: the kernel, the files, the configuration, `host.conf`'s `multi`, and
/// for host lookups the resolver of the `dns` source and the locale of IDNA texts (part 4).
/// Not `Copy`: a configuration line past the inline sources is an allocation.
pub struct Ctx<'a, S: Sys> {
    /// The kernel.
    pub sys: &'a S,
    /// The memory the process's switch and `gai.conf` tables grow in (the boundary's).
    pub pages: &'a dyn ChunkPages,
    /// The files.
    pub paths: &'a Paths<'a>,
    /// The switch configuration.
    pub config: Config,
    /// `multi on`.
    pub multi: bool,
    /// `host.conf`'s other settings (`reorder`, `trim`), filled by [`Ctx::with_multi`].
    pub hconf: Option<Settings>,
    /// The resolver of the `dns` source (`None`: the source is unavailable).
    pub dns: Option<&'a crate::resolv_compat::Resolver>,
    /// The locale whose character set `AI_IDN`, `AI_CANONIDN` and `NI_IDN` texts are in
    /// (`None`: ASCII only).
    pub locale: Option<&'a niji::locale::Locale>,
    /// The name-service cache's memory (D-16.10; `None`: the lookups are not cached). Only a
    /// context with the system's files uses it ([`Ctx::cached`]).
    pub cache: Option<&'a dyn crate::nscache::Memory>,
}

impl<S: Sys> core::fmt::Debug for Ctx<'_, S> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Ctx").field("paths", self.paths).field("config", &self.config).field("multi", &self.multi).field("hconf", &self.hconf).finish_non_exhaustive()
    }
}

impl<'a, S: Sys> Ctx<'a, S> {
    /// The process's configuration with the files `paths` (`multi` off: only host lookups by
    /// name read `host.conf`, through [`Ctx::with_multi`]).
    pub fn with_paths(sys: &'a S, pages: &'a dyn ChunkPages, paths: &'a Paths<'a>) -> Ctx<'a, S> {
        Ctx { sys, pages, paths, config: SWITCH.config(sys, pages, paths.nsswitch), multi: false, hconf: None, dns: None, locale: None, cache: None }
    }

    /// This context with the name-service cache (D-16.10), which serves it only while it reads
    /// the system's files.
    // TIER(nss::Ctx): builder attaching the name-service cache to a lookup context (D-16.10).
    pub fn cached(self, memory: &'a dyn crate::nscache::Memory) -> Ctx<'a, S> {
        Ctx { cache: Some(memory), ..self }
    }

    /// The process's configuration and the system's files.
    pub fn system(sys: &'a S, pages: &'a dyn ChunkPages) -> Ctx<'a, S> {
        Ctx::with_paths(sys, pages, &SYSTEM)
    }

    /// This context with `host.conf`'s `multi` (the file re-read when it changed), for host
    /// lookups.
    pub fn with_multi(self) -> Ctx<'a, S> {
        let s = HOST_CONF.settings(self.sys, self.paths.host_conf);
        Ctx { multi: s.multi, hconf: (s.reorder || !s.trim.is_empty()).then_some(s), ..self }
    }

    /// A context that reads no configuration file, for a call that consults no database
    /// (`getaddrinfo` and `getnameinfo` with numeric arguments: `crate::gai::uses_switch`,
    /// `crate::gai::ni_uses_switch`). Its configuration is empty, so it must not be used for a
    /// lookup.
    pub fn bare(sys: &'a S, pages: &'a dyn ChunkPages, paths: &'a Paths<'a>) -> Ctx<'a, S> {
        Ctx { sys, pages, paths, config: Config::EMPTY, multi: false, hconf: None, dns: None, locale: None, cache: None }
    }

    /// The sources of `db`.
    pub fn spec(&self, db: Database) -> &Spec {
        self.config.spec(db)
    }

    /// Whether `db` is enumerated (its line names the `files` source).
    pub fn enumerates(&self, db: Database) -> bool {
        self.spec(db).reads_files()
    }

    /// One lookup of `db` answered by the `files` source with the first line of `file` that
    /// `pred` accepts (a copy); every other source is unavailable (see the module
    /// documentation). `compat` is `files` for `passwd`, `group` and `shadow`.
    pub fn line(&self, db: Database, file: &[u8], mut pred: impl FnMut(&[u8]) -> bool) -> Answer<TryVec<u8>> {
        let compat = matches!(db, Database::Passwd | Database::Group | Database::Shadow);
        nss::run(
            self.spec(db),
            |svc| match svc {
                Service::Files => files::find_line(self.sys, file, &mut pred),
                Service::Compat if compat => files::find_line(self.sys, file, &mut pred),
                _ => Err(LookupError::Unavailable),
            },
            |_, _| Ok(()),
        )
    }
}

/// A lookup's answer as the user-database functions report it (D-17.3): the entry, `None` for
/// none (not found, unavailable), or the error (a file that cannot be read, `EAGAIN` for a
/// temporary failure).
pub fn found<T>(a: Answer<T>) -> Result<Option<T>> {
    match a {
        Ok(v) => Ok(Some(v)),
        Err(LookupError::NotFound | LookupError::NoData | LookupError::Unavailable) => Ok(None),
        Err(LookupError::TryAgain | LookupError::Unreachable) => Err(Errno::EAGAIN),
        Err(LookupError::Os(e)) => Err(e),
    }
}

/// A user or group key's kind and bytes for the name-service cache.
fn key_parts<'a>(key: Key<'a>, id: &'a mut [u8; 4]) -> (u8, &'a [u8]) {
    match key {
        Key::Name(n) => (1, n),
        Key::Id(i) => {
            *id = i.to_le_bytes();
            (2, id.as_slice())
        }
    }
}

/// The user record for `key` (`getpwnam`, `getpwuid`), given to `f`.
pub fn passwd<S: Sys, T>(ctx: &Ctx<'_, S>, key: Key<'_>, f: impl FnOnce(&Passwd<'_>) -> T) -> Answer<T> {
    let mut id = [0u8; 4];
    let (kind, part) = key_parts(key, &mut id);
    let line = crate::nscache::line(ctx, Category::Passwd, kind, &[part], || passwd_line(ctx, key))?;
    users::passwd(&line).map(|p| f(&p)).ok_or(LookupError::NotFound)
}

fn passwd_line<S: Sys>(ctx: &Ctx<'_, S>, key: Key<'_>) -> Answer<TryVec<u8>> {
    ctx.line(Database::Passwd, ctx.paths.passwd, |l| users::passwd(l).is_some_and(|p| files::passwd_is(&p, key)))
}

/// [`passwd`] with the process's configuration and the system's files, through the name-service
/// cache (D-16.10): the switch configuration is read only when the cache cannot answer.
// TIER(nss::passwd): checks nscache before reading nsswitch.conf for passwd lookups (D-16.10).
pub fn passwd_cached<S: Sys, T>(sys: &S, memory: &dyn crate::nscache::Memory, key: Key<'_>, f: impl FnOnce(&Passwd<'_>) -> T) -> Answer<T> {
    let mut id = [0u8; 4];
    let (kind, part) = key_parts(key, &mut id);
    let line = crate::nscache::line_system(sys, memory, Category::Passwd, kind, &[part], || passwd_line(&Ctx::system(sys, memory.pages()), key))?;
    users::passwd(&line).map(|p| f(&p)).ok_or(LookupError::NotFound)
}

/// The shadow record of `name` (`getspnam`).
pub fn shadow<S: Sys, T>(ctx: &Ctx<'_, S>, name: &[u8], f: impl FnOnce(&Shadow<'_>) -> T) -> Answer<T> {
    let line = ctx.line(Database::Shadow, ctx.paths.shadow, |l| users::shadow(l).is_some_and(|s| !users::is_compat(s.name) && s.name == name))?;
    users::shadow(&line).map(|s| f(&s)).ok_or(LookupError::NotFound)
}

/// The shadow group record of `name` (`getsgnam`).
pub fn gshadow<S: Sys, T>(ctx: &Ctx<'_, S>, name: &[u8], f: impl FnOnce(&Gshadow<'_>) -> T) -> Answer<T> {
    let line = ctx.line(Database::Gshadow, ctx.paths.gshadow, |l| users::gshadow(l).is_some_and(|g| !users::is_compat(g.name) && g.name == name))?;
    users::gshadow(&line).map(|g| f(&g)).ok_or(LookupError::NotFound)
}

/// Merge the group line `more` into `kept` (`[SUCCESS=merge]`): when both name the same group
/// (name and GID), `more`'s members are appended (repeats kept, as `nsswitch.conf(5)` says);
/// otherwise `kept` stays.
fn merge_group(kept: &mut TryVec<u8>, more: TryVec<u8>) -> Result<()> {
    let (Some(a), Some(b)) = (users::group(kept), users::group(&more)) else { return Ok(()) };
    if a.name != b.name || a.gid != b.gid {
        return Ok(());
    }
    let mut line = TryVec::new();
    line.extend_from_slice(a.name)?;
    line.push(b':')?;
    line.extend_from_slice(a.passwd)?;
    line.push(b':')?;
    let mut gid = niji::net::Text::<12>::new();
    gid.push_dec(u64::from(a.gid));
    line.extend_from_slice(gid.as_bytes())?;
    line.push(b':')?;
    for (i, m) in a.members.iter().chain(b.members.iter()).enumerate() {
        if i > 0 {
            line.push(b',')?;
        }
        line.extend_from_slice(m)?;
    }
    *kept = line;
    Ok(())
}

/// The group record for `key` (`getgrnam`, `getgrgid`), merged across sources as the rules say.
pub fn group<S: Sys, T>(ctx: &Ctx<'_, S>, key: Key<'_>, f: impl FnOnce(&Group<'_>) -> T) -> Answer<T> {
    let mut id = [0u8; 4];
    let (kind, part) = key_parts(key, &mut id);
    let line = crate::nscache::line(ctx, Category::Group, kind, &[part], || group_line(ctx, key))?;
    users::group(&line).map(|g| f(&g)).ok_or(LookupError::NotFound)
}

/// The sources' group line for `key`, merged as the rules say.
fn group_line<S: Sys>(ctx: &Ctx<'_, S>, key: Key<'_>) -> Answer<TryVec<u8>> {
    let pred = |l: &[u8]| users::group(l).is_some_and(|g| files::group_is(&g, key));
    let file = ctx.paths.group;
    nss::run(
        ctx.spec(Database::Group),
        |svc| match svc {
            Service::Files | Service::Compat => files::find_line(ctx.sys, file, pred),
            _ => Err(LookupError::Unavailable),
        },
        merge_group,
    )
}

/// [`group`] with the process's configuration and the system's files, through the name-service
/// cache (D-16.10): the switch configuration is read only when the cache cannot answer.
// TIER(nss::group): checks nscache before reading nsswitch.conf for group lookups (D-16.10).
pub fn group_cached<S: Sys, T>(sys: &S, memory: &dyn crate::nscache::Memory, key: Key<'_>, f: impl FnOnce(&Group<'_>) -> T) -> Answer<T> {
    let mut id = [0u8; 4];
    let (kind, part) = key_parts(key, &mut id);
    let line = crate::nscache::line_system(sys, memory, Category::Group, kind, &[part], || group_line(&Ctx::system(sys, memory.pages()), key))?;
    users::group(&line).map(|g| f(&g)).ok_or(LookupError::NotFound)
}

/// The GIDs of `user`'s groups, `base` first, one per group (`getgrouplist`, `initgroups`): through
/// the `initgroups` database (or `group`'s sources when it has no line), each source that
/// succeeds adding its groups (D-16.1). A source that fails adds nothing. The groups the sources
/// list (without `base`) go through the name-service cache.
pub fn group_list<S: Sys>(ctx: &Ctx<'_, S>, user: &[u8], base: u32) -> Result<TryVec<u32>> {
    let found = crate::nscache::gid_list(ctx, user, || listed_groups(ctx, user))?;
    let mut out = TryVec::new();
    out.push(base)?;
    for &g in found.iter() {
        if g != base {
            out.push(g)?;
        }
    }
    Ok(out)
}

/// The GIDs the sources list for `user`, one per group, in their order.
fn listed_groups<S: Sys>(ctx: &Ctx<'_, S>, user: &[u8]) -> Result<TryVec<u32>> {
    let (spec, inherited) = ctx.config.resolve(Database::Initgroups);
    let mut out = TryVec::new();
    let mut failed = None;
    nss::gather(spec, inherited, |svc| match svc {
        Service::Files | Service::Compat => {
            let text = files::read(ctx.sys, ctx.paths.group)?;
            match files::add_groups(&text, user, &mut out) {
                Ok(true) => Ok(()),
                Ok(false) => Err(LookupError::NotFound),
                Err(e) => {
                    failed = Some(e);
                    Err(LookupError::Os(e))
                }
            }
        }
        _ => Err(LookupError::Unavailable),
    });
    match failed {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

// ------------------------------------------------------------------------------ ethers (§15.7)

/// The Ethernet address of `name` (`ether_hostton`).
pub fn ether_by_name<S: Sys>(ctx: &Ctx<'_, S>, name: &[u8]) -> Answer<[u8; 6]> {
    nss::run(
        ctx.spec(Database::Ethers),
        |svc| match svc {
            Service::Files => files::ether_name(ctx.sys, ctx.paths.ethers, name),
            _ => Err(LookupError::Unavailable),
        },
        |_, _| Ok(()),
    )
}

/// The host name of the Ethernet address `a` (`ether_ntohost`).
pub fn ether_by_addr<S: Sys>(ctx: &Ctx<'_, S>, a: [u8; 6]) -> Answer<TryVec<u8>> {
    nss::run(
        ctx.spec(Database::Ethers),
        |svc| match svc {
            Service::Files => files::ether_addr(ctx.sys, ctx.paths.ethers, a),
            _ => Err(LookupError::Unavailable),
        },
        |_, _| Ok(()),
    )
}

// ------------------------------------------------------------------------------ netgroups (§16.5)

/// The triples of a netgroup and of the netgroups it names, expanded.
#[derive(Debug, Default)]
pub struct Triples {
    /// The fields' text.
    text: TryVec<u8>,
    /// Per triple, each field's offset and length in `text` (`None`: empty, any value).
    items: TryVec<[Option<(usize, usize)>; 3]>,
}

impl Triples {
    /// The number of triples.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The `i`th triple.
    pub fn get(&self, i: usize) -> Option<[Option<&[u8]>; 3]> {
        let t = self.items.get(i)?;
        Some(t.map(|f| f.and_then(|(at, n)| self.text.get(at..at.checked_add(n)?))))
    }

    fn push(&mut self, t: [Option<&[u8]>; 3]) -> Result<()> {
        let mut item = [None; 3];
        for (slot, f) in item.iter_mut().zip(t) {
            if let Some(f) = f {
                *slot = Some((self.text.len(), f.len()));
                self.text.extend_from_slice(f)?;
            }
        }
        self.items.push(item)
    }
}

/// The triples of `group`: its own, then those of the netgroups it names, breadth first, each
/// group once (a loop ends). `NotFound` when `group` itself is unknown; a member group that is
/// unknown adds nothing.
pub fn netgroup<S: Sys>(ctx: &Ctx<'_, S>, group: &[u8]) -> Answer<Triples> {
    let mut out = Triples::default();
    let mut queue: TryVec<TryVec<u8>> = TryVec::new();
    queue.push(TryVec::from_slice(group)?)?;
    let mut next = 0usize;
    while let Some(name) = queue.get(next) {
        let name = TryVec::from_slice(name)?;
        let found = ctx.line(Database::Netgroup, ctx.paths.netgroup, |l| db::netgroup(l, &name).is_some());
        let line = match found {
            Ok(l) => l,
            Err(e) if next == 0 => return Err(e),
            Err(_) => {
                next = next.saturating_add(1);
                continue;
            }
        };
        for m in db::netgroup(&line, &name).into_iter().flatten() {
            match m {
                db::NetMember::Triple(t) => out.push(t)?,
                db::NetMember::Group(g) => {
                    if !queue.iter().any(|q| q.as_slice() == g) {
                        queue.push(TryVec::from_slice(g)?)?;
                    }
                }
            }
        }
        next = next.saturating_add(1);
    }
    Ok(out)
}

/// `innetgr(group, host, user, domain)`: whether a triple of `group` (expanded) matches; a
/// `None` argument matches any field (see `niji::names::db::field_matches`).
pub fn in_netgroup<S: Sys>(ctx: &Ctx<'_, S>, group: &[u8], host: Option<&[u8]>, user: Option<&[u8]>, domain: Option<&[u8]>) -> bool {
    let Ok(t) = netgroup(ctx, group) else { return false };
    (0..t.len()).filter_map(|i| t.get(i)).any(|[h, u, d]| db::field_matches(h, host, true) && db::field_matches(u, user, false) && db::field_matches(d, domain, true))
}

/// The process-wide netgroup enumeration (`setnetgrent`, `getnetgrent`, `endnetgrent`): the
/// group's name and the position (P-scope). Each step expands the group again (netgroup files
/// are small; nothing is kept between calls but the name).
pub struct NetgroupCursor {
    lock: niji_rt::sync::GroupMutex<{ niji_rt::sync::group::NSS }>,
    len: AtomicU64,
    at: AtomicU64,
    name: Buf<1024>,
}

impl Default for NetgroupCursor {
    fn default() -> NetgroupCursor {
        NetgroupCursor::new()
    }
}

impl NetgroupCursor {
    /// Free the lock whoever held it, if the process took a lock of its group (`used`,
    /// `niji_rt::sync::groups_used`): in a `fork` child, for a holder that does not exist there
    /// (`fork::free_gone_holders`, D-22.38).
    pub fn reset_lock_if_used(&self, used: u32) {
        self.lock.reset_if_used(used);
    }

    /// No group.
    pub const fn new() -> NetgroupCursor {
        NetgroupCursor { lock: niji_rt::sync::GroupMutex::new(), len: AtomicU64::new(0), at: AtomicU64::new(0), name: Buf::new() }
    }

    /// `setnetgrent(group)`: whether the group is known (an empty one included). A name longer
    /// than 1023 bytes names no group this source knows.
    pub fn set<S: Sys>(&self, ctx: &Ctx<'_, S>, group: &[u8]) -> bool {
        let _g = self.lock.lock(ctx.sys);
        self.at.store(0, Relaxed);
        self.len.store(0, Relaxed);
        if group.is_empty() || group.len() > 1023 || netgroup(ctx, group).is_err() {
            return false;
        }
        self.name.store(group);
        self.len.store(u64::try_from(group.len()).unwrap_or(0), Relaxed);
        true
    }

    /// `endnetgrent()`.
    pub fn end<S: Sys>(&self, sys: &S) {
        let _g = self.lock.lock(sys);
        self.len.store(0, Relaxed);
        self.at.store(0, Relaxed);
    }

    /// The next triple, given to `f`, which may refuse it (`false`: no room, the position stays).
    /// `Ok(None)` at the end or without a group.
    pub fn next<S: Sys, T>(&self, ctx: &Ctx<'_, S>, f: impl FnOnce([Option<&[u8]>; 3]) -> Option<T>) -> Result<Option<Option<T>>> {
        let _g = self.lock.lock(ctx.sys);
        let n = usize::try_from(self.len.load(Relaxed)).unwrap_or(0);
        if n == 0 {
            return Ok(None);
        }
        let mut name = [0u8; 1024];
        let name = name.get_mut(..n).ok_or(Errno::EINVAL)?;
        self.name.load(name);
        let t = match netgroup(ctx, name) {
            Ok(t) => t,
            Err(LookupError::Os(e)) => return Err(e),
            Err(_) => return Ok(None),
        };
        let at = usize::try_from(self.at.load(Relaxed)).unwrap_or(usize::MAX);
        let Some(triple) = t.get(at) else { return Ok(None) };
        let r = f(triple);
        if r.is_some() {
            self.at.store(u64::try_from(at.saturating_add(1)).unwrap_or(u64::MAX), Relaxed);
        }
        Ok(Some(r))
    }
}

/// The process's netgroup enumeration.
pub static NETGROUP_CURSOR: NetgroupCursor = NetgroupCursor::new();

// ------------------------------------------------------------------------------ aliases (§16.6)

/// The `aliases` entry `name` (ASCII case ignored), given to `f`.
pub fn alias<S: Sys, T>(ctx: &Ctx<'_, S>, name: &[u8], f: impl FnOnce(&db::Alias<'_>) -> T) -> Answer<T> {
    let entry = nss::run(
        ctx.spec(Database::Aliases),
        |svc| match svc {
            Service::Files => files::alias_entry(ctx.sys, ctx.paths.aliases, name),
            _ => Err(LookupError::Unavailable),
        },
        |_, _| Ok(()),
    )?;
    match db::alias_at(&entry, 0) {
        Some((Some(a), _)) => Ok(f(&a)),
        _ => Err(LookupError::NotFound),
    }
}
