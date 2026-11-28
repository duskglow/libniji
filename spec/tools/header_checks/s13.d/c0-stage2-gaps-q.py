"""Slice 13 checks: stage2-gaps-q (header_checks/s13.d/, loaded after s13.py by spec/tools/header_check.py;
header_checks/README.md). The public macros the widened sweep (spec/tools/fnmacro_sweep.py --all: every macro name
not reserved, function-like and object-like) found missing from libniji's headers, and the names some headers showed
from <stdint.h>, <endian.h> and <sys/select.h> where the reference's do not (HEADERS-STAGE2-GAPS-Q; black-box probes
of the reference: the values and result types below are its outputs, no header text read).
"""
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
from header_check import expand  # noqa: E402


def _assert(name, cond):
    return f"typedef char niji_q_{name}[({cond}) ? 1 : -1];\n"


NET = "#include <sys/socket.h>\n#include <netinet/in.h>\n#include <netinet/ip.h>\n#include <netinet/ip6.h>\n" \
      "#include <netinet/ip_icmp.h>\n#include <net/ethernet.h>\n#include <net/route.h>\n"
NET_BODY = "".join([
    _assert("tos", "IPTOS_TOS (0xff) == 0x1e && IPTOS_PREC (0xff) == 0xe0 && IPTOS_DSCP (0xff) == 0xfc"
                   " && IPTOS_ECN (0xff) == 3 && IPTOS_CLASS (0x7f) == 0x60"),
    _assert("opt", "IPOPT_COPIED (0xff) == 0x80 && IPOPT_CLASS (0xff) == 0x60 && IPOPT_NUMBER (0xff) == 0x1f"),
    _assert("ip6", "IP6OPT_TYPE (0xff) == 0xc0 && IP6OPT_TYPE (0x3f) == 0"),
])
ICMP_BODY = "".join([
    _assert("info", "ICMP_INFOTYPE (0) && ICMP_INFOTYPE (8) && ICMP_INFOTYPE (10) && ICMP_INFOTYPE (13)"
                    " && ICMP_INFOTYPE (18) && !ICMP_INFOTYPE (3) && !ICMP_INFOTYPE (11) && !ICMP_INFOTYPE (19)"),
    "int niji_q_adv (struct icmp *p) { return ICMP_ADVLEN (p); }\n",
])
RT_BODY = "".join([
    _assert("rt", "RT_TOS (0xffffffffu) == 30 && RT_ADDRCLASS (0xffffffffu) == 511 && RT_ADDRCLASS (-1) == 511"
                  " && RT_LOCALADDR (0xc0000000u) && !RT_LOCALADDR (0xc8000000u) && !RT_LOCALADDR (0x80000000u)"
                  " && (RT_TOS (0u) * 0 - 1) > 0"),
])
LEN_BODY = "".join([
    _assert("len", "ETHER_IS_VALID_LEN (64) && ETHER_IS_VALID_LEN (1518) && !ETHER_IS_VALID_LEN (63)"
                   " && !ETHER_IS_VALID_LEN (1519)"),
])
FILTER = _assert("gf", "GROUP_FILTER_SIZE (0) == 144 && GROUP_FILTER_SIZE (2) == 400 && IP_MSFILTER_SIZE (0) == 16"
                       " && IP_MSFILTER_SIZE (3) == 28")
MCAST = "#include <netinet/if_ether.h>\nvoid niji_q_mc (const void *a, unsigned char *e) { ETHER_MAP_IP_MULTICAST (a, e); }\n"
ELF = "#include <elf.h>\n" + "".join([
    _assert("dt", "DT_VERSIONTAGIDX (DT_VERNEEDNUM) == 0 && DT_VERSIONTAGIDX (0x6ffffff0) == 15"
                  " && DT_VALTAGIDX (DT_VALRNGHI) == 0 && DT_ADDRTAGIDX (0x6ffffef5) == 10"
                  " && DT_EXTRATAGIDX (0x7ffffffd) == 2 && DT_EXTRATAGIDX (0x6fffffff) == 0x10000000u"
                  " && DT_EXTRATAGIDX (0) == 0xffffffffu && sizeof (DT_EXTRATAGIDX (0)) == 4"),
    _assert("arm", "EF_ARM_EABI_VERSION (0x12345678u) == 0x12000000u"),
    _assert("ppc", "PPC64_LOCAL_ENTRY_OFFSET (0x20) == 0 && PPC64_LOCAL_ENTRY_OFFSET (0x40) == 4"
                   " && PPC64_LOCAL_ENTRY_OFFSET (0xe0) == 128"),
])
PPP = "#include <net/ppp-comp.h>\n" + _assert("bsd", "BSD_NBITS (0x2f) == 15 && BSD_VERSION (0x2f) == 1"
                                                  " && BSD_MAKE_OPT (1, 15) == 0x2f && DEFLATE_SIZE (0x78) == 15"
                                                  " && DEFLATE_METHOD (0x78) == 8 && DEFLATE_MAKE_OPT (15) == 0x78") \
      + "int niji_q_ccp (const unsigned char *d) { return CCP_CODE (d) + CCP_ID (d) + CCP_LENGTH (d) + CCP_OPT_CODE (d)" \
        " + CCP_OPT_LENGTH (d); }\n"
QUOTA = "#include <sys/quota.h>\n" + _assert("quota", "dbtob (3ull) == 3072 && btodb (4096ull) == 4"
                                                    " && fs_to_dq_blocks (2ull, 4096) == 8"
                                                    " && dqoff (1) == (long int) sizeof (struct dqblk)")
GMON = "#include <sys/gmon.h>\n" + _assert("round", "ROUNDDOWN (39, 7) == 35 && ROUNDUP (36, 7) == 42")
WAIT = "#include <sys/wait.h>\n" + _assert("wcode", "W_EXITCODE (37, 17) == 9489 && W_STOPCODE (17) == 4479"
                                                   " && WIFSTOPPED (W_STOPCODE (19)) && WIFSIGNALED (W_EXITCODE (0, 9))")
STDLIB = "#include <stdlib.h>\n" + _assert("wstd", "WIFSIGNALED (9) && !WIFSIGNALED (0x7f) && !WIFSIGNALED (0x100)"
                                                  " && WIFSTOPPED (0x137f) && !WIFSTOPPED (9)")
DLFCN = "#include <dlfcn.h>\nint niji_q_call (int (*f) (int)) { return DL_CALL_FCT (f, (21)); }\n"
QUEUE = """#include <sys/queue.h>
struct niji_q_n { int v; SIMPLEQ_ENTRY (niji_q_n) link; };
SIMPLEQ_HEAD (niji_q_h, niji_q_n);
int niji_q_queue (struct niji_q_n *a, struct niji_q_n *b)
{
  struct niji_q_h h = SIMPLEQ_HEAD_INITIALIZER (h);
  struct niji_q_n *e;
  int s = 0;
  SIMPLEQ_INIT (&h);
  SIMPLEQ_INSERT_HEAD (&h, a, link);
  SIMPLEQ_INSERT_TAIL (&h, b, link);
  SIMPLEQ_REMOVE (&h, b, niji_q_n, link);
  SIMPLEQ_INSERT_AFTER (&h, a, b, link);
  SIMPLEQ_REMOVE_HEAD (&h, link);
  SIMPLEQ_FOREACH (e, &h, link)
    s += e->v;
  return s + (SIMPLEQ_EMPTY (&h) ? 0 : SIMPLEQ_FIRST (&h)->v) + (SIMPLEQ_NEXT (b, link) == 0)
         + (h.sqh_last == &b->link.sqe_next) + (h.sqh_first != 0);
}
"""
RESOLV = "#include <resolv.h>\nconst char *(*niji_q_pc) (int) = p_class;\nvoid (*niji_q_rc) (void) = res_close;\n" \
         "int (*niji_q_dcl) (const char *) = dn_count_labels;\nconst char *(*niji_q_st) (int) = p_type;\n"
VALUES = "#include <values.h>\n" + _assert("vals", "CHARBITS == 8 && SHORTBITS == 16 && INTBITS == 32 && LONGBITS == 64"
                                                  " && PTRBITS == 64 && FLOATBITS == 32 && DOUBLEBITS == 64")


# struct r_debug's r_state is an enumeration declared in the member: C has RT_* at file scope, C++ in r_debug's scope
# only (a file-scope enumerator of the same name then compiles).
LINK_C = "#include <link.h>\n" + _assert("rt_c", "RT_CONSISTENT == 0 && RT_ADD == 1 && RT_DELETE == 2"
                                                " && sizeof (((struct r_debug *) 0)->r_state) == 4") \
         + "void niji_q_rs (struct r_debug *d) { d->r_state = RT_ADD; }\n"
LINK_CXX = "#include <link.h>\nenum { RT_ADD = 7 };\n" + _assert("rt_cxx", "r_debug::RT_CONSISTENT == 0 && r_debug::RT_ADD == 1"
                                                                  " && r_debug::RT_DELETE == 2 && RT_ADD == 7") \
           + "void niji_q_rs (r_debug *d) { d->r_state = r_debug::RT_DELETE; }\n"
# <netatalk/at.h> gives the kernel's AppleTalk structures and constants (ddp(7)), with the kernel's casts.
ATALK = "#include <netatalk/at.h>\n" + _assert("at", "sizeof (ATADDR_BCAST) == 1 && ATADDR_BCAST == 255"
                                                  " && sizeof (ATADDR_ANYNET) == 2 && ATADDR_ANYNET == 0"
                                                  " && sizeof (struct sockaddr_at) == 16"
                                                  " && sizeof (((struct sockaddr_at *) 0)->sat_addr) == 4") \
        + "#ifndef SIOCATALKDIFADDR\n#error \"SIOCATALKDIFADDR\"\n#endif\n"


def _absent(header, names):
    return f"#include <{header}>\n" + "".join(f"#ifdef {n}\n#error \"{n} shown by <{header}>\"\n#endif\n" for n in names)


def units(ctx):
    """No spec clause beyond the reference's headers and the documents the fragments name (RFC 791, 1349, 2474,
    3168, 8200, 792, 1112, 3678, 1962, 1977, 1979; the ELF gABI and PowerPC64 ELFv2 ABI; quotactl(2); XSH <stdlib.h>;
    NetBSD queue(3)) (HEADERS-STAGE2-GAPS-Q): each macro's values and result type as the reference's, in the
    configurations its headers show it; the resolver's other names call the exported __* functions; <netinet/ip.h>,
    <net/route.h>, <netpacket/packet.h> show no <stdint.h> constant macro, <netpacket/packet.h>, <net/ppp_defs.h> and
    <utmpx.h> no <endian.h> macro, <net/if_ppp.h> no <sys/socket.h> macro in strict C; struct r_debug declares RT_*
    in its r_state member (C: file scope; C++: its own scope), <netatalk/at.h> the kernel's AppleTalk forms (ddp(7)).
    Defects: a missing macro, a wrong mask or offset, a result of another signedness, an alias to an undeclared name,
    a leaked include, an enumerator at the wrong scope."""
    shown = {}
    for r in ctx.vis:
        shown.setdefault((r["header"], r["name"]), set()).update(expand(r["configs"], ctx.ids))
    out = []
    plan = [(("netinet/ip.h", "IPTOS_TOS"), "net", NET + NET_BODY),
            (("netinet/ip_icmp.h", "ICMP_INFOTYPE"), "icmp", NET + ICMP_BODY), (("net/route.h", "RT_TOS"), "route", NET + RT_BODY),
            (("net/ethernet.h", "ETHER_IS_VALID_LEN"), "ether len", NET + LEN_BODY), (("netinet/in.h", "GROUP_FILTER_SIZE"), "filter", NET + FILTER),
            (("netinet/if_ether.h", "ETHER_MAP_IP_MULTICAST"), "multicast", MCAST), (("elf.h", "DT_VERSIONTAGIDX"), "elf", ELF),
            (("net/ppp-comp.h", "CCP_CODE"), "ppp-comp", PPP), (("sys/quota.h", "dbtob"), "quota", QUOTA),
            (("sys/gmon.h", "ROUNDUP"), "gmon", GMON), (("sys/wait.h", "W_EXITCODE"), "wait codes", WAIT),
            (("stdlib.h", "WIFSIGNALED"), "stdlib wait", STDLIB), (("dlfcn.h", "DL_CALL_FCT"), "DL_CALL_FCT", DLFCN),
            (("sys/queue.h", "SIMPLEQ_INIT"), "SIMPLEQ", QUEUE), (("resolv.h", "p_class"), "resolver aliases", RESOLV),
            (("values.h", "INTBITS"), "values", VALUES)]
    every = shown.get(("stdio.h", "printf"), set())
    misc = shown.get(("stdio.h", "fwrite_unlocked"), set())
    for key, label, src in plan:
        for cid in sorted(shown.get(key, set())):
            out.append((cid, f"GAPS-Q {label}", src))
    for cid in sorted(shown.get(("link.h", "r_debug"), set())):
        out.append((cid, "GAPS-Q r_state enumerators", LINK_CXX if cid.startswith("cxx") else LINK_C))
    for cid in sorted(shown.get(("netatalk/at.h", "sockaddr_at"), set())):
        out.append((cid, "GAPS-Q AppleTalk", ATALK))
    for cid in sorted(every):
        out.append((cid, "GAPS-Q no stdint macros", _absent("netinet/ip.h", ["INT8_C", "UINT32_MAX", "INTPTR_MAX"])
                    + _absent("net/route.h", ["INT16_C", "SIZE_MAX"]) + _absent("netpacket/packet.h", ["INT64_C"])))
        if cid in misc:
            out.append((cid, "GAPS-Q no endian macros", _absent("netpacket/packet.h", ["be16toh", "BYTE_ORDER", "FD_SET"])
                        + _absent("net/ppp_defs.h", ["le32toh", "FD_ZERO"]) + _absent("utmpx.h", ["htobe64", "LITTLE_ENDIAN"])))
        elif not cid.startswith("cxx"):
            out.append((cid, "GAPS-Q strict socket", _absent("net/if_ppp.h", ["AF_INET", "SOCK_STREAM", "SOL_SOCKET"])))
    return out
