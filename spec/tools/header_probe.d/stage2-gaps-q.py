"""header_probe.py candidates: stage2-gaps-q (loaded by spec/tools/header_probe.py, header_probe.d/README.md)."""


def stage2_gaps_q_names():
    """(names, tags) of HEADERS-STAGE2-GAPS-Q: the public macro names the widened sweep
    (spec/tools/fnmacro_sweep.py --all, both macro kinds) found the reference's headers define and libniji's did not
    (names only, never bodies), r_debug's member enumerators RT_*, and the struct types of the HEADERS-STAGE2-GAPS-O
    list (both ways: ordinary name and tag). The probe settles which of these the reference defines, where, of which
    kind and in which configurations."""
    names = [
        "ACCT_BYTEORDER", "ACCT_COMM", "AHZ", "ARCINDEX", "ARGP_EI", "ATADDR_ANYNET", "ATADDR_ANYNODE",
        "ATADDR_ANYPORT", "ATADDR_BCAST", "BSD_MAKE_OPT", "BSD_NBITS", "BSD_VERSION", "CCP_CODE", "CCP_ID",
        "CCP_LENGTH", "CCP_OPT_CODE", "CCP_OPT_LENGTH", "CHARBITS", "CLK_TCK", "DEFLATE_MAKE_OPT",
        "DEFLATE_METHOD", "DEFLATE_SIZE", "DL_CALL_FCT", "DOUBLEBITS", "DR_CONTROL_RESERVED", "DT_ADDRTAGIDX",
        "DT_EXTRATAGIDX", "DT_VALTAGIDX", "DT_VERSIONTAGIDX", "EF_ARM_EABI_VERSION", "ETHER_IS_VALID_LEN",
        "ETHER_MAP_IP_MULTICAST", "FLOATBITS", "GETLONG", "GETSHORT", "GMON_MAGIC", "GMON_SHOBJ_VERSION",
        "GMON_VERSION", "GROUP_FILTER_SIZE", "HISTCOUNTER", "HOST_STACK_END_ADDR", "HOST_TEXT_START_ADDR",
        "HUGE_VAL_F128", "HUGE_VAL_F32", "HUGE_VAL_F32X", "HUGE_VAL_F64", "HUGE_VAL_F64X", "ICMP_ADVLEN",
        "ICMP_INFOTYPE", "ICMP_TSLEN", "IEEE754_DOUBLE_BIAS", "IEEE754_FLOAT_BIAS", "IEEE854_LONG_DOUBLE_BIAS",
        "INITQFNAMES", "INTBITS", "IP6OPT_TYPE", "IPOPT_CLASS", "IPOPT_COPIED", "IPOPT_NUMBER", "IPTOS_CLASS",
        "IPTOS_DSCP", "IPTOS_ECN", "IPTOS_PREC", "IPTOS_TOS", "IP_MSFILTER_SIZE", "LC_ADDRESS",
        "LC_ADDRESS_MASK", "LC_ALL", "LC_ALL_MASK", "LC_COLLATE", "LC_COLLATE_MASK", "LC_CTYPE",
        "LC_CTYPE_MASK", "LC_GLOBAL_LOCALE", "LC_IDENTIFICATION", "LC_IDENTIFICATION_MASK", "LC_MEASUREMENT",
        "LC_MEASUREMENT_MASK", "LC_MESSAGES", "LC_MESSAGES_MASK", "LC_MONETARY", "LC_MONETARY_MASK", "LC_NAME",
        "LC_NAME_MASK", "LC_NUMERIC", "LC_NUMERIC_MASK", "LC_PAPER", "LC_PAPER_MASK", "LC_TELEPHONE",
        "LC_TELEPHONE_MASK", "LC_TIME", "LC_TIME_MASK", "LD_SO", "LIBGCC_S_SO", "LIBNSS_COMPAT_SO",
        "LIBNSS_DB_SO", "LIBNSS_DNS_SO", "LIBNSS_FILES_SO", "LIBNSS_HESIOD_SO", "LIBNSS_LDAP_SO", "LONGBITS",
        "La_x32_regs", "La_x32_retval", "NL_LOCALE_NAME", "NSS_DECLARE_MODULE_FUNCTIONS", "NULL",
        "PPC64_LOCAL_ENTRY_OFFSET", "PTRBITS", "PTR_INT_TYPE", "PUTLONG", "PUTSHORT", "QUOTAFILENAME",
        "QUOTAGROUP", "RAW_GETBIND", "RAW_MAJOR", "RAW_SETBIND", "ROUNDDOWN", "ROUNDUP", "RTMSG_ACK", "RT_ADD",
        "RT_ADDRCLASS", "RT_CONSISTENT", "RT_DELETE", "RT_LOCALADDR", "RT_TOS", "SCM_SRCRT", "SHAPER_BURST",
        "SHAPER_LATENCY", "SHORTBITS", "SIMPLEQ_EMPTY", "SIMPLEQ_ENTRY", "SIMPLEQ_FIRST", "SIMPLEQ_FOREACH",
        "SIMPLEQ_HEAD", "SIMPLEQ_HEAD_INITIALIZER", "SIMPLEQ_INIT", "SIMPLEQ_INSERT_AFTER",
        "SIMPLEQ_INSERT_HEAD", "SIMPLEQ_INSERT_TAIL", "SIMPLEQ_NEXT", "SIMPLEQ_REMOVE", "SIMPLEQ_REMOVE_HEAD",
        "SIOCATALKDIFADDR", "SIOCGKEEPALIVE", "SIOCGLEASE", "SIOCGOUTFILL", "SIOCRSACCEPT", "SIOCRSCLRRT",
        "SIOCRSGCAUSE", "SIOCRSGFACILITIES", "SIOCRSGL2CALL", "SIOCRSL2CALL", "SIOCRSSCAUSE", "SIOCRSSL2CALL",
        "SIOCSKEEPALIVE", "SIOCSLEASE", "SIOCSOUTFILL", "TR_HLEN", "WIFSIGNALED", "WIFSTOPPED", "W_EXITCODE",
        "W_STOPCODE", "btodb", "dbtob", "direct", "dn_count_labels", "dq_bhardlimit", "dq_bsoftlimit",
        "dq_btime", "dq_curinodes", "dq_curspace", "dq_ihardlimit", "dq_isoftlimit", "dq_itime", "dq_valid",
        "dqoff", "fp_nquery", "fp_query", "fp_resstat", "fs_to_dq_blocks", "hostalias", "loc_aton", "loc_ntoa",
        "nsaddr", "p_cdname", "p_cdnname", "p_class", "p_fqname", "p_fqnname", "p_option", "p_query", "p_rcode",
        "p_time", "p_type", "putlong", "putshort", "res_close", "res_hostalias", "res_isourserver",
        "res_nameinquery", "res_queriesmatch", "res_randomid", "sched_priority", "si_addr", "si_addr_lsb",
        "si_band", "si_fd", "si_int", "si_overrun", "si_pid", "si_ptr", "si_stime", "si_timerid", "si_uid",
        "si_utime", "sigev_notify_attributes", "sigev_notify_function", "sipx_action", "ss_name", "ss_speed",
        "sym_ntop", "sym_ntos", "sym_ston"
    ]
    types = [
        "Elf32_RegInfo", "Elf32_gptab", "Elf_MIPS_ABIFlags_v0", "Elf_Options", "Elf_Options_Hw", "atalk_addr",
        "atalk_netrange", "sockaddr_at", "fddi_header", "tr_statistics", "trh_hdr", "trllc", "trn_hdr",
        "shaperconf", "sockaddr_iucv", "sockaddr_pkt", "r_debug_extended", "ns_tsig_key", "ns_tcp_tsig_state",
        "_ns_flagdata", "gaih_addrtuple"
    ]
    return names + types, types


def candidates():
    return stage2_gaps_q_names()
