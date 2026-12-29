//! Formatted output glue (spec §12.6, §12.11; D-12.4, D-12.5, D-12.8, D-12.12): a format's
//! arguments read from the C `va_list`, the calling thread's locale and `errno`, the
//! destinations (a stream, a descriptor, a caller buffer, a fresh allocation, an obstack), and
//! the registered conversions: their argument functions, handlers and types are C functions,
//! called here.
//!
//! A handler writes to a `FILE *`: it is given a memory stream of the destination's orientation
//! (`open_memstream`, or `open_wmemstream` for wide output), and what it wrote there becomes the
//! conversion's output, counted as written. While anything is registered, output to a stream is
//! collected first and written at the end, so a handler never runs while the destination's
//! record is in use.

use niji_rt::cap::Alloc;
use core::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed}};

use niji::error::{Errno, KResult};
use niji::mem::TryVec;
use niji::num::float::{Float, Format, Rounding};
use niji::printf::{self as pf, Arg, Class, Conv, Len, Out, Parsed, Registered, Unit};
use niji::text::{self, Decoded, Encoding, MbState};
use niji_abi::layout::struct_printf_info;
use niji_kernel::fd::Fd;
use niji_kernel::machine::Machine;
use niji_kernel::sys::Sys;
use niji_legacy::printf_registry::{self as reg, Info};
use niji_legacy::stdio_compat::PlanSlot;
use niji_legacy::stdio_compat::{self as sc, Env as _};

use crate::stdio::{self, Locking};
use crate::sys::CSys;
use crate::va_source::CVa;
use crate::{caller_alloc, conv, errno, ffi, locale, tb};

/// The library's side of rendering: argument memory, the locale, `errno` at entry.
pub(crate) struct Env<'id> {
    loc: &'static niji::locale::Locale,
    enc: Encoding,
    errno_at_entry: i32,
    rounding: Rounding,
    _brand: conv::Brand<'id>,
}

impl<'id> Env<'id> {
    fn new(brand: conv::Brand<'id>) -> Env<'id> {
        let loc = locale::current();
        // ARCH(x86_64): rounding mode read from MXCSR; FPCR on aarch64 (A-9)
        Env { loc, enc: Encoding::of(loc), errno_at_entry: errno::get(), rounding: niji_legacy::num_compat::rounding(CSys.mxcsr()), _brand: brand }
    }

    /// For `pf::render_simple`, which asks only `text`: the thread's locale, `errno` and the
    /// rounding mode are not read (about 7% of a short `snprintf`, measured).
    fn text_only(brand: conv::Brand<'id>) -> Env<'id> {
        static C: niji::locale::Locale = niji::locale::Locale::C;
        Env { loc: &C, enc: Encoding::of(&C), errno_at_entry: 0, rounding: Rounding::Nearest, _brand: brand }
    }
}

/// [`Env`] for the one-pass loop (D-12.36): `errno` is read at entry (what `%m` prints); the
/// locale and the rounding mode only when a conversion first asks for them (integers and
/// strings never do; the reading was about 7% of a short `snprintf`, measured for
/// [`Env::text_only`]). For fortified calls (`flag > 0`), `fortify_origin` holds the format
/// address to verify before any `%n` store. Neither can change during the call.
pub(crate) struct LazyEnv<'id> {
    errno_at_entry: i32,
    fortify_origin: Option<usize>,
    full: core::cell::OnceCell<Env<'id>>,
    brand: conv::Brand<'id>,
}

impl<'id> LazyEnv<'id> {
    fn new(origin: usize, flag: i32, brand: conv::Brand<'id>) -> LazyEnv<'id> {
        LazyEnv {
            errno_at_entry: errno::get(),
            fortify_origin: (flag > 0).then_some(origin),
            full: core::cell::OnceCell::new(),
            brand,
        }
    }

    fn full(&self) -> &Env<'id> {
        self.full.get_or_init(|| Env { errno_at_entry: self.errno_at_entry, ..Env::new(self.brand) })
    }

    fn full_mut(&mut self) -> &mut Env<'id> {
        let _ = self.full();
        self.full.get_mut().unwrap_or_else(|| unreachable!())
    }
}

impl pf::Env for LazyEnv<'_> {
    fn text(&self, addr: usize, max: Option<usize>) -> &[u8] {
        conv::printf_text_for_lazy(self, addr, max)
    }

    fn wide(&self, addr: usize, max: Option<usize>) -> &[i32] {
        conv::printf_wide_for_lazy(self, addr, max)
    }

    fn store_count(&mut self, addr: usize, len: Len, count: usize) {
        if !count_origin_allowed(&mut self.fortify_origin) {
            crate::process::fortify_fail(b"%n in writable segment detected");
        }
        conv::store_int(addr, count_size(len), i64::try_from(count).unwrap_or(i64::MAX));
    }

    fn error_text(&mut self, out: &mut pf::ErrorText) -> KResult<()> {
        self.full_mut().error_text(out)
    }

    fn radix(&self) -> &[u8] {
        self.full().radix()
    }

    fn thousands(&self) -> &[u8] {
        self.full().thousands()
    }

    fn grouping(&self) -> &[u8] {
        self.full().grouping()
    }

    fn digit(&self, d: u8) -> &[u8] {
        self.full().digit(d)
    }

    fn encode(&self, wc: u32, out: &mut [u8; 16]) -> Option<usize> {
        self.full().encode(wc, out)
    }

    fn decode(&self, input: &[u8]) -> Option<(u32, usize)> {
        self.full().decode(input)
    }

    fn rounding(&self) -> Rounding {
        self.full().rounding()
    }
}

/// The C `va_list` as the one-pass loop's argument source (D-12.36).
impl pf::VaArgs for CVa {
    #[inline(always)]
    fn int(&mut self) -> u64 {
        niji_abi::va::VaSource::int(self)
    }

    #[inline(always)]
    fn double(&mut self) -> u64 {
        niji_abi::va::VaSource::double(self)
    }

    #[inline(always)]
    fn long_double(&mut self) -> u128 {
        niji_abi::va::VaSource::long_double(self)
    }
}

/// The size in bytes of the object `%n` stores into.
fn count_size(len: Len) -> usize {
    match len {
        Len::Char | Len::Fast(0..=8) => 1,
        Len::Short => 2,
        Len::None => 4,
        Len::Bits(n) => usize::from(n / 8).clamp(1, 8),
        _ => 8,
    }
}

/// Whether `addr` lies in a read-only loadable segment of the executable or a loaded DSO (D-12.4).
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn format_is_read_only(addr: usize) -> bool {
    if crate::process::is_read_only(addr) {
        return true;
    }
    let walk = crate::posix::s27_dynlink::LOADER_ITERATE.load(Acquire);
    if walk == 0 {
        return false;
    }
    #[allow(clippy::as_conversions, reason = "function pointer address has no conversion other than as")]
    let cb = (dso_read_only as extern "C" fn(&niji_abi::layout::struct_dl_phdr_info, usize, usize) -> core::ffi::c_int
        as *const ())
        .expose_provenance();
    c_int(
        // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
        unsafe { ffi::niji_machine_call3(walk, word(cb), word(addr), 0) }) != 0
}

/// Loader walk callback for [`format_is_read_only`]: returns 1 (ending the walk) when `addr` lies
/// in a non-writable `PT_LOAD` segment of the object described by `info`.
extern "C" fn dso_read_only(
    info: &niji_abi::layout::struct_dl_phdr_info,
    _size: usize,
    addr: usize,
) -> core::ffi::c_int {
    let phnum = usize::from(info.dlpi_phnum);
    let bias = usize::try_from(info.dlpi_addr).unwrap_or(0);
    conv::with_scope(|scope| {
        let words = conv::image_program_headers(scope, info.dlpi_phdr, phnum.saturating_mul(niji_rt::start::PHDR_WORDS));
        core::ffi::c_int::from(niji_rt::start::read_only(words, phnum, bias, addr))
    })
}

/// Verify that a fortified call's format string resides in read-only memory before `%n` writes.
fn count_origin_allowed(fortify_origin: &mut Option<usize>) -> bool {
    if let Some(origin) = *fortify_origin {
        if !format_is_read_only(origin) {
            return false;
        }
        *fortify_origin = None;
    }
    true
}

impl pf::Env for Env<'_> {
    #[inline]
    fn text(&self, addr: usize, max: Option<usize>) -> &[u8] {
        conv::printf_text_for_env(self, addr, max)
    }

    fn wide(&self, addr: usize, max: Option<usize>) -> &[i32] {
        conv::printf_wide_for_env(self, addr, max)
    }

    fn store_count(&mut self, addr: usize, len: Len, count: usize) {
        conv::store_int(addr, count_size(len), i64::try_from(count).unwrap_or(i64::MAX));
    }

    fn error_text(&mut self, out: &mut pf::ErrorText) -> KResult<()> {
        match niji::diag::description(self.errno_at_entry) {
            Some(d) => out.extend_from_slice(d.as_bytes()),
            None => {
                let mut b = [0u8; 32];
                let n = niji::diag::unknown(self.errno_at_entry, &mut b);
                out.extend_from_slice(b.get(..n).unwrap_or(&[]))
            }
        }
    }

    fn radix(&self) -> &[u8] {
        self.loc.decimal_point()
    }

    fn thousands(&self) -> &[u8] {
        self.loc.thousands_sep()
    }

    fn grouping(&self) -> &[u8] {
        self.loc.grouping()
    }

    fn digit(&self, d: u8) -> &[u8] {
        let s = self.loc.outdigit(d);
        const ASCII: &[u8; 10] = b"0123456789";
        if s.is_empty() { ASCII.get(usize::from(d)..usize::from(d).saturating_add(1)).unwrap_or(b"0") } else { s }
    }

    fn encode(&self, wc: u32, out: &mut [u8; 16]) -> Option<usize> {
        text::encode(wc, self.enc, out)
    }

    fn decode(&self, input: &[u8]) -> Option<(u32, usize)> {
        match text::decode(&mut { MbState::INITIAL }, input, self.enc) {
            Decoded::Char(c, n) => Some((c, n)),
            Decoded::Null => Some((0, 1)),
            _ => None,
        }
    }

    fn rounding(&self) -> Rounding {
        self.rounding
    }

    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn custom(&mut self, call: &pf::Call<'_>) -> KResult<pf::Custom> {
        let Some((handler, _)) = reg::handler(call.conv.letter) else { return Ok(pf::Custom::Declined(TryVec::new())) };
        let info = Info::call(call).to_c();
        // Each argument in a slot of its own, and the array of their addresses.
        let mut slots: TryVec<Slot> = TryVec::with_capacity(call.args.len().max(1))?;
        for a in call.args {
            slots.push(Slot(match *a {
                Arg::Int(v) | Arg::Double(v) => [v, 0],
                Arg::LongDouble(b) => [u64::try_from(b & u128::from(u64::MAX)).unwrap_or(0), u64::try_from(b >> 64).unwrap_or(0)],
                Arg::User(addr) => [u64::try_from(addr).unwrap_or(0), 0],
            }))?;
        }
        let mut ptrs: TryVec<usize> = TryVec::with_capacity(slots.len().max(1))?;
        for s in slots.iter() {
            ptrs.push(addr_of(s))?;
        }
        // The handler writes to a memory stream of the destination's orientation.
        let vars = [AtomicUsize::new(0), AtomicUsize::new(0)];
        let fp = stdio::open_memstream(crate::heap::grant(), Ok(addr_of(&vars[0])), Ok(addr_of(&vars[1])), call.wide)?;
        if !call.wide {
            // Byte-oriented from the start, as the destination is: wide output to it fails.
            let _ = stdio::fwide(fp, -1);
        }
        let r = c_int(
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { ffi::niji_machine_call3(handler, word(fp), word(addr_of(&info)), word(ptrs.as_slice().as_ptr().expose_provenance())) });
        let failure = Errno::new(errno::get()).unwrap_or(Errno::EINVAL);
        let closed = stdio::fclose(fp);
        let (buf, len) = (vars[0].load(Relaxed), vars[1].load(Relaxed));
        let written = memstream_units(buf, len, call.wide);
        stdio::Glue::with(|g| g.free(buf));
        closed?;
        let written = written?;
        Ok(match r {
            -2 => pf::Custom::Declined(written),
            r if r < 0 => pf::Custom::Failed(written, failure),
            _ => pf::Custom::Done(written),
        })
    }
}

/// A handler's argument: the value's bytes, 16-aligned for a `long double`.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Slot([u64; 2]);

/// A registered type's object, which the type's function writes (16-aligned).
#[repr(C, align(16))]
#[derive(Default)]
struct Object([AtomicU64; 2]);

fn addr_of<T>(r: &T) -> usize {
    core::ptr::from_ref(r).expose_provenance()
}

/// An address or a count as a C call's integer argument.
fn word(v: usize) -> i64 {
    i64::from_ne_bytes(v.to_ne_bytes())
}

/// The `int` a C function returned (the low half of the register).
fn c_int(r: i64) -> i32 {
    i32::from_ne_bytes(u32::try_from(r & 0xFFFF_FFFF).unwrap_or(0).to_ne_bytes())
}

/// The `len` units of a closed memory stream's buffer at `buf` (bytes, or `wchar_t`s).
fn memstream_units(buf: usize, len: usize, wide: bool) -> KResult<TryVec<u32>> {
    let mut units: TryVec<u32> = TryVec::with_capacity(len)?;
    if buf == 0 {
        return Ok(units);
    }
    stdio::Glue::with(|g| {
        let bytes = g.bytes(buf, len.saturating_mul(if wide { 4 } else { 1 }));
        if wide {
            for c in bytes.as_chunks::<4>().0.iter() {
                units.push(u32::from_ne_bytes([c.first().copied().unwrap_or(0), c.get(1).copied().unwrap_or(0), c.get(2).copied().unwrap_or(0), c.get(3).copied().unwrap_or(0)]))?;
            }
        } else {
            for &b in bytes.iter() {
                units.push(u32::from(b))?;
            }
        }
        Ok(units)
    })
}

/// More arguments than this from one argument function is an error (`NL_ARGMAX`).
const ARGS_MAX: usize = 4096;

/// Call the argument function `f` with room for `n` types: its result, the types and the
/// object sizes it stored.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn arginfo(f: usize, info: &Info, n: usize) -> KResult<(i32, TryVec<i32>, TryVec<i32>)> {
    let mut types: TryVec<AtomicI32> = TryVec::with_capacity(n.max(1))?;
    let mut sizes: TryVec<AtomicI32> = TryVec::with_capacity(n.max(1))?;
    for _ in 0..n.max(1) {
        types.push(AtomicI32::new(0))?;
        sizes.push(AtomicI32::new(0))?;
    }
    let c = info.to_c();
    let r = c_int(
        // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
        unsafe { ffi::niji_machine_call4(f, word(addr_of(&c)), word(n), word(types.as_slice().as_ptr().expose_provenance()), word(sizes.as_slice().as_ptr().expose_provenance())) });
    let mut t: TryVec<i32> = TryVec::with_capacity(n)?;
    let mut s: TryVec<i32> = TryVec::with_capacity(n)?;
    for (a, b) in types.iter().zip(sizes.iter()).take(n) {
        t.push(a.load(Relaxed))?;
        s.push(b.load(Relaxed))?;
    }
    Ok((r, t, s))
}

/// The registered conversions while a format for output is parsed: an argument function is
/// called with room for one type, then, if it wants more, with room for all of them.
struct Hooks {
    wide: bool,
}

impl pf::Registry for Hooks {
    fn modifier(&self, at: &dyn Fn(usize) -> u32) -> Option<(usize, u16)> {
        reg::modifier(at)
    }

    fn conversion(&mut self, conv: &Conv, _first: usize) -> KResult<Registered> {
        let Some((_, f)) = reg::handler(conv.letter) else { return Ok(Registered::No) };
        if f == 0 {
            return Ok(Registered::Builtin);
        }
        let info = Info::parsed(conv, self.wide);
        let (r, mut types, mut sizes) = arginfo(f, &info, 1)?;
        let Ok(n) = usize::try_from(r) else { return Ok(Registered::Builtin) };
        if n > ARGS_MAX {
            return Err(Errno::EINVAL);
        }
        if n > 1 {
            (_, types, sizes) = arginfo(f, &info, n)?;
        }
        let mut classes: TryVec<Class> = TryVec::with_capacity(n)?;
        for k in 0..n {
            classes.push(reg::class_of(types.get(k).copied().unwrap_or(0), sizes.get(k).copied().unwrap_or(0)))?;
        }
        Ok(Registered::Args(classes))
    }
}

/// Parse `fmt`, read its arguments from `ap`, check the fortified rules, render into `out`.
/// A simple format (`pf::simple`: integers, strings and characters with at most a width)
/// without registered conversions is rendered directly, its arguments read as it goes; the
/// output is that of the general path.
fn format<O: Out<u8>>(fmt: &[u8], flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    format_routed(fmt, flag, ap, pf::Planned::Unknown, None, out)
}

/// [`format_at`] of the caller's own format, for [`format_routed`]: a cold call there, so the
/// simple formats' paths keep their registers and layout (as a plain call, `%s` alone took two
/// more instructions per call). The one-pass loop runs in this frame so the general rows do not
/// pay extra frames between the simple tier's decline and the loop.
#[cold]
#[inline(never)]
fn format_general<O: Out<u8>>(fmt: &[u8], flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    route::<u8, O, true>(fmt, fmt.as_ptr().expose_provenance(), flag, ap, out)
}

/// [`format`] when a stream's plan cache (D-12.21) may already know `fmt`: `kept` is its plan
/// (lent by the cache, not copied) when `route` is [`pf::Planned::Simple`];
/// [`pf::Planned::General`] is a format known not to be simple; otherwise the format is planned here.
///
/// The hot dispatcher, inlined into each caller: a bare `%s` and a kept plan
/// are written here; a format no plan cache holds is planned by the out-of-line
/// [`format_planned`] (a stream's kept plan never needs it), one not simple by
/// [`format_general`]. Keeping `render_simple` out of these paths avoids running its prologue
/// (six saved registers, a 0x138-byte frame) for a bare `%s` and keeps register allocation
/// stable across paths. A kept plan of more than
/// one conversion calls render_simple from here: through an out-of-line wrapper it took 12 more
/// instructions per call (`fprintf_du_line`, `fprintf_ls_line`).
#[inline(always)]
fn format_routed<O: Out<u8>>(fmt: &[u8], flag: i32, ap: usize, route: pf::Planned, kept: Option<&pf::SimpleFormat>, out: &mut O) -> KResult<usize> {
    if let Some(plan) = kept {
        if plan.is_lone()
            && let Some(r) = render_lone(fmt, plan, ap, out) {
                return r;
            }
        return render_plan(fmt, plan, ap, out);
    }
    match route {
        pf::Planned::Simple => {}
        pf::Planned::General => return format_general(fmt, flag, ap, out),
        pf::Planned::Unknown => {
            // A format that is exactly `%s` (the commonest one for a string copy) has nothing to parse or
            // pad: one argument, `(null)` for a null pointer, written as is. Same bytes as the general path.
            if fmt == b"%s" && !reg::active() {
                let addr = usize::try_from(niji_abi::va::VaSource::int(&mut CVa(ap))).unwrap_or(0);
                return conv::with_scope(|scope| {
                    let body: &[u8] = if addr == 0 { b"(null)" } else { conv::printf_text(scope, addr, None) };
                    out.put(body);
                    if body.len() > usize::try_from(i32::MAX).unwrap_or(usize::MAX) {
                        return Err(Errno::EOVERFLOW);
                    }
                    Ok(body.len())
                });
            }
        }
    }
    format_planned(fmt, flag, ap, out)
}

/// The rest of [`format_routed`] for a format no plan cache holds: plan it, then write a plan of
/// one conversion or of two strings piece by piece, any other through render_simple; a format
/// that is not simple, or any while conversions are registered, takes the general path. A short
/// format is planned here as a [`niji::bytes::Bounded`] slice (the plain search loop alone,
/// D-4.75), a longer one by [`plan_long`]; one function, so render_simple has one call site.
#[inline(never)]
fn format_planned<O: Out<u8>>(fmt: &[u8], flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    // The plan is filled in place: returned by value it would be copied.
    let mut plan = pf::SimpleFormat::new();
    if reg::active()
        || !match niji::bytes::Bounded::new(fmt) {
            Some(short) => pf::simple_into(short.get(), &mut plan),
            None => plan_long(fmt, &mut plan),
        }
    {
        return format_general(fmt, flag, ap, out);
    }
    render_planned(fmt, &plan, ap, out)
}

/// [`pf::simple_into_with`] of a format longer than [`niji::bytes::SHORT`] bytes, out of line:
/// checks 0..2-byte literal gaps inline and scans longer runs with the machine `memchr` scanner
/// (`strz::find_in`) while keeping the call out of [`format_planned`]'s short-format loop (D-4.75).
#[inline(never)]
fn plan_long(fmt: &[u8], plan: &mut pf::SimpleFormat) -> bool {
    pf::simple_into_with(fmt, plan, |s| match s {
        [b'%', ..] => Some(0),
        [_, b'%', ..] => Some(1),
        [_, _, b'%', ..] => Some(2),
        _ if s.len() <= niji::bytes::SHORT => s.iter().position(|&v| v == b'%'),
        _ => crate::strz::find_in(s, b'%'),
    })
}

/// The rest of [`format_planned`] once `plan` holds a simple format's plan.
#[inline(always)]
fn render_planned<O: Out<u8>>(fmt: &[u8], plan: &pf::SimpleFormat, ap: usize, out: &mut O) -> KResult<usize> {
    // One conversion and its text (gawk's `"*.*%c"`, `"%lu"`): the pieces written directly, as
    // for a kept plan, without render_simple's loop.
    if plan.is_lone() {
        if let Some(r) = render_lone(fmt, plan, ap, out) {
            return r;
        }
    } else if plan.is_pair()
        && let Some(r) = render_pair_s(fmt, plan, ap, out) {
            return r;
        }
    render_plan(fmt, plan, ap, out)
}

/// A [`pf::SimpleFormat::is_lone`] plan of text around one plain `%s`, one right-justified
/// integer or one plain `%c`: the text before, the converted argument and the text after,
/// written as render_simple would write them; `None` for any other plan.
#[inline(always)]
fn render_lone<O: Out<u8>>(fmt: &[u8], plan: &pf::SimpleFormat, ap: usize, out: &mut O) -> Option<KResult<usize>> {
    match plan.single_conv()? {
        // Text around one right-justified integer (`%02x`, `%d\n`, coreutils printf's `%jd`):
        // its field built whole, coalescing an optional single trailing byte into one write when
        // there is no leading text.
        pf::SingleConv::Int(li) => {
            let mut buf = [0u8; INT_FIELD_PLUS_ONE];
            let (head, tail) = (fmt.get(..li.at).unwrap_or(&[]), fmt.get(li.after..).unwrap_or(&[]));
            let (field, whole) = lone_int_piece(li, niji_abi::va::VaSource::int(&mut CVa(ap)), head, tail, &mut buf);
            if whole {
                out.put(field);
                return Some(Ok(field.len()));
            }
            for piece in [head, field, tail] {
                if !piece.is_empty() {
                    out.put(piece);
                }
            }
            let n = head.len().saturating_add(field.len()).saturating_add(tail.len());
            // The result is an `int` (D-12.5).
            if n > usize::try_from(i32::MAX).unwrap_or(usize::MAX) {
                return Some(Err(Errno::EOVERFLOW));
            }
            Some(Ok(n))
        }
        // Text around one plain `%s` (tar -tv's `" %s"`): the three pieces render_simple would
        // write, without its conversion loop.
        pf::SingleConv::Str(at, after) => {
            let addr = usize::try_from(niji_abi::va::VaSource::int(&mut CVa(ap))).unwrap_or(0);
            Some(conv::with_scope(|scope| {
                let body: &[u8] = if addr == 0 { b"(null)" } else { conv::printf_text(scope, addr, None) };
                let (head, tail) = (fmt.get(..at).unwrap_or(&[]), fmt.get(after..).unwrap_or(&[]));
                for piece in [head, body, tail] {
                    if !piece.is_empty() {
                        out.put(piece);
                    }
                }
                let n = head.len().saturating_add(body.len()).saturating_add(tail.len());
                // The result is an `int` (D-12.5).
                if n > usize::try_from(i32::MAX).unwrap_or(usize::MAX) {
                    return Err(Errno::EOVERFLOW);
                }
                Ok(n)
            }))
        }
        // Text around one plain `%c`: its argument's low byte (gawk builds each float format with
        // `"*.*%c"`).
        pf::SingleConv::Char(at, after) => {
            let one = [u8::try_from(niji_abi::va::VaSource::int(&mut CVa(ap)) & 0xFF).unwrap_or(0)];
            let (head, tail) = (fmt.get(..at).unwrap_or(&[]), fmt.get(after..).unwrap_or(&[]));
            for piece in [head, &one[..], tail] {
                if !piece.is_empty() {
                    out.put(piece);
                }
            }
            let n = head.len().saturating_add(1).saturating_add(tail.len());
            // The result is an `int` (D-12.5).
            if n > usize::try_from(i32::MAX).unwrap_or(usize::MAX) {
                return Some(Err(Errno::EOVERFLOW));
            }
            Some(Ok(n))
        }
    }
}

/// Stack buffer size for [`lone_int_piece`]: one right-justified integer field plus one optional
/// trailing literal byte (such as `\n`).
const INT_FIELD_PLUS_ONE: usize = pf::INT_FIELD + 1;

/// Format a lone integer into `buf` and append a single trailing byte when `head` is empty and
/// `tail.len() <= 1`, returning `(slice, true)` when the entire format fits in one `out.put`.
#[inline(always)]
fn lone_int_piece<'a>(
    li: pf::LoneInt,
    raw: u64,
    head: &[u8],
    tail: &[u8],
    buf: &'a mut [u8; INT_FIELD_PLUS_ONE],
) -> (&'a [u8], bool) {
    let field_len = buf
        .first_chunk_mut::<{ pf::INT_FIELD }>()
        .map_or(0, |b| li.field(raw, b).len());
    let start = pf::INT_FIELD.wrapping_sub(field_len);
    if head.is_empty() && tail.len() <= 1 {
        let end = if let Some(&b) = tail.first() {
            if let Some(slot) = buf.get_mut(pf::INT_FIELD) {
                *slot = b;
            }
            INT_FIELD_PLUS_ONE
        } else {
            pf::INT_FIELD
        };
        return (buf.get(start..end).unwrap_or(&[]), true);
    }
    (buf.get(start..pf::INT_FIELD).unwrap_or(&[]), false)
}

/// A [`pf::SimpleFormat::pair_s`] plan (ls -l's `"%s %*s "`): the text before, the first string, the text between, the
/// second string in its field, the text after, as render_simple writes them, without its conversion loop
/// directly; `None` for any other plan.
#[inline(always)]
fn render_pair_s<O: Out<u8>>(fmt: &[u8], plan: &pf::SimpleFormat, ap: usize, out: &mut O) -> Option<KResult<usize>> {
    const SPACES: [u8; 16] = [b' '; 16];
    let p = plan.pair_s()?;
    conv::with_scope(|scope| {
        let text = |raw: u64| -> &[u8] {
            let addr = usize::try_from(raw).unwrap_or(0);
            if addr == 0 { b"(null)" } else { conv::printf_text(scope, addr, None) }
        };
        let s0 = text(niji_abi::va::VaSource::int(&mut CVa(ap)));
        let star_arg = if p.star { niji_abi::va::VaSource::int(&mut CVa(ap)) } else { 0 };
        let s1 = text(niji_abi::va::VaSource::int(&mut CVa(ap)));
        let (width, left) = p.field(star_arg);
        let fill = width.saturating_sub(s1.len());
        let (head, mid, tail) = (fmt.get(..p.at0)?, fmt.get(p.after0..p.at1)?, fmt.get(p.after1..)?);
        let n = head.len().saturating_add(s0.len()).saturating_add(mid.len()).saturating_add(s1.len().max(width)).saturating_add(tail.len());
        // The result is an `int` (D-12.5).
        let fits_int = n <= usize::try_from(i32::MAX).unwrap_or(usize::MAX);
        // The whole result fits the sink (sprintf into a large enough buffer): the pieces written in
        // place, the same bytes in the same order as the `put`s below, without a call per piece.
        if fits_int
            && let Some(mut rest) = out.room(n) {
                place(&mut rest, head);
                place(&mut rest, s0);
                place(&mut rest, mid);
                if left {
                    place(&mut rest, s1);
                }
                pad(&mut rest, fill);
                if !left {
                    place(&mut rest, s1);
                }
                place(&mut rest, tail);
                return Some(Ok(n));
            }
        let mut put = |piece: &[u8]| {
            if !piece.is_empty() {
                out.put(piece);
            }
        };
        put(head);
        put(s0);
        put(mid);
        // The string first when left-justified; the padding (at most 16 bytes a write) around it.
        if left {
            put(s1);
        }
        let mut rest = fill;
        while rest > 0 {
            let k = rest.min(SPACES.len());
            put(SPACES.get(..k).unwrap_or(&[]));
            rest = rest.saturating_sub(k);
        }
        if !left {
            put(s1);
        }
        put(tail);
        if !fits_int {
            return Some(Err(Errno::EOVERFLOW));
        }
        Some(Ok(n))
    })
}

/// Copy `piece` to the front of `*rest` and keep what follows it (render_pair_s's in-place
/// write; the room was sized to hold every piece, so the split always succeeds). The format's
/// text between conversions and a link count are 0-2 bytes: those are stored directly, one
/// length test each, instead of going through mem::copy's size steps.
#[inline(always)]
fn place(rest: &mut &mut [u8], piece: &[u8]) {
    let Some((d, after)) = core::mem::take(rest).split_at_mut_checked(piece.len()) else { return };
    match (d, piece) {
        ([], []) => {}
        ([d0], [s0]) => *d0 = *s0,
        ([d0, d1], [s0, s1]) => (*d0, *d1) = (*s0, *s1),
        (d, piece) => niji::mem::copy(d, piece),
    }
    *rest = after;
}

/// Fill the first `k` bytes of `*rest` with spaces and keep what follows (render_pair_s's
/// padding; usually 0 or 1 byte for a link count, stored directly).
#[inline(always)]
fn pad(rest: &mut &mut [u8], k: usize) {
    let Some((d, after)) = core::mem::take(rest).split_at_mut_checked(k) else { return };
    match d {
        [] => {}
        [d0] => *d0 = b' ',
        d => niji::mem::fill(d, b' '),
    }
    *rest = after;
}

/// Render the simple format `fmt`, `plan` being what `pf::simple_into` made of it, its
/// arguments read from `ap` as it goes.
#[inline(always)]
fn render_plan<O: Out<u8>>(fmt: &[u8], plan: &pf::SimpleFormat, ap: usize, out: &mut O) -> KResult<usize> {
    let mut va = CVa(ap);
    // Floating conversions need the locale's radix and the rounding mode; a format without
    // one is rendered by the instance with no floating code.
    // A format without a `*` width runs the instance with no width-argument code.
    // Each arm opens its own brand scope so the four `render_simple` specializations stay
    // separate instead of merging into one shared closure.
    let n = match (plan.has_float(), plan.has_star()) {
        (true, true) => conv::with_brand(|brand| pf::render_simple::<true, true, _, _, _>(fmt, plan, &mut va, &mut Env::new(brand), out))?,
        (true, false) => conv::with_brand(|brand| pf::render_simple::<true, false, _, _, _>(fmt, plan, &mut va, &mut Env::new(brand), out))?,
        (false, true) => conv::with_brand(|brand| pf::render_simple::<false, true, _, _, _>(fmt, plan, &mut va, &mut Env::text_only(brand), out))?,
        (false, false) => conv::with_brand(|brand| pf::render_simple::<false, false, _, _, _>(fmt, plan, &mut va, &mut Env::text_only(brand), out))?,
    };
    // The result is an `int` (D-12.5).
    if n > usize::try_from(i32::MAX).unwrap_or(usize::MAX) {
        return Err(Errno::EOVERFLOW);
    }
    Ok(n)
}
/// [`format`] of a copy of the caller's format, which lies at `origin` (the fortified `%n` rule
/// asks where the caller's format is, not the copy). Kept out of line: inlined into
/// [`format_routed`] it perturbs the simple formats' codegen (`%s:%d: %s` +14 instructions
/// per call), and the general path's own cost dwarfs a call.
#[inline(never)]
fn format_at<U: Unit, O: Out<U>>(fmt: &[U], origin: usize, flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    route::<U, O, false>(fmt, origin, flag, ap, out)
}

/// The routing of [`format_at`], inlined into its caller. The one-pass loop (D-12.36) takes
/// every format without registered conversions that names no argument by position, gives no
/// count past INT_MAX and, for a fortified call, has no `%n` (those rules are decided on the
/// whole format, before any output, by the path below). `HERE`: the loop runs in the caller's
/// frame ([`format_general`]), not in [`format_walk`]'s.
#[inline(always)]
fn route<U: Unit, O: Out<U>, const HERE: bool>(fmt: &[U], origin: usize, flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    if !reg::active() {
        match pf::skim(fmt, flag > 0) {
            pf::Skim::InOrder => {
                return if HERE {
                    walk_in_order(fmt, origin, flag, ap, out)
                } else {
                    format_walk(fmt, origin, flag, ap, out)
                };
            }
            pf::Skim::Positional => return format_positional(fmt, origin, flag, ap, out),
            pf::Skim::Whole => {}
        }
    }
    format_whole(fmt, origin, flag, ap, out)
}

/// A format that names its arguments by position (and has no floating conversion, see
/// [`pf::skim`]), through the one-pass loop (D-12.36): the types pre-pass (the format's parse,
/// kept for its arguments' classes and its errors), the arguments read in order of their
/// positions, then the loop with indexed reads. A format whose parse does not fit inline, or
/// that fails with EOVERFLOW, takes the whole-format path.
#[inline(never)]
fn format_positional<U: Unit, O: Out<U>>(fmt: &[U], origin: usize, flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    let mut parsed: Parsed = Parsed::bounded();
    pf::parse_into(fmt, &mut pf::Plain, &mut parsed)?;
    if parsed.more.is_some() || parsed.overflow {
        return format_whole(fmt, origin, flag, ap, out);
    }
    if flag > 0
        && parsed.pieces.iter().any(|p| matches!(p, pf::Piece::Conv(c) if c.letter == u32::from(b'n')))
        && !format_is_read_only(origin)
    {
        crate::process::fortify_fail(b"%n in writable segment detected");
    }
    let mut args: niji::mem::InlineVec<Arg, { pf::INLINE_PIECES }> = niji::mem::InlineVec::new();
    // No registered types without registered conversions.
    niji_legacy::printf_va::read(&parsed.classes, &mut CVa(ap), &mut |_, _| Ok(Arg::Int(0)), &mut args)?;
    let n = conv::with_brand(|brand| pf::walk(fmt, &mut pf::ByIndex(&args), &mut Env::new(brand), out))?;
    // The result is an `int` (D-12.5).
    if n > usize::try_from(i32::MAX).unwrap_or(usize::MAX) {
        return Err(Errno::EOVERFLOW);
    }
    Ok(n)
}

/// [`format_at`] through the one-pass loop (D-12.36), in its own frame.
#[inline(never)]
fn format_walk<U: Unit, O: Out<U>>(fmt: &[U], origin: usize, flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    walk_in_order(fmt, origin, flag, ap, out)
}

/// The one-pass loop over the arguments in order, in the caller's frame.
#[inline(always)]
fn walk_in_order<U: Unit, O: Out<U>>(fmt: &[U], origin: usize, flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    let n = conv::with_brand(|brand| pf::walk(fmt, &mut pf::InOrder(&mut CVa(ap)), &mut LazyEnv::new(origin, flag, brand), out))?;
    // The result is an `int` (D-12.5).
    if n > usize::try_from(i32::MAX).unwrap_or(usize::MAX) {
        return Err(Errno::EOVERFLOW);
    }
    Ok(n)
}

/// [`format_at`] of a format the loop does not take: parsed whole, its arguments read into an
/// array, then rendered.
#[inline(never)]
fn format_whole<U: Unit, O: Out<U>>(fmt: &[U], origin: usize, flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    let mut parsed: Parsed = Parsed::new();
    if reg::active() {
        pf::parse_into(fmt, &mut Hooks { wide: U::WIDE }, &mut parsed)?;
    } else {
        // Without registered conversions the parse stays inline; a format it does not hold
        // takes the long path, which needs no heap memory either.
        parsed.bounded = true;
        pf::parse_into(fmt, &mut pf::Plain, &mut parsed)?;
        if parsed.more.is_some() {
            return format_long(fmt, origin, flag, ap, out);
        }
    }
    format_parsed(fmt, &parsed, origin, flag, ap, out)
}

/// The rest of [`format_at`] once `fmt` is parsed: the fortified `%n` rule, the arguments,
/// the rendering.
#[inline]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn format_parsed<U: Unit, O: Out<U>, const N: usize>(fmt: &[U], parsed: &Parsed<N>, origin: usize, flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    conv::with_brand(|brand| {
        let mut env = Env::new(brand);
        if flag > 0 && parsed.pieces.iter().any(|p| matches!(p, pf::Piece::Conv(c) if c.letter == u32::from(b'n'))) && !format_is_read_only(origin) {
            crate::process::fortify_fail(b"%n in writable segment detected");
        }
        // Registered types are read by their own functions into objects that live until the
        // handlers ran.
        let mut objects: TryVec<TryVec<Object>> = TryVec::new();
        let mut user = |ty: u32, size: usize| -> KResult<Arg> {
            let f = reg::type_function(ty);
            if f == 0 {
                return Ok(Arg::Int(niji_abi::va::VaSource::int(&mut CVa(ap))));
            }
            let n = size.div_ceil(16).max(1);
            let mut mem: TryVec<Object> = TryVec::with_capacity(n)?;
            for _ in 0..n {
                mem.push(Object::default())?;
            }
            let addr = mem.as_slice().as_ptr().expose_provenance();
            let _ =
                // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
                unsafe { ffi::niji_machine_call3(f, word(addr), word(ap), 0) };
            objects.push(mem)?;
            Ok(Arg::User(addr))
        };
        let mut args: niji::mem::InlineVec<Arg, N> = niji::mem::InlineVec::new();
        niji_legacy::printf_va::read(&parsed.classes, &mut CVa(ap), &mut user, &mut args)?;
        let n = pf::render(fmt, parsed, &args, &mut env, out)?;
        // The result is an `int` (D-12.5).
        if n > usize::try_from(i32::MAX).unwrap_or(usize::MAX) {
            return Err(Errno::EOVERFLOW);
        }
        Ok(n)
    })
}

/// The pieces and argument classes inline for a positional format too long for
/// [`format_at`]'s parse (the reference allocates from 16 positional arguments on).
const LONG_PIECES: usize = 48;

/// A format (without registered conversions) whose parse does not fit inline (D-12.32).
/// Without positional arguments it is parsed and rendered a part at a time, each part's
/// arguments read from the caller's `va_list` in turn (it keeps the position), after a first
/// pass that applies the checks [`format_at`] makes before any output (`%n` in a writable
/// format, a count past `INT_MAX`). A positional format needs every argument's type first: it
/// is parsed whole into a larger inline parse.
#[cold]
#[inline(never)]
fn format_long<U: Unit, O: Out<U>>(fmt: &[U], origin: usize, flag: i32, ap: usize, out: &mut O) -> KResult<usize> {
    let (mut positional, mut count, mut overflow) = (false, false, false);
    let mut at = 0usize;
    loop {
        let mut part: Parsed = Parsed::bounded();
        pf::parse_from(fmt, &mut pf::Plain, &mut part, at)?;
        positional |= part.positional;
        overflow |= part.overflow;
        count |= part.pieces.iter().any(|p| matches!(p, pf::Piece::Conv(c) if c.letter == u32::from(b'n')));
        match part.more {
            Some(m) if !positional && m > at => at = m,
            Some(_) => {
                positional = true;
                break;
            }
            None => break,
        }
    }
    if positional {
        let mut parsed: Parsed<LONG_PIECES> = Parsed::with_room();
        pf::parse_into(fmt, &mut pf::Plain, &mut parsed)?;
        return format_parsed(fmt, &parsed, origin, flag, ap, out);
    }
    if flag > 0 && count && !format_is_read_only(origin) {
        crate::process::fortify_fail(b"%n in writable segment detected");
    }
    if overflow {
        return Err(Errno::EOVERFLOW);
    }
    conv::with_brand(|brand| {
        let mut env = Env::new(brand);
        let mut n = 0usize;
        let mut at = 0usize;
        loop {
            let mut part: Parsed = Parsed::bounded();
            pf::parse_from(fmt, &mut pf::Plain, &mut part, at)?;
            let mut args: niji::mem::InlineVec<Arg, 16> = niji::mem::InlineVec::new();
            // No registered types without registered conversions.
            niji_legacy::printf_va::read(&part.classes, &mut CVa(ap), &mut |_, _| Ok(Arg::Int(0)), &mut args)?;
            n = pf::render_from(fmt, &part, &args, &mut env, out, n)?;
            match part.more {
                Some(m) => at = m,
                None => break,
            }
        }
        // The result is an `int` (D-12.5).
        if n > usize::try_from(i32::MAX).unwrap_or(usize::MAX) {
            return Err(Errno::EOVERFLOW);
        }
        Ok(n)
    })
}

// ------------------------------------------------------------------------------ destinations

/// Bytes collected in memory.
struct Collect(TryVec<u8>, Option<Errno>);

impl Out<u8> for Collect {
    fn put(&mut self, s: &[u8]) {
        if self.1.is_none() && self.0.extend_from_slice(s).is_err() {
            self.1 = Some(Errno::ENOMEM);
        }
    }
}

/// The bytes [`Gather`] keeps on the stack before it moves them to the heap.
const GATHER: usize = 256;

/// Bytes collected for a caller that copies them once into its own memory (`asprintf`,
/// `obstack_printf`): the first [`GATHER`] on the stack, so a short result makes no allocation
/// here; past that, all of them in a heap vector.
struct Gather {
    stack: [u8; GATHER],
    len: usize,
    heap: TryVec<u8>,
    error: Option<Errno>,
}

impl Gather {
    fn new() -> Self {
        Gather { stack: [0; GATHER], len: 0, heap: TryVec::new(), error: None }
    }

    /// What was collected.
    fn bytes(&self) -> &[u8] {
        if self.heap.is_empty() { self.stack.get(..self.len).unwrap_or(&[]) } else { &self.heap }
    }

    /// The stack's next `n` bytes, taken, while the output is still there and they fit.
    fn take(&mut self, n: usize) -> Option<&mut [u8]> {
        if !self.heap.is_empty() {
            return None;
        }
        let end = self.len.checked_add(n)?;
        let dst = self.stack.get_mut(self.len..end)?;
        self.len = end;
        Some(dst)
    }
}

impl Out<u8> for Gather {
    fn put(&mut self, s: &[u8]) {
        if self.error.is_some() {
            return;
        }
        if let Some(dst) = self.take(s.len()) {
            dst.copy_from_slice(s);
            return;
        }
        if self.heap.is_empty() && self.heap.extend_from_slice(self.stack.get(..self.len).unwrap_or(&[])).is_err() {
            self.error = Some(Errno::ENOMEM);
            return;
        }
        if self.heap.extend_from_slice(s).is_err() {
            self.error = Some(Errno::ENOMEM);
        }
    }

    fn room(&mut self, n: usize) -> Option<&mut [u8]> {
        if self.error.is_some() {
            return None;
        }
        self.take(n)
    }
}

/// Wide characters collected in memory.
struct CollectWide(TryVec<u32>, Option<Errno>);

impl Out<u32> for CollectWide {
    fn put(&mut self, s: &[u32]) {
        if self.1.is_none() && self.0.extend_from_slice(s).is_err() {
            self.1 = Some(Errno::ENOMEM);
        }
    }
}

/// Bytes staged per call for an unbuffered stream (D-12.20): the output goes to the
/// stream in pieces of this size, the last one at the end of the call, so a short call is one
/// `write(2)` instead of one per conversion. The reference stages 128 bytes the same way (strace:
/// `fprintf(stderr, ...)` writes 128-byte pieces, then the rest).
const STAGE: usize = 128;

/// An unbuffered stream's staging buffer and the bytes in it.
type Stage = ([u8; STAGE], usize);

/// Bytes written to a stream whose lock is held. An unbuffered stream's bytes are staged in
/// `stage` and reach it in [`STAGE`]-byte pieces; other streams buffer by themselves.
struct ToStream<'a> {
    file: &'a [AtomicUsize],
    ext: &'a mut sc::Ext,
    error: Option<Errno>,
    stage: Option<&'a mut Stage>,
    /// The stream's write window, held for the call (D-12.19): a piece that fits is
    /// one bound check and a copy; `_IO_write_ptr` is published before any other write.
    window: sc::Window,
}

impl<'a> ToStream<'a> {
    /// `stage` is given for an unbuffered stream only (no 128-byte fill per call otherwise),
    /// by reference: the struct stays small, so building it moves no buffer.
    fn new(file: &'a [AtomicUsize], ext: &'a mut sc::Ext, stage: Option<&'a mut Stage>) -> ToStream<'a> {
        let window = sc::Window::open(file, ext);
        ToStream { file, ext, error: None, stage, window }
    }

    /// Write what is staged (the end of the call, on an error too: the bytes produced so far
    /// reach the stream as they did unstaged).
    fn finish(&mut self) {
        self.window.publish(self.file);
        if let Some((buf, len)) = self.stage.as_deref() {
            send(self.file, self.ext, &mut self.error, &mut self.window, buf.get(..*len).unwrap_or(&[]));
        }
        self.stage = None;
    }

    /// [`Out::put`] past the held window: the general write (or the unbuffered staging).
    #[cold]
    #[inline(never)]
    fn put_general(&mut self, mut s: &[u8]) {
        let ToStream { file, ext, error, stage, window } = self;
        let Some((buf, len)) = stage.as_deref_mut() else {
            send(file, ext, error, window, s);
            return;
        };
        while !s.is_empty() && error.is_none() {
            let (now, rest) = s.split_at(STAGE.saturating_sub(*len).min(s.len()));
            if let Some(d) = buf.get_mut(*len..len.saturating_add(now.len())) {
                d.copy_from_slice(now);
            }
            *len = len.saturating_add(now.len());
            s = rest;
            if *len == STAGE {
                send(file, ext, error, window, buf);
                *len = 0;
            }
        }
    }
}

/// `s` to the stream, unless an earlier piece failed. The held window is published first and
/// opened again after (closed once a write failed: later pieces are not written).
#[inline(never)]
fn send(file: &[AtomicUsize], ext: &mut sc::Ext, error: &mut Option<Errno>, window: &mut sc::Window, s: &[u8]) {
    if error.is_none() && !s.is_empty() {
        window.publish(file);
        *error = stdio::Glue::with(|g| sc::write(g, file, ext, s)).error;
        *window = if error.is_none() { sc::Window::open(file, ext) } else { sc::Window::closed() };
    }
}

impl Out<u8> for ToStream<'_> {
    // Out of line so `render_simple`, `format_planned`, and `to_stream` do not each duplicate
    // `copy_small` at every `put` site (keeps release `mode tool` within 2 text windows).
    #[inline(never)]
    fn put(&mut self, s: &[u8]) {
        if !stdio::Glue::with(|g| self.window.put(g, s)) {
            self.put_general(s);
        }
    }
}

/// Wide characters written to a wide-oriented stream whose lock is held, through its codec.
struct WideToStream<'a> {
    file: &'a [core::sync::atomic::AtomicUsize],
    ext: &'a mut sc::Ext,
    enc: Encoding,
    error: Option<Errno>,
}

impl Out<u32> for WideToStream<'_> {
    fn put(&mut self, s: &[u32]) {
        for &c in s {
            if self.error.is_none() {
                self.error = stdio::Glue::with(|g| sc::putwc(g, self.file, self.ext, c, self.enc)).err();
            }
        }
    }
}

/// `vfprintf(fp, fmt, ap)` (`fp` 0: `stdout`), with the stream locked for the whole call.
pub fn vfprintf(fp: usize, flag: i32, fmt: KResult<&[u8]>, ap: usize) -> KResult<usize> {
    let fmt = fmt?;
    let fp = if fp == 0 { stdio::stdout() } else { fp };
    if reg::active() {
        // Handlers may run: collect, then write what was produced (on an error too, as a
        // direct write would have).
        let mut out = Collect(TryVec::new(), None);
        let r = format(fmt, flag, ap, &mut out);
        let written = stdio::fwrite(Ok(&out.0), fp, Locking::Locked).error;
        let n = r?;
        return match out.1.or(written) {
            Some(e) => Err(e),
            None => Ok(n),
        };
    }
    stdio::with(fp, Locking::Locked, |_, file, ext| {
        // The stream's plan cache (D-12.21), under its lock; `%s` alone has its own path.
        // A hit lends the kept plan (no copy). Cookie streams bypass the cache so
        // re-entrant `fprintf` inside a write callback cannot alias `&mut KeptPlans`.
        let plans_addr = if fmt == b"%s" || matches!(ext.kind, sc::Kind::Cookie(_)) {
            0
        } else {
            ensure_plans(&mut ext.printf_plans)
        };
        if plans_addr == 0 {
            return to_stream_unplanned(file, ext, fmt, flag, ap);
        }
        tb::with_leaked_at::<KeptPlans, _>(plans_addr, |kp| {
            let (route, kept) = kp.cache.route(fmt);
            if ext.state.policy == niji::stream::Policy::Unbuffered {
                return to_stream_unbuffered(file, ext, fmt, flag, ap, route, kept);
            }
            to_stream(fmt, flag, ap, route, kept, ToStream::new(file, ext, None))
        })
    })?
}

/// [`vfprintf`] into an unbuffered stream, keeping the staging buffer out of buffered frames.
#[cold]
#[inline(never)]
fn to_stream_unbuffered(
    file: &[AtomicUsize], ext: &mut sc::Ext, fmt: &[u8], flag: i32, ap: usize,
    route: pf::Planned, kept: Option<&pf::SimpleFormat>,
) -> KResult<usize> {
    let mut stage = ([0u8; STAGE], 0);
    to_stream(fmt, flag, ap, route, kept, ToStream::new(file, ext, Some(&mut stage)))
}

/// [`vfprintf`] without a stream plan cache (early calls, `%s`, and cookie streams).
#[cold]
#[inline(never)]
fn to_stream_unplanned(
    file: &[AtomicUsize], ext: &mut sc::Ext, fmt: &[u8], flag: i32, ap: usize,
) -> KResult<usize> {
    if ext.state.policy == niji::stream::Policy::Unbuffered {
        return to_stream_unbuffered(file, ext, fmt, flag, ap, pf::Planned::Unknown, None);
    }
    to_stream(fmt, flag, ap, pf::Planned::Unknown, None, ToStream::new(file, ext, None))
}

/// Address of the stream's plan cache (D-12.21), made on its [`PlanSlot::AFTER`]th formatted call
/// (0 before, or when it cannot be allocated). Under the stream's lock.
#[inline]
fn ensure_plans(slot: &mut PlanSlot) -> usize {
    if slot.addr == 0 {
        if slot.calls < PlanSlot::AFTER - 1 {
            slot.calls = slot.calls.saturating_add(1);
            return 0;
        }
        slot.addr = make_plans();
        if slot.addr == 0 {
            slot.calls = 0;
            return 0;
        }
    }
    slot.addr
}

/// A stream's plan cache, and the link that holds it in [`SPARE_PLANS`] while no stream has it.
struct KeptPlans {
    cache: pf::PlanCache,
    next: usize,
}

/// Plan caches given back by closed streams (their slots are freed, D-12.31), linked through
/// `next`, under the slot lock: the next stream to make a cache takes one (a cache keyed on the
/// format's bytes is not state, D-12.21). Never freed.
static SPARE_PLANS: AtomicUsize = AtomicUsize::new(0);

/// A plan cache for a stream: a given-back one, or a new one (0: no memory).
#[cold]
#[inline(never)]
fn make_plans() -> usize {
    let spare = stdio::under_slot_lock(|| {
        let a = SPARE_PLANS.load(Relaxed);
        if a != 0 {
            let next = tb::with_leaked_at::<KeptPlans, _>(a, |kp| kp.next);
            SPARE_PLANS.store(next, Relaxed);
        }
        a
    });
    if spare != 0 {
        return spare;
    }
    niji::mem::TryBox::new(KeptPlans { cache: pf::PlanCache::new(), next: 0 }).ok().map_or(0, |b| core::ptr::from_mut(b.leak()).expose_provenance())
}

/// Keep a closing stream's plan cache (if it made one) for the next stream (D-12.31).
pub(crate) fn give_back_plans(plans: PlanSlot) {
    if plans.addr != 0 {
        stdio::under_slot_lock(|| {
            let head = SPARE_PLANS.load(Relaxed);
            tb::with_leaked_at::<KeptPlans, _>(plans.addr, |kp| kp.next = head);
            SPARE_PLANS.store(plans.addr, Relaxed);
        });
    }
}

/// In a threaded parent's `fork` child: the registry's lock freed (D-22.38). Reached through
/// [`stdio::free_gone_holders`] so that `fork` does not name the registry.
pub(crate) fn free_gone_holders() {
    reg::after_fork_child();
}

/// [`vfprintf`] into `out`, under the stream's lock (`route` and `kept`: [`format_routed`]).
#[inline]
fn to_stream(fmt: &[u8], flag: i32, ap: usize, route: pf::Planned, kept: Option<&pf::SimpleFormat>, mut out: ToStream<'_>) -> KResult<usize> {
    let r = format_routed(fmt, flag, ap, route, kept, &mut out);
    out.finish();
    let n = r?;
    out.error.map_or(Ok(n), Err)
}

/// `vfwprintf(fp, fmt, ap)` (`fp` 0: `stdout`): the stream becomes wide-oriented.
pub fn vfwprintf(fp: usize, flag: i32, fmt: KResult<&[i32]>, ap: usize) -> KResult<usize> {
    let fmt = fmt?;
    let units = conv::wide_units(fmt);
    let fp = if fp == 0 { stdio::stdout() } else { fp };
    let enc = Encoding::of(locale::current());
    if reg::active() {
        // Handlers may run: collect, then write (as `vfprintf`).
        stdio::with(fp, Locking::Locked, |_, file, ext| if sc::wide_oriented(file, ext, enc) { Ok(()) } else { Err(Errno::EINVAL) })??;
        let mut out = CollectWide(TryVec::new(), None);
        let r = format_at(units, fmt.as_ptr().expose_provenance(), flag, ap, &mut out);
        let written = stdio::with(fp, Locking::Locked, |_, file, ext| {
            let mut w = WideToStream { file, ext, enc, error: None };
            w.put(&out.0);
            w.error
        })?;
        let n = r?;
        return match out.1.or(written) {
            Some(e) => Err(e),
            None => Ok(n),
        };
    }
    stdio::with(fp, Locking::Locked, |_, file, ext| {
        // A byte-oriented stream takes no wide output (D-12.14).
        if !sc::wide_oriented(file, ext, enc) {
            return Err(Errno::EINVAL);
        }
        let mut out = WideToStream { file, ext, enc, error: None };
        let n = format_at(units, fmt.as_ptr().expose_provenance(), flag, ap, &mut out)?;
        out.error.map_or(Ok(n), Err)
    })?
}

/// `fmt` with the arguments of the `va_list` at `ap`, into memory (the diagnostic families).
pub fn collect(fmt: &[u8], ap: usize) -> KResult<TryVec<u8>> {
    collect_chk(fmt, 0, ap)
}

/// [`collect`] with the fortified forms' check level `flag` (`syslog`'s checking forms).
pub fn collect_chk(fmt: &[u8], flag: i32, ap: usize) -> KResult<TryVec<u8>> {
    let mut out = Collect(TryVec::new(), None);
    format(fmt, flag, ap, &mut out)?;
    out.1.map_or(Ok(out.0), Err)
}

/// Format a variadic message directly onto a raw file descriptor.
pub fn vdprintf(fd: i32, flag: i32, fmt: KResult<&[u8]>, ap: usize) -> KResult<usize> {
    let fmt = fmt?;
    let mut out = ToFd { fd: Fd::new(fd), buf: [0; TO_FD], len: 0, error: None };
    let n = format(fmt, flag, ap, &mut out)?;
    out.flush();
    match out.error {
        Some(e) => Err(e),
        None => Ok(n),
    }
}

/// `dprintf`'s buffer: output up to this size reaches the descriptor in one `write`.
const TO_FD: usize = 4096;

/// Bytes written to a descriptor through a buffer on the stack (T22): no heap, so `dprintf`
/// still reports when the heap is exhausted. A full buffer is written out and refilled.
struct ToFd {
    fd: Fd,
    buf: [u8; TO_FD],
    len: usize,
    error: Option<Errno>,
}

impl ToFd {
    fn flush(&mut self) {
        let mut done = 0usize;
        while self.error.is_none() && done < self.len {
            match CSys.write(self.fd, self.buf.get(done..self.len).unwrap_or(&[])) {
                Ok(0) => self.error = Some(Errno::EIO),
                Ok(k) => done = done.saturating_add(k),
                Err(e) => self.error = Some(e),
            }
        }
        self.len = 0;
    }
}

impl Out<u8> for ToFd {
    fn put(&mut self, mut s: &[u8]) {
        while self.error.is_none() && !s.is_empty() {
            if self.len == TO_FD {
                self.flush();
                continue;
            }
            let n = s.len().min(TO_FD.saturating_sub(self.len));
            let end = self.len.saturating_add(n);
            if let (Some(d), Some(src)) = (self.buf.get_mut(self.len..end), s.get(..n)) {
                niji::mem::copy(d, src);
            }
            self.len = end;
            s = s.get(n..).unwrap_or(&[]);
        }
    }
}

/// Bytes into a caller's buffer of `max` bytes (`usize::MAX`: unbounded), keeping room for the
/// terminator, aborting when a byte would be written beyond the fortified size `slen` (C0.5: a
/// bound larger than the object alone does not abort, D-C0.5).
pub(crate) struct ToBuffer<'id> {
    addr: usize,
    max: usize,
    slen: usize,
    /// Precomputed fast-path bound (`0` when `addr == 0 || max == 0`, else `(max - 1).min(slen)`):
    /// `pos <= limit` holds on every write that returns, so a piece fits iff `n <= limit - pos`.
    limit: usize,
    pos: usize,
    _brand: conv::Brand<'id>,
}

impl<'id> ToBuffer<'id> {
    #[inline(always)]
    fn new(addr: usize, max: usize, slen: usize, brand: conv::Brand<'id>) -> ToBuffer<'id> {
        let limit = if addr == 0 || max == 0 { 0 } else { max.wrapping_sub(1).min(slen) };
        ToBuffer { addr, max, slen, limit, pos: 0, _brand: brand }
    }
}

impl Out<u8> for ToBuffer<'_> {
    #[inline]
    fn put(&mut self, s: &[u8]) {
        // Short in-bounds pieces copy directly without the large-copy fallback or slice-length
        // checks; longer or truncating writes go through `put_rest`.
        let n = s.len();
        if n <= niji::mem::SMALL && n <= self.limit.wrapping_sub(self.pos) {
            let at = self.addr.wrapping_add(self.pos);
            self.pos = self.pos.wrapping_add(n);
            conv::with_out_bytes(at, n, |dst| {
                let _ = niji::mem::copy_small(dst, s);
            });
            return;
        }
        self.put_rest(s);
    }

    #[inline(always)]
    fn put_one(&mut self, s: &[u8]) {
        if let Some(&b) = s.first() {
            if self.pos < self.limit {
                let at = self.addr.wrapping_add(self.pos);
                self.pos = self.pos.wrapping_add(1);
                conv::with_out_bytes(at, 1, |dst| {
                    if let Some(out_byte) = dst.first_mut() {
                        *out_byte = b;
                    }
                });
            } else {
                self.put_rest(s);
            }
        }
    }

    /// The same test as [`Out::put`]'s common case, for all `n` bytes at once: `None` when they
    /// would reach the terminator's byte or pass the fortified size (the caller's `put`s then
    /// take the piece-by-piece path and its checks).
    #[inline]
    fn room(&mut self, n: usize) -> Option<&mut [u8]> {
        if n <= self.limit.wrapping_sub(self.pos) {
            let at = self.addr.wrapping_add(self.pos);
            self.pos = self.pos.wrapping_add(n);
            return Some(conv::out_bytes_for_buf(self, at, n));
        }
        None
    }
}

impl ToBuffer<'_> {
    /// [`Out::put`] when the piece may not fit: what fits before the terminator, and the
    /// fortified check on it.
    #[inline(never)]
    #[cold]
    fn put_rest(&mut self, s: &[u8]) {
        if self.addr == 0 {
            return;
        }
        let room = self.max.saturating_sub(1).saturating_sub(self.pos);
        let n = room.min(s.len());
        if n > 0 && self.pos.saturating_add(n) > self.slen {
            crate::ret::chk_fail();
        }
        if n > 0 {
            conv::with_out_bytes(self.addr.wrapping_add(self.pos), n, |dst| niji::mem::copy(dst, s.get(..n).unwrap_or(&[])));
            self.pos = self.pos.saturating_add(n);
        }
    }
}

/// Decimal digit pairs `00`..`99` for [`format_bare_int_raw`].
const BARE_DIGIT_PAIRS: &[u8; 200] = b"\
    0001020304050607080910111213141516171819\
    2021222324252627282930313233343536373839\
    4041424344454647484950515253545556575859\
    6061626364656667686970717273747576777879\
    8081828384858687888990919293949596979899";

/// Write `body` plus a NUL terminator into `s` when `maxlen`/`slen` truncate or trigger fortify.
#[cold]
#[inline(never)]
fn write_terminated_rest(s: usize, maxlen: usize, slen: usize, body: &[u8]) {
    if maxlen == 0 {
        return;
    }
    let k = maxlen.wrapping_sub(1).min(body.len());
    if k >= slen {
        crate::ret::chk_fail();
    }
    conv::with_out_bytes(s, k.wrapping_add(1), |dst| {
        if let Some((nul, head)) = dst.split_last_mut() {
            if let Some(src) = body.get(..k)
                && head.len() == k
            {
                niji::mem::copy(head, src);
            }
            *nul = 0;
        }
    });
}

/// Write `body` and trailing NUL in one `with_out_bytes` copy when it fits before `maxlen` and `slen`.
#[inline(always)]
fn write_terminated(s: usize, maxlen: usize, slen: usize, body: &[u8]) {
    let len = body.len();
    let fits_nul = len < maxlen && len < slen;
    if fits_nul {
        conv::with_out_bytes(s, len.wrapping_add(1), |dst| {
            if let Some((nul, head)) = dst.split_last_mut() {
                if niji::mem::copy_small(head, body).is_none() && head.len() == len {
                    head.copy_from_slice(body);
                }
                *nul = 0;
            }
        });
    } else {
        write_terminated_rest(s, maxlen, slen, body);
    }
}

/// Bare `%s` formatting for [`vsnprintf`]: copies the string and trailing NUL in one pass.
#[inline(always)]
fn vsnprintf_s(s: usize, maxlen: usize, slen: usize, ap: usize) -> KResult<usize> {
    let addr = usize::try_from(niji_abi::va::VaSource::int(&mut CVa(ap))).unwrap_or(0);
    conv::with_scope(|scope| {
        let body: &[u8] = if addr == 0 { b"(null)" } else { conv::printf_text(scope, addr, None) };
        write_terminated(s, maxlen, slen, body);
        if body.len() > usize::try_from(i32::MAX).unwrap_or(usize::MAX) {
            return Err(Errno::EOVERFLOW);
        }
        Ok(body.len())
    })
}

/// Format a bare plain integer conversion (`%d`/`%i`/`%u`/`%x`/`%X`, optional `l`) into `buf[..23]`
/// with `buf[23] == 0`, returning the start offset of the digits (or `None` for any other format).
#[inline(always)]
fn format_bare_int_raw(raw: u64, fmt: &[u8], buf: &mut [u8; 24]) -> Option<usize> {
    let (letter, wide) = match fmt {
        [b'%', l @ (b'd' | b'i' | b'u' | b'x' | b'X')] => (*l, false),
        [b'%', b'l', l @ (b'd' | b'i' | b'u' | b'x' | b'X')] => (*l, true),
        _ => return None,
    };
    let mut i = 23usize;
    if let Some(nul) = buf.get_mut(i) {
        *nul = 0;
    }
    let mut put = |b: u8| {
        i = i.wrapping_sub(1);
        if let Some(d) = buf.get_mut(i) {
            *d = b;
        }
    };
    if matches!(letter, b'x' | b'X') {
        let digits: &[u8; 16] = if letter == b'x' { b"0123456789abcdef" } else { b"0123456789ABCDEF" };
        let mut v = if wide { raw } else { raw & 0xFFFF_FFFF };
        loop {
            put(digits.get(usize::try_from(v & 0xF).unwrap_or(0)).copied().unwrap_or(b'0'));
            v >>= 4;
            if v == 0 {
                break;
            }
        }
        return Some(i);
    }
    let (mut v, neg) = if letter == b'u' {
        (if wide { raw } else { raw & 0xFFFF_FFFF }, false)
    } else if wide {
        let sv = i64::from_ne_bytes(raw.to_ne_bytes());
        (sv.unsigned_abs(), sv < 0)
    } else {
        let sv = i32::from_ne_bytes(u32::try_from(raw & 0xFFFF_FFFF).unwrap_or(0).to_ne_bytes());
        (u64::from(sv.unsigned_abs()), sv < 0)
    };
    while v >= 100 {
        let r = usize::try_from(v % 100).unwrap_or(0).wrapping_mul(2);
        v /= 100;
        put(BARE_DIGIT_PAIRS.get(r.wrapping_add(1)).copied().unwrap_or(b'0'));
        put(BARE_DIGIT_PAIRS.get(r).copied().unwrap_or(b'0'));
    }
    if v >= 10 {
        let r = usize::try_from(v).unwrap_or(0).wrapping_mul(2);
        put(BARE_DIGIT_PAIRS.get(r.wrapping_add(1)).copied().unwrap_or(b'0'));
        put(BARE_DIGIT_PAIRS.get(r).copied().unwrap_or(b'0'));
    } else {
        put(b'0'.wrapping_add(u8::try_from(v).unwrap_or(0)));
    }
    if neg {
        put(b'-');
    }
    Some(i)
}

/// Bare plain integer formatting for [`vsnprintf`] (`%d`, `%ld`, `%u`, `%lu`, `%x`, `%lx`, etc.)
/// without `format_planned`'s frame or a separate terminator write.
#[inline(never)]
fn vsnprintf_bare_int(s: usize, maxlen: usize, slen: usize, fmt: &[u8], ap: usize) -> Option<KResult<usize>> {
    match fmt {
        [b'%', b'd' | b'i' | b'u' | b'x' | b'X'] | [b'%', b'l', b'd' | b'i' | b'u' | b'x' | b'X'] => {}
        _ => return None,
    }
    let raw = niji_abi::va::VaSource::int(&mut CVa(ap));
    let mut buf = [0u8; 24];
    let start = format_bare_int_raw(raw, fmt, &mut buf)?;
    let len = 23usize.wrapping_sub(start);
    if len < maxlen && len < slen {
        let with_nul = buf.get(start..24).unwrap_or(&[]);
        conv::with_out_bytes(s, len.wrapping_add(1), |dst| {
            let _ = niji::mem::copy_small(dst, with_nul);
        });
    } else {
        write_terminated_rest(s, maxlen, slen, buf.get(start..23).unwrap_or(&[]));
    }
    Some(Ok(len))
}

/// `vsnprintf(s, maxlen, fmt, ap)` and `vsprintf` (`maxlen` `usize::MAX`); `slen` is the
/// fortified destination size (`usize::MAX`: none). The full length is returned.
///
/// Inlined into each C entry: with [`format_routed`]'s bare `%s` path in it,
/// the compiler kept this function out of line, and its call, six saved registers and argument
/// moves cost every `snprintf` row 26 to 32 instructions per call.
#[inline(always)]
pub fn vsnprintf(s: usize, maxlen: usize, flag: i32, slen: usize, fmt: KResult<&[u8]>, ap: usize) -> KResult<usize> {
    let fmt = fmt?;
    if fmt.first() == Some(&b'%') && fmt.len() <= 3 && !reg::active() {
        if fmt == b"%s" {
            return vsnprintf_s(s, maxlen, slen, ap);
        }
        if let Some(r) = vsnprintf_bare_int(s, maxlen, slen, fmt, ap) {
            return r;
        }
    }
    let (r, pos) = conv::with_brand(|brand| {
        let mut out = ToBuffer::new(s, maxlen, slen, brand);
        // The dispatcher itself, not [`format`]: `b"%s"` was already handled above, so `Simple`
        // skips re-checking it and goes straight to `format_planned`.
        let r = format_routed(fmt, flag, ap, pf::Planned::Simple, None, &mut out);
        (r, out.pos)
    });
    // The output so far is terminated, on an error too.
    if maxlen > 0 {
        if pos >= slen {
            crate::ret::chk_fail();
        }
        // One indexed store, not a fill of a length the compiler cannot see.
        conv::with_out_bytes(s.wrapping_add(pos), 1, |b| {
            if let Some(nul) = b.first_mut() {
                *nul = 0;
            }
        });
    }
    r
}

/// Wide characters into a caller's buffer of `max` units (`vswprintf`): `-1` (`E2BIG`, as
/// observed of the reference at every size; D-12.33) when the result does not fit, as the
/// contract requires.
struct ToWideBuffer {
    addr: usize,
    max: usize,
    slen: usize,
    pos: usize,
    truncated: bool,
}

impl Out<u32> for ToWideBuffer {
    /// The units that fit before the terminator's place, copied at once; a unit at or past the
    /// object's size (`slen`, fortified calls) fails the call.
    fn put(&mut self, s: &[u32]) {
        let room = self.max.saturating_sub(1).saturating_sub(self.pos);
        let k = s.len().min(room);
        if k > 0 {
            if self.pos.saturating_add(k) > self.slen {
                crate::ret::chk_fail();
            }
            conv::with_out_bytes(self.addr.wrapping_add(self.pos.saturating_mul(4)), k.saturating_mul(4), |dst| {
                for (d, &c) in dst.as_chunks_mut::<4>().0.iter_mut().zip(s) {
                    d.copy_from_slice(&c.to_ne_bytes());
                }
            });
            self.pos = self.pos.saturating_add(k);
        }
        if k < s.len() {
            self.truncated = true;
        }
    }
}

/// Format a variadic wide-character message into a bounded buffer.
pub fn vswprintf(s: usize, maxlen: usize, flag: i32, slen: usize, fmt: KResult<&[i32]>, ap: usize) -> KResult<usize> {
    let fmt = fmt?;
    let units = conv::wide_units(fmt);
    let mut out = ToWideBuffer { addr: s, max: maxlen, slen, pos: 0, truncated: false };
    let r = format_at(units, fmt.as_ptr().expose_provenance(), flag, ap, &mut out);
    if maxlen > 0 {
        if out.pos >= slen {
            crate::ret::chk_fail();
        }
        conv::with_out_bytes(s.wrapping_add(out.pos.saturating_mul(4)), 4, |b| {
            if let Ok(nul) = <&mut [u8; 4]>::try_from(b) {
                *nul = [0; 4];
            }
        });
    }
    let n = r?;
    if out.truncated {
        return Err(Errno::E2BIG);
    }
    Ok(n)
}

/// `vasprintf(&s, fmt, ap)`: a fresh `malloc` buffer; `*strp` is set only on success.
pub fn vasprintf(strp: KResult<usize>, flag: i32, fmt: KResult<&[u8]>, ap: usize) -> KResult<usize> {
    let (strp, fmt) = (strp?, fmt?);
    let mut out = Gather::new();
    let n = format(fmt, flag, ap, &mut out)?;
    if let Some(e) = out.error {
        return Err(e);
    }
    let bytes = out.bytes();
    let len = bytes.len();
    let buf = caller_alloc::malloc(len.saturating_add(1)).expose_provenance();
    if buf == 0 {
        return Err(Errno::ENOMEM);
    }
    conv::with_out_bytes(buf, len.saturating_add(1), |dst| {
        if let Some((last, body)) = dst.split_last_mut() {
            body.copy_from_slice(bytes);
            *last = 0;
        }
    });
    crate::tb::with_c_word(strp, |w| w.store(buf, core::sync::atomic::Ordering::Relaxed));
    Ok(n)
}

/// `obstack_vprintf(obs, fmt, ap)`: the result grows the obstack's current object (not
/// terminated, as the reference library leaves it).
pub fn obstack_vprintf(al: Alloc<'_>, obs: Option<&mut niji_abi::layout::struct_obstack>, flag: i32, fmt: KResult<&[u8]>, ap: usize) -> KResult<usize> {
    let (o, fmt) = (obs.ok_or(Errno::EINVAL)?, fmt?);
    let mut out = Gather::new();
    let n = format(fmt, flag, ap, &mut out)?;
    if let Some(e) = out.error {
        return Err(e);
    }
    let bytes = out.bytes();
    let len = bytes.len();
    if o.chunk_limit.saturating_sub(o.next_free) < len {
        crate::heap::obstack_grow_room(al, o, len);
    }
    conv::with_out_bytes(o.next_free, len, |dst| dst.copy_from_slice(bytes));
    o.next_free = o.next_free.saturating_add(len);
    Ok(n)
}

// ------------------------------------------------------------------------------ §12.11

/// The registered conversions while `parse_printf_format` parses: an argument function is
/// called with room for one type, then, if it wants more and the caller's array has room
/// from its position, with that room; the types go to the caller's array.
struct Survey<'a> {
    out: &'a mut [u32],
    /// Where the conversions whose types an argument function gave start in the format.
    handled: TryVec<usize>,
}

impl pf::Registry for Survey<'_> {
    fn modifier(&self, at: &dyn Fn(usize) -> u32) -> Option<(usize, u16)> {
        reg::modifier(at)
    }

    fn conversion(&mut self, conv: &Conv, first: usize) -> KResult<Registered> {
        let Some((_, f)) = reg::handler(conv.letter) else { return Ok(Registered::No) };
        if f == 0 {
            return Ok(Registered::Builtin);
        }
        let info = Info::parsed(conv, false);
        let (r, types, _) = arginfo(f, &info, 1)?;
        let Ok(n) = usize::try_from(r) else { return Ok(Registered::Builtin) };
        if n > ARGS_MAX {
            return Err(Errno::EINVAL);
        }
        let room = self.out.len().saturating_sub(first);
        let types = if n > 1 && room > 0 { arginfo(f, &info, room)?.1 } else { types };
        for (slot, t) in self.out.iter_mut().skip(first).zip(types.iter().take(n)) {
            *slot = u32::from_ne_bytes(t.to_ne_bytes());
        }
        self.handled.push(conv.span.0)?;
        let mut classes: TryVec<Class> = TryVec::with_capacity(n)?;
        for _ in 0..n {
            classes.push(Class::Int)?;
        }
        Ok(Registered::Args(classes))
    }
}

/// `parse_printf_format(fmt, n, argtypes)`: the number of arguments `fmt` takes (the highest
/// position for a positional format); the type of each argument up to `n` is stored, the
/// others are left.
pub fn parse_format(fmt: KResult<&[u8]>, types: KResult<&mut [u32]>) -> KResult<usize> {
    let (fmt, out) = (fmt?, types?);
    let mut survey = Survey { out, handled: TryVec::new() };
    let parsed = pf::parse(fmt, &mut survey)?;
    let Survey { out, handled } = survey;
    let mut set = |i: usize, t: i32| {
        if let Some(slot) = out.get_mut(i) {
            *slot = u32::from_ne_bytes(t.to_ne_bytes());
        }
    };
    for piece in parsed.pieces.iter() {
        if let pf::Piece::Conv(c) = piece {
            for count in [c.width, c.prec] {
                if let pf::Count::Arg(a) = count {
                    set(a, reg::PA_INT);
                }
            }
            if c.nargs == 1 && !handled.contains(&c.span.0)
                && let Some(t) = reg::builtin_type(c) {
                    set(c.arg, t);
                }
        }
    }
    Ok(parsed.classes.len())
}

/// Which ready-made formatter.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Formatter {
    /// `printf_size`.
    Size,
    /// `__printf_fp`.
    Fp,
}

/// `printf_size(fp, info, args)` and `__printf_fp(fp, info, args)`: the value `args[0]` points
/// at (a `long double` with `is_long_double`) formatted as `info` says, written to `fp` (as
/// wide characters with `info.wide`); the units written.
pub fn formatter(fp: usize, info: Option<&struct_printf_info>, args: usize, which: Formatter) -> KResult<usize> {
    let info = Info::from_c(info.ok_or(Errno::EINVAL)?);
    let ld = info.has(reg::LONG_DOUBLE);
    let kind = if ld { Format::F80 } else { Format::F64 };
    let x = Float::unpack(conv::printf_float_arg(args, ld), kind);
    conv::with_brand(|brand| {
        let env = Env::new(brand);
        if info.has(reg::WIDE) {
            let units: TryVec<u32> = match which {
                Formatter::Size => reg::printf_size(&env, &info, x, kind)?,
                Formatter::Fp => reg::printf_fp(&env, &info, x, kind)?,
            };
            for &u in units.iter() {
                stdio::putwc(fp, Locking::Locked, u)?;
            }
            Ok(units.len())
        } else {
            let bytes: TryVec<u8> = match which {
                Formatter::Size => reg::printf_size(&env, &info, x, kind)?,
                Formatter::Fp => reg::printf_fp(&env, &info, x, kind)?,
            };
            stdio::fwrite(Ok(&bytes), fp, Locking::Locked).error.map_or(Ok(bytes.len()), Err)
        }
    })
}

/// `printf_size_info(info, n, argtypes)`: one argument, a `double` (`long double` with
/// `is_long_double`), stored when there is room.
pub fn size_info(info: Option<&struct_printf_info>, n: usize, argtypes: Option<&mut i32>) -> KResult<i64> {
    let info = Info::from_c(info.ok_or(Errno::EINVAL)?);
    if n > 0
        && let Some(t) = argtypes {
            *t = reg::printf_size_type(&info);
        }
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// s12_6_c_2: `%wf<N>n` stores into `int_fast<N>_t` (1 byte for 8, 8 bytes for 16/32/64 on
    /// LP64) while `%w<N>n` stores into `int<N>_t` (N/8 bytes).
    #[test]
    fn count_size_c23_fast_and_exact_widths() {
        assert_eq!(count_size(Len::Fast(8)), 1);
        assert_eq!(count_size(Len::Fast(16)), 8);
        assert_eq!(count_size(Len::Fast(32)), 8);
        assert_eq!(count_size(Len::Fast(64)), 8);
        assert_eq!(count_size(Len::Bits(8)), 1);
        assert_eq!(count_size(Len::Bits(16)), 2);
        assert_eq!(count_size(Len::Bits(32)), 4);
        assert_eq!(count_size(Len::Bits(64)), 8);
    }

    /// s0_6_c0_5_0: fortified `%n` rejects a writable stack format and accepts a read-only
    /// `.rodata` format, clearing the pending check once verified.
    #[test]
    fn count_origin_allowed_rejects_writable_and_accepts_rodata() {
        static RODATA: &[u8] = b"ab%wf32n\0";
        let mut writable = [0u8; 9];
        writable.copy_from_slice(b"ab%wf32n\0");
        let mut w = Some(core::hint::black_box(writable.as_mut_ptr()).expose_provenance());
        assert!(!count_origin_allowed(&mut w));
        assert!(w.is_some());

        let mut ro = Some(RODATA.as_ptr().expose_provenance());
        assert!(count_origin_allowed(&mut ro));
        assert!(ro.is_none());

        let mut unchecked = None;
        assert!(count_origin_allowed(&mut unchecked));
    }

    /// s0_6_c0_5_0: `dso_read_only` matches non-writable `PT_LOAD` segments shifted by the
    /// object's load bias and rejects writable segments and out-of-range addresses.
    #[test]
    fn dso_read_only_checks_biased_non_writable_load_segments() {
        let phdrs: [u64; 14] = [
            // PT_LOAD PF_R at vaddr 0x1000, memsz 0x1000
            1 | (4 << 32), 0, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000,
            // PT_LOAD PF_R | PF_W at vaddr 0x3000, memsz 0x1000
            1 | (6 << 32), 0, 0x3000, 0x3000, 0x1000, 0x1000, 0x1000,
        ];
        let bias: usize = 0x7f00_0000_0000;
        let info = niji_abi::layout::struct_dl_phdr_info {
            dlpi_addr: u64::try_from(bias).unwrap_or(0),
            dlpi_name: 0,
            dlpi_phdr: phdrs.as_ptr().expose_provenance(),
            dlpi_phnum: 2,
            dlpi_adds: 1,
            dlpi_subs: 0,
            dlpi_tls_modid: 0,
            dlpi_tls_data: 0,
        };
        assert_eq!(dso_read_only(&info, size_of_val(&info), bias.wrapping_add(0x1010)), 1);
        assert_eq!(dso_read_only(&info, size_of_val(&info), bias.wrapping_add(0x1fff)), 1);
        assert_eq!(dso_read_only(&info, size_of_val(&info), bias.wrapping_add(0x2000)), 0);
        assert_eq!(dso_read_only(&info, size_of_val(&info), bias.wrapping_add(0x3010)), 0);
        assert_eq!(dso_read_only(&info, size_of_val(&info), 0x1010), 0);
    }

    /// s12_6_c_1: `ToBuffer`'s precomputed limit, `write_terminated`, `format_bare_int_raw`, and
    /// `lone_int_piece` preserve exact output, truncation, and NUL-termination semantics.
    #[test]
    fn to_buffer_limit_and_bare_format_helpers() {
        fn fmt_int<'a>(raw: u64, fmt: &[u8], b: &'a mut [u8; 24]) -> &'a [u8] {
            let start = format_bare_int_raw(raw, fmt, b).unwrap_or(23);
            b.get(start..23).unwrap_or(&[])
        }
        let mut raw_buf = [0u8; 24];
        assert_eq!(fmt_int(0, b"%d", &mut raw_buf), b"0");
        assert_eq!(fmt_int(u64::from_ne_bytes((-1i64).to_ne_bytes()), b"%d", &mut raw_buf), b"-1");
        assert_eq!(fmt_int(u64::from(u32::from_ne_bytes(i32::MIN.to_ne_bytes())), b"%d", &mut raw_buf), b"-2147483648");
        assert_eq!(fmt_int(u64::from_ne_bytes(i64::MIN.to_ne_bytes()), b"%ld", &mut raw_buf), b"-9223372036854775808");
        assert_eq!(fmt_int(1_234_567_890_123, b"%ld", &mut raw_buf), b"1234567890123");
        assert_eq!(fmt_int(0xdead_beef, b"%x", &mut raw_buf), b"deadbeef");
        assert_eq!(fmt_int(0xdead_beef, b"%X", &mut raw_buf), b"DEADBEEF");
        assert_eq!(fmt_int(0x1_0000_0007, b"%u", &mut raw_buf), b"7");
        assert_eq!(fmt_int(0x1_0000_0007, b"%lu", &mut raw_buf), b"4294967303");
        assert_eq!(format_bare_int_raw(1, b"%5d", &mut raw_buf), None);

        // `write_terminated`: exact-length fit vs exact-maxlen truncation (`len == maxlen`).
        let mut dst = [b'Z'; 8];
        let dst_addr = dst.as_mut_ptr().expose_provenance();
        write_terminated(dst_addr, 4, usize::MAX, b"abcd");
        assert_eq!(dst.get(..4), Some(&b"abc\0"[..]), "exact maxlen must truncate and NUL-terminate");
        assert_eq!(dst.get(4), Some(&b'Z'), "exact maxlen must not write past maxlen");

        let mut dst0 = [b'Q'; 4];
        write_terminated(dst0.as_mut_ptr().expose_provenance(), 0, 0, b"abcd");
        assert_eq!(dst0, [b'Q'; 4], "maxlen 0 writes nothing");

        // `ToBuffer` precomputed limit keeps room for the NUL terminator.
        let mut tb_dst = [b'X'; 8];
        let tb_addr = tb_dst.as_mut_ptr().expose_provenance();
        let pos = conv::with_brand(|brand| {
            let mut out = ToBuffer::new(tb_addr, 4, usize::MAX, brand);
            out.put(b"ab");
            out.put(b"cd");
            out.pos
        });
        assert_eq!(pos, 3, "to_buffer truncates at maxlen - 1");
        assert_eq!(tb_dst.get(..4), Some(&b"abcX"[..]), "to_buffer truncates without overwriting terminator slot");

        let null_pos = conv::with_brand(|brand| {
            let mut out = ToBuffer::new(0, 10, usize::MAX, brand);
            out.put(b"hello");
            out.put(b"world");
            assert!(out.room(4).is_none(), "null buffer must never yield a writable room slice");
            out.pos
        });
        assert_eq!(null_pos, 0, "null buffer must keep pos == 0 across writes");

        // `lone_int_piece` coalesces an optional single trailing byte only when `head` is empty
        // and `tail.len() <= 1`.
        let mut lbuf = [0u8; INT_FIELD_PLUS_ONE];
        let li_nl = pf::simple(b"%d\n").and_then(|p| p.lone_int());
        assert!(li_nl.is_some());
        if let Some(li) = li_nl {
            assert_eq!(lone_int_piece(li, 42, b"", b"\n", &mut lbuf), (&b"42\n"[..], true));
            assert_eq!(lone_int_piece(li, u64::from_ne_bytes((-7i64).to_ne_bytes()), b"", b"", &mut lbuf), (&b"-7"[..], true));
            assert_eq!(lone_int_piece(li, 5, b"x=", b"", &mut lbuf), (&b"5"[..], false), "non-empty head must not coalesce");
            assert_eq!(lone_int_piece(li, 5, b"", b"\r\n", &mut lbuf), (&b"5"[..], false), "multi-byte tail must not coalesce");
        }
    }

    /// s12_6_c_1: `plan_long` agrees with `pf::simple_into` on formats longer than `SHORT`
    /// across leading conversions, long literal tails, multiple conversions, and non-simple specs.
    #[test]
    fn plan_long_matches_simple_on_long_formats() {
        let mut long_tail = alloc::vec::Vec::from(&b"%d"[..]);
        long_tail.resize(260, b'a');
        let mut late_conv = alloc::vec::Vec::new();
        late_conv.resize(128, b'x');
        late_conv.extend_from_slice(b"%08x done");
        let fmts: [&[u8]; 8] = [
            &long_tail,
            &late_conv,
            b"request %d served, all good",
            b"%s %2lu %-8s %-8s %8lld %s %s",
            b"x%s: %d: %s 0123456789abcdef",
            b"xy%d: %s 0123456789abcdef",
            b"xyz%d 0123456789abcdef",
            b"long format with unsupported precision %.2d tail",
        ];
        for fmt in fmts {
            let mut want = pf::SimpleFormat::new();
            let mut got = pf::SimpleFormat::new();
            let ok_want = pf::simple_into(fmt, &mut want);
            let ok_got = plan_long(fmt, &mut got);
            assert_eq!(ok_got, ok_want, "plan_long acceptance mismatch");
            if ok_want {
                assert_eq!(alloc::format!("{got:?}"), alloc::format!("{want:?}"), "plan_long plan mismatch");
            }
        }
    }

    /// s12_6_c_1: `ToBuffer::put_one` and `ToBuffer::put` above `SMALL` preserve exact writes,
    /// exact-fit boundaries, truncation, zero-size buffers, and null buffers.
    #[test]
    fn to_buffer_put_one_and_large_writes() {
        let mut dst = [b'Z'; 8];
        let addr = dst.as_mut_ptr().expose_provenance();
        let pos = conv::with_brand(|brand| {
            let mut out = ToBuffer::new(addr, 4, usize::MAX, brand);
            out.put_one(b":");
            out.put_one(b"a");
            out.put_one(b"b");
            out.put_one(b"c");
            out.pos
        });
        assert_eq!(pos, 3, "put_one must stop at maxlen - 1");
        assert_eq!(dst.get(..4), Some(&b":abZ"[..]), "put_one must write exact bytes without overwriting NUL slot");

        // Zero-size and null buffers write nothing.
        let mut zero_dst = [b'Q'; 4];
        let zero_pos = conv::with_brand(|brand| {
            let mut out = ToBuffer::new(zero_dst.as_mut_ptr().expose_provenance(), 0, 0, brand);
            out.put_one(b"x");
            out.put(b"0123456789012345678901234567890123456789");
            out.pos
        });
        assert_eq!(zero_pos, 0);
        assert_eq!(zero_dst, [b'Q'; 4]);

        let null_pos = conv::with_brand(|brand| {
            let mut out = ToBuffer::new(0, 64, usize::MAX, brand);
            out.put_one(b"x");
            out.put(b"0123456789012345678901234567890123456789");
            out.pos
        });
        assert_eq!(null_pos, 0);

        // Large write (> SMALL = 32 bytes): full fit and truncation.
        let payload = b"0123456789abcdefghijklmnopqrstuvwxyzABCD";
        let mut big = [b'!'; 48];
        let big_pos = conv::with_brand(|brand| {
            let mut out = ToBuffer::new(big.as_mut_ptr().expose_provenance(), 41, usize::MAX, brand);
            out.put(payload);
            out.pos
        });
        assert_eq!(big_pos, payload.len());
        assert_eq!(big.get(..payload.len()), Some(&payload[..]));
        assert_eq!(big.get(payload.len()), Some(&b'!'));

        let mut trunc = [b'!'; 24];
        let trunc_pos = conv::with_brand(|brand| {
            let mut out = ToBuffer::new(trunc.as_mut_ptr().expose_provenance(), 16, usize::MAX, brand);
            out.put(payload);
            out.pos
        });
        assert_eq!(trunc_pos, 15);
        assert_eq!(trunc.get(..15), Some(&payload[..15]));
        assert_eq!(trunc.get(15), Some(&b'!'));
    }
}
