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

/* time_t niji_machine_time(time_t *t): direct `time` entry (D-23.16). When the vDSO `time` slot
 * is resolved, tail-jumps straight into it with no frame and no intermediate thunk; otherwise
 * tail-jumps to `niji_hot_time_slow` (Rust) to resolve or fall back to the syscall. */
	.section .text.niji_machine_time,"ax",@progbits
	.hidden niji_hot_time_slow	/* crates/boundary/src/posix/s23_time.rs */
	.globl niji_machine_time
	.hidden niji_machine_time
	.type niji_machine_time, @function
	.p2align 6
	.cfi_startproc
niji_machine_time:
#ifdef NIJI_EXPORT
	.globl time
	.type time, @function
time:
#endif
	movq niji_machine_vdso_time(%rip), %rax
	testq %rax, %rax
	jz niji_hot_time_slow
	jmp *%rax
	.cfi_endproc
	.size niji_machine_time, .-niji_machine_time

/* void niji_machine_set_vdso_time(uintptr_t fn): publish the resolved vDSO `time` pointer. */
	.section .text.niji_machine_set_vdso_time,"ax",@progbits
	.globl niji_machine_set_vdso_time
	.hidden niji_machine_set_vdso_time
	.type niji_machine_set_vdso_time, @function
	.p2align 4
niji_machine_set_vdso_time:
	movq %rdi, niji_machine_vdso_time(%rip)
	ret
	.size niji_machine_set_vdso_time, .-niji_machine_set_vdso_time

/* Private vDSO `time` slot in the startup aux phase cluster alongside `VDSO_FNS`. */
	.section .bss.niji.phase.start.2aux.niji_machine_vdso_time,"aw",@nobits
	.p2align 3
	.type niji_machine_vdso_time, @object
	.size niji_machine_vdso_time, 8
niji_machine_vdso_time:
	.space 8

	.text
	.section .note.GNU-stack,"",@progbits
