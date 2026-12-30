#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::byte_char_slices
)]
use core::ffi::c_int;

use niji_legacy::cstring::Dest;

use super::mem::move_regions;
use super::*;

#[test]
fn internal_entries_copy_move_and_fill() {
    let mut a = [0u8; 300];
    let b: [u8; 300] = core::array::from_fn(|i| i as u8);
    let p: *mut c_void = a.as_mut_ptr().cast();
    let _ = niji_internal_memcpy(p, b.as_ptr().cast(), 300);
    assert_eq!(a, b);
    let p = a.as_mut_ptr();
    let _ = niji_internal_memmove(p.wrapping_add(1).cast(), p.cast_const().cast(), 299);
    assert_eq!(a[0], 0);
    assert_eq!(a[1..], b[..299]);
    let p: *mut c_void = a.as_mut_ptr().cast();
    let _ = niji_internal_memcpy(p, p.cast_const(), 300); // a self-copy, as LLVM may emit
    assert_eq!(niji_internal_memset(p, 0x1ab, 300), p);
    assert!(a.iter().all(|&v| v == 0xab));
    // Zero lengths accept NULL.
    assert!(niji_internal_memcpy(core::ptr::null_mut(), core::ptr::null(), 0).is_null());
    assert!(niji_internal_memset(core::ptr::null_mut(), 0, 0).is_null());
}

/// Every length 0..=64 through the internal entries, disjoint and overlapping both ways
/// (the `niji-mem` pairs below 64 bytes and the loops above), against a copy
/// through a separate buffer; bytes outside the destination are never touched.
#[test]
fn internal_entries_every_short_length_and_overlap() {
    let fresh: [u8; 200] = core::array::from_fn(|i| (i * 7 + 3) as u8);
    for n in 0..=64usize {
        for (s, d) in [(0usize, 100usize), (100, 0), (40, 40), (40, 41), (41, 40), (40, 47), (47, 40), (40, 56), (56, 40), (40, 40 + n / 2), (40 + n / 2, 40), (40, 40 + n), (40 + n, 40)] {
            let mut want = fresh;
            let tmp = fresh[s..s + n].to_vec();
            want[d..d + n].copy_from_slice(&tmp);
            for entry in [niji_internal_memmove as extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void, niji_internal_memcpy] {
                let mut a = fresh;
                let base = a.as_mut_ptr();
                let r = entry(base.wrapping_add(d).cast(), base.wrapping_add(s).cast_const().cast(), n);
                assert_eq!(r, base.wrapping_add(d).cast(), "n {n} s {s} d {d}");
                assert_eq!(a, want, "n {n} s {s} d {d}");
            }
        }
        for at in 0..8usize {
            let mut a = fresh;
            let p = a.as_mut_ptr().wrapping_add(at);
            assert_eq!(niji_internal_memset(p.cast(), 0x15a, n), p.cast());
            let mut want = fresh;
            want[at..at + n].fill(0x5a);
            assert_eq!(a, want, "fill n {n} at {at}");
        }
    }
}

#[test]
fn null_and_lengths_follow_s6() {
    assert_eq!(check(core::ptr::null(), 0), Ok(false));
    assert_eq!(check(core::ptr::null(), 1), Err(Errno::EFAULT));
    let x = 0u8;
    let p = core::ptr::from_ref(&x).cast::<c_void>();
    assert_eq!(check(p, usize::MAX), Err(Errno::EFAULT));
    assert_eq!(check(p, 1), Ok(true));
    assert_eq!(fd(-100), Fd::CWD);
}

#[test]
fn misaligned_pointers_are_rejected_as_efault() {
    // Clauses: no spec clause (alignment validation for typed C pointer conversions in conv.rs).
    use niji_kernel::ops::{FcntlHint, FcntlLock};
    use niji_legacy::io_compat::{FcntlArg, F_GETOWN_EX};

    let mut storage = [0u64; 16];
    let base = storage.as_mut_ptr().cast::<u8>();
    let unaligned_1 = base.wrapping_add(1);
    let unaligned_2 = base.wrapping_add(2);

    // buf_w rejects misaligned non-empty views and accepts aligned or zero-length views.
    // UNSAFE(slice): test buffer is live for the call.
    #[allow(unsafe_code)]
    // SAFETY: misaligned pointer is rejected before dereference.
    let r = unsafe { buf_w(unaligned_1.cast::<i32>(), 1) };
    assert_eq!(r, Err(Errno::EFAULT));
    // UNSAFE(slice): test buffer is live for the call.
    #[allow(unsafe_code)]
    // SAFETY: misaligned pointer is rejected before dereference.
    let r = unsafe { buf_w(unaligned_2.cast::<i32>(), 2) };
    assert_eq!(r, Err(Errno::EFAULT));
    // UNSAFE(slice): test buffer is live for the call.
    #[allow(unsafe_code)]
    // SAFETY: zero length returns empty slice without dereference.
    let r = unsafe { buf_w(unaligned_1.cast::<i32>(), 0) };
    assert_eq!(r, Ok(&[][..]));
    // UNSAFE(slice): test buffer is live and 8-aligned.
    #[allow(unsafe_code)]
    // SAFETY: `base` is aligned and holds 32 initialized `i32` units.
    let r = unsafe { buf_w(base.cast::<i32>(), 2) };
    assert_eq!(r, Ok(&[0i32, 0][..]));

    // buf_w_mut and buf_w_uninit reject misaligned non-empty views.
    // UNSAFE(slice): test buffer is live for the call.
    #[allow(unsafe_code)]
    // SAFETY: misaligned pointer is rejected before dereference.
    let r = unsafe { buf_w_mut(unaligned_1.cast::<i32>(), 1) };
    assert_eq!(r, Err(Errno::EFAULT));
    // UNSAFE(slice): test buffer is live for the call.
    #[allow(unsafe_code)]
    // SAFETY: zero length returns empty slice without dereference.
    let r = unsafe { buf_w_mut(unaligned_1.cast::<i32>(), 0) };
    assert_eq!(r, Ok(&mut [][..]));
    // UNSAFE(slice): test buffer is live for the call.
    #[allow(unsafe_code)]
    // SAFETY: misaligned pointer is rejected before dereference.
    let r = unsafe { buf_w_uninit(unaligned_1.cast::<i32>(), 1) };
    assert!(r.is_err());

    // CDest::get rejects misaligned destinations for align > 1.
    // UNSAFE(slice): constructing a destination over the test buffer.
    #[allow(unsafe_code)]
    // SAFETY: `CDest::get` checks alignment before creating a slice.
    let mut bad_dest = unsafe { dest::<i32, u8>(unaligned_1) };
    assert_eq!(bad_dest.get(1), Err(Errno::EFAULT));
    assert_eq!(bad_dest.get(0), Ok(&mut [][..]));
    // UNSAFE(slice): constructing a pointer-array destination over a misaligned address.
    #[allow(unsafe_code)]
    // SAFETY: `CDest::get` checks alignment before creating a slice.
    let mut bad_ptrs = unsafe { ptrs_mut(unaligned_1.cast()) };
    assert_eq!(bad_ptrs.get(1), Err(Errno::EFAULT));
    // UNSAFE(slice): constructing an aligned destination over the test buffer.
    #[allow(unsafe_code)]
    // SAFETY: `base` is 8-aligned and holds 32 `i32` units.
    let mut ok_dest = unsafe { dest::<i32, u8>(base) };
    assert_eq!(ok_dest.get(2).unwrap().len(), 2);

    // move_units<i32> rejects misaligned dst or src, accepts n == 0 and aligned pointers.
    // UNSAFE(slice): test buffer is live for the call.
    #[allow(unsafe_code)]
    // SAFETY: misaligned `d` is rejected before access.
    let r = unsafe { move_units::<i32>(unaligned_1.cast(), base.cast(), 1) };
    assert_eq!(r, Err(Errno::EFAULT));
    // UNSAFE(slice): test buffer is live for the call.
    #[allow(unsafe_code)]
    // SAFETY: misaligned `s` is rejected before access.
    let r = unsafe { move_units::<i32>(base.cast(), unaligned_1.cast(), 1) };
    assert_eq!(r, Err(Errno::EFAULT));
    // UNSAFE(slice): test buffer is live for the call.
    #[allow(unsafe_code)]
    // SAFETY: n == 0 touches neither pointer.
    let r = unsafe { move_units::<i32>(unaligned_1.cast(), unaligned_2.cast(), 0) };
    assert_eq!(r, Ok(0));
    // UNSAFE(slice): test buffer is live and 8-aligned.
    #[allow(unsafe_code)]
    // SAFETY: both pointers are 8-aligned inside `storage`.
    let r = unsafe { move_units::<i32>(base.cast(), base.wrapping_add(16).cast(), 2) };
    assert_eq!(r, Ok(2));

    // fcntl_arg returns None (which fcntl maps to EFAULT) for misaligned pointers.
    let bad_addr = unaligned_1.expose_provenance();
    let ok_addr = base.expose_provenance();
    // UNSAFE(slice): misaligned pointer is rejected before dereference.
    #[allow(unsafe_code)]
    // SAFETY: `fcntl_arg` checks alignment before creating `&mut Flock`.
    let lock_bad = unsafe { fcntl_arg(FcntlLock::GetLk.code() as c_int, bad_addr) };
    assert!(matches!(lock_bad, FcntlArg::Lock(_, None)));
    // UNSAFE(slice): misaligned pointer is rejected before dereference.
    #[allow(unsafe_code)]
    // SAFETY: `fcntl_arg` checks alignment before creating `&mut FOwnerEx`.
    let owner_bad = unsafe { fcntl_arg(F_GETOWN_EX as c_int, bad_addr) };
    assert!(matches!(owner_bad, FcntlArg::OwnerEx(_, None)));
    // UNSAFE(slice): misaligned pointer is rejected before dereference.
    #[allow(unsafe_code)]
    // SAFETY: `fcntl_arg` checks alignment before creating `&mut u64`.
    let hint_bad = unsafe { fcntl_arg(FcntlHint::GetRwHint.code() as c_int, bad_addr) };
    assert!(matches!(hint_bad, FcntlArg::Hint(_, None)));
    // UNSAFE(slice): aligned test buffer has room for `Flock`, `FOwnerEx`, and `u64`.
    #[allow(unsafe_code)]
    // SAFETY: `ok_addr` is 8-aligned and points to 128 initialized bytes.
    let lock_ok = unsafe { fcntl_arg(FcntlLock::GetLk.code() as c_int, ok_addr) };
    assert!(matches!(lock_ok, FcntlArg::Lock(_, Some(_))));
    // UNSAFE(slice): aligned test buffer has room for `u64`.
    #[allow(unsafe_code)]
    // SAFETY: `ok_addr` is 8-aligned and points to 128 initialized bytes.
    let hint_ok = unsafe { fcntl_arg(FcntlHint::GetRwHint.code() as c_int, ok_addr) };
    assert!(matches!(hint_ok, FcntlArg::Hint(_, Some(_))));

    // Sibling helpers reject misaligned pointers as well.
    // UNSAFE(slice): misaligned pointer is rejected before dereference.
    #[allow(unsafe_code)]
    // SAFETY: `fe_arg` checks alignment before creating `&u64`.
    let fe_bad = unsafe { fe_arg(unaligned_1.cast::<u64>()) };
    assert!(matches!(fe_bad, FeArg::Null));
    assert!(with_errno_cell(unaligned_1.cast::<i32>(), |_| ()).is_none());
    assert!(with_fresh::<i32, _>(unaligned_1.cast(), 1, |_| ()).is_none());
    assert!(with_fresh_value::<u64, _>(unaligned_1.cast(), 7, |_| ()).is_none());
    // UNSAFE(slice): misaligned pointer is rejected before dereference.
    #[allow(unsafe_code)]
    // SAFETY: `argv` checks alignment before reading.
    let argv_bad = unsafe { argv(unaligned_1.cast::<*mut i8>()) };
    assert_eq!(argv_bad, Err(Errno::EFAULT));
    // UNSAFE(slice): misaligned address returns empty slice.
    #[allow(unsafe_code)]
    // SAFETY: `words_at` checks 8-byte alignment before creating a slice.
    let words_bad = unsafe { words_at(bad_addr, 1) };
    assert!(words_bad.is_empty());
}

#[test]
fn move_regions_i32_overlap_aligned_and_misaligned_offsets() {
    // Clauses: no spec clause (move_regions<i32> overlap soundness without aliasing &mut or offset truncation).
    let orig: [u8; 256] = core::array::from_fn(|i| (i * 13 + 5) as u8);
    // Exercise both small (< 128 B) and large (>= 128 B) unit counts, with aligned (0, +/-4, +/-8)
    // and misaligned (+/-1, +/-2, +/-3, +/-6) byte deltas in both overlap directions.
    for n in [1usize, 5, 17, 40] {
        let bytes = n * size_of::<i32>();
        for delta in [-8isize, -6, -4, -3, -2, -1, 0, 1, 2, 3, 4, 6, 8] {
            let s_off = 32usize;
            let d_off = (s_off as isize + delta) as usize;
            let mut buf = orig;
            let mut want = orig;
            want.copy_within(s_off..s_off + bytes, d_off);
            let base = buf.as_mut_ptr();
            // UNSAFE(slice): both overlapping ranges lie inside `buf`.
            #[allow(unsafe_code)]
            // SAFETY: `s_off + bytes <= 256` and `d_off + bytes <= 256`.
            let moved = unsafe {
                move_regions(
                    base.wrapping_add(d_off).cast(),
                    base.wrapping_add(s_off).cast_const().cast(),
                    n,
                    bytes,
                )
            };
            assert_eq!(moved, n, "n {n} delta {delta}");
            assert_eq!(buf, want, "n {n} delta {delta}");
        }
    }
}

#[test]
fn buf_uninit_and_fill_uninit_write_without_reading_uninit() {
    // Clauses: no spec clause (write-only MaybeUninit<u8> / MaybeUninit<i32> helpers).
    let mut raw = [MaybeUninit::<u8>::uninit(); 300];
    for len in [0usize, 1, 7, 16, 64, 128, 129, 300] {
        // UNSAFE(slice): `raw` is writable for `len` bytes.
        #[allow(unsafe_code)]
        // SAFETY: `len <= raw.len()`.
        let dst = unsafe { buf_uninit(raw.as_mut_ptr().cast(), len) }.unwrap();
        fill_uninit(dst, 0x5c);
        for slot in &raw[..len] {
            // UNSAFE(slice): `fill_uninit` initialized every byte in `..len`.
            #[allow(unsafe_code)]
            // SAFETY: initialized by `fill_uninit` above.
            let v = unsafe { slot.assume_init() };
            assert_eq!(v, 0x5c, "len {len}");
        }
    }
    // UNSAFE(slice): testing NULL checks on `buf_uninit`.
    #[allow(unsafe_code)]
    // SAFETY: NULL with 0 returns empty; NULL with 1 returns EFAULT.
    let r0 = unsafe { buf_uninit(core::ptr::null_mut(), 0) };
    assert!(r0.is_ok_and(|s| s.is_empty()));
    // UNSAFE(slice): testing NULL check on `buf_uninit`.
    #[allow(unsafe_code)]
    // SAFETY: NULL with non-zero length is rejected before dereference.
    let r1 = unsafe { buf_uninit(core::ptr::null_mut(), 1) };
    assert!(r1.is_err());

    let mut wraw = [MaybeUninit::<i32>::uninit(); 8];
    // UNSAFE(slice): `wraw` is aligned and writable for 8 `i32` units.
    #[allow(unsafe_code)]
    // SAFETY: aligned and writable for 8 units.
    let wdst = unsafe { buf_w_uninit(wraw.as_mut_ptr().cast(), 8) }.unwrap();
    fill_w_uninit(wdst, -42);
    for slot in &wraw {
        // UNSAFE(slice): `fill_w_uninit` initialized every unit.
        #[allow(unsafe_code)]
        // SAFETY: initialized by `fill_w_uninit` above.
        let v = unsafe { slot.assume_init() };
        assert_eq!(v, -42);
    }
}

#[test]
fn bounded_scope_helpers_enforce_null_alignment_size_and_overlap() {
    // Clauses: no spec clause (bounded-lifetime boundary view helpers).
    use core::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering::Relaxed};

    // `spans_disjoint`: pure span arithmetic (empty, adjacent, overlapping, overflow).
    assert!(spans_disjoint(100, 0, 100, 16));
    assert!(spans_disjoint(100, 16, 116, 16));
    assert!(spans_disjoint(116, 16, 100, 16));
    assert!(!spans_disjoint(100, 16, 100, 16));
    assert!(!spans_disjoint(100, 16, 108, 16));
    assert!(!spans_disjoint(108, 16, 100, 16));
    assert!(!spans_disjoint(usize::MAX, 4, 16, 4));

    // `with_fresh`: null, zero-len, misaligned, oversized rejected; valid slice mutated.
    let mut fresh_buf = [0u32; 4];
    assert!(with_fresh::<u32, _>(core::ptr::null_mut(), 4, |_| ()).is_none());
    assert!(with_fresh::<u32, _>(fresh_buf.as_mut_ptr().cast(), 0, |_| ()).is_none());
    assert!(with_fresh::<u32, _>(fresh_buf.as_mut_ptr().cast(), usize::MAX, |_| ()).is_none());
    let mis_u32 = (fresh_buf.as_mut_ptr().expose_provenance()).wrapping_add(1);
    assert!(with_fresh::<u32, _>(core::ptr::with_exposed_provenance_mut(mis_u32), 1, |_| ()).is_none());
    assert_eq!(
        with_fresh::<u32, _>(fresh_buf.as_mut_ptr().cast(), 4, |s| {
            s[0] = 11;
            s[3] = 44;
            s.len()
        }),
        Some(4)
    );
    assert_eq!(fresh_buf, [11, 0, 0, 44]);

    // `with_fresh_value`: null/misaligned rejected; valid value initialized and mutated.
    let mut val_slot = 0u64;
    assert!(with_fresh_value::<u64, _>(core::ptr::null_mut(), 7, |_| ()).is_none());
    let val_addr = core::ptr::from_mut(&mut val_slot).expose_provenance();
    assert!(with_fresh_value::<u64, _>(core::ptr::with_exposed_provenance_mut(val_addr.wrapping_add(1)), 7, |_| ()).is_none());
    assert_eq!(
        with_fresh_value::<u64, _>(core::ptr::from_mut(&mut val_slot).cast(), 99, |v| {
            *v += 1;
            *v
        }),
        Some(100)
    );
    assert_eq!(val_slot, 100);

    // `with_errno_cell`: null/misaligned rejected; aligned cell updated atomically.
    let mut ec = AtomicI32::new(0);
    let ec_ptr = core::ptr::from_mut(&mut ec).cast::<i32>();
    assert!(with_errno_cell(core::ptr::null_mut(), |_| ()).is_none());
    assert!(with_errno_cell(core::ptr::with_exposed_provenance_mut(ec_ptr.expose_provenance().wrapping_add(1)), |_| ()).is_none());
    with_errno_cell(ec_ptr, |c| c.store(22, Relaxed)).unwrap();
    assert_eq!(with_errno_cell(ec_ptr, |c| c.load(Relaxed)), Some(22));

    // `with_own_record`: null, misaligned, too-small len rejected; valid splits record & tail.
    let mut rec_buf = [0u64; 3];
    let rec_addr = rec_buf.as_mut_ptr().expose_provenance();
    assert!(with_own_record::<u64, _>(0, 24, |_, _, _| ()).is_none());
    assert!(with_own_record::<u64, _>(rec_addr.wrapping_add(1), 16, |_, _, _| ()).is_none());
    assert!(with_own_record::<u64, _>(rec_addr, size_of::<u64>() - 1, |_, _, _| ()).is_none());
    assert!(with_own_record::<u64, _>(usize::MAX - 15, 32, |_, _, _| ()).is_none());
    let tail_addr = with_own_record::<u64, _>(rec_addr, 24, |head, tail, after| {
        *head = 0x1234_5678;
        assert_eq!(tail.len(), 16);
        tail[0] = 0xab;
        tail[15] = 0xcd;
        after
    })
    .unwrap();
    assert_eq!(tail_addr, rec_addr + 8);
    assert_eq!(rec_buf[0], 0x1234_5678);

    // `with_own_bytes`, `with_out_bytes`, `with_mapped_bytes`.
    let mut bytes_buf = [1u8, 2, 3, 4];
    let b_addr = bytes_buf.as_mut_ptr().expose_provenance();
    assert!(with_own_bytes(0, 4, |_| ()).is_none());
    assert!(with_own_bytes(b_addr, usize::MAX, |_| ()).is_none());
    with_own_bytes(b_addr, 4, |b| b[2] = 99).unwrap();
    assert_eq!(bytes_buf[2], 99);
    assert_eq!(with_out_bytes(0, 4, |b| b.len()), 0);
    assert_eq!(with_out_bytes(b_addr, usize::MAX, |b| b.len()), 0);
    with_out_bytes(b_addr, 4, |b| b[0] = 77);
    assert_eq!(with_mapped_bytes(0, 4, |b| b.len()), 0);
    assert_eq!(with_mapped_bytes(b_addr, 4, |b| [b[0], b[2]]), [77, 99]);

    // `with_regoff_pair`: null, misaligned, identical, and partial-overlap spans rejected.
    let mut regs = [0i32; 8];
    let r0 = regs.as_mut_ptr().expose_provenance();
    let r1_overlap = r0.wrapping_add(4); // overlaps [r0, r0 + 16)
    let r4_disjoint = r0.wrapping_add(16);
    assert!(with_regoff_pair(0, r4_disjoint, 4, |_, _| ()).is_none());
    assert!(with_regoff_pair(r0, 0, 4, |_, _| ()).is_none());
    assert!(with_regoff_pair(r0.wrapping_add(1), r4_disjoint, 4, |_, _| ()).is_none());
    assert!(with_regoff_pair(r0, r0, 4, |_, _| ()).is_none());
    assert!(with_regoff_pair(r0, r1_overlap, 4, |_, _| ()).is_none());
    assert!(with_regoff_pair(r1_overlap, r0, 4, |_, _| ()).is_none());
    with_regoff_pair(r0, r4_disjoint, 4, |s, e| {
        s.copy_from_slice(&[1, 2, 3, 4]);
        e.copy_from_slice(&[5, 6, 7, 8]);
    })
    .unwrap();
    assert_eq!(regs, [1, 2, 3, 4, 5, 6, 7, 8]);

    // `own_array_quad`: rejects any overlapping pair and writes disjoint quad cleanly.
    let mut q0 = [0u32; 4];
    let mut q1 = [0u64; 4];
    let mut q2 = [0i32; 4];
    let mut q3 = [0usize; 4];
    let a0 = q0.as_mut_ptr().expose_provenance();
    let a1 = q1.as_mut_ptr().expose_provenance();
    let a2 = q2.as_mut_ptr().expose_provenance();
    let a3 = q3.as_mut_ptr().expose_provenance();
    crate::users::with_scratch_claim(|claim| {
        let claim = claim.unwrap();
        assert!(own_array_quad::<u32, u64, i32, usize>(claim, (a0, 4), (a0, 2), (a2, 4), (a3, 4)).is_none());
        assert!(own_array_quad::<u32, u64, i32, usize>(claim, (a0, 4), (a1, 4), (a2, 4), (a2.wrapping_add(8), 1)).is_none());
        let (s0, s1, s2, s3) = own_array_quad::<u32, u64, i32, usize>(claim, (a0, 4), (a1, 4), (a2, 4), (a3, 4)).unwrap();
        s0[0] = 10;
        s1[1] = 20;
        s2[2] = -30;
        s3[3] = 40;
    });
    assert_eq!((q0[0], q1[1], q2[2], q3[3]), (10, 20, -30, 40));

    // `with_result_vector` & `with_alt_dirent`.
    let vec_words = [101u64, 202];
    let va = vec_words.as_ptr().expose_provenance();
    assert!(with_result_vector(0, 2, |_| ()).is_none());
    assert!(with_result_vector(va.wrapping_add(1), 2, |_| ()).is_none());
    assert_eq!(with_result_vector(va, 2, |w| [w[0], w[1]]), Some([101, 202]));
    assert!(with_alt_dirent(0, |_, _| ()).is_none());
    let mut dent = [0u8; 32];
    dent[18] = 4; // DT_DIR
    dent[19..24].copy_from_slice(b"test\0");
    assert_eq!(
        with_alt_dirent(dent.as_ptr().expose_provenance(), |k, n| (k, n.to_vec())),
        Some((4, b"test".to_vec()))
    );

    // Scoped views: `named_bytes`, `named_words`, `ring_words`, `env_table_words`, `old_cond_block`.
    let words64 = [AtomicUsize::new(7), AtomicUsize::new(9)];
    let w64a = words64.as_ptr().expose_provenance();
    let words32 = [AtomicU32::new(3), AtomicU32::new(5)];
    let w32a = words32.as_ptr().expose_provenance();
    with_scope(|scope| {
        assert!(named_bytes(scope, 0, 4).is_none());
        assert_eq!(named_bytes(scope, b_addr, 4), Some(&[77, 2, 99, 4][..]));
        assert!(named_words(scope, w64a.wrapping_add(1), 2).is_none());
        assert_eq!(named_words(scope, w64a, 2).unwrap()[1].load(Relaxed), 9);
        assert!(ring_words(scope, w32a.wrapping_add(2), 2).is_none());
        assert_eq!(ring_words(scope, w32a, 2).unwrap()[0].load(Relaxed), 3);
        assert!(env_table_words(scope, w64a.wrapping_add(1), 2).is_empty());
        assert_eq!(env_table_words(scope, w64a, 2)[0].load(Relaxed), 7);
        assert!(old_cond_block(scope, w32a.wrapping_add(2), 2).is_err());
        assert!(old_cond_block(scope, w32a, usize::MAX).is_err());
        let (refs, cv) = old_cond_block(scope, w32a, 2).unwrap();
        assert_eq!((refs.load(Relaxed), cv[0].load(Relaxed)), (5, 3));

        let mut cstr = *b"abc\0";
        let caddr = cstr.as_ptr().expose_provenance();
        assert_eq!(process_text(scope, 0), b"");
        assert_eq!(process_text(scope, caddr), b"abc");
        assert_eq!(session_text(scope, 0), b"");
        assert_eq!(session_text(scope, caddr), b"abc");
        assert_eq!(caller_text(scope, 0), b"");
        assert_eq!(caller_text(scope, caddr), b"abc");
        assert_eq!(with_caller_text_mut(0, |s| s.len()), 0);
        let maddr = cstr.as_mut_ptr().expose_provenance();
        assert_eq!(
            with_caller_text_mut(maddr, |s| {
                s[0] = b'Z';
                s.len()
            }),
            3
        );
        assert_eq!(&cstr, b"Zbc\0");
    });
}
