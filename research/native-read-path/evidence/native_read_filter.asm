
/tmp/c78-target/release/native-read:     file format elf64-x86-64


Disassembly of section .text:

0000000000152180 <native_read_filter>:
  152180:	55                   	push   %rbp
  152181:	41 57                	push   %r15
  152183:	41 56                	push   %r14
  152185:	41 54                	push   %r12
  152187:	53                   	push   %rbx
  152188:	49 89 f7             	mov    %rsi,%r15
  15218b:	48 89 fb             	mov    %rdi,%rbx
  15218e:	48 8b 3f             	mov    (%rdi),%rdi
  152191:	48 8b 73 08          	mov    0x8(%rbx),%rsi
  152195:	4c 89 fa             	mov    %r15,%rdx
  152198:	e8 93 d3 fe ff       	call   13f530 <<std::hash::random::RandomState as core::hash::BuildHasher>::hash_one::<&[u8; 16]>>
  15219d:	49 89 c6             	mov    %rax,%r14
  1521a0:	48 89 c7             	mov    %rax,%rdi
  1521a3:	48 c1 ef 20          	shr    $0x20,%rdi
  1521a7:	48 8b 43 18          	mov    0x18(%rbx),%rax
  1521ab:	8d 48 ff             	lea    -0x1(%rax),%ecx
  1521ae:	21 cf                	and    %ecx,%edi
  1521b0:	48 85 c0             	test   %rax,%rax
  1521b3:	0f 84 65 01 00 00    	je     15231e <native_read_filter+0x19e>
  1521b9:	48 8b 43 10          	mov    0x10(%rbx),%rax
  1521bd:	48 c1 e7 07          	shl    $0x7,%rdi
  1521c1:	48 8d 1c 38          	lea    (%rax,%rdi,1),%rbx
  1521c5:	48 8b 04 38          	mov    (%rax,%rdi,1),%rax
  1521c9:	89 c1                	mov    %eax,%ecx
  1521cb:	83 e1 08             	and    $0x8,%ecx
  1521ce:	c1 e9 03             	shr    $0x3,%ecx
  1521d1:	48 83 f8 f0          	cmp    $0xfffffffffffffff0,%rax
  1521d5:	0f 93 c2             	setae  %dl
  1521d8:	08 ca                	or     %cl,%dl
  1521da:	74 0a                	je     1521e6 <native_read_filter+0x66>
  1521dc:	48 89 df             	mov    %rbx,%rdi
  1521df:	e8 fc b3 ff ff       	call   14d5e0 <<parking_lot::raw_rwlock::RawRwLock>::lock_shared_slow>
  1521e4:	eb 0b                	jmp    1521f1 <native_read_filter+0x71>
  1521e6:	48 8d 48 10          	lea    0x10(%rax),%rcx
  1521ea:	f0 48 0f b1 0b       	lock cmpxchg %rcx,(%rbx)
  1521ef:	75 eb                	jne    1521dc <native_read_filter+0x5c>
  1521f1:	4c 89 f0             	mov    %r14,%rax
  1521f4:	48 c1 e8 39          	shr    $0x39,%rax
  1521f8:	48 8b 4b 08          	mov    0x8(%rbx),%rcx
  1521fc:	48 8b 53 10          	mov    0x10(%rbx),%rdx
  152200:	66 0f 6e c0          	movd   %eax,%xmm0
  152204:	66 0f 60 c0          	punpcklbw %xmm0,%xmm0
  152208:	f2 0f 70 c0 00       	pshuflw $0x0,%xmm0,%xmm0
  15220d:	66 0f 70 c0 44       	pshufd $0x44,%xmm0,%xmm0
  152212:	49 8b 37             	mov    (%r15),%rsi
  152215:	49 8b 7f 08          	mov    0x8(%r15),%rdi
  152219:	31 c0                	xor    %eax,%eax
  15221b:	66 0f 76 c9          	pcmpeqd %xmm1,%xmm1
  15221f:	45 31 c0             	xor    %r8d,%r8d
  152222:	4d 89 f1             	mov    %r14,%r9
  152225:	49 21 d1             	and    %rdx,%r9
  152228:	f3 42 0f 6f 14 09    	movdqu (%rcx,%r9,1),%xmm2
  15222e:	66 0f 6f da          	movdqa %xmm2,%xmm3
  152232:	66 0f 74 d8          	pcmpeqb %xmm0,%xmm3
  152236:	66 44 0f d7 d3       	pmovmskb %xmm3,%r10d
  15223b:	45 85 d2             	test   %r10d,%r10d
  15223e:	74 40                	je     152280 <native_read_filter+0x100>
  152240:	f3 45 0f bc da       	tzcnt  %r10d,%r11d
  152245:	4d 01 cb             	add    %r9,%r11
  152248:	49 21 d3             	and    %rdx,%r11
  15224b:	49 c1 e3 06          	shl    $0x6,%r11
  15224f:	49 89 cf             	mov    %rcx,%r15
  152252:	4d 29 df             	sub    %r11,%r15
  152255:	4d 39 77 e8          	cmp    %r14,-0x18(%r15)
  152259:	75 13                	jne    15226e <native_read_filter+0xee>
  15225b:	4d 8b 5f f0          	mov    -0x10(%r15),%r11
  15225f:	49 31 f3             	xor    %rsi,%r11
  152262:	4d 8b 67 f8          	mov    -0x8(%r15),%r12
  152266:	49 31 fc             	xor    %rdi,%r12
  152269:	4d 09 dc             	or     %r11,%r12
  15226c:	74 2d                	je     15229b <native_read_filter+0x11b>
  15226e:	45 8d 5a ff          	lea    -0x1(%r10),%r11d
  152272:	66 45 21 d3          	and    %r10w,%r11w
  152276:	45 89 da             	mov    %r11d,%r10d
  152279:	75 c5                	jne    152240 <native_read_filter+0xc0>
  15227b:	0f 1f 44 00 00       	nopl   0x0(%rax,%rax,1)
  152280:	66 0f 74 d1          	pcmpeqb %xmm1,%xmm2
  152284:	66 44 0f d7 d2       	pmovmskb %xmm2,%r10d
  152289:	45 85 d2             	test   %r10d,%r10d
  15228c:	75 61                	jne    1522ef <native_read_filter+0x16f>
  15228e:	4d 01 c1             	add    %r8,%r9
  152291:	49 83 c1 10          	add    $0x10,%r9
  152295:	49 83 c0 10          	add    $0x10,%r8
  152299:	eb 8a                	jmp    152225 <native_read_filter+0xa5>
  15229b:	41 8b 6f e0          	mov    -0x20(%r15),%ebp
  15229f:	83 fd ff             	cmp    $0xffffffff,%ebp
  1522a2:	74 20                	je     1522c4 <native_read_filter+0x144>
  1522a4:	4d 8b 77 d8          	mov    -0x28(%r15),%r14
  1522a8:	bf 01 00 00 00       	mov    $0x1,%edi
  1522ad:	e8 2e fa 01 00       	call   171ce0 <<std::sys::pal::unix::time::Timespec>::now>
  1522b2:	4c 39 f0             	cmp    %r14,%rax
  1522b5:	75 08                	jne    1522bf <native_read_filter+0x13f>
  1522b7:	39 ea                	cmp    %ebp,%edx
  1522b9:	72 09                	jb     1522c4 <native_read_filter+0x144>
  1522bb:	31 c0                	xor    %eax,%eax
  1522bd:	eb 30                	jmp    1522ef <native_read_filter+0x16f>
  1522bf:	4c 39 f0             	cmp    %r14,%rax
  1522c2:	7d f7                	jge    1522bb <native_read_filter+0x13b>
  1522c4:	49 8b 4f d0          	mov    -0x30(%r15),%rcx
  1522c8:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
  1522cf:	48 83 f9 10          	cmp    $0x10,%rcx
  1522d3:	72 1a                	jb     1522ef <native_read_filter+0x16f>
  1522d5:	49 8b 57 c8          	mov    -0x38(%r15),%rdx
  1522d9:	48 8b 32             	mov    (%rdx),%rsi
  1522dc:	48 c1 c6 11          	rol    $0x11,%rsi
  1522e0:	48 89 c8             	mov    %rcx,%rax
  1522e3:	48 c1 e0 20          	shl    $0x20,%rax
  1522e7:	48 33 44 0a f8       	xor    -0x8(%rdx,%rcx,1),%rax
  1522ec:	48 31 f0             	xor    %rsi,%rax
  1522ef:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
  1522f6:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
  1522fb:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
  1522ff:	48 83 f9 12          	cmp    $0x12,%rcx
  152303:	74 09                	je     15230e <native_read_filter+0x18e>
  152305:	5b                   	pop    %rbx
  152306:	41 5c                	pop    %r12
  152308:	41 5e                	pop    %r14
  15230a:	41 5f                	pop    %r15
  15230c:	5d                   	pop    %rbp
  15230d:	c3                   	ret
  15230e:	48 89 df             	mov    %rbx,%rdi
  152311:	48 89 c3             	mov    %rax,%rbx
  152314:	e8 57 b7 ff ff       	call   14da70 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
  152319:	48 89 d8             	mov    %rbx,%rax
  15231c:	eb e7                	jmp    152305 <native_read_filter+0x185>
  15231e:	48 8d 15 5b 4d 04 00 	lea    0x44d5b(%rip),%rdx        # 197080 <anon.881b879a0ca46f28e872f9f77a2bf0a1.22.llvm.13086270915899015235+0x1048>
  152325:	31 f6                	xor    %esi,%esi
  152327:	ff 15 a3 75 04 00    	call   *0x475a3(%rip)        # 1998d0 <_DYNAMIC+0x208>
  15232d:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
  152334:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
  152339:	49 89 c6             	mov    %rax,%r14
  15233c:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
  152340:	48 83 f9 12          	cmp    $0x12,%rcx
  152344:	74 08                	je     15234e <native_read_filter+0x1ce>
  152346:	4c 89 f7             	mov    %r14,%rdi
  152349:	e8 d2 ed 03 00       	call   191120 <_Unwind_Resume@plt>
  15234e:	48 89 df             	mov    %rbx,%rdi
  152351:	e8 1a b7 ff ff       	call   14da70 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
  152356:	eb ee                	jmp    152346 <native_read_filter+0x1c6>
  152358:	ff 15 6a 76 04 00    	call   *0x4766a(%rip)        # 1999c8 <_DYNAMIC+0x300>

Disassembly of section .init:

Disassembly of section .fini:

Disassembly of section .plt:
