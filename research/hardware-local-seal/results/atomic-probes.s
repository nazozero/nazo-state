	.att_syntax
	.file	"atomic_probes.b9d34ba5dc09825d-cgu.0"
	.section	.text._RNvCsfX8VV8PxkFR_13atomic_probes11swap_acqrel,"ax",@progbits
	.globl	_RNvCsfX8VV8PxkFR_13atomic_probes11swap_acqrel
	.prefalign	4, .Lfunc_end0, nop
	.type	_RNvCsfX8VV8PxkFR_13atomic_probes11swap_acqrel,@function
_RNvCsfX8VV8PxkFR_13atomic_probes11swap_acqrel:
	.cfi_startproc
	movq	%rsi, %rax
	xchgq	%rax, (%rdi)
	retq
.Lfunc_end0:
	.size	_RNvCsfX8VV8PxkFR_13atomic_probes11swap_acqrel, .Lfunc_end0-_RNvCsfX8VV8PxkFR_13atomic_probes11swap_acqrel
	.cfi_endproc

	.section	.text._RNvCsfX8VV8PxkFR_13atomic_probes12load_acquire,"ax",@progbits
	.globl	_RNvCsfX8VV8PxkFR_13atomic_probes12load_acquire
	.prefalign	4, .Lfunc_end1, nop
	.type	_RNvCsfX8VV8PxkFR_13atomic_probes12load_acquire,@function
_RNvCsfX8VV8PxkFR_13atomic_probes12load_acquire:
	.cfi_startproc
	movq	(%rdi), %rax
	retq
.Lfunc_end1:
	.size	_RNvCsfX8VV8PxkFR_13atomic_probes12load_acquire, .Lfunc_end1-_RNvCsfX8VV8PxkFR_13atomic_probes12load_acquire
	.cfi_endproc

	.section	.text._RNvCsfX8VV8PxkFR_13atomic_probes12load_relaxed,"ax",@progbits
	.globl	_RNvCsfX8VV8PxkFR_13atomic_probes12load_relaxed
	.prefalign	4, .Lfunc_end2, nop
	.type	_RNvCsfX8VV8PxkFR_13atomic_probes12load_relaxed,@function
_RNvCsfX8VV8PxkFR_13atomic_probes12load_relaxed:
	.cfi_startproc
	movq	(%rdi), %rax
	retq
.Lfunc_end2:
	.size	_RNvCsfX8VV8PxkFR_13atomic_probes12load_relaxed, .Lfunc_end2-_RNvCsfX8VV8PxkFR_13atomic_probes12load_relaxed
	.cfi_endproc

	.section	.text._RNvCsfX8VV8PxkFR_13atomic_probes13store_relaxed,"ax",@progbits
	.globl	_RNvCsfX8VV8PxkFR_13atomic_probes13store_relaxed
	.prefalign	4, .Lfunc_end3, nop
	.type	_RNvCsfX8VV8PxkFR_13atomic_probes13store_relaxed,@function
_RNvCsfX8VV8PxkFR_13atomic_probes13store_relaxed:
	.cfi_startproc
	movq	%rsi, (%rdi)
	retq
.Lfunc_end3:
	.size	_RNvCsfX8VV8PxkFR_13atomic_probes13store_relaxed, .Lfunc_end3-_RNvCsfX8VV8PxkFR_13atomic_probes13store_relaxed
	.cfi_endproc

	.section	.text._RNvCsfX8VV8PxkFR_13atomic_probes13store_release,"ax",@progbits
	.globl	_RNvCsfX8VV8PxkFR_13atomic_probes13store_release
	.prefalign	4, .Lfunc_end4, nop
	.type	_RNvCsfX8VV8PxkFR_13atomic_probes13store_release,@function
_RNvCsfX8VV8PxkFR_13atomic_probes13store_release:
	.cfi_startproc
	movq	%rsi, (%rdi)
	retq
.Lfunc_end4:
	.size	_RNvCsfX8VV8PxkFR_13atomic_probes13store_release, .Lfunc_end4-_RNvCsfX8VV8PxkFR_13atomic_probes13store_release
	.cfi_endproc

	.section	.text._RNvCsfX8VV8PxkFR_13atomic_probes7load_sc,"ax",@progbits
	.globl	_RNvCsfX8VV8PxkFR_13atomic_probes7load_sc
	.prefalign	4, .Lfunc_end5, nop
	.type	_RNvCsfX8VV8PxkFR_13atomic_probes7load_sc,@function
_RNvCsfX8VV8PxkFR_13atomic_probes7load_sc:
	.cfi_startproc
	movq	(%rdi), %rax
	retq
.Lfunc_end5:
	.size	_RNvCsfX8VV8PxkFR_13atomic_probes7load_sc, .Lfunc_end5-_RNvCsfX8VV8PxkFR_13atomic_probes7load_sc
	.cfi_endproc

	.section	.text._RNvCsfX8VV8PxkFR_13atomic_probes8store_sc,"ax",@progbits
	.globl	_RNvCsfX8VV8PxkFR_13atomic_probes8store_sc
	.prefalign	4, .Lfunc_end6, nop
	.type	_RNvCsfX8VV8PxkFR_13atomic_probes8store_sc,@function
_RNvCsfX8VV8PxkFR_13atomic_probes8store_sc:
	.cfi_startproc
	xchgq	%rsi, (%rdi)
	retq
.Lfunc_end6:
	.size	_RNvCsfX8VV8PxkFR_13atomic_probes8store_sc, .Lfunc_end6-_RNvCsfX8VV8PxkFR_13atomic_probes8store_sc
	.cfi_endproc

	.ident	"rustc version 1.100.0 (0ef1bc386 2026-11-09)"
	.section	".note.GNU-stack","",@progbits
