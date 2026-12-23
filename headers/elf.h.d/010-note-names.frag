@@owns ELF_NOTE_FDO ELF_NOTE_GNU ELF_NOTE_SOLARIS
/* ELF_NOTE_SOLARIS, ELF_NOTE_GNU, ELF_NOTE_FDO: standard ELF note name strings, guarded so the first of <elf.h>
   and <sys/auxv.h> included defines them once. */
@@if ELF_NOTE_GNU
# ifndef __NIJI_D_elf_note_names
#  define __NIJI_D_elf_note_names 1
#  define ELF_NOTE_SOLARIS @@value(ELF_NOTE_SOLARIS)
#  define ELF_NOTE_GNU @@value(ELF_NOTE_GNU)
#  define ELF_NOTE_FDO @@value(ELF_NOTE_FDO)
# endif
#endif
