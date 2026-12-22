//! `fmtmsg` and `addseverity` (spec §2.6; D-2.6), from the spec and `spec/behaviour/fmtmsg.md`.
//! Design: D-2.10 (F1-F7).
//!
//! A message is up to five fields, always in this order: label, severity, text, action (printed
//! as `TO FIX: action`) and tag. A field is present when its pointer is not NULL (an empty
//! string is present) and, for the severity, when it is not `MM_NOSEV`. A present field is
//! followed, when another present field comes after it, by its own separator: `": "` after the
//! label and the severity, a newline after the text, two spaces after the action. Every message
//! ends with a newline.
//!
//! `MSGVERB` (colon-separated keywords `label`, `severity`, `text`, `action`, `tag`, one
//! optional trailing colon; any other form selects every field) chooses the fields printed on
//! standard error; the console always gets every field. `SEV_LEVEL` (`keyword,level,string`
//! elements separated by colons; the keyword is ignored, the level is a whole C integer of any
//! base above 4 and within `int`, the string is everything after the second comma; malformed
//! elements are skipped) adds severities. Both are read once, at the first `fmtmsg`, into the
//! one table `addseverity` also writes, in call order.
//!
//! The message is put together once as a list of pieces and written to each destination in one
//! piece when memory allows (piece by piece otherwise). `fmtmsg` reports through its result
//! only: `errno` is as it was.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};

use niji::error::Errno;
use niji::mem::TryVec;
use niji::num::parse::{parse_i64, Dialect, Status};
use niji::text::Encoding;
use niji_kernel::fd::Fd;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{O_CLOEXEC, O_NOCTTY, O_WRONLY};
use niji_legacy::stdio_compat as sc;
use niji_rt::chunks::Chunks;

use crate::heap::KernelPages;
use crate::stdio::{self, Locking};
use crate::sys::CSys;
use crate::{conv, errno, locale, process, strz};

/// `MM_PRINT`: the message goes to standard error.
const MM_PRINT: i64 = 0x100;
/// `MM_CONSOLE`: the message goes to the console.
const MM_CONSOLE: i64 = 0x200;
/// `MM_OK`.
const MM_OK: i32 = 0;
/// `MM_NOTOK`: an invalid argument, or every requested output failed.
const MM_NOTOK: i32 = -1;
/// `MM_NOMSG`: writing to standard error failed.
const MM_NOMSG: i32 = 1;
/// `MM_NOCON`: writing to the console failed.
const MM_NOCON: i32 = 4;

/// The fields, one bit each, in message order.
const LABEL: u32 = 1;
const SEVERITY: u32 = 2;
const TEXT: u32 = 4;
const ACTION: u32 = 8;
const TAG: u32 = 16;
const ALL: u32 = LABEL | SEVERITY | TEXT | ACTION | TAG;

/// Each field in message order: its bit, what is printed before it, and its separator from a
/// following field.
const LAYOUT: [(u32, &[u8], &[u8]); 5] = [(LABEL, b"", b": "), (SEVERITY, b"", b": "), (TEXT, b"", b"\n"), (ACTION, b"TO FIX: ", b"  "), (TAG, b"", b"")];

/// The `MSGVERB` keywords.
const KEYWORDS: [(&[u8], u32); 5] = [(b"label", LABEL), (b"severity", SEVERITY), (b"text", TEXT), (b"action", ACTION), (b"tag", TAG)];

/// The standard severities by level (`MM_HALT` = 1 to `MM_INFO` = 4; 0 is `MM_NOSEV`).
const STANDARD: [&str; 5] = ["", "HALT", "ERROR", "WARNING", "INFO"];
niji_kernel::str_pool!(
    /// [`STANDARD`], row for row (D-X.1001).
    Standard = STANDARD
);

/// The highest standard level: added severities are above it.
const LAST_STANDARD: i32 = 4;

/// The words of an added severity: its level (0: a free entry), then the address and length of
/// its print string, a copy kept for the rest of the process (a string read under [`LOCK`]
/// stays valid after it).
const WORDS: usize = 3;

/// The added severities (`addseverity` and `SEV_LEVEL`), as many as memory allows (D-2.6):
/// chunks mapped as they are needed, the first at the first added severity.
static ADDED: Chunks = Chunks::new();
/// Entries of [`ADDED`] handed out so far (free ones among them are used again first).
static USED: AtomicUsize = AtomicUsize::new(0);
/// Serialises [`ADDED`] and the reading of the environment.
pub(crate) static LOCK: niji_rt::sync::GroupMutex<{ niji_rt::sync::group::FMTMSG }> = niji_rt::sync::GroupMutex::new();
/// Whether the environment was read (at the first `fmtmsg`).
static ENV_READ: AtomicBool = AtomicBool::new(false);
/// The fields `MSGVERB` selects.
static SELECTED: AtomicU32 = AtomicU32::new(ALL);

/// Entry `i` of [`ADDED`].
fn at<'a>(pages: &'a KernelPages<'_>, i: usize) -> Option<&'a [AtomicU64]> {
    ADDED.get(pages, i, WORDS)
}

/// Word `k` of an entry.
fn word(a: &[AtomicU64], k: usize) -> usize {
    a.get(k).map_or(0, |w| usize::try_from(w.load(Relaxed)).unwrap_or(0))
}

/// Set word `k` of an entry.
fn set_word(a: &[AtomicU64], k: usize, v: usize) {
    if let Some(w) = a.get(k) {
        w.store(u64::try_from(v).unwrap_or(0), Relaxed);
    }
}

/// A level as an entry's first word (its bit pattern; 0 stays 0).
fn level_word(level: i32) -> usize {
    usize::try_from(u32::from_ne_bytes(level.to_ne_bytes())).unwrap_or(0)
}

/// Under [`LOCK`]: the entry holding `level` (0: a free entry).
fn entry<'a>(pages: &'a KernelPages<'_>, level: i32) -> Option<&'a [AtomicU64]> {
    (0..USED.load(Relaxed)).filter_map(|i| at(pages, i)).find(|a| word(a, 0) == level_word(level))
}

/// Under [`LOCK`]: a new entry (free), past the ones handed out; `None` without memory.
fn new_entry<'a>(pages: &'a KernelPages<'_>) -> Option<&'a [AtomicU64]> {
    let i = USED.load(Relaxed);
    if !ADDED.reserve(pages, i, WORDS) {
        return None;
    }
    let a = at(pages, i)?;
    USED.store(i.checked_add(1)?, Relaxed);
    Some(a)
}

/// Under [`LOCK`]: the print string of an entry.
fn print_string(a: &[AtomicU64]) -> &'static [u8] {
    // Entries store leaked `TryVec<u8>` slices (`define`), immutable and never freed.
    match word(a, 2) {
        0 => b"",
        len => conv::permanent_bytes(word(a, 1), len),
    }
}

/// Under [`LOCK`]: make `level` (above 4) print a copy of `text`, or remove it for `None`.
/// False when there is nothing to remove, or no memory for the entry or the copy.
fn define(level: i32, text: Option<&[u8]>) -> bool {
    KernelPages::with(|pages| {
        let Some(text) = text else {
            return entry(pages, level).map(|a| set_word(a, 0, 0)).is_some();
        };
        let Some(slot) = entry(pages, level).or_else(|| entry(pages, 0)).or_else(|| new_entry(pages)) else {
            return false;
        };
        let mut copy = TryVec::new();
        if copy.extend_from_slice(text).is_err() {
            return false;
        }
        let kept: &'static [u8] = copy.leak();
        set_word(slot, 1, kept.as_ptr().expose_provenance());
        set_word(slot, 2, kept.len());
        set_word(slot, 0, level_word(level));
        true
    })
}

/// `s` split at the first `sep`.
fn split_once(s: &[u8], sep: u8) -> Option<(&[u8], &[u8])> {
    let (head, tail) = s.split_at(s.iter().position(|&b| b == sep)?);
    Some((head, tail.get(1..)?))
}

/// The fields a `MSGVERB` value selects.
fn msgverb(value: &[u8]) -> u32 {
    let body = value.strip_suffix(b":").unwrap_or(value);
    if body.is_empty() {
        return ALL;
    }
    let mut selected = 0;
    for word in body.split(|&b| b == b':') {
        match KEYWORDS.iter().find(|(k, _)| *k == word) {
            Some((_, bit)) => selected |= bit,
            None => return ALL,
        }
    }
    selected
}

/// A `SEV_LEVEL` element's level and print string; `None` when malformed or not above 4.
fn sev_level_element(element: &[u8]) -> Option<(i32, &[u8])> {
    let (_keyword, rest) = split_once(element, b',')?;
    let (level, string) = split_once(rest, b',')?;
    let parsed = parse_i64(&mut niji::text::Known::new(level), 0, Dialect::C99);
    if !matches!(parsed.status, Status::Ok) || parsed.used != level.len() {
        return None;
    }
    let level = i32::try_from(parsed.value).ok()?;
    (level > LAST_STANDARD).then_some((level, string))
}

/// Read `MSGVERB` and `SEV_LEVEL`, the first time only.
fn read_environment() {
    if ENV_READ.load(Acquire) {
        return;
    }
    let _g = LOCK.lock(&CSys);
    if ENV_READ.load(Relaxed) {
        return;
    }
    conv::with_scope(|scope| {
        let var = |name: &[u8]| process::getenv(name).map(|a| strz::env_value(scope, a));
        SELECTED.store(var(b"MSGVERB").map_or(ALL, msgverb), Relaxed);
        for element in var(b"SEV_LEVEL").unwrap_or(b"").split(|&b| b == b':') {
            if let Some((level, string)) = sev_level_element(element) {
                define(level, Some(string));
            }
        }
    });
    ENV_READ.store(true, Release);
}

/// The print string of `severity`: `Some(None)` for `MM_NOSEV`, `None` for an unknown level.
fn severity_text(severity: i32) -> Option<Option<&'static [u8]>> {
    match severity {
        0 => Some(None),
        1..=LAST_STANDARD => <Standard as niji_kernel::strpool::Pool>::get(usize::try_from(severity).ok()?).map(|s| Some(s.as_bytes())),
        _ if severity > LAST_STANDARD => {
            let _g = LOCK.lock(&CSys);
            KernelPages::with(|pages| entry(pages, severity).map(|a| Some(print_string(a))))
        }
        _ => None,
    }
}

/// Whether `label` is `component:subcomponent` of at most 10 and 14 bytes (split at the first
/// colon).
fn label_ok(label: &[u8]) -> bool {
    split_once(label, b':').is_some_and(|(component, sub)| component.len() <= 10 && sub.len() <= 14)
}

/// A message as its pieces, in order.
struct Message<'a> {
    parts: [&'a [u8]; 16],
    n: usize,
}

impl<'a> Message<'a> {
    /// The message of the present `fields` (in [`LAYOUT`] order) that `select` names.
    fn of(fields: &[Option<&'a [u8]>; 5], select: u32) -> Message<'a> {
        let mut m = Message { parts: [b""; 16], n: 0 };
        let mut separator: &[u8] = b"";
        for (&(bit, before, after), value) in LAYOUT.iter().zip(fields) {
            if let (true, Some(v)) = (select & bit != 0, value) {
                m.push(separator);
                m.push(before);
                m.push(v);
                separator = after;
            }
        }
        m.push(b"\n");
        m
    }

    fn push(&mut self, piece: &'a [u8]) {
        if let Some(slot) = self.parts.get_mut(self.n) {
            *slot = piece;
            self.n = self.n.saturating_add(1);
        }
    }

    fn pieces(&self) -> &[&'a [u8]] {
        self.parts.get(..self.n).unwrap_or(&[])
    }

    /// The message in one buffer, `None` without memory for it.
    fn joined(&self) -> Option<TryVec<u8>> {
        let mut whole = TryVec::new();
        self.pieces().iter().try_for_each(|p| whole.extend_from_slice(p)).ok()?;
        Some(whole)
    }
}

/// Write `m` to the current `stderr` stream in its orientation (an undecided one becomes
/// byte-oriented): whether it all went.
fn to_stderr(m: &Message<'_>) -> bool {
    let enc = Encoding::of(locale::current());
    let whole = m.joined();
    let r = stdio::with(stdio::stderr(), Locking::Locked, |g, file, ext| match &whole {
        Some(w) => sc::write_text(g, file, ext, w.as_slice(), true, enc),
        None => m.pieces().iter().try_for_each(|p| sc::write_text(g, file, ext, p, true, enc)),
    });
    matches!(r, Ok(Ok(())))
}

/// Write all of `data` to `fd`.
fn write_all(fd: Fd, mut data: &[u8]) -> bool {
    while !data.is_empty() {
        match CSys.write(fd, data) {
            Ok(0) => return false,
            Ok(n) => data = data.get(n..).unwrap_or(b""),
            Err(Errno::EINTR) => {}
            Err(_) => return false,
        }
    }
    true
}

/// Write `m` to `/dev/console`: whether it all went.
fn to_console(m: &Message<'_>) -> bool {
    let path = niji_kernel::kpath!("/dev/console");
    let Ok(fd) = CSys.openat(Fd::CWD, path, O_WRONLY | O_NOCTTY | O_CLOEXEC, 0) else {
        return false;
    };
    let ok = match m.joined() {
        Some(w) => write_all(fd, w.as_slice()),
        None => m.pieces().iter().all(|p| write_all(fd, p)),
    };
    let _ = CSys.close(fd);
    ok
}

/// `fmtmsg(classification, label, severity, text, action, tag)`.
pub fn fmtmsg(classification: i64, label: Option<&[u8]>, severity: i32, text: Option<&[u8]>, action: Option<&[u8]>, tag: Option<&[u8]>) -> i32 {
    if label.is_some_and(|l| !label_ok(l)) {
        return MM_NOTOK;
    }
    read_environment();
    let Some(severity) = severity_text(severity) else {
        return MM_NOTOK;
    };
    let fields = [label, severity, text, action, tag];
    let saved = errno::get();
    let printed = (classification & MM_PRINT != 0).then(|| to_stderr(&Message::of(&fields, SELECTED.load(Relaxed))));
    let consoled = (classification & MM_CONSOLE != 0).then(|| to_console(&Message::of(&fields, ALL)));
    errno::set_raw(saved);
    match (printed, consoled) {
        (Some(false), Some(false)) => MM_NOTOK,
        (Some(false), _) => MM_NOMSG,
        (_, Some(false)) => MM_NOCON,
        _ => MM_OK,
    }
}

/// `addseverity(severity, text)`: give `severity` (above 4) the print string `text` (a copy),
/// or remove it for NULL.
pub fn addseverity(severity: i32, text: Option<&[u8]>) -> i32 {
    if severity <= LAST_STANDARD {
        return MM_NOTOK;
    }
    let _g = LOCK.lock(&CSys);
    if define(severity, text) { MM_OK } else { MM_NOTOK }
}

#[cfg(test)]
mod tests {
    use super::*;

    // no spec clause: the pool equals its build-time source, row for row (D-X.1001); MM_NOSEV and an unknown
    // level have no standard text.
    #[test]
    fn standard_pool_equals_its_source() {
        assert_eq!(niji_kernel::strpool::mismatch::<Standard>(&STANDARD), None);
        let got: Vec<_> = (0..=5).map(severity_text).collect();
        assert_eq!(got, [Some(None), Some(Some(&b"HALT"[..])), Some(Some(b"ERROR")), Some(Some(b"WARNING")), Some(Some(b"INFO")), None]);
    }

    #[test]
    fn msgverb_forms() {
        assert_eq!(msgverb(b"text:action"), TEXT | ACTION);
        assert_eq!(msgverb(b"tag:label:"), TAG | LABEL);
        for all in [&b""[..], b":", b"text::tag", b"text:bogus", b"TEXT", b"::"] {
            assert_eq!(msgverb(all), ALL, "{all:?}");
        }
    }

    #[test]
    fn sev_level_elements() {
        assert_eq!(sev_level_element(b"x,5,FIVE"), Some((5, &b"FIVE"[..])));
        assert_eq!(sev_level_element(b",0x10,A,B"), Some((16, &b"A,B"[..])));
        assert_eq!(sev_level_element(b"x,010,"), Some((8, &b""[..])));
        for bad in [&b"x,4,FOUR"[..], b"x,-7,N", b"x,9", b"x", b"x,,E", b"x,5z,E", b"x,2147483648,B"] {
            assert_eq!(sev_level_element(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn labels() {
        for good in [&b"ABCDEFGHIJ:abcdefghijklmn"[..], b":", b"a:b:c"] {
            assert!(label_ok(good));
        }
        for bad in [&b"ABCDEFGHIJK:x"[..], b"a:abcdefghijklmno", b"nocolon", b""] {
            assert!(!label_ok(bad));
        }
    }

    #[test]
    fn layout() {
        let all = [Some(&b"UX:cat"[..]), Some(&b"ERROR"[..]), Some(&b"text"[..]), Some(&b"act"[..]), Some(&b"tag"[..])];
        let text = |m: Message<'_>| m.joined().map(|w| w.as_slice().to_vec());
        assert_eq!(text(Message::of(&all, ALL)).as_deref(), Some(&b"UX:cat: ERROR: text\nTO FIX: act  tag\n"[..]));
        assert_eq!(text(Message::of(&all, TAG | LABEL)).as_deref(), Some(&b"UX:cat: tag\n"[..]));
        assert_eq!(text(Message::of(&[None; 5], ALL)).as_deref(), Some(&b"\n"[..]));
    }
}
