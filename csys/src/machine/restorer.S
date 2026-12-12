/* Class machine: signal restorer trampoline (KERN: SA_RESTORER). The kernel returns from a
 * handler to this address, which invokes rt_sigreturn (15) on the signal frame. The leading
 * nop follows the convention that unwinders look one byte before a return address.
 *
 * Call-frame information (D-2.7; DWARF 5 §6.4, the LSB's .eh_frame): when the handler returns
 * here, %rsp points at the ucontext_t the kernel saved (⚑ KERN; the handler's return address
 * was the word below it). The interrupted registers are in its uc_mcontext.gregs (at 40;
 * spec/abi/layouts.tsv; R8 .. RIP below, eight bytes each), so the row says: CFA = %rsp, and
 * each register is saved at CFA + its slot. The `S` augmentation (.cfi_signal_frame) marks a
 * signal frame: the frame it returns to is the interrupted one, whose address is the next
 * instruction to run rather than a return address. The FDE starts at the nop, where an
 * unwinder looks this trampoline up. */
	.section .text.niji_machine_restorer,"ax",@progbits
	.globl niji_machine_restorer
	.type niji_machine_restorer, @function
	.p2align 6
	.cfi_startproc
	.cfi_signal_frame
	.cfi_def_cfa %rsp, 0
	.cfi_offset %r8, 40
	.cfi_offset %r9, 48
	.cfi_offset %r10, 56
	.cfi_offset %r11, 64
	.cfi_offset %r12, 72
	.cfi_offset %r13, 80
	.cfi_offset %r14, 88
	.cfi_offset %r15, 96
	.cfi_offset %rdi, 104
	.cfi_offset %rsi, 112
	.cfi_offset %rbp, 120
	.cfi_offset %rbx, 128
	.cfi_offset %rdx, 136
	.cfi_offset %rax, 144
	.cfi_offset %rcx, 152
	.cfi_offset %rsp, 160
	.cfi_offset %rip, 168
	nop
niji_machine_restorer:
	/* Count the handler on the thread (D-11.12): thread block + 0x12c, only in a process the
	 * runtime started (elsewhere the block is another library's). */
	cmpb $0, niji_machine_owned(%rip)
	je 1f
	incl %fs:0x12c
1:	/* A handler that interrupted the interruptible window (below) before its system call, or
	 * while the kernel would restart it: the call returns -EINTR without being made. */
	movq 168(%rsp), %rax
	leaq niji_machine_intr_window(%rip), %r11
	cmpq %r11, %rax
	jb 2f
	leaq niji_machine_intr_window_end(%rip), %r11
	cmpq %r11, %rax
	jae 2f
	leaq niji_machine_intr_exit(%rip), %r11
	movq %r11, 168(%rsp)
2:	movq $15, %rax
	syscall
	hlt
	.cfi_endproc
	.size niji_machine_restorer, .-niji_machine_restorer

/* long niji_machine_syscall_intr(const struct niji_intr *p): a blocking system call that a
 * signal handler always interrupts (D-11.12). p: the thread's cancellation word's address
 * (0), the handler count the caller saw before its own checks (8, 32 bits), the call's number
 * (16) and six arguments (24..72). Returns -EINTR without the call when the thread's handler
 * count (thread block + 0x12c, kept by the restorer above) differs from that snapshot, or when
 * a handler interrupts the window (the restorer moves the program counter to the exit);
 * -ECANCELED without the call when a cancellation request is due (as the cancellation window,
 * niji_machine_syscall_cancel: the internal signal's handler redirects inside this window
 * too); else the kernel's result. Only in a process the runtime started. */
	.section .text.niji_machine_syscall_intr,"ax",@progbits
	.globl niji_machine_syscall_intr
	.hidden niji_machine_syscall_intr
	.type niji_machine_syscall_intr, @function
	.globl niji_machine_intr_window
	.hidden niji_machine_intr_window
	.p2align 6
	.cfi_startproc
niji_machine_syscall_intr:
	movq 16(%rdi), %rax
	movq 40(%rdi), %rdx
	movq 48(%rdi), %r10
	movq 56(%rdi), %r8
	movq 64(%rdi), %r9
	movl 8(%rdi), %ecx
	movq (%rdi), %r11
	movq 32(%rdi), %rsi
	movq 24(%rdi), %rdi
niji_machine_intr_window:
	cmpl %ecx, %fs:0x12c
	jne niji_machine_intr_exit
	movl (%r11), %r11d
	andl $13, %r11d
	cmpl $4, %r11d
	je niji_machine_intr_cancelled
	syscall
niji_machine_intr_window_end:
	ret
niji_machine_intr_exit:
	movq $-4, %rax		/* -EINTR */
	ret
niji_machine_intr_cancelled:
	movq $-125, %rax		/* -ECANCELED */
	ret
	.cfi_endproc
	.size niji_machine_syscall_intr, .-niji_machine_syscall_intr

/* void niji_machine_intr_bounds(uintptr_t out[3]): the interruptible window's start, end and
 * cancelled exit, for the internal signal's handler. */
	.section .text.niji_machine_intr_bounds,"ax",@progbits
	.globl niji_machine_intr_bounds
	.hidden niji_machine_intr_bounds
	.type niji_machine_intr_bounds, @function
	.p2align 4
niji_machine_intr_bounds:
	leaq niji_machine_intr_window(%rip), %rax
	movq %rax, (%rdi)
	leaq niji_machine_intr_window_end(%rip), %rax
	movq %rax, 8(%rdi)
	leaq niji_machine_intr_cancelled(%rip), %rax
	movq %rax, 16(%rdi)
	ret
	.size niji_machine_intr_bounds, .-niji_machine_intr_bounds
	.section .note.GNU-stack,"",@progbits
