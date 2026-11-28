@@owns DT_VERSIONTAGIDX DT_EXTRATAGIDX DT_VALTAGIDX DT_ADDRTAGIDX EF_ARM_EABI_VERSION PPC64_LOCAL_ENTRY_OFFSET
/* A dynamic tag's index in its range, counted down from the range's last tag (DT_VERNEEDNUM, DT_VALRNGHI,
   DT_ADDRRNGHI); DT_EXTRATAGIDX: from 0x7fffffff down, bit 30 extended into bit 31 (one evaluation). */
@@if DT_VERSIONTAGIDX
# define DT_VERSIONTAGIDX(tag) (DT_VERNEEDNUM - (tag))
# define DT_EXTRATAGIDX(tag) ((Elf32_Word) ~((Elf32_Sword) ((Elf32_Word) (tag) << 1) >> 1))
# define DT_VALTAGIDX(tag) (DT_VALRNGHI - (tag))
# define DT_ADDRTAGIDX(tag) (DT_ADDRRNGHI - (tag))
#endif
/* The ARM EABI version of e_flags (the top byte); the PowerPC64 ELFv2 local-entry offset of st_other bits 5-7. */
@@if EF_ARM_EABI_VERSION
# define EF_ARM_EABI_VERSION(flags) ((flags) & EF_ARM_EABIMASK)
#endif
@@if PPC64_LOCAL_ENTRY_OFFSET
# define PPC64_LOCAL_ENTRY_OFFSET(other) (((1 << (((other) & 0xe0) >> 5)) >> 2) << 2)
#endif
