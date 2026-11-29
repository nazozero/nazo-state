; Actual C3 measured ELF SHA-256: 6ee2b541d75036546973dd0843673d88a7829efbb321baecab760634dbedb970
; Frozen R3: e3044069ffa13af9d0ee42740cb25db460f3d146
; Regions filtered by instruction start address after disassembling whole symbols.
; Static emitted instructions, not retired counts or dynamic cache traffic.

; eager direct old owner take and native hash read [0x122270, 0x12234c)
  122270:	mov    0x80(%rsp),%r12
  122278:	cmp    0x78(%rsp),%r12
  12227d:	je     12249f <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>::reserve+0x3af>
  122283:	lea    0x100(%r12),%rax
  12228b:	mov    %rax,0x80(%rsp)
  122293:	xor    %r14d,%r14d
  122296:	jmp    1222eb <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>::reserve+0x1fb>
  122298:	nopl   0x0(%rax,%rax,1)
  1222a0:	mov    0x18(%rsp),%rdx
  1222a5:	shrx   %rdx,%rax,%rdx
  1222aa:	or     $0xffff8000,%edx
  1222b0:	tzcnt  %rcx,%rax
  1222b5:	shr    $1,%eax
  1222b7:	vmovdqa %xmm1,0x30(%rsp)
  1222bd:	mov    %rax,0x40(%rsp)
  1222c2:	movq   $0x0,0x48(%rsp)
  1222cb:	mov    %rbp,%rdi
  1222ce:	lea    0x30(%rsp),%rsi
  1222d3:	mov    %r13,%rcx
  1222d6:	vzeroupper
  1222d9:	call   10ef90 <<joint_projection::Tile<u64, bench::Value>>::execute::<false>>
  1222de:	inc    %r14
  1222e1:	cmp    $0x18,%r14
  1222e5:	je     1223ce <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>::reserve+0x2de>
  1222eb:	mov    %r14d,%eax
  1222ee:	and    $0x7,%eax
  1222f1:	mov    %r14,%rcx
  1222f4:	and    $0xfffffffffffffff8,%rcx
  1222f8:	lea    0x40(%r12),%rdx
  1222fd:	lea    (%rdx,%rcx,8),%rcx
  122301:	mov    (%rcx,%rax,8),%r13
  122305:	movq   $0x0,(%rcx,%rax,8)
  12230d:	test   %r13,%r13
  122310:	je     1222de <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>::reserve+0x1ee>
  122312:	mov    0x20(%r13),%rax
  122316:	mov    %rax,%rdx
  122319:	and    0x10(%rsp),%rdx
  12231e:	shl    $0x8,%rdx
  122322:	lea    (%r15,%rdx,1),%rbp
  122326:	vpxor  %xmm1,%xmm1,%xmm1
  12232a:	vpcmpeqw 0x20(%r15,%rdx,1),%xmm1,%xmm0
  122331:	vpmovmskb %xmm0,%ecx
  122335:	vpxor  %xmm0,%xmm0,%xmm0
  122339:	vpcmpeqw (%r15,%rdx,1),%ymm0,%ymm0
  12233f:	vpmovmskb %ymm0,%edx
  122343:	shl    $0x20,%rcx
  122347:	or     %rdx,%rcx
  12234a:	jne    1222a0 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>::reserve+0x1b0>

; window projection versus native-hash fallback [0x122dfb, 0x122eb0)
  122dfb:	mov    %ebx,%eax
  122dfd:	and    $0x7,%eax
  122e00:	mov    %rbx,%rcx
  122e03:	and    $0xfffffffffffffff8,%rcx
  122e07:	lea    0x40(%r15),%rdx
  122e0b:	lea    (%rdx,%rcx,8),%rcx
  122e0f:	mov    (%rcx,%rax,8),%rbp
  122e13:	movq   $0x0,(%rcx,%rax,8)
  122e1b:	test   %rbp,%rbp
  122e1e:	je     122dee <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 3>>::reserve+0x25e>
  122e20:	cmpb   $0x0,0x7(%rsp)
  122e25:	je     122e60 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 3>>::reserve+0x2d0>
  122e27:	movzwl (%r15,%rbx,2),%edx
  122e2c:	mov    %edx,%eax
  122e2e:	and    $0x7fff,%eax
  122e33:	mov    0xa0(%rsp),%rcx
  122e3b:	shrx   %rcx,%rax,%rax
  122e40:	and    0x98(%rsp),%eax
  122e47:	mov    0xa8(%rsp),%rcx
  122e4f:	shlx   %rcx,%rax,%rdi
  122e54:	or     0xb0(%rsp),%rdi
  122e5c:	jmp    122e79 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 3>>::reserve+0x2e9>
  122e5e:	xchg   %ax,%ax
  122e60:	mov    0x20(%rbp),%rdi
  122e64:	mov    0x18(%rsp),%rax
  122e69:	shrx   %rax,%rdi,%rdx
  122e6e:	and    0x38(%rsp),%rdi
  122e73:	or     $0x8000,%edx
  122e79:	cmp    0x10(%rsp),%rdi
  122e7e:	jae    12309f <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 3>>::reserve+0x50f>
  122e84:	shl    $0x8,%rdi
  122e88:	lea    (%r12,%rdi,1),%r14
  122e8c:	vpxor  %xmm1,%xmm1,%xmm1
  122e90:	vpcmpeqw 0x20(%r12,%rdi,1),%xmm1,%xmm0
  122e97:	vpmovmskb %xmm0,%eax
  122e9b:	vpxor  %xmm0,%xmm0,%xmm0
  122e9f:	vpcmpeqw (%r12,%rdi,1),%ymm0,%ymm0
  122ea5:	vpmovmskb %ymm0,%ecx
  122ea9:	shl    $0x20,%rax
  122ead:	or     %rcx,%rax

; explicit bit and native-hash fallback [0x1249ee, 0x124b74)
  1249ee:	mov    %rax,0x48(%rsp)
  1249f3:	cmpb   $0x0,0x2(%rsp)
  1249f8:	je     124a10 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x2a0>
  1249fa:	mov    0x38(%r15),%rax
  1249fe:	mov    %rax,0x58(%rsp)
  124a03:	jmp    124a19 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x2a9>
  124a05:	data16 cs nopw 0x0(%rax,%rax,1)
  124a10:	movq   $0x0,0x58(%rsp)
  124a19:	lea    0x100(%r15),%rax
  124a20:	mov    %rax,0xd8(%rsp)
  124a28:	mov    0x48(%rsp),%rax
  124a2d:	inc    %rax
  124a30:	mov    %rax,0xe0(%rsp)
  124a38:	lea    0x40(%r15),%rbx
  124a3c:	xor    %r14d,%r14d
  124a3f:	mov    %r15,0x10(%rsp)
  124a44:	mov    %rbx,0x70(%rsp)
  124a49:	jmp    124a74 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x304>
  124a4b:	nopl   0x0(%rax,%rax,1)
  124a50:	mov    %rbx,0x30(%rbp)
  124a54:	mov    %rbp,0x30(%r15)
  124a58:	mov    0x38(%rsp),%r13
  124a5d:	mov    0x10(%rsp),%r15
  124a62:	mov    0x70(%rsp),%rbx
  124a67:	inc    %r14
  124a6a:	cmp    $0x18,%r14
  124a6e:	je     124ce2 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x572>
  124a74:	mov    %r14d,%eax
  124a77:	and    $0x7,%eax
  124a7a:	mov    %r14,%rcx
  124a7d:	and    $0xfffffffffffffff8,%rcx
  124a81:	lea    (%rbx,%rcx,8),%rcx
  124a85:	mov    (%rcx,%rax,8),%rbp
  124a89:	movq   $0x0,(%rcx,%rax,8)
  124a91:	test   %rbp,%rbp
  124a94:	je     124a67 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x2f7>
  124a96:	cmpb   $0x0,0x4(%rsp)
  124a9b:	je     124b00 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x390>
  124a9d:	movzwl (%r15,%r14,2),%eax
  124aa2:	mov    %rax,0x8(%rsp)
  124aa7:	movzwl %ax,%eax
  124aaa:	testb  $0x1,0x3(%rsp)
  124aaf:	je     124b3f <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x3cf>
  124ab5:	shrx   %r14,0x58(%rsp),%rcx
  124abc:	and    $0x1,%ecx
  124abf:	mov    0x60(%rsp),%rdx
  124ac4:	shlx   %rdx,%rcx,%r15
  124ac9:	and    0xe8(%rsp),%eax
  124ad0:	and    $0x7fff,%eax
  124ad5:	mov    0x100(%rsp),%rcx
  124add:	shlx   %rcx,%rax,%rax
  124ae2:	or     0x48(%rsp),%r15
  124ae7:	or     %rax,%r15
  124aea:	xor    %eax,%eax
  124aec:	cmp    0x30(%rsp),%r15
  124af1:	jb     124b74 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x404>
  124af7:	jmp    124f42 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x7d2>
  124afc:	nopl   0x0(%rax)
  124b00:	mov    0x20(%rbp),%r15
  124b04:	mov    0x78(%rsp),%rax
  124b09:	shrx   %rax,%r15,%rcx
  124b0e:	mov    0x80(%rsp),%rax
  124b16:	shrx   %rax,%r15,%rax
  124b1b:	and    0x88(%rsp),%r15
  124b23:	or     $0x8000,%eax
  124b28:	mov    %rax,0x8(%rsp)
  124b2d:	movzbl %r12b,%eax
  124b31:	and    %ecx,%eax
  124b33:	cmp    0x30(%rsp),%r15
  124b38:	jb     124b74 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x404>
  124b3a:	jmp    124f42 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x7d2>
  124b3f:	and    $0x7fff,%eax
  124b44:	mov    0xf8(%rsp),%rcx
  124b4c:	shrx   %rcx,%rax,%rax
  124b51:	and    0xf0(%rsp),%eax
  124b58:	mov    0x60(%rsp),%rcx
  124b5d:	shlx   %rcx,%rax,%r15
  124b62:	or     0x48(%rsp),%r15
  124b67:	xor    %eax,%eax
  124b69:	cmp    0x30(%rsp),%r15
  124b6e:	jae    124f42 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 5>>::reserve+0x7d2>

; compiled pointer first-split route [0x125b70, 0x125c48)
  125b70:	mov    0x80(%rsp),%rax
  125b78:	mov    %rax,%r12
  125b7b:	cmp    0x78(%rsp),%rax
  125b80:	je     125ed4 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 6>>::reserve+0x5a4>
  125b86:	cmpb   $0x0,0xe(%rsp)
  125b8b:	je     125ba0 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 6>>::reserve+0x270>
  125b8d:	mov    %r12,%rdi
  125b90:	call   109e50 <<joint_projection::Tile<bench::Bytes<256>, bench::Value>>::future_homes::<6, false>>
  125b95:	mov    %rax,%r14
  125b98:	jmp    125bae <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 6>>::reserve+0x27e>
  125b9a:	nopw   0x0(%rax,%rax,1)
  125ba0:	testb  $0x1,0xf(%rsp)
  125ba5:	je     125c50 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 6>>::reserve+0x320>
  125bab:	xor    %r14d,%r14d
  125bae:	lea    0x40(%r12),%rbx
  125bb3:	xor    %r15d,%r15d
  125bb6:	jmp    125bcd <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 6>>::reserve+0x29d>
  125bb8:	nopl   0x0(%rax,%rax,1)
  125bc0:	inc    %r15
  125bc3:	cmp    $0x18,%r15
  125bc7:	je     125ce0 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 6>>::reserve+0x3b0>
  125bcd:	mov    %r15d,%eax
  125bd0:	and    $0x7,%eax
  125bd3:	mov    %r15,%rcx
  125bd6:	and    $0xfffffffffffffff8,%rcx
  125bda:	lea    (%rbx,%rcx,8),%rcx
  125bde:	mov    (%rcx,%rax,8),%rdx
  125be2:	movq   $0x0,(%rcx,%rax,8)
  125bea:	test   %rdx,%rdx
  125bed:	je     125bc0 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 6>>::reserve+0x290>
  125bef:	movzwl (%r12,%r15,2),%esi
  125bf4:	shrx   %r15,%r14,%rax
  125bf9:	and    $0x1,%eax
  125bfc:	mov    0x10(%rsp),%rcx
  125c01:	shlx   %rcx,%rax,%rdi
  125c06:	mov    %esi,%eax
  125c08:	and    0x98(%rsp),%eax
  125c0f:	and    $0x7fff,%eax
  125c14:	mov    0xa0(%rsp),%rcx
  125c1c:	shlx   %rcx,%rax,%rax
  125c21:	or     0x18(%rsp),%rdi
  125c26:	or     %rax,%rdi
  125c29:	cmp    %rbp,%rdi
  125c2c:	jae    125f64 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 6>>::reserve+0x634>
  125c32:	shl    $0x8,%rdi
  125c36:	add    0x20(%rsp),%rdi
  125c3b:	movzbl %r13b,%r8d
  125c3f:	xor    %ecx,%ecx
  125c41:	call   10eae0 <<joint_projection::Tile<u64, bench::Value>>::place::<6, false>>
  125c46:	jmp    125bc0 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 6>>::reserve+0x290>

; compiled pointer spill retains native hash read [0x125ce0, 0x125d44)
  125ce0:	lea    0x100(%r12),%rax
  125ce8:	mov    %rax,0x80(%rsp)
  125cf0:	incq   0x18(%rsp)
  125cf5:	add    $0x30,%r12
  125cf9:	jmp    125d44 <<joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 6>>::reserve+0x414>
  125cfb:	nopl   0x0(%rax,%rax,1)
  125d00:	mov    %r15,(%r12)
  125d04:	mov    0x20(%r14),%rdi
  125d08:	mov    0x38(%rsp),%rax
  125d0d:	shrx   %rax,%rdi,%rax
  125d12:	mov    0x30(%rsp),%rcx
  125d17:	shrx   %rcx,%rdi,%rsi
  125d1c:	lea    -0x1(%rbp),%rcx
  125d20:	and    %rcx,%rdi
  125d23:	and    %r13b,%al
  125d26:	or     $0xffff8000,%esi
  125d2c:	shl    $0x8,%rdi
  125d30:	add    0x20(%rsp),%rdi
  125d35:	movzbl %al,%ecx
  125d38:	movzbl %r13b,%r8d
  125d3c:	mov    %r14,%rdx
  125d3f:	call   10eae0 <<joint_projection::Tile<u64, bench::Value>>::place::<6, false>>

; compiled quartet owner-word gathering [0x109e80, 0x109f14)
  109e80:	mov    %r13d,%eax
  109e83:	and    $0x7,%eax
  109e86:	mov    %r13,%rcx
  109e89:	and    $0xfffffffffffffff8,%rcx
  109e8d:	lea    0x0(%rbp,%rcx,8),%rcx
  109e92:	mov    (%rcx,%rax,8),%rax
  109e96:	lea    0x1(%r13),%rcx
  109e9a:	mov    %ecx,%edx
  109e9c:	and    $0x7,%edx
  109e9f:	and    $0xfffffffffffffff8,%rcx
  109ea3:	lea    0x0(%rbp,%rcx,8),%rcx
  109ea8:	mov    (%rcx,%rdx,8),%rcx
  109eac:	lea    0x2(%r13),%rdx
  109eb0:	lea    0x3(%r13),%rsi
  109eb4:	mov    %rdx,%rdi
  109eb7:	and    $0xfffffffffffffff8,%rdi
  109ebb:	lea    0x0(%rbp,%rdi,8),%rdi
  109ec0:	and    $0x7,%edx
  109ec3:	mov    (%rdi,%rdx,8),%rdx
  109ec7:	mov    %esi,%edi
  109ec9:	and    $0x7,%edi
  109ecc:	and    $0xfffffffffffffff8,%rsi
  109ed0:	lea    0x0(%rbp,%rsi,8),%rsi
  109ed5:	mov    (%rsi,%rdi,8),%rsi
  109ed9:	mov    %rax,0x8(%rsp)
  109ede:	mov    %rcx,0x10(%rsp)
  109ee3:	mov    %rdx,0x18(%rsp)
  109ee8:	mov    %rsi,0x20(%rsp)
  109eed:	lea    0x8(%rsp),%rdi
  109ef2:	call   1270a0 <joint_projection::pointer_orbit_compiled::decoded>
  109ef7:	movzwl %ax,%eax
  109efa:	shr    $0x8,%eax
  109efd:	shlx   %r13,%rax,%rax
  109f02:	or     %rax,%rbx
  109f05:	mov    %r12,%rax
  109f08:	mov    %r15,%r13
  109f0b:	test   %r12,%r12
  109f0e:	je     10a0ef <<joint_projection::Tile<bench::Bytes<256>, bench::Value>>::future_homes::<6, false>+0x29f>

; compiled decoder reads four pointer words [0x1270a0, 0x127105)
  1270a0:	push   %rbx
  1270a1:	sub    $0x10,%rsp
  1270a5:	mov    (%rdi),%r8
  1270a8:	mov    0x8(%rdi),%rdx
  1270ac:	mov    0x10(%rdi),%rcx
  1270b0:	mov    0x18(%rdi),%rax
  1270b4:	test   %r8,%r8
  1270b7:	je     127186 <joint_projection::pointer_orbit_compiled::decoded+0xe6>
  1270bd:	test   %rax,%rax
  1270c0:	setne  %sil
  1270c4:	test   %rcx,%rcx
  1270c7:	setne  %dil
  1270cb:	test   %rdx,%rdx
  1270ce:	setne  %r9b
  1270d2:	cmp    %r8,%rdx
  1270d5:	setb   %r10b
  1270d9:	and    %r9b,%r10b
  1270dc:	cmp    %r8,%rcx
  1270df:	setb   %r9b
  1270e3:	and    %dil,%r9b
  1270e6:	movzbl %r9b,%edi
  1270ea:	cmp    %r8,%rax
  1270ed:	setb   %r11b
  1270f1:	and    %sil,%r11b
  1270f4:	movzbl %r10b,%r9d
  1270f8:	movzbl %r11b,%r10d
  1270fc:	test   %rdx,%rdx
  1270ff:	je     12722f <joint_projection::pointer_orbit_compiled::decoded+0x18f>

; compiled decoder indexed table lookup [0x127295, 0x1272ca)
  127295:	add    %r9,%r9
  127298:	add    0x531a9(%rip),%r9        # 17a448 <_DYNAMIC+0x3c8>
  12729f:	lea    (%rsi,%rsi,4),%rcx
  1272a3:	lea    (%r9,%rcx,2),%rcx
  1272a7:	imul   $0x32,%rdi,%rdx
  1272ab:	add    %rcx,%rdx
  1272ae:	imul   $0xfa,%rax,%rax
  1272b5:	movzwl (%rax,%rdx,1),%eax
  1272b9:	mov    %ax,0xe(%rsp)
  1272be:	cmp    $0xffff,%ax
  1272c2:	je     1272ca <joint_projection::pointer_orbit_compiled::decoded+0x22a>
  1272c4:	add    $0x10,%rsp
  1272c8:	pop    %rbx
  1272c9:	ret

; projection negative query SIMD and exact candidate chain [0x51d15, 0x51df4)
   51d15:	shrx   %r14,%rdx,%rdi
   51d1a:	or     $0x8000,%edi
   51d20:	vpbroadcastw %edi,%ymm0
   51d26:	vpcmpeqw 0x20(%r15,%r8,1),%xmm0,%xmm1
   51d2d:	vpmovmskb %xmm1,%edi
   51d31:	vpcmpeqw (%r15,%r8,1),%ymm0,%ymm0
   51d37:	vpmovmskb %ymm0,%r8d
   51d3b:	shl    $0x20,%rdi
   51d3f:	or     %r8,%rdi
   51d42:	je     51da0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xff0>
   51d44:	lea    0x40(%rsi),%r9
   51d48:	jmp    51d60 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xfb0>
   51d4a:	nopw   0x0(%rax,%rax,1)
   51d50:	and    $0x3e,%r10b
   51d54:	shlx   %r10,%r12,%r8
   51d59:	andn   %rdi,%r8,%rdi
   51d5e:	je     51da0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xff0>
   51d60:	tzcnt  %rdi,%r10
   51d65:	lea    0x0(,%r10,4),%r8d
   51d6d:	mov    %r8d,%r11d
   51d70:	and    $0xffffffc0,%r11d
   51d74:	add    %r9,%r11
   51d77:	and    $0x38,%r8d
   51d7b:	mov    (%r8,%r11,1),%r8
   51d7f:	test   %r8,%r8
   51d82:	je     51ebc <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x110c>
   51d88:	cmp    %rdx,0x20(%r8)
   51d8c:	jne    51d50 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xfa0>
   51d8e:	cmp    %rax,0x28(%r8)
   51d92:	jne    51d50 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xfa0>
   51d94:	jmp    51dc9 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1019>
   51d96:	cs nopw 0x0(%rax,%rax,1)
   51da0:	mov    0x30(%rsi),%r8
   51da4:	test   %r8,%r8
   51da7:	jne    51dbd <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x100d>
   51da9:	jmp    51c40 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xe90>
   51dae:	xchg   %ax,%ax
   51db0:	mov    0x30(%r8),%r8
   51db4:	test   %r8,%r8
   51db7:	je     51c40 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xe90>
   51dbd:	cmp    %rdx,0x20(%r8)
   51dc1:	jne    51db0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1000>
   51dc3:	cmp    %rax,0x28(%r8)
   51dc7:	jne    51db0 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0x1000>
   51dc9:	mov    0x10(%r8),%rax
   51dcd:	mov    %rax,%rdx
   51dd0:	shl    $0x4,%rdx
   51dd4:	add    %rax,%rdx
   51dd7:	add    0x18(%r8),%rdx
   51ddb:	movzbl (%r8),%eax
   51ddf:	add    %rdx,%rax
   51de2:	jmp    51c42 <bench::reads::<u64, joint_projection::ProjectionMap<u64, bench::Value, joint_projection::FastBuild, 2>>+0xe92>
   51de7:	nopw   0x0(%rax,%rax,1)
   51df0:	xor    %ecx,%ecx
   51df2:	mov    %rcx,0x70(%rsp)

; lean Swiss negative query SIMD and exact candidate chain [0x4e070, 0x4e0ef)
   4e070:	and    %r11,%rdi
   4e073:	vmovdqu 0x0(%rbp,%rdi,1),%xmm1
   4e079:	vpcmpeqb %xmm0,%xmm1,%k0
   4e07f:	kortestw %k0,%k0
   4e083:	je     4e0d0 <bench::reads::<u64, bench::SwissLean<u64>>+0xca0>
   4e085:	kmovd  %k0,%r8d
   4e089:	tzcnt  %r8d,%r9d
   4e08e:	add    %rdi,%r9
   4e091:	and    %r11,%r9
   4e094:	shl    $0x3,%r9
   4e098:	mov    %rbp,%r10
   4e09b:	sub    %r9,%r10
   4e09e:	mov    -0x8(%r10),%r9
   4e0a2:	cmp    %rdx,0x20(%r9)
   4e0a6:	jne    4e0ae <bench::reads::<u64, bench::SwissLean<u64>>+0xc7e>
   4e0a8:	cmp    %rax,0x28(%r9)
   4e0ac:	je     4e0f0 <bench::reads::<u64, bench::SwissLean<u64>>+0xcc0>
   4e0ae:	lea    -0x1(%r8),%r9d
   4e0b2:	and    %r8w,%r9w
   4e0b6:	mov    %r9d,%r8d
   4e0b9:	mov    0xf8(%rsp),%r9
   4e0c1:	jne    4e089 <bench::reads::<u64, bench::SwissLean<u64>>+0xc59>
   4e0c3:	data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   4e0d0:	vpcmpeqd %xmm2,%xmm2,%xmm2
   4e0d4:	vpcmpeqb %xmm2,%xmm1,%k0
   4e0da:	kortestw %k0,%k0
   4e0de:	jne    4e1e0 <bench::reads::<u64, bench::SwissLean<u64>>+0xdb0>
   4e0e4:	lea    0x10(%rdi,%rsi,1),%rdi
   4e0e9:	add    $0x10,%rsi
   4e0ed:	jmp    4e070 <bench::reads::<u64, bench::SwissLean<u64>>+0xc40>
