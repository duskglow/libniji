/* Class machine: direct copy, fill, and compare entries (D-4.22, D-4.23, D-4.41).
 *
 * Under NIJI_EXPORT these provide `memset`, `memcpy`, `memmove`, `mempcpy`, `memcmp`, `bcmp`, and
 * `__memcmpeq` directly with no Rust hop (versioned from spec/abi/versions.tsv). Test builds expose
 * only `niji_machine_*`, called by the Rust twins in crates/boundary/src/hot/mem.rs.
 *
 * NULL folding: while `niji_machine_fold_limit` is 64 (written by crates/boundary/src/dispatch.rs),
 * 1-64 byte classes let NULL fault on page zero instead of testing it explicitly (0 returns without
 * touching memory). 65-128 copy and 65-256 fill check NULL explicitly (tail-jumping to Rust on
 * NULL); 129-256 copy is folded while `niji_machine_move_long` is nonzero (D-4.55). Other sizes
 * tail-jump to `.Lmove_long` (AVX2 mid-range) or `niji_hot_*_rest`.
 *
 * Contract: reads only [s, s + n), writes only [d, d + n), loads all source bytes into registers
 * before storing so overlapping regions move safely (memcpy is memmove, D-4.2), returns d. Uses
 * baseline SSE2 except AVX2 paths gated on `niji_machine_avx2` (D-4.25). Every entry is `.p2align 6`
 * (D-4.33). No `.macro` outside the classed section (the affected map parses symbols directly). */

	.section .text.niji_machine_memmove,"ax",@progbits
	.hidden niji_hot_move_rest  /* crates/boundary/src/posix/s04_strings.rs */
	.hidden niji_hot_fill_rest
	.hidden niji_hot_fill_large

/* void *niji_machine_memmove(void *d, const void *s, size_t n): 129-256 (folded with NULL folding
 * on, see .Lmove_129) four 32-byte blocks from each end (AVX2) or eight 16-byte ones (SSE2), 65-128 two
 * 32-byte blocks from each end (AVX2) or four 16-byte ones (SSE2), 33-64 two
 * 16-byte blocks from each end, 16-32 one from each end, 8-15 two 8-byte words, 4-7 two 4-byte words, 2-3 two 2-byte
 * words, 1 one byte, 0 nothing; other sizes in Rust. */
	.globl niji_machine_memmove
	.hidden niji_machine_memmove
	.type niji_machine_memmove, @function
	.p2align 6
niji_machine_memmove:
#ifdef NIJI_EXPORT
	.globl memmove
	.type memmove, @function
memmove:
	.globl memcpy
	.type memcpy, @function
memcpy:
#endif
	movq %rdi, %rax
	cmpq niji_machine_fold_limit(%rip), %rdx
	ja .Lmove_big
/* The folded classes: they never write %rax, so niji_machine_mempcpy enters here with d + n. */
.Lmove_small:
	cmpq $32, %rdx
	ja .Lmove_33
	cmpq $16, %rdx
	jb .Lmove_lt16
	movups (%rsi), %xmm0
	movups -16(%rsi,%rdx), %xmm1
	movups %xmm0, (%rdi)
	movups %xmm1, -16(%rdi,%rdx)
	ret
.Lmove_33:
	movups (%rsi), %xmm0
	movups 16(%rsi), %xmm1
	movups -32(%rsi,%rdx), %xmm2
	movups -16(%rsi,%rdx), %xmm3
	movups %xmm0, (%rdi)
	movups %xmm1, 16(%rdi)
	movups %xmm2, -32(%rdi,%rdx)
	movups %xmm3, -16(%rdi,%rdx)
	ret
.Lmove_lt16:
	cmpq $8, %rdx
	jb .Lmove_lt8
	movq (%rsi), %rcx
	movq -8(%rsi,%rdx), %r8
	movq %rcx, (%rdi)
	movq %r8, -8(%rdi,%rdx)
	ret
.Lmove_lt8:
	cmpq $4, %rdx
	jb .Lmove_lt4
	movl (%rsi), %ecx
	movl -4(%rsi,%rdx), %r8d
	movl %ecx, (%rdi)
	movl %r8d, -4(%rdi,%rdx)
	ret
.Lmove_lt4:
	cmpq $2, %rdx
	jb .Lmove_one
	movzwl (%rsi), %ecx
	movzwl -2(%rsi,%rdx), %r8d
	movw %cx, (%rdi)
	movw %r8w, -2(%rdi,%rdx)
	ret
.Lmove_one:
	testq %rdx, %rdx
	jz .Lmove_none
	movzbl (%rsi), %ecx
	movb %cl, (%rdi)
.Lmove_none:
	ret
/* 65-128 after explicit NULL tests on d and s (n - 65 <= 63 unsigned), 129-256 folded below while
 * `niji_machine_move_long` is nonzero. Uses two (65-128) or four (129-256) 32-byte AVX2 blocks from
 * each end when AVX2 is active, or four/eight 16-byte SSE2 blocks otherwise. NULL, 1-64 with folding
 * off, and other sizes fall back to Rust. */
.Lmove_big:
	leaq -65(%rdx), %rcx
	cmpq $63, %rcx
	ja .Lmove_129
	testq %rdi, %rdi
	jz niji_hot_move_rest
	testq %rsi, %rsi
	jz niji_hot_move_rest
.Lmove_65:
	cmpb $0, niji_machine_avx2(%rip)
	je .Lmove_65_sse2
	vmovdqu (%rsi), %ymm0
	vmovdqu 32(%rsi), %ymm1
	vmovdqu -64(%rsi,%rdx), %ymm2
	vmovdqu -32(%rsi,%rdx), %ymm3
	vmovdqu %ymm0, (%rdi)
	vmovdqu %ymm1, 32(%rdi)
	vmovdqu %ymm2, -64(%rdi,%rdx)
	vmovdqu %ymm3, -32(%rdi,%rdx)
	vzeroupper
	ret
.Lmove_65_sse2:
	movups (%rsi), %xmm0
	movups 16(%rsi), %xmm1
	movups 32(%rsi), %xmm2
	movups 48(%rsi), %xmm3
	movups -64(%rsi,%rdx), %xmm4
	movups -48(%rsi,%rdx), %xmm5
	movups -32(%rsi,%rdx), %xmm6
	movups -16(%rsi,%rdx), %xmm7
	movups %xmm0, (%rdi)
	movups %xmm1, 16(%rdi)
	movups %xmm2, 32(%rdi)
	movups %xmm3, 48(%rdi)
	movups %xmm4, -64(%rdi,%rdx)
	movups %xmm5, -48(%rdi,%rdx)
	movups %xmm6, -32(%rdi,%rdx)
	movups %xmm7, -16(%rdi,%rdx)
	ret
/* 129-256 folded copy (D-4.55): no NULL test. `niji_machine_move_long` holds 256 (AVX2 + fold),
 * (2^63 | 256) (SSE2 + fold), or 0 (off), combining range check, fold gate, and ISA selection in one
 * load. Larger or unfolded sizes take `.Lmove_long` (AVX2 > 256) or `niji_hot_move_rest`.
 * Order invariant: loads s[0..] first and finishes all loads before the first store, so NULL s
 * faults on page zero before writing d, and NULL d faults on its first store within [0, 256). */
.Lmove_129:
	movq niji_machine_move_long(%rip), %rcx
	testq %rcx, %rcx
	js .Lmove_129_sse2_gate
	cmpq %rcx, %rdx
	ja .Lmove_long
.Lmove_129_avx2:
	vmovdqu (%rsi), %ymm0
	vmovdqu 32(%rsi), %ymm1
	vmovdqu 64(%rsi), %ymm2
	vmovdqu 96(%rsi), %ymm3
	vmovdqu -128(%rsi,%rdx), %ymm4
	vmovdqu -96(%rsi,%rdx), %ymm5
	vmovdqu -64(%rsi,%rdx), %ymm6
	vmovdqu -32(%rsi,%rdx), %ymm7
	vmovdqu %ymm0, (%rdi)
	vmovdqu %ymm1, 32(%rdi)
	vmovdqu %ymm2, 64(%rdi)
	vmovdqu %ymm3, 96(%rdi)
	vmovdqu %ymm4, -128(%rdi,%rdx)
	vmovdqu %ymm5, -96(%rdi,%rdx)
	vmovdqu %ymm6, -64(%rdi,%rdx)
	vmovdqu %ymm7, -32(%rdi,%rdx)
	vzeroupper
	ret
.Lmove_129_sse2_gate:
	btrq $63, %rcx			/* the SSE2 mark off: 256 */
	cmpq %rcx, %rdx
	ja niji_hot_move_rest
.Lmove_129_sse2:
	movups (%rsi), %xmm0
	movups 16(%rsi), %xmm1
	movups 32(%rsi), %xmm2
	movups 48(%rsi), %xmm3
	movups 64(%rsi), %xmm4
	movups 80(%rsi), %xmm5
	movups 96(%rsi), %xmm6
	movups 112(%rsi), %xmm7
	movups -128(%rsi,%rdx), %xmm8
	movups -112(%rsi,%rdx), %xmm9
	movups -96(%rsi,%rdx), %xmm10
	movups -80(%rsi,%rdx), %xmm11
	movups -64(%rsi,%rdx), %xmm12
	movups -48(%rsi,%rdx), %xmm13
	movups -32(%rsi,%rdx), %xmm14
	movups -16(%rsi,%rdx), %xmm15
	movups %xmm0, (%rdi)
	movups %xmm1, 16(%rdi)
	movups %xmm2, 32(%rdi)
	movups %xmm3, 48(%rdi)
	movups %xmm4, 64(%rdi)
	movups %xmm5, 80(%rdi)
	movups %xmm6, 96(%rdi)
	movups %xmm7, 112(%rdi)
	movups %xmm8, -128(%rdi,%rdx)
	movups %xmm9, -112(%rdi,%rdx)
	movups %xmm10, -96(%rdi,%rdx)
	movups %xmm11, -80(%rdi,%rdx)
	movups %xmm12, -64(%rdi,%rdx)
	movups %xmm13, -48(%rdi,%rdx)
	movups %xmm14, -32(%rdi,%rdx)
	movups %xmm15, -16(%rdi,%rdx)
	ret
/* 257 bytes up to min(ERMS window start, AVX2_COPY_END): direct AVX2 copy after explicit NULL tests.
 * `niji_machine_move_span` holds span_end - 257 when AVX2 is active (else 0), so one unsigned check
 * on n - 257 tests range, window, and flag together (n < 257 wraps above every span). Reached only
 * from the AVX2 side of the 129-256 gate; NULL or out-of-span sizes go to `niji_hot_move_rest`. */
.Lmove_long:
	leaq -257(%rdx), %rcx
	cmpq niji_machine_move_span(%rip), %rcx
	jae niji_hot_move_rest
	testq %rdi, %rdi
	jz niji_hot_move_rest
	testq %rsi, %rsi
	jz niji_hot_move_rest
	jmp niji_machine_move_avx2_entry
/* void niji_machine_move_mid(void *d, const void *s, size_t n): the library's internal copy
 * (crates/boundary/src/hot/mem.rs `internal_move`, D-X.15) for 65 <= n <= 256 with d and s non-NULL
 * (its contract; no NULL tests, no range test beyond the class split): the classes above. Returns
 * nothing (rax is not set). */
	.globl niji_machine_move_mid
	.hidden niji_machine_move_mid
	.type niji_machine_move_mid, @function
niji_machine_move_mid:
	cmpq $128, %rdx
	jbe .Lmove_65
	cmpb $0, niji_machine_avx2(%rip)
	je .Lmove_129_sse2
	jmp .Lmove_129_avx2
	.size niji_machine_move_mid, .-niji_machine_move_mid
#ifdef NIJI_EXPORT
	.size memcpy, .-memcpy
	.size memmove, .-memmove
#endif
	.size niji_machine_memmove, .-niji_machine_memmove

/* void *niji_machine_mempcpy(void *d, const void *s, size_t n): memmove's copy, returning d + n
 * (`mempcpy` and `__mempcpy` under NIJI_EXPORT). Folded classes enter with %rax = d + n (which they
 * preserve); larger sizes call `niji_machine_memmove` and add saved n (the push also aligns %rsp). */
	.section .text.niji_machine_mempcpy,"ax",@progbits
	.globl niji_machine_mempcpy
	.hidden niji_machine_mempcpy
	.type niji_machine_mempcpy, @function
	.p2align 6			/* exported entries are 64-byte aligned (D-4.33) */
niji_machine_mempcpy:
#ifdef NIJI_EXPORT
	.globl mempcpy
	.type mempcpy, @function
mempcpy:
	.globl __mempcpy
	.type __mempcpy, @function
__mempcpy:
#endif
	leaq (%rdi,%rdx), %rax
	cmpq niji_machine_fold_limit(%rip), %rdx
	jbe .Lmove_small
	pushq %rdx
	call niji_machine_memmove
	popq %rdx
	addq %rdx, %rax
	ret
#ifdef NIJI_EXPORT
	.size mempcpy, .-mempcpy
	.size __mempcpy, .-__mempcpy
#endif
	.size niji_machine_mempcpy, .-niji_machine_mempcpy

/* The classed entries (D-4.53; docs/design/loadtime-entry.md sections 4-5):
 * one page-aligned input section of two 4096-byte pages with the same slot layout. Page 0 holds the
 * SSE2 bodies at the exported labels (correct on every x86-64, and what runs before start-up step 4);
 * page 1 the AVX2 bodies, assembled for page 0's address: every reference that leaves the page is
 * biased by +4096 (XREF, the macro argument `bias`), so it is right once page 1 lies at page 0's
 * address. At start-up on the AVX2 class (`classed::install`) one `mremap` moves page 1 over
 * page 0; nothing is ever written. Neither page refers to page 0 or page 1 through XREF; jumps
 * within a page need nothing. Both bodies are leaf code with no stack adjustment.
 * The section keeps the name of its first slot's function section, so the hot-text grouping
 * (the build's traced hot-text.list, `niji_machine_memset`) still places it with the start-up code.
 * Slot offsets (one set for both pages; `.org` fails the build when a body outgrows its slot): */
#define NIJI_SLOT_MEMSET 0
#define NIJI_SLOT_CLASSED_ID 4032
#define NIJI_CLASSED_PAGE 4096

/* void *niji_machine_memset(void *d, int c, size_t n), (unsigned char)c: 16 and more bytes take
 * (unsigned char)c in all 16 bytes of xmm0 (movd, punpcklbw, pshuflw, punpcklqdq: the low byte
 * only, whatever the int's other bytes) and store 16-byte blocks from each end (1, 2, 4 or 8 per end
 * for 16-32, 33-64, 65-128, 129-256; on the AVX2 page 129-256 four 32-byte blocks per end instead,
 * with no flag test on either page); 8-15 two 4-byte words from each end, 4-7 one 4-byte word from each
 * end, 2-3 one 2-byte word from each end, 1 one byte, 0 nothing; other sizes in Rust.
 * `bias` is XREF: 0 on page 0, 4096 on page 1. `avx2` selects the 129-256 class. */
	.macro NIJI_MEMSET_BODY bias, avx2
	movq %rdi, %rax
	cmpq niji_machine_fold_limit+\bias(%rip), %rdx
	ja .Lset_big\@
	cmpq $32, %rdx
	ja .Lset_33\@
	cmpq $16, %rdx
	jb .Lset_lt16\@
	movd %esi, %xmm0
	punpcklbw %xmm0, %xmm0
	pshuflw $0, %xmm0, %xmm0
	punpcklqdq %xmm0, %xmm0
	movups %xmm0, (%rdi)
	movups %xmm0, -16(%rdi,%rdx)
	ret
.Lset_33\@:
	movd %esi, %xmm0
	punpcklbw %xmm0, %xmm0
	pshuflw $0, %xmm0, %xmm0
	punpcklqdq %xmm0, %xmm0
	movups %xmm0, (%rdi)
	movups %xmm0, 16(%rdi)
	movups %xmm0, -32(%rdi,%rdx)
	movups %xmm0, -16(%rdi,%rdx)
	ret
.Lset_lt16\@:
	movzbl %sil, %ecx
	imull $0x01010101, %ecx, %ecx
	cmpq $8, %rdx
	jb .Lset_lt8\@
	movl %ecx, (%rdi)
	movl %ecx, 4(%rdi)
	movl %ecx, -8(%rdi,%rdx)
	movl %ecx, -4(%rdi,%rdx)
	ret
.Lset_lt8\@:
	cmpq $4, %rdx
	jb .Lset_lt4\@
	movl %ecx, (%rdi)
	movl %ecx, -4(%rdi,%rdx)
	ret
.Lset_lt4\@:
	cmpq $2, %rdx
	jb .Lset_one\@
	movw %cx, (%rdi)
	movw %cx, -2(%rdi,%rdx)
	ret
.Lset_one\@:
	testq %rdx, %rdx
	jz .Lset_none\@
	movb %cl, (%rdi)
.Lset_none\@:
	ret
/* Not folded: 65-256 here after the explicit NULL test (129-256 straight-line, no loop); a NULL d,
 * 1-128 without folding, and every other size go to Rust. The
 * 65-128 class is `n <= niji_machine_set_mid` (128 with folding on, so n > 64 here; 0 with
 * folding off, so every n goes on: one compare against memory, no subtraction), then one unsigned
 * compare n - 129 <= 127 for 129-256. */
.Lset_big\@:
	cmpq niji_machine_set_mid+\bias(%rip), %rdx
	ja .Lset_129\@
	testq %rdi, %rdi
	jz niji_hot_fill_rest+\bias
	movd %esi, %xmm0
	punpcklbw %xmm0, %xmm0
	pshuflw $0, %xmm0, %xmm0
	punpcklqdq %xmm0, %xmm0
	movups %xmm0, (%rdi)
	movups %xmm0, 16(%rdi)
	movups %xmm0, 32(%rdi)
	movups %xmm0, 48(%rdi)
	movups %xmm0, -64(%rdi,%rdx)
	movups %xmm0, -48(%rdi,%rdx)
	movups %xmm0, -32(%rdi,%rdx)
	movups %xmm0, -16(%rdi,%rdx)
	ret
.Lset_129\@:
	leaq -129(%rdx), %rcx
	cmpq $127, %rcx
	ja .Lset_out\@				/* n < 129 (the wrapped compare) with folding off, or n > 256 */
	testq %rdi, %rdi
	jz niji_hot_fill_rest+\bias
	.if \avx2
	vmovd %esi, %xmm0
	vpbroadcastb %xmm0, %ymm0
	vmovdqu %ymm0, (%rdi)
	vmovdqu %ymm0, 32(%rdi)
	vmovdqu %ymm0, 64(%rdi)
	vmovdqu %ymm0, 96(%rdi)
	vmovdqu %ymm0, -128(%rdi,%rdx)
	vmovdqu %ymm0, -96(%rdi,%rdx)
	vmovdqu %ymm0, -64(%rdi,%rdx)
	vmovdqu %ymm0, -32(%rdi,%rdx)
	vzeroupper
	ret
	.else
	movd %esi, %xmm0
	punpcklbw %xmm0, %xmm0
	pshuflw $0, %xmm0, %xmm0
	punpcklqdq %xmm0, %xmm0
	movups %xmm0, (%rdi)
	movups %xmm0, 16(%rdi)
	movups %xmm0, 32(%rdi)
	movups %xmm0, 48(%rdi)
	movups %xmm0, 64(%rdi)
	movups %xmm0, 80(%rdi)
	movups %xmm0, 96(%rdi)
	movups %xmm0, 112(%rdi)
	movups %xmm0, -128(%rdi,%rdx)
	movups %xmm0, -112(%rdi,%rdx)
	movups %xmm0, -96(%rdi,%rdx)
	movups %xmm0, -80(%rdi,%rdx)
	movups %xmm0, -64(%rdi,%rdx)
	movups %xmm0, -48(%rdi,%rdx)
	movups %xmm0, -32(%rdi,%rdx)
	movups %xmm0, -16(%rdi,%rdx)
	ret
	.endif
/* Above 256: dispatch mirrors `hot::bulk_fill`. From `niji_machine_fill_erms_from` (at least 257;
 * usize::MAX without ERMS or before startup selection), uses `rep stosb` from d when d is 64-byte
 * aligned, else stores the first 64 bytes unaligned and runs `rep stosb` from the first 64-byte
 * boundary above d, except the class's vector gap (`niji_machine_fill_gap_from` <= n < `_to`,
 * `cpu::FillWindow`); otherwise uses the AVX2 fill when AVX2 is active. NULL d and all other cases
 * go to `hot::fill_large`. Sizes below 129 (folding off) fail both size tests. */
.Lset_out\@:
	cmpq niji_machine_fill_erms_from+\bias(%rip), %rdx
	jae .Lset_window\@
	cmpq $256, %rdx
	jbe .Lset_rest\@
.Lset_vector\@:
	testq %rdi, %rdi
	jz niji_hot_fill_large+\bias
	cmpb $0, niji_machine_avx2+\bias(%rip)
	je niji_hot_fill_large+\bias
	jmp niji_machine_fill_avx2_entry+\bias
/* The vector gap: one fused compare on the `rep stosb` path while the class has none (from = usize::MAX). */
.Lset_window\@:
	cmpq niji_machine_fill_gap_from+\bias(%rip), %rdx
	jae .Lset_gap\@
/* A 64-byte-aligned d (NULL included) takes `rep stosb` over all n from d: the head
 * stores and the alignment below would only end at the boundary `rep stosb` starts from anyway.
 * An unaligned d is not NULL, so the alignment test stands in for the NULL test on that path. */
.Lset_erms\@:
	testb $63, %dil
	jnz .Lset_erms_head\@
	testq %rdi, %rdi
	jz niji_hot_fill_large+\bias
	movq %rdx, %rcx
	movl %esi, %eax				/* al = (unsigned char)c */
	rep stosb
	movq %rdi, %rax
	subq %rdx, %rax				/* d: rdi ends at d + n */
	ret
.Lset_erms_head\@:
	movzbl %sil, %eax
	imull $0x01010101, %eax, %eax		/* al = (unsigned char)c for rep stosb, the 16-byte block below */
	movd %eax, %xmm0
	pshufd $0, %xmm0, %xmm0
	movups %xmm0, (%rdi)
	movups %xmm0, 16(%rdi)
	movups %xmm0, 32(%rdi)
	movups %xmm0, 48(%rdi)
	leaq (%rdi,%rdx), %rcx			/* the end */
	movq %rdi, %rdx				/* d, the return value */
	addq $64, %rdi
	andq $-64, %rdi				/* the first 64-byte boundary above d: d < rdi < d + 64 < end */
	subq %rdi, %rcx
	rep stosb
	movq %rdx, %rax
	ret
.Lset_gap\@:
	cmpq niji_machine_fill_gap_to+\bias(%rip), %rdx
	jb .Lset_vector\@
	jmp .Lset_erms\@
.Lset_rest\@:
	jmp niji_hot_fill_rest+\bias
	.endm

	.section .text.niji_machine_memset,"ax",@progbits
	.balign NIJI_CLASSED_PAGE
	.globl niji_classed_page0
	.hidden niji_classed_page0
niji_classed_page0:
/* Page 0, the SSE2 page. LAYOUT(CLASSED-XREF): both pages hold the same slots at the same offsets. */
	.org niji_classed_page0 + NIJI_SLOT_MEMSET
	.globl niji_machine_memset
	.hidden niji_machine_memset
	.type niji_machine_memset, @function
niji_machine_memset:
#ifdef NIJI_EXPORT
	.globl memset
	.type memset, @function
memset:
#endif
	NIJI_MEMSET_BODY 0, 0
#ifdef NIJI_EXPORT
	.size memset, .-memset
#endif
	.size niji_machine_memset, .-niji_machine_memset
/* unsigned niji_classed_id(void): which page is live at page 0's address (0 SSE2, 1 AVX2), for
 * the start-up's record and the tests (`classed::live_page`). */
	.org niji_classed_page0 + NIJI_SLOT_CLASSED_ID
	.globl niji_classed_id
	.hidden niji_classed_id
	.type niji_classed_id, @function
niji_classed_id:
	movl $0, %eax
	ret
	.size niji_classed_id, .-niji_classed_id
	.org niji_classed_page0 + NIJI_CLASSED_PAGE
/* Page 1, the AVX2 page: the same slots, XREF = +4096, local names at the same offsets. */
niji_classed_page1:
	.org niji_classed_page1 + NIJI_SLOT_MEMSET
	.type niji_machine_memset_avx2, @function
niji_machine_memset_avx2:
	NIJI_MEMSET_BODY NIJI_CLASSED_PAGE, 1
	.size niji_machine_memset_avx2, .-niji_machine_memset_avx2
	.org niji_classed_page1 + NIJI_SLOT_CLASSED_ID
	.type niji_classed_id_avx2, @function
niji_classed_id_avx2:
	movl $1, %eax
	ret
	.size niji_classed_id_avx2, .-niji_classed_id_avx2
	.org niji_classed_page1 + NIJI_CLASSED_PAGE

/* int niji_machine_compare(const void *a, const void *b, size_t n): direct `memcmp` entry (D-4.23).
 * Reads only [a, a + n) and [b, b + n). Returns -1, 0, or 1.
 *
 * Size dispatch via two carry tests on `n - 65`:
 * - `n - 65 + cmp_wide` carries for 33-64 (AVX2 + fold): two overlapping 32-byte blocks.
 * - `+ cmp_low` carries for 8-32 (or 8-64 without AVX2): 8-byte bswap head probe, then last word
 *   (8-16), two 16-byte SSE2 blocks (17-32), or word@8 + three SSE2 blocks (33-64 without AVX2).
 * - No carry, sign clear (n > 64): `n <= cmp_long` (2048 with AVX2 + fold) enters folded AVX2
 *   (32-byte head probe faults on page zero for NULL, then 65-128 three-block AND, 129-256
 *   straight-line, 289-8 KiB single-branch 256-byte loop, >8 KiB 128-byte loop at `.Lcmp_huge`).
 *   Larger AVX2 sizes check NULL at `.Lcmp_avx_long`; non-AVX2 enters `.Lcmp_sse_mid`/`.Lcmp_sse_long`.
 * - No carry, sign set (n <= 64): explicit NULL tests for 0-7 (or 8-64 with folding off ->
 *   `niji_hot_compare_rest`), overlapping 4-byte/2-byte/1-byte end reads.
 *
 * Concurrent-writer safety (D-4.21): differing block masks locate the first differing byte index,
 * re-read that pair to order (-1/1), and tail-jump to `niji_hot_compare_rescan` (rcx = index) if
 * the re-read bytes now match. */
	.section .text.niji_machine_compare,"ax",@progbits
	.hidden niji_hot_compare_rest  /* crates/boundary/src/posix/s04_strings.rs */
	.hidden niji_hot_compare_tail
	.hidden niji_hot_compare_big
	.hidden niji_hot_compare_rescan
	.globl niji_machine_compare
	.hidden niji_machine_compare
	.type niji_machine_compare, @function
	.p2align 6
niji_machine_compare:
#ifdef NIJI_EXPORT
	.globl memcmp
	.type memcmp, @function
memcmp:
#endif
	leaq -65(%rdx), %rax
	addq niji_machine_cmp_wide(%rip), %rax
	jc .Lcmp_wide
	addq niji_machine_cmp_low(%rip), %rax
	jnc .Lcmp_other
	movq (%rdi), %rax
	movq (%rsi), %rcx
	bswapq %rax
	bswapq %rcx
	cmpq %rcx, %rax
	jne .Lcmp_sign
	cmpq $16, %rdx
	ja .Lcmp_17
	movq -8(%rdi,%rdx), %rax
	movq -8(%rsi,%rdx), %rcx
	cmpq %rcx, %rax
	jne .Lcmp_order
	xorl %eax, %eax
	ret
.Lcmp_17:
	cmpq $32, %rdx
	ja .Lcmp_33
	movdqu (%rdi), %xmm0
	movdqu (%rsi), %xmm1
	pcmpeqb %xmm1, %xmm0
	movdqu -16(%rdi,%rdx), %xmm1
	movdqu -16(%rsi,%rdx), %xmm2
	pcmpeqb %xmm2, %xmm1
	pand %xmm0, %xmm1
	pmovmskb %xmm1, %eax
	subl $0xffff, %eax
	jne .Lcmp_diff16
	ret
.Lcmp_diff16:
	pmovmskb %xmm0, %ecx
	xorl $0xffff, %ecx
	jnz .Lcmp_first
	bsfl %eax, %ecx
	leaq -16(%rdx,%rcx), %rcx
	jmp .Lcmp_byte
.Lcmp_33:
	movq 8(%rdi), %rax
	movq 8(%rsi), %rcx
	cmpq %rcx, %rax
	jne .Lcmp_order
	movdqu 16(%rdi), %xmm0
	movdqu 16(%rsi), %xmm1
	pcmpeqb %xmm1, %xmm0
	movdqu -32(%rdi,%rdx), %xmm1
	movdqu -32(%rsi,%rdx), %xmm2
	pcmpeqb %xmm2, %xmm1
	movdqu -16(%rdi,%rdx), %xmm2
	movdqu -16(%rsi,%rdx), %xmm3
	pcmpeqb %xmm3, %xmm2
	pand %xmm0, %xmm2
	pand %xmm1, %xmm2
	pmovmskb %xmm2, %eax
	subl $0xffff, %eax
	jne .Lcmp_diff33
	ret
.Lcmp_diff33:
	pmovmskb %xmm0, %ecx
	movl $16, %r8d
	xorl $0xffff, %ecx
	jnz .Lcmp_at
	pmovmskb %xmm1, %ecx
	leaq -32(%rdx), %r8
	xorl $0xffff, %ecx
	jnz .Lcmp_at
	leaq -16(%rdx), %r8
	movl %eax, %ecx
.Lcmp_at:
	bsfl %ecx, %ecx
	addq %r8, %rcx
	jmp .Lcmp_byte
.Lcmp_wide:
	movq (%rdi), %rax
	movq (%rsi), %rcx
	cmpq %rcx, %rax
	jne .Lcmp_order
	vmovdqu (%rdi), %ymm0
	vmovdqu -32(%rdi,%rdx), %ymm1
	vpcmpeqb (%rsi), %ymm0, %ymm0
	vpcmpeqb -32(%rsi,%rdx), %ymm1, %ymm1
	vpmovmskb %ymm0, %ecx
	incl %ecx
	jnz .Lcmp_first_w
	vpmovmskb %ymm1, %eax
	vzeroupper
	incl %eax
	jne .Lcmp_last
	ret
.Lcmp_last:
	bsfl %eax, %ecx
	leaq -32(%rdx,%rcx), %rcx
	jmp .Lcmp_byte
.Lcmp_first_w:
	vzeroupper
.Lcmp_first:
	bsfl %ecx, %ecx
.Lcmp_byte:
	movzbl (%rdi,%rcx), %eax
	cmpb (%rsi,%rcx), %al
	je niji_hot_compare_rescan
	sbbl %eax, %eax
	orl $1, %eax
	ret
.Lcmp_order:
	bswapq %rax
	bswapq %rcx
	cmpq %rcx, %rax
	sbbl %eax, %eax
	orl $1, %eax
	ret
.Lcmp_other:
	jns .Lcmp_big
	testq %rdi, %rdi
	je niji_hot_compare_rest
	testq %rsi, %rsi
	je niji_hot_compare_rest
	cmpq $4, %rdx
	jae .Lcmp_4
	cmpl $2, %edx
	jb .Lcmp_01
	movzwl (%rdi), %eax
	cmpw (%rsi), %ax
	jne .Lcmp_h2
	movzwl -2(%rdi,%rdx), %eax
	cmpw -2(%rsi,%rdx), %ax
	jne .Lcmp_t2
	xorl %eax, %eax
	ret
.Lcmp_4:
	cmpq $8, %rdx
	jae niji_hot_compare_rest
	movl (%rdi), %eax
	cmpl (%rsi), %eax
	jne .Lcmp_h4
	movl -4(%rdi,%rdx), %eax
	cmpl -4(%rsi,%rdx), %eax
	jne .Lcmp_t4
	xorl %eax, %eax
	ret
.Lcmp_01:
	testl %edx, %edx
	je .Lcmp_none
	movzbl (%rdi), %eax
	cmpb (%rsi), %al
	jne .Lcmp_sign
.Lcmp_none:
	xorl %eax, %eax
	ret
.Lcmp_h2:
	movzwl (%rsi), %ecx
	bswapl %eax
	bswapl %ecx
	cmpl %ecx, %eax
	je niji_hot_compare_rest
	sbbl %eax, %eax
	orl $1, %eax
	ret
.Lcmp_t2:
	movzwl -2(%rsi,%rdx), %ecx
	bswapl %eax
	bswapl %ecx
	cmpl %ecx, %eax
	je niji_hot_compare_rest
	sbbl %eax, %eax
	orl $1, %eax
	ret
.Lcmp_h4:
	movl (%rsi), %ecx
	bswapl %eax
	bswapl %ecx
	cmpl %ecx, %eax
	je niji_hot_compare_rest
	sbbl %eax, %eax
	orl $1, %eax
	ret
.Lcmp_t4:
	movl -4(%rsi,%rdx), %ecx
	bswapl %eax
	bswapl %ecx
	cmpl %ecx, %eax
	je niji_hot_compare_rest
.Lcmp_sign:
	sbbl %eax, %eax
	orl $1, %eax
	ret
.Lcmp_big:
	cmpq niji_machine_cmp_long(%rip), %rdx
	ja .Lcmp_sse_mid
.Lcmp_big_load:
	vmovdqu (%rdi), %ymm0
	vpcmpeqb (%rsi), %ymm0, %ymm0
	vpmovmskb %ymm0, %ecx
	incl %ecx
	jne .Lcmp_big_head
	cmpq $128, %rdx
	ja .Lcmp_long
.Lcmp_big_blocks:
	vmovdqu 32(%rdi), %ymm1
	vmovdqu -64(%rdi,%rdx), %ymm2
	vmovdqu -32(%rdi,%rdx), %ymm3
	vpcmpeqb 32(%rsi), %ymm1, %ymm1
	vpcmpeqb -64(%rsi,%rdx), %ymm2, %ymm2
	vpcmpeqb -32(%rsi,%rdx), %ymm3, %ymm3
	vpand %ymm2, %ymm1, %ymm0
	vpand %ymm3, %ymm0, %ymm0
	vpmovmskb %ymm0, %eax
	incl %eax
	jne .Lcmp_big_diff
	vzeroupper
	ret
.Lcmp_big_diff:
	vpmovmskb %ymm1, %ecx
	vpmovmskb %ymm2, %r8d
	vzeroupper
	incl %ecx
	jne .Lcmp_big_32
	incl %r8d
	jne .Lcmp_big_mid
	bsfl %eax, %ecx
	leaq -32(%rdx,%rcx), %rcx
	jmp .Lcmp_big_byte
.Lcmp_big_mid:
	bsfl %r8d, %ecx
	leaq -64(%rdx,%rcx), %rcx
	jmp .Lcmp_big_byte
.Lcmp_big_32:
	bsfl %ecx, %ecx
	addq $32, %rcx
	jmp .Lcmp_big_byte
.Lcmp_big_head:
	vzeroupper
	bsfl %ecx, %ecx
.Lcmp_big_byte:
	movzbl (%rdi,%rcx), %eax
	cmpb (%rsi,%rcx), %al
	je niji_hot_compare_rescan
	sbbl %eax, %eax
	orl $1, %eax
	ret
.Lcmp_long:
	cmpq $160, %rdx
	jbe .Lcmp_160
	cmpq $256, %rdx
	jbe .Lcmp_256
	movq %rsi, %r11
	subq %rdi, %r11
	cmpq $8192, %rdx
	ja .Lcmp_huge
	leaq -256(%rdi,%rdx), %r8
	leaq (%r8,%r11), %rcx
	movl $288, %r9d
	subq %rdx, %r9
	jns .Lcmp_long_rest
.Lcmp_long_loop:
	vmovdqu (%r8,%r9), %ymm1
	vmovdqu 32(%r8,%r9), %ymm2
	vmovdqu 64(%r8,%r9), %ymm3
	vmovdqu 96(%r8,%r9), %ymm4
	vmovdqu 128(%r8,%r9), %ymm6
	vmovdqu 160(%r8,%r9), %ymm7
	vmovdqu 192(%r8,%r9), %ymm8
	vmovdqu 224(%r8,%r9), %ymm9
	vpcmpeqb (%rcx,%r9), %ymm1, %ymm1
	vpcmpeqb 32(%rcx,%r9), %ymm2, %ymm2
	vpcmpeqb 64(%rcx,%r9), %ymm3, %ymm3
	vpcmpeqb 96(%rcx,%r9), %ymm4, %ymm4
	vpcmpeqb 128(%rcx,%r9), %ymm6, %ymm6
	vpcmpeqb 160(%rcx,%r9), %ymm7, %ymm7
	vpcmpeqb 192(%rcx,%r9), %ymm8, %ymm8
	vpcmpeqb 224(%rcx,%r9), %ymm9, %ymm9
	vpand %ymm2, %ymm1, %ymm5
	vpand %ymm4, %ymm3, %ymm12
	vpand %ymm7, %ymm6, %ymm10
	vpand %ymm9, %ymm8, %ymm13
	vpand %ymm12, %ymm5, %ymm5
	vpand %ymm13, %ymm10, %ymm10
	vpand %ymm10, %ymm5, %ymm11
	vptest %ymm0, %ymm11
	sbbq %r10, %r10
	addq $256, %r9
	andq %r9, %r10
	js .Lcmp_long_loop
	vptest %ymm0, %ymm11
	jnc .Lcmp_long_wide_diff
.Lcmp_long_rest:
	addq %r8, %r9
	subq $-128, %r8
	cmpq %r8, %r9
	jae .Lcmp_long_last
	vmovdqu (%r9,%r11), %ymm1
	vmovdqu 32(%r9,%r11), %ymm2
	vmovdqu 64(%r9,%r11), %ymm3
	vmovdqu 96(%r9,%r11), %ymm4
	vpcmpeqb (%r9), %ymm1, %ymm1
	vpcmpeqb 32(%r9), %ymm2, %ymm2
	vpcmpeqb 64(%r9), %ymm3, %ymm3
	vpcmpeqb 96(%r9), %ymm4, %ymm4
	vpand %ymm2, %ymm1, %ymm5
	vpand %ymm4, %ymm3, %ymm6
	vpand %ymm6, %ymm5, %ymm5
	vptest %ymm0, %ymm5
	jnc .Lcmp_long_diff
.Lcmp_long_last:
	movq %r8, %r9
	vmovdqu (%r9,%r11), %ymm1
	vmovdqu 32(%r9,%r11), %ymm2
	vmovdqu 64(%r9,%r11), %ymm3
	vmovdqu 96(%r9,%r11), %ymm4
	vpcmpeqb (%r9), %ymm1, %ymm1
	vpcmpeqb 32(%r9), %ymm2, %ymm2
	vpcmpeqb 64(%r9), %ymm3, %ymm3
	vpcmpeqb 96(%r9), %ymm4, %ymm4
	vpand %ymm2, %ymm1, %ymm5
	vpand %ymm4, %ymm3, %ymm6
	vpand %ymm6, %ymm5, %ymm5
	vptest %ymm0, %ymm5
	jnc .Lcmp_long_diff
	vzeroupper
	xorl %eax, %eax
	ret
/* Above 8 KiB: 128-byte steps from byte 32 with a cursor in a. On Gracemont-class cores the
 * 256-byte step's sixteen load sites, each
 * striding 256 bytes, leave more of an L2-resident stream to demand misses (memcmp_64k: 308
 * against 214 L2-hit loads and 6% more cycles per call), and the trip count is long enough here
 * that the one mispredicted exit is noise. The last chunk at n - 128 follows as for the shorter sizes. */
.Lcmp_huge:
	leaq 32(%rdi), %r9
	leaq -128(%rdi,%rdx), %r8
.Lcmp_huge_loop:
	vmovdqu (%r9,%r11), %ymm1
	vmovdqu 32(%r9,%r11), %ymm2
	vmovdqu 64(%r9,%r11), %ymm3
	vmovdqu 96(%r9,%r11), %ymm4
	vpcmpeqb (%r9), %ymm1, %ymm1
	vpcmpeqb 32(%r9), %ymm2, %ymm2
	vpcmpeqb 64(%r9), %ymm3, %ymm3
	vpcmpeqb 96(%r9), %ymm4, %ymm4
	vpand %ymm2, %ymm1, %ymm5
	vpand %ymm4, %ymm3, %ymm6
	vpand %ymm6, %ymm5, %ymm5
	vptest %ymm0, %ymm5
	jnc .Lcmp_long_diff
	subq $-128, %r9
	cmpq %r8, %r9
	jb .Lcmp_huge_loop
	jmp .Lcmp_long_last
/* A differing 256-byte step: r9 is 256 past its start (an offset from r8). Its first half
 * (ymm1-ymm4, ANDed in ymm5) differing goes to .Lcmp_long_diff as is, else the second half's
 * masks (ymm6-ymm9) move into ymm1-ymm4 and the cursor 128 further. */
.Lcmp_long_wide_diff:
	leaq -256(%r8,%r9), %r9
	vptest %ymm0, %ymm5
	jnc .Lcmp_long_diff
	subq $-128, %r9
	vmovdqa %ymm6, %ymm1
	vmovdqa %ymm7, %ymm2
	vmovdqa %ymm8, %ymm3
	vmovdqa %ymm9, %ymm4
.Lcmp_long_diff:
	vpmovmskb %ymm1, %eax
	vpmovmskb %ymm2, %ecx
	vpmovmskb %ymm3, %r10d
	vpmovmskb %ymm4, %r8d
	vzeroupper
	subq %rdi, %r9
	shlq $32, %rcx
	orq %rcx, %rax
	incq %rax
	jne .Lcmp_long_at
	shlq $32, %r8
	orq %r8, %r10
	incq %r10
	movq %r10, %rax
	addq $64, %r9
.Lcmp_long_at:
	bsfq %rax, %rcx
	addq %r9, %rcx
	jmp .Lcmp_big_byte
/* From .Lcmp_sse_long with AVX2 on (`niji_machine_cmp_mid` set): sizes above `niji_machine_cmp_long`
 * (or > 128 with folding off). Runs explicit NULL tests (no folding above 2048), then enters the
 * AVX2 head probe and long loop. */
.Lcmp_avx_long:
	testq %rdi, %rdi
	je niji_hot_compare_big
	testq %rsi, %rsi
	je niji_hot_compare_big
	jmp .Lcmp_big_load
/* 129-256 (32-byte head is equal): the blocks at 32, 64, and 96 and the
 * last four (n - 128 .. n - 32) cover [32, n) with no loop, ANDed into one test. A difference: the
 * first block of the first three with a difference gives the byte (they cover [32, 128), and
 * a last-four block can differ below 128 only in bytes the first three also hold), else the
 * first of the last four; the byte is re-read and ordered at .Lcmp_big_byte. */
/* 129-160: the blocks at 32, 64, n - 64 and n - 32 cover [32, n) (n - 64 <= 96). */
.Lcmp_160:
	vmovdqu 32(%rdi), %ymm1
	vmovdqu 64(%rdi), %ymm2
	vmovdqu -64(%rdi,%rdx), %ymm6
	vmovdqu -32(%rdi,%rdx), %ymm7
	vpcmpeqb 32(%rsi), %ymm1, %ymm1
	vpcmpeqb 64(%rsi), %ymm2, %ymm2
	vpcmpeqb -64(%rsi,%rdx), %ymm6, %ymm6
	vpcmpeqb -32(%rsi,%rdx), %ymm7, %ymm7
	vpand %ymm2, %ymm1, %ymm8
	vpand %ymm7, %ymm6, %ymm10
	vpand %ymm10, %ymm8, %ymm8
	vpmovmskb %ymm8, %eax
	incl %eax
	jne .Lcmp_160_diff
	vzeroupper
	ret
.Lcmp_160_diff:
	vpmovmskb %ymm1, %ecx
	incl %ecx
	jne .Lcmp_256_a
	vpmovmskb %ymm2, %ecx
	incl %ecx
	jne .Lcmp_256_b
	vpmovmskb %ymm6, %ecx
	incl %ecx
	jne .Lcmp_256_f
	vpmovmskb %ymm7, %ecx
	incl %ecx
	jmp .Lcmp_256_g
.Lcmp_256:
	vmovdqu 32(%rdi), %ymm1
	vmovdqu 64(%rdi), %ymm2
	vmovdqu 96(%rdi), %ymm3
	vmovdqu -128(%rdi,%rdx), %ymm4
	vmovdqu -96(%rdi,%rdx), %ymm5
	vmovdqu -64(%rdi,%rdx), %ymm6
	vmovdqu -32(%rdi,%rdx), %ymm7
	vpcmpeqb 32(%rsi), %ymm1, %ymm1
	vpcmpeqb 64(%rsi), %ymm2, %ymm2
	vpcmpeqb 96(%rsi), %ymm3, %ymm3
	vpcmpeqb -128(%rsi,%rdx), %ymm4, %ymm4
	vpcmpeqb -96(%rsi,%rdx), %ymm5, %ymm5
	vpcmpeqb -64(%rsi,%rdx), %ymm6, %ymm6
	vpcmpeqb -32(%rsi,%rdx), %ymm7, %ymm7
	vpand %ymm2, %ymm1, %ymm8
	vpand %ymm4, %ymm3, %ymm9
	vpand %ymm6, %ymm5, %ymm10
	vpand %ymm9, %ymm8, %ymm8
	vpand %ymm7, %ymm10, %ymm10
	vpand %ymm10, %ymm8, %ymm8
	vpmovmskb %ymm8, %eax
	incl %eax
	jne .Lcmp_256_diff
	vzeroupper
	ret
.Lcmp_256_diff:
	vpmovmskb %ymm1, %ecx
	incl %ecx
	jne .Lcmp_256_a
	vpmovmskb %ymm2, %ecx
	incl %ecx
	jne .Lcmp_256_b
	vpmovmskb %ymm3, %ecx
	incl %ecx
	jne .Lcmp_256_c
	vpmovmskb %ymm4, %ecx
	incl %ecx
	jne .Lcmp_256_d
	vpmovmskb %ymm5, %ecx
	incl %ecx
	jne .Lcmp_256_e
	vpmovmskb %ymm6, %ecx
	incl %ecx
	jne .Lcmp_256_f
	vpmovmskb %ymm7, %ecx
	incl %ecx
.Lcmp_256_g:
	vzeroupper
	bsfl %ecx, %ecx
	leaq -32(%rdx,%rcx), %rcx
	jmp .Lcmp_big_byte
.Lcmp_256_a:
	vzeroupper
	bsfl %ecx, %ecx
	addq $32, %rcx
	jmp .Lcmp_big_byte
.Lcmp_256_b:
	vzeroupper
	bsfl %ecx, %ecx
	addq $64, %rcx
	jmp .Lcmp_big_byte
.Lcmp_256_c:
	vzeroupper
	bsfl %ecx, %ecx
	addq $96, %rcx
	jmp .Lcmp_big_byte
.Lcmp_256_d:
	vzeroupper
	bsfl %ecx, %ecx
	leaq -128(%rdx,%rcx), %rcx
	jmp .Lcmp_big_byte
.Lcmp_256_e:
	vzeroupper
	bsfl %ecx, %ecx
	leaq -96(%rdx,%rcx), %rcx
	jmp .Lcmp_big_byte
.Lcmp_256_f:
	vzeroupper
	bsfl %ecx, %ecx
	leaq -64(%rdx,%rcx), %rcx
	jmp .Lcmp_big_byte
/* SSE2 65-2048 folded compare (D-4.62): for 65 <= n <= `niji_machine_cmp_sse` (2048 with folding
 * on and no AVX2, else 0), no NULL test is performed (offset-0 loads of a and b fault on page zero).
 * Larger sizes, folding off, and AVX2 take `.Lcmp_sse_over`.
 * Probes block 0 first (fast exit for early differences), then for 65-128 ANDs blocks at 16, 32,
 * 48, n - 64, n - 48, n - 32, n - 16 and re-reads the first differing byte at `.Lcmp_byte`.
 * Starts 20 bytes into a 64-byte line (int3 padding after the jmp above) to keep SSE2 fetch phase
 * invariant to AVX2 code size changes above. */
	.p2align 6, 0xcc
	.fill 20, 1, 0xcc
.Lcmp_sse_mid:
	cmpq niji_machine_cmp_sse(%rip), %rdx
	ja .Lcmp_sse_over
	movdqu (%rdi), %xmm0
	movdqu (%rsi), %xmm1
	pcmpeqb %xmm1, %xmm0
	pmovmskb %xmm0, %ecx
	xorl $0xffff, %ecx
	jnz .Lcmp_first
	cmpq $128, %rdx
	ja .Lcmp_sse_long
	movdqu 16(%rdi), %xmm0
	movdqu 16(%rsi), %xmm7
	pcmpeqb %xmm7, %xmm0
	movdqu 32(%rdi), %xmm1
	movdqu 32(%rsi), %xmm7
	pcmpeqb %xmm7, %xmm1
	movdqu 48(%rdi), %xmm2
	movdqu 48(%rsi), %xmm7
	pcmpeqb %xmm7, %xmm2
	movdqu -64(%rdi,%rdx), %xmm3
	movdqu -64(%rsi,%rdx), %xmm7
	pcmpeqb %xmm7, %xmm3
	movdqu -48(%rdi,%rdx), %xmm4
	movdqu -48(%rsi,%rdx), %xmm7
	pcmpeqb %xmm7, %xmm4
	movdqu -32(%rdi,%rdx), %xmm5
	movdqu -32(%rsi,%rdx), %xmm7
	pcmpeqb %xmm7, %xmm5
	movdqu -16(%rdi,%rdx), %xmm6
	movdqu -16(%rsi,%rdx), %xmm7
	pcmpeqb %xmm7, %xmm6
	pand %xmm0, %xmm6
	pand %xmm1, %xmm6
	pand %xmm2, %xmm6
	pand %xmm3, %xmm6
	pand %xmm4, %xmm6
	pand %xmm5, %xmm6
	pmovmskb %xmm6, %eax
	subl $0xffff, %eax
	jne .Lcmp_sse_diff
	ret
.Lcmp_sse_diff:
	movdqa %xmm0, %xmm7
	pand %xmm1, %xmm7
	pand %xmm2, %xmm7
	pmovmskb %xmm7, %ecx
	cmpl $0xffff, %ecx
	jne .Lcmp_sse_front
	pmovmskb %xmm3, %ecx
	leaq -64(%rdx), %r8
	xorl $0xffff, %ecx
	jnz .Lcmp_at
	pmovmskb %xmm4, %ecx
	leaq -48(%rdx), %r8
	xorl $0xffff, %ecx
	jnz .Lcmp_at
	pmovmskb %xmm5, %ecx
	leaq -32(%rdx), %r8
	xorl $0xffff, %ecx
	jnz .Lcmp_at
	leaq -16(%rdx), %r8
	movl %eax, %ecx
	jmp .Lcmp_at
.Lcmp_sse_front:
	pmovmskb %xmm0, %ecx
	movl $16, %r8d
	xorl $0xffff, %ecx
	jnz .Lcmp_at
	pmovmskb %xmm1, %ecx
	movl $32, %r8d
	xorl $0xffff, %ecx
	jnz .Lcmp_at
	pmovmskb %xmm2, %ecx
	movl $48, %r8d
	xorl $0xffff, %ecx
	jmp .Lcmp_at
/* Above 128 bytes without AVX2 (AVX2 reaches `.Lcmp_sse_over` only above cmp_long and dispatches
 * to `.Lcmp_avx_long`): explicit NULL tests above `cmp_sse`, 16-byte probe at offset 0, then
 * 64-byte chunks (four 16-byte blocks ANDed) starting at (a + 16) & ~15 (aligned on a, compared
 * from memory) up to a + n - 64, followed by an overlapping tail chunk at n - 64. Differing chunks
 * locate the first differing byte in rcx, re-read and order at `.Lcmp_big_byte` (re-read equal,
 * D-4.21 -> `niji_hot_compare_rescan`). Length n is read from rdx only (torn-read bound). */
/* .Lcmp_sse_over (above `niji_machine_cmp_sse`): the AVX2 build (every size above 64 with folding
 * off, above 2048 with it on; `niji_machine_cmp_mid` set) -> .Lcmp_avx_long. Without AVX2 the
 * explicit NULL tests, the a test against `niji_machine_cmp_sse_null` (0 while the fold word is
 * 2048, so only a NULL a takes the checked entry; else SIZE_MAX, so with folding off every size
 * takes `niji_hot_compare_big`: here n is then above 2048 > 128 whenever the long class runs),
 * then the probe and the long class (.Lcmp_sse_long, entered after the probe). */
.Lcmp_sse_over:
	cmpq $0, niji_machine_cmp_mid(%rip)
	jne .Lcmp_avx_long
	cmpq niji_machine_cmp_sse_null(%rip), %rdi
	jbe niji_hot_compare_big
	testq %rsi, %rsi
	je niji_hot_compare_big
	movdqu (%rdi), %xmm0
	movdqu (%rsi), %xmm1
	pcmpeqb %xmm1, %xmm0
	pmovmskb %xmm0, %ecx
	xorl $0xffff, %ecx
	jnz .Lcmp_first
.Lcmp_sse_long:
	movq %rsi, %r11
	subq %rdi, %r11
	leaq 16(%rdi), %r9
	andq $-16, %r9
	leaq -64(%rdi,%rdx), %r8
.Lcmp_sse_loop:
	movdqu (%r9,%r11), %xmm0
	movdqu 16(%r9,%r11), %xmm1
	movdqu 32(%r9,%r11), %xmm2
	movdqu 48(%r9,%r11), %xmm3
	pcmpeqb (%r9), %xmm0
	pcmpeqb 16(%r9), %xmm1
	pcmpeqb 32(%r9), %xmm2
	pcmpeqb 48(%r9), %xmm3
	pand %xmm0, %xmm3
	pand %xmm1, %xmm3
	pand %xmm2, %xmm3
	pmovmskb %xmm3, %eax
	cmpl $0xffff, %eax
	jne .Lcmp_sse_ldiff
	addq $64, %r9
	cmpq %r8, %r9
	jb .Lcmp_sse_loop
	movq %r8, %r9
	movdqu (%r9), %xmm0
	movdqu (%r9,%r11), %xmm4
	pcmpeqb %xmm4, %xmm0
	movdqu 16(%r9), %xmm1
	movdqu 16(%r9,%r11), %xmm4
	pcmpeqb %xmm4, %xmm1
	movdqu 32(%r9), %xmm2
	movdqu 32(%r9,%r11), %xmm4
	pcmpeqb %xmm4, %xmm2
	movdqu 48(%r9), %xmm3
	movdqu 48(%r9,%r11), %xmm4
	pcmpeqb %xmm4, %xmm3
	pand %xmm0, %xmm3
	pand %xmm1, %xmm3
	pand %xmm2, %xmm3
	pmovmskb %xmm3, %eax
	cmpl $0xffff, %eax
	jne .Lcmp_sse_ldiff
	xorl %eax, %eax
	ret
.Lcmp_sse_ldiff:
	movl %eax, %r8d
	pmovmskb %xmm0, %eax
	pmovmskb %xmm1, %ecx
	pmovmskb %xmm2, %r10d
	shll $16, %ecx
	orl %ecx, %eax
	shll $16, %r8d
	orl %r8d, %r10d
	shlq $32, %r10
	orq %r10, %rax
	notq %rax
	bsfq %rax, %rcx
	subq %rdi, %r9
	addq %r9, %rcx
	jmp .Lcmp_big_byte
#ifdef NIJI_EXPORT
	.size memcmp, .-memcmp
#endif
	.size niji_machine_compare, .-niji_machine_compare

/* int niji_machine_equal(const void *a, const void *b, size_t n): direct `bcmp`/`__memcmpeq` entry
 * (D-4.41). Returns 0 if equal, 1 otherwise; reads only [a, a + n) and [b, b + n).
 *
 * Shares the compare entry's carry-test dispatch and 8-byte head probe (without ordering):
 * - 8-16: last word; 17-32: word@8 + 16-byte block at n - 16; 33-64: two AVX2 blocks or SSE2
 *   word@8 + blocks at 16, n - 32, n - 16.
 * - >64 up to `cmp_long` (AVX2 + fold): 32-byte head probe (faults on NULL), then 65-128
 *   three-block AND or 129-2048 tail-first check followed by forward chunks from byte 32.
 * - Non-AVX2 enters `.Leq_sse`; AVX2 > 2048 checks NULL at `.Leq_huge`; 0-7 (or 8-64 unfolded)
 *   performs explicit NULL tests and overlapping end-word XOR/OR checks. */
	.hidden niji_hot_equal_rest
	.hidden niji_hot_equal_big
	.section .text.niji_machine_equal,"ax",@progbits
	.globl niji_machine_equal
	.hidden niji_machine_equal
	.type niji_machine_equal, @function
	.p2align 6
niji_machine_equal:
#ifdef NIJI_EXPORT
	.globl bcmp
	.type bcmp, @function
bcmp:
	.globl __memcmpeq
	.type __memcmpeq, @function
__memcmpeq:
#endif
	leaq -65(%rdx), %rax
	addq niji_machine_cmp_wide(%rip), %rax
	jc .Leq_wide
	addq niji_machine_cmp_low(%rip), %rax
	jnc .Leq_other
	movq (%rdi), %rax
	cmpq (%rsi), %rax
	jne .Leq_one
	cmpq $16, %rdx
	ja .Leq_17
	movq -8(%rdi,%rdx), %rcx
	xorl %eax, %eax
	cmpq -8(%rsi,%rdx), %rcx
	setne %al
	ret
.Leq_17:
	cmpq $32, %rdx
	ja .Leq_33
	movq 8(%rdi), %rax
	cmpq 8(%rsi), %rax
	jne .Leq_one
	movdqu -16(%rdi,%rdx), %xmm0
	movdqu -16(%rsi,%rdx), %xmm1
	pcmpeqb %xmm1, %xmm0
	pmovmskb %xmm0, %eax
	subl $0xffff, %eax
	shrl $31, %eax
	ret
.Leq_33:
	movq 8(%rdi), %rax
	cmpq 8(%rsi), %rax
	jne .Leq_one
	movdqu 16(%rdi), %xmm0
	movdqu 16(%rsi), %xmm1
	pcmpeqb %xmm1, %xmm0
	movdqu -32(%rdi,%rdx), %xmm1
	movdqu -32(%rsi,%rdx), %xmm2
	pcmpeqb %xmm2, %xmm1
	movdqu -16(%rdi,%rdx), %xmm2
	movdqu -16(%rsi,%rdx), %xmm3
	pcmpeqb %xmm3, %xmm2
	pand %xmm1, %xmm0
	pand %xmm2, %xmm0
	pmovmskb %xmm0, %eax
	subl $0xffff, %eax
	shrl $31, %eax
	ret
.Leq_wide:
	movq (%rdi), %rax
	cmpq (%rsi), %rax
	jne .Leq_one
	vmovdqu (%rdi), %ymm0
	vmovdqu -32(%rdi,%rdx), %ymm1
	vpcmpeqb (%rsi), %ymm0, %ymm0
	vpcmpeqb -32(%rsi,%rdx), %ymm1, %ymm1
	vpand %ymm1, %ymm0, %ymm0
	vpmovmskb %ymm0, %ecx
	vzeroupper
	xorl %eax, %eax
	incl %ecx
	setne %al
	ret
.Leq_one:
	movl $1, %eax
	ret
.Leq_other:
	jns .Leq_big
	testq %rdi, %rdi
	je niji_hot_equal_rest
	testq %rsi, %rsi
	je niji_hot_equal_rest
	cmpq $4, %rdx
	jae .Leq_4
	cmpl $2, %edx
	jb .Leq_01
	movzwl (%rdi), %ecx
	movzwl -2(%rdi,%rdx), %r8d
	xorw (%rsi), %cx
	xorw -2(%rsi,%rdx), %r8w
	xorl %eax, %eax
	orw %r8w, %cx
	setne %al
	ret
.Leq_4:
	cmpq $8, %rdx
	jae niji_hot_equal_rest
	movl (%rdi), %ecx
	movl -4(%rdi,%rdx), %r8d
	xorl (%rsi), %ecx
	xorl -4(%rsi,%rdx), %r8d
	xorl %eax, %eax
	orl %r8d, %ecx
	setne %al
	ret
.Leq_01:
	xorl %eax, %eax
	testl %edx, %edx
	je .Leq_none
	movzbl (%rdi), %ecx
	cmpb (%rsi), %cl
	setne %al
.Leq_none:
	ret
.Leq_big:
	cmpq niji_machine_cmp_long(%rip), %rdx
	ja .Leq_sse
.Leq_big_load:
	vmovdqu (%rdi), %ymm0
	vpcmpeqb (%rsi), %ymm0, %ymm0
	vpmovmskb %ymm0, %ecx
	incl %ecx
	jne .Leq_big_one
	cmpq $128, %rdx
	ja .Leq_long
.Leq_big_blocks:
	vmovdqu 32(%rdi), %ymm1
	vmovdqu -64(%rdi,%rdx), %ymm2
	vmovdqu -32(%rdi,%rdx), %ymm3
	vpcmpeqb 32(%rsi), %ymm1, %ymm1
	vpcmpeqb -64(%rsi,%rdx), %ymm2, %ymm2
	vpcmpeqb -32(%rsi,%rdx), %ymm3, %ymm3
	vpand %ymm2, %ymm1, %ymm1
	vpand %ymm3, %ymm1, %ymm1
	vpmovmskb %ymm1, %ecx
	vzeroupper
	xorl %eax, %eax
	incl %ecx
	setne %al
	ret
.Leq_big_one:
	vzeroupper
	movl $1, %eax
	ret
.Leq_long:
	movq %rsi, %r11
	subq %rdi, %r11
	leaq -128(%rdi,%rdx), %r8
	vmovdqu (%r8,%r11), %ymm1
	vmovdqu 32(%r8,%r11), %ymm2
	vmovdqu 64(%r8,%r11), %ymm3
	vmovdqu 96(%r8,%r11), %ymm4
	vpcmpeqb (%r8), %ymm1, %ymm1
	vpcmpeqb 32(%r8), %ymm2, %ymm2
	vpcmpeqb 64(%r8), %ymm3, %ymm3
	vpcmpeqb 96(%r8), %ymm4, %ymm4
	vpand %ymm2, %ymm1, %ymm1
	vpand %ymm4, %ymm3, %ymm3
	vpand %ymm3, %ymm1, %ymm1
	vptest %ymm0, %ymm1
	jnc .Leq_big_one
	leaq 32(%rdi), %r9
	cmpq %r8, %r9
	jae .Leq_long_zero
.Leq_long_loop:
	vmovdqu (%r9,%r11), %ymm1
	vmovdqu 32(%r9,%r11), %ymm2
	vmovdqu 64(%r9,%r11), %ymm3
	vmovdqu 96(%r9,%r11), %ymm4
	vpcmpeqb (%r9), %ymm1, %ymm1
	vpcmpeqb 32(%r9), %ymm2, %ymm2
	vpcmpeqb 64(%r9), %ymm3, %ymm3
	vpcmpeqb 96(%r9), %ymm4, %ymm4
	vpand %ymm2, %ymm1, %ymm1
	vpand %ymm4, %ymm3, %ymm3
	vpand %ymm3, %ymm1, %ymm1
	vptest %ymm0, %ymm1
	jnc .Leq_big_one
	subq $-128, %r9
	cmpq %r8, %r9
	jb .Leq_long_loop
.Leq_long_zero:
	vzeroupper
	xorl %eax, %eax
	ret
/* Above `niji_machine_cmp_long` (or > 64 with folding off) with AVX2 active (`niji_machine_cmp_mid`
 * nonzero): explicit NULL tests (no folding above 2048), then the AVX2 head probe and long loop.
 * Reached from `.Leq_sse_over` so SSE2 65-2048 skips the flag test. */
.Leq_huge:
	testq %rdi, %rdi
	je niji_hot_equal_big
	testq %rsi, %rsi
	je niji_hot_equal_big
	jmp .Leq_big_load
/* SSE2 equality above 64 bytes (D-4.62): up to `niji_machine_cmp_sse` (2048 with folding on, else 0)
 * skips NULL tests (offset-0 loads of a and b fault on page zero); larger sizes enter `.Leq_sse_over`
 * for explicit NULL checks. Probes words at 0 and 8, then for 65-128 ANDs blocks at 16, 32, 48,
 * n - 64, n - 48, n - 32, n - 16, or above 128 scans 64-byte aligned chunks from (a + 16) & ~15
 * with an overlapping tail chunk at n - 64. Returns 0 or 1. */
.Leq_sse:
	cmpq niji_machine_cmp_sse(%rip), %rdx
	ja .Leq_sse_over
	movq (%rdi), %rax
	cmpq (%rsi), %rax
	jne .Leq_one
	movq 8(%rdi), %rax
	cmpq 8(%rsi), %rax
	jne .Leq_one
	cmpq $128, %rdx
	ja .Leq_sse_long
	movdqu 16(%rdi), %xmm0
	movdqu 16(%rsi), %xmm1
	pcmpeqb %xmm1, %xmm0
	movdqu 32(%rdi), %xmm1
	movdqu 32(%rsi), %xmm2
	pcmpeqb %xmm2, %xmm1
	pand %xmm1, %xmm0
	movdqu 48(%rdi), %xmm2
	movdqu 48(%rsi), %xmm3
	pcmpeqb %xmm3, %xmm2
	pand %xmm2, %xmm0
	movdqu -64(%rdi,%rdx), %xmm3
	movdqu -64(%rsi,%rdx), %xmm4
	pcmpeqb %xmm4, %xmm3
	pand %xmm3, %xmm0
	movdqu -48(%rdi,%rdx), %xmm4
	movdqu -48(%rsi,%rdx), %xmm5
	pcmpeqb %xmm5, %xmm4
	pand %xmm4, %xmm0
	movdqu -32(%rdi,%rdx), %xmm5
	movdqu -32(%rsi,%rdx), %xmm6
	pcmpeqb %xmm6, %xmm5
	pand %xmm5, %xmm0
	movdqu -16(%rdi,%rdx), %xmm6
	movdqu -16(%rsi,%rdx), %xmm7
	pcmpeqb %xmm7, %xmm6
	pand %xmm6, %xmm0
	pmovmskb %xmm0, %eax
	subl $0xffff, %eax
	shrl $31, %eax
	ret
/* Above `niji_machine_cmp_sse`: the a test against `niji_machine_cmp_sse_null` (0 while folding
 * is on, so only a NULL a takes the checked entry; else SIZE_MAX: with folding off every size above
 * 64 takes `niji_hot_equal_big`, so the long class below runs only above 2048 > 128), the b NULL
 * test, the words at 0 and 8, then the long class. First the AVX2 flag word (nonzero only with
 * AVX2, where `niji_machine_cmp_sse` is 0): AVX2 above `niji_machine_cmp_long` -> .Leq_huge. */
.Leq_sse_over:
	cmpq $0, niji_machine_cmp_mid(%rip)
	jne .Leq_huge
	cmpq niji_machine_cmp_sse_null(%rip), %rdi
	jbe niji_hot_equal_big
	testq %rsi, %rsi
	je niji_hot_equal_big
	movq (%rdi), %rax
	cmpq (%rsi), %rax
	jne .Leq_one
	movq 8(%rdi), %rax
	cmpq 8(%rsi), %rax
	jne .Leq_one
.Leq_sse_long:
	movq %rsi, %r11
	subq %rdi, %r11
	leaq 16(%rdi), %r9
	andq $-16, %r9
	leaq -64(%rdi,%rdx), %r8
.Leq_sse_loop:
	movdqu (%r9,%r11), %xmm0
	movdqu 16(%r9,%r11), %xmm1
	movdqu 32(%r9,%r11), %xmm2
	movdqu 48(%r9,%r11), %xmm3
	pcmpeqb (%r9), %xmm0
	pcmpeqb 16(%r9), %xmm1
	pcmpeqb 32(%r9), %xmm2
	pcmpeqb 48(%r9), %xmm3
	pand %xmm1, %xmm0
	pand %xmm3, %xmm2
	pand %xmm2, %xmm0
	pmovmskb %xmm0, %eax
	cmpl $0xffff, %eax
	jne .Leq_one
	addq $64, %r9
	cmpq %r8, %r9
	jb .Leq_sse_loop
	movdqu (%r8), %xmm0
	movdqu (%r8,%r11), %xmm4
	pcmpeqb %xmm4, %xmm0
	movdqu 16(%r8), %xmm1
	movdqu 16(%r8,%r11), %xmm5
	pcmpeqb %xmm5, %xmm1
	movdqu 32(%r8), %xmm2
	movdqu 32(%r8,%r11), %xmm6
	pcmpeqb %xmm6, %xmm2
	movdqu 48(%r8), %xmm3
	movdqu 48(%r8,%r11), %xmm7
	pcmpeqb %xmm7, %xmm3
	pand %xmm1, %xmm0
	pand %xmm3, %xmm2
	pand %xmm2, %xmm0
	pmovmskb %xmm0, %eax
	subl $0xffff, %eax
	shrl $31, %eax
	ret
#ifdef NIJI_EXPORT
	.size __memcmpeq, .-__memcmpeq
	.size bcmp, .-bcmp
#endif
	.size niji_machine_equal, .-niji_machine_equal
	.section .text.niji_machine_compare,"ax",@progbits

/* Fold limit (64 with NULL folding on, else 0; `ffi::niji_machine_fold_limit`), AVX2 flag byte
 * (D-4.25: 1 only with CPU AVX2 + OS YMM save; `ffi::niji_machine_avx2`), and compare class words
 * (`ffi::niji_machine_cmp_wide`/`cmp_low`: wide 32 only
 * while both are on, low 25 with both, 57 with folding alone, 0 with folding off; their sum never
 * exceeds 57, so `n - 65` plus both carries only for 8-64). They share one 64-byte line
 * with nothing else: all are read by the calls and written only by the startup decisions, so no
 * often-written neighbour may share it (64 bytes per process). Every start writes them, so they sit in
 * the written start-up cluster (.data1, D-X.64) as 64 zero file bytes, in a line of their own. */
	.section .data1,"aw",@progbits
	.globl niji_machine_fold_limit
	.hidden niji_machine_fold_limit
	.type niji_machine_fold_limit, @object
	.p2align 6
niji_machine_fold_limit:
	.zero 8
	.size niji_machine_fold_limit, 8
	.globl niji_machine_avx2
	.hidden niji_machine_avx2
	.type niji_machine_avx2, @object
niji_machine_avx2:
	.zero 8
	.size niji_machine_avx2, 1
	.globl niji_machine_cmp_wide
	.hidden niji_machine_cmp_wide
	.type niji_machine_cmp_wide, @object
niji_machine_cmp_wide:
	.zero 8
	.size niji_machine_cmp_wide, 8
	.globl niji_machine_cmp_low
	.hidden niji_machine_cmp_low
	.type niji_machine_cmp_low, @object
niji_machine_cmp_low:
	.zero 8
	.size niji_machine_cmp_low, 8
/* The memchr entry's gate (D-4.48; machine/scan.S): isize::MAX while NULL
 * folding is on, 0 otherwise; written with the fold limit by the same startup decision. The eight
 * words (fold limit, avx2, cmp wide, cmp low, chr limit, cmp mid, cmp long, move long) share one
 * 64-byte line. */
	.globl niji_machine_chr_limit
	.hidden niji_machine_chr_limit
	.type niji_machine_chr_limit, @object
niji_machine_chr_limit:
	.zero 8
	.size niji_machine_chr_limit, 8
/* Compare 65-128 class word (`ffi::niji_machine_cmp_mid`): 128 while
 * the AVX2 builds run, else 0 (written by `crate::dispatch::select`, never above 64 while the AVX2
 * flag is false). Sizes above 64 with `n > word` tail-jump to the checked entries, so one compare
 * replaces the range test and the flag test. */
	.globl niji_machine_cmp_mid
	.hidden niji_machine_cmp_mid
	.type niji_machine_cmp_mid, @object
niji_machine_cmp_mid:
	.zero 8
	.size niji_machine_cmp_mid, 8
/* Compare 65-2048 AVX2 fold word (`ffi::niji_machine_cmp_long`): 2048 (`hot::CMP_LONG`) while NULL
 * folding and AVX2 are both on, else 0 (updated by `crate::dispatch::store_cmp_gates`: dropped
 * before either turns off, raised after both are on). Guards the NULL-folded (no explicit NULL
 * test) AVX2 65-2048 paths; sizes > 64 with `n > word` go to SSE2 (compare) or checked fallback
 * (equality). */
	.globl niji_machine_cmp_long
	.hidden niji_machine_cmp_long
	.type niji_machine_cmp_long, @object
niji_machine_cmp_long:
	.zero 8
	.size niji_machine_cmp_long, 8
/* SSE2 65-2048 fold words (D-4.62; `ffi::niji_machine_cmp_sse`, `ffi::niji_machine_cmp_sse_null`):
 * `cmp_sse` is 2048 while NULL
 * folding is on without AVX2, else 0 (sizes 65 to it take the SSE2 classes with no NULL test);
 * `cmp_sse_null` is 0 exactly while `cmp_sse` is 2048, else SIZE_MAX (above `cmp_sse` an a at or
 * below it takes the checked entry). Written only by `crate::dispatch::store_cmp_gates`: on the
 * way up `cmp_sse` first, on the way down `cmp_sse_null` first, so `cmp_sse_null` is never 0 while
 * `cmp_sse` is 0 (else folding off would send 65-128 to the long class). */
	.pushsection .data1,"aw",@progbits
	.p2align 3
	.globl niji_machine_cmp_sse
	.hidden niji_machine_cmp_sse
	.type niji_machine_cmp_sse, @object
niji_machine_cmp_sse:
	.zero 8
	.size niji_machine_cmp_sse, 8
	.globl niji_machine_cmp_sse_null
	.hidden niji_machine_cmp_sse_null
	.type niji_machine_cmp_sse_null, @object
niji_machine_cmp_sse_null:
	.quad -1
	.size niji_machine_cmp_sse_null, 8
	.popsection
/* Copy 129-256 class word (D-4.55; `ffi::niji_machine_move_long`):
 * 256 while NULL folding is on with the AVX2 build, 2^63 | 256 (sign bit: the SSE2 body) while
 * folding is on with the SSE2 build, else 0 (written by `crate::dispatch::store_cmp_gates` and `drop_move_word`: dropped
 * before folding or the AVX2 flag goes off, raised after both are set). The 129-256 copy classes
 * have no NULL test (their first load, s at offset 0, faults on page zero before any store), so the
 * word is their only gate: sizes above 128 with `n > word` (sign bit cleared) tail-jump to the
 * checked entry. It completes the line. */
	.globl niji_machine_move_long
	.hidden niji_machine_move_long
	.type niji_machine_move_long, @object
niji_machine_move_long:
	.zero 8
	.size niji_machine_move_long, 8

/* `memset` `rep stosb` threshold (`ffi::niji_machine_fill_erms_from`):
 * sizes above 256 with `n >= word` take the entry's `rep stosb`. usize::MAX (no size) until the
 * startup decision writes the threshold (at least 257) on ERMS CPUs (`crate::cpu`). Its own
 * 64-byte line: it needs a nonzero initial value, so it cannot share the line above. In the written start-up cluster (.data1, D-X.64) with them. */
	.section .data1,"aw",@progbits
	.globl niji_machine_fill_erms_from
	.hidden niji_machine_fill_erms_from
	.type niji_machine_fill_erms_from, @object
	.p2align 6
niji_machine_fill_erms_from:
	.quad -1
	.size niji_machine_fill_erms_from, 8
/* `memset` 65-128 class word (`ffi::niji_machine_set_mid`):
 * 128 while NULL folding is on, else 0 (written by `crate::dispatch::select_null_fold`: dropped
 * before the fold limit, raised after it). Sizes above the fold limit with `n <= word` take the
 * 65-128 class. Read only by `memset` and written only by the startup decision, as the word above,
 * so it shares that word's line. */
	.globl niji_machine_set_mid
	.hidden niji_machine_set_mid
	.type niji_machine_set_mid, @object
niji_machine_set_mid:
	.zero 8
	.size niji_machine_set_mid, 8
/* Copy AVX2 span word (`ffi::niji_machine_move_span`, read
 * at `.Lmove_long`): sizes with `n - 257 < word` (unsigned) take the AVX2 copy from the entry after
 * its NULL tests. min(the `rep movsb` window's start, AVX2_COPY_END) - 257 while the AVX2 flag is
 * set, else 0; written only by the Rust side (`ffi::niji_machine_move_span` names the writers:
 * dropped before the AVX2 flag goes off, raised after it is set). Read by the calls and written
 * only by the startup decisions, as the two words above, so it shares their line. */
	.globl niji_machine_move_span
	.hidden niji_machine_move_span
	.type niji_machine_move_span, @object
niji_machine_move_span:
	.zero 8
	.size niji_machine_move_span, 8
/* The `memset` entry's vector gap (`ffi::niji_machine_fill_gap_from`/`_to`, `cpu::FillWindow`):
 * sizes at or above the `rep stosb` word with from <= n < to take the vector fill. usize::MAX and
 * 0 (no gap) until the startup decision. Read and written as the words above, so they share their
 * line; the padding completes it. */
	.globl niji_machine_fill_gap_from
	.hidden niji_machine_fill_gap_from
	.type niji_machine_fill_gap_from, @object
niji_machine_fill_gap_from:
	.quad -1
	.size niji_machine_fill_gap_from, 8
	.globl niji_machine_fill_gap_to
	.hidden niji_machine_fill_gap_to
	.type niji_machine_fill_gap_to, @object
niji_machine_fill_gap_to:
	.zero 32
	.size niji_machine_fill_gap_to, 8

	.section .note.GNU-stack,"",@progbits
