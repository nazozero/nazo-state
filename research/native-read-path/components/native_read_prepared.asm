
/tmp/c78-target/release/native-read:     file format elf64-x86-64


Disassembly of section .text:

00000000000456a0 <native_read_prepared>:
   456a0:	55                   	push   %rbp
   456a1:	41 57                	push   %r15
   456a3:	41 56                	push   %r14
   456a5:	41 54                	push   %r12
   456a7:	53                   	push   %rbx
   456a8:	49 89 fe             	mov    %rdi,%r14
   456ab:	48 8b 1f             	mov    (%rdi),%rbx
   456ae:	48 8b 03             	mov    (%rbx),%rax
   456b1:	89 c1                	mov    %eax,%ecx
   456b3:	83 e1 08             	and    $0x8,%ecx
   456b6:	c1 e9 03             	shr    $0x3,%ecx
   456b9:	48 83 f8 f0          	cmp    $0xfffffffffffffff0,%rax
   456bd:	0f 93 c2             	setae  %dl
   456c0:	08 ca                	or     %cl,%dl
   456c2:	74 0a                	je     456ce <native_read_prepared+0x2e>
   456c4:	48 89 df             	mov    %rbx,%rdi
   456c7:	e8 b4 b4 ff ff       	call   40b80 <<parking_lot::raw_rwlock::RawRwLock>::lock_shared_slow>
   456cc:	eb 0b                	jmp    456d9 <native_read_prepared+0x39>
   456ce:	48 8d 48 10          	lea    0x10(%rax),%rcx
   456d2:	f0 48 0f b1 0b       	lock cmpxchg %rcx,(%rbx)
   456d7:	75 eb                	jne    456c4 <native_read_prepared+0x24>
   456d9:	49 8b 4e 08          	mov    0x8(%r14),%rcx
   456dd:	49 8b 56 10          	mov    0x10(%r14),%rdx
   456e1:	48 89 d0             	mov    %rdx,%rax
   456e4:	48 c1 e8 39          	shr    $0x39,%rax
   456e8:	48 8b 73 08          	mov    0x8(%rbx),%rsi
   456ec:	48 8b 7b 10          	mov    0x10(%rbx),%rdi
   456f0:	66 0f 6e c0          	movd   %eax,%xmm0
   456f4:	66 0f 60 c0          	punpcklbw %xmm0,%xmm0
   456f8:	f2 0f 70 c0 00       	pshuflw $0x0,%xmm0,%xmm0
   456fd:	66 0f 70 c0 44       	pshufd $0x44,%xmm0,%xmm0
   45702:	31 c0                	xor    %eax,%eax
   45704:	66 0f 76 c9          	pcmpeqd %xmm1,%xmm1
   45708:	45 31 c0             	xor    %r8d,%r8d
   4570b:	48 21 fa             	and    %rdi,%rdx
   4570e:	f3 0f 6f 14 16       	movdqu (%rsi,%rdx,1),%xmm2
   45713:	66 0f 6f da          	movdqa %xmm2,%xmm3
   45717:	66 0f 74 d8          	pcmpeqb %xmm0,%xmm3
   4571b:	66 44 0f d7 cb       	pmovmskb %xmm3,%r9d
   45720:	45 85 c9             	test   %r9d,%r9d
   45723:	74 4b                	je     45770 <native_read_prepared+0xd0>
   45725:	4c 8b 11             	mov    (%rcx),%r10
   45728:	4c 8b 59 08          	mov    0x8(%rcx),%r11
   4572c:	f3 45 0f bc f9       	tzcnt  %r9d,%r15d
   45731:	49 01 d7             	add    %rdx,%r15
   45734:	49 21 ff             	and    %rdi,%r15
   45737:	49 c1 e7 06          	shl    $0x6,%r15
   4573b:	49 89 f6             	mov    %rsi,%r14
   4573e:	4d 29 fe             	sub    %r15,%r14
   45741:	4d 8b 7e f8          	mov    -0x8(%r14),%r15
   45745:	4d 31 df             	xor    %r11,%r15
   45748:	4d 8b 66 f0          	mov    -0x10(%r14),%r12
   4574c:	4d 31 d4             	xor    %r10,%r12
   4574f:	4d 09 fc             	or     %r15,%r12
   45752:	74 37                	je     4578b <native_read_prepared+0xeb>
   45754:	41 8d 69 ff          	lea    -0x1(%r9),%ebp
   45758:	66 44 21 cd          	and    %r9w,%bp
   4575c:	41 89 e9             	mov    %ebp,%r9d
   4575f:	75 cb                	jne    4572c <native_read_prepared+0x8c>
   45761:	66 66 66 66 66 66 2e 	data16 data16 data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   45768:	0f 1f 84 00 00 00 00

   4576f:	00

   45770:	66 0f 74 d1          	pcmpeqb %xmm1,%xmm2
   45774:	66 44 0f d7 ca       	pmovmskb %xmm2,%r9d
   45779:	45 85 c9             	test   %r9d,%r9d
   4577c:	75 61                	jne    457df <native_read_prepared+0x13f>
   4577e:	4c 01 c2             	add    %r8,%rdx
   45781:	48 83 c2 10          	add    $0x10,%rdx
   45785:	49 83 c0 10          	add    $0x10,%r8
   45789:	eb 80                	jmp    4570b <native_read_prepared+0x6b>
   4578b:	41 8b 6e e0          	mov    -0x20(%r14),%ebp
   4578f:	83 fd ff             	cmp    $0xffffffff,%ebp
   45792:	74 20                	je     457b4 <native_read_prepared+0x114>
   45794:	4d 8b 7e d8          	mov    -0x28(%r14),%r15
   45798:	bf 01 00 00 00       	mov    $0x1,%edi
   4579d:	e8 be e9 01 00       	call   64160 <<std::sys::pal::unix::time::Timespec>::now>
   457a2:	4c 39 f8             	cmp    %r15,%rax
   457a5:	75 08                	jne    457af <native_read_prepared+0x10f>
   457a7:	39 ea                	cmp    %ebp,%edx
   457a9:	72 09                	jb     457b4 <native_read_prepared+0x114>
   457ab:	31 c0                	xor    %eax,%eax
   457ad:	eb 30                	jmp    457df <native_read_prepared+0x13f>
   457af:	4c 39 f8             	cmp    %r15,%rax
   457b2:	7d f7                	jge    457ab <native_read_prepared+0x10b>
   457b4:	49 8b 4e d0          	mov    -0x30(%r14),%rcx
   457b8:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
   457bf:	48 83 f9 10          	cmp    $0x10,%rcx
   457c3:	72 1a                	jb     457df <native_read_prepared+0x13f>
   457c5:	49 8b 56 c8          	mov    -0x38(%r14),%rdx
   457c9:	48 8b 32             	mov    (%rdx),%rsi
   457cc:	48 c1 c6 11          	rol    $0x11,%rsi
   457d0:	48 89 c8             	mov    %rcx,%rax
   457d3:	48 c1 e0 20          	shl    $0x20,%rax
   457d7:	48 33 44 0a f8       	xor    -0x8(%rdx,%rcx,1),%rax
   457dc:	48 31 f0             	xor    %rsi,%rax
   457df:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   457e6:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   457eb:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   457ef:	48 83 f9 12          	cmp    $0x12,%rcx
   457f3:	74 09                	je     457fe <native_read_prepared+0x15e>
   457f5:	5b                   	pop    %rbx
   457f6:	41 5c                	pop    %r12
   457f8:	41 5e                	pop    %r14
   457fa:	41 5f                	pop    %r15
   457fc:	5d                   	pop    %rbp
   457fd:	c3                   	ret
   457fe:	48 89 df             	mov    %rbx,%rdi
   45801:	48 89 c3             	mov    %rax,%rbx
   45804:	e8 07 b8 ff ff       	call   41010 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   45809:	48 89 d8             	mov    %rbx,%rax
   4580c:	eb e7                	jmp    457f5 <native_read_prepared+0x155>
   4580e:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   45815:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   4581a:	49 89 c6             	mov    %rax,%r14
   4581d:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   45821:	48 83 f9 12          	cmp    $0x12,%rcx
   45825:	74 08                	je     4582f <native_read_prepared+0x18f>
   45827:	4c 89 f7             	mov    %r14,%rdi
   4582a:	e8 31 9c 03 00       	call   7f460 <_Unwind_Resume@plt>
   4582f:	48 89 df             	mov    %rbx,%rdi
   45832:	e8 d9 b7 ff ff       	call   41010 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   45837:	eb ee                	jmp    45827 <native_read_prepared+0x187>
   45839:	ff 15 49 df 03 00    	call   *0x3df49(%rip)        # 83788 <_DYNAMIC+0x2a0>

Disassembly of section .init:

Disassembly of section .fini:

Disassembly of section .plt:
