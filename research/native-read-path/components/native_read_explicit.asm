
/tmp/c78-target/release/native-read:     file format elf64-x86-64


Disassembly of section .text:

00000000000454e0 <native_read_explicit>:
   454e0:	55                   	push   %rbp
   454e1:	41 57                	push   %r15
   454e3:	41 56                	push   %r14
   454e5:	41 54                	push   %r12
   454e7:	53                   	push   %rbx
   454e8:	48 83 ec 20          	sub    $0x20,%rsp
   454ec:	48 89 f2             	mov    %rsi,%rdx
   454ef:	48 89 fe             	mov    %rdi,%rsi
   454f2:	48 8d 7c 24 08       	lea    0x8(%rsp),%rdi
   454f7:	e8 74 8c fe ff       	call   2e170 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::prepare_read_explicit::<[u8; 16]>>
   454fc:	48 8b 5c 24 08       	mov    0x8(%rsp),%rbx
   45501:	48 8b 03             	mov    (%rbx),%rax
   45504:	89 c1                	mov    %eax,%ecx
   45506:	83 e1 08             	and    $0x8,%ecx
   45509:	c1 e9 03             	shr    $0x3,%ecx
   4550c:	48 83 f8 f0          	cmp    $0xfffffffffffffff0,%rax
   45510:	0f 93 c2             	setae  %dl
   45513:	08 ca                	or     %cl,%dl
   45515:	74 0a                	je     45521 <native_read_explicit+0x41>
   45517:	48 89 df             	mov    %rbx,%rdi
   4551a:	e8 61 b6 ff ff       	call   40b80 <<parking_lot::raw_rwlock::RawRwLock>::lock_shared_slow>
   4551f:	eb 0b                	jmp    4552c <native_read_explicit+0x4c>
   45521:	48 8d 48 10          	lea    0x10(%rax),%rcx
   45525:	f0 48 0f b1 0b       	lock cmpxchg %rcx,(%rbx)
   4552a:	75 eb                	jne    45517 <native_read_explicit+0x37>
   4552c:	48 8b 4c 24 10       	mov    0x10(%rsp),%rcx
   45531:	48 8b 54 24 18       	mov    0x18(%rsp),%rdx
   45536:	48 89 d0             	mov    %rdx,%rax
   45539:	48 c1 e8 39          	shr    $0x39,%rax
   4553d:	48 8b 73 08          	mov    0x8(%rbx),%rsi
   45541:	48 8b 7b 10          	mov    0x10(%rbx),%rdi
   45545:	66 0f 6e c0          	movd   %eax,%xmm0
   45549:	66 0f 60 c0          	punpcklbw %xmm0,%xmm0
   4554d:	f2 0f 70 c0 00       	pshuflw $0x0,%xmm0,%xmm0
   45552:	66 0f 70 c0 44       	pshufd $0x44,%xmm0,%xmm0
   45557:	31 c0                	xor    %eax,%eax
   45559:	66 0f 76 c9          	pcmpeqd %xmm1,%xmm1
   4555d:	45 31 c0             	xor    %r8d,%r8d
   45560:	48 21 fa             	and    %rdi,%rdx
   45563:	f3 0f 6f 14 16       	movdqu (%rsi,%rdx,1),%xmm2
   45568:	66 0f 6f da          	movdqa %xmm2,%xmm3
   4556c:	66 0f 74 d8          	pcmpeqb %xmm0,%xmm3
   45570:	66 44 0f d7 cb       	pmovmskb %xmm3,%r9d
   45575:	45 85 c9             	test   %r9d,%r9d
   45578:	74 46                	je     455c0 <native_read_explicit+0xe0>
   4557a:	4c 8b 11             	mov    (%rcx),%r10
   4557d:	4c 8b 59 08          	mov    0x8(%rcx),%r11
   45581:	f3 45 0f bc f9       	tzcnt  %r9d,%r15d
   45586:	49 01 d7             	add    %rdx,%r15
   45589:	49 21 ff             	and    %rdi,%r15
   4558c:	49 c1 e7 06          	shl    $0x6,%r15
   45590:	49 89 f6             	mov    %rsi,%r14
   45593:	4d 29 fe             	sub    %r15,%r14
   45596:	4d 8b 7e f8          	mov    -0x8(%r14),%r15
   4559a:	4d 31 df             	xor    %r11,%r15
   4559d:	4d 8b 66 f0          	mov    -0x10(%r14),%r12
   455a1:	4d 31 d4             	xor    %r10,%r12
   455a4:	4d 09 fc             	or     %r15,%r12
   455a7:	74 32                	je     455db <native_read_explicit+0xfb>
   455a9:	41 8d 69 ff          	lea    -0x1(%r9),%ebp
   455ad:	66 44 21 cd          	and    %r9w,%bp
   455b1:	41 89 e9             	mov    %ebp,%r9d
   455b4:	75 cb                	jne    45581 <native_read_explicit+0xa1>
   455b6:	66 2e 0f 1f 84 00 00 	cs nopw 0x0(%rax,%rax,1)
   455bd:	00 00 00

   455c0:	66 0f 74 d1          	pcmpeqb %xmm1,%xmm2
   455c4:	66 44 0f d7 ca       	pmovmskb %xmm2,%r9d
   455c9:	45 85 c9             	test   %r9d,%r9d
   455cc:	75 61                	jne    4562f <native_read_explicit+0x14f>
   455ce:	4c 01 c2             	add    %r8,%rdx
   455d1:	48 83 c2 10          	add    $0x10,%rdx
   455d5:	49 83 c0 10          	add    $0x10,%r8
   455d9:	eb 85                	jmp    45560 <native_read_explicit+0x80>
   455db:	41 8b 6e e0          	mov    -0x20(%r14),%ebp
   455df:	83 fd ff             	cmp    $0xffffffff,%ebp
   455e2:	74 20                	je     45604 <native_read_explicit+0x124>
   455e4:	4d 8b 7e d8          	mov    -0x28(%r14),%r15
   455e8:	bf 01 00 00 00       	mov    $0x1,%edi
   455ed:	e8 6e eb 01 00       	call   64160 <<std::sys::pal::unix::time::Timespec>::now>
   455f2:	4c 39 f8             	cmp    %r15,%rax
   455f5:	75 08                	jne    455ff <native_read_explicit+0x11f>
   455f7:	39 ea                	cmp    %ebp,%edx
   455f9:	72 09                	jb     45604 <native_read_explicit+0x124>
   455fb:	31 c0                	xor    %eax,%eax
   455fd:	eb 30                	jmp    4562f <native_read_explicit+0x14f>
   455ff:	4c 39 f8             	cmp    %r15,%rax
   45602:	7d f7                	jge    455fb <native_read_explicit+0x11b>
   45604:	49 8b 4e d0          	mov    -0x30(%r14),%rcx
   45608:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
   4560f:	48 83 f9 10          	cmp    $0x10,%rcx
   45613:	72 1a                	jb     4562f <native_read_explicit+0x14f>
   45615:	49 8b 56 c8          	mov    -0x38(%r14),%rdx
   45619:	48 8b 32             	mov    (%rdx),%rsi
   4561c:	48 c1 c6 11          	rol    $0x11,%rsi
   45620:	48 89 c8             	mov    %rcx,%rax
   45623:	48 c1 e0 20          	shl    $0x20,%rax
   45627:	48 33 44 0a f8       	xor    -0x8(%rdx,%rcx,1),%rax
   4562c:	48 31 f0             	xor    %rsi,%rax
   4562f:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   45636:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   4563b:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   4563f:	48 83 f9 12          	cmp    $0x12,%rcx
   45643:	74 0d                	je     45652 <native_read_explicit+0x172>
   45645:	48 83 c4 20          	add    $0x20,%rsp
   45649:	5b                   	pop    %rbx
   4564a:	41 5c                	pop    %r12
   4564c:	41 5e                	pop    %r14
   4564e:	41 5f                	pop    %r15
   45650:	5d                   	pop    %rbp
   45651:	c3                   	ret
   45652:	48 89 df             	mov    %rbx,%rdi
   45655:	48 89 c3             	mov    %rax,%rbx
   45658:	e8 b3 b9 ff ff       	call   41010 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   4565d:	48 89 d8             	mov    %rbx,%rax
   45660:	eb e3                	jmp    45645 <native_read_explicit+0x165>
   45662:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   45669:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   4566e:	49 89 c6             	mov    %rax,%r14
   45671:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   45675:	48 83 f9 12          	cmp    $0x12,%rcx
   45679:	74 08                	je     45683 <native_read_explicit+0x1a3>
   4567b:	4c 89 f7             	mov    %r14,%rdi
   4567e:	e8 dd 9d 03 00       	call   7f460 <_Unwind_Resume@plt>
   45683:	48 89 df             	mov    %rbx,%rdi
   45686:	e8 85 b9 ff ff       	call   41010 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   4568b:	eb ee                	jmp    4567b <native_read_explicit+0x19b>
   4568d:	ff 15 f5 e0 03 00    	call   *0x3e0f5(%rip)        # 83788 <_DYNAMIC+0x2a0>

Disassembly of section .init:

Disassembly of section .fini:

Disassembly of section .plt:
