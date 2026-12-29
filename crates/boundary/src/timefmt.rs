//! Formatting and parsing time (spec §23.7; D-23.7): the glue between the C entry points and
//! the engines `niji::time::format` (`strftime`, `wcsftime`), `niji::time::parse`
//! (`strptime`) and `niji_legacy::getdate`.
//!
//! * The process's zone is reached as an implicit `tzset` would (§23.6 names `strftime` among
//!   the functions that call it), and only by the directives that need it: `%Z` with a NULL or
//!   empty `tm_zone`, `%s`, `strptime`'s `%s`, and `getdate`.
//! * `strftime`'s full-buffer result (`Written::Truncated`) is 0, as is an empty result (⚑ ARB,
//!   D-23.7); NULL arguments are 0 with `EFAULT` (S6).
//! * `strptime` sets only the fields it determined; a mismatch is NULL without `errno`, a NULL
//!   argument NULL with `EFAULT`.
//! * `getdate` stores its `struct tm` in the calling thread's result slots (`SLOT_GETDATE`, D-H3)
//!   and its error in `getdate_err`; `getdate_r` returns the error and writes only on success.

use niji::error::{Errno, KResult};
use niji::locale::view::LocaleView;
use niji::locale::Locale;
use niji::time::fast;
use niji::time::format::{self, Tm, Written};
use niji::text::Source;
use niji::time::parse::{self, Local, Options};
use niji::time::{Fields, Zone};
use niji_abi::layout::struct_tm;
use niji_abi::pack;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::CLOCK_REALTIME;
use niji_legacy::getdate;
use niji_rt::thread::SLOT_GETDATE;

use crate::sys::CSys;
use crate::{conv, data, process, strz, thread, zone};

/// The process's zone, selected on first use.
struct Process {
    zone: core::cell::OnceCell<&'static Zone>,
}

impl Process {
    fn new() -> Process {
        Process { zone: core::cell::OnceCell::new() }
    }

    fn zone(&self) -> &'static Zone {
        self.zone.get_or_init(zone::implicit)
    }

    fn local_of(&self, z: &'static Zone, t: i64) -> KResult<Local<usize>> {
        let l = z.at(t)?;
        Ok(Local { civil: l.civil, isdst: l.isdst, offset: l.offset, zone: zone::addr(z.name_z(l.name)) })
    }
}

impl format::Env for Process {
    fn zone_name(&self, dst: bool) -> &[u8] {
        let z = self.zone();
        let g = z.globals();
        z.name(if dst { g.dst } else { g.std })
    }

    fn seconds(&self, tm: &Tm<'_>) -> i128 {
        let f = Fields {
            year: tm.full_year(),
            month: i64::from(tm.mon).saturating_add(1),
            day: i64::from(tm.mday),
            hour: i64::from(tm.hour),
            minute: i64::from(tm.min),
            second: i64::from(tm.sec),
        };
        let z = self.zone();
        match z.resolve(&f, tm.isdst) {
            Ok((t, _)) => i128::from(t),
            // Beyond time_t: the exact count, at the zone's standard offset.
            Err(_) => f.seconds().saturating_add(i128::from(z.globals().timezone)),
        }
    }
}

impl parse::Env for Process {
    type Zone = usize;

    fn local(&self, t: i64) -> KResult<Local<usize>> {
        self.local_of(self.zone(), t)
    }
}

impl getdate::Env for Process {
    fn now(&self) -> KResult<i64> {
        Ok(CSys.clock_gettime(CLOCK_REALTIME)?.sec)
    }

    fn mktime(&self, f: &Fields, isdst: i32) -> KResult<Local<usize>> {
        let z = self.zone();
        let (_, l) = z.resolve(f, isdst)?;
        Ok(Local { civil: l.civil, isdst: l.isdst, offset: l.offset, zone: zone::addr(z.name_z(l.name)) })
    }
}

fn tm_of<'a>(scope: &'a conv::Scope<'_>, t: &struct_tm) -> Tm<'a> {
    Tm {
        sec: t.tm_sec,
        min: t.tm_min,
        hour: t.tm_hour,
        mday: t.tm_mday,
        mon: t.tm_mon,
        year: t.tm_year,
        wday: t.tm_wday,
        yday: t.tm_yday,
        isdst: t.tm_isdst,
        gmtoff: t.tm_gmtoff,
        zone: strz::tm_zone(scope, t.tm_zone),
    }
}

fn length(w: KResult<Written>) -> KResult<usize> {
    match w? {
        Written::Fits(n) => Ok(n),
        Written::Truncated { .. } => Ok(0),
    }
}

/// `strftime(s, max, fmt, tm)` in `loc`: the length, or 0 (does not fit, or empty).
pub fn strftime(buf: KResult<&mut [u8]>, fmt: KResult<&[u8]>, tm: Option<&struct_tm>, view: &LocaleView) -> KResult<usize> {
    let (buf, fmt, tm) = (buf?, fmt?, tm.ok_or(Errno::EFAULT)?);
    conv::with_scope(|scope| {
        // The fast lane takes the plain cases and leaves the buffer as the engine would, else None.
        if let Some(n) = fast::strftime(buf, fmt, &Raw(tm, scope), view) {
            return Ok(n);
        }
        length(format::strftime(buf, fmt, &tm_of(scope, tm), view.locale(), &Process::new()))
    })
}

/// The caller's `struct tm`, read in place by the fast lane (`tm_zone` only for `%Z`).
struct Raw<'a, 'id>(&'a struct_tm, &'a conv::Scope<'id>);

impl fast::TmRead for Raw<'_, '_> {
    #[inline]
    fn sec(&self) -> i32 {
        self.0.tm_sec
    }
    #[inline]
    fn min(&self) -> i32 {
        self.0.tm_min
    }
    #[inline]
    fn hour(&self) -> i32 {
        self.0.tm_hour
    }
    #[inline]
    fn mday(&self) -> i32 {
        self.0.tm_mday
    }
    #[inline]
    fn mon(&self) -> i32 {
        self.0.tm_mon
    }
    #[inline]
    fn year(&self) -> i32 {
        self.0.tm_year
    }
    #[inline]
    fn wday(&self) -> i32 {
        self.0.tm_wday
    }
    #[inline]
    fn yday(&self) -> i32 {
        self.0.tm_yday
    }
    #[inline]
    fn isdst(&self) -> i32 {
        self.0.tm_isdst
    }
    #[inline]
    fn gmtoff(&self) -> i64 {
        self.0.tm_gmtoff
    }
    fn zone(&self) -> Option<&[u8]> {
        strz::tm_zone(self.1, self.0.tm_zone)
    }
}

/// `wcsftime(s, max, fmt, tm)` in `loc`: the length in wide characters, or 0.
pub fn wcsftime(buf: KResult<&mut [i32]>, fmt: KResult<&[i32]>, tm: Option<&struct_tm>, loc: &Locale) -> KResult<usize> {
    let (buf, fmt, tm) = (buf?, fmt?, tm.ok_or(Errno::EFAULT)?);
    conv::with_scope(|scope| length(format::strftime(buf, fmt, &tm_of(scope, tm), loc, &Process::new())))
}

/// `strptime(s, fmt, tm)` (`loc: None` for the calling thread's locale, `Some(addr)` for
/// `strptime_l`): parses locale-independent numeric/ISO formats directly over NUL-terminated
/// pointers without measuring either string, falling back to the general locale-aware parser only
/// for locale-dependent or modified directives.
#[inline(always)]
pub fn strptime_auto(
    s: KResult<strz::CBytes<'_>>,
    fmt: KResult<strz::CBytes<'_>>,
    tm: Option<&mut struct_tm>,
    loc: Option<usize>,
) -> KResult<usize> {
    let (s, fmt, tm) = (s?, fmt?, tm.ok_or(Errno::EFAULT)?);
    let mut cur_s = s;
    let mut cur_f = fmt;
    match parse::parse_numeric_c(&mut cur_s, &mut cur_f) {
        parse::NumericMatch::Matched(f) => {
            apply_numeric(tm, &f);
            Ok(cur_s.addr())
        }
        parse::NumericMatch::Mismatch => Ok(0),
        parse::NumericMatch::NeedsLocale => strptime_fallback(s, fmt, tm, loc),
    }
}

/// Store the fields present in `f` into `tm`.
#[inline(always)]
fn apply_numeric(tm: &mut struct_tm, f: &parse::NumericFields) {
    let m = f.mask;
    if m & (parse::F_SEC | parse::F_MIN | parse::F_HOUR | parse::F_GMTOFF) != 0 {
        if m & parse::F_SEC != 0 {
            tm.tm_sec = f.sec;
        }
        if m & parse::F_MIN != 0 {
            tm.tm_min = f.min;
        }
        if m & parse::F_HOUR != 0 {
            tm.tm_hour = f.hour;
        }
        if m & parse::F_GMTOFF != 0 {
            tm.tm_gmtoff = f.gmtoff;
        }
    }
    if m & parse::F_MDAY != 0 {
        tm.tm_mday = f.mday;
    }
    if m & parse::F_MON != 0 {
        tm.tm_mon = f.mon;
    }
    if m & parse::F_YEAR != 0 {
        tm.tm_year = f.year;
    }
    if m & parse::F_WDAY != 0 {
        tm.tm_wday = f.wday;
    }
    if m & parse::F_YDAY != 0 {
        tm.tm_yday = f.yday;
    }
}

/// Cold locale-aware `strptime` fallback for formats [`parse::parse_numeric_c`] declines.
#[cold]
#[inline(never)]
fn strptime_fallback(
    s: strz::CBytes<'_>,
    fmt: strz::CBytes<'_>,
    tm: &mut struct_tm,
    loc: Option<usize>,
) -> KResult<usize> {
    let base = s.addr();
    let mut text = s.into_byte_text().first_window();
    let fmt = fmt.to_slice();
    let l = match loc {
        Some(addr) => crate::locale::of(addr),
        None => crate::locale::current(),
    };
    strptime_parsed(base, &mut text, fmt, tm, l)
}

/// `strptime(s, fmt, tm)` in `loc`, where `s` is at `base` and read through `text`: the address
/// after the parsed text, or 0 if the text does not match; the fields it determined are stored
/// in `tm`.
pub fn strptime(base: usize, text: KResult<strz::ZText<'_, u8>>, fmt: KResult<&[u8]>, tm: Option<&mut struct_tm>, loc: &Locale) -> KResult<usize> {
    let (text, fmt, tm) = (text?, fmt?, tm.ok_or(Errno::EFAULT)?);
    let mut text = text.first_window();
    strptime_parsed(base, &mut text, fmt, tm, loc)
}

/// General locale-aware `strptime` over an already-windowed `text`.
fn strptime_parsed(base: usize, text: &mut strz::ZText<'_, u8>, fmt: &[u8], tm: &mut struct_tm, loc: &Locale) -> KResult<usize> {
    let Some(p) = parse::strptime(text, fmt, loc, &Process::new(), Options::default()) else { return Ok(0) };
    let set = |dst: &mut i32, v: Option<i32>| {
        if let Some(v) = v {
            *dst = v;
        }
    };
    set(&mut tm.tm_sec, p.sec);
    set(&mut tm.tm_min, p.min);
    set(&mut tm.tm_hour, p.hour);
    set(&mut tm.tm_mday, p.mday);
    set(&mut tm.tm_mon, p.mon);
    set(&mut tm.tm_year, p.year);
    set(&mut tm.tm_wday, p.wday);
    set(&mut tm.tm_yday, p.yday);
    set(&mut tm.tm_isdst, p.isdst);
    if let Some(off) = p.gmtoff {
        tm.tm_gmtoff = off;
    }
    if let Some(z) = p.zone {
        tm.tm_zone = z;
    }
    Ok(base.saturating_add(text.taken()))
}

/// The `struct tm` of `getdate(s)`, or the `getdate_err` number.
fn resolve(s: KResult<&[u8]>) -> Result<struct_tm, i32> {
    let s = s.map_err(|_| getdate::INVALID)?;
    conv::with_scope(|scope| {
        let datemsk = process::getenv(b"DATEMSK").map(|a| strz::env_value(scope, a));
        let l = getdate::getdate(&CSys, datemsk, s, crate::locale::current(), &Process::new())?;
        Ok(pack::tm(&l.civil, l.isdst, l.offset, l.zone))
    })
}

/// `getdate(s)`: the address of the calling thread's result, or 0 with `getdate_err` set.
pub fn getdate(s: KResult<&[u8]>) -> usize {
    match resolve(s) {
        Ok(tm) => thread::with_result_area::<64, _>(SLOT_GETDATE, |area| match area {
            Some(buf) => {
                buf.store(&pack::tm_bytes(&tm));
                buf.addr()
            }
            // No result slots for this thread (D-C0.2): "memory allocation failed".
            None => {
                data::getdate_err.store(getdate::NO_MEMORY, core::sync::atomic::Ordering::Relaxed);
                0
            }
        }),
        Err(e) => {
            data::getdate_err.store(e, core::sync::atomic::Ordering::Relaxed);
            0
        }
    }
}

/// `getdate_r(s, res)`: 0 with `*res` filled, or the error number (`res` NULL: 8).
pub fn getdate_r(s: KResult<&[u8]>, res: Option<&mut struct_tm>) -> i32 {
    let Some(res) = res else { return getdate::INVALID };
    match resolve(s) {
        Ok(tm) => {
            zone::write_tm(res, tm);
            0
        }
        Err(e) => e,
    }
}
