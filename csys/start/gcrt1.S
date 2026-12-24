/* Class machine: profiling start object niji-gcrt1.o (spec §28.1). Linked by `-pg` instead of
 * niji-crt1.o: provides _start (entry.S) plus __gmon_start__, which starts profiling over the
 * executable's text (__executable_start.._etext) from .preinit_array (before constructors) and
 * registers _mcleanup with atexit (so return from main and exit write gmon.out or
 * $GMON_OUT_PREFIX.<pid>; _exit and fatal signals do not).
 *
 * __gmon_start__ is idempotent so a repeated call from crti.o does not register _mcleanup
 * twice. Calls go through the GOT (linker-relaxed in static links); reserved names __monstartup
 * and _etext avoid colliding with program symbols.
 *
 * Assembled with -DNIJI_STATIC_PIE this produces niji-grcrt1.o (grcrt1.o) for `-pg -static-pie`:
 * rcrt1's relocating _start plus the same .preinit_array hook running after relocation. */
/* Outside csys/src on purpose: crates/boundary/build.rs archives every source under csys/src,
 * and no archive may carry _start or this .preinit_array entry. */
#include "../src/machine/entry.S"

	.section .text.startup.__gmon_start__,"ax",@progbits
	.globl __gmon_start__
	.type __gmon_start__, @function
	.p2align 6
__gmon_start__:
	.cfi_startproc
	/* IBT (notes.inc): called through .preinit_array (and a crti.o's indirect call). */
	endbr64
	cmpb $0, niji_gmon_started(%rip)
	jne 1f
	movb $1, niji_gmon_started(%rip)
	/* Entered with %rsp 8 below a 16-byte boundary: align it for the calls. */
	subq $8, %rsp
	.cfi_adjust_cfa_offset 8
	leaq __executable_start(%rip), %rdi
	leaq _etext(%rip), %rsi
#ifdef NIJI_STATIC_PIE
	/* grcrt1.o: everything is in the one executable, reached PC-relatively like the rest of
	 * rcrt1's code (no GOT relocation in the object, which `cargo xtask so` checks). */
	call __monstartup
	leaq _mcleanup(%rip), %rdi
	call atexit
#else
	call *__monstartup@GOTPCREL(%rip)
	movq _mcleanup@GOTPCREL(%rip), %rdi
	call *atexit@GOTPCREL(%rip)
#endif
	addq $8, %rsp
	.cfi_adjust_cfa_offset -8
1:	ret
	.cfi_endproc
	.size __gmon_start__, .-__gmon_start__

	.section .preinit_array,"aw",@preinit_array
	.p2align 3
	.quad __gmon_start__

	.local niji_gmon_started
	.comm niji_gmon_started, 1, 1
	.section .note.GNU-stack,"",@progbits
