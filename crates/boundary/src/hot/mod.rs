//! Hot kernels and the libm boundary wrappers (plan S2 category *hot-kernel*, D-4.22): one
//! module, split by family so each math family stays self-contained.
//!
//! * `mem`: the small-size copy, fill and compare kernels behind `memcpy`, `memmove`, `mempcpy`,
//!   `memset`, `memcmp`, `bcmp` and `__memcmpeq`, and their AVX2 builds (`avx2`); the KERNEL
//!   CONTRACT is at the top of that file.
//! * `delim`: the `getdelim` fused scan and copy.
//! * `fpregs`: the libm envelope's machine-register intrinsics (category *machine-register*,
//!   D-X.44): the inline MXCSR read and the empty `xmm` barrier, the only inline assembly here.
//! * one file per libm family (`exp_log`, `trig`, `invtrig`, `hyperbolic`, `erf`, `gamma`,
//!   `bessel`, and `f32_<family>` for the `float` ones): the build-dispatching wrappers of that
//!   family's fast paths.
//!
//! Keep family-specific boundary wrappers in their family's file rather than here. This
//! file holds only what two or more families share (the inline square root below) and the
//! re-exports, so every item keeps its `crate::hot::<name>` path.

/// Shared leaf FMA tail-call macro: tests `dispatch::fma()` once and tail-jumps into a
/// `#[target_feature(enable = "fma")]` leaf (zero spills, zero `call`s, zero `Option` checks on
/// hit; every refusal and non-default MXCSR tail-jumps to a cold helper).
macro_rules! fma_elem_entry {
    // Internal emitter shared by all 1-arg / 2-arg, nearest / directed, 1-tier / 2-tier forms.
    (@emit
        $entry:ident, $fma:ident;
        params = ($($p:ident : $pt:ty),+);
        arg = $arg:expr;
        pin = $pin_pat:pat,
        saved = $saved:ident;
        ret = $ret:ty;
        fma_leaf = $fma_leaf:expr;
        sse_leaf = $sse_leaf:expr;
        fma_nondef = $fma_nondef:expr;
        sse_nondef = $sse_nondef:expr;
        fma_on_miss = $fma_on_miss:expr;
        sse_on_miss = $sse_on_miss:expr;
        extra = { $($extra:item)* };
    ) => {
        #[inline(always)]
        pub(crate) fn $entry($($p: $pt),+) -> $ret {
            if crate::dispatch::fma() {
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
                #[allow(unsafe_code)]
                return unsafe { $fma($($p),+) };
            }
            let ($saved, in_place) = crate::mathret::peek();
            if !in_place {
                return $sse_nondef;
            }
            let $pin_pat = crate::hot::fpregs::Pin::pin($arg);
            if let Some(v) = $sse_leaf {
                return v;
            }
            $sse_on_miss
        }

        #[target_feature(enable = "fma")]
        fn $fma($($p: $pt),+) -> $ret {
            let ($saved, in_place) = crate::mathret::peek();
            if !in_place {
                return $fma_nondef;
            }
            let $pin_pat = crate::hot::fpregs::Pin::pin($arg);
            if let Some(v) = $fma_leaf {
                return v;
            }
            $fma_on_miss
        }

        $($extra)*
    };
    // Helper generating cold tier-2 miss wrappers.
    (@miss
        $fma_miss:ident, $sse_miss:ident;
        params = ($($p:ident : $pt:ty),+);
        arg = $arg:expr;
        arg_ty = $arg_ty:ty;
        ret = $ret:ty;
        fma_fb = $fma_fb:expr;
        sse_fb = $sse_fb:expr;
        slow = $slow:expr;
    ) => {
        #[target_feature(enable = "fma")]
        #[cold]
        #[inline(never)]
        fn $fma_miss($($p: $pt),+, saved: u32) -> $ret {
            if let Some(v) = $fma_fb {
                return v;
            }
            crate::mathret::elem_fast_cold::<{ niji_math::Status::HW_ANY.0 }, $arg_ty, $ret>($arg, saved, $slow)
        }

        #[cold]
        #[inline(never)]
        fn $sse_miss($($p: $pt),+, saved: u32) -> $ret {
            if let Some(v) = $sse_fb {
                return v;
            }
            crate::mathret::elem_fast_cold::<{ niji_math::Status::HW_ANY.0 }, $arg_ty, $ret>($arg, saved, $slow)
        }
    };
    // 1-arg 2-tier table
    (tier2_1; $(
        $entry:ident, $fma:ident, $fma_miss:ident, $sse_miss:ident ($x:ident: $ty:ty) -> $ret:ty =>
        $fma_leaf:expr, $fma_fb:expr, $sse_leaf:expr, $sse_fb:expr, $slow:expr;
    )+) => {$(
        fma_elem_entry! { @emit
            $entry, $fma; params = ($x: $ty); arg = $x; pin = $x, saved = saved; ret = $ret;
            fma_leaf = $fma_leaf; sse_leaf = $sse_leaf;
            fma_nondef = crate::mathret::elem_switched($x, saved, $slow);
            sse_nondef = crate::mathret::elem_switched($x, saved, $slow);
            fma_on_miss = $fma_miss($x, saved);
            sse_on_miss = $sse_miss($x, saved);
            extra = {};
        }
        fma_elem_entry! { @miss
            $fma_miss, $sse_miss; params = ($x: $ty); arg = $x; arg_ty = $ty; ret = $ret;
            fma_fb = $fma_fb; sse_fb = $sse_fb; slow = $slow;
        }
    )+};
    // 1-arg 1-tier table
    (tier1_1; $(
        $entry:ident, $fma:ident ($x:ident: $ty:ty) -> $ret:ty => $fma_leaf:expr, $sse_leaf:expr, $slow:expr;
    )+) => {$(
        fma_elem_entry! { @emit
            $entry, $fma; params = ($x: $ty); arg = $x; pin = $x, saved = saved; ret = $ret;
            fma_leaf = $fma_leaf; sse_leaf = $sse_leaf;
            fma_nondef = crate::mathret::elem_switched($x, saved, $slow);
            sse_nondef = crate::mathret::elem_switched($x, saved, $slow);
            fma_on_miss = crate::mathret::elem_fast_cold::<{ niji_math::Status::HW_ANY.0 }, $ty, $ret>(
                $x, saved, $slow,
            );
            sse_on_miss = crate::mathret::elem_fast_cold::<{ niji_math::Status::HW_ANY.0 }, $ty, $ret>(
                $x, saved, $slow,
            );
            extra = {};
        }
    )+};
    // 2-arg 2-tier table
    (tier2_2; $(
        $entry:ident, $fma:ident, $fma_miss:ident, $sse_miss:ident
        ($x:ident: $ty1:ty, $y:ident: $ty2:ty) -> $ret:ty =>
        $fma_leaf:expr, $fma_fb:expr, $sse_leaf:expr, $sse_fb:expr, $slow:expr;
    )+) => {$(
        fma_elem_entry! { @emit
            $entry, $fma; params = ($x: $ty1, $y: $ty2); arg = ($x, $y); pin = ($x, $y),
            saved = saved; ret = $ret;
            fma_leaf = $fma_leaf; sse_leaf = $sse_leaf;
            fma_nondef = crate::mathret::elem_switched(($x, $y), saved, $slow);
            sse_nondef = crate::mathret::elem_switched(($x, $y), saved, $slow);
            fma_on_miss = $fma_miss($x, $y, saved);
            sse_on_miss = $sse_miss($x, $y, saved);
            extra = {};
        }
        fma_elem_entry! { @miss
            $fma_miss, $sse_miss; params = ($x: $ty1, $y: $ty2); arg = ($x, $y);
            arg_ty = ($ty1, $ty2); ret = $ret;
            fma_fb = $fma_fb; sse_fb = $sse_fb; slow = $slow;
        }
    )+};
    // 2-arg 1-tier table
    (tier1_2; $(
        $entry:ident, $fma:ident ($x:ident: $ty1:ty, $y:ident: $ty2:ty) -> $ret:ty =>
        $fma_leaf:expr, $sse_leaf:expr, $slow:expr;
    )+) => {$(
        fma_elem_entry! { @emit
            $entry, $fma; params = ($x: $ty1, $y: $ty2); arg = ($x, $y); pin = ($x, $y),
            saved = saved; ret = $ret;
            fma_leaf = $fma_leaf; sse_leaf = $sse_leaf;
            fma_nondef = crate::mathret::elem_switched(($x, $y), saved, $slow);
            sse_nondef = crate::mathret::elem_switched(($x, $y), saved, $slow);
            fma_on_miss = crate::mathret::elem_fast_cold::<{ niji_math::Status::HW_ANY.0 }, ($ty1, $ty2), $ret>(
                ($x, $y), saved, $slow,
            );
            sse_on_miss = crate::mathret::elem_fast_cold::<{ niji_math::Status::HW_ANY.0 }, ($ty1, $ty2), $ret>(
                ($x, $y), saved, $slow,
            );
            extra = {};
        }
    )+};
    // 1-arg directed (both FMA & SSE2 const-generic `<UP>` directed paths)
    (dir_1; $(
        $entry:ident, $fma:ident, $fma_miss:ident, $fma_dir:ident, $sse_miss:ident ($x:ident: $ty:ty) -> $ret:ty =>
        $fma_leaf:expr, $fma_fb:expr, $($fma_dir_fn:ident)::+,
        $sse_leaf:expr, $sse_fb:expr, $($sse_dir_fn:ident)::+, $slow:expr;
    )+) => {$(
        fma_elem_entry! { @emit
            $entry, $fma; params = ($x: $ty); arg = $x; pin = $x, saved = saved; ret = $ret;
            fma_leaf = $fma_leaf; sse_leaf = $sse_leaf;
            fma_nondef = $fma_dir($x, saved);
            sse_nondef = crate::mathret::elem_directed(
                $x,
                saved,
                |v, m| {
                    if matches!(m, niji_math::Rounding::Up) {
                        $($sse_dir_fn)::+::<true>(v)
                    } else {
                        $($sse_dir_fn)::+::<false>(v)
                    }
                },
                $slow,
            );
            fma_on_miss = $fma_miss($x, saved);
            sse_on_miss = $sse_miss($x, saved);
            extra = {
                #[target_feature(enable = "fma")]
                #[cold]
                #[inline(never)]
                fn $fma_dir($x: $ty, saved: u32) -> $ret {
                    if niji_rt::fpu::is_default_but_rounding(saved) {
                        let $x = crate::hot::fpregs::Pin::pin($x);
                        let v = if matches!(niji_rt::fpu::rounding_of(saved), niji_math::Rounding::Up) {
                            $($fma_dir_fn)::+::<true>($x)
                        } else {
                            $($fma_dir_fn)::+::<false>($x)
                        };
                        if let Some(r) = v {
                            return r;
                        }
                    }
                    crate::mathret::elem_switched($x, saved, $slow)
                }
            };
        }
        fma_elem_entry! { @miss
            $fma_miss, $sse_miss; params = ($x: $ty); arg = $x; arg_ty = $ty; ret = $ret;
            fma_fb = $fma_fb; sse_fb = $sse_fb; slow = $slow;
        }
    )+};
    // 1-arg directed with extra widen fn (tanf)
    (dir_1_widen;
        $entry:ident, $fma:ident, $fma_miss:ident, $fma_dir:ident, $sse_miss:ident
        ($x:ident: $ty:ty) -> $ret:ty =>
        $fma_leaf:expr, $fma_fb:expr, $($fma_dir_fn:ident)::+,
        $sse_leaf:expr, $sse_fb:expr, $($sse_dir_fn:ident)::+, $widen:expr, $slow:expr;
    ) => {
        fma_elem_entry! { @emit
            $entry, $fma; params = ($x: $ty); arg = $x; pin = $x, saved = saved; ret = $ret;
            fma_leaf = $fma_leaf; sse_leaf = $sse_leaf;
            fma_nondef = $fma_dir($x, saved);
            sse_nondef = crate::mathret::elem_directed(
                $x,
                saved,
                |v, m| {
                    if matches!(m, niji_math::Rounding::Up) {
                        $($sse_dir_fn)::+::<true>(v, $widen)
                    } else {
                        $($sse_dir_fn)::+::<false>(v, $widen)
                    }
                },
                $slow,
            );
            fma_on_miss = $fma_miss($x, saved);
            sse_on_miss = $sse_miss($x, saved);
            extra = {
                #[target_feature(enable = "fma")]
                #[cold]
                #[inline(never)]
                fn $fma_dir($x: $ty, saved: u32) -> $ret {
                    if niji_rt::fpu::is_default_but_rounding(saved) {
                        let $x = crate::hot::fpregs::Pin::pin($x);
                        let v = if matches!(niji_rt::fpu::rounding_of(saved), niji_math::Rounding::Up) {
                            $($fma_dir_fn)::+::<true>($x, $widen)
                        } else {
                            $($fma_dir_fn)::+::<false>($x, $widen)
                        };
                        if let Some(r) = v {
                            return r;
                        }
                    }
                    crate::mathret::elem_switched($x, saved, $slow)
                }
            };
        }
        fma_elem_entry! { @miss
            $fma_miss, $sse_miss; params = ($x: $ty); arg = $x; arg_ty = $ty; ret = $ret;
            fma_fb = $fma_fb; sse_fb = $sse_fb; slow = $slow;
        }
    };
    // 1-arg FMA-only directed (log)
    (dir_1_fma;
        $entry:ident, $fma:ident, $fma_miss:ident, $fma_dir:ident, $sse_miss:ident
        ($x:ident: $ty:ty) -> $ret:ty =>
        $fma_leaf:expr, $fma_fb:expr, $fma_dir_expr:expr, $sse_leaf:expr, $sse_fb:expr, $slow:expr;
    ) => {
        fma_elem_entry! { @emit
            $entry, $fma; params = ($x: $ty); arg = $x; pin = $x, saved = saved; ret = $ret;
            fma_leaf = $fma_leaf; sse_leaf = $sse_leaf;
            fma_nondef = $fma_dir($x, saved);
            sse_nondef = crate::mathret::elem_switched($x, saved, $slow);
            fma_on_miss = $fma_miss($x, saved);
            sse_on_miss = $sse_miss($x, saved);
            extra = {
                #[target_feature(enable = "fma")]
                #[cold]
                #[inline(never)]
                fn $fma_dir($x: $ty, saved: u32) -> $ret {
                    if niji_rt::fpu::is_default_but_rounding(saved) {
                        let $x = crate::hot::fpregs::Pin::pin($x);
                        if let Some(r) = $fma_dir_expr {
                            return r;
                        }
                    }
                    crate::mathret::elem_switched($x, saved, $slow)
                }
            };
        }
        fma_elem_entry! { @miss
            $fma_miss, $sse_miss; params = ($x: $ty); arg = $x; arg_ty = $ty; ret = $ret;
            fma_fb = $fma_fb; sse_fb = $sse_fb; slow = $slow;
        }
    };
    // 2-arg directed (pow)
    (dir_2;
        $entry:ident, $fma:ident, $fma_miss:ident, $fma_dir:ident, $sse_miss:ident
        ($x:ident: $ty1:ty, $y:ident: $ty2:ty) -> $ret:ty =>
        $fma_leaf:expr, $fma_fb:expr, $($fma_dir_fn:ident)::+,
        $sse_leaf:expr, $sse_fb:expr, $($sse_dir_fn:ident)::+, $slow:expr;
    ) => {
        fma_elem_entry! { @emit
            $entry, $fma; params = ($x: $ty1, $y: $ty2); arg = ($x, $y); pin = ($x, $y),
            saved = saved; ret = $ret;
            fma_leaf = $fma_leaf; sse_leaf = $sse_leaf;
            fma_nondef = $fma_dir($x, $y, saved);
            sse_nondef = crate::mathret::elem_directed(
                ($x, $y),
                saved,
                |(a, b), m| {
                    if matches!(m, niji_math::Rounding::Up) {
                        $($sse_dir_fn)::+::<true>(a, b)
                    } else {
                        $($sse_dir_fn)::+::<false>(a, b)
                    }
                },
                $slow,
            );
            fma_on_miss = $fma_miss($x, $y, saved);
            sse_on_miss = $sse_miss($x, $y, saved);
            extra = {
                #[target_feature(enable = "fma")]
                #[cold]
                #[inline(never)]
                fn $fma_dir($x: $ty1, $y: $ty2, saved: u32) -> $ret {
                    if niji_rt::fpu::is_default_but_rounding(saved) {
                        let ($x, $y) = crate::hot::fpregs::Pin::pin(($x, $y));
                        let v = if matches!(niji_rt::fpu::rounding_of(saved), niji_math::Rounding::Up) {
                            $($fma_dir_fn)::+::<true>($x, $y)
                        } else {
                            $($fma_dir_fn)::+::<false>($x, $y)
                        };
                        if let Some(r) = v {
                            return r;
                        }
                    }
                    crate::mathret::elem_switched(($x, $y), saved, $slow)
                }
            };
        }
        fma_elem_entry! { @miss
            $fma_miss, $sse_miss; params = ($x: $ty1, $y: $ty2); arg = ($x, $y);
            arg_ty = ($ty1, $ty2); ret = $ret;
            fma_fb = $fma_fb; sse_fb = $sse_fb; slow = $slow;
        }
    };
}

/// Validates both `sincos` output pointers and returns them.
#[inline(always)]
pub(crate) fn check_sincos_ptrs<T>(s: *mut T, c: *mut T) -> (*mut T, *mut T) {
    (crate::ret::must(crate::posix::cptr::check_mut(s)), crate::ret::must(crate::posix::cptr::check_mut(c)))
}

/// Writes both `sincos` outputs through validated pointers.
#[inline(always)]
pub(crate) fn write_sincos_ptrs<T: Copy>(s: *mut T, c: *mut T, sv: T, cv: T) {
    crate::ret::must(crate::posix::cptr::write(s, sv));
    crate::ret::must(crate::posix::cptr::write(c, cv));
}

/// Leaf FMA-dispatched `sincos_fast` entry for `f64` (`sincos`) and `f32` (`sincosf`).
macro_rules! fma_sincos_entry {
    (
        $entry:ident, $fma:ident, $fma_miss:ident, $sse_miss:ident ($x:ident: $ty:ty);
        fma_leaf = $fma_leaf:expr; fma_fb = $fma_fb:expr;
        sse_leaf = $sse_leaf:expr; sse_fb = $sse_fb:expr;
        slow = $slow:expr;
    ) => {
        #[inline(always)]
        pub(crate) fn $entry($x: $ty, s: *mut $ty, c: *mut $ty) {
            if crate::dispatch::fma() {
                // UNSAFE(hot-kernel) SAFETY: dispatch::fma() holds only when CPU has FMA and OS saves AVX.
                #[allow(unsafe_code)]
                return unsafe { $fma($x, s, c) };
            }
            let (s, c) = crate::hot::check_sincos_ptrs(s, c);
            let (saved, in_place) = crate::mathret::peek();
            if !in_place {
                return crate::mathret::sincos_fast_cold::<{ niji_math::Status::HW_ANY.0 }, $ty>(
                    $x, saved, false, $slow, s, c,
                );
            }
            let $x = crate::hot::fpregs::Pin::pin($x);
            if let Some((sv, cv)) = $sse_leaf {
                return crate::hot::write_sincos_ptrs(s, c, sv, cv);
            }
            $sse_miss($x, saved, s, c);
        }

        #[target_feature(enable = "fma")]
        fn $fma($x: $ty, s: *mut $ty, c: *mut $ty) {
            let (s, c) = crate::hot::check_sincos_ptrs(s, c);
            let (saved, in_place) = crate::mathret::peek();
            if !in_place {
                return crate::mathret::sincos_fast_cold::<{ niji_math::Status::HW_ANY.0 }, $ty>(
                    $x, saved, false, $slow, s, c,
                );
            }
            let $x = crate::hot::fpregs::Pin::pin($x);
            if let Some((sv, cv)) = $fma_leaf {
                return crate::hot::write_sincos_ptrs(s, c, sv, cv);
            }
            $fma_miss($x, saved, s, c);
        }

        #[target_feature(enable = "fma")]
        #[cold]
        #[inline(never)]
        fn $fma_miss($x: $ty, saved: u32, s: *mut $ty, c: *mut $ty) {
            if let Some((sv, cv)) = $fma_fb {
                return crate::hot::write_sincos_ptrs(s, c, sv, cv);
            }
            crate::mathret::sincos_fast_cold::<{ niji_math::Status::HW_ANY.0 }, $ty>(
                $x, saved, true, $slow, s, c,
            );
        }

        #[cold]
        #[inline(never)]
        fn $sse_miss($x: $ty, saved: u32, s: *mut $ty, c: *mut $ty) {
            if let Some((sv, cv)) = $sse_fb {
                return crate::hot::write_sincos_ptrs(s, c, sv, cv);
            }
            crate::mathret::sincos_fast_cold::<{ niji_math::Status::HW_ANY.0 }, $ty>(
                $x, saved, true, $slow, s, c,
            );
        }
    };
}

mod bessel;
mod delim;
mod erf;
mod exp_log;
mod f32_bessel;
mod f32_erf;
mod f32_exp_log;
mod f32_gamma;
mod f32_hyperbolic;
mod f32_invtrig;
mod f32_trig;
pub mod fpregs;
mod gamma;
mod hyperbolic;
mod invtrig;
mod mem;
mod trig;

pub(crate) use delim::*;
pub(crate) use exp_log::*;
pub(crate) use hyperbolic::*;
pub(crate) use invtrig::*;
pub use mem::*;

// Families with no wrapper yet: declared here once so adding the first wrapper touches only
// that family's file (the `allow` does nothing once a family has items).
#[allow(unused_imports)]
pub(crate) use {bessel::*, erf::*, f32_bessel::*, f32_erf::*, f32_exp_log::*, f32_gamma::*, f32_hyperbolic::*, f32_invtrig::*, f32_trig::*, gamma::*, trig::*};

/// `sqrtsd` for the family kernels (`invtrig`, `hyperbolic`) (correctly rounded; they run in the default MXCSR), issued
/// inline. The `core::arch` intrinsics are safe only inside a `#[target_feature]` function on
/// the pinned compiler (a plain function, even with SSE2 in the target baseline, needs
/// `unsafe`), so the root lives in one: the SSE2 lanes' upper half is `+0`, whose root is exact
/// and raises nothing. LLVM inlines it into callers with at least SSE2 (every x86-64 function,
/// and the FMA builds), so no call is left (the out-of-line `niji_machine_sqrtsd` cost a call,
/// a return and the caller-saved XMM spills around it).
#[target_feature(enable = "sse2")]
#[inline]
fn sqrtsd_sse2(x: f64) -> f64 {
    // ARCH(x86_64): SSE2 square root (hot-kernel); aarch64 needs `fsqrt` or a portable root (A-8)
    use core::arch::x86_64::{_mm_cvtsd_f64, _mm_set_sd, _mm_sqrt_sd};
    let v = _mm_set_sd(x);
    _mm_cvtsd_f64(_mm_sqrt_sd(v, v))
}

/// [`sqrtsd_sse2`] from a function without `#[target_feature]`. Also `sqrt`'s in-place root
/// (`mathret`, D-10.71), on the caller's own MXCSR with no mode test (D-10.101).
#[inline(always)]
pub(crate) fn sqrtsd(x: f64) -> f64 {
    // UNSAFE(hot-kernel) SAFETY: the callee needs only SSE2, which the x86-64 baseline
    // guarantees on every CPU this library runs on.
    #[allow(unsafe_code)]
    unsafe {
        sqrtsd_sse2(x)
    }
}

/// Packed SSE2 `sqrtpd` through a vector barrier: full-width 128-bit write with `+0` in the
/// upper lane (whose root is exact and raises nothing in any MXCSR mode). Pinning the `__m128d`
/// result prevents LLVM from folding it to scalar `sqrtsd`, which merges into an unowned
/// destination register when the operand stays live across the root (D-10.68).
#[target_feature(enable = "sse2")]
#[inline]
fn sqrtsd_packed(x: f64) -> f64 {
    // ARCH(x86_64): SSE2 packed square root (hot-kernel); aarch64 needs `fsqrt` or a portable root (A-8)
    use core::arch::x86_64::{_mm_cvtsd_f64, _mm_set_sd, _mm_sqrt_pd};
    use crate::hot::fpregs::Pin;
    _mm_cvtsd_f64(_mm_sqrt_pd(_mm_set_sd(x)).pin())
}

/// [`sqrtsd_packed`] from a function without `#[target_feature]`, for SSE2 callers where the
/// operand stays live across the root (avoids scalar `sqrtsd` partial-write merges, D-10.68).
#[inline(always)]
pub(crate) fn sqrtsd_sse(x: f64) -> f64 {
    // UNSAFE(hot-kernel) SAFETY: the callee needs only SSE2, which the x86-64 baseline
    // guarantees on every CPU this library runs on.
    #[allow(unsafe_code)]
    unsafe {
        sqrtsd_packed(x)
    }
}

/// `niji_math`'s hardware operations ([`niji_math::hwop::HwOps`], D-10.104):
/// the root is [`sqrtsd`], so a kernel monomorphised on `Hw` has the instruction inline, no call.
/// It is correctly rounded in the MXCSR's direction (the kernels run in the default one), within
/// `2^-53` relative, stricter than the trait's `2^-50`; it raises at most inexact for the
/// trait's operands (normal, positive). The `niji_math` kernels' proofs hold for both.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hw;

impl niji_math::hwop::HwOps for Hw {
    #[inline(always)]
    fn sqrt(x: f64) -> f64 {
        sqrtsd(x)
    }
}

/// `sqrtss` issued inline, [`sqrtsd_sse2`]'s `float` form: the upper lanes are `+0`, whose root
/// is exact and raises nothing in any MXCSR mode (FTZ and DAZ included). `sqrtf`'s in-place root
/// (`mathret`, D-10.71).
#[target_feature(enable = "sse")]
#[inline]
fn sqrtss_sse(x: f32) -> f32 {
    // ARCH(x86_64): SSE square root (hot-kernel); aarch64 needs `fsqrt` or a portable root (A-8)
    use core::arch::x86_64::{_mm_cvtss_f32, _mm_set_ss, _mm_sqrt_ps};
    _mm_cvtss_f32(_mm_sqrt_ps(_mm_set_ss(x)))
}

/// [`sqrtss_sse`] from a function without `#[target_feature]`.
#[inline(always)]
pub(crate) fn sqrtss(x: f32) -> f32 {
    // UNSAFE(hot-kernel) SAFETY: the callee needs only SSE, which the x86-64 baseline
    // guarantees on every CPU this library runs on.
    #[allow(unsafe_code)]
    unsafe {
        sqrtss_sse(x)
    }
}
