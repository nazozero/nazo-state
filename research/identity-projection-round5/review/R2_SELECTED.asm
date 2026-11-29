# Actual measured R2 ELF, source eebc84266b024631b0f0bb3d098c53e8f38a846f
# SHA-256 8d359e6494ad14e46be5233841f86466422c8dc496eead7ab0bae6f62ffed5ed
# Static disassembly excerpts. These are not retired instruction/cache counts.

# timed hit, free-family read kernel
# [0x4a183, 0x4a240)
   4a183:	mov    %rdi,%rdx
   4a186:	shr    $0x1f,%rdx
   4a18a:	xor    %rdi,%rdx
   4a18d:	mov    %rdx,%r8
   4a190:	and    0x40(%rsp),%r8
   4a195:	shl    $0x8,%r8
   4a199:	lea    (%r15,%r8,1),%rsi
   4a19d:	shrx   %r13,%rdx,%rdi
   4a1a2:	or     $0x8000,%edi
   4a1a8:	vpbroadcastw %edi,%ymm0
   4a1ae:	vpcmpeqw 0x20(%r15,%r8,1),%xmm0,%xmm1
   4a1b5:	vpmovmskb %xmm1,%edi
   4a1b9:	vpcmpeqw (%r15,%r8,1),%ymm0,%ymm0
   4a1bf:	vpmovmskb %ymm0,%r8d
   4a1c3:	shl    $0x20,%rdi
   4a1c7:	or     %r8,%rdi
   4a1ca:	je     4a230 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x870>
   4a1cc:	lea    0x40(%rsi),%r9
   4a1d0:	jmp    4a1f0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x830>
   4a1d2:	data16 data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   4a1e0:	and    $0x3e,%r10b
   4a1e4:	shlx   %r10,%rbx,%r8
   4a1e9:	andn   %rdi,%r8,%rdi
   4a1ee:	je     4a230 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x870>
   4a1f0:	tzcnt  %rdi,%r10
   4a1f5:	lea    0x0(,%r10,4),%r8d
   4a1fd:	mov    %r8d,%r11d
   4a200:	and    $0xffffffc0,%r11d
   4a204:	add    %r9,%r11
   4a207:	and    $0x38,%r8d
   4a20b:	mov    (%r8,%r11,1),%r8
   4a20f:	test   %r8,%r8
   4a212:	je     4a323 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x963>
   4a218:	cmp    %rdx,0x20(%r8)
   4a21c:	jne    4a1e0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x820>
   4a21e:	cmp    %rax,0x28(%r8)
   4a222:	jne    4a1e0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x820>
   4a224:	jmp    4a0b0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x6f0>
   4a229:	nopl   0x0(%rax)
   4a230:	mov    0x30(%rsi),%r8
   4a234:	test   %r8,%r8
   4a237:	jne    4a24d <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x88d>
   4a239:	jmp    4b423 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1a63>
   4a23e:	xchg   %ax,%ax

# timed miss, free-family read kernel
# [0x4a925, 0x4a9f7)
   4a925:	shrx   %r14,%rdx,%rdi
   4a92a:	or     $0x8000,%edi
   4a930:	vpbroadcastw %edi,%ymm0
   4a936:	vpcmpeqw 0x20(%r15,%r8,1),%xmm0,%xmm1
   4a93d:	vpmovmskb %xmm1,%edi
   4a941:	vpcmpeqw (%r15,%r8,1),%ymm0,%ymm0
   4a947:	vpmovmskb %ymm0,%r8d
   4a94b:	shl    $0x20,%rdi
   4a94f:	or     %r8,%rdi
   4a952:	je     4a9b0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xff0>
   4a954:	lea    0x40(%rsi),%r9
   4a958:	jmp    4a970 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xfb0>
   4a95a:	nopw   0x0(%rax,%rax,1)
   4a960:	and    $0x3e,%r10b
   4a964:	shlx   %r10,%r12,%r8
   4a969:	andn   %rdi,%r8,%rdi
   4a96e:	je     4a9b0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xff0>
   4a970:	tzcnt  %rdi,%r10
   4a975:	lea    0x0(,%r10,4),%r8d
   4a97d:	mov    %r8d,%r11d
   4a980:	and    $0xffffffc0,%r11d
   4a984:	add    %r9,%r11
   4a987:	and    $0x38,%r8d
   4a98b:	mov    (%r8,%r11,1),%r8
   4a98f:	test   %r8,%r8
   4a992:	je     4aacc <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x110c>
   4a998:	cmp    %rdx,0x20(%r8)
   4a99c:	jne    4a960 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xfa0>
   4a99e:	cmp    %rax,0x28(%r8)
   4a9a2:	jne    4a960 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xfa0>
   4a9a4:	jmp    4a9d9 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1019>
   4a9a6:	cs nopw 0x0(%rax,%rax,1)
   4a9b0:	mov    0x30(%rsi),%r8
   4a9b4:	test   %r8,%r8
   4a9b7:	jne    4a9cd <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x100d>
   4a9b9:	jmp    4a850 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xe90>
   4a9be:	xchg   %ax,%ax
   4a9c0:	mov    0x30(%r8),%r8
   4a9c4:	test   %r8,%r8
   4a9c7:	je     4a850 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xe90>
   4a9cd:	cmp    %rdx,0x20(%r8)
   4a9d1:	jne    4a9c0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1000>
   4a9d3:	cmp    %rax,0x28(%r8)
   4a9d7:	jne    4a9c0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1000>
   4a9d9:	mov    0x10(%r8),%rax
   4a9dd:	mov    %rax,%rdx
   4a9e0:	shl    $0x4,%rdx
   4a9e4:	add    %rax,%rdx
   4a9e7:	add    0x18(%r8),%rdx
   4a9eb:	movzbl (%r8),%eax
   4a9ef:	add    %rdx,%rax
   4a9f2:	jmp    4a852 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xe92>

# dependent native value and next-query chain
# [0x4aff0, 0x4b15e)
   4aff0:	inc    %r14
   4aff3:	mov    0x10(%r8),%rcx
   4aff7:	mov    0x18(%r8),%r13
   4affb:	mov    %rcx,%rdx
   4affe:	shl    $0x4,%rdx
   4b002:	add    %rcx,%rdx
   4b005:	movzbl (%r8),%ecx
   4b009:	add    %r13,%rax
   4b00c:	add    %rcx,%rax
   4b00f:	add    %rdx,%rax
   4b012:	mov    %r13,0x198(%rsp)
   4b01a:	cmp    %r12,%r14
   4b01d:	je     4b160 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x17a0>
   4b023:	cmp    0xa8(%rsp),%r13
   4b02b:	jae    4b858 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1e98>
   4b031:	mov    0x118(%rsp),%rcx
   4b039:	lea    (%rcx,%r13,8),%rcx
   4b03d:	mov    %rcx,0x70(%rsp)
   4b042:	lea    0x70(%rsp),%rcx
   4b047:	mov    0x70(%rsp),%rcx
   4b04c:	mov    (%rcx),%rcx
   4b04f:	mov    %rcx,%rdx
   4b052:	xor    %rbp,%rdx
   4b055:	mov    %rdx,%rsi
   4b058:	shr    $0x1e,%rsi
   4b05c:	xor    %rdx,%rsi
   4b05f:	movabs $0xbf58476d1ce4e5b9,%rdx
   4b069:	imul   %rdx,%rsi
   4b06d:	mov    %rsi,%rdi
   4b070:	shr    $0x1b,%rdi
   4b074:	xor    %rsi,%rdi
   4b077:	movabs $0x94d049bb133111eb,%rdx
   4b081:	imul   %rdx,%rdi
   4b085:	mov    %rdi,%rdx
   4b088:	shr    $0x1f,%rdx
   4b08c:	xor    %rdi,%rdx
   4b08f:	mov    %rdx,%r8
   4b092:	and    0x58(%rsp),%r8
   4b097:	shl    $0x8,%r8
   4b09b:	lea    (%r15,%r8,1),%rsi
   4b09f:	mov    0x110(%rsp),%rdi
   4b0a7:	shrx   %rdi,%rdx,%rdi
   4b0ac:	or     $0x8000,%edi
   4b0b2:	vpbroadcastw %edi,%ymm0
   4b0b8:	vpcmpeqw 0x20(%r15,%r8,1),%xmm0,%xmm1
   4b0bf:	vpmovmskb %xmm1,%edi
   4b0c3:	vpcmpeqw (%r15,%r8,1),%ymm0,%ymm0
   4b0c9:	vpmovmskb %ymm0,%r8d
   4b0cd:	shl    $0x20,%rdi
   4b0d1:	or     %r8,%rdi
   4b0d4:	je     4b130 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1770>
   4b0d6:	lea    0x40(%rsi),%r9
   4b0da:	jmp    4b0f0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1730>
   4b0dc:	nopl   0x0(%rax)
   4b0e0:	and    $0x3e,%r10b
   4b0e4:	shlx   %r10,%rbx,%r8
   4b0e9:	andn   %rdi,%r8,%rdi
   4b0ee:	je     4b130 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1770>
   4b0f0:	tzcnt  %rdi,%r10
   4b0f5:	lea    0x0(,%r10,4),%r8d
   4b0fd:	mov    %r8d,%r11d
   4b100:	and    $0xffffffc0,%r11d
   4b104:	add    %r9,%r11
   4b107:	and    $0x38,%r8d
   4b10b:	mov    (%r8,%r11,1),%r8
   4b10f:	test   %r8,%r8
   4b112:	je     4b21b <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x185b>
   4b118:	cmp    %rdx,0x20(%r8)
   4b11c:	jne    4b0e0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1720>
   4b11e:	cmp    %rcx,0x28(%r8)
   4b122:	jne    4b0e0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1720>
   4b124:	jmp    4aff0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1630>
   4b129:	nopl   0x0(%rax)
   4b130:	mov    0x30(%rsi),%r8
   4b134:	test   %r8,%r8
   4b137:	jne    4b14d <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x178d>
   4b139:	jmp    4b467 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1aa7>
   4b13e:	xchg   %ax,%ax
   4b140:	mov    0x30(%r8),%r8
   4b144:	test   %r8,%r8
   4b147:	je     4b467 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1aa7>
   4b14d:	cmp    %rdx,0x20(%r8)
   4b151:	jne    4b140 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1780>
   4b153:	cmp    %rcx,0x28(%r8)
   4b157:	jne    4b140 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1780>
   4b159:	jmp    4aff0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1630>

# Swiss timed miss vector group and native candidate
# [0x452b1, 0x45361)
   452b1:	data16 data16 data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   452c0:	and    %r11,%rdi
   452c3:	vmovdqu 0x0(%rbp,%rdi,1),%xmm1
   452c9:	vpcmpeqb %xmm0,%xmm1,%k0
   452cf:	kortestw %k0,%k0
   452d3:	je     45320 <bench::reads::<u64, bench::Swiss<u64>>+0xc90>
   452d5:	kmovd  %k0,%r8d
   452d9:	tzcnt  %r8d,%r9d
   452de:	add    %rdi,%r9
   452e1:	and    %r11,%r9
   452e4:	shl    $0x3,%r9
   452e8:	mov    %rbp,%r10
   452eb:	sub    %r9,%r10
   452ee:	mov    -0x8(%r10),%r9
   452f2:	cmp    %rdx,0x20(%r9)
   452f6:	jne    452fe <bench::reads::<u64, bench::Swiss<u64>>+0xc6e>
   452f8:	cmp    %rax,0x28(%r9)
   452fc:	je     45340 <bench::reads::<u64, bench::Swiss<u64>>+0xcb0>
   452fe:	lea    -0x1(%r8),%r9d
   45302:	and    %r8w,%r9w
   45306:	mov    %r9d,%r8d
   45309:	mov    0xf8(%rsp),%r9
   45311:	jne    452d9 <bench::reads::<u64, bench::Swiss<u64>>+0xc49>
   45313:	data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   45320:	vpcmpeqd %xmm2,%xmm2,%xmm2
   45324:	vpcmpeqb %xmm2,%xmm1,%k0
   4532a:	kortestw %k0,%k0
   4532e:	jne    45430 <bench::reads::<u64, bench::Swiss<u64>>+0xda0>
   45334:	lea    0x10(%rdi,%rsi,1),%rdi
   45339:	add    $0x10,%rsi
   4533d:	jmp    452c0 <bench::reads::<u64, bench::Swiss<u64>>+0xc30>
   4533f:	nop
   45340:	mov    0x10(%r9),%rax
   45344:	mov    %rax,%rdx
   45347:	shl    $0x4,%rdx
   4534b:	add    %rax,%rdx
   4534e:	add    0x18(%r9),%rdx
   45352:	movzbl (%r9),%eax
   45356:	add    %rdx,%rax
   45359:	mov    0xf8(%rsp),%r9

# eager main-owner hash route
# [0xe1c7a, 0xe1ce8)
   e1c7a:	mov    %r13d,%eax
   e1c7d:	and    $0x7,%eax
   e1c80:	mov    %r13,%rcx
   e1c83:	and    $0xfffffffffffffff8,%rcx
   e1c87:	lea    0xf8(%rsp),%rdx
   e1c8f:	lea    0x8(%rdx,%rcx,8),%rcx
   e1c94:	mov    (%rcx,%rax,8),%r12
   e1c98:	movq   $0x0,(%rcx,%rax,8)
   e1ca0:	test   %r12,%r12
   e1ca3:	je     e1c6d <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>::reserve+0x30d>
   e1ca5:	mov    0x20(%r12),%rax
   e1caa:	mov    %rax,%rdx
   e1cad:	mov    %rbx,%r15
   e1cb0:	and    %rbx,%rdx
   e1cb3:	shl    $0x8,%rdx
   e1cb7:	mov    0x60(%rsp),%rsi
   e1cbc:	lea    (%rsi,%rdx,1),%rbx
   e1cc0:	vpxor  %xmm1,%xmm1,%xmm1
   e1cc4:	vpcmpeqw 0x20(%rsi,%rdx,1),%xmm1,%xmm0
   e1cca:	vpmovmskb %xmm0,%ecx
   e1cce:	vpxor  %xmm0,%xmm0,%xmm0
   e1cd2:	vpcmpeqw (%rsi,%rdx,1),%ymm0,%ymm0
   e1cd7:	vpmovmskb %ymm0,%edx
   e1cdb:	shl    $0x20,%rcx
   e1cdf:	or     %rdx,%rcx
   e1ce2:	jne    e1c20 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>::reserve+0x2c0>

# retained-window projected route and native fallback branch
# [0xe2a87, 0xe2b54)
   e2a87:	mov    %r13d,%eax
   e2a8a:	and    $0x7,%eax
   e2a8d:	mov    %r13,%rcx
   e2a90:	and    $0xfffffffffffffff8,%rcx
   e2a94:	lea    0xf8(%rsp),%rdx
   e2a9c:	lea    0x8(%rdx,%rcx,8),%rcx
   e2aa1:	mov    (%rcx,%rax,8),%rbx
   e2aa5:	movq   $0x0,(%rcx,%rax,8)
   e2aad:	test   %rbx,%rbx
   e2ab0:	je     e2a7a <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 3>>::reserve+0x36a>
   e2ab2:	cmpb   $0x0,0x7(%rsp)
   e2ab7:	je     e2b00 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 3>>::reserve+0x3f0>
   e2ab9:	movzwl 0xc0(%rsp,%r13,2),%edx
   e2ac2:	mov    %edx,%eax
   e2ac4:	and    $0x7fff,%eax
   e2ac9:	mov    0xb0(%rsp),%rcx
   e2ad1:	shrx   %rcx,%rax,%rax
   e2ad6:	and    0xa8(%rsp),%eax
   e2add:	mov    0x28(%rsp),%rcx
   e2ae2:	shlx   %rcx,%rax,%rdi
   e2ae7:	or     0xb8(%rsp),%rdi
   e2aef:	jmp    e2b19 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 3>>::reserve+0x409>
   e2af1:	data16 data16 data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   e2b00:	mov    0x20(%rbx),%rdi
   e2b04:	mov    0x30(%rsp),%rax
   e2b09:	shrx   %rax,%rdi,%rdx
   e2b0e:	and    0x50(%rsp),%rdi
   e2b13:	or     $0x8000,%edx
   e2b19:	cmp    %r15,%rdi
   e2b1c:	jae    e2d1c <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 3>>::reserve+0x60c>
   e2b22:	shl    $0x8,%rdi
   e2b26:	lea    (%r12,%rdi,1),%r14
   e2b2a:	vpxor  %xmm1,%xmm1,%xmm1
   e2b2e:	vpcmpeqw 0x20(%r12,%rdi,1),%xmm1,%xmm0
   e2b35:	vpmovmskb %xmm0,%eax
   e2b39:	vpxor  %xmm0,%xmm0,%xmm0
   e2b3d:	vpcmpeqw (%r12,%rdi,1),%ymm0,%ymm0
   e2b43:	vpmovmskb %ymm0,%ecx
   e2b47:	shl    $0x20,%rax
   e2b4b:	or     %rcx,%rax
   e2b4e:	jne    e2a40 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 3>>::reserve+0x330>

# pointer hidden-bit decode and projected main route
# [0xe39b0, 0xe3ab2)
   e39b0:	cmpb   $0x0,0x2e(%rsp)
   e39b5:	je     e39d0 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 4>>::reserve+0x3a0>
   e39b7:	mov    %rbx,%rdi
   e39ba:	vzeroupper
   e39bd:	call   c92c0 <<joint_projection::Tile<bench::Bytes<256>, bench::Value>>::future_homes::<4, false>>
   e39c2:	mov    %rax,%rbx
   e39c5:	jmp    e39d2 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 4>>::reserve+0x3a2>
   e39c7:	nopw   0x0(%rax,%rax,1)
   e39d0:	xor    %ebx,%ebx
   e39d2:	xor    %r13d,%r13d
   e39d5:	jmp    e39ed <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 4>>::reserve+0x3bd>
   e39d7:	nopw   0x0(%rax,%rax,1)
   e39e0:	inc    %r13
   e39e3:	cmp    $0x18,%r13
   e39e7:	je     e3ac0 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 4>>::reserve+0x490>
   e39ed:	mov    %r13d,%eax
   e39f0:	and    $0x7,%eax
   e39f3:	mov    %r13,%rcx
   e39f6:	and    $0xfffffffffffffff8,%rcx
   e39fa:	lea    0x138(%rsp),%rdx
   e3a02:	lea    0x8(%rdx,%rcx,8),%rcx
   e3a07:	mov    (%rcx,%rax,8),%r14
   e3a0b:	movq   $0x0,(%rcx,%rax,8)
   e3a13:	test   %r14,%r14
   e3a16:	je     e39e0 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 4>>::reserve+0x3b0>
   e3a18:	movzwl 0x100(%rsp,%r13,2),%esi
   e3a21:	testb  $0x1,0x2f(%rsp)
   e3a26:	je     e3a60 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 4>>::reserve+0x430>
   e3a28:	shrx   %r13,%rbx,%rax
   e3a2d:	and    $0x1,%eax
   e3a30:	mov    0x60(%rsp),%rcx
   e3a35:	shlx   %rcx,%rax,%rax
   e3a3a:	mov    %esi,%ecx
   e3a3c:	and    0xe8(%rsp),%ecx
   e3a43:	and    $0x7fff,%ecx
   e3a49:	mov    0x80(%rsp),%rdx
   e3a51:	shlx   %rdx,%rcx,%rdi
   e3a56:	or     %rax,%rdi
   e3a59:	jmp    e3a85 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 4>>::reserve+0x455>
   e3a5b:	nopl   0x0(%rax,%rax,1)
   e3a60:	mov    %esi,%eax
   e3a62:	and    $0x7fff,%eax
   e3a67:	mov    0xf8(%rsp),%rcx
   e3a6f:	shrx   %rcx,%rax,%rax
   e3a74:	and    0xf0(%rsp),%eax
   e3a7b:	mov    0x60(%rsp),%rcx
   e3a80:	shlx   %rcx,%rax,%rdi
   e3a85:	or     %r12,%rdi
   e3a88:	cmp    0x68(%rsp),%rdi
   e3a8d:	jae    e425a <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 4>>::reserve+0xc2a>
   e3a93:	shl    $0x8,%rdi
   e3a97:	add    %r15,%rdi
   e3a9a:	movzbl 0x44(%rsp),%r8d
   e3aa0:	mov    %r14,%rdx
   e3aa3:	xor    %ecx,%ecx
   e3aa5:	vzeroupper
   e3aa8:	call   cd260 <<joint_projection::Tile<u64, bench::Value>>::place::<4, false>>
   e3aad:	jmp    e39e0 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 4>>::reserve+0x3b0>

# explicit bit route and native fallback branch
# [0xe5242, 0xe5357)
   e5242:	mov    %r12d,%eax
   e5245:	and    $0x7,%eax
   e5248:	mov    %r12,%rcx
   e524b:	and    $0xfffffffffffffff8,%rcx
   e524f:	lea    0x178(%rsp),%rdx
   e5257:	lea    0x8(%rdx,%rcx,8),%rcx
   e525c:	mov    (%rcx,%rax,8),%rdx
   e5260:	movq   $0x0,(%rcx,%rax,8)
   e5268:	test   %rdx,%rdx
   e526b:	je     e5235 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x3f5>
   e526d:	cmpb   $0x0,0x54(%rsp)
   e5272:	mov    %rdx,0x30(%rsp)
   e5277:	je     e52e0 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x4a0>
   e5279:	movzwl 0x140(%rsp,%r12,2),%eax
   e5282:	mov    %rax,0x58(%rsp)
   e5287:	movzwl %ax,%eax
   e528a:	testb  $0x1,0x2f(%rsp)
   e528f:	je     e5321 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x4e1>
   e5295:	shrx   %r12,0xd8(%rsp),%rcx
   e529f:	and    $0x1,%ecx
   e52a2:	mov    0xe0(%rsp),%rdx
   e52aa:	shlx   %rdx,%rcx,%r15
   e52af:	and    0x120(%rsp),%eax
   e52b6:	and    $0x7fff,%eax
   e52bb:	mov    0x138(%rsp),%rcx
   e52c3:	shlx   %rcx,%rax,%rax
   e52c8:	or     0x68(%rsp),%r15
   e52cd:	or     %rax,%r15
   e52d0:	xor    %eax,%eax
   e52d2:	cmp    %rbx,%r15
   e52d5:	jb     e5357 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x517>
   e52db:	jmp    e577e <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x93e>
   e52e0:	mov    0x20(%rdx),%r15
   e52e4:	mov    0xe8(%rsp),%rax
   e52ec:	shrx   %rax,%r15,%rcx
   e52f1:	mov    0x98(%rsp),%rax
   e52f9:	shrx   %rax,%r15,%rax
   e52fe:	and    0xa0(%rsp),%r15
   e5306:	or     $0x8000,%eax
   e530b:	mov    %rax,0x58(%rsp)
   e5310:	movzbl 0x3c(%rsp),%eax
   e5315:	and    %ecx,%eax
   e5317:	cmp    %rbx,%r15
   e531a:	jb     e5357 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x517>
   e531c:	jmp    e577e <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x93e>
   e5321:	and    $0x7fff,%eax
   e5326:	mov    0x130(%rsp),%rcx
   e532e:	shrx   %rcx,%rax,%rax
   e5333:	and    0x128(%rsp),%eax
   e533a:	mov    0xe0(%rsp),%rcx
   e5342:	shlx   %rcx,%rax,%r15
   e5347:	or     0x68(%rsp),%r15
   e534c:	xor    %eax,%eax
   e534e:	cmp    %rbx,%r15
   e5351:	jae    e577e <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x93e>

# retained-window owned-iterator tile staging
# [0xe2910, 0xe2a37)
   e2910:	vmovaps 0xe0(%rax),%ymm0
   e2918:	lea    0xf8(%rsp),%rcx
   e2920:	vmovups %ymm0,0xe0(%rcx)
   e2928:	vmovaps 0xc0(%rax),%ymm0
   e2930:	vmovups %ymm0,0xc0(%rcx)
   e2938:	vmovaps 0xa0(%rax),%ymm0
   e2940:	vmovups %ymm0,0xa0(%rcx)
   e2948:	vmovaps 0x80(%rax),%ymm0
   e2950:	vmovups %ymm0,0x80(%rcx)
   e2958:	vmovaps (%rax),%ymm0
   e295c:	vmovaps 0x20(%rax),%ymm1
   e2961:	vmovaps 0x40(%rax),%ymm2
   e2966:	vmovaps 0x60(%rax),%ymm3
   e296b:	lea    0x100(%rax),%rax
   e2972:	mov    %rax,0x10(%rsp)
   e2977:	mov    %rdi,0xb8(%rsp)
   e297f:	lea    0x1(%rdi),%rax
   e2983:	mov    %rax,0x8(%rsp)
   e2988:	vmovups %ymm3,0x60(%rcx)
   e298d:	vmovups %ymm2,0x40(%rcx)
   e2992:	vmovups %ymm1,0x20(%rcx)
   e2997:	vmovups %ymm0,(%rcx)
   e299b:	mov    $0x138,%edx
   e29a0:	lea    0x210(%rsp),%rdi
   e29a8:	mov    %rbx,%rsi
   e29ab:	vzeroupper
   e29ae:	call   *0x557d4(%rip)        # 138188 <memcpy@GLIBC_2.14>
   e29b4:	lea    0x248(%rsp),%rax
   e29bc:	vmovups 0xe0(%rax),%ymm0
   e29c4:	vmovaps %ymm0,0x1a0(%rsp)
   e29cd:	vmovups 0xc0(%rax),%ymm0
   e29d5:	vmovaps %ymm0,0x180(%rsp)
   e29de:	vmovups 0xa0(%rax),%ymm0
   e29e6:	vmovaps %ymm0,0x160(%rsp)
   e29ef:	vmovups 0x80(%rax),%ymm0
   e29f7:	vmovaps %ymm0,0x140(%rsp)
   e2a00:	vmovdqu (%rax),%ymm0
   e2a04:	vmovups 0x40(%rax),%ymm1
   e2a09:	vmovups 0x60(%rax),%ymm2
   e2a0e:	vmovaps %ymm2,0x120(%rsp)
   e2a17:	vmovaps %ymm1,0x100(%rsp)
   e2a20:	vmovdqu 0x20(%rax),%ymm1
   e2a25:	vmovdqa %ymm1,0xe0(%rsp)
   e2a2e:	vmovdqa %ymm0,0xc0(%rsp)

# quartet owner-word load and decoder call
# [0xc92ce, 0xc9382)
   c92ce:	mov    %rdi,%r14
   c92d1:	lea    0x40(%rdi),%rbp
   c92d5:	mov    $0x6,%eax
   c92da:	xor    %ebx,%ebx
   c92dc:	xor    %r13d,%r13d
   c92df:	jmp    c9382 <<joint_projection::Tile<bench::Bytes<256>, bench::Value>>::future_homes::<4, false>+0xc2>
   c92e4:	mov    %r12,%r13
   c92e7:	mov    %rcx,%r12
   c92ea:	nopw   0x0(%rax,%rax,1)
   c92f0:	mov    %r13d,%eax
   c92f3:	and    $0x7,%eax
   c92f6:	mov    %r13,%rcx
   c92f9:	and    $0xfffffffffffffff8,%rcx
   c92fd:	lea    0x0(%rbp,%rcx,8),%rcx
   c9302:	mov    (%rcx,%rax,8),%rax
   c9306:	lea    0x1(%r13),%rcx
   c930a:	mov    %ecx,%edx
   c930c:	and    $0x7,%edx
   c930f:	and    $0xfffffffffffffff8,%rcx
   c9313:	lea    0x0(%rbp,%rcx,8),%rcx
   c9318:	mov    (%rcx,%rdx,8),%rcx
   c931c:	lea    0x2(%r13),%rdx
   c9320:	lea    0x3(%r13),%rsi
   c9324:	mov    %rdx,%rdi
   c9327:	and    $0xfffffffffffffff8,%rdi
   c932b:	lea    0x0(%rbp,%rdi,8),%rdi
   c9330:	and    $0x7,%edx
   c9333:	mov    (%rdi,%rdx,8),%rdx
   c9337:	mov    %esi,%edi
   c9339:	and    $0x7,%edi
   c933c:	and    $0xfffffffffffffff8,%rsi
   c9340:	lea    0x0(%rbp,%rsi,8),%rsi
   c9345:	mov    (%rsi,%rdi,8),%rsi
   c9349:	mov    %rax,0x8(%rsp)
   c934e:	mov    %rcx,0x10(%rsp)
   c9353:	mov    %rdx,0x18(%rsp)
   c9358:	mov    %rsi,0x20(%rsp)
   c935d:	lea    0x8(%rsp),%rdi
   c9362:	call   *0x6ef70(%rip)        # 1382d8 <_DYNAMIC+0x370>
   c9368:	movzbl %al,%eax
   c936b:	shlx   %r13,%rax,%rax
   c9370:	or     %rax,%rbx
   c9373:	mov    %r15,%rax
   c9376:	mov    %r12,%r13
   c9379:	test   %r15,%r15
   c937c:	je     c955d <<joint_projection::Tile<bench::Bytes<256>, bench::Value>>::future_homes::<4, false>+0x29d>
