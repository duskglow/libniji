//! Translation for spec §10: the floating-point environment (§10.6, D-10.5). The math functions
//! themselves are generated (`s10_math_gen.rs`, `cargo xtask math-gen`).
//!
//! The logic is `niji_rt::fpu`, which keeps the SSE and x87 units in step; these exports only
//! convert. `FE_DFL_ENV`, `FE_NOMASK_ENV` and `FE_DFL_MODE` arrive as the addresses −1 and −2
//! (`conv::fe_arg`). The trap functions return the previously enabled set, as glibc documents
//! (`fenv(3)`), not a status.

use niji_abi::ctypes::{c_int, c_void};
use niji_abi::layout::{femode_t, fenv_t, fexcept_t};
use niji_math as math;
use niji_rt::fpu::{self, Flags, Rounding};

use crate::conv;
use crate::export;
use crate::mathret as mret;
use crate::sys::CSys;

export! { libm "GLIBC_2.2.5";
pub extern "C" fn feclearexcept(excepts: c_int) -> c_int {
    mret::done(|| fpu::clear(&CSys, Flags::from_c(excepts)))
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn feraiseexcept(excepts: c_int) -> c_int {
    mret::done(|| fpu::raise_c(&CSys, Flags::from_c(excepts)))
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn fetestexcept(excepts: c_int) -> c_int {
    fpu::test(&CSys, Flags::from_c(excepts)).to_c()
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn fegetexceptflag(flagp: *mut fexcept_t, excepts: c_int) -> c_int {
    mret::store_fexcept(flagp, fpu::test(&CSys, Flags::from_c(excepts)))
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn fesetexceptflag(flagp: *const fexcept_t, excepts: c_int) -> c_int {
    mret::done(|| fpu::restore_flags(&CSys, mret::fexcept(flagp), Flags::from_c(excepts)))
}}

export! { libm "GLIBC_2.25";
pub extern "C" fn fetestexceptflag(flagp: *const fexcept_t, excepts: c_int) -> c_int {
    mret::fexcept(flagp).and(Flags::from_c(excepts)).to_c()
}}

export! { libm "GLIBC_2.25";
pub extern "C" fn fesetexcept(excepts: c_int) -> c_int {
    mret::done(|| fpu::set(&CSys, Flags::from_c(excepts)))
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn fegetround() -> c_int {
    fpu::rounding(&CSys).to_c()
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn fesetround(round: c_int) -> c_int {
    mret::set_round(Rounding::from_c(round))
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn fegetenv(envp: *mut fenv_t) -> c_int {
    mret::store_env(envp, fpu::get_env(&CSys))
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn fesetenv(envp: *const fenv_t) -> c_int {
    // UNSAFE(slice) SAFETY: envp is FE_DFL_ENV, FE_NOMASK_ENV or an environment (§10.6).
    mret::done(|| fpu::set_env(&CSys, &mret::env(unsafe { conv::fe_arg(envp) })))
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn feholdexcept(envp: *mut fenv_t) -> c_int {
    mret::store_env(envp, fpu::hold(&CSys))
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn feupdateenv(envp: *const fenv_t) -> c_int {
    // UNSAFE(slice) SAFETY: envp is FE_DFL_ENV, FE_NOMASK_ENV or an environment (§10.6).
    mret::done(|| fpu::update(&CSys, &mret::env(unsafe { conv::fe_arg(envp) })))
}}

export! { libm "GLIBC_2.25";
pub extern "C" fn fegetmode(modep: *mut femode_t) -> c_int {
    mret::store_mode(modep, fpu::get_mode(&CSys))
}}

export! { libm "GLIBC_2.25";
pub extern "C" fn fesetmode(modep: *const femode_t) -> c_int {
    // UNSAFE(slice) SAFETY: modep is FE_DFL_MODE or control modes (§10.6).
    mret::done(|| fpu::set_mode(&CSys, &mret::modes(unsafe { conv::fe_arg(modep) })))
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn feenableexcept(excepts: c_int) -> c_int {
    fpu::enable(&CSys, Flags::from_c(excepts)).to_c()
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn fedisableexcept(excepts: c_int) -> c_int {
    fpu::disable(&CSys, Flags::from_c(excepts)).to_c()
}}

export! { libm "GLIBC_2.2.5";
pub extern "C" fn fegetexcept() -> c_int {
    fpu::enabled(&CSys).to_c()
}}

// The old (`GLIBC_2.2.5`) logarithms `log`, `log2`, `logf`, `log2f` (D-10.2;
// spec/behaviour/libm-compat.md). The reference's old version gives the default's result, errno and
// flags on every input but a negative number (finite or -infinity), where its NaN has the sign bit
// clear. These are their own entries, given that version by the `.symver` stubs `cargo xtask
// compat-gen` generates in `crates/libm-so/compat_aliases.S` (libm.so.6 only, never libm.a);
// the names are local.

/// Whether `bits` is a negative number: not -0, not a NaN (a NaN argument keeps the default's NaN).
const fn negative_number(bits: u64) -> bool {
    bits.wrapping_sub(0x8000_0000_0000_0001) < 0x7ff0_0000_0000_0000
}

/// The old version's result: the default's `r` for `x`, its sign bit cleared for a negative `x`.
const fn old_log_result(x: f64, r: f64) -> f64 {
    if negative_number(x.to_bits()) { f64::from_bits(r.to_bits() & !(1 << 63)) } else { r }
}

/// Whether `bits` is a negative `float` number: not -0, not a NaN.
const fn negative_number_f(bits: u32) -> bool {
    bits.wrapping_sub(0x8000_0001) < 0x7f80_0000
}

/// Clear the NaN sign bit on negative finite `float` inputs for legacy `GLIBC_2.2.5` `logf`/`log2f`.
const fn old_log_result_f(x: f32, r: f32) -> f32 {
    if negative_number_f(x.to_bits()) { f32::from_bits(r.to_bits() & !(1 << 31)) } else { r }
}

export! { libm "NIJI_PRIVATE";
/// `log@GLIBC_2.2.5`.
pub extern "C" fn niji_compat_log(x: f64) -> f64 {
    old_log_result(x, crate::hot::log_entry(x))
}}

export! { libm "NIJI_PRIVATE";
/// `log2@GLIBC_2.2.5`.
pub extern "C" fn niji_compat_log2(x: f64) -> f64 {
    old_log_result(x, crate::hot::log2_entry(x))
}}

export! { libm "NIJI_PRIVATE";
/// `logf@GLIBC_2.2.5`.
pub extern "C" fn niji_compat_logf(x: f32) -> f32 {
    old_log_result_f(x, super::s10_math_gen::logf(x))
}}

export! { libm "NIJI_PRIVATE";
/// `log2f@GLIBC_2.2.5`.
pub extern "C" fn niji_compat_log2f(x: f32) -> f32 {
    old_log_result_f(x, super::s10_math_gen::log2f(x))
}}

export! { libm "NIJI_PRIVATE";
/// `matherr@GLIBC_2.2.5`: the library's default SVID math error handler returns 0.
pub extern "C" fn niji_compat_matherr(_exc: *mut c_void) -> c_int {
    0
}}

export! { libm "NIJI_PRIVATE";
/// `totalorder@GLIBC_2.25`: value-taking compat ABI superseded by pointer-taking `@@GLIBC_2.31`.
pub extern "C" fn niji_compat_totalorder(x: f64, y: f64) -> c_int {
    mret::pure(math::classify::totalorder(x, y))
}}

export! { libm "NIJI_PRIVATE";
/// `totalorderf@GLIBC_2.25`: value-taking compat ABI.
pub extern "C" fn niji_compat_totalorderf(x: f32, y: f32) -> c_int {
    mret::pure(math::classify::totalorder(x, y))
}}

export! { libm "NIJI_PRIVATE";
/// `totalorderf32@GLIBC_2.27`: value-taking compat ABI.
pub extern "C" fn niji_compat_totalorderf32(x: f32, y: f32) -> c_int {
    mret::pure(math::classify::totalorder(x, y))
}}

export! { libm "NIJI_PRIVATE";
/// `totalorderf32x@GLIBC_2.27`: value-taking compat ABI.
pub extern "C" fn niji_compat_totalorderf32x(x: f64, y: f64) -> c_int {
    mret::pure(math::classify::totalorder(x, y))
}}

export! { libm "NIJI_PRIVATE";
/// `totalorderf64@GLIBC_2.27`: value-taking compat ABI.
pub extern "C" fn niji_compat_totalorderf64(x: f64, y: f64) -> c_int {
    mret::pure(math::classify::totalorder(x, y))
}}

export! { libm "NIJI_PRIVATE";
/// `totalordermag@GLIBC_2.25`: value-taking compat ABI.
pub extern "C" fn niji_compat_totalordermag(x: f64, y: f64) -> c_int {
    mret::pure(math::classify::totalordermag(x, y))
}}

export! { libm "NIJI_PRIVATE";
/// `totalordermagf@GLIBC_2.25`: value-taking compat ABI.
pub extern "C" fn niji_compat_totalordermagf(x: f32, y: f32) -> c_int {
    mret::pure(math::classify::totalordermag(x, y))
}}

export! { libm "NIJI_PRIVATE";
/// `totalordermagf32@GLIBC_2.27`: value-taking compat ABI.
pub extern "C" fn niji_compat_totalordermagf32(x: f32, y: f32) -> c_int {
    mret::pure(math::classify::totalordermag(x, y))
}}

export! { libm "NIJI_PRIVATE";
/// `totalordermagf32x@GLIBC_2.27`: value-taking compat ABI.
pub extern "C" fn niji_compat_totalordermagf32x(x: f64, y: f64) -> c_int {
    mret::pure(math::classify::totalordermag(x, y))
}}

export! { libm "NIJI_PRIVATE";
/// `totalordermagf64@GLIBC_2.27`: value-taking compat ABI.
pub extern "C" fn niji_compat_totalordermagf64(x: f64, y: f64) -> c_int {
    mret::pure(math::classify::totalordermag(x, y))
}}
