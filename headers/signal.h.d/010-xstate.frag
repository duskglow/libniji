/* x86-64 XSAVE signal context extension structures (Linux x86-64 signal frame ABI). */
#if defined __USE_MISC
# ifndef __NIJI_D_struct__fpx_sw_bytes
#  define __NIJI_D_struct__fpx_sw_bytes 1
struct _fpx_sw_bytes {
  __uint32_t magic1;
  __uint32_t extended_size;
  __uint64_t xstate_bv;
  __uint32_t xstate_size;
  __uint32_t __glibc_reserved1[7];
};
# endif
# ifndef __NIJI_D_struct__xsave_hdr
#  define __NIJI_D_struct__xsave_hdr 1
struct _xsave_hdr {
  __uint64_t xstate_bv;
  __uint64_t __glibc_reserved1[2];
  __uint64_t __glibc_reserved2[5];
};
# endif
# ifndef __NIJI_D_struct__ymmh_state
#  define __NIJI_D_struct__ymmh_state 1
struct _ymmh_state {
  __uint32_t ymmh_space[64];
};
# endif
# ifndef __NIJI_D_struct__xstate
#  define __NIJI_D_struct__xstate 1
struct _xstate {
  struct _fpstate fpstate;
  struct _xsave_hdr xstate_hdr;
  struct _ymmh_state ymmh;
};
# endif
#endif
