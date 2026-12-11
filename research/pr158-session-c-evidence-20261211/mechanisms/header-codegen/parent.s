	.att_syntax
	.file	"parent.daee071736cd95ee-cgu.0"
	.section	.text.header,"ax",@progbits
	.globl	header
	.prefalign	4, .Lfunc_end0, nop
	.type	header,@function
header:
	.cfi_startproc
	cmpq	%rdx, %rcx
	jae	.LBB0_12
	cmpb	%r8b, (%rsi,%rcx)
	jne	.LBB0_13
	pushq	%rbp
	.cfi_def_cfa_offset 16
	pushq	%r15
	.cfi_def_cfa_offset 24
	pushq	%r14
	.cfi_def_cfa_offset 32
	pushq	%rbx
	.cfi_def_cfa_offset 40
	.cfi_offset %rbx, -40
	.cfi_offset %r14, -32
	.cfi_offset %r15, -24
	.cfi_offset %rbp, -16
	leaq	1(%rcx), %rbx
	movq	%rdx, %r11
	subq	%rbx, %r11
	addq	%rcx, %rsi
	subq	%rdx, %rbx
	movb	$1, %r10b
	movq	$-18, %r9
	xorl	%r8d, %r8d
	movl	$10, %r14d
	movl	$9, %ebp
	.p2align	4
.LBB0_3:
	leaq	(%rbx,%r9), %rax
	cmpq	$-18, %rax
	je	.LBB0_9
	movzbl	19(%rsi,%r9), %r15d
	cmpb	$13, %r15b
	je	.LBB0_15
	movq	%r8, %rax
	mulq	%r14
	jo	.LBB0_8
	addb	$-48, %r15b
	cmpb	$10, %r15b
	setb	%dl
	movzbl	%r15b, %r15d
	cmpb	$9, %r15b
	cmovael	%ebp, %r15d
	movzbl	%r15b, %r15d
	addq	%r15, %rax
	jb	.LBB0_8
	andb	%r10b, %dl
	movl	%edx, %r10d
	movq	%rax, %r8
	incq	%r9
	jne	.LBB0_3
	jmp	.LBB0_9
.LBB0_8:
	xorl	%r10d, %r10d
	incq	%r9
	jne	.LBB0_3
.LBB0_9:
	cmpq	$17, %r11
	jbe	.LBB0_19
.LBB0_10:
	leaq	.Lanon.099fb995346f31c749f6e40db0f395e3.0(%rip), %rax
	movq	%rax, 8(%rdi)
	movq	$20, 16(%rdi)
.LBB0_11:
	movq	$2, (%rdi)
	jmp	.LBB0_20
.LBB0_12:
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	.cfi_restore %rbp
	.cfi_restore %r14
	.cfi_restore %r15
	movq	$0, (%rdi)
	movq	%rdi, %rax
	retq
.LBB0_13:
	leaq	.Lanon.099fb995346f31c749f6e40db0f395e3.2(%rip), %rax
	movq	%rax, 8(%rdi)
	movq	$26, 16(%rdi)
	movq	$2, (%rdi)
	movq	%rdi, %rax
	retq
.LBB0_15:
	.cfi_def_cfa_offset 40
	.cfi_offset %rbx, -40
	.cfi_offset %rbp, -16
	.cfi_offset %r14, -32
	.cfi_offset %r15, -24
	leaq	19(%r9), %rax
	cmpq	%r11, %rax
	jae	.LBB0_19
	cmpb	$10, 20(%r9,%rsi)
	jne	.LBB0_21
	cmpq	$-18, %r9
	setne	%al
	testb	%r10b, %al
	je	.LBB0_10
	leaq	(%rcx,%r9), %rax
	addq	$21, %rax
	movq	$1, (%rdi)
	movq	%r8, 8(%rdi)
	movq	%rax, 16(%rdi)
	jmp	.LBB0_20
.LBB0_19:
	movq	$0, (%rdi)
.LBB0_20:
	popq	%rbx
	.cfi_def_cfa_offset 32
	popq	%r14
	.cfi_def_cfa_offset 24
	popq	%r15
	.cfi_def_cfa_offset 16
	popq	%rbp
	.cfi_def_cfa_offset 8
	.cfi_restore %rbx
	.cfi_restore %r14
	.cfi_restore %r15
	.cfi_restore %rbp
	movq	%rdi, %rax
	retq
.LBB0_21:
	.cfi_def_cfa_offset 40
	.cfi_offset %rbx, -40
	.cfi_offset %rbp, -16
	.cfi_offset %r14, -32
	.cfi_offset %r15, -24
	leaq	.Lanon.099fb995346f31c749f6e40db0f395e3.1(%rip), %rax
	movq	%rax, 8(%rdi)
	movq	$21, 16(%rdi)
	jmp	.LBB0_11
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
