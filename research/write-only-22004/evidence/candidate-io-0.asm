000000000002aaa0 <<nazo_state::journal::Journal>::checkpoint>:
   2aaa0:	55                   	push   %rbp
   2aaa1:	41 57                	push   %r15
   2aaa3:	41 56                	push   %r14
   2aaa5:	41 55                	push   %r13
   2aaa7:	41 54                	push   %r12
   2aaa9:	53                   	push   %rbx
   2aaaa:	48 81 ec 18 02 00 00 	sub    $0x218,%rsp
   2aab1:	80 7f 24 01          	cmpb   $0x1,0x24(%rdi)
   2aab5:	75 28                	jne    2aadf <<nazo_state::journal::Journal>::checkpoint+0x3f>
   2aab7:	48 8d 35 30 3b fe ff 	lea    -0x1c4d0(%rip),%rsi        # e5ee <anon.15c1a4aa8a26a6fba1a0f0fc73037353.7.llvm.1126722311126320017>
   2aabe:	ba 3a 00 00 00       	mov    $0x3a,%edx
   2aac3:	bf 2a 00 00 00       	mov    $0x2a,%edi
   2aac8:	48 81 c4 18 02 00 00 	add    $0x218,%rsp
   2aacf:	5b                   	pop    %rbx
   2aad0:	41 5c                	pop    %r12
   2aad2:	41 5d                	pop    %r13
   2aad4:	41 5e                	pop    %r14
   2aad6:	41 5f                	pop    %r15
   2aad8:	5d                   	pop    %rbp
   2aad9:	ff 25 c9 7b 05 00    	jmp    *0x57bc9(%rip)        # 826a8 <_DYNAMIC+0x5d8>
   2aadf:	49 89 fe             	mov    %rdi,%r14
   2aae2:	48 89 54 24 30       	mov    %rdx,0x30(%rsp)
   2aae7:	48 89 74 24 38       	mov    %rsi,0x38(%rsp)
   2aaec:	c6 47 24 01          	movb   $0x1,0x24(%rdi)
   2aaf0:	4c 8b 67 08          	mov    0x8(%rdi),%r12
   2aaf4:	4c 8b 6f 10          	mov    0x10(%rdi),%r13
   2aaf8:	48 8d 0d d8 3a fe ff 	lea    -0x1c528(%rip),%rcx        # e5d7 <anon.15c1a4aa8a26a6fba1a0f0fc73037353.0.llvm.1126722311126320017+0x27>
   2aaff:	48 8d 7c 24 68       	lea    0x68(%rsp),%rdi
   2ab04:	41 b8 0e 00 00 00    	mov    $0xe,%r8d
   2ab0a:	4c 89 e6             	mov    %r12,%rsi
   2ab0d:	4c 89 ea             	mov    %r13,%rdx
   2ab10:	ff 15 9a 7b 05 00    	call   *0x57b9a(%rip)        # 826b0 <_DYNAMIC+0x5e0>
   2ab16:	48 b8 01 01 00 01 01 	movabs $0x101000101,%rax
   2ab1d:	00 00 00 
   2ab20:	48 89 44 24 48       	mov    %rax,0x48(%rsp)
   2ab25:	48 b8 00 00 00 00 b6 	movabs $0x1b600000000,%rax
   2ab2c:	01 00 00 
   2ab2f:	48 89 44 24 40       	mov    %rax,0x40(%rsp)
   2ab34:	48 8b 5c 24 70       	mov    0x70(%rsp),%rbx
   2ab39:	48 8b 6c 24 78       	mov    0x78(%rsp),%rbp
   2ab3e:	48 81 fd 7f 01 00 00 	cmp    $0x17f,%rbp
   2ab45:	0f 87 9d 01 00 00    	ja     2ace8 <<nazo_state::journal::Journal>::checkpoint+0x248>
   2ab4b:	4c 8d bc 24 98 00 00 	lea    0x98(%rsp),%r15
   2ab52:	00 
   2ab53:	4c 89 ff             	mov    %r15,%rdi
   2ab56:	48 89 de             	mov    %rbx,%rsi
   2ab59:	48 89 ea             	mov    %rbp,%rdx
   2ab5c:	ff 15 86 77 05 00    	call   *0x57786(%rip)        # 822e8 <memcpy@GLIBC_2.14>
   2ab62:	c6 84 2c 98 00 00 00 	movb   $0x0,0x98(%rsp,%rbp,1)
   2ab69:	00 
   2ab6a:	48 8d 55 01          	lea    0x1(%rbp),%rdx
   2ab6e:	48 8d bc 24 80 00 00 	lea    0x80(%rsp),%rdi
   2ab75:	00 
   2ab76:	4c 89 fe             	mov    %r15,%rsi
   2ab79:	ff 15 79 78 05 00    	call   *0x57879(%rip)        # 823f8 <_DYNAMIC+0x328>
   2ab7f:	83 bc 24 80 00 00 00 	cmpl   $0x1,0x80(%rsp)
   2ab86:	01 
   2ab87:	75 16                	jne    2ab9f <<nazo_state::journal::Journal>::checkpoint+0xff>
   2ab89:	48 8d 05 50 68 05 00 	lea    0x56850(%rip),%rax        # 813e0 <anon.69792fb876d220eab60152b786feefbd.78.llvm.2672811731617726288>
   2ab90:	48 89 44 24 20       	mov    %rax,0x20(%rsp)
   2ab95:	c7 44 24 18 01 00 00 	movl   $0x1,0x18(%rsp)
   2ab9c:	00 
   2ab9d:	eb 17                	jmp    2abb6 <<nazo_state::journal::Journal>::checkpoint+0x116>
   2ab9f:	48 8b b4 24 88 00 00 	mov    0x88(%rsp),%rsi
   2aba6:	00 
   2aba7:	48 8d 7c 24 18       	lea    0x18(%rsp),%rdi
   2abac:	48 8d 54 24 40       	lea    0x40(%rsp),%rdx
   2abb1:	e8 ea 6a 04 00       	call   716a0 <<std::sys::fs::unix::File>::open_c>
   2abb6:	80 7c 24 18 00       	cmpb   $0x0,0x18(%rsp)
   2abbb:	74 16                	je     2abd3 <<nazo_state::journal::Journal>::checkpoint+0x133>
   2abbd:	4c 8b 64 24 20       	mov    0x20(%rsp),%r12
   2abc2:	48 83 7c 24 68 00    	cmpq   $0x0,0x68(%rsp)
   2abc8:	0f 85 7b 03 00 00    	jne    2af49 <<nazo_state::journal::Journal>::checkpoint+0x4a9>
   2abce:	e9 7f 03 00 00       	jmp    2af52 <<nazo_state::journal::Journal>::checkpoint+0x4b2>
   2abd3:	48 89 6c 24 50       	mov    %rbp,0x50(%rsp)
   2abd8:	4c 89 6c 24 58       	mov    %r13,0x58(%rsp)
   2abdd:	4c 89 64 24 60       	mov    %r12,0x60(%rsp)
   2abe2:	4c 89 74 24 28       	mov    %r14,0x28(%rsp)
   2abe7:	48 89 5c 24 08       	mov    %rbx,0x8(%rsp)
   2abec:	8b 6c 24 1c          	mov    0x1c(%rsp),%ebp
   2abf0:	89 6c 24 14          	mov    %ebp,0x14(%rsp)
   2abf4:	41 bf 08 00 00 00    	mov    $0x8,%r15d
   2abfa:	4c 8d 2d ff ea fd ff 	lea    -0x21501(%rip),%r13        # 9700 <anon.649ecabb9e332bb1a240e71ce869be46.751.llvm.17552640369805532478+0x30>
   2ac01:	4c 8b 35 b0 7a 05 00 	mov    0x57ab0(%rip),%r14        # 826b8 <write@GLIBC_2.2.5>
   2ac08:	48 8b 1d b9 78 05 00 	mov    0x578b9(%rip),%rbx        # 824c8 <_DYNAMIC+0x3f8>
   2ac0f:	eb 14                	jmp    2ac25 <<nazo_state::journal::Journal>::checkpoint+0x185>
   2ac11:	66 66 66 66 66 66 2e 	data16 data16 data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   2ac18:	0f 1f 84 00 00 00 00 
   2ac1f:	00 
   2ac20:	4d 85 ff             	test   %r15,%r15
   2ac23:	74 71                	je     2ac96 <<nazo_state::journal::Journal>::checkpoint+0x1f6>
   2ac25:	89 ef                	mov    %ebp,%edi
   2ac27:	4c 89 ee             	mov    %r13,%rsi
   2ac2a:	4c 89 fa             	mov    %r15,%rdx
   2ac2d:	41 ff d6             	call   *%r14
   2ac30:	48 83 f8 ff          	cmp    $0xffffffffffffffff,%rax
   2ac34:	74 2a                	je     2ac60 <<nazo_state::journal::Journal>::checkpoint+0x1c0>
   2ac36:	48 85 c0             	test   %rax,%rax
   2ac39:	0f 84 e4 02 00 00    	je     2af23 <<nazo_state::journal::Journal>::checkpoint+0x483>
   2ac3f:	4c 89 f9             	mov    %r15,%rcx
   2ac42:	48 29 c1             	sub    %rax,%rcx
   2ac45:	0f 82 1f 03 00 00    	jb     2af6a <<nazo_state::journal::Journal>::checkpoint+0x4ca>
   2ac4b:	49 01 c5             	add    %rax,%r13
   2ac4e:	49 89 cf             	mov    %rcx,%r15
   2ac51:	eb cd                	jmp    2ac20 <<nazo_state::journal::Journal>::checkpoint+0x180>
   2ac53:	66 66 66 66 2e 0f 1f 	data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   2ac5a:	84 00 00 00 00 00 
   2ac60:	ff 15 5a 7a 05 00    	call   *0x57a5a(%rip)        # 826c0 <__errno_location@GLIBC_2.2.5>
   2ac66:	4c 63 20             	movslq (%rax),%r12
   2ac69:	48 8b 03             	mov    (%rbx),%rax
   2ac6c:	48 8d 0d 55 67 05 00 	lea    0x56755(%rip),%rcx        # 813c8 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2ac73:	48 39 c8             	cmp    %rcx,%rax
   2ac76:	75 12                	jne    2ac8a <<nazo_state::journal::Journal>::checkpoint+0x1ea>
   2ac78:	48 8b 03             	mov    (%rbx),%rax
   2ac7b:	44 89 e7             	mov    %r12d,%edi
   2ac7e:	ff 50 10             	call   *0x10(%rax)
   2ac81:	84 c0                	test   %al,%al
   2ac83:	75 9b                	jne    2ac20 <<nazo_state::journal::Journal>::checkpoint+0x180>
   2ac85:	e9 a2 02 00 00       	jmp    2af2c <<nazo_state::journal::Journal>::checkpoint+0x48c>
   2ac8a:	48 8d 05 37 67 05 00 	lea    0x56737(%rip),%rax        # 813c8 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2ac91:	48 89 03             	mov    %rax,(%rbx)
   2ac94:	eb e2                	jmp    2ac78 <<nazo_state::journal::Journal>::checkpoint+0x1d8>
   2ac96:	4c 8b 6c 24 30       	mov    0x30(%rsp),%r13
   2ac9b:	4c 89 ac 24 98 00 00 	mov    %r13,0x98(%rsp)
   2aca2:	00 
   2aca3:	4c 89 e8             	mov    %r13,%rax
   2aca6:	48 f7 d0             	not    %rax
   2aca9:	48 89 84 24 a0 00 00 	mov    %rax,0xa0(%rsp)
   2acb0:	00 
   2acb1:	4c 8b 3d f0 78 05 00 	mov    0x578f0(%rip),%r15        # 825a8 <_DYNAMIC+0x4d8>
   2acb8:	41 0f b6 07          	movzbl (%r15),%eax
   2acbc:	3c 04                	cmp    $0x4,%al
   2acbe:	4c 8b 64 24 38       	mov    0x38(%rsp),%r12
   2acc3:	77 7a                	ja     2ad3f <<nazo_state::journal::Journal>::checkpoint+0x29f>
   2acc5:	0f b6 c0             	movzbl %al,%eax
   2acc8:	48 8d 0d ad 38 fe ff 	lea    -0x1c753(%rip),%rcx        # e57c <anon.649ecabb9e332bb1a240e71ce869be46.1546.llvm.17552640369805532478+0x2f3>
   2accf:	48 63 04 81          	movslq (%rcx,%rax,4),%rax
   2acd3:	48 01 c8             	add    %rcx,%rax
   2acd6:	ff e0                	jmp    *%rax
   2acd8:	31 ff                	xor    %edi,%edi
   2acda:	4c 89 e6             	mov    %r12,%rsi
   2acdd:	4c 89 ea             	mov    %r13,%rdx
   2ace0:	ff 15 b2 78 05 00    	call   *0x578b2(%rip)        # 82598 <_DYNAMIC+0x4c8>
   2ace6:	eb 65                	jmp    2ad4d <<nazo_state::journal::Journal>::checkpoint+0x2ad>
   2ace8:	48 8d 7c 24 18       	lea    0x18(%rsp),%rdi
   2aced:	48 8d 4c 24 40       	lea    0x40(%rsp),%rcx
   2acf2:	48 89 de             	mov    %rbx,%rsi
   2acf5:	48 89 ea             	mov    %rbp,%rdx
   2acf8:	e8 83 ec 02 00       	call   59980 <std::sys::helpers::small_c_string::run_with_cstr_allocating::<std::sys::fs::unix::File>>
   2acfd:	e9 b4 fe ff ff       	jmp    2abb6 <<nazo_state::journal::Journal>::checkpoint+0x116>
   2ad02:	ff 15 68 78 05 00    	call   *0x57868(%rip)        # 82570 <_DYNAMIC+0x4a0>
   2ad08:	8d 48 02             	lea    0x2(%rax),%ecx
   2ad0b:	41 88 0f             	mov    %cl,(%r15)
   2ad0e:	0f b6 c0             	movzbl %al,%eax
   2ad11:	83 f8 01             	cmp    $0x1,%eax
   2ad14:	7f 14                	jg     2ad2a <<nazo_state::journal::Journal>::checkpoint+0x28a>
   2ad16:	85 c0                	test   %eax,%eax
   2ad18:	74 be                	je     2acd8 <<nazo_state::journal::Journal>::checkpoint+0x238>
   2ad1a:	31 ff                	xor    %edi,%edi
   2ad1c:	4c 89 e6             	mov    %r12,%rsi
   2ad1f:	4c 89 ea             	mov    %r13,%rdx
   2ad22:	ff 15 68 78 05 00    	call   *0x57868(%rip)        # 82590 <_DYNAMIC+0x4c0>
   2ad28:	eb 23                	jmp    2ad4d <<nazo_state::journal::Journal>::checkpoint+0x2ad>
   2ad2a:	83 f8 02             	cmp    $0x2,%eax
   2ad2d:	75 10                	jne    2ad3f <<nazo_state::journal::Journal>::checkpoint+0x29f>
   2ad2f:	31 ff                	xor    %edi,%edi
   2ad31:	4c 89 e6             	mov    %r12,%rsi
   2ad34:	4c 89 ea             	mov    %r13,%rdx
   2ad37:	ff 15 63 78 05 00    	call   *0x57863(%rip)        # 825a0 <_DYNAMIC+0x4d0>
   2ad3d:	eb 0e                	jmp    2ad4d <<nazo_state::journal::Journal>::checkpoint+0x2ad>
   2ad3f:	31 ff                	xor    %edi,%edi
   2ad41:	4c 89 e6             	mov    %r12,%rsi
   2ad44:	4c 89 ea             	mov    %r13,%rdx
   2ad47:	ff 15 3b 78 05 00    	call   *0x5783b(%rip)        # 82588 <_DYNAMIC+0x4b8>
   2ad4d:	89 84 24 a8 00 00 00 	mov    %eax,0xa8(%rsp)
   2ad54:	41 bf 14 00 00 00    	mov    $0x14,%r15d
   2ad5a:	4c 8d ac 24 98 00 00 	lea    0x98(%rsp),%r13
   2ad61:	00 
   2ad62:	eb 11                	jmp    2ad75 <<nazo_state::journal::Journal>::checkpoint+0x2d5>
   2ad64:	66 66 66 2e 0f 1f 84 	data16 data16 cs nopw 0x0(%rax,%rax,1)
   2ad6b:	00 00 00 00 00 
   2ad70:	4d 85 ff             	test   %r15,%r15
   2ad73:	74 71                	je     2ade6 <<nazo_state::journal::Journal>::checkpoint+0x346>
   2ad75:	89 ef                	mov    %ebp,%edi
   2ad77:	4c 89 ee             	mov    %r13,%rsi
   2ad7a:	4c 89 fa             	mov    %r15,%rdx
   2ad7d:	41 ff d6             	call   *%r14
   2ad80:	48 83 f8 ff          	cmp    $0xffffffffffffffff,%rax
   2ad84:	74 2a                	je     2adb0 <<nazo_state::journal::Journal>::checkpoint+0x310>
   2ad86:	48 85 c0             	test   %rax,%rax
   2ad89:	0f 84 94 01 00 00    	je     2af23 <<nazo_state::journal::Journal>::checkpoint+0x483>
   2ad8f:	4c 89 f9             	mov    %r15,%rcx
   2ad92:	48 29 c1             	sub    %rax,%rcx
   2ad95:	0f 82 cf 01 00 00    	jb     2af6a <<nazo_state::journal::Journal>::checkpoint+0x4ca>
   2ad9b:	49 01 c5             	add    %rax,%r13
   2ad9e:	49 89 cf             	mov    %rcx,%r15
   2ada1:	eb cd                	jmp    2ad70 <<nazo_state::journal::Journal>::checkpoint+0x2d0>
   2ada3:	66 66 66 66 2e 0f 1f 	data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   2adaa:	84 00 00 00 00 00 
   2adb0:	ff 15 0a 79 05 00    	call   *0x5790a(%rip)        # 826c0 <__errno_location@GLIBC_2.2.5>
   2adb6:	4c 63 20             	movslq (%rax),%r12
   2adb9:	48 8b 03             	mov    (%rbx),%rax
   2adbc:	48 8d 0d 05 66 05 00 	lea    0x56605(%rip),%rcx        # 813c8 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2adc3:	48 39 c8             	cmp    %rcx,%rax
   2adc6:	75 12                	jne    2adda <<nazo_state::journal::Journal>::checkpoint+0x33a>
   2adc8:	48 8b 03             	mov    (%rbx),%rax
   2adcb:	44 89 e7             	mov    %r12d,%edi
   2adce:	ff 50 10             	call   *0x10(%rax)
   2add1:	84 c0                	test   %al,%al
   2add3:	75 9b                	jne    2ad70 <<nazo_state::journal::Journal>::checkpoint+0x2d0>
   2add5:	e9 52 01 00 00       	jmp    2af2c <<nazo_state::journal::Journal>::checkpoint+0x48c>
   2adda:	48 8d 05 e7 65 05 00 	lea    0x565e7(%rip),%rax        # 813c8 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2ade1:	48 89 03             	mov    %rax,(%rbx)
   2ade4:	eb e2                	jmp    2adc8 <<nazo_state::journal::Journal>::checkpoint+0x328>
   2ade6:	4c 8b 6c 24 30       	mov    0x30(%rsp),%r13
   2adeb:	4d 85 ed             	test   %r13,%r13
   2adee:	4c 8b 7c 24 38       	mov    0x38(%rsp),%r15
   2adf3:	0f 85 c0 00 00 00    	jne    2aeb9 <<nazo_state::journal::Journal>::checkpoint+0x419>
   2adf9:	48 8d 7c 24 14       	lea    0x14(%rsp),%rdi
   2adfe:	ff 15 c4 78 05 00    	call   *0x578c4(%rip)        # 826c8 <_DYNAMIC+0x5f8>
   2ae04:	49 89 c4             	mov    %rax,%r12
   2ae07:	48 85 c0             	test   %rax,%rax
   2ae0a:	0f 85 24 01 00 00    	jne    2af34 <<nazo_state::journal::Journal>::checkpoint+0x494>
   2ae10:	48 8d 0d ce 37 fe ff 	lea    -0x1c832(%rip),%rcx        # e5e5 <anon.15c1a4aa8a26a6fba1a0f0fc73037353.0.llvm.1126722311126320017+0x35>
   2ae17:	48 8d bc 24 98 00 00 	lea    0x98(%rsp),%rdi
   2ae1e:	00 
   2ae1f:	41 b8 09 00 00 00    	mov    $0x9,%r8d
   2ae25:	48 8b 74 24 60       	mov    0x60(%rsp),%rsi
   2ae2a:	48 8b 54 24 58       	mov    0x58(%rsp),%rdx
   2ae2f:	ff 15 7b 78 05 00    	call   *0x5787b(%rip)        # 826b0 <_DYNAMIC+0x5e0>
   2ae35:	48 8d 94 24 98 00 00 	lea    0x98(%rsp),%rdx
   2ae3c:	00 
   2ae3d:	48 8b 7c 24 08       	mov    0x8(%rsp),%rdi
   2ae42:	48 8b 74 24 50       	mov    0x50(%rsp),%rsi
   2ae47:	e8 c4 fa ff ff       	call   2a910 <std::fs::rename::<&std::path::PathBuf, std::path::PathBuf>>
   2ae4c:	49 89 c4             	mov    %rax,%r12
   2ae4f:	48 85 c0             	test   %rax,%rax
   2ae52:	0f 85 dc 00 00 00    	jne    2af34 <<nazo_state::journal::Journal>::checkpoint+0x494>
   2ae58:	48 8b 44 24 28       	mov    0x28(%rsp),%rax
   2ae5d:	48 8d 78 1c          	lea    0x1c(%rax),%rdi
   2ae61:	ff 15 61 78 05 00    	call   *0x57861(%rip)        # 826c8 <_DYNAMIC+0x5f8>
   2ae67:	49 89 c4             	mov    %rax,%r12
   2ae6a:	48 85 c0             	test   %rax,%rax
   2ae6d:	0f 85 c1 00 00 00    	jne    2af34 <<nazo_state::journal::Journal>::checkpoint+0x494>
   2ae73:	48 8b 5c 24 28       	mov    0x28(%rsp),%rbx
   2ae78:	8b 7b 18             	mov    0x18(%rbx),%edi
   2ae7b:	ff 15 4f 78 05 00    	call   *0x5784f(%rip)        # 826d0 <close@GLIBC_2.2.5>
   2ae81:	89 6b 18             	mov    %ebp,0x18(%rbx)
   2ae84:	c6 43 24 00          	movb   $0x0,0x24(%rbx)
   2ae88:	48 83 7c 24 68 00    	cmpq   $0x0,0x68(%rsp)
   2ae8e:	74 0b                	je     2ae9b <<nazo_state::journal::Journal>::checkpoint+0x3fb>
   2ae90:	48 8b 7c 24 08       	mov    0x8(%rsp),%rdi
   2ae95:	ff 15 65 74 05 00    	call   *0x57465(%rip)        # 82300 <free@GLIBC_2.2.5>
   2ae9b:	45 31 e4             	xor    %r12d,%r12d
   2ae9e:	e9 af 00 00 00       	jmp    2af52 <<nazo_state::journal::Journal>::checkpoint+0x4b2>
   2aea3:	66 66 66 66 2e 0f 1f 	data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   2aeaa:	84 00 00 00 00 00 
   2aeb0:	4d 85 ed             	test   %r13,%r13
   2aeb3:	0f 84 40 ff ff ff    	je     2adf9 <<nazo_state::journal::Journal>::checkpoint+0x359>
   2aeb9:	89 ef                	mov    %ebp,%edi
   2aebb:	4c 89 fe             	mov    %r15,%rsi
   2aebe:	4c 89 ea             	mov    %r13,%rdx
   2aec1:	41 ff d6             	call   *%r14
   2aec4:	48 83 f8 ff          	cmp    $0xffffffffffffffff,%rax
   2aec8:	74 26                	je     2aef0 <<nazo_state::journal::Journal>::checkpoint+0x450>
   2aeca:	48 85 c0             	test   %rax,%rax
   2aecd:	74 54                	je     2af23 <<nazo_state::journal::Journal>::checkpoint+0x483>
   2aecf:	4c 89 e9             	mov    %r13,%rcx
   2aed2:	48 29 c1             	sub    %rax,%rcx
   2aed5:	0f 82 8c 00 00 00    	jb     2af67 <<nazo_state::journal::Journal>::checkpoint+0x4c7>
   2aedb:	49 01 c7             	add    %rax,%r15
   2aede:	49 89 cd             	mov    %rcx,%r13
   2aee1:	eb cd                	jmp    2aeb0 <<nazo_state::journal::Journal>::checkpoint+0x410>
   2aee3:	66 66 66 66 2e 0f 1f 	data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   2aeea:	84 00 00 00 00 00 
   2aef0:	ff 15 ca 77 05 00    	call   *0x577ca(%rip)        # 826c0 <__errno_location@GLIBC_2.2.5>
   2aef6:	4c 63 20             	movslq (%rax),%r12
   2aef9:	48 8b 03             	mov    (%rbx),%rax
   2aefc:	48 8d 0d c5 64 05 00 	lea    0x564c5(%rip),%rcx        # 813c8 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2af03:	48 39 c8             	cmp    %rcx,%rax
   2af06:	75 0f                	jne    2af17 <<nazo_state::journal::Journal>::checkpoint+0x477>
   2af08:	48 8b 03             	mov    (%rbx),%rax
   2af0b:	44 89 e7             	mov    %r12d,%edi
   2af0e:	ff 50 10             	call   *0x10(%rax)
   2af11:	84 c0                	test   %al,%al
   2af13:	75 9b                	jne    2aeb0 <<nazo_state::journal::Journal>::checkpoint+0x410>
   2af15:	eb 15                	jmp    2af2c <<nazo_state::journal::Journal>::checkpoint+0x48c>
   2af17:	48 8d 05 aa 64 05 00 	lea    0x564aa(%rip),%rax        # 813c8 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2af1e:	48 89 03             	mov    %rax,(%rbx)
   2af21:	eb e5                	jmp    2af08 <<nazo_state::journal::Journal>::checkpoint+0x468>
   2af23:	4c 8d 25 ee 4f 05 00 	lea    0x54fee(%rip),%r12        # 7ff18 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x3f0>
   2af2a:	eb 08                	jmp    2af34 <<nazo_state::journal::Journal>::checkpoint+0x494>
   2af2c:	49 c1 e4 20          	shl    $0x20,%r12
   2af30:	49 83 cc 02          	or     $0x2,%r12
   2af34:	89 ef                	mov    %ebp,%edi
   2af36:	ff 15 94 77 05 00    	call   *0x57794(%rip)        # 826d0 <close@GLIBC_2.2.5>
   2af3c:	48 8b 5c 24 08       	mov    0x8(%rsp),%rbx
   2af41:	48 83 7c 24 68 00    	cmpq   $0x0,0x68(%rsp)
   2af47:	74 09                	je     2af52 <<nazo_state::journal::Journal>::checkpoint+0x4b2>
   2af49:	48 89 df             	mov    %rbx,%rdi
   2af4c:	ff 15 ae 73 05 00    	call   *0x573ae(%rip)        # 82300 <free@GLIBC_2.2.5>
   2af52:	4c 89 e0             	mov    %r12,%rax
   2af55:	48 81 c4 18 02 00 00 	add    $0x218,%rsp
   2af5c:	5b                   	pop    %rbx
   2af5d:	41 5c                	pop    %r12
   2af5f:	41 5d                	pop    %r13
   2af61:	41 5e                	pop    %r14
   2af63:	41 5f                	pop    %r15
   2af65:	5d                   	pop    %rbp
   2af66:	c3                   	ret
   2af67:	4d 89 ef             	mov    %r13,%r15
   2af6a:	48 8d 0d bf 4f 05 00 	lea    0x54fbf(%rip),%rcx        # 7ff30 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x408>
   2af71:	48 89 c7             	mov    %rax,%rdi
   2af74:	4c 89 fe             	mov    %r15,%rsi
   2af77:	4c 89 fa             	mov    %r15,%rdx
   2af7a:	ff 15 a0 73 05 00    	call   *0x573a0(%rip)        # 82320 <_DYNAMIC+0x250>
   2af80:	0f 0b                	ud2
   2af82:	eb 0e                	jmp    2af92 <<nazo_state::journal::Journal>::checkpoint+0x4f2>
   2af84:	48 89 5c 24 08       	mov    %rbx,0x8(%rsp)
   2af89:	48 89 c3             	mov    %rax,%rbx
   2af8c:	eb 0f                	jmp    2af9d <<nazo_state::journal::Journal>::checkpoint+0x4fd>
   2af8e:	eb 02                	jmp    2af92 <<nazo_state::journal::Journal>::checkpoint+0x4f2>
   2af90:	eb 00                	jmp    2af92 <<nazo_state::journal::Journal>::checkpoint+0x4f2>
   2af92:	48 89 c3             	mov    %rax,%rbx
   2af95:	89 ef                	mov    %ebp,%edi
   2af97:	ff 15 33 77 05 00    	call   *0x57733(%rip)        # 826d0 <close@GLIBC_2.2.5>
   2af9d:	48 83 7c 24 68 00    	cmpq   $0x0,0x68(%rsp)
   2afa3:	48 8b 7c 24 08       	mov    0x8(%rsp),%rdi
   2afa8:	74 06                	je     2afb0 <<nazo_state::journal::Journal>::checkpoint+0x510>
   2afaa:	ff 15 50 73 05 00    	call   *0x57350(%rip)        # 82300 <free@GLIBC_2.2.5>
   2afb0:	48 89 df             	mov    %rbx,%rdi
   2afb3:	e8 08 35 05 00       	call   7e4c0 <_Unwind_Resume@plt>
   2afb8:	cc                   	int3
   2afb9:	cc                   	int3
   2afba:	cc                   	int3
   2afbb:	cc                   	int3
   2afbc:	cc                   	int3
   2afbd:	cc                   	int3
   2afbe:	cc                   	int3
   2afbf:	cc                   	int3

