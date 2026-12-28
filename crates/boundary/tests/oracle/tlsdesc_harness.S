/* Test harness for csys/src/machine/tlsdesc.S (crates/boundary/tests/dl_tls_threads.rs): calls a
 * TLS descriptor function the way -mtls-dialect=gnu2 code does, with every register under test
 * loaded from a known state (and 4 KiB of dirty stack below %rsp so unzeroed XSAVE header words
 * fault deterministically), and records every register after the call.
 *
 * struct state (tlsdesc_abi.c): 0..103 general registers, 104 rax, 112..367 xmm0..xmm15,
 *   368 MXCSR, 372 x87 control word.
 * struct avx_state: 0..103 general registers, 104 rax, 112..623 ymm0..ymm15, 624 MXCSR, 628 FCW.
 * struct avx512_state: 0..103 general registers, 104 rax, 112..2159 zmm0..zmm31, 2160..2175
 *   k0..k7, 2176 MXCSR, 2180 FCW.
 *
 * void tlsdesc_call*(void *desc, const struct *in, struct *out, long misalign)
 *   %rdi = descriptor (its address goes in %rax for the call), %rsi = in, %rdx = out,
 *   %rcx = bytes (0 or 8) by which %rsp is moved off 16-byte alignment at the call. */

#define G(i) (8 * (i))
#define RAX 104
#define XMM(i) (112 + 16 * (i))
#define MXCSR 368
#define FCW 372

#define YMM(i) (112 + 32 * (i))
#define AVX_MXCSR 624
#define AVX_FCW 628

#define ZMM(i) (112 + 64 * (i))
#define KREG(i) (2160 + 2 * (i))
#define AVX512_MXCSR 2176
#define AVX512_FCW 2180

	.section .rodata
	.p2align 6
.Lvec_clobber:
	.fill 64, 1, 0x5a

	.text
	.globl tlsdesc_call
	.type tlsdesc_call, @function
	.p2align 4
tlsdesc_call:
	endbr64
	pushq %rbp
	movq %rsp, %rbp
	pushq %rbx
	pushq %r12
	pushq %r13
	pushq %r14
	pushq %r15
	movq %rdx, -48(%rbp)
	movq %rdi, -56(%rbp)
	leaq -64(%rbp), %rsp
	subq %rcx, %rsp
	subq $4096, %rsp
	movq %rsp, %rdi
	movl $512, %ecx
	movabsq $0xaaaaaaaaaaaaaaaa, %rax
	cld
	rep stosq
	addq $4096, %rsp
	ldmxcsr MXCSR(%rsi)
	fldcw FCW(%rsi)
	movdqu XMM(0)(%rsi), %xmm0
	movdqu XMM(1)(%rsi), %xmm1
	movdqu XMM(2)(%rsi), %xmm2
	movdqu XMM(3)(%rsi), %xmm3
	movdqu XMM(4)(%rsi), %xmm4
	movdqu XMM(5)(%rsi), %xmm5
	movdqu XMM(6)(%rsi), %xmm6
	movdqu XMM(7)(%rsi), %xmm7
	movdqu XMM(8)(%rsi), %xmm8
	movdqu XMM(9)(%rsi), %xmm9
	movdqu XMM(10)(%rsi), %xmm10
	movdqu XMM(11)(%rsi), %xmm11
	movdqu XMM(12)(%rsi), %xmm12
	movdqu XMM(13)(%rsi), %xmm13
	movdqu XMM(14)(%rsi), %xmm14
	movdqu XMM(15)(%rsi), %xmm15
	movq G(0)(%rsi), %rbx
	movq G(1)(%rsi), %rcx
	movq G(2)(%rsi), %rdx
	movq G(4)(%rsi), %rdi
	movq G(5)(%rsi), %r8
	movq G(6)(%rsi), %r9
	movq G(7)(%rsi), %r10
	movq G(8)(%rsi), %r11
	movq G(9)(%rsi), %r12
	movq G(10)(%rsi), %r13
	movq G(11)(%rsi), %r14
	movq G(12)(%rsi), %r15
	movq G(3)(%rsi), %rsi
	movq -56(%rbp), %rax
	call *(%rax)
	pushq %rsi
	movq -48(%rbp), %rsi
	movq %rax, RAX(%rsi)
	movq %rbx, G(0)(%rsi)
	movq %rcx, G(1)(%rsi)
	movq %rdx, G(2)(%rsi)
	movq %rdi, G(4)(%rsi)
	movq %r8, G(5)(%rsi)
	movq %r9, G(6)(%rsi)
	movq %r10, G(7)(%rsi)
	movq %r11, G(8)(%rsi)
	movq %r12, G(9)(%rsi)
	movq %r13, G(10)(%rsi)
	movq %r14, G(11)(%rsi)
	movq %r15, G(12)(%rsi)
	popq %rax
	movq %rax, G(3)(%rsi)
	movdqu %xmm0, XMM(0)(%rsi)
	movdqu %xmm1, XMM(1)(%rsi)
	movdqu %xmm2, XMM(2)(%rsi)
	movdqu %xmm3, XMM(3)(%rsi)
	movdqu %xmm4, XMM(4)(%rsi)
	movdqu %xmm5, XMM(5)(%rsi)
	movdqu %xmm6, XMM(6)(%rsi)
	movdqu %xmm7, XMM(7)(%rsi)
	movdqu %xmm8, XMM(8)(%rsi)
	movdqu %xmm9, XMM(9)(%rsi)
	movdqu %xmm10, XMM(10)(%rsi)
	movdqu %xmm11, XMM(11)(%rsi)
	movdqu %xmm12, XMM(12)(%rsi)
	movdqu %xmm13, XMM(13)(%rsi)
	movdqu %xmm14, XMM(14)(%rsi)
	movdqu %xmm15, XMM(15)(%rsi)
	stmxcsr MXCSR(%rsi)
	fnstcw FCW(%rsi)
	/* The harness's own state back to the C defaults before returning to C. */
	pushq $0x1f80
	ldmxcsr (%rsp)
	movw $0x037f, (%rsp)
	fldcw (%rsp)
	leaq -40(%rbp), %rsp
	popq %r15
	popq %r14
	popq %r13
	popq %r12
	popq %rbx
	popq %rbp
	ret
	.size tlsdesc_call, .-tlsdesc_call

	.globl tlsdesc_call_avx
	.type tlsdesc_call_avx, @function
	.p2align 4
tlsdesc_call_avx:
	endbr64
	pushq %rbp
	movq %rsp, %rbp
	pushq %rbx
	pushq %r12
	pushq %r13
	pushq %r14
	pushq %r15
	movq %rdx, -48(%rbp)
	movq %rdi, -56(%rbp)
	leaq -64(%rbp), %rsp
	subq %rcx, %rsp
	subq $4096, %rsp
	movq %rsp, %rdi
	movl $512, %ecx
	movabsq $0xaaaaaaaaaaaaaaaa, %rax
	cld
	rep stosq
	addq $4096, %rsp
	ldmxcsr AVX_MXCSR(%rsi)
	fldcw AVX_FCW(%rsi)
	vmovdqu YMM(0)(%rsi), %ymm0
	vmovdqu YMM(1)(%rsi), %ymm1
	vmovdqu YMM(2)(%rsi), %ymm2
	vmovdqu YMM(3)(%rsi), %ymm3
	vmovdqu YMM(4)(%rsi), %ymm4
	vmovdqu YMM(5)(%rsi), %ymm5
	vmovdqu YMM(6)(%rsi), %ymm6
	vmovdqu YMM(7)(%rsi), %ymm7
	vmovdqu YMM(8)(%rsi), %ymm8
	vmovdqu YMM(9)(%rsi), %ymm9
	vmovdqu YMM(10)(%rsi), %ymm10
	vmovdqu YMM(11)(%rsi), %ymm11
	vmovdqu YMM(12)(%rsi), %ymm12
	vmovdqu YMM(13)(%rsi), %ymm13
	vmovdqu YMM(14)(%rsi), %ymm14
	vmovdqu YMM(15)(%rsi), %ymm15
	movq G(0)(%rsi), %rbx
	movq G(1)(%rsi), %rcx
	movq G(2)(%rsi), %rdx
	movq G(4)(%rsi), %rdi
	movq G(5)(%rsi), %r8
	movq G(6)(%rsi), %r9
	movq G(7)(%rsi), %r10
	movq G(8)(%rsi), %r11
	movq G(9)(%rsi), %r12
	movq G(10)(%rsi), %r13
	movq G(11)(%rsi), %r14
	movq G(12)(%rsi), %r15
	movq G(3)(%rsi), %rsi
	movq -56(%rbp), %rax
	call *(%rax)
	pushq %rsi
	movq -48(%rbp), %rsi
	movq %rax, RAX(%rsi)
	movq %rbx, G(0)(%rsi)
	movq %rcx, G(1)(%rsi)
	movq %rdx, G(2)(%rsi)
	movq %rdi, G(4)(%rsi)
	movq %r8, G(5)(%rsi)
	movq %r9, G(6)(%rsi)
	movq %r10, G(7)(%rsi)
	movq %r11, G(8)(%rsi)
	movq %r12, G(9)(%rsi)
	movq %r13, G(10)(%rsi)
	movq %r14, G(11)(%rsi)
	movq %r15, G(12)(%rsi)
	popq %rax
	movq %rax, G(3)(%rsi)
	vmovdqu %ymm0, YMM(0)(%rsi)
	vmovdqu %ymm1, YMM(1)(%rsi)
	vmovdqu %ymm2, YMM(2)(%rsi)
	vmovdqu %ymm3, YMM(3)(%rsi)
	vmovdqu %ymm4, YMM(4)(%rsi)
	vmovdqu %ymm5, YMM(5)(%rsi)
	vmovdqu %ymm6, YMM(6)(%rsi)
	vmovdqu %ymm7, YMM(7)(%rsi)
	vmovdqu %ymm8, YMM(8)(%rsi)
	vmovdqu %ymm9, YMM(9)(%rsi)
	vmovdqu %ymm10, YMM(10)(%rsi)
	vmovdqu %ymm11, YMM(11)(%rsi)
	vmovdqu %ymm12, YMM(12)(%rsi)
	vmovdqu %ymm13, YMM(13)(%rsi)
	vmovdqu %ymm14, YMM(14)(%rsi)
	vmovdqu %ymm15, YMM(15)(%rsi)
	vzeroupper
	stmxcsr AVX_MXCSR(%rsi)
	fnstcw AVX_FCW(%rsi)
	pushq $0x1f80
	ldmxcsr (%rsp)
	movw $0x037f, (%rsp)
	fldcw (%rsp)
	leaq -40(%rbp), %rsp
	popq %r15
	popq %r14
	popq %r13
	popq %r12
	popq %rbx
	popq %rbp
	ret
	.size tlsdesc_call_avx, .-tlsdesc_call_avx

	.globl tlsdesc_call_avx512
	.type tlsdesc_call_avx512, @function
	.p2align 4
tlsdesc_call_avx512:
	endbr64
	pushq %rbp
	movq %rsp, %rbp
	pushq %rbx
	pushq %r12
	pushq %r13
	pushq %r14
	pushq %r15
	movq %rdx, -48(%rbp)
	movq %rdi, -56(%rbp)
	leaq -64(%rbp), %rsp
	subq %rcx, %rsp
	subq $4096, %rsp
	movq %rsp, %rdi
	movl $512, %ecx
	movabsq $0xaaaaaaaaaaaaaaaa, %rax
	cld
	rep stosq
	addq $4096, %rsp
	ldmxcsr AVX512_MXCSR(%rsi)
	fldcw AVX512_FCW(%rsi)
	vmovdqu64 ZMM(0)(%rsi), %zmm0
	vmovdqu64 ZMM(1)(%rsi), %zmm1
	vmovdqu64 ZMM(2)(%rsi), %zmm2
	vmovdqu64 ZMM(3)(%rsi), %zmm3
	vmovdqu64 ZMM(4)(%rsi), %zmm4
	vmovdqu64 ZMM(5)(%rsi), %zmm5
	vmovdqu64 ZMM(6)(%rsi), %zmm6
	vmovdqu64 ZMM(7)(%rsi), %zmm7
	vmovdqu64 ZMM(8)(%rsi), %zmm8
	vmovdqu64 ZMM(9)(%rsi), %zmm9
	vmovdqu64 ZMM(10)(%rsi), %zmm10
	vmovdqu64 ZMM(11)(%rsi), %zmm11
	vmovdqu64 ZMM(12)(%rsi), %zmm12
	vmovdqu64 ZMM(13)(%rsi), %zmm13
	vmovdqu64 ZMM(14)(%rsi), %zmm14
	vmovdqu64 ZMM(15)(%rsi), %zmm15
	vmovdqu64 ZMM(16)(%rsi), %zmm16
	vmovdqu64 ZMM(17)(%rsi), %zmm17
	vmovdqu64 ZMM(18)(%rsi), %zmm18
	vmovdqu64 ZMM(19)(%rsi), %zmm19
	vmovdqu64 ZMM(20)(%rsi), %zmm20
	vmovdqu64 ZMM(21)(%rsi), %zmm21
	vmovdqu64 ZMM(22)(%rsi), %zmm22
	vmovdqu64 ZMM(23)(%rsi), %zmm23
	vmovdqu64 ZMM(24)(%rsi), %zmm24
	vmovdqu64 ZMM(25)(%rsi), %zmm25
	vmovdqu64 ZMM(26)(%rsi), %zmm26
	vmovdqu64 ZMM(27)(%rsi), %zmm27
	vmovdqu64 ZMM(28)(%rsi), %zmm28
	vmovdqu64 ZMM(29)(%rsi), %zmm29
	vmovdqu64 ZMM(30)(%rsi), %zmm30
	vmovdqu64 ZMM(31)(%rsi), %zmm31
	kmovw KREG(0)(%rsi), %k0
	kmovw KREG(1)(%rsi), %k1
	kmovw KREG(2)(%rsi), %k2
	kmovw KREG(3)(%rsi), %k3
	kmovw KREG(4)(%rsi), %k4
	kmovw KREG(5)(%rsi), %k5
	kmovw KREG(6)(%rsi), %k6
	kmovw KREG(7)(%rsi), %k7
	movq G(0)(%rsi), %rbx
	movq G(1)(%rsi), %rcx
	movq G(2)(%rsi), %rdx
	movq G(4)(%rsi), %rdi
	movq G(5)(%rsi), %r8
	movq G(6)(%rsi), %r9
	movq G(7)(%rsi), %r10
	movq G(8)(%rsi), %r11
	movq G(9)(%rsi), %r12
	movq G(10)(%rsi), %r13
	movq G(11)(%rsi), %r14
	movq G(12)(%rsi), %r15
	movq G(3)(%rsi), %rsi
	movq -56(%rbp), %rax
	call *(%rax)
	pushq %rsi
	movq -48(%rbp), %rsi
	movq %rax, RAX(%rsi)
	movq %rbx, G(0)(%rsi)
	movq %rcx, G(1)(%rsi)
	movq %rdx, G(2)(%rsi)
	movq %rdi, G(4)(%rsi)
	movq %r8, G(5)(%rsi)
	movq %r9, G(6)(%rsi)
	movq %r10, G(7)(%rsi)
	movq %r11, G(8)(%rsi)
	movq %r12, G(9)(%rsi)
	movq %r13, G(10)(%rsi)
	movq %r14, G(11)(%rsi)
	movq %r15, G(12)(%rsi)
	popq %rax
	movq %rax, G(3)(%rsi)
	vmovdqu64 %zmm0, ZMM(0)(%rsi)
	vmovdqu64 %zmm1, ZMM(1)(%rsi)
	vmovdqu64 %zmm2, ZMM(2)(%rsi)
	vmovdqu64 %zmm3, ZMM(3)(%rsi)
	vmovdqu64 %zmm4, ZMM(4)(%rsi)
	vmovdqu64 %zmm5, ZMM(5)(%rsi)
	vmovdqu64 %zmm6, ZMM(6)(%rsi)
	vmovdqu64 %zmm7, ZMM(7)(%rsi)
	vmovdqu64 %zmm8, ZMM(8)(%rsi)
	vmovdqu64 %zmm9, ZMM(9)(%rsi)
	vmovdqu64 %zmm10, ZMM(10)(%rsi)
	vmovdqu64 %zmm11, ZMM(11)(%rsi)
	vmovdqu64 %zmm12, ZMM(12)(%rsi)
	vmovdqu64 %zmm13, ZMM(13)(%rsi)
	vmovdqu64 %zmm14, ZMM(14)(%rsi)
	vmovdqu64 %zmm15, ZMM(15)(%rsi)
	vmovdqu64 %zmm16, ZMM(16)(%rsi)
	vmovdqu64 %zmm17, ZMM(17)(%rsi)
	vmovdqu64 %zmm18, ZMM(18)(%rsi)
	vmovdqu64 %zmm19, ZMM(19)(%rsi)
	vmovdqu64 %zmm20, ZMM(20)(%rsi)
	vmovdqu64 %zmm21, ZMM(21)(%rsi)
	vmovdqu64 %zmm22, ZMM(22)(%rsi)
	vmovdqu64 %zmm23, ZMM(23)(%rsi)
	vmovdqu64 %zmm24, ZMM(24)(%rsi)
	vmovdqu64 %zmm25, ZMM(25)(%rsi)
	vmovdqu64 %zmm26, ZMM(26)(%rsi)
	vmovdqu64 %zmm27, ZMM(27)(%rsi)
	vmovdqu64 %zmm28, ZMM(28)(%rsi)
	vmovdqu64 %zmm29, ZMM(29)(%rsi)
	vmovdqu64 %zmm30, ZMM(30)(%rsi)
	vmovdqu64 %zmm31, ZMM(31)(%rsi)
	kmovw %k0, KREG(0)(%rsi)
	kmovw %k1, KREG(1)(%rsi)
	kmovw %k2, KREG(2)(%rsi)
	kmovw %k3, KREG(3)(%rsi)
	kmovw %k4, KREG(4)(%rsi)
	kmovw %k5, KREG(5)(%rsi)
	kmovw %k6, KREG(6)(%rsi)
	kmovw %k7, KREG(7)(%rsi)
	vzeroupper
	stmxcsr AVX512_MXCSR(%rsi)
	fnstcw AVX512_FCW(%rsi)
	pushq $0x1f80
	ldmxcsr (%rsp)
	movw $0x037f, (%rsp)
	fldcw (%rsp)
	leaq -40(%rbp), %rsp
	popq %r15
	popq %r14
	popq %r13
	popq %r12
	popq %rbx
	popq %rbp
	ret
	.size tlsdesc_call_avx512, .-tlsdesc_call_avx512

/* A resolver that changes everything a baseline C function may change: every caller-saved general
 * register, xmm0-15, MXCSR (rounding toward zero) and the x87 control word (single precision).
 * Returns record[1], the address the test chose. */
	.globl clobber_resolver
	.type clobber_resolver, @function
	.p2align 4
clobber_resolver:
	endbr64
	movq 8(%rdi), %rax
	movabsq $0x5a5a5a5a5a5a5a5a, %rcx
	movq %rcx, %rdx
	movq %rcx, %rsi
	movq %rcx, %rdi
	movq %rcx, %r8
	movq %rcx, %r9
	movq %rcx, %r10
	movq %rcx, %r11
	pcmpeqd %xmm0, %xmm0
	pcmpeqd %xmm1, %xmm1
	pcmpeqd %xmm2, %xmm2
	pcmpeqd %xmm3, %xmm3
	pcmpeqd %xmm4, %xmm4
	pcmpeqd %xmm5, %xmm5
	pcmpeqd %xmm6, %xmm6
	pcmpeqd %xmm7, %xmm7
	pcmpeqd %xmm8, %xmm8
	pcmpeqd %xmm9, %xmm9
	pcmpeqd %xmm10, %xmm10
	pcmpeqd %xmm11, %xmm11
	pcmpeqd %xmm12, %xmm12
	pcmpeqd %xmm13, %xmm13
	pcmpeqd %xmm14, %xmm14
	pcmpeqd %xmm15, %xmm15
	pushq $0x7f80
	ldmxcsr (%rsp)
	movw $0x007f, (%rsp)
	fldcw (%rsp)
	popq %rcx
	movq %rdx, %rcx
	ret
	.size clobber_resolver, .-clobber_resolver

/* A resolver that clobbers every caller-saved general register, all 16 ymm0-15 registers, executes
 * vzeroupper (zeroing upper 128-bit lanes), and alters MXCSR and FCW. Pure AVX1. */
	.globl avx_clobber_resolver
	.type avx_clobber_resolver, @function
	.p2align 4
avx_clobber_resolver:
	endbr64
	movq 8(%rdi), %rax
	movabsq $0x5a5a5a5a5a5a5a5a, %rcx
	movq %rcx, %rdx
	movq %rcx, %rsi
	movq %rcx, %rdi
	movq %rcx, %r8
	movq %rcx, %r9
	movq %rcx, %r10
	movq %rcx, %r11
	vmovdqu .Lvec_clobber(%rip), %ymm0
	vmovdqu .Lvec_clobber(%rip), %ymm1
	vmovdqu .Lvec_clobber(%rip), %ymm2
	vmovdqu .Lvec_clobber(%rip), %ymm3
	vmovdqu .Lvec_clobber(%rip), %ymm4
	vmovdqu .Lvec_clobber(%rip), %ymm5
	vmovdqu .Lvec_clobber(%rip), %ymm6
	vmovdqu .Lvec_clobber(%rip), %ymm7
	vmovdqu .Lvec_clobber(%rip), %ymm8
	vmovdqu .Lvec_clobber(%rip), %ymm9
	vmovdqu .Lvec_clobber(%rip), %ymm10
	vmovdqu .Lvec_clobber(%rip), %ymm11
	vmovdqu .Lvec_clobber(%rip), %ymm12
	vmovdqu .Lvec_clobber(%rip), %ymm13
	vmovdqu .Lvec_clobber(%rip), %ymm14
	vmovdqu .Lvec_clobber(%rip), %ymm15
	vzeroupper
	pushq $0x7f80
	ldmxcsr (%rsp)
	movw $0x007f, (%rsp)
	fldcw (%rsp)
	popq %rcx
	movq %rdx, %rcx
	ret
	.size avx_clobber_resolver, .-avx_clobber_resolver

/* A resolver that clobbers every caller-saved general register, all 32 zmm0-31 registers, all 8
 * opmask registers k0-k7, executes vzeroupper, and alters MXCSR and FCW. Pure AVX-512F. */
	.globl avx512_clobber_resolver
	.type avx512_clobber_resolver, @function
	.p2align 4
avx512_clobber_resolver:
	endbr64
	movq 8(%rdi), %rax
	movl $0x5a5a, %ecx
	kmovw %ecx, %k0
	kmovw %ecx, %k1
	kmovw %ecx, %k2
	kmovw %ecx, %k3
	kmovw %ecx, %k4
	kmovw %ecx, %k5
	kmovw %ecx, %k6
	kmovw %ecx, %k7
	movabsq $0x5a5a5a5a5a5a5a5a, %rcx
	movq %rcx, %rdx
	movq %rcx, %rsi
	movq %rcx, %rdi
	movq %rcx, %r8
	movq %rcx, %r9
	movq %rcx, %r10
	movq %rcx, %r11
	vmovdqu64 .Lvec_clobber(%rip), %zmm0
	vmovdqu64 .Lvec_clobber(%rip), %zmm1
	vmovdqu64 .Lvec_clobber(%rip), %zmm2
	vmovdqu64 .Lvec_clobber(%rip), %zmm3
	vmovdqu64 .Lvec_clobber(%rip), %zmm4
	vmovdqu64 .Lvec_clobber(%rip), %zmm5
	vmovdqu64 .Lvec_clobber(%rip), %zmm6
	vmovdqu64 .Lvec_clobber(%rip), %zmm7
	vmovdqu64 .Lvec_clobber(%rip), %zmm8
	vmovdqu64 .Lvec_clobber(%rip), %zmm9
	vmovdqu64 .Lvec_clobber(%rip), %zmm10
	vmovdqu64 .Lvec_clobber(%rip), %zmm11
	vmovdqu64 .Lvec_clobber(%rip), %zmm12
	vmovdqu64 .Lvec_clobber(%rip), %zmm13
	vmovdqu64 .Lvec_clobber(%rip), %zmm14
	vmovdqu64 .Lvec_clobber(%rip), %zmm15
	vmovdqu64 .Lvec_clobber(%rip), %zmm16
	vmovdqu64 .Lvec_clobber(%rip), %zmm17
	vmovdqu64 .Lvec_clobber(%rip), %zmm18
	vmovdqu64 .Lvec_clobber(%rip), %zmm19
	vmovdqu64 .Lvec_clobber(%rip), %zmm20
	vmovdqu64 .Lvec_clobber(%rip), %zmm21
	vmovdqu64 .Lvec_clobber(%rip), %zmm22
	vmovdqu64 .Lvec_clobber(%rip), %zmm23
	vmovdqu64 .Lvec_clobber(%rip), %zmm24
	vmovdqu64 .Lvec_clobber(%rip), %zmm25
	vmovdqu64 .Lvec_clobber(%rip), %zmm26
	vmovdqu64 .Lvec_clobber(%rip), %zmm27
	vmovdqu64 .Lvec_clobber(%rip), %zmm28
	vmovdqu64 .Lvec_clobber(%rip), %zmm29
	vmovdqu64 .Lvec_clobber(%rip), %zmm30
	vmovdqu64 .Lvec_clobber(%rip), %zmm31
	vzeroupper
	pushq $0x7f80
	ldmxcsr (%rsp)
	movw $0x007f, (%rsp)
	fldcw (%rsp)
	popq %rcx
	movq %rdx, %rcx
	ret
	.size avx512_clobber_resolver, .-avx512_clobber_resolver
	.section .note.GNU-stack,"",@progbits
