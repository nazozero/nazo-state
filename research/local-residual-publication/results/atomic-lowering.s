	.att_syntax
	.file	"atomic_lowering.8ce51bccf49b505c-cgu.0"
	.section	.text._RNvCsc5YNcyMkJVU_15atomic_lowering8load_u64,"ax",@progbits
	.globl	_RNvCsc5YNcyMkJVU_15atomic_lowering8load_u64
	.prefalign	4, .Lfunc_end0, nop
	.type	_RNvCsc5YNcyMkJVU_15atomic_lowering8load_u64,@function
_RNvCsc5YNcyMkJVU_15atomic_lowering8load_u64:
	.cfi_startproc
	movq	(%rdi), %rax
	retq
.Lfunc_end0:
	.size	_RNvCsc5YNcyMkJVU_15atomic_lowering8load_u64, .Lfunc_end0-_RNvCsc5YNcyMkJVU_15atomic_lowering8load_u64
	.cfi_endproc

	.section	.text._RNvCsc5YNcyMkJVU_15atomic_lowering9store_u32,"ax",@progbits
	.globl	_RNvCsc5YNcyMkJVU_15atomic_lowering9store_u32
	.prefalign	4, .Lfunc_end1, nop
	.type	_RNvCsc5YNcyMkJVU_15atomic_lowering9store_u32,@function
_RNvCsc5YNcyMkJVU_15atomic_lowering9store_u32:
	.cfi_startproc
	xchgl	%esi, (%rdi)
	retq
.Lfunc_end1:
	.size	_RNvCsc5YNcyMkJVU_15atomic_lowering9store_u32, .Lfunc_end1-_RNvCsc5YNcyMkJVU_15atomic_lowering9store_u32
	.cfi_endproc

	.section	.text._RNvCsc5YNcyMkJVU_15atomic_lowering9store_u64,"ax",@progbits
	.globl	_RNvCsc5YNcyMkJVU_15atomic_lowering9store_u64
	.prefalign	4, .Lfunc_end2, nop
	.type	_RNvCsc5YNcyMkJVU_15atomic_lowering9store_u64,@function
_RNvCsc5YNcyMkJVU_15atomic_lowering9store_u64:
	.cfi_startproc
	xchgq	%rsi, (%rdi)
	retq
.Lfunc_end2:
	.size	_RNvCsc5YNcyMkJVU_15atomic_lowering9store_u64, .Lfunc_end2-_RNvCsc5YNcyMkJVU_15atomic_lowering9store_u64
	.cfi_endproc

	.ident	"rustc version 1.100.0 (0ef1bc386 2026-11-09)"
	.section	".note.GNU-stack","",@progbits
