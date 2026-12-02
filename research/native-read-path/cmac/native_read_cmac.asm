
/tmp/nazo-native-read/cmac-target/release/native-read:     file format elf64-x86-64


Disassembly of section .text:

000000000004a060 <native_read_cmac>:
   4a060:	55                   	push   %rbp
   4a061:	41 57                	push   %r15
   4a063:	41 56                	push   %r14
   4a065:	53                   	push   %rbx
   4a066:	50                   	push   %rax
   4a067:	49 89 f7             	mov    %rsi,%r15
   4a06a:	48 89 fb             	mov    %rdi,%rbx
   4a06d:	48 83 c7 20          	add    $0x20,%rdi
   4a071:	e8 ea bb fe ff       	call   35c60 <<native_read::keyed_cmac::CmacBuilder as core::hash::BuildHasher>::hash_one::<&[u8; 16]>>
   4a076:	49 89 c6             	mov    %rax,%r14
   4a079:	48 89 c7             	mov    %rax,%rdi
   4a07c:	48 c1 ef 20          	shr    $0x20,%rdi
   4a080:	48 8b 43 18          	mov    0x18(%rbx),%rax
   4a084:	8d 48 ff             	lea    -0x1(%rax),%ecx
   4a087:	21 cf                	and    %ecx,%edi
   4a089:	48 85 c0             	test   %rax,%rax
   4a08c:	0f 84 5e 01 00 00    	je     4a1f0 <native_read_cmac+0x190>
   4a092:	48 8b 43 10          	mov    0x10(%rbx),%rax
   4a096:	48 c1 e7 07          	shl    $0x7,%rdi
   4a09a:	48 8d 1c 38          	lea    (%rax,%rdi,1),%rbx
   4a09e:	48 8b 04 38          	mov    (%rax,%rdi,1),%rax
   4a0a2:	89 c1                	mov    %eax,%ecx
   4a0a4:	83 e1 08             	and    $0x8,%ecx
   4a0a7:	c1 e9 03             	shr    $0x3,%ecx
   4a0aa:	48 83 f8 f0          	cmp    $0xfffffffffffffff0,%rax
   4a0ae:	0f 93 c2             	setae  %dl
   4a0b1:	08 ca                	or     %cl,%dl
   4a0b3:	74 0a                	je     4a0bf <native_read_cmac+0x5f>
   4a0b5:	48 89 df             	mov    %rbx,%rdi
   4a0b8:	e8 53 a9 ff ff       	call   44a10 <<parking_lot::raw_rwlock::RawRwLock>::lock_shared_slow>
   4a0bd:	eb 0b                	jmp    4a0ca <native_read_cmac+0x6a>
   4a0bf:	48 8d 48 10          	lea    0x10(%rax),%rcx
   4a0c3:	f0 48 0f b1 0b       	lock cmpxchg %rcx,(%rbx)
   4a0c8:	75 eb                	jne    4a0b5 <native_read_cmac+0x55>
   4a0ca:	4c 89 f0             	mov    %r14,%rax
   4a0cd:	48 c1 e8 39          	shr    $0x39,%rax
   4a0d1:	48 8b 4b 08          	mov    0x8(%rbx),%rcx
   4a0d5:	48 8b 53 10          	mov    0x10(%rbx),%rdx
   4a0d9:	66 0f 6e c0          	movd   %eax,%xmm0
   4a0dd:	66 0f 60 c0          	punpcklbw %xmm0,%xmm0
   4a0e1:	f2 0f 70 c0 00       	pshuflw $0x0,%xmm0,%xmm0
   4a0e6:	66 0f 70 c0 44       	pshufd $0x44,%xmm0,%xmm0
   4a0eb:	49 8b 37             	mov    (%r15),%rsi
   4a0ee:	49 8b 7f 08          	mov    0x8(%r15),%rdi
   4a0f2:	31 c0                	xor    %eax,%eax
   4a0f4:	66 0f 76 c9          	pcmpeqd %xmm1,%xmm1
   4a0f8:	45 31 c0             	xor    %r8d,%r8d
   4a0fb:	49 21 d6             	and    %rdx,%r14
   4a0fe:	f3 42 0f 6f 14 31    	movdqu (%rcx,%r14,1),%xmm2
   4a104:	66 0f 6f da          	movdqa %xmm2,%xmm3
   4a108:	66 0f 74 d8          	pcmpeqb %xmm0,%xmm3
   4a10c:	66 44 0f d7 cb       	pmovmskb %xmm3,%r9d
   4a111:	45 85 c9             	test   %r9d,%r9d
   4a114:	74 3a                	je     4a150 <native_read_cmac+0xf0>
   4a116:	f3 45 0f bc d1       	tzcnt  %r9d,%r10d
   4a11b:	4d 01 f2             	add    %r14,%r10
   4a11e:	49 21 d2             	and    %rdx,%r10
   4a121:	49 c1 e2 06          	shl    $0x6,%r10
   4a125:	49 89 cf             	mov    %rcx,%r15
   4a128:	4d 29 d7             	sub    %r10,%r15
   4a12b:	4d 8b 57 f8          	mov    -0x8(%r15),%r10
   4a12f:	49 31 fa             	xor    %rdi,%r10
   4a132:	4d 8b 5f f0          	mov    -0x10(%r15),%r11
   4a136:	49 31 f3             	xor    %rsi,%r11
   4a139:	4d 09 d3             	or     %r10,%r11
   4a13c:	74 2d                	je     4a16b <native_read_cmac+0x10b>
   4a13e:	45 8d 51 ff          	lea    -0x1(%r9),%r10d
   4a142:	66 45 21 ca          	and    %r9w,%r10w
   4a146:	45 89 d1             	mov    %r10d,%r9d
   4a149:	75 cb                	jne    4a116 <native_read_cmac+0xb6>
   4a14b:	0f 1f 44 00 00       	nopl   0x0(%rax,%rax,1)
   4a150:	66 0f 74 d1          	pcmpeqb %xmm1,%xmm2
   4a154:	66 44 0f d7 ca       	pmovmskb %xmm2,%r9d
   4a159:	45 85 c9             	test   %r9d,%r9d
   4a15c:	75 61                	jne    4a1bf <native_read_cmac+0x15f>
   4a15e:	4d 01 c6             	add    %r8,%r14
   4a161:	49 83 c6 10          	add    $0x10,%r14
   4a165:	49 83 c0 10          	add    $0x10,%r8
   4a169:	eb 90                	jmp    4a0fb <native_read_cmac+0x9b>
   4a16b:	41 8b 6f e0          	mov    -0x20(%r15),%ebp
   4a16f:	83 fd ff             	cmp    $0xffffffff,%ebp
   4a172:	74 20                	je     4a194 <native_read_cmac+0x134>
   4a174:	4d 8b 77 d8          	mov    -0x28(%r15),%r14
   4a178:	bf 01 00 00 00       	mov    $0x1,%edi
   4a17d:	e8 ce e9 01 00       	call   68b50 <<std::sys::pal::unix::time::Timespec>::now>
   4a182:	4c 39 f0             	cmp    %r14,%rax
   4a185:	75 08                	jne    4a18f <native_read_cmac+0x12f>
   4a187:	39 ea                	cmp    %ebp,%edx
   4a189:	72 09                	jb     4a194 <native_read_cmac+0x134>
   4a18b:	31 c0                	xor    %eax,%eax
   4a18d:	eb 30                	jmp    4a1bf <native_read_cmac+0x15f>
   4a18f:	4c 39 f0             	cmp    %r14,%rax
   4a192:	7d f7                	jge    4a18b <native_read_cmac+0x12b>
   4a194:	49 8b 4f d0          	mov    -0x30(%r15),%rcx
   4a198:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
   4a19f:	48 83 f9 10          	cmp    $0x10,%rcx
   4a1a3:	72 1a                	jb     4a1bf <native_read_cmac+0x15f>
   4a1a5:	49 8b 57 c8          	mov    -0x38(%r15),%rdx
   4a1a9:	48 8b 32             	mov    (%rdx),%rsi
   4a1ac:	48 c1 c6 11          	rol    $0x11,%rsi
   4a1b0:	48 89 c8             	mov    %rcx,%rax
   4a1b3:	48 c1 e0 20          	shl    $0x20,%rax
   4a1b7:	48 33 44 0a f8       	xor    -0x8(%rdx,%rcx,1),%rax
   4a1bc:	48 31 f0             	xor    %rsi,%rax
   4a1bf:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   4a1c6:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   4a1cb:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   4a1cf:	48 83 f9 12          	cmp    $0x12,%rcx
   4a1d3:	74 0b                	je     4a1e0 <native_read_cmac+0x180>
   4a1d5:	48 83 c4 08          	add    $0x8,%rsp
   4a1d9:	5b                   	pop    %rbx
   4a1da:	41 5e                	pop    %r14
   4a1dc:	41 5f                	pop    %r15
   4a1de:	5d                   	pop    %rbp
   4a1df:	c3                   	ret
   4a1e0:	48 89 df             	mov    %rbx,%rdi
   4a1e3:	48 89 c3             	mov    %rax,%rbx
   4a1e6:	e8 b5 ac ff ff       	call   44ea0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   4a1eb:	48 89 d8             	mov    %rbx,%rax
   4a1ee:	eb e5                	jmp    4a1d5 <native_read_cmac+0x175>
   4a1f0:	48 8d 15 79 ba 03 00 	lea    0x3ba79(%rip),%rdx        # 85c70 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x530>
   4a1f7:	31 f6                	xor    %esi,%esi
   4a1f9:	ff 15 29 e1 03 00    	call   *0x3e129(%rip)        # 88328 <_DYNAMIC+0x240>
   4a1ff:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   4a206:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   4a20b:	49 89 c6             	mov    %rax,%r14
   4a20e:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   4a212:	48 83 f9 12          	cmp    $0x12,%rcx
   4a216:	74 08                	je     4a220 <native_read_cmac+0x1c0>
   4a218:	4c 89 f7             	mov    %r14,%rdi
   4a21b:	e8 f0 9c 03 00       	call   83f10 <_Unwind_Resume@plt>
   4a220:	48 89 df             	mov    %rbx,%rdi
   4a223:	e8 78 ac ff ff       	call   44ea0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   4a228:	eb ee                	jmp    4a218 <native_read_cmac+0x1b8>
   4a22a:	ff 15 90 e1 03 00    	call   *0x3e190(%rip)        # 883c0 <_DYNAMIC+0x2d8>

Disassembly of section .init:

Disassembly of section .fini:

Disassembly of section .plt:
