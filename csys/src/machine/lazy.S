/* Class machine: the lazy binding entry of libniji's ld.so (crates/boundary/src/ld/dlopen/lazy.rs).
 * Declared once in boundary/src/arch/.
 *
 * A lazily bound JUMP_SLOT keeps its PLT entry, which pushes the slot's DT_JMPREL index and jumps
 * to PLT0; PLT0 pushes GOT[1] (the object's handle) and jumps to GOT[2], this entry (x86-64 psABI
 * "Procedure Linkage Table"). On entry: (%rsp) = handle, 8(%rsp) = index, 16(%rsp) = the caller's
 * return address; every argument register as the caller set it. With -z ibtplt PLT0 jumps here
 * indirectly, so the entry begins with endbr64.
 *
 * It keeps the argument registers (rax for a variadic call's vector count, rdi, rsi, rdx, rcx,
 * r8, r9, r10 for a static chain) and the vector state: XSAVE of x87, SSE, AVX and the AVX-512
 * state (components 0-2 and 5-7: every register the psABI passes arguments in), in a 64-byte
 * aligned area whose component mask and size are computed once by niji_machine_ld_lazy_init and
 * cached in hidden globals (falling back to init if ever entered first); FXSAVE when the OS has
 * not enabled XSAVE. The resolver may run an IFUNC resolver, which may use any vector register.
 * It calls niji_ld_lazy_resolve(handle, index), which binds the slot and returns the definition
 * (or ends the process), restores everything, drops the two pushed words and jumps there with
 * the stack as the caller left it: a jmp, not a ret, so a shadow stack sees the call it expects.
 * The flags and r11 (the psABI's PLT scratch register) are not preserved. */

#ifdef NIJI_LD
	.section .bss.niji_ld_lazy_xsave,"aw",@nobits
	.p2align 3
	.hidden niji_ld_lazy_xsave_mask
	.type niji_ld_lazy_xsave_mask, @object
	.size niji_ld_lazy_xsave_mask, 4
niji_ld_lazy_xsave_mask:
	.long 0
	.hidden niji_ld_lazy_xsave_size
	.type niji_ld_lazy_xsave_size, @object
	.size niji_ld_lazy_xsave_size, 4
niji_ld_lazy_xsave_size:
	.long 0

	.section .text.niji_machine_ld_lazy_init,"ax",@progbits
	.globl niji_machine_ld_lazy_init
	.hidden niji_machine_ld_lazy_init
	.type niji_machine_ld_lazy_init, @function
	.p2align 4
niji_machine_ld_lazy_init:
	.cfi_startproc
	endbr64
	pushq %rbx
	.cfi_def_cfa_offset 16
	.cfi_offset %rbx, -16
	xorl %r8d, %r8d			/* XSAVE component mask (0: FXSAVE) */
	movl $512, %r9d			/* FXSAVE area size */
	movl $1, %eax
	cpuid
	btl $27, %ecx			/* OSXSAVE */
	jnc 2f
	xorl %ecx, %ecx
	xgetbv
	andl $0xe7, %eax		/* x87, SSE, AVX, opmask, ZMM_Hi256, Hi16_ZMM */
	movl %eax, %r8d
	movl $576, %r9d			/* legacy area and XSAVE header */
	movl $2, %esi
1:	btl %esi, %r8d
	jnc 3f
	movl $0xd, %eax
	movl %esi, %ecx
	cpuid				/* eax = the component's size, ebx = its offset */
	addl %ebx, %eax
	cmpl %r9d, %eax
	cmoval %eax, %r9d
3:	incl %esi
	cmpl $8, %esi
	jb 1b
	addl $63, %r9d			/* 64-byte aligned save area */
	andl $-64, %r9d
2:	movl %r8d, niji_ld_lazy_xsave_mask(%rip)
	movl %r9d, niji_ld_lazy_xsave_size(%rip)
	popq %rbx
	.cfi_def_cfa_offset 8
	ret
	.cfi_endproc
	.size niji_machine_ld_lazy_init, .-niji_machine_ld_lazy_init

	.section .text.niji_machine_ld_lazy_bind,"ax",@progbits
	.globl niji_machine_ld_lazy_bind
	.hidden niji_machine_ld_lazy_bind
	.hidden niji_ld_lazy_resolve
	.type niji_machine_ld_lazy_bind, @function
	.p2align 4
niji_machine_ld_lazy_bind:
	.cfi_startproc
	.cfi_def_cfa_offset 24
	endbr64
	pushq %rbp
	.cfi_def_cfa_offset 32
	.cfi_offset %rbp, -32
	movq %rsp, %rbp
	.cfi_def_cfa_register %rbp
	pushq %rbx
	.cfi_offset %rbx, -40
	pushq %r12
	.cfi_offset %r12, -48
	pushq %rax
	pushq %rcx
	pushq %rdx
	pushq %rsi
	pushq %rdi
	pushq %r8
	pushq %r9
	pushq %r10
	/* r11 = cached save-area size, r12 = cached XSAVE component mask (0: FXSAVE). */
	movl niji_ld_lazy_xsave_size(%rip), %r11d
	testl %r11d, %r11d
	jnz 2f
	call niji_machine_ld_lazy_init
	movl niji_ld_lazy_xsave_size(%rip), %r11d
2:	movl niji_ld_lazy_xsave_mask(%rip), %r12d
	subq %r11, %rsp
	andq $-64, %rsp
	testl %r12d, %r12d
	jz 4f
	xorl %eax, %eax			/* XRSTOR needs the header's reserved words zero */
	movq %rax, 512(%rsp)
	movq %rax, 520(%rsp)
	movq %rax, 528(%rsp)
	movq %rax, 536(%rsp)
	movq %rax, 544(%rsp)
	movq %rax, 552(%rsp)
	movq %rax, 560(%rsp)
	movq %rax, 568(%rsp)
	movl %r12d, %eax
	xorl %edx, %edx
	xsave (%rsp)
	jmp 5f
4:	fxsave (%rsp)
5:	movq 8(%rbp), %rdi
	movq 16(%rbp), %rsi
	call niji_ld_lazy_resolve
	movq %rax, %r11
	testl %r12d, %r12d
	jz 6f
	movl %r12d, %eax
	xorl %edx, %edx
	xrstor (%rsp)
	jmp 7f
6:	fxrstor (%rsp)
7:	leaq -80(%rbp), %rsp
	popq %r10
	popq %r9
	popq %r8
	popq %rdi
	popq %rsi
	popq %rdx
	popq %rcx
	popq %rax
	popq %r12
	popq %rbx
	popq %rbp
	.cfi_def_cfa %rsp, 24
	addq $16, %rsp
	.cfi_def_cfa_offset 8
	jmp *%r11
	.cfi_endproc
	.size niji_machine_ld_lazy_bind, .-niji_machine_ld_lazy_bind
#endif
	.section .note.GNU-stack,"",@progbits
