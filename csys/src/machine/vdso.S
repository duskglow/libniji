/* Class machine: call a vDSO function by address (spec Appendix A.2 vDSO).
 * niji_machine_vcall2(fn, a, b) and niji_machine_vcall3(fn, a, b, c) tail-call fn.
 * niji_machine_vtail1(a, fn) and niji_machine_vtail2(a, b, fn) take fn last, so the arguments are
 * already in place and the entry is the jump alone (the per-call time and gettimeofday).
 * They are labels inside vcall3's section: a program's first time or
 * gettimeofday keeps that section in the start-up hot group (the order's alias rule). */
	.text
	.section .text.niji_machine_vcall2,"ax",@progbits
	.globl niji_machine_vcall2
	.type niji_machine_vcall2, @function
	.p2align 6
niji_machine_vcall2:
	movq %rdi, %rax
	movq %rsi, %rdi
	movq %rdx, %rsi
	jmp *%rax
	.size niji_machine_vcall2, .-niji_machine_vcall2
	.text
	.text
	.section .text.niji_machine_vcall3,"ax",@progbits
	.globl niji_machine_vcall3
	.type niji_machine_vcall3, @function
	.p2align 6
niji_machine_vcall3:
	movq %rdi, %rax
	movq %rsi, %rdi
	movq %rdx, %rsi
	movq %rcx, %rdx
	jmp *%rax
	.size niji_machine_vcall3, .-niji_machine_vcall3
	.globl niji_machine_vtail1
	.type niji_machine_vtail1, @function
	.p2align 4
niji_machine_vtail1:
	jmp *%rsi
	.size niji_machine_vtail1, .-niji_machine_vtail1
	.globl niji_machine_vtail2
	.type niji_machine_vtail2, @function
	.p2align 4
niji_machine_vtail2:
	jmp *%rdx
	.size niji_machine_vtail2, .-niji_machine_vtail2
	.text
	.section .note.GNU-stack,"",@progbits
