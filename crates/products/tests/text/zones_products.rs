//! Broken-down time and time zones end to end (spec §23.5-23.6; D-23.4 to D-23.6):
//! `tests/oracle/zones_diff.c` built
//! against the host C library and statically against libniji's products, run with the same
//! `LOCPATH`; the outputs must be identical line by line, except the recorded differences in
//! [`KNOWN`]. Needs the products (`cargo xtask so`), a C compiler and `localedef`; without the
//! latter two the test says so and passes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, missing_docs)]
#[path = "../../../core/tests/support/skip_note.rs"]
mod skip_note;

#[path = "../../../core/tests/support/timeout.rs"]
mod timeout;
#[path = "../../../core/tests/support/oracle.rs"]
mod oracle;
use oracle::root;
use std::path::Path;
use std::process::Command;

fn ensure_locale(dir: &Path, name: &str) -> bool {
    if dir.join(name).join("LC_COLLATE").exists() {
        return true;
    }
    let Some((lang, charset)) = name.split_once('.') else { return false };
    oracle::locale(&dir.join(name), lang, charset, "LC_COLLATE")
}

fn build(out: &Path, niji: bool) -> bool {
    oracle::build_pair("crates/core/tests/oracle/zones_diff.c").build(out, niji)
}

// Why each recorded difference is kept (libniji's choice where glibc's behaviour is an artifact or
// departs from the spec; D-23.5, D-23.6).
const FIRST: &str = "mktime, tm_isdst=-1, repeated hour: glibc's choice depends on the previous mktime call of the process (the first call, east of UTC, takes the later occurrence; later calls follow the previous result's offset); libniji always takes the first occurrence";
const BEFORE_1970: &str = "a POSIX rule is an annual rule without a first year: libniji applies it in every year; glibc keeps the state of 1970 for every earlier time (so New Zealand's July 1950 is daylight time)";
const DATE: &str = "a rule date outside the POSIX ranges (month 1-12, week 1-5, Jn 1-365, n 0-365) is not valid: libniji uses the default date (M3.2.0); glibc computes odd transitions from it";
const OFFSET: &str = "a standard offset beyond 24 hours is not valid POSIX (hh 0-24): libniji treats the TZ value as invalid (UTC named AAA); glibc clamps it to 24 hours";
const ASCTIME: &str = "asctime's text is the fixed 26-byte layout (spec 23.5): wider fields are EOVERFLOW for asctime as for asctime_r; glibc prints them into a larger static buffer";
const ERRNO: &str = "glibc sets errno to EOVERFLOW on this success (errno is written only on failure, X3) and, for Lord Howe, reads standard time with a historical offset (+10:00); libniji uses the nearest standard offset (+10:30)";

/// Lines that differ from the reference by decision: text the line starts with, the section it
/// is under (`*` any), whether the entry also covers the `  normalized:` line that follows (the
/// `struct tm` of the same call), and why. A recorded difference that is no longer seen (in the
/// line or the line it covers) fails the test.
const KNOWN: [(&str, &str, bool, &str); 45] = [
    ("asctime mday 123 hour 100:", "asctime", false, ASCTIME),
    ("transition 0 wall+-899s isdst=-1:", "TZ=Australia/Lord_Howe", true, FIRST),
    ("mktime year INT_MAX:", "TZ=Australia/Lord_Howe", false, ERRNO),
    ("transition 0 wall+-1799s isdst=-1:", "TZ=Africa/Casablanca", true, FIRST),
    ("1850-07-15T12Z:", "TZ=EST5EDT,M3.2.0,M11.1.0", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=EST5EDT,M3.2.0,M11.1.0", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=EST5EDT,M3.2.0,M11.1.0", false, BEFORE_1970),
    ("1850-07-15T12Z:", "TZ=CET-1CEST,M3.5.0,M10.5.0/3", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=CET-1CEST,M3.5.0,M10.5.0/3", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=CET-1CEST,M3.5.0,M10.5.0/3", false, BEFORE_1970),
    ("1850-07-15T12Z:", "TZ=NZST-12NZDT,M9.5.0,M4.1.0/3", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=NZST-12NZDT,M9.5.0,M4.1.0/3", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=NZST-12NZDT,M9.5.0,M4.1.0/3", false, BEFORE_1970),
    ("transition 0 wall+-1799s isdst=-1:", "TZ=NZST-12NZDT,M9.5.0,M4.1.0/3", true, FIRST),
    ("mktime year INT_MAX:", "TZ=NZST-12NZDT,M9.5.0,M4.1.0/3", false, ERRNO),
    ("1850-07-15T12Z:", "TZ=<-03>3<-02>,M3.5.0/-2,M10.5.0/-1", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=<-03>3<-02>,M3.5.0/-2,M10.5.0/-1", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=<-03>3<-02>,M3.5.0/-2,M10.5.0/-1", false, BEFORE_1970),
    ("1850-07-15T12Z:", "TZ=AAA3BBB,J60/2,J300/2", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=AAA3BBB,J60/2,J300/2", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=AAA3BBB,J60/2,J300/2", false, BEFORE_1970),
    ("1850-07-15T12Z:", "TZ=AAA3BBB,59/2,299/2", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=AAA3BBB,59/2,299/2", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=AAA3BBB,59/2,299/2", false, BEFORE_1970),
    ("1850-07-15T12Z:", "TZ=AAA3BBB,M3.2.0/-1,M11.1.0/26", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=AAA3BBB,M3.2.0/-1,M11.1.0/26", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=AAA3BBB,M3.2.0/-1,M11.1.0/26", false, BEFORE_1970),
    ("1850-07-15T12Z:", "TZ=AAA3BBB,M3.2.0/167,M11.1.0/-167", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=AAA3BBB,M3.2.0/167,M11.1.0/-167", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=AAA3BBB,M3.2.0/167,M11.1.0/-167", false, BEFORE_1970),
    ("1850-07-15T12Z:", "TZ=AAA3BBB2,M3.2.0,M11.1.0", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=AAA3BBB2,M3.2.0,M11.1.0", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=AAA3BBB2,M3.2.0,M11.1.0", false, BEFORE_1970),
    ("1850-07-15T12Z:", "TZ=AAA3BBB-1:30,M3.2.0,M11.1.0", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=AAA3BBB-1:30,M3.2.0,M11.1.0", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=AAA3BBB-1:30,M3.2.0,M11.1.0", false, BEFORE_1970),
    ("", "TZ=AAA-25", false, OFFSET),
    ("", "TZ=AAA25", false, OFFSET),
    ("", "TZ=AAA3BBB,M13.1.0,M11.1.0", false, DATE),
    ("", "TZ=AAA3BBB,M3.6.0,M11.1.0", false, DATE),
    ("", "TZ=AAA3BBB,J0/2,J300/2", false, DATE),
    ("", "TZ=AAA3BBB,366/2,J300/2", false, DATE),
    ("1850-07-15T12Z:", "TZ=AAA3BBB,M3.2.0", false, BEFORE_1970),
    ("1900-07-15T12Z:", "TZ=AAA3BBB,M3.2.0", false, BEFORE_1970),
    ("1950-07-15T12Z:", "TZ=AAA3BBB,M3.2.0", false, BEFORE_1970),
];

#[test]
fn zones_equal_the_reference() {
    // Clauses: s23_5_c_0, s23_5_c_1, s23_5_c_2, s23_5_c_3, s23_5_c_4, s23_5_c_5, s23_5_c_6, s23_5_g_0, s23_5_f_1,
    // s23_5_f_2, s23_5_f_3, s23_6_c_0, s23_6_c_1, s23_6_c_2, s23_6_c_3, s23_6_g_0 (D-23.4 to D-23.6).
    let r = root();
    assert!(r.join("target/niji/libc.a").exists(), "the products are missing: run `cargo xtask so`");
    let locales = r.join("target/test-locales");
    std::fs::create_dir_all(&locales).unwrap();
    if !["en_US.UTF-8", "de_DE.UTF-8"].iter().all(|n| ensure_locale(&locales, n)) {
        skip_note::skipped("skipped: no localedef");
        return;
    }
    let dir = r.join("target/test-oracles");
    std::fs::create_dir_all(&dir).unwrap();
    let (host, ours) = (dir.join("zones_diff_host"), dir.join("zones_diff_niji"));
    // Without a C compiler the test cannot run; with one, the program must build.
    if skip_note::missing("cc") {
        skip_note::skipped("skipped: no C compiler");
        return;
    }
    assert!(build(&host, false), "zones_diff.c does not build against the host C library");
    assert!(build(&ours, true), "zones_diff.c does not link against the products");
    let run = |exe: &Path| -> String {
        // A hang (a timer that never fires) fails the test instead of stopping it.
        let o = Command::new("timeout").arg(timeout::secs(120)).arg(exe).env_clear().env("LOCPATH", &locales).output().unwrap();
        assert!(o.status.success(), "{} failed: {:?}", exe.display(), o.status);
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let (want, got) = (run(&host), run(&ours));
    let (mut diffs, mut locale, mut seen) = (0, String::from("C"), [false; KNOWN.len()]);
    let (wl, gl): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    let mut covered = None;
    for (k, (w, g)) in wl.iter().zip(gl.iter()).enumerate() {
        if let Some(rest) = w.strip_prefix("== ") {
            locale = rest.to_string();
        }
        if covered == Some(k) {
            continue;
        }
        let known = KNOWN.iter().position(|(needle, l, _, _)| (*l == "*" || *l == locale) && w.starts_with(needle));
        if let Some(i) = known {
            let mut differs = w != g;
            if KNOWN[i].2 && wl.get(k + 1).is_some_and(|n| n.starts_with("  normalized:")) {
                covered = Some(k + 1);
                differs |= wl.get(k + 1) != gl.get(k + 1);
            }
            if differs {
                seen[i] = true;
                eprintln!("recorded difference ({}), {locale}:\n  glibc  {w}\n  niji {g}", KNOWN[i].3);
            }
            continue;
        }
        if w != g {
            diffs += 1;
            if diffs <= 40 {
                eprintln!("line {} ({locale}):\n  glibc  {}\n  niji {}", k + 1, &w[..w.len().min(400)], &g[..g.len().min(400)]);
            }
        }
    }
    assert_eq!(want.lines().count(), got.lines().count(), "line counts differ");
    assert_eq!(diffs, 0, "lines that differ from the reference");
    for (i, s) in seen.iter().enumerate() {
        assert!(s, "recorded difference no longer seen: {:?}", KNOWN[i]);
    }
}

const TM_PADDING_C: &str = r#"#define _GNU_SOURCE
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static int check_pad(const char *tag, const struct tm *p, unsigned char fill) {
    const unsigned char *b = (const unsigned char *)p;
    size_t start = offsetof(struct tm, tm_isdst) + sizeof(p->tm_isdst);
    size_t end = offsetof(struct tm, tm_gmtoff);
    if (start != 36 || end != 40) {
        fprintf(stderr, "%s: unexpected padding range %zu..%zu\n", tag, start, end);
        return 1;
    }
    for (size_t i = start; i < end; i++) {
        if (b[i] != fill) {
            fprintf(stderr, "%s: pad[%zu]=0x%02x want 0x%02x\n", tag, i, b[i], fill);
            return 1;
        }
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    time_t t = 1700000000;
    char *tz_e = malloc(16), *tz_w = malloc(16);
    if (!tz_e || !tz_w) return 3;
    strcpy(tz_e, "TZ=GMT-5");
    strcpy(tz_w, "TZ=GMT+5");

    /* Exact Perl Configure d_localtime_r_needs_tzset sequence under -Wl,-z,lazy:
       first localtime_r runs through the lazy PLT trampoline, second does not. */
    struct tm tm_e, tm_w;
    memset(&tm_e, 0, sizeof tm_e);
    memset(&tm_w, 0, sizeof tm_w);
    putenv(tz_e);
    if (!localtime_r(&t, &tm_e)) return 4;
    putenv(tz_w);
    if (!localtime_r(&t, &tm_w)) return 5;
    if (check_pad("localtime_r e", &tm_e, 0)) return 6;
    if (check_pad("localtime_r w", &tm_w, 0)) return 7;
    if (memcmp(&tm_e, &tm_w, sizeof(struct tm)) != 0) {
        fprintf(stderr, "localtime_r without tzset differed under memcmp\n");
        return 8;
    }

    const unsigned char fills[2] = { 0x00, 0x5a };
    for (int fi = 0; fi < 2; fi++) {
        unsigned char fill = fills[fi];
        struct tm g;
        memset(&g, fill, sizeof g);
        if (!gmtime_r(&t, &g) || check_pad("gmtime_r", &g, fill)) return 10 + fi;

        struct tm m;
        memset(&m, fill, sizeof m);
        m.tm_sec = 0; m.tm_min = 0; m.tm_hour = 0;
        m.tm_mday = 15; m.tm_mon = 5; m.tm_year = 124;
        m.tm_wday = 0; m.tm_yday = 0; m.tm_isdst = -1;
        m.tm_gmtoff = 0; m.tm_zone = NULL;
        if (mktime(&m) == (time_t)-1 || check_pad("mktime", &m, fill)) return 20 + fi;

        struct tm u;
        memset(&u, fill, sizeof u);
        u.tm_sec = 0; u.tm_min = 0; u.tm_hour = 0;
        u.tm_mday = 15; u.tm_mon = 5; u.tm_year = 124;
        u.tm_wday = 0; u.tm_yday = 0; u.tm_isdst = 0;
        u.tm_gmtoff = 0; u.tm_zone = NULL;
        if (timegm(&u) == (time_t)-1 || check_pad("timegm", &u, fill)) return 30 + fi;

        setenv("DATEMSK", argv[1], 1);
        struct tm gd;
        memset(&gd, fill, sizeof gd);
        if (getdate_r("2024-06-15", &gd) != 0 || check_pad("getdate_r", &gd, fill)) return 40 + fi;
    }
    free(tz_e);
    free(tz_w);
    return 0;
}
"#;

/// s23_5_c_2, s23_5_c_3: `localtime_r`, `gmtime_r`, `mktime`, `timegm`, and `getdate_r` write
/// `struct tm` fields individually without clobbering the 4 bytes of alignment padding between
/// `tm_isdst` and `tm_gmtoff`, including across lazy PLT resolution (`-Wl,-z,lazy`) where call 1
/// and call 2 arrive with different stack contents (Perl's `d_localtime_r_needs_tzset` probe).
#[test]
fn s23_5_c_2_time_writers_preserve_alignment_padding() {
    let r = root();
    let libdir = r.join("target/niji");
    let ld = libdir.join("ld-linux-x86-64.so.2");
    assert!(libdir.join("libc.so.6").exists() && ld.exists(), "the products are missing: run `cargo xtask so`");
    if !Command::new("cc").arg("--version").output().is_ok_and(|o| o.status.success()) {
        skip_note::skipped("skipped: no C compiler; struct tm padding preservation not checked");
        return;
    }
    let dir = r.join("target/test-oracles/tm-padding");
    std::fs::create_dir_all(&dir).unwrap();
    let c_src = dir.join("tm_padding.c");
    let exe = dir.join("tm_padding");
    let datemsk = dir.join("datemsk");
    std::fs::write(&c_src, TM_PADDING_C).unwrap();
    std::fs::write(&datemsk, "%Y-%m-%d\n").unwrap();
    let build = Command::new("cc").args(["-O2", "-Wl,-z,lazy"]).arg(&c_src).arg("-o").arg(&exe).output().unwrap();
    assert!(build.status.success(), "cc failed: {}", String::from_utf8_lossy(&build.stderr));
    let out = Command::new("timeout")
        .arg(timeout::secs(30))
        .arg(&ld)
        .arg("--library-path")
        .arg(&libdir)
        .arg(&exe)
        .arg(&datemsk)
        .output()
        .unwrap();
    assert!(out.status.success(), "tm_padding failed ({:?}): {}", out.status, String::from_utf8_lossy(&out.stderr));
}
