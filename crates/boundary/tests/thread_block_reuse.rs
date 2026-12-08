//! A thread created in an ended thread's mapping (THREAD-SMALL-PARITY): the new thread's block
//! starts with its own locale state, never the ended thread's. Run on the host's glibc (the
//! reference) and on libniji's `libc.so.6` under libniji's `ld.so`, where the stack cache gives
//! the second thread the first one's mapping (checked: the case is reached).
// ARCH(x86_64): the products are built for x86-64.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "../../core/tests/support/skip_note.rs"]
mod skip_note;
mod products;

#[path = "../../core/tests/support/scratch.rs"]
mod scratch;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The first thread selects `C.UTF-8` with `uselocale` (its class words then name that locale's
/// tables: `wclass`, `view`, the ctype words) and ends; the second, created after the join with
/// the same attributes, reports its locale state.
const PROG: &str = r#"
#define _GNU_SOURCE
#include <locale.h>
#include <pthread.h>
#include <stdio.h>
#include <wctype.h>
static pthread_t ids[2];
static int alpha[2], upper[2], global[2], cls[2];
static void *run(void *arg) {
  int k = (int)(long)arg;
  ids[k] = pthread_self();
  if (k == 0) {
    locale_t u = newlocale(LC_CTYPE_MASK, "C.UTF-8", (locale_t)0);
    if (!u || !uselocale(u)) return (void *)1;
  }
  global[k] = uselocale((locale_t)0) == LC_GLOBAL_LOCALE;
  alpha[k] = iswalpha(0xe9) != 0;
  cls[k] = iswctype(0x3b1, wctype("lower")) != 0;
  upper[k] = (int)towupper(0xe9);
  return 0;
}
int main(void) {
  for (long k = 0; k < 2; k++) {
    pthread_t t; void *r = 0;
    if (pthread_create(&t, 0, run, (void *)k) || pthread_join(t, &r) || r) return 2;
  }
  printf("reused %d\n", pthread_equal(ids[0], ids[1]) != 0);
  for (int k = 0; k < 2; k++)
    printf("thread %d: global %d alpha %d lower-alpha %d towupper %x\n", k, global[k], alpha[k], cls[k], upper[k]);
  return 0;
}
"#;

/// What both threads must report: the first in `C.UTF-8` (é a letter, its upper case É, α lower
/// case), the second in the global "C" locale with none of that.
const WANT: [&str; 2] = ["thread 0: global 0 alpha 1 lower-alpha 1 towupper c9", "thread 1: global 1 alpha 0 lower-alpha 0 towupper e9"];

fn run(dir: &Path, link: &[&str]) -> String {
    std::fs::write(dir.join("reuse.c"), PROG).unwrap();
    let mut args = vec!["-O1", "reuse.c", "-o", "reuse"];
    args.extend(link);
    let o = Command::new("cc").current_dir(dir).args(&args).output().expect("cc");
    assert!(o.status.success(), "cc {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    let o = Command::new(dir.join("reuse")).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert_eq!(o.status.code(), Some(0), "{out} {}", String::from_utf8_lossy(&o.stderr));
    out
}

fn scratch(what: &str) -> PathBuf {
    let d = crate::scratch::base().join(format!("{what}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// s22_1_c_1 (thread creation), s7_3_c_4 (`uselocale` sets the calling thread's locale only), D-5.5 (a new thread uses the global locale, whatever its
/// creator or the mapping's earlier thread used), D-5.11 (the class tests read `wclass` with no
/// further check, so a reused block must not carry the ended thread's table): a thread made in
/// an ended thread's mapping reports the global locale, and `iswalpha`, `iswctype` and
/// `towupper` answer for it; the ended thread had selected `C.UTF-8`.
#[test]
fn a_thread_in_a_reused_mapping_starts_in_the_global_locale() {
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler; a reused thread block's locale state not checked");
        return;
    }
    let host = scratch("niji-block-reuse-host");
    let out = run(&host, &["-pthread"]);
    for w in WANT {
        assert!(out.contains(w), "on the reference, want {w:?}: {out}");
    }
    let own = scratch("niji-block-reuse");
    let (ld, libc) = products::niji_link_script(&own);
    let interp = format!("-Wl,--dynamic-linker={}", ld.display());
    let out = run(&own, &["-nodefaultlibs", &interp, libc.to_str().unwrap(), "-lgcc"]);
    assert!(out.contains("reused 1"), "the second thread did not get the first one's mapping: the case is not reached: {out}");
    for w in WANT {
        assert!(out.contains(w), "on libniji, want {w:?}: {out}");
    }
    let _ = std::fs::remove_dir_all(&host);
    let _ = std::fs::remove_dir_all(&own);
}
