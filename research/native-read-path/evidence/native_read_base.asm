
/tmp/c78-target/release/native-read:     file format elf64-x86-64


Disassembly of section .text:

0000000000151fa0 <native_read_base>:
  151fa0:	55                   	push   %rbp
  151fa1:	41 57                	push   %r15
  151fa3:	41 56                	push   %r14
  151fa5:	53                   	push   %rbx
  151fa6:	50                   	push   %rax
  151fa7:	49 89 f7             	mov    %rsi,%r15
  151faa:	48 89 fb             	mov    %rdi,%rbx
  151fad:	48 8b 3f             	mov    (%rdi),%rdi
  151fb0:	48 8b 73 08          	mov    0x8(%rbx),%rsi
  151fb4:	4c 89 fa             	mov    %r15,%rdx
  151fb7:	e8 74 d5 fe ff       	call   13f530 <<std::hash::random::RandomState as core::hash::BuildHasher>::hash_one::<&[u8; 16]>>
  151fbc:	49 89 c6             	mov    %rax,%r14
  151fbf:	48 89 c7             	mov    %rax,%rdi
  151fc2:	48 c1 ef 20          	shr    $0x20,%rdi
  151fc6:	48 8b 43 18          	mov    0x18(%rbx),%rax
  151fca:	8d 48 ff             	lea    -0x1(%rax),%ecx
  151fcd:	21 cf                	and    %ecx,%edi
  151fcf:	48 85 c0             	test   %rax,%rax
  151fd2:	0f 84 68 01 00 00    	je     152140 <native_read_base+0x1a0>
  151fd8:	48 8b 43 10          	mov    0x10(%rbx),%rax
  151fdc:	48 c1 e7 07          	shl    $0x7,%rdi
  151fe0:	48 8d 1c 38          	lea    (%rax,%rdi,1),%rbx
  151fe4:	48 8b 04 38          	mov    (%rax,%rdi,1),%rax
  151fe8:	89 c1                	mov    %eax,%ecx
  151fea:	83 e1 08             	and    $0x8,%ecx
  151fed:	c1 e9 03             	shr    $0x3,%ecx
  151ff0:	48 83 f8 f0          	cmp    $0xfffffffffffffff0,%rax
  151ff4:	0f 93 c2             	setae  %dl
  151ff7:	08 ca                	or     %cl,%dl
  151ff9:	74 0a                	je     152005 <native_read_base+0x65>
  151ffb:	48 89 df             	mov    %rbx,%rdi
  151ffe:	e8 dd b5 ff ff       	call   14d5e0 <<parking_lot::raw_rwlock::RawRwLock>::lock_shared_slow>
  152003:	eb 0b                	jmp    152010 <native_read_base+0x70>
  152005:	48 8d 48 10          	lea    0x10(%rax),%rcx
  152009:	f0 48 0f b1 0b       	lock cmpxchg %rcx,(%rbx)
  15200e:	75 eb                	jne    151ffb <native_read_base+0x5b>
  152010:	4c 89 f0             	mov    %r14,%rax
  152013:	48 c1 e8 39          	shr    $0x39,%rax
  152017:	48 8b 4b 08          	mov    0x8(%rbx),%rcx
  15201b:	48 8b 53 10          	mov    0x10(%rbx),%rdx
  15201f:	66 0f 6e c0          	movd   %eax,%xmm0
  152023:	66 0f 60 c0          	punpcklbw %xmm0,%xmm0
  152027:	f2 0f 70 c0 00       	pshuflw $0x0,%xmm0,%xmm0
  15202c:	66 0f 70 c0 44       	pshufd $0x44,%xmm0,%xmm0
  152031:	49 8b 37             	mov    (%r15),%rsi
  152034:	49 8b 7f 08          	mov    0x8(%r15),%rdi
  152038:	31 c0                	xor    %eax,%eax
  15203a:	66 0f 76 c9          	pcmpeqd %xmm1,%xmm1
  15203e:	45 31 c0             	xor    %r8d,%r8d
  152041:	49 21 d6             	and    %rdx,%r14
  152044:	f3 42 0f 6f 14 31    	movdqu (%rcx,%r14,1),%xmm2
  15204a:	66 0f 6f da          	movdqa %xmm2,%xmm3
  15204e:	66 0f 74 d8          	pcmpeqb %xmm0,%xmm3
  152052:	66 44 0f d7 cb       	pmovmskb %xmm3,%r9d
  152057:	45 85 c9             	test   %r9d,%r9d
  15205a:	74 44                	je     1520a0 <native_read_base+0x100>
  15205c:	f3 45 0f bc d1       	tzcnt  %r9d,%r10d
  152061:	4d 01 f2             	add    %r14,%r10
  152064:	49 21 d2             	and    %rdx,%r10
  152067:	49 c1 e2 06          	shl    $0x6,%r10
  15206b:	49 89 cf             	mov    %rcx,%r15
  15206e:	4d 29 d7             	sub    %r10,%r15
  152071:	4d 8b 57 f8          	mov    -0x8(%r15),%r10
  152075:	49 31 fa             	xor    %rdi,%r10
  152078:	4d 8b 5f f0          	mov    -0x10(%r15),%r11
  15207c:	49 31 f3             	xor    %rsi,%r11
  15207f:	4d 09 d3             	or     %r10,%r11
  152082:	74 37                	je     1520bb <native_read_base+0x11b>
  152084:	45 8d 51 ff          	lea    -0x1(%r9),%r10d
  152088:	66 45 21 ca          	and    %r9w,%r10w
  15208c:	45 89 d1             	mov    %r10d,%r9d
  15208f:	75 cb                	jne    15205c <native_read_base+0xbc>
  152091:	66 66 66 66 66 66 2e 	data16 data16 data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
  152098:	0f 1f 84 00 00 00 00

  15209f:	00

  1520a0:	66 0f 74 d1          	pcmpeqb %xmm1,%xmm2
  1520a4:	66 44 0f d7 ca       	pmovmskb %xmm2,%r9d
  1520a9:	45 85 c9             	test   %r9d,%r9d
  1520ac:	75 61                	jne    15210f <native_read_base+0x16f>
  1520ae:	4d 01 c6             	add    %r8,%r14
  1520b1:	49 83 c6 10          	add    $0x10,%r14
  1520b5:	49 83 c0 10          	add    $0x10,%r8
  1520b9:	eb 86                	jmp    152041 <native_read_base+0xa1>
  1520bb:	41 8b 6f e0          	mov    -0x20(%r15),%ebp
  1520bf:	83 fd ff             	cmp    $0xffffffff,%ebp
  1520c2:	74 20                	je     1520e4 <native_read_base+0x144>
  1520c4:	4d 8b 77 d8          	mov    -0x28(%r15),%r14
  1520c8:	bf 01 00 00 00       	mov    $0x1,%edi
  1520cd:	e8 0e fc 01 00       	call   171ce0 <<std::sys::pal::unix::time::Timespec>::now>
  1520d2:	4c 39 f0             	cmp    %r14,%rax
  1520d5:	75 08                	jne    1520df <native_read_base+0x13f>
  1520d7:	39 ea                	cmp    %ebp,%edx
  1520d9:	72 09                	jb     1520e4 <native_read_base+0x144>
  1520db:	31 c0                	xor    %eax,%eax
  1520dd:	eb 30                	jmp    15210f <native_read_base+0x16f>
  1520df:	4c 39 f0             	cmp    %r14,%rax
  1520e2:	7d f7                	jge    1520db <native_read_base+0x13b>
  1520e4:	49 8b 4f d0          	mov    -0x30(%r15),%rcx
  1520e8:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
  1520ef:	48 83 f9 10          	cmp    $0x10,%rcx
  1520f3:	72 1a                	jb     15210f <native_read_base+0x16f>
  1520f5:	49 8b 57 c8          	mov    -0x38(%r15),%rdx
  1520f9:	48 8b 32             	mov    (%rdx),%rsi
  1520fc:	48 c1 c6 11          	rol    $0x11,%rsi
  152100:	48 89 c8             	mov    %rcx,%rax
  152103:	48 c1 e0 20          	shl    $0x20,%rax
  152107:	48 33 44 0a f8       	xor    -0x8(%rdx,%rcx,1),%rax
  15210c:	48 31 f0             	xor    %rsi,%rax
  15210f:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
  152116:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
  15211b:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
  15211f:	48 83 f9 12          	cmp    $0x12,%rcx
  152123:	74 0b                	je     152130 <native_read_base+0x190>
  152125:	48 83 c4 08          	add    $0x8,%rsp
  152129:	5b                   	pop    %rbx
  15212a:	41 5e                	pop    %r14
  15212c:	41 5f                	pop    %r15
  15212e:	5d                   	pop    %rbp
  15212f:	c3                   	ret
  152130:	48 89 df             	mov    %rbx,%rdi
  152133:	48 89 c3             	mov    %rax,%rbx
  152136:	e8 35 b9 ff ff       	call   14da70 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
  15213b:	48 89 d8             	mov    %rbx,%rax
  15213e:	eb e5                	jmp    152125 <native_read_base+0x185>
  152140:	48 8d 15 39 4f 04 00 	lea    0x44f39(%rip),%rdx        # 197080 <anon.881b879a0ca46f28e872f9f77a2bf0a1.22.llvm.13086270915899015235+0x1048>
  152147:	31 f6                	xor    %esi,%esi
  152149:	ff 15 81 77 04 00    	call   *0x47781(%rip)        # 1998d0 <_DYNAMIC+0x208>
  15214f:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
  152156:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
  15215b:	49 89 c6             	mov    %rax,%r14
  15215e:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
  152162:	48 83 f9 12          	cmp    $0x12,%rcx
  152166:	74 08                	je     152170 <native_read_base+0x1d0>
  152168:	4c 89 f7             	mov    %r14,%rdi
  15216b:	e8 b0 ef 03 00       	call   191120 <_Unwind_Resume@plt>
  152170:	48 89 df             	mov    %rbx,%rdi
  152173:	e8 f8 b8 ff ff       	call   14da70 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
  152178:	eb ee                	jmp    152168 <native_read_base+0x1c8>
  15217a:	ff 15 48 78 04 00    	call   *0x47848(%rip)        # 1999c8 <_DYNAMIC+0x300>

Disassembly of section .init:

Disassembly of section .fini:

Disassembly of section .plt:
