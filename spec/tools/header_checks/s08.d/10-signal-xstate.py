"""Slice 8 checks: <signal.h> defines x86-64 XSAVE structs under __USE_MISC and hides them in strict modes.

Spec clause: no spec clause (Linux x86-64 XSAVE signal frame ABI extension).
"""
import os
import subprocess
import tempfile

from header_check import kernel_flags

problems_title = "signal.h xstate"

VISIBLE_HEADERS = ("signal.h", "sys/signal.h", "sys/wait.h", "sys/param.h")

VISIBLE_BODY = """typedef char niji_xs_0[sizeof (struct _fpstate) == 512 && __alignof__ (struct _fpstate) == 8 ? 1 : -1];
typedef char niji_xs_1[sizeof (struct _fpx_sw_bytes) == 48 && __alignof__ (struct _fpx_sw_bytes) == 8 ? 1 : -1];
typedef char niji_xs_2[__builtin_offsetof (struct _fpx_sw_bytes, magic1) == 0 ? 1 : -1];
typedef char niji_xs_3[__builtin_offsetof (struct _fpx_sw_bytes, extended_size) == 4 ? 1 : -1];
typedef char niji_xs_4[__builtin_offsetof (struct _fpx_sw_bytes, xstate_bv) == 8 ? 1 : -1];
typedef char niji_xs_5[__builtin_offsetof (struct _fpx_sw_bytes, xstate_size) == 16 ? 1 : -1];
typedef char niji_xs_6[__builtin_offsetof (struct _fpx_sw_bytes, __glibc_reserved1) == 20 ? 1 : -1];
typedef char niji_xs_7[sizeof (((struct _fpx_sw_bytes *) 0)->__glibc_reserved1) == 28 ? 1 : -1];
typedef char niji_xs_8[sizeof (struct _xsave_hdr) == 64 && __alignof__ (struct _xsave_hdr) == 8 ? 1 : -1];
typedef char niji_xs_9[__builtin_offsetof (struct _xsave_hdr, xstate_bv) == 0 ? 1 : -1];
typedef char niji_xs_10[__builtin_offsetof (struct _xsave_hdr, __glibc_reserved1) == 8 ? 1 : -1];
typedef char niji_xs_11[sizeof (((struct _xsave_hdr *) 0)->__glibc_reserved1) == 16 ? 1 : -1];
typedef char niji_xs_12[__builtin_offsetof (struct _xsave_hdr, __glibc_reserved2) == 24 ? 1 : -1];
typedef char niji_xs_13[sizeof (((struct _xsave_hdr *) 0)->__glibc_reserved2) == 40 ? 1 : -1];
typedef char niji_xs_14[sizeof (struct _ymmh_state) == 256 && __alignof__ (struct _ymmh_state) == 4 ? 1 : -1];
typedef char niji_xs_15[__builtin_offsetof (struct _ymmh_state, ymmh_space) == 0 ? 1 : -1];
typedef char niji_xs_16[sizeof (((struct _ymmh_state *) 0)->ymmh_space) == 256 ? 1 : -1];
typedef char niji_xs_17[sizeof (struct _xstate) == 832 && __alignof__ (struct _xstate) == 8 ? 1 : -1];
typedef char niji_xs_18[__builtin_offsetof (struct _xstate, fpstate) == 0 ? 1 : -1];
typedef char niji_xs_19[__builtin_offsetof (struct _xstate, xstate_hdr) == 512 ? 1 : -1];
typedef char niji_xs_20[__builtin_offsetof (struct _xstate, ymmh) == 576 ? 1 : -1];
typedef char niji_xs_21[FP_XSTATE_MAGIC1 == 0x46505853U && FP_XSTATE_MAGIC2 == 0x46505845U ? 1 : -1];
int niji_xstate_tu;
"""

HIDDEN_BODY = """#include <signal.h>
struct _fpx_sw_bytes { int a; };
struct _xsave_hdr { int a; };
struct _ymmh_state { int a; };
struct _xstate { int a; };
typedef char niji_xs_hidden[sizeof (struct _xstate) == sizeof (int) ? 1 : -1];
int niji_xstate_hidden_tu;
"""

REPRO_SRC = """#include <signal.h>
#include <stddef.h>

static size_t check_xstate(struct _xstate *xs) {
    (void)xs;
    return sizeof(struct _xstate)
         + offsetof(struct _xstate, ymmh)
         + sizeof(xs->ymmh.ymmh_space);
}

int main(void) {
    struct _xstate xs;
    if (check_xstate(&xs) != 832 + 576 + 256)
        return 1;
    if (sizeof(struct _fpx_sw_bytes) != 48
        || offsetof(struct _fpx_sw_bytes, magic1) != 0
        || offsetof(struct _fpx_sw_bytes, extended_size) != 4
        || offsetof(struct _fpx_sw_bytes, xstate_bv) != 8
        || offsetof(struct _fpx_sw_bytes, xstate_size) != 16
        || offsetof(struct _fpx_sw_bytes, __glibc_reserved1) != 20)
        return 2;
    if (sizeof(struct _xsave_hdr) != 64
        || offsetof(struct _xsave_hdr, xstate_bv) != 0
        || offsetof(struct _xsave_hdr, __glibc_reserved1) != 8
        || offsetof(struct _xsave_hdr, __glibc_reserved2) != 24)
        return 3;
    if (sizeof(struct _ymmh_state) != 256
        || offsetof(struct _ymmh_state, ymmh_space) != 0
        || offsetof(struct _xstate, fpstate) != 0
        || offsetof(struct _xstate, xstate_hdr) != 512)
        return 4;
    return 0;
}
"""

VISIBLE_MODES = (
    ("default", ["-std=c11", "-D_DEFAULT_SOURCE"]),
    ("gnu11", ["-std=gnu11"]),
    ("gnu", ["-std=c11", "-D_GNU_SOURCE"]),
)

STRICT_MODES = (
    ("c11", ["-std=c11"]),
    ("posix2008", ["-std=c11", "-D_POSIX_C_SOURCE=200809L"]),
    ("xopen700", ["-std=c11", "-D_XOPEN_SOURCE=700"]),
)


def units(ctx):
    """No spec clause (Linux x86-64 XSAVE signal frame ABI extension): struct _fpx_sw_bytes, struct _xsave_hdr,
    struct _ymmh_state, and struct _xstate have their exact x86-64 layout under every __USE_MISC configuration
    and remain hidden in strict ISO C / POSIX / XOPEN modes."""
    levels = {r["id"]: r for r in ctx.rows("headers/levels.tsv")}
    out = []
    for cid in ctx.ids:
        lv = levels[cid]
        if lv["reject"] == "1":
            continue
        if lv["misc"] == "1":
            for hdr in VISIBLE_HEADERS:
                out.append((cid, f"signal.h xstate ({hdr})", f"#include <{hdr}>\n" + VISIBLE_BODY))
        else:
            out.append((cid, "signal.h xstate hidden", HIDDEN_BODY))
    return out


def problems(ctx):
    """No spec clause (Linux x86-64 XSAVE signal frame ABI extension): compile and run the sbcl struct _xstate
    reproducer under default, gnu11, and _GNU_SOURCE modes; verify struct _xstate is incomplete under strict
    C11, POSIX.1-2008, and XOPEN 700; and verify strict-mode coexistence with <asm/sigcontext.h> when present."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    inc_flags = ["-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc]
    fails = []
    with tempfile.TemporaryDirectory(prefix="niji-signal-xstate-") as d:
        src = os.path.join(d, "repro.c")
        with open(src, "w") as f:
            f.write(REPRO_SRC)
        for label, flags in VISIBLE_MODES:
            exe = os.path.join(d, f"repro_{label}")
            build = subprocess.run(
                ["gcc", *flags, *inc_flags, "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", src, "-o", exe],
                capture_output=True, text=True, timeout=60,
            )
            if build.returncode != 0:
                err = " | ".join(build.stderr.strip().splitlines()[:3])[:300]
                fails.append(f"signal.h xstate ({label} build): rc {build.returncode}: {err}")
                continue
            run = subprocess.run([exe], capture_output=True, text=True, timeout=30)
            if run.returncode != 0:
                fails.append(f"signal.h xstate ({label} run): rc {run.returncode}")

        neg_src = os.path.join(d, "hidden.c")
        with open(neg_src, "w") as f:
            f.write("#include <signal.h>\nunsigned long niji_sz = sizeof(struct _xstate);\n")
        for label, flags in STRICT_MODES:
            res = subprocess.run(
                ["gcc", *flags, *inc_flags, "-fsyntax-only", neg_src],
                capture_output=True, text=True, timeout=60,
            )
            if res.returncode == 0:
                fails.append(f"signal.h xstate ({label} hidden): struct _xstate unexpectedly complete")

        kflags = kernel_flags(ctx.work)
        kdirs = [kflags[i + 1] for i in range(0, len(kflags), 2)]
        if any(os.path.isfile(os.path.join(kd, "asm/sigcontext.h")) for kd in kdirs):
            for order_name, body in (
                ("signal-then-asm", "#include <signal.h>\n#include <asm/sigcontext.h>\nint niji_u;\n"),
                ("asm-then-signal", "#include <asm/sigcontext.h>\n#include <signal.h>\nint niji_u;\n"),
            ):
                usrc = os.path.join(d, f"{order_name}.c")
                with open(usrc, "w") as f:
                    f.write(body)
                res = subprocess.run(
                    ["gcc", "-std=c11", *inc_flags, *kflags, "-fsyntax-only", "-Wall", "-Wextra", "-Werror", usrc],
                    capture_output=True, text=True, timeout=60,
                )
                if res.returncode != 0:
                    err = " | ".join(res.stderr.strip().splitlines()[:3])[:300]
                    fails.append(f"signal.h xstate ({order_name} c11): rc {res.returncode}: {err}")
    return fails
