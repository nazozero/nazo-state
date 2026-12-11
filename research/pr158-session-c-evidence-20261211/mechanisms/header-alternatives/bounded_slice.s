	.att_syntax
	.file	"bounded_slice.5676018a63c631b4-cgu.0"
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
	pushq	%rbp
	.cfi_def_cfa_offset 16
	pushq	%rbx
	.cfi_def_cfa_offset 24
	.cfi_offset %rbx, -24
	.cfi_offset %rbp, -16
	leaq	1(%rcx), %r8
	movq	%rdx, %r9
	subq	%r8, %r9
	cmpq	$18, %r9
	movl	$18, %edi
	cmovbq	%r9, %rdi
	subq	%r8, %rdx
	je	.LBB0_15
	negq	%rdi
	addq	%rcx, %rsi
	addq	$3, %rcx
	movb	$1, %r8b
	movl	$1, %r9d
	xorl	%r10d, %r10d
	movl	$9, %r11d
	.p2align	4
.LBB0_7:
	movzbl	(%rsi,%r9), %ebx
	cmpb	$13, %bl
	je	.LBB0_10
	addb	$-48, %bl
	cmpb	$10, %bl
	setb	%bpl
	andb	%bpl, %r8b
	leaq	(%r10,%r10,4), %r10
	movzbl	%bl, %ebx
	cmpb	$9, %bl
	cmovael	%r11d, %ebx
	movzbl	%bl, %ebx
	leaq	(%rbx,%r10,2), %r10
	leaq	(%rdi,%r9), %rbx
	incq	%rbx
	incq	%r9
	incq	%rcx
	cmpq	$1, %rbx
	jne	.LBB0_7
	cmpq	$17, %rdx
	ja	.LBB0_14
	jmp	.LBB0_15
.LBB0_4:
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	.cfi_restore %rbp
	movq	$0, (%rax)
	retq
.LBB0_5:
	leaq	.Lanon.099fb995346f31c749f6e40db0f395e3.2(%rip), %rcx
	movq	%rcx, 8(%rax)
	movq	$26, 16(%rax)
	movq	$2, (%rax)
	retq
.LBB0_10:
	.cfi_def_cfa_offset 24
	.cfi_offset %rbx, -24
	.cfi_offset %rbp, -16
	cmpq	%rdx, %r9
	jae	.LBB0_15
	cmpb	$10, 1(%r9,%rsi)
	jne	.LBB0_16
	cmpq	$1, %r9
	setne	%dl
	testb	%r8b, %dl
	je	.LBB0_14
	movq	$1, (%rax)
	movq	%r10, 8(%rax)
	movq	%rcx, 16(%rax)
	popq	%rbx
	.cfi_def_cfa_offset 16
	popq	%rbp
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	.cfi_restore %rbp
	retq
.LBB0_15:
	.cfi_def_cfa_offset 24
	.cfi_offset %rbx, -24
	.cfi_offset %rbp, -16
	movq	$0, (%rax)
	popq	%rbx
	.cfi_def_cfa_offset 16
	popq	%rbp
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	.cfi_restore %rbp
	retq
.LBB0_14:
	.cfi_def_cfa_offset 24
	.cfi_offset %rbx, -24
	.cfi_offset %rbp, -16
	leaq	.Lanon.099fb995346f31c749f6e40db0f395e3.0(%rip), %rcx
	movq	%rcx, 8(%rax)
	movq	$20, 16(%rax)
	movq	$2, (%rax)
	popq	%rbx
	.cfi_def_cfa_offset 16
	popq	%rbp
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	.cfi_restore %rbp
	retq
.LBB0_16:
	.cfi_def_cfa_offset 24
	.cfi_offset %rbx, -24
	.cfi_offset %rbp, -16
	leaq	.Lanon.099fb995346f31c749f6e40db0f395e3.1(%rip), %rcx
	movq	%rcx, 8(%rax)
	movq	$21, 16(%rax)
	movq	$2, (%rax)
	popq	%rbx
	.cfi_def_cfa_offset 16
	popq	%rbp
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	.cfi_restore %rbp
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
