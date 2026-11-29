
/workspace/scratch/9a14c82de1a3/nazo-state/research/33-full-engine-round8/unlock-order/bin/bench-unlock-order-normal:     file format elf64-x86-64


Disassembly of section .text:

000000000011e860 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow>:
  11e860:	55                   	push   %rbp
  11e861:	41 57                	push   %r15
  11e863:	41 56                	push   %r14
  11e865:	41 55                	push   %r13
  11e867:	41 54                	push   %r12
  11e869:	53                   	push   %rbx
  11e86a:	48 81 ec 58 01 00 00 	sub    $0x158,%rsp
  11e871:	49 89 fe             	mov    %rdi,%r14
  11e874:	49 bc 15 7c 4a 7f b9 	movabs $0x9e3779b97f4a7c15,%r12
  11e87b:	79 37 9e 
  11e87e:	4c 0f af e7          	imul   %rdi,%r12
  11e882:	4c 8b 2d 07 49 14 00 	mov    0x144907(%rip),%r13        # 263190 <_DYNAMIC+0x5d8>
  11e889:	bd 01 00 00 00       	mov    $0x1,%ebp
  11e88e:	66 90                	xchg   %ax,%ax
  11e890:	4d 8b 7d 00          	mov    0x0(%r13),%r15
  11e894:	4d 85 ff             	test   %r15,%r15
  11e897:	74 63                	je     11e8fc <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x9c>
  11e899:	41 0f b6 47 18       	movzbl 0x18(%r15),%eax
  11e89e:	31 c9                	xor    %ecx,%ecx
  11e8a0:	28 c1                	sub    %al,%cl
  11e8a2:	4c 89 e7             	mov    %r12,%rdi
  11e8a5:	48 d3 ef             	shr    %cl,%rdi
  11e8a8:	49 8b 77 08          	mov    0x8(%r15),%rsi
  11e8ac:	48 39 f7             	cmp    %rsi,%rdi
  11e8af:	0f 83 e8 04 00 00    	jae    11ed9d <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x53d>
  11e8b5:	49 8b 0f             	mov    (%r15),%rcx
  11e8b8:	48 c1 e7 06          	shl    $0x6,%rdi
  11e8bc:	48 8d 1c 39          	lea    (%rcx,%rdi,1),%rbx
  11e8c0:	31 c0                	xor    %eax,%eax
  11e8c2:	f0 48 0f b1 2c 39    	lock cmpxchg %rbp,(%rcx,%rdi,1)
  11e8c8:	75 3d                	jne    11e907 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0xa7>
  11e8ca:	49 8b 45 00          	mov    0x0(%r13),%rax
  11e8ce:	4c 39 f8             	cmp    %r15,%rax
  11e8d1:	74 3f                	je     11e912 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0xb2>
  11e8d3:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
  11e8da:	f0 48 0f c1 03       	lock xadd %rax,(%rbx)
  11e8df:	89 c1                	mov    %eax,%ecx
  11e8e1:	83 e1 02             	and    $0x2,%ecx
  11e8e4:	d1 e9                	shr    $1,%ecx
  11e8e6:	48 83 f8 04          	cmp    $0x4,%rax
  11e8ea:	0f 92 c0             	setb   %al
  11e8ed:	08 c8                	or     %cl,%al
  11e8ef:	75 9f                	jne    11e890 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x30>
  11e8f1:	48 89 df             	mov    %rbx,%rdi
  11e8f4:	ff 15 9e 48 14 00    	call   *0x14489e(%rip)        # 263198 <_DYNAMIC+0x5e0>
  11e8fa:	eb 94                	jmp    11e890 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x30>
  11e8fc:	ff 15 9e 48 14 00    	call   *0x14489e(%rip)        # 2631a0 <_DYNAMIC+0x5e8>
  11e902:	49 89 c7             	mov    %rax,%r15
  11e905:	eb 92                	jmp    11e899 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x39>
  11e907:	48 89 df             	mov    %rbx,%rdi
  11e90a:	ff 15 98 48 14 00    	call   *0x144898(%rip)        # 2631a8 <_DYNAMIC+0x5f0>
  11e910:	eb b8                	jmp    11e8ca <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x6a>
  11e912:	4c 8b 63 08          	mov    0x8(%rbx),%r12
  11e916:	48 c7 84 24 b0 00 00 	movq   $0x0,0xb0(%rsp)
  11e91d:	00 00 00 00 00 
  11e922:	48 c7 44 24 28 00 00 	movq   $0x0,0x28(%rsp)
  11e929:	00 00 
  11e92b:	4c 8d 44 24 30       	lea    0x30(%rsp),%r8
  11e930:	4d 85 e4             	test   %r12,%r12
  11e933:	0f 84 33 01 00 00    	je     11ea6c <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x20c>
  11e939:	48 c7 44 24 08 00 00 	movq   $0x0,0x8(%rsp)
  11e940:	00 00 
  11e942:	48 8d 7c 24 28       	lea    0x28(%rsp),%rdi
  11e947:	31 c0                	xor    %eax,%eax
  11e949:	45 31 ff             	xor    %r15d,%r15d
  11e94c:	eb 1b                	jmp    11e969 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x109>
  11e94e:	66 90                	xchg   %ax,%ax
  11e950:	b1 01                	mov    $0x1,%cl
  11e952:	48 89 4c 24 08       	mov    %rcx,0x8(%rsp)
  11e957:	49 89 c5             	mov    %rax,%r13
  11e95a:	49 89 ef             	mov    %rbp,%r15
  11e95d:	4c 89 e8             	mov    %r13,%rax
  11e960:	4d 85 e4             	test   %r12,%r12
  11e963:	0f 84 e7 00 00 00    	je     11ea50 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x1f0>
  11e969:	4c 89 e5             	mov    %r12,%rbp
  11e96c:	4d 8b 64 24 08       	mov    0x8(%r12),%r12
  11e971:	48 8b 4d 00          	mov    0x0(%rbp),%rcx
  11e975:	4c 39 f1             	cmp    %r14,%rcx
  11e978:	75 dd                	jne    11e957 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0xf7>
  11e97a:	a8 08                	test   $0x8,%al
  11e97c:	0f 85 ee 00 00 00    	jne    11ea70 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x210>
  11e982:	4c 8b 6d 18          	mov    0x18(%rbp),%r13
  11e986:	a8 04                	test   $0x4,%al
  11e988:	74 08                	je     11e992 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x132>
  11e98a:	44 89 e9             	mov    %r13d,%ecx
  11e98d:	83 e1 0c             	and    $0xc,%ecx
  11e990:	75 be                	jne    11e950 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0xf0>
  11e992:	4d 85 ff             	test   %r15,%r15
  11e995:	74 42                	je     11e9d9 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x179>
  11e997:	4d 89 67 08          	mov    %r12,0x8(%r15)
  11e99b:	48 39 6b 10          	cmp    %rbp,0x10(%rbx)
  11e99f:	74 42                	je     11e9e3 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x183>
  11e9a1:	49 01 c5             	add    %rax,%r13
  11e9a4:	48 8b 84 24 b0 00 00 	mov    0xb0(%rsp),%rax
  11e9ab:	00 
  11e9ac:	48 83 f8 09          	cmp    $0x9,%rax
  11e9b0:	72 46                	jb     11e9f8 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x198>
  11e9b2:	48 8b 4c 24 30       	mov    0x30(%rsp),%rcx
  11e9b7:	48 39 c1             	cmp    %rax,%rcx
  11e9ba:	74 68                	je     11ea24 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x1c4>
  11e9bc:	48 8b 44 24 38       	mov    0x38(%rsp),%rax
  11e9c1:	48 c1 e1 04          	shl    $0x4,%rcx
  11e9c5:	48 89 2c 08          	mov    %rbp,(%rax,%rcx,1)
  11e9c9:	48 c7 44 08 08 00 00 	movq   $0x0,0x8(%rax,%rcx,1)
  11e9d0:	00 00 
  11e9d2:	48 ff 44 24 30       	incq   0x30(%rsp)
  11e9d7:	eb 84                	jmp    11e95d <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0xfd>
  11e9d9:	4c 89 63 08          	mov    %r12,0x8(%rbx)
  11e9dd:	48 39 6b 10          	cmp    %rbp,0x10(%rbx)
  11e9e1:	75 be                	jne    11e9a1 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x141>
  11e9e3:	4c 89 7b 10          	mov    %r15,0x10(%rbx)
  11e9e7:	49 01 c5             	add    %rax,%r13
  11e9ea:	48 8b 84 24 b0 00 00 	mov    0xb0(%rsp),%rax
  11e9f1:	00 
  11e9f2:	48 83 f8 09          	cmp    $0x9,%rax
  11e9f6:	73 ba                	jae    11e9b2 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x152>
  11e9f8:	48 8d 4c 24 30       	lea    0x30(%rsp),%rcx
  11e9fd:	48 8d 94 24 b0 00 00 	lea    0xb0(%rsp),%rdx
  11ea04:	00 
  11ea05:	48 83 f8 08          	cmp    $0x8,%rax
  11ea09:	74 2a                	je     11ea35 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x1d5>
  11ea0b:	48 c1 e0 04          	shl    $0x4,%rax
  11ea0f:	48 89 2c 01          	mov    %rbp,(%rcx,%rax,1)
  11ea13:	48 c7 44 01 08 00 00 	movq   $0x0,0x8(%rcx,%rax,1)
  11ea1a:	00 00 
  11ea1c:	48 ff 02             	incq   (%rdx)
  11ea1f:	e9 39 ff ff ff       	jmp    11e95d <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0xfd>
  11ea24:	e8 e7 07 00 00       	call   11f210 <<smallvec::SmallVec<[(core::ptr::non_null::NonNull<parking_lot_core::parking_lot::ThreadData>, core::option::Option<parking_lot_core::thread_parker::imp::UnparkHandle>); 8]>>::reserve_one_unchecked>
  11ea29:	48 8b 4c 24 30       	mov    0x30(%rsp),%rcx
  11ea2e:	48 8d 7c 24 28       	lea    0x28(%rsp),%rdi
  11ea33:	eb 87                	jmp    11e9bc <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x15c>
  11ea35:	e8 d6 07 00 00       	call   11f210 <<smallvec::SmallVec<[(core::ptr::non_null::NonNull<parking_lot_core::parking_lot::ThreadData>, core::option::Option<parking_lot_core::thread_parker::imp::UnparkHandle>); 8]>>::reserve_one_unchecked>
  11ea3a:	48 8b 44 24 30       	mov    0x30(%rsp),%rax
  11ea3f:	48 8b 4c 24 38       	mov    0x38(%rsp),%rcx
  11ea44:	48 8d 54 24 30       	lea    0x30(%rsp),%rdx
  11ea49:	48 8d 7c 24 28       	lea    0x28(%rsp),%rdi
  11ea4e:	eb bb                	jmp    11ea0b <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x1ab>
  11ea50:	48 8b 84 24 b0 00 00 	mov    0xb0(%rsp),%rax
  11ea57:	00 
  11ea58:	48 83 f8 08          	cmp    $0x8,%rax
  11ea5c:	76 31                	jbe    11ea8f <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x22f>
  11ea5e:	f6 44 24 08 01       	testb  $0x1,0x8(%rsp)
  11ea63:	75 1e                	jne    11ea83 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x223>
  11ea65:	f0 49 83 26 fe       	lock andq $0xfffffffffffffffe,(%r14)
  11ea6a:	eb 17                	jmp    11ea83 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x223>
  11ea6c:	31 c0                	xor    %eax,%eax
  11ea6e:	eb 2b                	jmp    11ea9b <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x23b>
  11ea70:	48 8b 84 24 b0 00 00 	mov    0xb0(%rsp),%rax
  11ea77:	00 
  11ea78:	48 83 f8 08          	cmp    $0x8,%rax
  11ea7c:	4c 8d 44 24 30       	lea    0x30(%rsp),%r8
  11ea81:	76 1d                	jbe    11eaa0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x240>
  11ea83:	48 8b 44 24 30       	mov    0x30(%rsp),%rax
  11ea88:	4c 8b 44 24 38       	mov    0x38(%rsp),%r8
  11ea8d:	eb 11                	jmp    11eaa0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x240>
  11ea8f:	f6 44 24 08 01       	testb  $0x1,0x8(%rsp)
  11ea94:	4c 8d 44 24 30       	lea    0x30(%rsp),%r8
  11ea99:	75 05                	jne    11eaa0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x240>
  11ea9b:	f0 49 83 26 fe       	lock andq $0xfffffffffffffffe,(%r14)
  11eaa0:	48 85 c0             	test   %rax,%rax
  11eaa3:	0f 84 cb 00 00 00    	je     11eb74 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x314>
  11eaa9:	48 c1 e0 04          	shl    $0x4,%rax
  11eaad:	48 8d 50 f0          	lea    -0x10(%rax),%rdx
  11eab1:	89 d6                	mov    %edx,%esi
  11eab3:	c1 ee 04             	shr    $0x4,%esi
  11eab6:	ff c6                	inc    %esi
  11eab8:	4c 89 c1             	mov    %r8,%rcx
  11eabb:	83 e6 03             	and    $0x3,%esi
  11eabe:	74 34                	je     11eaf4 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x294>
  11eac0:	c1 e6 04             	shl    $0x4,%esi
  11eac3:	4c 89 c1             	mov    %r8,%rcx
  11eac6:	66 2e 0f 1f 84 00 00 	cs nopw 0x0(%rax,%rax,1)
  11eacd:	00 00 00 
  11ead0:	48 8b 39             	mov    (%rcx),%rdi
  11ead3:	48 c7 47 10 00 00 00 	movq   $0x0,0x10(%rdi)
  11eada:	00 
  11eadb:	c7 47 20 00 00 00 00 	movl   $0x0,0x20(%rdi)
  11eae2:	48 83 c7 20          	add    $0x20,%rdi
  11eae6:	48 89 79 08          	mov    %rdi,0x8(%rcx)
  11eaea:	48 83 c1 10          	add    $0x10,%rcx
  11eaee:	48 83 c6 f0          	add    $0xfffffffffffffff0,%rsi
  11eaf2:	75 dc                	jne    11ead0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x270>
  11eaf4:	48 83 fa 30          	cmp    $0x30,%rdx
  11eaf8:	72 7a                	jb     11eb74 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x314>
  11eafa:	49 01 c0             	add    %rax,%r8
  11eafd:	0f 1f 00             	nopl   (%rax)
  11eb00:	48 8b 01             	mov    (%rcx),%rax
  11eb03:	48 c7 40 10 00 00 00 	movq   $0x0,0x10(%rax)
  11eb0a:	00 
  11eb0b:	c7 40 20 00 00 00 00 	movl   $0x0,0x20(%rax)
  11eb12:	48 83 c0 20          	add    $0x20,%rax
  11eb16:	48 89 41 08          	mov    %rax,0x8(%rcx)
  11eb1a:	48 8b 41 10          	mov    0x10(%rcx),%rax
  11eb1e:	48 c7 40 10 00 00 00 	movq   $0x0,0x10(%rax)
  11eb25:	00 
  11eb26:	c7 40 20 00 00 00 00 	movl   $0x0,0x20(%rax)
  11eb2d:	48 83 c0 20          	add    $0x20,%rax
  11eb31:	48 89 41 18          	mov    %rax,0x18(%rcx)
  11eb35:	48 8b 41 20          	mov    0x20(%rcx),%rax
  11eb39:	48 c7 40 10 00 00 00 	movq   $0x0,0x10(%rax)
  11eb40:	00 
  11eb41:	c7 40 20 00 00 00 00 	movl   $0x0,0x20(%rax)
  11eb48:	48 83 c0 20          	add    $0x20,%rax
  11eb4c:	48 89 41 28          	mov    %rax,0x28(%rcx)
  11eb50:	48 8b 41 30          	mov    0x30(%rcx),%rax
  11eb54:	48 c7 40 10 00 00 00 	movq   $0x0,0x10(%rax)
  11eb5b:	00 
  11eb5c:	c7 40 20 00 00 00 00 	movl   $0x0,0x20(%rax)
  11eb63:	48 83 c0 20          	add    $0x20,%rax
  11eb67:	48 89 41 38          	mov    %rax,0x38(%rcx)
  11eb6b:	48 83 c1 40          	add    $0x40,%rcx
  11eb6f:	4c 39 c1             	cmp    %r8,%rcx
  11eb72:	75 8c                	jne    11eb00 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x2a0>
  11eb74:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
  11eb7b:	f0 48 0f c1 03       	lock xadd %rax,(%rbx)
  11eb80:	89 c1                	mov    %eax,%ecx
  11eb82:	83 e1 02             	and    $0x2,%ecx
  11eb85:	d1 e9                	shr    $1,%ecx
  11eb87:	48 83 f8 04          	cmp    $0x4,%rax
  11eb8b:	0f 92 c0             	setb   %al
  11eb8e:	08 c8                	or     %cl,%al
  11eb90:	0f 84 f9 01 00 00    	je     11ed8f <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x52f>
  11eb96:	4c 8b 7c 24 30       	mov    0x30(%rsp),%r15
  11eb9b:	48 8b 84 24 a8 00 00 	mov    0xa8(%rsp),%rax
  11eba2:	00 
  11eba3:	48 89 84 24 38 01 00 	mov    %rax,0x138(%rsp)
  11ebaa:	00 
  11ebab:	0f 10 84 24 98 00 00 	movups 0x98(%rsp),%xmm0
  11ebb2:	00 
  11ebb3:	0f 11 84 24 28 01 00 	movups %xmm0,0x128(%rsp)
  11ebba:	00 
  11ebbb:	0f 10 84 24 88 00 00 	movups 0x88(%rsp),%xmm0
  11ebc2:	00 
  11ebc3:	0f 11 84 24 18 01 00 	movups %xmm0,0x118(%rsp)
  11ebca:	00 
  11ebcb:	0f 10 44 24 78       	movups 0x78(%rsp),%xmm0
  11ebd0:	0f 11 84 24 08 01 00 	movups %xmm0,0x108(%rsp)
  11ebd7:	00 
  11ebd8:	0f 10 44 24 68       	movups 0x68(%rsp),%xmm0
  11ebdd:	0f 11 84 24 f8 00 00 	movups %xmm0,0xf8(%rsp)
  11ebe4:	00 
  11ebe5:	0f 10 44 24 58       	movups 0x58(%rsp),%xmm0
  11ebea:	0f 11 84 24 e8 00 00 	movups %xmm0,0xe8(%rsp)
  11ebf1:	00 
  11ebf2:	0f 10 44 24 48       	movups 0x48(%rsp),%xmm0
  11ebf7:	0f 11 84 24 d8 00 00 	movups %xmm0,0xd8(%rsp)
  11ebfe:	00 
  11ebff:	0f 10 44 24 38       	movups 0x38(%rsp),%xmm0
  11ec04:	0f 11 84 24 c8 00 00 	movups %xmm0,0xc8(%rsp)
  11ec0b:	00 
  11ec0c:	4c 8b b4 24 b0 00 00 	mov    0xb0(%rsp),%r14
  11ec13:	00 
  11ec14:	49 83 fe 09          	cmp    $0x9,%r14
  11ec18:	4d 0f 42 fe          	cmovb  %r14,%r15
  11ec1c:	4d 85 ff             	test   %r15,%r15
  11ec1f:	0f 84 0f 01 00 00    	je     11ed34 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x4d4>
  11ec25:	48 8b 84 24 c8 00 00 	mov    0xc8(%rsp),%rax
  11ec2c:	00 
  11ec2d:	49 83 fe 08          	cmp    $0x8,%r14
  11ec31:	48 89 44 24 08       	mov    %rax,0x8(%rsp)
  11ec36:	76 5b                	jbe    11ec93 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x433>
  11ec38:	4c 8d 60 08          	lea    0x8(%rax),%r12
  11ec3c:	48 8b 1d 85 43 14 00 	mov    0x144385(%rip),%rbx        # 262fc8 <syscall@GLIBC_2.2.5>
  11ec43:	4c 8b 2d 86 43 14 00 	mov    0x144386(%rip),%r13        # 262fd0 <__errno_location@GLIBC_2.2.5>
  11ec4a:	eb 1b                	jmp    11ec67 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x407>
  11ec4c:	0f 1f 40 00          	nopl   0x0(%rax)
  11ec50:	48 83 f8 02          	cmp    $0x2,%rax
  11ec54:	0f 83 00 01 00 00    	jae    11ed5a <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x4fa>
  11ec5a:	49 83 c4 10          	add    $0x10,%r12
  11ec5e:	49 ff cf             	dec    %r15
  11ec61:	0f 84 cd 00 00 00    	je     11ed34 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x4d4>
  11ec67:	49 8b 34 24          	mov    (%r12),%rsi
  11ec6b:	bf ca 00 00 00       	mov    $0xca,%edi
  11ec70:	ba 81 00 00 00       	mov    $0x81,%edx
  11ec75:	b9 01 00 00 00       	mov    $0x1,%ecx
  11ec7a:	45 31 c0             	xor    %r8d,%r8d
  11ec7d:	31 c0                	xor    %eax,%eax
  11ec7f:	ff d3                	call   *%rbx
  11ec81:	48 83 f8 ff          	cmp    $0xffffffffffffffff,%rax
  11ec85:	75 c9                	jne    11ec50 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x3f0>
  11ec87:	41 ff d5             	call   *%r13
  11ec8a:	8b 00                	mov    (%rax),%eax
  11ec8c:	83 f8 0e             	cmp    $0xe,%eax
  11ec8f:	74 c9                	je     11ec5a <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x3fa>
  11ec91:	eb 7c                	jmp    11ed0f <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x4af>
  11ec93:	4c 8d a4 24 c8 00 00 	lea    0xc8(%rsp),%r12
  11ec9a:	00 
  11ec9b:	49 f7 df             	neg    %r15
  11ec9e:	41 bd 01 00 00 00    	mov    $0x1,%r13d
  11eca4:	48 8b 2d 1d 43 14 00 	mov    0x14431d(%rip),%rbp        # 262fc8 <syscall@GLIBC_2.2.5>
  11ecab:	48 8b 1d 1e 43 14 00 	mov    0x14431e(%rip),%rbx        # 262fd0 <__errno_location@GLIBC_2.2.5>
  11ecb2:	eb 2a                	jmp    11ecde <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x47e>
  11ecb4:	66 66 66 2e 0f 1f 84 	data16 data16 cs nopw 0x0(%rax,%rax,1)
  11ecbb:	00 00 00 00 00 
  11ecc0:	48 83 f8 02          	cmp    $0x2,%rax
  11ecc4:	0f 83 90 00 00 00    	jae    11ed5a <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x4fa>
  11ecca:	49 83 c4 10          	add    $0x10,%r12
  11ecce:	4b 8d 04 2f          	lea    (%r15,%r13,1),%rax
  11ecd2:	48 ff c0             	inc    %rax
  11ecd5:	49 ff c5             	inc    %r13
  11ecd8:	48 83 f8 01          	cmp    $0x1,%rax
  11ecdc:	74 56                	je     11ed34 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x4d4>
  11ecde:	4c 89 ac 24 48 01 00 	mov    %r13,0x148(%rsp)
  11ece5:	00 
  11ece6:	49 8b 34 24          	mov    (%r12),%rsi
  11ecea:	bf ca 00 00 00       	mov    $0xca,%edi
  11ecef:	ba 81 00 00 00       	mov    $0x81,%edx
  11ecf4:	b9 01 00 00 00       	mov    $0x1,%ecx
  11ecf9:	45 31 c0             	xor    %r8d,%r8d
  11ecfc:	31 c0                	xor    %eax,%eax
  11ecfe:	ff d5                	call   *%rbp
  11ed00:	48 83 f8 ff          	cmp    $0xffffffffffffffff,%rax
  11ed04:	75 ba                	jne    11ecc0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x460>
  11ed06:	ff d3                	call   *%rbx
  11ed08:	8b 00                	mov    (%rax),%eax
  11ed0a:	83 f8 0e             	cmp    $0xe,%eax
  11ed0d:	74 bb                	je     11ecca <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x46a>
  11ed0f:	89 44 24 10          	mov    %eax,0x10(%rsp)
  11ed13:	48 8d 44 24 10       	lea    0x10(%rsp),%rax
  11ed18:	48 89 44 24 18       	mov    %rax,0x18(%rsp)
  11ed1d:	48 8d 15 b4 d7 13 00 	lea    0x13d7b4(%rip),%rdx        # 25c4d8 <anon.cf6f674292e2a017b5d72c6faa48e642.61.llvm.6184456788655724013+0x1600>
  11ed24:	48 8d 3d 72 18 ef ff 	lea    -0x10e78e(%rip),%rdi        # 1059d <anon.69792fb876d220eab60152b786feefbd.194.llvm.2672811731617726288+0xa2>
  11ed2b:	48 8b 05 86 44 14 00 	mov    0x144486(%rip),%rax        # 2631b8 <_DYNAMIC+0x600>
  11ed32:	eb 4a                	jmp    11ed7e <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x51e>
  11ed34:	49 83 fe 09          	cmp    $0x9,%r14
  11ed38:	72 0e                	jb     11ed48 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x4e8>
  11ed3a:	48 8b bc 24 c8 00 00 	mov    0xc8(%rsp),%rdi
  11ed41:	00 
  11ed42:	ff 15 68 40 14 00    	call   *0x144068(%rip)        # 262db0 <free@GLIBC_2.2.5>
  11ed48:	48 81 c4 58 01 00 00 	add    $0x158,%rsp
  11ed4f:	5b                   	pop    %rbx
  11ed50:	41 5c                	pop    %r12
  11ed52:	41 5d                	pop    %r13
  11ed54:	41 5e                	pop    %r14
  11ed56:	41 5f                	pop    %r15
  11ed58:	5d                   	pop    %rbp
  11ed59:	c3                   	ret
  11ed5a:	48 89 44 24 10       	mov    %rax,0x10(%rsp)
  11ed5f:	48 8d 44 24 10       	lea    0x10(%rsp),%rax
  11ed64:	48 89 44 24 18       	mov    %rax,0x18(%rsp)
  11ed69:	48 8d 15 80 d7 13 00 	lea    0x13d780(%rip),%rdx        # 25c4f0 <anon.cf6f674292e2a017b5d72c6faa48e642.61.llvm.6184456788655724013+0x1618>
  11ed70:	48 8d 3d 17 16 ef ff 	lea    -0x10e9e9(%rip),%rdi        # 1038e <anon.3b162292d0e5941fa5cf08b1dab24f24.0.llvm.1329097383378807459+0x20>
  11ed77:	48 8b 05 42 44 14 00 	mov    0x144442(%rip),%rax        # 2631c0 <_DYNAMIC+0x608>
  11ed7e:	48 8d 74 24 18       	lea    0x18(%rsp),%rsi
  11ed83:	48 89 46 08          	mov    %rax,0x8(%rsi)
  11ed87:	ff 15 23 41 14 00    	call   *0x144123(%rip)        # 262eb0 <_DYNAMIC+0x2f8>
  11ed8d:	eb 51                	jmp    11ede0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x580>
  11ed8f:	48 89 df             	mov    %rbx,%rdi
  11ed92:	ff 15 00 44 14 00    	call   *0x144400(%rip)        # 263198 <_DYNAMIC+0x5e0>
  11ed98:	e9 f9 fd ff ff       	jmp    11eb96 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x336>
  11ed9d:	48 8d 15 8c d6 13 00 	lea    0x13d68c(%rip),%rdx        # 25c430 <anon.cf6f674292e2a017b5d72c6faa48e642.61.llvm.6184456788655724013+0x1558>
  11eda4:	ff 15 4e 40 14 00    	call   *0x14404e(%rip)        # 262df8 <_DYNAMIC+0x240>
  11edaa:	eb 34                	jmp    11ede0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x580>
  11edac:	eb 00                	jmp    11edae <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x54e>
  11edae:	48 83 bc 24 b0 00 00 	cmpq   $0x9,0xb0(%rsp)
  11edb5:	00 09 
  11edb7:	72 1c                	jb     11edd5 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x575>
  11edb9:	48 8b 7c 24 38       	mov    0x38(%rsp),%rdi
  11edbe:	eb 0f                	jmp    11edcf <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x56f>
  11edc0:	eb 13                	jmp    11edd5 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x575>
  11edc2:	eb 11                	jmp    11edd5 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x575>
  11edc4:	49 83 fe 09          	cmp    $0x9,%r14
  11edc8:	72 0b                	jb     11edd5 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow+0x575>
  11edca:	48 8b 7c 24 08       	mov    0x8(%rsp),%rdi
  11edcf:	ff 15 db 3f 14 00    	call   *0x143fdb(%rip)        # 262db0 <free@GLIBC_2.2.5>
  11edd5:	48 8d 7c 24 07       	lea    0x7(%rsp),%rdi
  11edda:	ff 15 e8 43 14 00    	call   *0x1443e8(%rip)        # 2631c8 <_DYNAMIC+0x610>
  11ede0:	0f 0b                	ud2
  11ede2:	ff 15 e8 40 14 00    	call   *0x1440e8(%rip)        # 262ed0 <_DYNAMIC+0x318>
