	.att_syntax
	.file	"candidate.7081c6dfa3926e27-cgu.0"
	.section	.text.header,"ax",@progbits
	.globl	header
	.prefalign	4, .Lfunc_end0, nop
	.type	header,@function
header:
	.cfi_startproc
	movq	%rdi, %rax
	cmpq	%rdx, %rcx
	jae	.LBB0_4
	cmpb	%r8b, (%rsi,%rcx)
	jne	.LBB0_5
	pushq	%rbx
	.cfi_def_cfa_offset 16
	.cfi_offset %rbx, -16
	leaq	1(%rcx), %r8
	movq	%rdx, %rdi
	subq	%r8, %rdi
	je	.LBB0_15
	addq	%rcx, %rsi
	incq	%rsi
	movzbl	(%rsi), %r11d
	cmpb	$13, %r11b
	jne	.LBB0_12
	xorl	%r8d, %r8d
	xorl	%r9d, %r9d
	xorl	%r10d, %r10d
.LBB0_8:
	leaq	1(%r10), %rdx
	cmpq	%rdi, %rdx
	jae	.LBB0_15
	cmpb	$10, (%rsi,%rdx)
	jne	.LBB0_50
	testb	%r8b, %r8b
	je	.LBB0_14
	addq	%r10, %rcx
	addq	$3, %rcx
	movq	$1, (%rax)
	movq	%r9, 8(%rax)
	movq	%rcx, 16(%rax)
	popq	%rbx
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	retq
.LBB0_4:
	movq	$0, (%rax)
	retq
.LBB0_5:
	leaq	.Lanon.099fb995346f31c749f6e40db0f395e3.2(%rip), %rcx
	movq	%rcx, 8(%rax)
	movq	$26, 16(%rax)
	movq	$2, (%rax)
	retq
.LBB0_12:
	.cfi_def_cfa_offset 16
	.cfi_offset %rbx, -16
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r8b
	movzbl	%r11b, %r10d
	cmpb	$9, %r10b
	movl	$9, %r9d
	cmovbl	%r10d, %r9d
	leaq	2(%rcx), %r10
	cmpq	%rdx, %r10
	jne	.LBB0_16
.LBB0_13:
	cmpq	$17, %rdi
	jbe	.LBB0_15
.LBB0_14:
	leaq	.Lanon.099fb995346f31c749f6e40db0f395e3.0(%rip), %rcx
	movq	%rcx, 8(%rax)
	movq	$20, 16(%rax)
	movq	$2, (%rax)
	popq	%rbx
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	retq
.LBB0_15:
	.cfi_def_cfa_offset 16
	.cfi_offset %rbx, -16
	movq	$0, (%rax)
	popq	%rbx
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	retq
.LBB0_16:
	.cfi_def_cfa_offset 16
	.cfi_offset %rbx, -16
	movzbl	%r9b, %r9d
	movzbl	1(%rsi), %ebx
	movl	$1, %r10d
	cmpb	$13, %bl
	je	.LBB0_8
	cmpb	$10, %r11b
	setb	%r8b
	addb	$-48, %bl
	cmpb	$10, %bl
	setb	%r10b
	movzbl	%bl, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	3(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	2(%rsi), %r11d
	movl	$2, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	4(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	3(%rsi), %r11d
	movl	$3, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	5(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	4(%rsi), %r11d
	movl	$4, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	6(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	5(%rsi), %r11d
	movl	$5, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	7(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	6(%rsi), %r11d
	movl	$6, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	8(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	7(%rsi), %r11d
	movl	$7, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	9(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	8(%rsi), %r11d
	movl	$8, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	10(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	9(%rsi), %r11d
	movl	$9, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	11(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	10(%rsi), %r11d
	movl	$10, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	12(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	11(%rsi), %r11d
	movl	$11, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	13(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	12(%rsi), %r11d
	movl	$12, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	14(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	13(%rsi), %r11d
	movl	$13, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	15(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	14(%rsi), %r11d
	movl	$14, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	16(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	15(%rsi), %r11d
	movl	$15, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	addb	$-48, %r11b
	cmpb	$10, %r11b
	setb	%r10b
	movzbl	%r11b, %ebx
	cmpb	$9, %bl
	movl	$9, %r11d
	cmovbl	%ebx, %r11d
	leaq	17(%rcx), %rbx
	cmpq	%rdx, %rbx
	je	.LBB0_13
	andb	%r10b, %r8b
	leaq	(%r9,%r9,4), %r9
	movzbl	%r11b, %r10d
	leaq	(%r10,%r9,2), %r9
	movzbl	16(%rsi), %r11d
	movl	$16, %r10d
	cmpb	$13, %r11b
	je	.LBB0_8
	leaq	18(%rcx), %r10
	cmpq	%rdx, %r10
	je	.LBB0_13
	addb	$-48, %r11b
	movzbl	%r11b, %edx
	cmpb	$9, %dl
	movl	$9, %r10d
	cmovbl	%edx, %r10d
	setbe	%dl
	cmpb	$13, 17(%rsi)
	jne	.LBB0_13
	leaq	(%r9,%r9,4), %r9
	movzbl	%r10b, %r10d
	leaq	(%r10,%r9,2), %r9
	andb	%dl, %r8b
	movl	$17, %r10d
	jmp	.LBB0_8
.LBB0_50:
	leaq	.Lanon.099fb995346f31c749f6e40db0f395e3.1(%rip), %rcx
	movq	%rcx, 8(%rax)
	movq	$21, 16(%rax)
	movq	$2, (%rax)
	popq	%rbx
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	retq
.Lfunc_end0:
	.size	header, .Lfunc_end0-header
	.cfi_endproc

	.type	.Lanon.099fb995346f31c749f6e40db0f395e3.0,@object
	.section	.rodata..Lanon.099fb995346f31c749f6e40db0f395e3.0,"a",@progbits
.Lanon.099fb995346f31c749f6e40db0f395e3.0:
	.ascii	"invalid frame length"
	.size	.Lanon.099fb995346f31c749f6e40db0f395e3.0, 20

	.type	.Lanon.099fb995346f31c749f6e40db0f395e3.1,@object
	.section	.rodata..Lanon.099fb995346f31c749f6e40db0f395e3.1,"a",@progbits
.Lanon.099fb995346f31c749f6e40db0f395e3.1:
	.ascii	"bad header terminator"
	.size	.Lanon.099fb995346f31c749f6e40db0f395e3.1, 21

	.type	.Lanon.099fb995346f31c749f6e40db0f395e3.2,@object
	.section	.rodata..Lanon.099fb995346f31c749f6e40db0f395e3.2,"a",@progbits
.Lanon.099fb995346f31c749f6e40db0f395e3.2:
	.ascii	"expected multibulk command"
	.size	.Lanon.099fb995346f31c749f6e40db0f395e3.2, 26

	.ident	"rustc version 1.100.0 (0ef1bc386 2026-11-09)"
	.section	".note.GNU-stack","",@progbits
