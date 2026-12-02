000000000002a980 <<nazo_state::journal::Journal>::checkpoint>:
   2a980:	55                   	push   %rbp
   2a981:	41 57                	push   %r15
   2a983:	41 56                	push   %r14
   2a985:	41 55                	push   %r13
   2a987:	41 54                	push   %r12
   2a989:	53                   	push   %rbx
   2a98a:	48 81 ec 18 02 00 00 	sub    $0x218,%rsp
   2a991:	80 7f 24 01          	cmpb   $0x1,0x24(%rdi)
   2a995:	75 28                	jne    2a9bf <<nazo_state::journal::Journal>::checkpoint+0x3f>
   2a997:	48 8d 35 10 3c fe ff 	lea    -0x1c3f0(%rip),%rsi        # e5ae <anon.aedcc3758fbbb383a7630c3219cfb9a6.7.llvm.6988696933532632116>
   2a99e:	ba 3a 00 00 00       	mov    $0x3a,%edx
   2a9a3:	bf 2a 00 00 00       	mov    $0x2a,%edi
   2a9a8:	48 81 c4 18 02 00 00 	add    $0x218,%rsp
   2a9af:	5b                   	pop    %rbx
   2a9b0:	41 5c                	pop    %r12
   2a9b2:	41 5d                	pop    %r13
   2a9b4:	41 5e                	pop    %r14
   2a9b6:	41 5f                	pop    %r15
   2a9b8:	5d                   	pop    %rbp
   2a9b9:	ff 25 61 77 05 00    	jmp    *0x57761(%rip)        # 82120 <_DYNAMIC+0x5d8>
   2a9bf:	49 89 ff             	mov    %rdi,%r15
   2a9c2:	48 89 74 24 58       	mov    %rsi,0x58(%rsp)
   2a9c7:	48 89 54 24 60       	mov    %rdx,0x60(%rsp)
   2a9cc:	c6 47 24 01          	movb   $0x1,0x24(%rdi)
   2a9d0:	4c 8b 67 08          	mov    0x8(%rdi),%r12
   2a9d4:	4c 8b 6f 10          	mov    0x10(%rdi),%r13
   2a9d8:	48 8d 0d b8 3b fe ff 	lea    -0x1c448(%rip),%rcx        # e597 <anon.aedcc3758fbbb383a7630c3219cfb9a6.0.llvm.6988696933532632116+0x27>
   2a9df:	48 8d 7c 24 68       	lea    0x68(%rsp),%rdi
   2a9e4:	41 b8 0e 00 00 00    	mov    $0xe,%r8d
   2a9ea:	4c 89 e6             	mov    %r12,%rsi
   2a9ed:	4c 89 ea             	mov    %r13,%rdx
   2a9f0:	ff 15 32 77 05 00    	call   *0x57732(%rip)        # 82128 <_DYNAMIC+0x5e0>
   2a9f6:	48 b8 01 01 00 01 01 	movabs $0x101000101,%rax
   2a9fd:	00 00 00 
   2aa00:	48 89 44 24 38       	mov    %rax,0x38(%rsp)
   2aa05:	48 b8 00 00 00 00 b6 	movabs $0x1b600000000,%rax
   2aa0c:	01 00 00 
   2aa0f:	48 89 44 24 30       	mov    %rax,0x30(%rsp)
   2aa14:	4c 8b 74 24 70       	mov    0x70(%rsp),%r14
   2aa19:	48 8b 6c 24 78       	mov    0x78(%rsp),%rbp
   2aa1e:	48 81 fd 7f 01 00 00 	cmp    $0x17f,%rbp
   2aa25:	0f 87 b0 02 00 00    	ja     2acdb <<nazo_state::journal::Journal>::checkpoint+0x35b>
   2aa2b:	48 8d 9c 24 98 00 00 	lea    0x98(%rsp),%rbx
   2aa32:	00 
   2aa33:	48 89 df             	mov    %rbx,%rdi
   2aa36:	4c 89 f6             	mov    %r14,%rsi
   2aa39:	48 89 ea             	mov    %rbp,%rdx
   2aa3c:	ff 15 1e 73 05 00    	call   *0x5731e(%rip)        # 81d60 <memcpy@GLIBC_2.14>
   2aa42:	c6 84 2c 98 00 00 00 	movb   $0x0,0x98(%rsp,%rbp,1)
   2aa49:	00 
   2aa4a:	48 8d 55 01          	lea    0x1(%rbp),%rdx
   2aa4e:	48 8d bc 24 80 00 00 	lea    0x80(%rsp),%rdi
   2aa55:	00 
   2aa56:	48 89 de             	mov    %rbx,%rsi
   2aa59:	ff 15 11 74 05 00    	call   *0x57411(%rip)        # 81e70 <_DYNAMIC+0x328>
   2aa5f:	83 bc 24 80 00 00 00 	cmpl   $0x1,0x80(%rsp)
   2aa66:	01 
   2aa67:	75 16                	jne    2aa7f <<nazo_state::journal::Journal>::checkpoint+0xff>
   2aa69:	48 8d 05 e8 63 05 00 	lea    0x563e8(%rip),%rax        # 80e58 <anon.69792fb876d220eab60152b786feefbd.78.llvm.2672811731617726288>
   2aa70:	48 89 44 24 20       	mov    %rax,0x20(%rsp)
   2aa75:	c7 44 24 18 01 00 00 	movl   $0x1,0x18(%rsp)
   2aa7c:	00 
   2aa7d:	eb 17                	jmp    2aa96 <<nazo_state::journal::Journal>::checkpoint+0x116>
   2aa7f:	48 8b b4 24 88 00 00 	mov    0x88(%rsp),%rsi
   2aa86:	00 
   2aa87:	48 8d 7c 24 18       	lea    0x18(%rsp),%rdi
   2aa8c:	48 8d 54 24 30       	lea    0x30(%rsp),%rdx
   2aa91:	e8 3a 67 04 00       	call   711d0 <<std::sys::fs::unix::File>::open_c>
   2aa96:	80 7c 24 18 00       	cmpb   $0x0,0x18(%rsp)
   2aa9b:	74 16                	je     2aab3 <<nazo_state::journal::Journal>::checkpoint+0x133>
   2aa9d:	4c 8b 64 24 20       	mov    0x20(%rsp),%r12
   2aaa2:	48 83 7c 24 68 00    	cmpq   $0x0,0x68(%rsp)
   2aaa8:	0f 85 5a 01 00 00    	jne    2ac08 <<nazo_state::journal::Journal>::checkpoint+0x288>
   2aaae:	e9 5e 01 00 00       	jmp    2ac11 <<nazo_state::journal::Journal>::checkpoint+0x291>
   2aab3:	48 89 6c 24 40       	mov    %rbp,0x40(%rsp)
   2aab8:	4c 89 6c 24 48       	mov    %r13,0x48(%rsp)
   2aabd:	4c 89 64 24 50       	mov    %r12,0x50(%rsp)
   2aac2:	4c 89 7c 24 28       	mov    %r15,0x28(%rsp)
   2aac7:	4c 89 74 24 08       	mov    %r14,0x8(%rsp)
   2aacc:	8b 6c 24 1c          	mov    0x1c(%rsp),%ebp
   2aad0:	89 6c 24 14          	mov    %ebp,0x14(%rsp)
   2aad4:	bb 08 00 00 00       	mov    $0x8,%ebx
   2aad9:	4c 8d 3d e0 eb fd ff 	lea    -0x21420(%rip),%r15        # 96c0 <anon.649ecabb9e332bb1a240e71ce869be46.751.llvm.17552640369805532478+0x30>
   2aae0:	4c 8b 35 49 76 05 00 	mov    0x57649(%rip),%r14        # 82130 <write@GLIBC_2.2.5>
   2aae7:	4c 8b 2d 52 74 05 00 	mov    0x57452(%rip),%r13        # 81f40 <_DYNAMIC+0x3f8>
   2aaee:	eb 05                	jmp    2aaf5 <<nazo_state::journal::Journal>::checkpoint+0x175>
   2aaf0:	48 85 db             	test   %rbx,%rbx
   2aaf3:	74 74                	je     2ab69 <<nazo_state::journal::Journal>::checkpoint+0x1e9>
   2aaf5:	89 ef                	mov    %ebp,%edi
   2aaf7:	4c 89 fe             	mov    %r15,%rsi
   2aafa:	48 89 da             	mov    %rbx,%rdx
   2aafd:	41 ff d6             	call   *%r14
   2ab00:	48 83 f8 ff          	cmp    $0xffffffffffffffff,%rax
   2ab04:	74 2a                	je     2ab30 <<nazo_state::journal::Journal>::checkpoint+0x1b0>
   2ab06:	48 85 c0             	test   %rax,%rax
   2ab09:	0f 84 d3 00 00 00    	je     2abe2 <<nazo_state::journal::Journal>::checkpoint+0x262>
   2ab0f:	48 89 d9             	mov    %rbx,%rcx
   2ab12:	48 29 c1             	sub    %rax,%rcx
   2ab15:	0f 82 a3 01 00 00    	jb     2acbe <<nazo_state::journal::Journal>::checkpoint+0x33e>
   2ab1b:	49 01 c7             	add    %rax,%r15
   2ab1e:	48 89 cb             	mov    %rcx,%rbx
   2ab21:	eb cd                	jmp    2aaf0 <<nazo_state::journal::Journal>::checkpoint+0x170>
   2ab23:	66 66 66 66 2e 0f 1f 	data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   2ab2a:	84 00 00 00 00 00 
   2ab30:	ff 15 02 76 05 00    	call   *0x57602(%rip)        # 82138 <__errno_location@GLIBC_2.2.5>
   2ab36:	4c 63 20             	movslq (%rax),%r12
   2ab39:	49 8b 45 00          	mov    0x0(%r13),%rax
   2ab3d:	48 8d 0d fc 62 05 00 	lea    0x562fc(%rip),%rcx        # 80e40 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2ab44:	48 39 c8             	cmp    %rcx,%rax
   2ab47:	75 13                	jne    2ab5c <<nazo_state::journal::Journal>::checkpoint+0x1dc>
   2ab49:	49 8b 45 00          	mov    0x0(%r13),%rax
   2ab4d:	44 89 e7             	mov    %r12d,%edi
   2ab50:	ff 50 10             	call   *0x10(%rax)
   2ab53:	84 c0                	test   %al,%al
   2ab55:	75 99                	jne    2aaf0 <<nazo_state::journal::Journal>::checkpoint+0x170>
   2ab57:	e9 8f 00 00 00       	jmp    2abeb <<nazo_state::journal::Journal>::checkpoint+0x26b>
   2ab5c:	48 8d 05 dd 62 05 00 	lea    0x562dd(%rip),%rax        # 80e40 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2ab63:	49 89 45 00          	mov    %rax,0x0(%r13)
   2ab67:	eb e0                	jmp    2ab49 <<nazo_state::journal::Journal>::checkpoint+0x1c9>
   2ab69:	48 8d 7c 24 14       	lea    0x14(%rsp),%rdi
   2ab6e:	48 8b 74 24 58       	mov    0x58(%rsp),%rsi
   2ab73:	48 8b 54 24 60       	mov    0x60(%rsp),%rdx
   2ab78:	4c 8b 74 24 08       	mov    0x8(%rsp),%r14
   2ab7d:	ff 15 bd 75 05 00    	call   *0x575bd(%rip)        # 82140 <_DYNAMIC+0x5f8>
   2ab83:	49 89 c4             	mov    %rax,%r12
   2ab86:	48 85 c0             	test   %rax,%rax
   2ab89:	75 6d                	jne    2abf8 <<nazo_state::journal::Journal>::checkpoint+0x278>
   2ab8b:	48 8b 1d b6 75 05 00 	mov    0x575b6(%rip),%rbx        # 82148 <fsync@GLIBC_2.2.5>
   2ab92:	66 66 66 66 66 2e 0f 	data16 data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   2ab99:	1f 84 00 00 00 00 00 
   2aba0:	89 ef                	mov    %ebp,%edi
   2aba2:	ff d3                	call   *%rbx
   2aba4:	83 f8 ff             	cmp    $0xffffffff,%eax
   2aba7:	75 7d                	jne    2ac26 <<nazo_state::journal::Journal>::checkpoint+0x2a6>
   2aba9:	ff 15 89 75 05 00    	call   *0x57589(%rip)        # 82138 <__errno_location@GLIBC_2.2.5>
   2abaf:	4c 63 20             	movslq (%rax),%r12
   2abb2:	49 8b 45 00          	mov    0x0(%r13),%rax
   2abb6:	48 8d 0d 83 62 05 00 	lea    0x56283(%rip),%rcx        # 80e40 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2abbd:	48 39 c8             	cmp    %rcx,%rax
   2abc0:	75 13                	jne    2abd5 <<nazo_state::journal::Journal>::checkpoint+0x255>
   2abc2:	49 8b 45 00          	mov    0x0(%r13),%rax
   2abc6:	44 89 e7             	mov    %r12d,%edi
   2abc9:	ff 50 10             	call   *0x10(%rax)
   2abcc:	84 c0                	test   %al,%al
   2abce:	75 d0                	jne    2aba0 <<nazo_state::journal::Journal>::checkpoint+0x220>
   2abd0:	e9 dc 00 00 00       	jmp    2acb1 <<nazo_state::journal::Journal>::checkpoint+0x331>
   2abd5:	48 8d 05 64 62 05 00 	lea    0x56264(%rip),%rax        # 80e40 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2abdc:	49 89 45 00          	mov    %rax,0x0(%r13)
   2abe0:	eb e0                	jmp    2abc2 <<nazo_state::journal::Journal>::checkpoint+0x242>
   2abe2:	4c 8d 25 ef 4d 05 00 	lea    0x54def(%rip),%r12        # 7f9d8 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x3f0>
   2abe9:	eb 08                	jmp    2abf3 <<nazo_state::journal::Journal>::checkpoint+0x273>
   2abeb:	49 c1 e4 20          	shl    $0x20,%r12
   2abef:	49 83 cc 02          	or     $0x2,%r12
   2abf3:	4c 8b 74 24 08       	mov    0x8(%rsp),%r14
   2abf8:	89 ef                	mov    %ebp,%edi
   2abfa:	ff 15 50 75 05 00    	call   *0x57550(%rip)        # 82150 <close@GLIBC_2.2.5>
   2ac00:	48 83 7c 24 68 00    	cmpq   $0x0,0x68(%rsp)
   2ac06:	74 09                	je     2ac11 <<nazo_state::journal::Journal>::checkpoint+0x291>
   2ac08:	4c 89 f7             	mov    %r14,%rdi
   2ac0b:	ff 15 67 71 05 00    	call   *0x57167(%rip)        # 81d78 <free@GLIBC_2.2.5>
   2ac11:	4c 89 e0             	mov    %r12,%rax
   2ac14:	48 81 c4 18 02 00 00 	add    $0x218,%rsp
   2ac1b:	5b                   	pop    %rbx
   2ac1c:	41 5c                	pop    %r12
   2ac1e:	41 5d                	pop    %r13
   2ac20:	41 5e                	pop    %r14
   2ac22:	41 5f                	pop    %r15
   2ac24:	5d                   	pop    %rbp
   2ac25:	c3                   	ret
   2ac26:	48 8d 0d 78 39 fe ff 	lea    -0x1c688(%rip),%rcx        # e5a5 <anon.aedcc3758fbbb383a7630c3219cfb9a6.0.llvm.6988696933532632116+0x35>
   2ac2d:	48 8d bc 24 98 00 00 	lea    0x98(%rsp),%rdi
   2ac34:	00 
   2ac35:	41 b8 09 00 00 00    	mov    $0x9,%r8d
   2ac3b:	48 8b 74 24 50       	mov    0x50(%rsp),%rsi
   2ac40:	48 8b 54 24 48       	mov    0x48(%rsp),%rdx
   2ac45:	ff 15 dd 74 05 00    	call   *0x574dd(%rip)        # 82128 <_DYNAMIC+0x5e0>
   2ac4b:	48 8d 94 24 98 00 00 	lea    0x98(%rsp),%rdx
   2ac52:	00 
   2ac53:	4c 89 f7             	mov    %r14,%rdi
   2ac56:	48 8b 74 24 40       	mov    0x40(%rsp),%rsi
   2ac5b:	e8 90 fb ff ff       	call   2a7f0 <std::fs::rename::<&std::path::PathBuf, std::path::PathBuf>>
   2ac60:	49 89 c4             	mov    %rax,%r12
   2ac63:	48 85 c0             	test   %rax,%rax
   2ac66:	75 90                	jne    2abf8 <<nazo_state::journal::Journal>::checkpoint+0x278>
   2ac68:	48 8b 44 24 28       	mov    0x28(%rsp),%rax
   2ac6d:	48 8d 78 1c          	lea    0x1c(%rax),%rdi
   2ac71:	ff 15 e1 74 05 00    	call   *0x574e1(%rip)        # 82158 <_DYNAMIC+0x610>
   2ac77:	49 89 c4             	mov    %rax,%r12
   2ac7a:	48 85 c0             	test   %rax,%rax
   2ac7d:	0f 85 75 ff ff ff    	jne    2abf8 <<nazo_state::journal::Journal>::checkpoint+0x278>
   2ac83:	48 8b 5c 24 28       	mov    0x28(%rsp),%rbx
   2ac88:	8b 7b 18             	mov    0x18(%rbx),%edi
   2ac8b:	ff 15 bf 74 05 00    	call   *0x574bf(%rip)        # 82150 <close@GLIBC_2.2.5>
   2ac91:	89 6b 18             	mov    %ebp,0x18(%rbx)
   2ac94:	c6 43 24 00          	movb   $0x0,0x24(%rbx)
   2ac98:	48 83 7c 24 68 00    	cmpq   $0x0,0x68(%rsp)
   2ac9e:	74 09                	je     2aca9 <<nazo_state::journal::Journal>::checkpoint+0x329>
   2aca0:	4c 89 f7             	mov    %r14,%rdi
   2aca3:	ff 15 cf 70 05 00    	call   *0x570cf(%rip)        # 81d78 <free@GLIBC_2.2.5>
   2aca9:	45 31 e4             	xor    %r12d,%r12d
   2acac:	e9 60 ff ff ff       	jmp    2ac11 <<nazo_state::journal::Journal>::checkpoint+0x291>
   2acb1:	49 c1 e4 20          	shl    $0x20,%r12
   2acb5:	49 83 cc 02          	or     $0x2,%r12
   2acb9:	e9 3a ff ff ff       	jmp    2abf8 <<nazo_state::journal::Journal>::checkpoint+0x278>
   2acbe:	48 8d 0d 2b 4d 05 00 	lea    0x54d2b(%rip),%rcx        # 7f9f0 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x408>
   2acc5:	48 89 c7             	mov    %rax,%rdi
   2acc8:	48 89 de             	mov    %rbx,%rsi
   2accb:	48 89 da             	mov    %rbx,%rdx
   2acce:	4c 8b 74 24 08       	mov    0x8(%rsp),%r14
   2acd3:	ff 15 bf 70 05 00    	call   *0x570bf(%rip)        # 81d98 <_DYNAMIC+0x250>
   2acd9:	0f 0b                	ud2
   2acdb:	48 8d 7c 24 18       	lea    0x18(%rsp),%rdi
   2ace0:	48 8d 4c 24 30       	lea    0x30(%rsp),%rcx
   2ace5:	4c 89 f6             	mov    %r14,%rsi
   2ace8:	48 89 ea             	mov    %rbp,%rdx
   2aceb:	e8 c0 e7 02 00       	call   594b0 <std::sys::helpers::small_c_string::run_with_cstr_allocating::<std::sys::fs::unix::File>>
   2acf0:	e9 a1 fd ff ff       	jmp    2aa96 <<nazo_state::journal::Journal>::checkpoint+0x116>
   2acf5:	eb 0f                	jmp    2ad06 <<nazo_state::journal::Journal>::checkpoint+0x386>
   2acf7:	48 89 c3             	mov    %rax,%rbx
   2acfa:	eb 15                	jmp    2ad11 <<nazo_state::journal::Journal>::checkpoint+0x391>
   2acfc:	48 89 c3             	mov    %rax,%rbx
   2acff:	4c 8b 74 24 08       	mov    0x8(%rsp),%r14
   2ad04:	eb 03                	jmp    2ad09 <<nazo_state::journal::Journal>::checkpoint+0x389>
   2ad06:	48 89 c3             	mov    %rax,%rbx
   2ad09:	89 ef                	mov    %ebp,%edi
   2ad0b:	ff 15 3f 74 05 00    	call   *0x5743f(%rip)        # 82150 <close@GLIBC_2.2.5>
   2ad11:	48 83 7c 24 68 00    	cmpq   $0x0,0x68(%rsp)
   2ad17:	74 09                	je     2ad22 <<nazo_state::journal::Journal>::checkpoint+0x3a2>
   2ad19:	4c 89 f7             	mov    %r14,%rdi
   2ad1c:	ff 15 56 70 05 00    	call   *0x57056(%rip)        # 81d78 <free@GLIBC_2.2.5>
   2ad22:	48 89 df             	mov    %rbx,%rdi
   2ad25:	e8 56 32 05 00       	call   7df80 <_Unwind_Resume@plt>
   2ad2a:	cc                   	int3
   2ad2b:	cc                   	int3
   2ad2c:	cc                   	int3
   2ad2d:	cc                   	int3
   2ad2e:	cc                   	int3
   2ad2f:	cc                   	int3

