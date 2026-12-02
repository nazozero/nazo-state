
/tmp/nazo-native-read/cmac-target/release/native-read:     file format elf64-x86-64


Disassembly of section .text:

0000000000050170 <native_read_base>:
   50170:	55                   	push   %rbp
   50171:	41 57                	push   %r15
   50173:	41 56                	push   %r14
   50175:	53                   	push   %rbx
   50176:	50                   	push   %rax
   50177:	49 89 f7             	mov    %rsi,%r15
   5017a:	48 89 fb             	mov    %rdi,%rbx
   5017d:	48 8b 3f             	mov    (%rdi),%rdi
   50180:	48 8b 73 08          	mov    0x8(%rbx),%rsi
   50184:	4c 89 fa             	mov    %r15,%rdx
   50187:	e8 04 77 fe ff       	call   37890 <<std::hash::random::RandomState as core::hash::BuildHasher>::hash_one::<&[u8; 16]>>
   5018c:	49 89 c6             	mov    %rax,%r14
   5018f:	48 89 c7             	mov    %rax,%rdi
   50192:	48 c1 ef 20          	shr    $0x20,%rdi
   50196:	48 8b 43 18          	mov    0x18(%rbx),%rax
   5019a:	8d 48 ff             	lea    -0x1(%rax),%ecx
   5019d:	21 cf                	and    %ecx,%edi
   5019f:	48 85 c0             	test   %rax,%rax
   501a2:	0f 84 68 01 00 00    	je     50310 <native_read_base+0x1a0>
   501a8:	48 8b 43 10          	mov    0x10(%rbx),%rax
   501ac:	48 c1 e7 07          	shl    $0x7,%rdi
   501b0:	48 8d 1c 38          	lea    (%rax,%rdi,1),%rbx
   501b4:	48 8b 04 38          	mov    (%rax,%rdi,1),%rax
   501b8:	89 c1                	mov    %eax,%ecx
   501ba:	83 e1 08             	and    $0x8,%ecx
   501bd:	c1 e9 03             	shr    $0x3,%ecx
   501c0:	48 83 f8 f0          	cmp    $0xfffffffffffffff0,%rax
   501c4:	0f 93 c2             	setae  %dl
   501c7:	08 ca                	or     %cl,%dl
   501c9:	74 0a                	je     501d5 <native_read_base+0x65>
   501cb:	48 89 df             	mov    %rbx,%rdi
   501ce:	e8 2d 96 ff ff       	call   49800 <<parking_lot::raw_rwlock::RawRwLock>::lock_shared_slow>
   501d3:	eb 0b                	jmp    501e0 <native_read_base+0x70>
   501d5:	48 8d 48 10          	lea    0x10(%rax),%rcx
   501d9:	f0 48 0f b1 0b       	lock cmpxchg %rcx,(%rbx)
   501de:	75 eb                	jne    501cb <native_read_base+0x5b>
   501e0:	4c 89 f0             	mov    %r14,%rax
   501e3:	48 c1 e8 39          	shr    $0x39,%rax
   501e7:	48 8b 4b 08          	mov    0x8(%rbx),%rcx
   501eb:	48 8b 53 10          	mov    0x10(%rbx),%rdx
   501ef:	66 0f 6e c0          	movd   %eax,%xmm0
   501f3:	66 0f 60 c0          	punpcklbw %xmm0,%xmm0
   501f7:	f2 0f 70 c0 00       	pshuflw $0x0,%xmm0,%xmm0
   501fc:	66 0f 70 c0 44       	pshufd $0x44,%xmm0,%xmm0
   50201:	49 8b 37             	mov    (%r15),%rsi
   50204:	49 8b 7f 08          	mov    0x8(%r15),%rdi
   50208:	31 c0                	xor    %eax,%eax
   5020a:	66 0f 76 c9          	pcmpeqd %xmm1,%xmm1
   5020e:	45 31 c0             	xor    %r8d,%r8d
   50211:	49 21 d6             	and    %rdx,%r14
   50214:	f3 42 0f 6f 14 31    	movdqu (%rcx,%r14,1),%xmm2
   5021a:	66 0f 6f da          	movdqa %xmm2,%xmm3
   5021e:	66 0f 74 d8          	pcmpeqb %xmm0,%xmm3
   50222:	66 44 0f d7 cb       	pmovmskb %xmm3,%r9d
   50227:	45 85 c9             	test   %r9d,%r9d
   5022a:	74 44                	je     50270 <native_read_base+0x100>
   5022c:	f3 45 0f bc d1       	tzcnt  %r9d,%r10d
   50231:	4d 01 f2             	add    %r14,%r10
   50234:	49 21 d2             	and    %rdx,%r10
   50237:	49 c1 e2 06          	shl    $0x6,%r10
   5023b:	49 89 cf             	mov    %rcx,%r15
   5023e:	4d 29 d7             	sub    %r10,%r15
   50241:	4d 8b 57 f8          	mov    -0x8(%r15),%r10
   50245:	49 31 fa             	xor    %rdi,%r10
   50248:	4d 8b 5f f0          	mov    -0x10(%r15),%r11
   5024c:	49 31 f3             	xor    %rsi,%r11
   5024f:	4d 09 d3             	or     %r10,%r11
   50252:	74 37                	je     5028b <native_read_base+0x11b>
   50254:	45 8d 51 ff          	lea    -0x1(%r9),%r10d
   50258:	66 45 21 ca          	and    %r9w,%r10w
   5025c:	45 89 d1             	mov    %r10d,%r9d
   5025f:	75 cb                	jne    5022c <native_read_base+0xbc>
   50261:	66 66 66 66 66 66 2e 	data16 data16 data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   50268:	0f 1f 84 00 00 00 00
   5026f:	00
   50270:	66 0f 74 d1          	pcmpeqb %xmm1,%xmm2
   50274:	66 44 0f d7 ca       	pmovmskb %xmm2,%r9d
   50279:	45 85 c9             	test   %r9d,%r9d
   5027c:	75 61                	jne    502df <native_read_base+0x16f>
   5027e:	4d 01 c6             	add    %r8,%r14
   50281:	49 83 c6 10          	add    $0x10,%r14
   50285:	49 83 c0 10          	add    $0x10,%r8
   50289:	eb 86                	jmp    50211 <native_read_base+0xa1>
   5028b:	41 8b 6f e0          	mov    -0x20(%r15),%ebp
   5028f:	83 fd ff             	cmp    $0xffffffff,%ebp
   50292:	74 20                	je     502b4 <native_read_base+0x144>
   50294:	4d 8b 77 d8          	mov    -0x28(%r15),%r14
   50298:	bf 01 00 00 00       	mov    $0x1,%edi
   5029d:	e8 8e ee 01 00       	call   6f130 <<std::sys::pal::unix::time::Timespec>::now>
   502a2:	4c 39 f0             	cmp    %r14,%rax
   502a5:	75 08                	jne    502af <native_read_base+0x13f>
   502a7:	39 ea                	cmp    %ebp,%edx
   502a9:	72 09                	jb     502b4 <native_read_base+0x144>
   502ab:	31 c0                	xor    %eax,%eax
   502ad:	eb 30                	jmp    502df <native_read_base+0x16f>
   502af:	4c 39 f0             	cmp    %r14,%rax
   502b2:	7d f7                	jge    502ab <native_read_base+0x13b>
   502b4:	49 8b 4f d0          	mov    -0x30(%r15),%rcx
   502b8:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
   502bf:	48 83 f9 10          	cmp    $0x10,%rcx
   502c3:	72 1a                	jb     502df <native_read_base+0x16f>
   502c5:	49 8b 57 c8          	mov    -0x38(%r15),%rdx
   502c9:	48 8b 32             	mov    (%rdx),%rsi
   502cc:	48 c1 c6 11          	rol    $0x11,%rsi
   502d0:	48 89 c8             	mov    %rcx,%rax
   502d3:	48 c1 e0 20          	shl    $0x20,%rax
   502d7:	48 33 44 0a f8       	xor    -0x8(%rdx,%rcx,1),%rax
   502dc:	48 31 f0             	xor    %rsi,%rax
   502df:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   502e6:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   502eb:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   502ef:	48 83 f9 12          	cmp    $0x12,%rcx
   502f3:	74 0b                	je     50300 <native_read_base+0x190>
   502f5:	48 83 c4 08          	add    $0x8,%rsp
   502f9:	5b                   	pop    %rbx
   502fa:	41 5e                	pop    %r14
   502fc:	41 5f                	pop    %r15
   502fe:	5d                   	pop    %rbp
   502ff:	c3                   	ret
   50300:	48 89 df             	mov    %rbx,%rdi
   50303:	48 89 c3             	mov    %rax,%rbx
   50306:	e8 85 99 ff ff       	call   49c90 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   5030b:	48 89 d8             	mov    %rbx,%rax
   5030e:	eb e5                	jmp    502f5 <native_read_base+0x185>
   50310:	48 8d 15 59 bf 03 00 	lea    0x3bf59(%rip),%rdx        # 8c270 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x530>
   50317:	31 f6                	xor    %esi,%esi
   50319:	ff 15 81 e8 03 00    	call   *0x3e881(%rip)        # 8eba0 <_DYNAMIC+0x240>
   5031f:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   50326:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   5032b:	49 89 c6             	mov    %rax,%r14
   5032e:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   50332:	48 83 f9 12          	cmp    $0x12,%rcx
   50336:	74 08                	je     50340 <native_read_base+0x1d0>
   50338:	4c 89 f7             	mov    %r14,%rdi
   5033b:	e8 b0 a1 03 00       	call   8a4f0 <_Unwind_Resume@plt>
   50340:	48 89 df             	mov    %rbx,%rdi
   50343:	e8 48 99 ff ff       	call   49c90 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   50348:	eb ee                	jmp    50338 <native_read_base+0x1c8>
   5034a:	ff 15 e8 e8 03 00    	call   *0x3e8e8(%rip)        # 8ec38 <_DYNAMIC+0x2d8>

Disassembly of section .init:

Disassembly of section .fini:

Disassembly of section .plt:
