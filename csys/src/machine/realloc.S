/* Class machine: libc.a's `realloc` (STATIC-MALLOC-REALLOC-KEY, ruling #7583, owner #10296).
 *
 * A static program's allocation route is decided by its link. `cargo xtask so` assembles this file
 * as a member of its own (`niji-realloc.o`, never part of libc.so.6) after moving the library's
 * `realloc` to its own name, `__niji_libc_realloc`, so that this member is libc.a's only
 * definition of `realloc`. A static link pulls it only when `realloc` is still undefined, that is
 * when the program does not define `realloc` itself; it then also defines
 * `__niji_realloc_own`, whose address (`NIJI_REALLOC_OWN`, one above the closed state) the
 * library's routing word starts from (crates/boundary/src/heap.rs `RESERVE_LAST`). A program
 * that defines `realloc` (the GNU C Library manual, "Replacing malloc": malloc, free, calloc and
 * realloc are the minimum set a replacement provides) leaves the library's weak reference 0, and
 * its start is routed. The cost is this `jmp` per `realloc` call in a static program.
 * No `endbr64`: libc.a's objects do not claim IBT (D-X.164); a jump keeps calls and returns
 * paired (SHSTK). */
#ifndef NIJI_REALLOC_OWN
#error "NIJI_REALLOC_OWN: assembled only by cargo xtask so"
#endif
	.section .text.realloc,"ax",@progbits
	.weak realloc
	.type realloc, @function
	.p2align 6
realloc:
	jmp __niji_libc_realloc
	.size realloc, .-realloc

	.globl __niji_realloc_own
	.hidden __niji_realloc_own
	.set __niji_realloc_own, NIJI_REALLOC_OWN
	.section .note.GNU-stack,"",@progbits
