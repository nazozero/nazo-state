
/root/gather-measure/candidate:     file format elf64-x86-64


Disassembly of section .text:

0000000000039950 <nazo_state::journal::write_frame::<std::fs::File>>:
   39950:	55                   	push   %rbp
   39951:	41 57                	push   %r15
   39953:	41 56                	push   %r14
   39955:	41 55                	push   %r13
   39957:	41 54                	push   %r12
   39959:	53                   	push   %rbx
   3995a:	48 83 ec 48          	sub    $0x48,%rsp
   3995e:	48 89 d3             	mov    %rdx,%rbx
   39961:	49 89 f7             	mov    %rsi,%r15
   39964:	49 89 fe             	mov    %rdi,%r14
   39967:	48 89 54 24 10       	mov    %rdx,0x10(%rsp)
   3996c:	48 89 d0             	mov    %rdx,%rax
   3996f:	48 f7 d0             	not    %rax
   39972:	48 89 44 24 18       	mov    %rax,0x18(%rsp)
   39977:	4c 8b 25 62 8a 04 00 	mov    0x48a62(%rip),%r12        # 823e0 <_DYNAMIC+0x4d8>
   3997e:	41 0f b6 04 24       	movzbl (%r12),%eax
   39983:	3c 04                	cmp    $0x4,%al
   39985:	77 61                	ja     399e8 <nazo_state::journal::write_frame::<std::fs::File>+0x98>
   39987:	0f b6 c0             	movzbl %al,%eax
   3998a:	48 8d 0d 7b 52 fd ff 	lea    -0x2ad85(%rip),%rcx        # ec0c <anon.3b162292d0e5941fa5cf08b1dab24f24.11.llvm.12173975989841167583+0x312>
   39991:	48 63 04 81          	movslq (%rcx,%rax,4),%rax
   39995:	48 01 c8             	add    %rcx,%rax
   39998:	ff e0                	jmp    *%rax
   3999a:	31 ff                	xor    %edi,%edi
   3999c:	4c 89 fe             	mov    %r15,%rsi
   3999f:	48 89 da             	mov    %rbx,%rdx
   399a2:	ff 15 28 8a 04 00    	call   *0x48a28(%rip)        # 823d0 <_DYNAMIC+0x4c8>
   399a8:	eb 4c                	jmp    399f6 <nazo_state::journal::write_frame::<std::fs::File>+0xa6>
   399aa:	ff 15 f8 89 04 00    	call   *0x489f8(%rip)        # 823a8 <_DYNAMIC+0x4a0>
   399b0:	8d 48 02             	lea    0x2(%rax),%ecx
   399b3:	41 88 0c 24          	mov    %cl,(%r12)
   399b7:	0f b6 c0             	movzbl %al,%eax
   399ba:	83 f8 01             	cmp    $0x1,%eax
   399bd:	7f 14                	jg     399d3 <nazo_state::journal::write_frame::<std::fs::File>+0x83>
   399bf:	85 c0                	test   %eax,%eax
   399c1:	74 d7                	je     3999a <nazo_state::journal::write_frame::<std::fs::File>+0x4a>
   399c3:	31 ff                	xor    %edi,%edi
   399c5:	4c 89 fe             	mov    %r15,%rsi
   399c8:	48 89 da             	mov    %rbx,%rdx
   399cb:	ff 15 f7 89 04 00    	call   *0x489f7(%rip)        # 823c8 <_DYNAMIC+0x4c0>
   399d1:	eb 23                	jmp    399f6 <nazo_state::journal::write_frame::<std::fs::File>+0xa6>
   399d3:	83 f8 02             	cmp    $0x2,%eax
   399d6:	75 10                	jne    399e8 <nazo_state::journal::write_frame::<std::fs::File>+0x98>
   399d8:	31 ff                	xor    %edi,%edi
   399da:	4c 89 fe             	mov    %r15,%rsi
   399dd:	48 89 da             	mov    %rbx,%rdx
   399e0:	ff 15 f2 89 04 00    	call   *0x489f2(%rip)        # 823d8 <_DYNAMIC+0x4d0>
   399e6:	eb 0e                	jmp    399f6 <nazo_state::journal::write_frame::<std::fs::File>+0xa6>
   399e8:	31 ff                	xor    %edi,%edi
   399ea:	4c 89 fe             	mov    %r15,%rsi
   399ed:	48 89 da             	mov    %rbx,%rdx
   399f0:	ff 15 ca 89 04 00    	call   *0x489ca(%rip)        # 823c0 <_DYNAMIC+0x4b8>
   399f6:	89 44 24 20          	mov    %eax,0x20(%rsp)
   399fa:	48 8d 44 24 10       	lea    0x10(%rsp),%rax
   399ff:	48 89 44 24 28       	mov    %rax,0x28(%rsp)
   39a04:	48 c7 44 24 30 14 00 	movq   $0x14,0x30(%rsp)
   39a0b:	00 00 
   39a0d:	4c 89 7c 24 38       	mov    %r15,0x38(%rsp)
   39a12:	48 89 5c 24 40       	mov    %rbx,0x40(%rsp)
   39a17:	41 8b 2e             	mov    (%r14),%ebp
   39a1a:	4c 8d 74 24 28       	lea    0x28(%rsp),%r14
   39a1f:	ba 02 00 00 00       	mov    $0x2,%edx
   39a24:	4c 8b 2d d5 8a 04 00 	mov    0x48ad5(%rip),%r13        # 82500 <writev@GLIBC_2.2.5>
   39a2b:	48 8b 1d ce 88 04 00 	mov    0x488ce(%rip),%rbx        # 82300 <_DYNAMIC+0x3f8>
   39a32:	48 81 fa 00 04 00 00 	cmp    $0x400,%rdx
   39a39:	41 bf 00 04 00 00    	mov    $0x400,%r15d
   39a3f:	48 89 54 24 08       	mov    %rdx,0x8(%rsp)
   39a44:	4c 0f 42 fa          	cmovb  %rdx,%r15
   39a48:	0f 1f 84 00 00 00 00 	nopl   0x0(%rax,%rax,1)
   39a4f:	00 
   39a50:	89 ef                	mov    %ebp,%edi
   39a52:	4c 89 f6             	mov    %r14,%rsi
   39a55:	44 89 fa             	mov    %r15d,%edx
   39a58:	41 ff d5             	call   *%r13
   39a5b:	48 83 f8 ff          	cmp    $0xffffffffffffffff,%rax
   39a5f:	75 3f                	jne    39aa0 <nazo_state::journal::write_frame::<std::fs::File>+0x150>
   39a61:	ff 15 91 8a 04 00    	call   *0x48a91(%rip)        # 824f8 <__errno_location@GLIBC_2.2.5>
   39a67:	4c 63 20             	movslq (%rax),%r12
   39a6a:	48 8b 03             	mov    (%rbx),%rax
   39a6d:	48 8d 0d 8c 77 04 00 	lea    0x4778c(%rip),%rcx        # 81200 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   39a74:	48 39 c8             	cmp    %rcx,%rax
   39a77:	75 12                	jne    39a8b <nazo_state::journal::write_frame::<std::fs::File>+0x13b>
   39a79:	48 8b 03             	mov    (%rbx),%rax
   39a7c:	44 89 e7             	mov    %r12d,%edi
   39a7f:	ff 50 08             	call   *0x8(%rax)
   39a82:	3c 23                	cmp    $0x23,%al
   39a84:	74 ca                	je     39a50 <nazo_state::journal::write_frame::<std::fs::File>+0x100>
   39a86:	e9 93 00 00 00       	jmp    39b1e <nazo_state::journal::write_frame::<std::fs::File>+0x1ce>
   39a8b:	48 8d 05 6e 77 04 00 	lea    0x4776e(%rip),%rax        # 81200 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   39a92:	48 89 03             	mov    %rax,(%rbx)
   39a95:	eb e2                	jmp    39a79 <nazo_state::journal::write_frame::<std::fs::File>+0x129>
   39a97:	66 0f 1f 84 00 00 00 	nopw   0x0(%rax,%rax,1)
   39a9e:	00 00 
   39aa0:	48 85 c0             	test   %rax,%rax
   39aa3:	74 6d                	je     39b12 <nazo_state::journal::write_frame::<std::fs::File>+0x1c2>
   39aa5:	48 8b 54 24 08       	mov    0x8(%rsp),%rdx
   39aaa:	48 89 d1             	mov    %rdx,%rcx
   39aad:	48 c1 e1 04          	shl    $0x4,%rcx
   39ab1:	4c 8d 49 f0          	lea    -0x10(%rcx),%r9
   39ab5:	49 c1 e9 04          	shr    $0x4,%r9
   39ab9:	49 ff c1             	inc    %r9
   39abc:	31 f6                	xor    %esi,%esi
   39abe:	31 ff                	xor    %edi,%edi
   39ac0:	49 89 c0             	mov    %rax,%r8
   39ac3:	66 66 66 66 2e 0f 1f 	data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   39aca:	84 00 00 00 00 00 
   39ad0:	4d 2b 44 36 08       	sub    0x8(%r14,%rsi,1),%r8
   39ad5:	72 15                	jb     39aec <nazo_state::journal::write_frame::<std::fs::File>+0x19c>
   39ad7:	48 ff c7             	inc    %rdi
   39ada:	48 83 c6 10          	add    $0x10,%rsi
   39ade:	4c 89 c0             	mov    %r8,%rax
   39ae1:	48 39 f1             	cmp    %rsi,%rcx
   39ae4:	75 ea                	jne    39ad0 <nazo_state::journal::write_frame::<std::fs::File>+0x180>
   39ae6:	4c 89 cf             	mov    %r9,%rdi
   39ae9:	4c 89 c0             	mov    %r8,%rax
   39aec:	48 39 fa             	cmp    %rdi,%rdx
   39aef:	72 51                	jb     39b42 <nazo_state::journal::write_frame::<std::fs::File>+0x1f2>
   39af1:	48 29 fa             	sub    %rdi,%rdx
   39af4:	74 42                	je     39b38 <nazo_state::journal::write_frame::<std::fs::File>+0x1e8>
   39af6:	48 c1 e7 04          	shl    $0x4,%rdi
   39afa:	49 01 fe             	add    %rdi,%r14
   39afd:	49 8b 4e 08          	mov    0x8(%r14),%rcx
   39b01:	48 29 c1             	sub    %rax,%rcx
   39b04:	72 4c                	jb     39b52 <nazo_state::journal::write_frame::<std::fs::File>+0x202>
   39b06:	49 89 4e 08          	mov    %rcx,0x8(%r14)
   39b0a:	49 01 06             	add    %rax,(%r14)
   39b0d:	e9 20 ff ff ff       	jmp    39a32 <nazo_state::journal::write_frame::<std::fs::File>+0xe2>
   39b12:	49 bc 03 00 00 00 17 	movabs $0x1700000003,%r12
   39b19:	00 00 00 
   39b1c:	eb 08                	jmp    39b26 <nazo_state::journal::write_frame::<std::fs::File>+0x1d6>
   39b1e:	49 c1 e4 20          	shl    $0x20,%r12
   39b22:	49 83 cc 02          	or     $0x2,%r12
   39b26:	4c 89 e0             	mov    %r12,%rax
   39b29:	48 83 c4 48          	add    $0x48,%rsp
   39b2d:	5b                   	pop    %rbx
   39b2e:	41 5c                	pop    %r12
   39b30:	41 5d                	pop    %r13
   39b32:	41 5e                	pop    %r14
   39b34:	41 5f                	pop    %r15
   39b36:	5d                   	pop    %rbp
   39b37:	c3                   	ret
   39b38:	48 85 c0             	test   %rax,%rax
   39b3b:	75 2e                	jne    39b6b <nazo_state::journal::write_frame::<std::fs::File>+0x21b>
   39b3d:	45 31 e4             	xor    %r12d,%r12d
   39b40:	eb e4                	jmp    39b26 <nazo_state::journal::write_frame::<std::fs::File>+0x1d6>
   39b42:	48 8d 0d e7 69 04 00 	lea    0x469e7(%rip),%rcx        # 80530 <anon.3b162292d0e5941fa5cf08b1dab24f24.12.llvm.12173975989841167583+0x5d0>
   39b49:	48 89 d6             	mov    %rdx,%rsi
   39b4c:	ff 15 06 86 04 00    	call   *0x48606(%rip)        # 82158 <_DYNAMIC+0x250>
   39b52:	48 8d 3d 02 54 fd ff 	lea    -0x2abfe(%rip),%rdi        # ef5b <anon.3b162292d0e5941fa5cf08b1dab24f24.11.llvm.12173975989841167583+0x661>
   39b59:	48 8d 15 a0 69 04 00 	lea    0x469a0(%rip),%rdx        # 80500 <anon.3b162292d0e5941fa5cf08b1dab24f24.12.llvm.12173975989841167583+0x5a0>
   39b60:	be 47 00 00 00       	mov    $0x47,%esi
   39b65:	ff 15 05 86 04 00    	call   *0x48605(%rip)        # 82170 <_DYNAMIC+0x268>
   39b6b:	48 8d 3d 0c 54 fd ff 	lea    -0x2abf4(%rip),%rdi        # ef7e <anon.3b162292d0e5941fa5cf08b1dab24f24.11.llvm.12173975989841167583+0x684>
   39b72:	48 8d 15 9f 69 04 00 	lea    0x4699f(%rip),%rdx        # 80518 <anon.3b162292d0e5941fa5cf08b1dab24f24.12.llvm.12173975989841167583+0x5b8>
   39b79:	be 4f 00 00 00       	mov    $0x4f,%esi
   39b7e:	ff 15 ec 85 04 00    	call   *0x485ec(%rip)        # 82170 <_DYNAMIC+0x268>
