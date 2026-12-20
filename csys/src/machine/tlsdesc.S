/* Class machine: the TLS descriptor functions of libniji's ld.so (phase 14 DL-15 `DL-TLS-THREADS`,
 * R14-8 "TLSDESC return and fallback", plan/ph14/design.md section 7). Declared once in
 * boundary/src/arch/.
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
 * rdi, r8-r11) and the x87/SSE state (FXSAVE: x87, MXCSR, xmm0-15) in a 64-byte aligned frame,
 * calls the resolver with the record, subtracts %fs:0 and restores; it has no branch. The
 * resolver is baseline x86-64 code (SSE2, no AVX instruction), so the upper halves of the ymm/zmm
 * registers, zmm16-31 and the mask registers pass through it unchanged; FXSAVE covers everything
 * such code can change. */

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

/* The frame: 8 saved general registers (64 bytes), then the 512-byte FXSAVE area (16-aligned). */
#define TLSDESC_FRAME (64 + 512)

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
	subq $TLSDESC_FRAME, %rsp
	andq $-64, %rsp
	movq %rcx, 0(%rsp)
	movq %rdx, 8(%rsp)
	movq %rsi, 16(%rsp)
	movq %rdi, 24(%rsp)
	movq %r8, 32(%rsp)
	movq %r9, 40(%rsp)
	movq %r10, 48(%rsp)
	movq %r11, 56(%rsp)
	fxsave64 64(%rsp)
	movq 8(%rax), %rdi
	call *(%rdi)
	subq %fs:0, %rax
	fxrstor64 64(%rsp)
	movq 0(%rsp), %rcx
	movq 8(%rsp), %rdx
	movq 16(%rsp), %rsi
	movq 24(%rsp), %rdi
	movq 32(%rsp), %r8
	movq 40(%rsp), %r9
	movq 48(%rsp), %r10
	movq 56(%rsp), %r11
	movq %rbp, %rsp
	.cfi_def_cfa_register %rsp
	popq %rbp
	.cfi_def_cfa_offset 8
	ret
	.cfi_endproc
	.size niji_machine_ld_tlsdesc_dynamic, .-niji_machine_ld_tlsdesc_dynamic

/* niji_machine_ld_tlsdesc_ondemand: the descriptor function of a block made per thread on first
 * access (DL-19, D-27.94). The argument word points at a record [resolver, module ID, offset,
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
