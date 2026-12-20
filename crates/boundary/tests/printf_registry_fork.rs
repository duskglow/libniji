//! Fork-child reset of the printf extension registry lock (spec §12.11; D-12.8).
//!
//! Kept outside `crates/boundary/src/fork.rs` so `fork` does not name
//! `niji_legacy::printf_registry` (which `fork` resets indirectly via `stdio::free_gone_holders`).

#![allow(clippy::expect_used, reason = "test assertions")]

use core::sync::atomic::{AtomicBool, Ordering::SeqCst};

use niji_boundary::fork;
use niji_boundary::sys::CSys;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::SIGKILL;

fn wait_flag(flag: &AtomicBool) -> bool {
    for _ in 0..5000 {
        if flag.load(SeqCst) {
            return true;
        }
        std::thread::sleep(core::time::Duration::from_millis(1));
    }
    flag.load(SeqCst)
}

fn reap_with_guard(pid: i32) -> (i32, i32) {
    for _ in 0..5000 {
        match CSys.wait4(pid, 1, None) {
            Ok((got, st)) if got == pid => return (st.wrapping_shr(8) & 0xff, st & 0x7f),
            Ok(_) => std::thread::sleep(core::time::Duration::from_millis(2)),
            Err(niji_kernel::errno::Errno::EINTR) => continue,
            Err(_) => break,
        }
    }
    let _ = CSys.kill(pid, SIGKILL);
    let (_, st) = CSys.wait4(pid, 0, None).unwrap_or((0, 0x7f));
    (st.wrapping_shr(8) & 0xff, st & 0x7f)
}

/// Clauses: s18_2_c_1_3, s18_2_c_2 (D-22.38): fork and `_Fork` children never deadlock on
/// `printf_registry::LOCK` held by a vanished thread.
#[test]
fn fork_child_resets_printf_registry_lock() {
    niji_rt::thread::mode::leave();
    let held = std::sync::Arc::new(AtomicBool::new(false));
    let release = std::sync::Arc::new(AtomicBool::new(false));
    let (h, rel) = (held.clone(), release.clone());
    let t_pr = std::thread::spawn(move || {
        let _g = niji_legacy::printf_registry::LOCK.lock();
        h.store(true, SeqCst);
        while !rel.load(SeqCst) {
            std::thread::sleep(core::time::Duration::from_millis(1));
        }
    });
    assert!(wait_flag(&held), "t_pr did not acquire printf_registry::LOCK");
    for raw in [true, false] {
        let pid = if raw { fork::fork_raw() } else { fork::fork() }.expect("fork");
        if pid == 0 {
            if niji_legacy::printf_registry::LOCK.is_locked() {
                CSys.exit_group(1);
            }
            let ok = niji_legacy::printf_registry::register_type(0x1000).is_ok();
            CSys.exit_group(if ok { 0 } else { 2 });
        }
        assert_eq!(reap_with_guard(pid), (0, 0), "printf_registry lock in child (raw={raw})");
    }
    release.store(true, SeqCst);
    t_pr.join().expect("t_pr");
}
