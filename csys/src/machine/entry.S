/* Class machine: process entry (_start) and layout anchors (spec §1.1).
 *
 * Kernel entry: %rsp -> argc, argv[], NULL, envp[], NULL, auxv; %rdx = rtld_fini (0 for static).
 * Calls __libc_start_main(main, argc, argv, 0, 0, rtld_fini, stack_end) with 16-byte aligned
 * %rsp and never returns. Assembled standalone by `cargo xtask so` (excluded from the C layer
 * archive). `_start` lives in `.text.startup` so it shares the 64 KiB fault-around window with
 * hot startup code, and defines `niji_eh_frame_start` (D-2.7) with `.cfi_undefined %rip`.
 *
 * Under -DNIJI_STATIC_PIE this builds niji-rcrt1.o (D-27.10): calls niji_start_main_static_pie
 * using only PC-relative references (no GOT relocations, which run before self-relocation;
 * checked by `cargo xtask so`). */
#ifdef NIJI_LD
/* Under -DNIJI_LD this defines niji_machine_ld_entry, ld.so's ELF entry point (D-27.13).
 * Clears %rbp (outermost frame), passes the initial %rsp in %rdi and PC-relative __ehdr_start
 * in %rsi, aligns %rsp to 16 bytes, and calls niji_ld_start (never returns). Runs before
 * relocation: all references are PC-relative to hidden symbols (no GOT/PLT; checked by
 * `cargo xtask so`). Declared in boundary/src/arch/. */
	.section .text.niji_machine_ld_entry,"ax",@progbits
	.globl niji_machine_ld_entry
	.hidden niji_machine_ld_entry
	.hidden niji_ld_start
	.hidden __ehdr_start
	.type niji_machine_ld_entry, @function
	.p2align 4
niji_machine_ld_entry:
	.cfi_startproc
	.cfi_undefined %rip
	xorl %ebp, %ebp
	movq %rsp, %rdi
	leaq __ehdr_start(%rip), %rsi
	andq $-16, %rsp
	call niji_ld_start
	hlt
	.cfi_endproc
	.size niji_machine_ld_entry, .-niji_machine_ld_entry

/* niji_machine_ld_enter(sp, entry, fini) (D-27.14, D-27.19): transfer control to a program's
 * entry point. %rdi = initial stack pointer (argc/argv/envp/auxv), %rsi = entry address,
 * %rdx = rtld_fini (0 = none, preserved per x86-64 psABI §3.4.1). Sets %rsp = %rdi, %rbp = 0
 * (outermost frame), and jumps to %rsi. Declared in boundary/src/arch/. */
	.section .text.niji_machine_ld_enter,"ax",@progbits
	.globl niji_machine_ld_enter
	.hidden niji_machine_ld_enter
	.type niji_machine_ld_enter, @function
	.p2align 4
niji_machine_ld_enter:
	.cfi_startproc
	.cfi_undefined %rip
	movq %rdi, %rsp
	xorl %ebp, %ebp
	jmp *%rsi
	.cfi_endproc
	.size niji_machine_ld_enter, .-niji_machine_ld_enter

/* long niji_machine_ld_shstk_enter(unsigned long lock) (D-21.6): turn on the calling thread's
 * shadow stack (arch_prctl ARCH_SHSTK_ENABLE 0x5001, ARCH_SHSTK_SHSTK 1; kernel
 * Documentation/arch/x86/shstk.rst) and, when that succeeded and `lock` is not 0, lock those
 * features (ARCH_SHSTK_LOCK 0x5003, mask `lock`). Returns the enable's result (0 or -errno). The
 * new shadow stack holds no entry for any frame that existed before the call, so this returns by
 * a jump, and its caller must be a frame that never returns (the loader's start). The same code
 * as niji_machine_shstk_enter (machine/context.S), which the C library's static start uses; ld.so
 * links only this file of the start-up primitives. Declared once in boundary/src/arch/. */
	.section .text.niji_machine_ld_shstk_enter,"ax",@progbits
	.globl niji_machine_ld_shstk_enter
	.hidden niji_machine_ld_shstk_enter
	.type niji_machine_ld_shstk_enter, @function
	.p2align 4
niji_machine_ld_shstk_enter:
	.cfi_startproc
	movq %rdi, %rdx
	movl $0x5001, %edi
	movl $1, %esi
	movl $158, %eax			/* SYS_arch_prctl */
	syscall
	testq %rax, %rax
	jnz 1f
	testq %rdx, %rdx
	jz 1f
	movl $0x5003, %edi
	movq %rdx, %rsi
	movl $158, %eax
	syscall
	xorl %eax, %eax
1:	popq %r11
	.cfi_adjust_cfa_offset -8
	jmpq *%r11
	.cfi_endproc
	.size niji_machine_ld_shstk_enter, .-niji_machine_ld_shstk_enter

#ifdef NIJI_LDCONFIG
/* Under -DNIJI_LD -DNIJI_LDCONFIG this defines niji_machine_ldconfig_entry, the ELF entry
 * point of freestanding static ldconfig (D-31.2): same convention as
 * niji_machine_ld_entry (the initial stack pointer in %rdi, the image's own ELF header taken
 * PC-relatively in %rsi, %rbp cleared, %rsp aligned to 16 bytes) calling niji_ldconfig_start,
 * which relocates the static-PIE image first and never returns. */
	.section .text.niji_machine_ldconfig_entry,"ax",@progbits
	.globl niji_machine_ldconfig_entry
	.hidden niji_machine_ldconfig_entry
	.hidden niji_ldconfig_start
	.type niji_machine_ldconfig_entry, @function
	.p2align 4
niji_machine_ldconfig_entry:
	.cfi_startproc
	.cfi_undefined %rip
	xorl %ebp, %ebp
	movq %rsp, %rdi
	leaq __ehdr_start(%rip), %rsi
	andq $-16, %rsp
	call niji_ldconfig_start
	hlt
	.cfi_endproc
	.size niji_machine_ldconfig_entry, .-niji_machine_ldconfig_entry
#endif
#ifdef NIJI_LOCALEDEF
/* Under -DNIJI_LD -DNIJI_LOCALEDEF this defines niji_machine_localedef_entry, the entry
 * of freestanding static localedef (spec §31.8): same convention as ldconfig,
 * calling niji_localedef_start. */
	.section .text.niji_machine_localedef_entry,"ax",@progbits
	.globl niji_machine_localedef_entry
	.hidden niji_machine_localedef_entry
	.hidden niji_localedef_start
	.type niji_machine_localedef_entry, @function
	.p2align 4
niji_machine_localedef_entry:
	.cfi_startproc
	.cfi_undefined %rip
	xorl %ebp, %ebp
	movq %rsp, %rdi
	leaq __ehdr_start(%rip), %rsi
	andq $-16, %rsp
	call niji_localedef_start
	hlt
	.cfi_endproc
	.size niji_machine_localedef_entry, .-niji_machine_localedef_entry
#endif
#else
	/* The start-up data clusters (D-X.62, D-X.64, xtask/src/startup_ro.rs): the anchor object (below,
	 * -DNIJI_STATIC_ANCHOR) is the first of libc.a's members a static link takes, so its empty section
	 * comes first in each output section libc.a fills and gives the cluster its start alignment (the
	 * start-up relro objects stay beside `.got`: a head cluster took a window of its own).
	 * `cargo xtask so` passes each alignment: the smallest power of two (at least 4 KiB, at most
	 * 64 KiB) not below the cluster's size over the whole archive, so a cluster of at most 64 KiB
	 * never straddles a 64 KiB fault-around window, and the written cluster takes the fewest pages.
	 * The defaults are the largest values (a build that does not pass them). */
#ifndef NIJI_RODATA1_ALIGN
#define NIJI_RODATA1_ALIGN 65536
#endif
#ifndef NIJI_DATA1_ALIGN
#define NIJI_DATA1_ALIGN 65536
#endif
#ifndef NIJI_RELRO_ALIGN
#define NIJI_RELRO_ALIGN 65536
#endif
#ifdef NIJI_LIBC_SO
	/* Under -DNIJI_LIBC_SO this is libc.so.6's cluster anchor (D-X.133), linked first so `.rodata1`
	 * (startup read-only data and the build tag) aligns to NIJI_RODATA1_ALIGN within a single
	 * 64 KiB window (honouring the library's 64 KiB p_align). `R` (SHF_GNU_RETAIN) prevents
	 * --gc-sections from dropping the empty section and its alignment. */
	.section .rodata1,"aR",@progbits
	.balign NIJI_RODATA1_ALIGN
	/* Align libc.so.6's written startup cluster (`.data1`) to a 4 KiB page so it spans
	 * ceil(size / 4 KiB) pages while keeping the gap under a page (single writable PT_LOAD, D-X.68). */
	.section .data1,"awR",@progbits
	.balign 4096
#elif defined(NIJI_STATIC_ANCHOR)
	/* Static allocator routing key (D-X.225): `__niji_realloc_own` is strongly defined by libc.a's
	 * `realloc` member (machine/realloc.S, closed state) when the program leaves `realloc`
	 * undefined; this weak all-ones value (NIJI_REALLOC_ROUTED) stands when the program defines
	 * its own `realloc`. */
#ifndef NIJI_REALLOC_ROUTED
#error "NIJI_REALLOC_ROUTED: assemble the static anchor through cargo xtask so (its REALLOC_ROUTED_VALUE)"
#endif
	.weak __niji_realloc_own
	.hidden __niji_realloc_own
	.set __niji_realloc_own, NIJI_REALLOC_ROUTED
	/* Static-link layout anchor (GitHub #27): libc.a's first member (inserted and checked by
	 * `cargo xtask so`), so dynamic programs get none of these section alignments. Pulled in
	 * first by the start object's undefined `__libc_start_main` (or `niji_start_main_static_pie`
	 * under -DNIJI_STATIC_PIE), which this weak trampoline forwards to `__niji_libc_<name>`.
	 * Static and static-PIE anchors are separate archive members so neither pulls the other. */
#ifndef NIJI_START_TARGET
#error "NIJI_START_TARGET: the library entry the anchor's start symbol jumps to (cargo xtask so)"
#endif
#ifdef NIJI_STATIC_PIE
	/* Static PIE self-relocation requires a single writable PT_LOAD (D-X.68; crates/ld/src/boot.rs).
	 * Keeping `.data1` aligned to 4 KiB avoids a multi-page gap that would split PT_LOAD. */
#undef NIJI_DATA1_ALIGN
#define NIJI_DATA1_ALIGN 4096
#endif
	.section .rodata1,"a",@progbits
	.balign NIJI_RODATA1_ALIGN
	.section .data1,"aw",@progbits
	.balign NIJI_DATA1_ALIGN
	/* Relro startup alignment (D-X.67, D-X.144): align via empty `.preinit_array` (placed ahead of
	 * `.init_array` and `.data.rel.ro` in the linker script) so the relro segment starts on
	 * NIJI_RELRO_ALIGN without inserting padding after a PIE program's own `.data.rel.ro.local*`. */
	.section .preinit_array,"aw",@preinit_array
	.balign NIJI_RELRO_ALIGN
	/* End sentinel for hot-text window bins (must match xtask/src/bins.rs GROUP_END; checked by
	 * `cargo xtask so`). Sorts after every bin in SORT(.text.sorted.*), aligning the program's
	 * `.text` to a 64 KiB window boundary. */
	.section .text.sorted.h9z.niji_group_end,"ax",@progbits
	.balign 65536
	/* Trampoline from the start object, placed at the group end so no libc.a code precedes the
	 * hot text group (D-X.63). */
#ifdef NIJI_STATIC_PIE
#define NIJI_ANCHOR_START niji_start_main_static_pie
#else
#define NIJI_ANCHOR_START __libc_start_main
#endif
	.weak NIJI_ANCHOR_START
	.type NIJI_ANCHOR_START, @function
	.p2align 4
NIJI_ANCHOR_START:
	.cfi_startproc
	jmp NIJI_START_TARGET
	.cfi_endproc
	.size NIJI_ANCHOR_START, .-NIJI_ANCHOR_START
#else
	/* Start object (crt1.o, Scrt1.o, rcrt1.o; also included by gcrt1.S, which is assembled with
	 * -DNIJI_STATIC_PIE for grcrt1.o): `_start`, ELF notes, and data symbols. No section here is
	 * aligned beyond 64 bytes (GitHub #27; layout anchors live in libc.a's first member above).
	 * Checked by `cargo xtask so`. */
#include "../../start/notes.inc"
	NIJI_NOTE_PROPERTY
	NIJI_NOTE_ABI_TAG
	/* `__data_start` and weak `data_start`: the start of the program's data (this object comes first
	 * in a link, so its `.data` does); `_IO_stdin_used`: a 4-byte read-only word, 0x20001, global
	 * (the value, size and binding a readelf/nm probe of the reference start files shows). */
	.data
	.globl __data_start
	.weak data_start
__data_start:
data_start:
	.long 0
	.section .rodata.cst4,"aM",@progbits,4
	.p2align 2
	.globl _IO_stdin_used
	.type _IO_stdin_used, @object
	.size _IO_stdin_used, 4
_IO_stdin_used:
	.long 0x20001
	.section .eh_frame,"a",@unwind
	.globl niji_eh_frame_start
	.hidden niji_eh_frame_start
niji_eh_frame_start:
	.section .text.startup._start,"ax",@progbits
	.globl _start
	.type _start, @function
	.p2align 6
_start:
	.cfi_startproc
	.cfi_undefined %rip
	/* IBT (notes.inc): the loader enters here by an indirect jump. */
	endbr64
	xorl %ebp, %ebp
	movq %rdx, %r9
	popq %rsi
	movq %rsp, %rdx
	andq $-16, %rsp
	pushq %rax
	pushq %rsp
	xorl %r8d, %r8d
	xorl %ecx, %ecx
#ifdef NIJI_STATIC_PIE
	leaq main(%rip), %rdi
	call niji_start_main_static_pie
#else
	movq main@GOTPCREL(%rip), %rdi
	call *__libc_start_main@GOTPCREL(%rip)
#endif
	hlt
	.cfi_endproc
	.size _start, .-_start
#endif /* NIJI_LIBC_SO, NIJI_STATIC_ANCHOR */
#endif
	.section .note.GNU-stack,"",@progbits
