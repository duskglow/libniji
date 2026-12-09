/* The stat family's direct entries (SYSCALL-WRAPPER-PLAIN-PATH; spec §13): fstat/fstat64,
 * stat/stat64, lstat/lstat64, fstatat/fstatat64 and statx are each the bare system call. None
 * is a cancellation point (§13) and every argument goes to the kernel untested: its answers
 * are the reference's (a NULL path or buffer is EFAULT, a bad descriptor EBADF before that, bad
 * flags or mask EINVAL), and the kernel's `struct stat` and `struct statx` are the C types.
 *
 * A kernel error result (-4095..-1) goes to one cold tail, `niji_machine_stat_fail`, which hands
 * it to `niji_plain_fail` (crates/boundary/src/posix/s13_filesystem.rs): errno set, -1 returned.
 * statx's ENOSYS (a kernel or seccomp policy without statx) goes to its Rust path instead,
 * `niji_statx_rest`, which emulates it with newfstatat; nothing else pays for that.
 *
 * The Rust twins (`export! { asm ... }` in s13_filesystem.rs) call these entries; the products
 * export the glibc names (`NIJI_EXPORT`). Every entry is on a 64-byte boundary (D-4.33, layout
 * contract FN-ALIGN-EXPORTS). The stack pointer never moves and no register but %rax,
 * %rcx, %r10 and %r11 is written. No .macro (the affected map reads this file for the symbols it
 * defines and uses). */

	.hidden niji_plain_fail	/* crates/boundary/src/posix/s13_filesystem.rs */
	.hidden niji_statx_rest

/* int niji_machine_fstat(int fd, struct stat *buf): fstat(2) */
	.section .text.niji_machine_fstat,"ax",@progbits
	.globl niji_machine_fstat
	.hidden niji_machine_fstat
	.type niji_machine_fstat, @function
	.p2align 6
	.cfi_startproc
niji_machine_fstat:
#ifdef NIJI_EXPORT
	.globl fstat
	.type fstat, @function
fstat:
	.globl fstat64
	.type fstat64, @function
fstat64:
#endif
	movl $5, %eax			/* SYS_fstat */
	syscall
	cmpq $-4095, %rax
	jae niji_machine_stat_fail
	ret
	.cfi_endproc
	.size niji_machine_fstat, .-niji_machine_fstat

/* int niji_machine_stat(const char *path, struct stat *buf): newfstatat(AT_FDCWD, path, buf, 0) */
	.section .text.niji_machine_stat,"ax",@progbits
	.globl niji_machine_stat
	.hidden niji_machine_stat
	.type niji_machine_stat, @function
	.p2align 6
	.cfi_startproc
niji_machine_stat:
#ifdef NIJI_EXPORT
	.globl stat
	.type stat, @function
stat:
	.globl stat64
	.type stat64, @function
stat64:
#endif
	xorl %r10d, %r10d
	movq %rsi, %rdx
	movq %rdi, %rsi
	movl $-100, %edi		/* AT_FDCWD */
	movl $262, %eax			/* SYS_newfstatat */
	syscall
	cmpq $-4095, %rax
	jae niji_machine_stat_fail
	ret
	.cfi_endproc
	.size niji_machine_stat, .-niji_machine_stat

/* int niji_machine_lstat(const char *path, struct stat *buf): newfstatat(AT_FDCWD, path, buf,
 * AT_SYMLINK_NOFOLLOW) */
	.section .text.niji_machine_lstat,"ax",@progbits
	.globl niji_machine_lstat
	.hidden niji_machine_lstat
	.type niji_machine_lstat, @function
	.p2align 6
	.cfi_startproc
niji_machine_lstat:
#ifdef NIJI_EXPORT
	.globl lstat
	.type lstat, @function
lstat:
	.globl lstat64
	.type lstat64, @function
lstat64:
#endif
	movl $0x100, %r10d		/* AT_SYMLINK_NOFOLLOW */
	movq %rsi, %rdx
	movq %rdi, %rsi
	movl $-100, %edi		/* AT_FDCWD */
	movl $262, %eax			/* SYS_newfstatat */
	syscall
	cmpq $-4095, %rax
	jae niji_machine_stat_fail
	ret
	.cfi_endproc
	.size niji_machine_lstat, .-niji_machine_lstat

/* int niji_machine_fstatat(int dirfd, const char *path, struct stat *buf, int flags): newfstatat(2) */
	.section .text.niji_machine_fstatat,"ax",@progbits
	.globl niji_machine_fstatat
	.hidden niji_machine_fstatat
	.type niji_machine_fstatat, @function
	.p2align 6
	.cfi_startproc
niji_machine_fstatat:
#ifdef NIJI_EXPORT
	.globl fstatat
	.type fstatat, @function
fstatat:
	.globl fstatat64
	.type fstatat64, @function
fstatat64:
#endif
	movq %rcx, %r10
	movl $262, %eax			/* SYS_newfstatat */
	syscall
	cmpq $-4095, %rax
	jae niji_machine_stat_fail
	ret
	.cfi_endproc
	.size niji_machine_fstatat, .-niji_machine_fstatat

/* int niji_machine_statx(int dirfd, const char *path, int flags, unsigned mask, struct statx *buf):
 * statx(2); ENOSYS to the Rust path with the arguments as they came (the system call keeps %rdi,
 * %rsi, %rdx, %r10 and %r8). */
	.section .text.niji_machine_statx,"ax",@progbits
	.globl niji_machine_statx
	.hidden niji_machine_statx
	.type niji_machine_statx, @function
	.p2align 6
	.cfi_startproc
niji_machine_statx:
#ifdef NIJI_EXPORT
	.globl statx
	.type statx, @function
statx:
#endif
	movq %rcx, %r10
	movl $332, %eax			/* SYS_statx */
	syscall
	cmpq $-4095, %rax
	jae 1f
	ret
1:	cmpq $-38, %rax			/* -ENOSYS */
	jne niji_machine_stat_fail
	movq %r10, %rcx
	jmp niji_statx_rest
	.cfi_endproc
	.size niji_machine_statx, .-niji_machine_statx

/* The shared error tail: the raw result in %rax. */
	.section .text.unlikely.niji_machine_stat_fail,"ax",@progbits
	.local niji_machine_stat_fail
	.type niji_machine_stat_fail, @function
	.cfi_startproc
niji_machine_stat_fail:
	movq %rax, %rdi
	jmp niji_plain_fail
	.cfi_endproc
	.size niji_machine_stat_fail, .-niji_machine_stat_fail
	.section .note.GNU-stack,"",@progbits
