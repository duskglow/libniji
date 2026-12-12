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
	movq $15, %rax
	syscall
	hlt
	.cfi_endproc
	.size niji_machine_restorer, .-niji_machine_restorer

/* void niji_machine_handler(int sig, siginfo_t *info, void *uc): the kernel's entry for every
 * handler a program installs through sigaction (D-11.13; crate::raw::sigaction keeps the
 * program's handler in niji_machine_handlers). In a process the runtime started it counts the
 * handler on the thread (thread block + 0x12c) and moves a saved program counter inside the
 * interruptible window (below: before its system call, or rewound to it for a restart) to the
 * window's -EINTR exit. Then it jumps to the program's handler with the kernel's arguments and
 * return address: the handler returns into the restorer above, and no frame of this entry is
 * left on the stack. The kernel passes uc in %rdx also without SA_SIGINFO. */
	.section .text.niji_machine_handler,"ax",@progbits
	.globl niji_machine_handler
	.hidden niji_machine_handler
	.type niji_machine_handler, @function
	.p2align 4
	.cfi_startproc
niji_machine_handler:
	cmpb $0, niji_machine_owned(%rip)
	je 1f
	incl %fs:0x12c
	movq 168(%rdx), %rax
	leaq niji_machine_intr_window(%rip), %r11
	cmpq %r11, %rax
	jb 1f
	leaq niji_machine_intr_window_end(%rip), %r11
	cmpq %r11, %rax
	jae 1f
	leaq niji_machine_intr_exit(%rip), %r11
	movq %r11, 168(%rdx)
1:	movslq %edi, %rax
	leaq niji_machine_handlers(%rip), %r11
	movq (%r11,%rax,8), %r11
	cmpq $1, %r11		/* SIG_DFL or SIG_IGN: changed meanwhile; nothing to run */
	jbe 2f
	xorl %eax, %eax		/* as the kernel enters a handler */
	jmp *%r11
2:	ret
	.cfi_endproc
	.size niji_machine_handler, .-niji_machine_handler

/* The program's handler for each signal 1..64 (index: the signal), read by niji_machine_handler;
 * written only by crate::raw::sigaction. */
	.section .bss.niji_machine_handlers,"aw",@nobits
	.globl niji_machine_handlers
	.hidden niji_machine_handlers
	.type niji_machine_handlers, @object
	.p2align 3
niji_machine_handlers:
	.zero 65 * 8
	.size niji_machine_handlers, .-niji_machine_handlers

/* long niji_machine_syscall_intr(const void *p): a blocking system call that a program's
 * signal handler always interrupts (D-11.13). p: the thread's cancellation word's address
 * (0), the handler count the caller saw before its own checks (8, 32 bits), the call's number
 * (16) and six arguments (24..72). Returns -ECANCELED without the call when a cancellation
 * request is due (as the cancellation window, niji_machine_syscall_cancel: the internal signal's
 * handler redirects inside this window too); else -EINTR without the call when the thread's
 * handler count (thread block + 0x12c, kept by niji_machine_handler) differs from that snapshot,
 * or when a handler interrupts the window (niji_machine_handler moves the program counter to the
 * exit); else the kernel's result. Only in a process the runtime started. */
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
	movl (%r11), %r11d
	andl $13, %r11d
	cmpl $4, %r11d
	je niji_machine_intr_cancelled
	cmpl %ecx, %fs:0x12c
	jne niji_machine_intr_exit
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
