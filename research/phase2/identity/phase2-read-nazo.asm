
/root/phase2-93/research/phase2/harness/target/release/phase2-interface:     file format elf64-x86-64


Disassembly of section .text:

000000000014c8d0 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>>:
  14c8d0:	55                   	push   %rbp
  14c8d1:	41 57                	push   %r15
  14c8d3:	41 56                	push   %r14
  14c8d5:	41 55                	push   %r13
  14c8d7:	41 54                	push   %r12
  14c8d9:	53                   	push   %rbx
  14c8da:	50                   	push   %rax
  14c8db:	49 89 cf             	mov    %rcx,%r15
  14c8de:	49 89 d6             	mov    %rdx,%r14
  14c8e1:	49 89 f5             	mov    %rsi,%r13
  14c8e4:	48 89 fb             	mov    %rdi,%rbx
  14c8e7:	48 8b 3f             	mov    (%rdi),%rdi
  14c8ea:	48 8b 73 08          	mov    0x8(%rbx),%rsi
  14c8ee:	4c 89 ea             	mov    %r13,%rdx
  14c8f1:	e8 ca c4 00 00       	call   158dc0 <<std::hash::random::RandomState as core::hash::BuildHasher>::hash_one::<&[u8; 16]>>
  14c8f6:	49 89 c4             	mov    %rax,%r12
  14c8f9:	48 89 c7             	mov    %rax,%rdi
  14c8fc:	48 c1 ef 20          	shr    $0x20,%rdi
  14c900:	48 8b 43 18          	mov    0x18(%rbx),%rax
  14c904:	8d 48 ff             	lea    -0x1(%rax),%ecx
  14c907:	21 cf                	and    %ecx,%edi
  14c909:	48 85 c0             	test   %rax,%rax
  14c90c:	0f 84 87 01 00 00    	je     14ca99 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x1c9>
  14c912:	48 8b 43 10          	mov    0x10(%rbx),%rax
  14c916:	48 c1 e7 07          	shl    $0x7,%rdi
  14c91a:	48 8d 1c 38          	lea    (%rax,%rdi,1),%rbx
  14c91e:	48 8b 04 38          	mov    (%rax,%rdi,1),%rax
  14c922:	89 c1                	mov    %eax,%ecx
  14c924:	83 e1 08             	and    $0x8,%ecx
  14c927:	c1 e9 03             	shr    $0x3,%ecx
  14c92a:	48 83 f8 f0          	cmp    $0xfffffffffffffff0,%rax
  14c92e:	0f 93 c2             	setae  %dl
  14c931:	08 ca                	or     %cl,%dl
  14c933:	74 0a                	je     14c93f <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x6f>
  14c935:	48 89 df             	mov    %rbx,%rdi
  14c938:	e8 d3 7d 01 00       	call   164710 <<parking_lot::raw_rwlock::RawRwLock>::lock_shared_slow>
  14c93d:	eb 0b                	jmp    14c94a <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x7a>
  14c93f:	48 8d 48 10          	lea    0x10(%rax),%rcx
  14c943:	f0 48 0f b1 0b       	lock cmpxchg %rcx,(%rbx)
  14c948:	75 eb                	jne    14c935 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x65>
  14c94a:	4c 89 e2             	mov    %r12,%rdx
  14c94d:	48 c1 ea 39          	shr    $0x39,%rdx
  14c951:	48 8b 43 08          	mov    0x8(%rbx),%rax
  14c955:	48 8b 4b 10          	mov    0x10(%rbx),%rcx
  14c959:	66 0f 6e c2          	movd   %edx,%xmm0
  14c95d:	66 0f 60 c0          	punpcklbw %xmm0,%xmm0
  14c961:	f2 0f 70 c0 00       	pshuflw $0x0,%xmm0,%xmm0
  14c966:	66 0f 70 c0 44       	pshufd $0x44,%xmm0,%xmm0
  14c96b:	49 8b 55 00          	mov    0x0(%r13),%rdx
  14c96f:	49 8b 75 08          	mov    0x8(%r13),%rsi
  14c973:	31 ff                	xor    %edi,%edi
  14c975:	66 0f 76 c9          	pcmpeqd %xmm1,%xmm1
  14c979:	49 21 cc             	and    %rcx,%r12
  14c97c:	f3 42 0f 6f 14 20    	movdqu (%rax,%r12,1),%xmm2
  14c982:	66 0f 6f da          	movdqa %xmm2,%xmm3
  14c986:	66 0f 74 d8          	pcmpeqb %xmm0,%xmm3
  14c98a:	66 44 0f d7 c3       	pmovmskb %xmm3,%r8d
  14c98f:	45 85 c0             	test   %r8d,%r8d
  14c992:	74 3c                	je     14c9d0 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x100>
  14c994:	f3 45 0f bc c8       	tzcnt  %r8d,%r9d
  14c999:	4d 01 e1             	add    %r12,%r9
  14c99c:	49 21 c9             	and    %rcx,%r9
  14c99f:	49 c1 e1 06          	shl    $0x6,%r9
  14c9a3:	49 89 c5             	mov    %rax,%r13
  14c9a6:	4d 29 cd             	sub    %r9,%r13
  14c9a9:	4d 8b 4d f8          	mov    -0x8(%r13),%r9
  14c9ad:	49 31 f1             	xor    %rsi,%r9
  14c9b0:	4d 8b 55 f0          	mov    -0x10(%r13),%r10
  14c9b4:	49 31 d2             	xor    %rdx,%r10
  14c9b7:	4d 09 ca             	or     %r9,%r10
  14c9ba:	74 2f                	je     14c9eb <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x11b>
  14c9bc:	45 8d 48 ff          	lea    -0x1(%r8),%r9d
  14c9c0:	66 45 21 c1          	and    %r8w,%r9w
  14c9c4:	45 89 c8             	mov    %r9d,%r8d
  14c9c7:	75 cb                	jne    14c994 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0xc4>
  14c9c9:	0f 1f 80 00 00 00 00 	nopl   0x0(%rax)
  14c9d0:	66 0f 74 d1          	pcmpeqb %xmm1,%xmm2
  14c9d4:	66 44 0f d7 c2       	pmovmskb %xmm2,%r8d
  14c9d9:	45 85 c0             	test   %r8d,%r8d
  14c9dc:	75 70                	jne    14ca4e <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x17e>
  14c9de:	49 01 fc             	add    %rdi,%r12
  14c9e1:	49 83 c4 10          	add    $0x10,%r12
  14c9e5:	48 83 c7 10          	add    $0x10,%rdi
  14c9e9:	eb 8e                	jmp    14c979 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0xa9>
  14c9eb:	41 8b 6d e0          	mov    -0x20(%r13),%ebp
  14c9ef:	83 fd ff             	cmp    $0xffffffff,%ebp
  14c9f2:	74 1e                	je     14ca12 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x142>
  14c9f4:	4d 8b 65 d8          	mov    -0x28(%r13),%r12
  14c9f8:	bf 01 00 00 00       	mov    $0x1,%edi
  14c9fd:	e8 ce 51 04 00       	call   191bd0 <<std::sys::pal::unix::time::Timespec>::now>
  14ca02:	4c 39 e0             	cmp    %r12,%rax
  14ca05:	75 06                	jne    14ca0d <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x13d>
  14ca07:	39 ea                	cmp    %ebp,%edx
  14ca09:	72 07                	jb     14ca12 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x142>
  14ca0b:	eb 41                	jmp    14ca4e <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x17e>
  14ca0d:	4c 39 e0             	cmp    %r12,%rax
  14ca10:	7d 3c                	jge    14ca4e <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x17e>
  14ca12:	49 8b 55 d0          	mov    -0x30(%r13),%rdx
  14ca16:	49 3b 17             	cmp    (%r15),%rdx
  14ca19:	75 33                	jne    14ca4e <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x17e>
  14ca1b:	48 83 fa 0f          	cmp    $0xf,%rdx
  14ca1f:	76 62                	jbe    14ca83 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x1b3>
  14ca21:	49 8b 45 c8          	mov    -0x38(%r13),%rax
  14ca25:	49 8b 0e             	mov    (%r14),%rcx
  14ca28:	48 33 08             	xor    (%rax),%rcx
  14ca2b:	49 8b 76 08          	mov    0x8(%r14),%rsi
  14ca2f:	48 33 70 08          	xor    0x8(%rax),%rsi
  14ca33:	48 09 ce             	or     %rcx,%rsi
  14ca36:	75 16                	jne    14ca4e <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x17e>
  14ca38:	48 83 fa 10          	cmp    $0x10,%rdx
  14ca3c:	74 6a                	je     14caa8 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x1d8>
  14ca3e:	80 78 10 02          	cmpb   $0x2,0x10(%rax)
  14ca42:	73 0a                	jae    14ca4e <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x17e>
  14ca44:	80 7c 10 ff 6e       	cmpb   $0x6e,-0x1(%rax,%rdx,1)
  14ca49:	0f 94 c0             	sete   %al
  14ca4c:	eb 02                	jmp    14ca50 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x180>
  14ca4e:	31 c0                	xor    %eax,%eax
  14ca50:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
  14ca57:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
  14ca5c:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
  14ca60:	48 83 f9 12          	cmp    $0x12,%rcx
  14ca64:	74 0f                	je     14ca75 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x1a5>
  14ca66:	48 83 c4 08          	add    $0x8,%rsp
  14ca6a:	5b                   	pop    %rbx
  14ca6b:	41 5c                	pop    %r12
  14ca6d:	41 5d                	pop    %r13
  14ca6f:	41 5e                	pop    %r14
  14ca71:	41 5f                	pop    %r15
  14ca73:	5d                   	pop    %rbp
  14ca74:	c3                   	ret
  14ca75:	48 89 df             	mov    %rbx,%rdi
  14ca78:	89 c3                	mov    %eax,%ebx
  14ca7a:	e8 21 81 01 00       	call   164ba0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
  14ca7f:	89 d8                	mov    %ebx,%eax
  14ca81:	eb e3                	jmp    14ca66 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x196>
  14ca83:	48 8d 0d 2e 34 07 00 	lea    0x7342e(%rip),%rcx        # 1bfeb8 <anon.61d522d6611067b3308c0a8d9de90b2b.12.llvm.6896724743091035559+0x1730>
  14ca8a:	be 10 00 00 00       	mov    $0x10,%esi
  14ca8f:	31 ff                	xor    %edi,%edi
  14ca91:	ff 15 a1 54 07 00    	call   *0x754a1(%rip)        # 1c1f38 <_DYNAMIC+0x260>
  14ca97:	eb 26                	jmp    14cabf <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x1ef>
  14ca99:	48 8d 15 60 1f 07 00 	lea    0x71f60(%rip),%rdx        # 1bea00 <anon.61d522d6611067b3308c0a8d9de90b2b.12.llvm.6896724743091035559+0x278>
  14caa0:	31 f6                	xor    %esi,%esi
  14caa2:	ff 15 48 54 07 00    	call   *0x75448(%rip)        # 1c1ef0 <_DYNAMIC+0x218>
  14caa8:	48 8d 15 21 34 07 00 	lea    0x73421(%rip),%rdx        # 1bfed0 <anon.61d522d6611067b3308c0a8d9de90b2b.12.llvm.6896724743091035559+0x1748>
  14caaf:	bf 10 00 00 00       	mov    $0x10,%edi
  14cab4:	be 10 00 00 00       	mov    $0x10,%esi
  14cab9:	ff 15 31 54 07 00    	call   *0x75431(%rip)        # 1c1ef0 <_DYNAMIC+0x218>
  14cabf:	0f 0b                	ud2
  14cac1:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
  14cac8:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
  14cacd:	49 89 c6             	mov    %rax,%r14
  14cad0:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
  14cad4:	48 83 f9 12          	cmp    $0x12,%rcx
  14cad8:	74 08                	je     14cae2 <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x212>
  14cada:	4c 89 f7             	mov    %r14,%rdi
  14cadd:	e8 3e bd 06 00       	call   1b8820 <_Unwind_Resume@plt>
  14cae2:	48 89 df             	mov    %rbx,%rdi
  14cae5:	e8 b6 80 01 00       	call   164ba0 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
  14caea:	eb ee                	jmp    14cada <<nazo_state::store::Store<[u8; 16], alloc::vec::Vec<u8>>>::read::<[u8; 16], bool, <phase2_interface::adapter::Api>::apply::{closure#4}>+0x20a>
  14caec:	ff 15 fe 54 07 00    	call   *0x754fe(%rip)        # 1c1ff0 <_DYNAMIC+0x318>
