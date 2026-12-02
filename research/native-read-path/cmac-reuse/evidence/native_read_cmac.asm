
/tmp/nazo-native-read/cmac-target/release/native-read:     file format elf64-x86-64


Disassembly of section .text:

0000000000050350 <native_read_cmac>:
   50350:	55                   	push   %rbp
   50351:	41 57                	push   %r15
   50353:	41 56                	push   %r14
   50355:	53                   	push   %rbx
   50356:	50                   	push   %rax
   50357:	49 89 f7             	mov    %rsi,%r15
   5035a:	48 89 fb             	mov    %rdi,%rbx
   5035d:	48 83 c7 20          	add    $0x20,%rdi
   50361:	e8 9a 71 fe ff       	call   37500 <<native_read::keyed_cmac::CmacBuilder as core::hash::BuildHasher>::hash_one::<&[u8; 16]>>
   50366:	49 89 c6             	mov    %rax,%r14
   50369:	48 89 c7             	mov    %rax,%rdi
   5036c:	48 c1 ef 20          	shr    $0x20,%rdi
   50370:	48 8b 43 18          	mov    0x18(%rbx),%rax
   50374:	8d 48 ff             	lea    -0x1(%rax),%ecx
   50377:	21 cf                	and    %ecx,%edi
   50379:	48 85 c0             	test   %rax,%rax
   5037c:	0f 84 5e 01 00 00    	je     504e0 <native_read_cmac+0x190>
   50382:	48 8b 43 10          	mov    0x10(%rbx),%rax
   50386:	48 c1 e7 07          	shl    $0x7,%rdi
   5038a:	48 8d 1c 38          	lea    (%rax,%rdi,1),%rbx
   5038e:	48 8b 04 38          	mov    (%rax,%rdi,1),%rax
   50392:	89 c1                	mov    %eax,%ecx
   50394:	83 e1 08             	and    $0x8,%ecx
   50397:	c1 e9 03             	shr    $0x3,%ecx
   5039a:	48 83 f8 f0          	cmp    $0xfffffffffffffff0,%rax
   5039e:	0f 93 c2             	setae  %dl
   503a1:	08 ca                	or     %cl,%dl
   503a3:	74 0a                	je     503af <native_read_cmac+0x5f>
   503a5:	48 89 df             	mov    %rbx,%rdi
   503a8:	e8 53 94 ff ff       	call   49800 <<parking_lot::raw_rwlock::RawRwLock>::lock_shared_slow>
   503ad:	eb 0b                	jmp    503ba <native_read_cmac+0x6a>
   503af:	48 8d 48 10          	lea    0x10(%rax),%rcx
   503b3:	f0 48 0f b1 0b       	lock cmpxchg %rcx,(%rbx)
   503b8:	75 eb                	jne    503a5 <native_read_cmac+0x55>
   503ba:	4c 89 f0             	mov    %r14,%rax
   503bd:	48 c1 e8 39          	shr    $0x39,%rax
   503c1:	48 8b 4b 08          	mov    0x8(%rbx),%rcx
   503c5:	48 8b 53 10          	mov    0x10(%rbx),%rdx
   503c9:	66 0f 6e c0          	movd   %eax,%xmm0
   503cd:	66 0f 60 c0          	punpcklbw %xmm0,%xmm0
   503d1:	f2 0f 70 c0 00       	pshuflw $0x0,%xmm0,%xmm0
   503d6:	66 0f 70 c0 44       	pshufd $0x44,%xmm0,%xmm0
   503db:	49 8b 37             	mov    (%r15),%rsi
   503de:	49 8b 7f 08          	mov    0x8(%r15),%rdi
   503e2:	31 c0                	xor    %eax,%eax
   503e4:	66 0f 76 c9          	pcmpeqd %xmm1,%xmm1
   503e8:	45 31 c0             	xor    %r8d,%r8d
   503eb:	49 21 d6             	and    %rdx,%r14
   503ee:	f3 42 0f 6f 14 31    	movdqu (%rcx,%r14,1),%xmm2
   503f4:	66 0f 6f da          	movdqa %xmm2,%xmm3
   503f8:	66 0f 74 d8          	pcmpeqb %xmm0,%xmm3
   503fc:	66 44 0f d7 cb       	pmovmskb %xmm3,%r9d
   50401:	45 85 c9             	test   %r9d,%r9d
   50404:	74 3a                	je     50440 <native_read_cmac+0xf0>
   50406:	f3 45 0f bc d1       	tzcnt  %r9d,%r10d
   5040b:	4d 01 f2             	add    %r14,%r10
   5040e:	49 21 d2             	and    %rdx,%r10
   50411:	49 c1 e2 06          	shl    $0x6,%r10
   50415:	49 89 cf             	mov    %rcx,%r15
   50418:	4d 29 d7             	sub    %r10,%r15
   5041b:	4d 8b 57 f8          	mov    -0x8(%r15),%r10
   5041f:	49 31 fa             	xor    %rdi,%r10
   50422:	4d 8b 5f f0          	mov    -0x10(%r15),%r11
   50426:	49 31 f3             	xor    %rsi,%r11
   50429:	4d 09 d3             	or     %r10,%r11
   5042c:	74 2d                	je     5045b <native_read_cmac+0x10b>
   5042e:	45 8d 51 ff          	lea    -0x1(%r9),%r10d
   50432:	66 45 21 ca          	and    %r9w,%r10w
   50436:	45 89 d1             	mov    %r10d,%r9d
   50439:	75 cb                	jne    50406 <native_read_cmac+0xb6>
   5043b:	0f 1f 44 00 00       	nopl   0x0(%rax,%rax,1)
   50440:	66 0f 74 d1          	pcmpeqb %xmm1,%xmm2
   50444:	66 44 0f d7 ca       	pmovmskb %xmm2,%r9d
   50449:	45 85 c9             	test   %r9d,%r9d
   5044c:	75 61                	jne    504af <native_read_cmac+0x15f>
   5044e:	4d 01 c6             	add    %r8,%r14
   50451:	49 83 c6 10          	add    $0x10,%r14
   50455:	49 83 c0 10          	add    $0x10,%r8
   50459:	eb 90                	jmp    503eb <native_read_cmac+0x9b>
   5045b:	41 8b 6f e0          	mov    -0x20(%r15),%ebp
   5045f:	83 fd ff             	cmp    $0xffffffff,%ebp
   50462:	74 20                	je     50484 <native_read_cmac+0x134>
   50464:	4d 8b 77 d8          	mov    -0x28(%r15),%r14
   50468:	bf 01 00 00 00       	mov    $0x1,%edi
   5046d:	e8 be ec 01 00       	call   6f130 <<std::sys::pal::unix::time::Timespec>::now>
   50472:	4c 39 f0             	cmp    %r14,%rax
   50475:	75 08                	jne    5047f <native_read_cmac+0x12f>
   50477:	39 ea                	cmp    %ebp,%edx
   50479:	72 09                	jb     50484 <native_read_cmac+0x134>
   5047b:	31 c0                	xor    %eax,%eax
   5047d:	eb 30                	jmp    504af <native_read_cmac+0x15f>
   5047f:	4c 39 f0             	cmp    %r14,%rax
   50482:	7d f7                	jge    5047b <native_read_cmac+0x12b>
   50484:	49 8b 4f d0          	mov    -0x30(%r15),%rcx
   50488:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
   5048f:	48 83 f9 10          	cmp    $0x10,%rcx
   50493:	72 1a                	jb     504af <native_read_cmac+0x15f>
   50495:	49 8b 57 c8          	mov    -0x38(%r15),%rdx
   50499:	48 8b 32             	mov    (%rdx),%rsi
   5049c:	48 c1 c6 11          	rol    $0x11,%rsi
   504a0:	48 89 c8             	mov    %rcx,%rax
   504a3:	48 c1 e0 20          	shl    $0x20,%rax
   504a7:	48 33 44 0a f8       	xor    -0x8(%rdx,%rcx,1),%rax
   504ac:	48 31 f0             	xor    %rsi,%rax
   504af:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   504b6:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   504bb:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   504bf:	48 83 f9 12          	cmp    $0x12,%rcx
   504c3:	74 0b                	je     504d0 <native_read_cmac+0x180>
   504c5:	48 83 c4 08          	add    $0x8,%rsp
   504c9:	5b                   	pop    %rbx
   504ca:	41 5e                	pop    %r14
   504cc:	41 5f                	pop    %r15
   504ce:	5d                   	pop    %rbp
   504cf:	c3                   	ret
   504d0:	48 89 df             	mov    %rbx,%rdi
   504d3:	48 89 c3             	mov    %rax,%rbx
   504d6:	e8 b5 97 ff ff       	call   49c90 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   504db:	48 89 d8             	mov    %rbx,%rax
   504de:	eb e5                	jmp    504c5 <native_read_cmac+0x175>
   504e0:	48 8d 15 89 bd 03 00 	lea    0x3bd89(%rip),%rdx        # 8c270 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x530>
   504e7:	31 f6                	xor    %esi,%esi
   504e9:	ff 15 b1 e6 03 00    	call   *0x3e6b1(%rip)        # 8eba0 <_DYNAMIC+0x240>
   504ef:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   504f6:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   504fb:	49 89 c6             	mov    %rax,%r14
   504fe:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   50502:	48 83 f9 12          	cmp    $0x12,%rcx
   50506:	74 08                	je     50510 <native_read_cmac+0x1c0>
   50508:	4c 89 f7             	mov    %r14,%rdi
   5050b:	e8 e0 9f 03 00       	call   8a4f0 <_Unwind_Resume@plt>
   50510:	48 89 df             	mov    %rbx,%rdi
   50513:	e8 78 97 ff ff       	call   49c90 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   50518:	eb ee                	jmp    50508 <native_read_cmac+0x1b8>
   5051a:	ff 15 18 e7 03 00    	call   *0x3e718(%rip)        # 8ec38 <_DYNAMIC+0x2d8>

Disassembly of section .init:

Disassembly of section .fini:

Disassembly of section .plt:
