/* Class machine: TLS descriptor entry points for libniji's ld.so (plan/ph14/design.md section 7).
 * Declared once in boundary/src/arch/.
 *
 * A TLS descriptor (R_X86_64_TLSDESC; A. Oliva, "Thread-Local Storage Descriptors for IA32 and
 * AMD64/EM64T", 2005) is two words in the object's GOT: [function, argument]. Code compiled with
 * -mtls-dialect=gnu2 loads the descriptor's address into %rax and calls *(%rax); the function
 * returns in %rax the variable's offset from the thread pointer, and the caller adds %fs:0.
 *
 * Register convention (both functions): on entry %rax = the descriptor's address; on return
 * %rax = the offset from the thread pointer. Every other general register, every vector register,
 * the x87 state and MXCSR hold their values on return. The flags are not preserved. The stack
 * pointer at entry may have any alignment: the call site may be anywhere in a function. Nothing
 * is written below the stack pointer of the caller other than this function's own frame.
 *
 * niji_machine_ld_tlsdesc_static: the argument word is the offset itself (the module's block
 * lies in the static area at a fixed offset from every thread's TP; the TPOFF arithmetic). One
 * load, no frame.
 *
 * niji_machine_ld_tlsdesc_dynamic: the fallback for a block that is not static. The argument
 * word points at a record whose first word is the resolver, an `extern "C" fn(record) -> address`
 * that returns the variable's absolute address in the calling thread; what follows its first word
 * is the resolver's own. The trampoline saves the caller-saved general registers (rcx, rdx, rsi,
 * rdi, r8-r11) and the full vector state (XSAVE of x87, SSE, AVX and AVX-512 components 0-2 and
 * 5-7, falling back to FXSAVE when OSXSAVE is disabled) in a 64-byte aligned frame whose
 * component mask and size are cached once by niji_machine_ld_tlsdesc_xsave_init. It calls the resolver
 * with the record, subtracts %fs:0 and restores every saved register before returning. */

/* Legacy FXSAVE size and the end of the 64-byte XSAVE header. */
#define TLSDESC_FXSAVE_SIZE 512
#define TLSDESC_XSAVE_HDR_END 576

	.section .bss.niji_ld_tlsdesc_xsave,"aw",@nobits
	.p2align 3
	.type niji_ld_tlsdesc_xsave_mask, @object
	.size niji_ld_tlsdesc_xsave_mask, 4
niji_ld_tlsdesc_xsave_mask:
	.long 0
	.type niji_ld_tlsdesc_xsave_size, @object
	.size niji_ld_tlsdesc_xsave_size, 4
niji_ld_tlsdesc_xsave_size:
	.long 0

	.section .text.niji_machine_ld_tlsdesc_xsave_init,"ax",@progbits
	.type niji_machine_ld_tlsdesc_xsave_init, @function
	.p2align 4
niji_machine_ld_tlsdesc_xsave_init:
	.cfi_startproc
	endbr64
	pushq %rbx
	.cfi_def_cfa_offset 16
	.cfi_offset %rbx, -16
	xorl %r8d, %r8d			/* XSAVE component mask (0: FXSAVE) */
	movl $TLSDESC_FXSAVE_SIZE, %r9d	/* FXSAVE area size */
	movl $1, %eax
	cpuid
	btl $27, %ecx			/* OSXSAVE */
	jnc 2f
	xorl %ecx, %ecx
	xgetbv
	andl $0xe7, %eax		/* x87, SSE, AVX, opmask, ZMM_Hi256, Hi16_ZMM */
	movl %eax, %r8d
	movl $TLSDESC_XSAVE_HDR_END, %r9d /* legacy area and XSAVE header */
	movl $2, %esi
1:	btl %esi, %r8d
	jnc 3f
	movl $0xd, %eax
	movl %esi, %ecx
	cpuid				/* eax = component size, ebx = component offset */
	addl %ebx, %eax
	cmpl %r9d, %eax
	cmoval %eax, %r9d
3:	incl %esi
	cmpl $8, %esi
	jb 1b
	addl $63, %r9d			/* 64-byte aligned save area */
	andl $-64, %r9d
2:	movl %r8d, niji_ld_tlsdesc_xsave_mask(%rip)
	movl %r9d, niji_ld_tlsdesc_xsave_size(%rip)
	popq %rbx
	.cfi_def_cfa_offset 8
	ret
	.cfi_endproc
	.size niji_machine_ld_tlsdesc_xsave_init, .-niji_machine_ld_tlsdesc_xsave_init

	.section .text.niji_machine_ld_tlsdesc_static,"ax",@progbits
	.globl niji_machine_ld_tlsdesc_static
	.hidden niji_machine_ld_tlsdesc_static
	.type niji_machine_ld_tlsdesc_static, @function
	.p2align 4
niji_machine_ld_tlsdesc_static:
	.cfi_startproc
	endbr64
	movq 8(%rax), %rax
	ret
	.cfi_endproc
	.size niji_machine_ld_tlsdesc_static, .-niji_machine_ld_tlsdesc_static

	.section .text.niji_machine_ld_tlsdesc_dynamic,"ax",@progbits
	.globl niji_machine_ld_tlsdesc_dynamic
	.hidden niji_machine_ld_tlsdesc_dynamic
	.type niji_machine_ld_tlsdesc_dynamic, @function
	.p2align 4
niji_machine_ld_tlsdesc_dynamic:
	.cfi_startproc
	endbr64
	pushq %rbp
	.cfi_def_cfa_offset 16
	.cfi_offset %rbp, -16
	movq %rsp, %rbp
	.cfi_def_cfa_register %rbp
	pushq %rbx
	.cfi_offset %rbx, -24
	pushq %r12
	.cfi_offset %r12, -32
	pushq %rcx
	pushq %rdx
	pushq %rsi
	pushq %rdi
	pushq %r8
	pushq %r9
	pushq %r10
	pushq %r11
	movq 8(%rax), %rbx
	/* r11d = cached save-area size, r12d = cached XSAVE component mask (0: FXSAVE). */
	movl niji_ld_tlsdesc_xsave_size(%rip), %r11d
	testl %r11d, %r11d
	jnz 2f
	andq $-16, %rsp
	call niji_machine_ld_tlsdesc_xsave_init
	movl niji_ld_tlsdesc_xsave_size(%rip), %r11d
2:	movl niji_ld_tlsdesc_xsave_mask(%rip), %r12d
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
	xsave64 (%rsp)
	jmp 5f
4:	fxsave64 (%rsp)
5:	movq %rbx, %rdi
	call *(%rdi)
	subq %fs:0, %rax
	testl %r12d, %r12d
	jz 6f
	movq %rax, %rbx
	movl %r12d, %eax
	xorl %edx, %edx
	xrstor64 (%rsp)
	movq %rbx, %rax
	jmp 7f
6:	fxrstor64 (%rsp)
7:	leaq -80(%rbp), %rsp
	popq %r11
	popq %r10
	popq %r9
	popq %r8
	popq %rdi
	popq %rsi
	popq %rdx
	popq %rcx
	popq %r12
	popq %rbx
	popq %rbp
	.cfi_def_cfa %rsp, 8
	ret
	.cfi_endproc
	.size niji_machine_ld_tlsdesc_dynamic, .-niji_machine_ld_tlsdesc_dynamic

/* niji_machine_ld_tlsdesc_ondemand: descriptor function for a block allocated per thread on first
 * access (D-27.94). The argument word points at a record [resolver, module ID, offset,
 * address of the loader's TLS generation] (boundary/src/ld/tls.rs `desc_record`). The fast path
 * reads the thread's vector (%fs:8) as `__tls_get_addr` does (ltls::lookup): word 0 equal to the
 * generation, the module not past word 1, its slot (word 1 + module) not 0; then the slot plus
 * the offset minus %fs:0 (DTP_BIAS is 0 on x86-64). Anything else (no vector, an old vector, no
 * block yet in this thread) jumps with %rax unchanged to niji_machine_ld_tlsdesc_dynamic, whose
 * resolver makes the block. Uses %rcx, %rdx and %rsi, saved on its own frame. */
	.section .text.niji_machine_ld_tlsdesc_ondemand,"ax",@progbits
	.globl niji_machine_ld_tlsdesc_ondemand
	.hidden niji_machine_ld_tlsdesc_ondemand
	.type niji_machine_ld_tlsdesc_ondemand, @function
	.p2align 4
niji_machine_ld_tlsdesc_ondemand:
	.cfi_startproc
	endbr64
	pushq %rcx
	.cfi_adjust_cfa_offset 8
	pushq %rdx
	.cfi_adjust_cfa_offset 8
	pushq %rsi
	.cfi_adjust_cfa_offset 8
	movq 8(%rax), %rsi
	movq %fs:8, %rdx
	testq %rdx, %rdx
	jz 1f
	movq 24(%rsi), %rcx
	movq (%rcx), %rcx
	cmpq %rcx, (%rdx)
	jne 1f
	movq 8(%rsi), %rcx
	cmpq 8(%rdx), %rcx
	ja 1f
	movq 8(%rdx,%rcx,8), %rdx
	testq %rdx, %rdx
	jz 1f
	addq 16(%rsi), %rdx
	subq %fs:0, %rdx
	movq %rdx, %rax
	popq %rsi
	.cfi_adjust_cfa_offset -8
	popq %rdx
	.cfi_adjust_cfa_offset -8
	popq %rcx
	.cfi_adjust_cfa_offset -8
	ret
	.cfi_adjust_cfa_offset 24
1:	popq %rsi
	.cfi_adjust_cfa_offset -8
	popq %rdx
	.cfi_adjust_cfa_offset -8
	popq %rcx
	.cfi_adjust_cfa_offset -8
	jmp niji_machine_ld_tlsdesc_dynamic
	.cfi_endproc
	.size niji_machine_ld_tlsdesc_ondemand, .-niji_machine_ld_tlsdesc_ondemand
	.section .note.GNU-stack,"",@progbits
