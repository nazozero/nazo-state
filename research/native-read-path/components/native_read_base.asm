
/tmp/c78-target/release/native-read:     file format elf64-x86-64


Disassembly of section .text:

0000000000045300 <native_read_base>:
   45300:	55                   	push   %rbp
   45301:	41 57                	push   %r15
   45303:	41 56                	push   %r14
   45305:	53                   	push   %rbx
   45306:	50                   	push   %rax
   45307:	49 89 f7             	mov    %rsi,%r15
   4530a:	48 89 fb             	mov    %rdi,%rbx
   4530d:	48 8b 3f             	mov    (%rdi),%rdi
   45310:	48 8b 73 08          	mov    0x8(%rbx),%rsi
   45314:	4c 89 fa             	mov    %r15,%rdx
   45317:	e8 44 da fe ff       	call   32d60 <<std::hash::random::RandomState as core::hash::BuildHasher>::hash_one::<&[u8; 16]>>
   4531c:	49 89 c6             	mov    %rax,%r14
   4531f:	48 89 c7             	mov    %rax,%rdi
   45322:	48 c1 ef 20          	shr    $0x20,%rdi
   45326:	48 8b 43 18          	mov    0x18(%rbx),%rax
   4532a:	8d 48 ff             	lea    -0x1(%rax),%ecx
   4532d:	21 cf                	and    %ecx,%edi
   4532f:	48 85 c0             	test   %rax,%rax
   45332:	0f 84 68 01 00 00    	je     454a0 <native_read_base+0x1a0>
   45338:	48 8b 43 10          	mov    0x10(%rbx),%rax
   4533c:	48 c1 e7 07          	shl    $0x7,%rdi
   45340:	48 8d 1c 38          	lea    (%rax,%rdi,1),%rbx
   45344:	48 8b 04 38          	mov    (%rax,%rdi,1),%rax
   45348:	89 c1                	mov    %eax,%ecx
   4534a:	83 e1 08             	and    $0x8,%ecx
   4534d:	c1 e9 03             	shr    $0x3,%ecx
   45350:	48 83 f8 f0          	cmp    $0xfffffffffffffff0,%rax
   45354:	0f 93 c2             	setae  %dl
   45357:	08 ca                	or     %cl,%dl
   45359:	74 0a                	je     45365 <native_read_base+0x65>
   4535b:	48 89 df             	mov    %rbx,%rdi
   4535e:	e8 1d b8 ff ff       	call   40b80 <<parking_lot::raw_rwlock::RawRwLock>::lock_shared_slow>
   45363:	eb 0b                	jmp    45370 <native_read_base+0x70>
   45365:	48 8d 48 10          	lea    0x10(%rax),%rcx
   45369:	f0 48 0f b1 0b       	lock cmpxchg %rcx,(%rbx)
   4536e:	75 eb                	jne    4535b <native_read_base+0x5b>
   45370:	4c 89 f0             	mov    %r14,%rax
   45373:	48 c1 e8 39          	shr    $0x39,%rax
   45377:	48 8b 4b 08          	mov    0x8(%rbx),%rcx
   4537b:	48 8b 53 10          	mov    0x10(%rbx),%rdx
   4537f:	66 0f 6e c0          	movd   %eax,%xmm0
   45383:	66 0f 60 c0          	punpcklbw %xmm0,%xmm0
   45387:	f2 0f 70 c0 00       	pshuflw $0x0,%xmm0,%xmm0
   4538c:	66 0f 70 c0 44       	pshufd $0x44,%xmm0,%xmm0
   45391:	49 8b 37             	mov    (%r15),%rsi
   45394:	49 8b 7f 08          	mov    0x8(%r15),%rdi
   45398:	31 c0                	xor    %eax,%eax
   4539a:	66 0f 76 c9          	pcmpeqd %xmm1,%xmm1
   4539e:	45 31 c0             	xor    %r8d,%r8d
   453a1:	49 21 d6             	and    %rdx,%r14
   453a4:	f3 42 0f 6f 14 31    	movdqu (%rcx,%r14,1),%xmm2
   453aa:	66 0f 6f da          	movdqa %xmm2,%xmm3
   453ae:	66 0f 74 d8          	pcmpeqb %xmm0,%xmm3
   453b2:	66 44 0f d7 cb       	pmovmskb %xmm3,%r9d
   453b7:	45 85 c9             	test   %r9d,%r9d
   453ba:	74 44                	je     45400 <native_read_base+0x100>
   453bc:	f3 45 0f bc d1       	tzcnt  %r9d,%r10d
   453c1:	4d 01 f2             	add    %r14,%r10
   453c4:	49 21 d2             	and    %rdx,%r10
   453c7:	49 c1 e2 06          	shl    $0x6,%r10
   453cb:	49 89 cf             	mov    %rcx,%r15
   453ce:	4d 29 d7             	sub    %r10,%r15
   453d1:	4d 8b 57 f8          	mov    -0x8(%r15),%r10
   453d5:	49 31 fa             	xor    %rdi,%r10
   453d8:	4d 8b 5f f0          	mov    -0x10(%r15),%r11
   453dc:	49 31 f3             	xor    %rsi,%r11
   453df:	4d 09 d3             	or     %r10,%r11
   453e2:	74 37                	je     4541b <native_read_base+0x11b>
   453e4:	45 8d 51 ff          	lea    -0x1(%r9),%r10d
   453e8:	66 45 21 ca          	and    %r9w,%r10w
   453ec:	45 89 d1             	mov    %r10d,%r9d
   453ef:	75 cb                	jne    453bc <native_read_base+0xbc>
   453f1:	66 66 66 66 66 66 2e 	data16 data16 data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   453f8:	0f 1f 84 00 00 00 00

   453ff:	00

   45400:	66 0f 74 d1          	pcmpeqb %xmm1,%xmm2
   45404:	66 44 0f d7 ca       	pmovmskb %xmm2,%r9d
   45409:	45 85 c9             	test   %r9d,%r9d
   4540c:	75 61                	jne    4546f <native_read_base+0x16f>
   4540e:	4d 01 c6             	add    %r8,%r14
   45411:	49 83 c6 10          	add    $0x10,%r14
   45415:	49 83 c0 10          	add    $0x10,%r8
   45419:	eb 86                	jmp    453a1 <native_read_base+0xa1>
   4541b:	41 8b 6f e0          	mov    -0x20(%r15),%ebp
   4541f:	83 fd ff             	cmp    $0xffffffff,%ebp
   45422:	74 20                	je     45444 <native_read_base+0x144>
   45424:	4d 8b 77 d8          	mov    -0x28(%r15),%r14
   45428:	bf 01 00 00 00       	mov    $0x1,%edi
   4542d:	e8 2e ed 01 00       	call   64160 <<std::sys::pal::unix::time::Timespec>::now>
   45432:	4c 39 f0             	cmp    %r14,%rax
   45435:	75 08                	jne    4543f <native_read_base+0x13f>
   45437:	39 ea                	cmp    %ebp,%edx
   45439:	72 09                	jb     45444 <native_read_base+0x144>
   4543b:	31 c0                	xor    %eax,%eax
   4543d:	eb 30                	jmp    4546f <native_read_base+0x16f>
   4543f:	4c 39 f0             	cmp    %r14,%rax
   45442:	7d f7                	jge    4543b <native_read_base+0x13b>
   45444:	49 8b 4f d0          	mov    -0x30(%r15),%rcx
   45448:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
   4544f:	48 83 f9 10          	cmp    $0x10,%rcx
   45453:	72 1a                	jb     4546f <native_read_base+0x16f>
   45455:	49 8b 57 c8          	mov    -0x38(%r15),%rdx
   45459:	48 8b 32             	mov    (%rdx),%rsi
   4545c:	48 c1 c6 11          	rol    $0x11,%rsi
   45460:	48 89 c8             	mov    %rcx,%rax
   45463:	48 c1 e0 20          	shl    $0x20,%rax
   45467:	48 33 44 0a f8       	xor    -0x8(%rdx,%rcx,1),%rax
   4546c:	48 31 f0             	xor    %rsi,%rax
   4546f:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   45476:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   4547b:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   4547f:	48 83 f9 12          	cmp    $0x12,%rcx
   45483:	74 0b                	je     45490 <native_read_base+0x190>
   45485:	48 83 c4 08          	add    $0x8,%rsp
   45489:	5b                   	pop    %rbx
   4548a:	41 5e                	pop    %r14
   4548c:	41 5f                	pop    %r15
   4548e:	5d                   	pop    %rbp
   4548f:	c3                   	ret
   45490:	48 89 df             	mov    %rbx,%rdi
   45493:	48 89 c3             	mov    %rax,%rbx
   45496:	e8 75 bb ff ff       	call   41010 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   4549b:	48 89 d8             	mov    %rbx,%rax
   4549e:	eb e5                	jmp    45485 <native_read_base+0x185>
   454a0:	48 8d 15 f9 bb 03 00 	lea    0x3bbf9(%rip),%rdx        # 810a0 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x528>
   454a7:	31 f6                	xor    %esi,%esi
   454a9:	ff 15 79 e2 03 00    	call   *0x3e279(%rip)        # 83728 <_DYNAMIC+0x240>
   454af:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   454b6:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   454bb:	49 89 c6             	mov    %rax,%r14
   454be:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   454c2:	48 83 f9 12          	cmp    $0x12,%rcx
   454c6:	74 08                	je     454d0 <native_read_base+0x1d0>
   454c8:	4c 89 f7             	mov    %r14,%rdi
   454cb:	e8 90 9f 03 00       	call   7f460 <_Unwind_Resume@plt>
   454d0:	48 89 df             	mov    %rbx,%rdi
   454d3:	e8 38 bb ff ff       	call   41010 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   454d8:	eb ee                	jmp    454c8 <native_read_base+0x1c8>
   454da:	ff 15 a8 e2 03 00    	call   *0x3e2a8(%rip)        # 83788 <_DYNAMIC+0x2a0>

Disassembly of section .init:

Disassembly of section .fini:

Disassembly of section .plt:
