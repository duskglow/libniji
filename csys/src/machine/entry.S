/* Class machine: process entry (_start), the content of niji-crt1.o (spec §1.1, IP-9).
 *
 * The kernel enters with %rsp at argc, followed by argv[], NULL, envp[], NULL and the auxiliary
 * vector (⚑ KERN); %rdx holds the dynamic linker's termination function (0 for a static
 * program). As glibc's crt1 does since 2.34, this calls
 *   __libc_start_main(main, argc, argv, init = 0, fini = 0, rtld_fini, stack_end)
 * with the stack aligned to 16 bytes, and never returns. `cargo xtask so` assembles this file
 * alone into the start object; crates/boundary/build.rs leaves it out of the C layer's archive,
 * so no other link ever sees a second _start.
 *
 * The start of the executable's .eh_frame (D-2.7). A static link has no .eh_frame_hdr (the
 * compiler driver asks the linker for one only in dynamic links), so `backtrace` finds a static
 * executable's call-frame information between two link-time labels: niji_eh_frame_start,
 * at the start of this object's .eh_frame, which the linker places first because the start
 * object comes first in a link, and the end label in adapter/runtime.c. _start's own row marks
 * it as the outermost frame (its return-address column is undefined).
 *
 * _start lives in .text.startup (HOT-ORDER): GNU ld's default script places that section, with a
 * -O2 main, right before the hot text group, so every program's entry shares the 64 KiB
 * fault-around window of the startup functions instead of costing a page fault of its own.
 *
 * Assembled with -DNIJI_STATIC_PIE it is niji-rcrt1.o, the start object of a static PIE
 * (D-27.10): the same _start, calling niji_start_main_static_pie (same arguments), which
 * relocates the executable before anything reads an address from its data. The choice is made
 * at link time, so the start of every other program tests nothing. A static PIE runs this code
 * before its relocation: every reference here is PC-relative (no GOT slot, which would still
 * hold a link-time address); `cargo xtask so` refuses a GOT-typed relocation in the object. */
#ifdef NIJI_LD
/* Assembled with -DNIJI_LD it is the entry of ld.so (phase 14 DL-5, R14-8 "program entry", D-27.13),
 * niji_machine_ld_entry, the product's ELF entry point. Register convention: the kernel enters
 * with %rsp at argc (the initial stack as above); this clears %rbp (outermost frame), passes that
 * stack pointer in %rdi and the run-time address of ld.so's own ELF header (__ehdr_start, taken
 * PC-relatively) in %rsi, aligns %rsp to 16 bytes and calls niji_ld_start, which never returns.
 * It runs before ld.so is relocated: both references are PC-relative to hidden symbols (no GOT, no
 * PLT), so nothing reads a stored address before the relocation loop; `cargo xtask so` refuses an
 * ld.so whose code reads its GOT at all (L14-1). Declared once in boundary/src/arch/. */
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

/* niji_machine_ld_enter(sp, entry, fini) (phase 14 DL-6, R14-8 "program entry transfer", D-27.14,
 * DL-11 D-27.19): hand the process to a program's entry point. Register convention: %rdi = the stack
 * pointer the program gets (argc at it, then argv, envp and the auxiliary vector, laid out as the
 * kernel's initial stack), %rsi = the entry address, %rdx = the termination function the program
 * registers with atexit (0 = none), left in %rdx as x86-64 psABI §3.4.1 "Process Initialization"
 * places it. %rsp = %rdi, %rbp = 0 (outermost frame). Never returns; no logic (K2). Declared once in
 * boundary/src/arch/. */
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
/* Assembled with -DNIJI_LD -DNIJI_LDCONFIG it also holds niji_machine_ldconfig_entry, the ELF
 * entry point of the freestanding static ldconfig (UTIL-3, D-31.2): the same convention as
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
/* Assembled with -DNIJI_LD -DNIJI_LOCALEDEF it holds niji_machine_localedef_entry instead: the entry
 * of the freestanding static localedef (UTIL-12, spec §31.8), the ldconfig entry's convention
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
	/* LAYOUT-DYN-PHASE (D-X.133): assembled with -DNIJI_LIBC_SO it is the cluster anchor of libc.so.6,
	 * first in that link, which has no start object: without it the library's `.rodata1` (the start-up
	 * read-only data, and the build tag the interpreter reads) started wherever `.rodata` ended and took
	 * one or two fault-around windows depending on the text's size. With the library's base aligned to
	 * 64 KiB (its `p_align`, which the loader honours) the cluster now sits in one window. Only this
	 * cluster: no entry, no `.eh_frame` label, no text-group end; `cargo xtask so` checks the result.
	 * `R` (SHF_GNU_RETAIN): the library's link collects unused sections (--gc-sections), which dropped
	 * this empty, unreferenced section and its alignment with it. */
	.section .rodata1,"aR",@progbits
	.balign NIJI_RODATA1_ALIGN
	/* LIBC-DATA-STARTUP-PAGES: the library's written start-up cluster (`.data1`: the declared state
	 * and, in this link only, every `.data` object a dynamic relocation writes) starts a page, so it
	 * takes ceil(size / 4 KiB) pages wherever `.data` ends. 4 KiB, not the cluster's size: the gap
	 * stays under a page, so the library keeps one writable PT_LOAD (D-X.68's rule). */
	.section .data1,"awR",@progbits
	.balign 4096
#elif defined(NIJI_STATIC_ANCHOR)
	/* STATIC-MALLOC-REALLOC-KEY (D-X.225, ruling #7583, owner #10296): the routing word's initial
	 * value in a static program is `__niji_realloc_own`'s address, with no arithmetic on it (rustc
	 * does not keep an offset outside the symbol's object). libc.a's `realloc` member defines it
	 * (machine/realloc.S, the closed state) and is linked only when the program leaves `realloc`
	 * undefined; this weak all-ones value (routed, `cargo xtask so` passes it as
	 * NIJI_REALLOC_ROUTED) stands when the program defines `realloc`. */
#ifndef NIJI_REALLOC_ROUTED
#error "NIJI_REALLOC_ROUTED: assemble the static anchor through cargo xtask so (xtask/src/so.rs REALLOC_ROUTED_VALUE)"
#endif
	.weak __niji_realloc_own
	.hidden __niji_realloc_own
	.set __niji_realloc_own, NIJI_REALLOC_ROUTED
	/* CRT-START-FILES (GitHub #27): assembled with -DNIJI_STATIC_ANCHOR it is the static-link anchor,
	 * libc.a's first member (`cargo xtask so` inserts it there and checks it): the layout anchors
	 * below, which the start objects carried until then, so that a dynamic program (whose libc.a is
	 * never read) gets none of them. A static link reads libc.a's index in member order and takes the
	 * first member that defines a symbol still undefined; the start object leaves exactly one,
	 * `__libc_start_main` (crt1.o, gcrt1.o) or, with -DNIJI_STATIC_PIE, `niji_start_main_static_pie`
	 * (rcrt1.o, grcrt1.o), so this member defines it, weak like the library's own definition, as a
	 * jump to the library's entry (`__niji_libc_<name>`, the name the weakening pass binds the
	 * library's own calls to). It comes first among libc.a's inputs, after the program's own objects
	 * (which rarely hold `.rodata1` or `.data1`, but often `.data.rel.ro.local`: hence the relro
	 * anchor's own output section, below). The two anchors are separate members: neither
	 * names the other's symbol, so a link never takes the other one later, in the middle of a
	 * section. */
#ifndef NIJI_START_TARGET
#error "NIJI_START_TARGET: the library entry the anchor's start symbol jumps to (cargo xtask so)"
#endif
#ifdef NIJI_STATIC_PIE
	/* LAYOUT-DATA-CLUSTERS-4 (D-X.68): a static PIE relocates itself with exactly one writable
	 * PT_LOAD (crates/ld/src/boot.rs `image`). The linker starts a new segment where the gap before
	 * a section reaches a whole page: a 16 KiB `.data1` after `.data` left a 3-page gap and a
	 * second writable segment, and the start refused the executable (exit 127). At 4 KiB the gap
	 * stays under a page, and the written cluster still takes ceil(size / 4 KiB) pages. (The relro
	 * alignment kept one segment in the same test, `.tdata` and `.init_array` ahead of it.) */
#undef NIJI_DATA1_ALIGN
#define NIJI_DATA1_ALIGN 4096
#endif
	.section .rodata1,"a",@progbits
	.balign NIJI_RODATA1_ALIGN
	.section .data1,"aw",@progbits
	.balign NIJI_DATA1_ALIGN
	/* LAYOUT-DATA-CLUSTERS-3 (D-X.67): the relro output section starts on the same kind of boundary
	 * (its size over the archive), so the relro objects start-up reads share one fault-around window
	 * wherever text and read-only data end (a 28 KiB relro across a 64 KiB boundary cost tool and
	 * setlocale a second window, release profile).
	 * STARTUP-DATA-PAGE-ALIGN: named `.data.rel.ro.local`, so that it is the first input of the
	 * linker's `*(.data.rel.ro.local* ...)` pattern (this start file comes first in the link), ahead
	 * of the library's start-up relro cluster (`.data.rel.ro.local.niji_startup*`). In
	 * `*(.data.rel.ro ...)`, behind the cluster, it padded the rest of relro to the next 64 KiB
	 * boundary (56 KiB of fill): relro spanned two windows and the first `%.2f` and the
	 * coreutils-shaped probe each took one more fault.
	 * CRT-START-FILES (D-X.144): in libc.a a `.data.rel.ro.local` anchor comes after the program's own
	 * `.data.rel.ro.local*` inputs (a -fPIE object's pointer tables), and padded them to the boundary
	 * (up to 60 KiB of fill inside relro). An empty `.preinit_array` (the linker's script places that
	 * output section ahead of `.init_array` and `.data.rel.ro`, in relro, and programs rarely fill it)
	 * carries the alignment instead: relro starts on the boundary, and the program's relro inputs
	 * precede the cluster with less than a page of fill, as with the anchor first in the link. */
	.section .preinit_array,"aw",@preinit_array
	.balign NIJI_RELRO_ALIGN
	/* LAYOUT-WINDOW-BINS-5: the end of the hot text group's window bins (xtask/src/bins.rs GROUP_END,
	 * whose name this must match; `cargo xtask so` checks it). The name sorts after every bin in GNU
	 * ld's SORT(.text.sorted.*), so the program's own `.text` after the group starts on a 64 KiB
	 * boundary: the last bin is filled up to it, and the probe's `main` no longer spans two
	 * fault-around windows depending on where the last bin ends. */
	.section .text.sorted.h9z.niji_group_end,"ax",@progbits
	.balign 65536
	/* The start symbol the start object calls (see above): run once per process, from the group
	 * end's boundary, the window of the program's own text that follows (every program runs it).
	 * Not ahead of the group: no libc.a input precedes the hot text group (TEXT-PREFIX, D-X.63). */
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
	/* The start object (crt1.o, Scrt1.o, rcrt1.o; gcrt1.S and grcrt1.o include this file): `_start`,
	 * the notes and the data symbols programs expect of it, and no section aligned beyond its own
	 * code's 64 bytes (CRT-START-FILES, GitHub #27: an alignment here pads every program linked
	 * with it; libc's layout anchors are libc.a's first member, above). `cargo xtask so` checks it. */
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
