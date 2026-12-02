
/root/phase2-93/research/phase2/harness/target/release/phase2-interface:     file format elf64-x86-64


Disassembly of section .text:

0000000000149a10 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>>:
  149a10:	55                   	push   %rbp
  149a11:	41 57                	push   %r15
  149a13:	41 56                	push   %r14
  149a15:	41 55                	push   %r13
  149a17:	41 54                	push   %r12
  149a19:	53                   	push   %rbx
  149a1a:	48 83 ec 18          	sub    $0x18,%rsp
  149a1e:	4c 89 4c 24 10       	mov    %r9,0x10(%rsp)
  149a23:	4d 89 c7             	mov    %r8,%r15
  149a26:	49 89 cc             	mov    %rcx,%r12
  149a29:	49 89 d5             	mov    %rdx,%r13
  149a2c:	48 89 fb             	mov    %rdi,%rbx
  149a2f:	48 83 7e 28 00       	cmpq   $0x0,0x28(%rsi)
  149a34:	0f 84 d1 00 00 00    	je     149b0b <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0xfb>
  149a3a:	0f b6 86 85 00 00 00 	movzbl 0x85(%rsi),%eax
  149a41:	83 f8 05             	cmp    $0x5,%eax
  149a44:	0f 87 c1 00 00 00    	ja     149b0b <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0xfb>
  149a4a:	b9 36 00 00 00       	mov    $0x36,%ecx
  149a4f:	0f a3 c1             	bt     %eax,%ecx
  149a52:	0f 83 b3 00 00 00    	jae    149b0b <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0xfb>
  149a58:	48 8b be 88 00 00 00 	mov    0x88(%rsi),%rdi
  149a5f:	ba 10 00 00 00       	mov    $0x10,%edx
  149a64:	4c 89 ee             	mov    %r13,%rsi
  149a67:	e8 d4 c1 f5 ff       	call   a5c40 <<kevy_embedded::store::Store>::shard_for>
  149a6c:	4c 8b 30             	mov    (%rax),%r14
  149a6f:	49 8d 6e 10          	lea    0x10(%r14),%rbp
  149a73:	b9 ff ff ff 3f       	mov    $0x3fffffff,%ecx
  149a78:	31 c0                	xor    %eax,%eax
  149a7a:	f0 41 0f b1 4e 10    	lock cmpxchg %ecx,0x10(%r14)
  149a80:	0f 85 0e 01 00 00    	jne    149b94 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x184>
  149a86:	48 89 6c 24 08       	mov    %rbp,0x8(%rsp)
  149a8b:	48 8b 05 be 8b 07 00 	mov    0x78bbe(%rip),%rax        # 1c2650 <_DYNAMIC+0x978>
  149a92:	48 8b 00             	mov    (%rax),%rax
  149a95:	48 d1 e0             	shl    $1,%rax
  149a98:	48 85 c0             	test   %rax,%rax
  149a9b:	0f 85 01 01 00 00    	jne    149ba2 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x192>
  149aa1:	31 ed                	xor    %ebp,%ebp
  149aa3:	41 0f b6 46 18       	movzbl 0x18(%r14),%eax
  149aa8:	49 8d 7e 20          	lea    0x20(%r14),%rdi
  149aac:	4c 89 ee             	mov    %r13,%rsi
  149aaf:	4c 89 e2             	mov    %r12,%rdx
  149ab2:	4c 89 f9             	mov    %r15,%rcx
  149ab5:	4c 8b 44 24 10       	mov    0x10(%rsp),%r8
  149aba:	e8 a1 12 00 00       	call   14ad60 <<kevy_store::Store>::get_shared_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>>
  149abf:	24 01                	and    $0x1,%al
  149ac1:	fe c8                	dec    %al
  149ac3:	88 03                	mov    %al,(%rbx)
  149ac5:	88 53 01             	mov    %dl,0x1(%rbx)
  149ac8:	40 84 ed             	test   %bpl,%bpl
  149acb:	75 1d                	jne    149aea <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0xda>
  149acd:	48 b8 ff ff ff ff ff 	movabs $0x7fffffffffffffff,%rax
  149ad4:	ff ff 7f 
  149ad7:	48 8b 0d 72 8b 07 00 	mov    0x78b72(%rip),%rcx        # 1c2650 <_DYNAMIC+0x978>
  149ade:	48 8b 09             	mov    (%rcx),%rcx
  149ae1:	48 85 c1             	test   %rax,%rcx
  149ae4:	0f 85 e0 00 00 00    	jne    149bca <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x1ba>
  149aea:	be 01 00 00 c0       	mov    $0xc0000001,%esi
  149aef:	48 8b 7c 24 08       	mov    0x8(%rsp),%rdi
  149af4:	f0 0f c1 37          	lock xadd %esi,(%rdi)
  149af8:	81 c6 01 00 00 c0    	add    $0xc0000001,%esi
  149afe:	81 fe 00 00 00 40    	cmp    $0x40000000,%esi
  149b04:	72 74                	jb     149b7a <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x16a>
  149b06:	e9 ab 00 00 00       	jmp    149bb6 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x1a6>
  149b0b:	48 8b be 88 00 00 00 	mov    0x88(%rsi),%rdi
  149b12:	ba 10 00 00 00       	mov    $0x10,%edx
  149b17:	4c 89 ee             	mov    %r13,%rsi
  149b1a:	e8 21 c1 f5 ff       	call   a5c40 <<kevy_embedded::store::Store>::shard_for>
  149b1f:	4c 8b 30             	mov    (%rax),%r14
  149b22:	49 8d 6e 10          	lea    0x10(%r14),%rbp
  149b26:	41 8b 46 10          	mov    0x10(%r14),%eax
  149b2a:	3d fd ff ff 3f       	cmp    $0x3ffffffd,%eax
  149b2f:	77 58                	ja     149b89 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x179>
  149b31:	8d 48 01             	lea    0x1(%rax),%ecx
  149b34:	f0 0f b1 4d 00       	lock cmpxchg %ecx,0x0(%rbp)
  149b39:	75 4e                	jne    149b89 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x179>
  149b3b:	41 0f b6 46 18       	movzbl 0x18(%r14),%eax
  149b40:	49 83 c6 20          	add    $0x20,%r14
  149b44:	4c 89 f7             	mov    %r14,%rdi
  149b47:	4c 89 ee             	mov    %r13,%rsi
  149b4a:	4c 89 e2             	mov    %r12,%rdx
  149b4d:	4c 89 f9             	mov    %r15,%rcx
  149b50:	4c 8b 44 24 10       	mov    0x10(%rsp),%r8
  149b55:	e8 06 12 00 00       	call   14ad60 <<kevy_store::Store>::get_shared_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>>
  149b5a:	24 01                	and    $0x1,%al
  149b5c:	fe c8                	dec    %al
  149b5e:	88 03                	mov    %al,(%rbx)
  149b60:	88 53 01             	mov    %dl,0x1(%rbx)
  149b63:	be ff ff ff ff       	mov    $0xffffffff,%esi
  149b68:	f0 0f c1 75 00       	lock xadd %esi,0x0(%rbp)
  149b6d:	ff ce                	dec    %esi
  149b6f:	89 f0                	mov    %esi,%eax
  149b71:	25 ff ff ff bf       	and    $0xbfffffff,%eax
  149b76:	f7 d8                	neg    %eax
  149b78:	70 39                	jo     149bb3 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x1a3>
  149b7a:	48 83 c4 18          	add    $0x18,%rsp
  149b7e:	5b                   	pop    %rbx
  149b7f:	41 5c                	pop    %r12
  149b81:	41 5d                	pop    %r13
  149b83:	41 5e                	pop    %r14
  149b85:	41 5f                	pop    %r15
  149b87:	5d                   	pop    %rbp
  149b88:	c3                   	ret
  149b89:	48 89 ef             	mov    %rbp,%rdi
  149b8c:	ff 15 fe 8e 07 00    	call   *0x78efe(%rip)        # 1c2a90 <_DYNAMIC+0xdb8>
  149b92:	eb a7                	jmp    149b3b <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x12b>
  149b94:	48 89 ef             	mov    %rbp,%rdi
  149b97:	ff 15 73 8e 07 00    	call   *0x78e73(%rip)        # 1c2a10 <_DYNAMIC+0xd38>
  149b9d:	e9 e4 fe ff ff       	jmp    149a86 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x76>
  149ba2:	ff 15 c8 8a 07 00    	call   *0x78ac8(%rip)        # 1c2670 <_DYNAMIC+0x998>
  149ba8:	89 c5                	mov    %eax,%ebp
  149baa:	40 80 f5 01          	xor    $0x1,%bpl
  149bae:	e9 f0 fe ff ff       	jmp    149aa3 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x93>
  149bb3:	48 89 ef             	mov    %rbp,%rdi
  149bb6:	48 83 c4 18          	add    $0x18,%rsp
  149bba:	5b                   	pop    %rbx
  149bbb:	41 5c                	pop    %r12
  149bbd:	41 5d                	pop    %r13
  149bbf:	41 5e                	pop    %r14
  149bc1:	41 5f                	pop    %r15
  149bc3:	5d                   	pop    %rbp
  149bc4:	ff 25 0e 8b 07 00    	jmp    *0x78b0e(%rip)        # 1c26d8 <_DYNAMIC+0xa00>
  149bca:	ff 15 a0 8a 07 00    	call   *0x78aa0(%rip)        # 1c2670 <_DYNAMIC+0x998>
  149bd0:	84 c0                	test   %al,%al
  149bd2:	0f 85 12 ff ff ff    	jne    149aea <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0xda>
  149bd8:	41 c6 46 18 01       	movb   $0x1,0x18(%r14)
  149bdd:	e9 08 ff ff ff       	jmp    149aea <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0xda>
  149be2:	48 89 c3             	mov    %rax,%rbx
  149be5:	be ff ff ff ff       	mov    $0xffffffff,%esi
  149bea:	f0 0f c1 75 00       	lock xadd %esi,0x0(%rbp)
  149bef:	ff ce                	dec    %esi
  149bf1:	89 f0                	mov    %esi,%eax
  149bf3:	25 ff ff ff bf       	and    $0xbfffffff,%eax
  149bf8:	f7 d8                	neg    %eax
  149bfa:	71 1c                	jno    149c18 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x208>
  149bfc:	48 89 ef             	mov    %rbp,%rdi
  149bff:	ff 15 d3 8a 07 00    	call   *0x78ad3(%rip)        # 1c26d8 <_DYNAMIC+0xa00>
  149c05:	eb 11                	jmp    149c18 <<kevy_embedded::store::Store>::get_with::<bool, <phase2_interface::adapter::Api>::apply::{closure#0}>+0x208>
  149c07:	48 89 c3             	mov    %rax,%rbx
  149c0a:	40 0f b6 f5          	movzbl %bpl,%esi
  149c0e:	48 8b 7c 24 08       	mov    0x8(%rsp),%rdi
  149c13:	e8 28 78 00 00       	call   151440 <core::ptr::drop_glue::<std::sync::poison::rwlock::RwLockWriteGuard<kevy_embedded::store_inner::Inner>>>
  149c18:	48 89 df             	mov    %rbx,%rdi
  149c1b:	e8 00 ec 06 00       	call   1b8820 <_Unwind_Resume@plt>
  149c20:	ff 15 ca 83 07 00    	call   *0x783ca(%rip)        # 1c1ff0 <_DYNAMIC+0x318>
