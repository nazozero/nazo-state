000000000002ad30 <nazo_state::journal::write_frame>:
   2ad30:	55                   	push   %rbp
   2ad31:	41 57                	push   %r15
   2ad33:	41 56                	push   %r14
   2ad35:	41 55                	push   %r13
   2ad37:	41 54                	push   %r12
   2ad39:	53                   	push   %rbx
   2ad3a:	48 83 ec 28          	sub    $0x28,%rsp
   2ad3e:	48 89 d3             	mov    %rdx,%rbx
   2ad41:	49 89 ff             	mov    %rdi,%r15
   2ad44:	48 89 54 24 10       	mov    %rdx,0x10(%rsp)
   2ad49:	48 89 d0             	mov    %rdx,%rax
   2ad4c:	48 f7 d0             	not    %rax
   2ad4f:	48 89 44 24 18       	mov    %rax,0x18(%rsp)
   2ad54:	4c 8b 35 c5 72 05 00 	mov    0x572c5(%rip),%r14        # 82020 <_DYNAMIC+0x4d8>
   2ad5b:	41 0f b6 06          	movzbl (%r14),%eax
   2ad5f:	3c 04                	cmp    $0x4,%al
   2ad61:	48 89 74 24 08       	mov    %rsi,0x8(%rsp)
   2ad66:	77 60                	ja     2adc8 <nazo_state::journal::write_frame+0x98>
   2ad68:	0f b6 c0             	movzbl %al,%eax
   2ad6b:	48 8d 0d ca 37 fe ff 	lea    -0x1c836(%rip),%rcx        # e53c <anon.649ecabb9e332bb1a240e71ce869be46.1546.llvm.17552640369805532478+0x2f3>
   2ad72:	48 63 04 81          	movslq (%rcx,%rax,4),%rax
   2ad76:	48 01 c8             	add    %rcx,%rax
   2ad79:	ff e0                	jmp    *%rax
   2ad7b:	31 ff                	xor    %edi,%edi
   2ad7d:	48 89 da             	mov    %rbx,%rdx
   2ad80:	ff 15 8a 72 05 00    	call   *0x5728a(%rip)        # 82010 <_DYNAMIC+0x4c8>
   2ad86:	eb 4b                	jmp    2add3 <nazo_state::journal::write_frame+0xa3>
   2ad88:	49 89 f4             	mov    %rsi,%r12
   2ad8b:	ff 15 57 72 05 00    	call   *0x57257(%rip)        # 81fe8 <_DYNAMIC+0x4a0>
   2ad91:	8d 48 02             	lea    0x2(%rax),%ecx
   2ad94:	41 88 0e             	mov    %cl,(%r14)
   2ad97:	0f b6 c0             	movzbl %al,%eax
   2ad9a:	83 f8 01             	cmp    $0x1,%eax
   2ad9d:	7f 14                	jg     2adb3 <nazo_state::journal::write_frame+0x83>
   2ad9f:	85 c0                	test   %eax,%eax
   2ada1:	4c 89 e6             	mov    %r12,%rsi
   2ada4:	74 d5                	je     2ad7b <nazo_state::journal::write_frame+0x4b>
   2ada6:	31 ff                	xor    %edi,%edi
   2ada8:	48 89 da             	mov    %rbx,%rdx
   2adab:	ff 15 57 72 05 00    	call   *0x57257(%rip)        # 82008 <_DYNAMIC+0x4c0>
   2adb1:	eb 20                	jmp    2add3 <nazo_state::journal::write_frame+0xa3>
   2adb3:	83 f8 02             	cmp    $0x2,%eax
   2adb6:	4c 89 e6             	mov    %r12,%rsi
   2adb9:	75 0d                	jne    2adc8 <nazo_state::journal::write_frame+0x98>
   2adbb:	31 ff                	xor    %edi,%edi
   2adbd:	48 89 da             	mov    %rbx,%rdx
   2adc0:	ff 15 52 72 05 00    	call   *0x57252(%rip)        # 82018 <_DYNAMIC+0x4d0>
   2adc6:	eb 0b                	jmp    2add3 <nazo_state::journal::write_frame+0xa3>
   2adc8:	31 ff                	xor    %edi,%edi
   2adca:	48 89 da             	mov    %rbx,%rdx
   2adcd:	ff 15 2d 72 05 00    	call   *0x5722d(%rip)        # 82000 <_DYNAMIC+0x4b8>
   2add3:	89 44 24 20          	mov    %eax,0x20(%rsp)
   2add7:	41 8b 2f             	mov    (%r15),%ebp
   2adda:	41 bc 14 00 00 00    	mov    $0x14,%r12d
   2ade0:	4c 8d 6c 24 10       	lea    0x10(%rsp),%r13
   2ade5:	4c 8b 35 44 73 05 00 	mov    0x57344(%rip),%r14        # 82130 <write@GLIBC_2.2.5>
   2adec:	eb 07                	jmp    2adf5 <nazo_state::journal::write_frame+0xc5>
   2adee:	66 90                	xchg   %ax,%ax
   2adf0:	4d 85 e4             	test   %r12,%r12
   2adf3:	74 78                	je     2ae6d <nazo_state::journal::write_frame+0x13d>
   2adf5:	89 ef                	mov    %ebp,%edi
   2adf7:	4c 89 ee             	mov    %r13,%rsi
   2adfa:	4c 89 e2             	mov    %r12,%rdx
   2adfd:	41 ff d6             	call   *%r14
   2ae00:	48 83 f8 ff          	cmp    $0xffffffffffffffff,%rax
   2ae04:	74 2a                	je     2ae30 <nazo_state::journal::write_frame+0x100>
   2ae06:	48 85 c0             	test   %rax,%rax
   2ae09:	0f 84 e0 00 00 00    	je     2aeef <nazo_state::journal::write_frame+0x1bf>
   2ae0f:	4c 89 e1             	mov    %r12,%rcx
   2ae12:	48 29 c1             	sub    %rax,%rcx
   2ae15:	0f 82 04 01 00 00    	jb     2af1f <nazo_state::journal::write_frame+0x1ef>
   2ae1b:	49 01 c5             	add    %rax,%r13
   2ae1e:	49 89 cc             	mov    %rcx,%r12
   2ae21:	eb cd                	jmp    2adf0 <nazo_state::journal::write_frame+0xc0>
   2ae23:	66 66 66 66 2e 0f 1f 	data16 data16 data16 cs nopw 0x0(%rax,%rax,1)
   2ae2a:	84 00 00 00 00 00 
   2ae30:	ff 15 02 73 05 00    	call   *0x57302(%rip)        # 82138 <__errno_location@GLIBC_2.2.5>
   2ae36:	4c 63 38             	movslq (%rax),%r15
   2ae39:	48 8b 0d 00 71 05 00 	mov    0x57100(%rip),%rcx        # 81f40 <_DYNAMIC+0x3f8>
   2ae40:	48 8b 01             	mov    (%rcx),%rax
   2ae43:	48 8d 15 f6 5f 05 00 	lea    0x55ff6(%rip),%rdx        # 80e40 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2ae4a:	48 39 d0             	cmp    %rdx,%rax
   2ae4d:	75 12                	jne    2ae61 <nazo_state::journal::write_frame+0x131>
   2ae4f:	48 8b 01             	mov    (%rcx),%rax
   2ae52:	44 89 ff             	mov    %r15d,%edi
   2ae55:	ff 50 10             	call   *0x10(%rax)
   2ae58:	84 c0                	test   %al,%al
   2ae5a:	75 94                	jne    2adf0 <nazo_state::journal::write_frame+0xc0>
   2ae5c:	e9 97 00 00 00       	jmp    2aef8 <nazo_state::journal::write_frame+0x1c8>
   2ae61:	48 8d 05 d8 5f 05 00 	lea    0x55fd8(%rip),%rax        # 80e40 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2ae68:	48 89 01             	mov    %rax,(%rcx)
   2ae6b:	eb e2                	jmp    2ae4f <nazo_state::journal::write_frame+0x11f>
   2ae6d:	48 85 db             	test   %rbx,%rbx
   2ae70:	74 78                	je     2aeea <nazo_state::journal::write_frame+0x1ba>
   2ae72:	4c 8d 3d 5f 4b 05 00 	lea    0x54b5f(%rip),%r15        # 7f9d8 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x3f0>
   2ae79:	4c 8b 6c 24 08       	mov    0x8(%rsp),%r13
   2ae7e:	eb 05                	jmp    2ae85 <nazo_state::journal::write_frame+0x155>
   2ae80:	48 85 db             	test   %rbx,%rbx
   2ae83:	74 65                	je     2aeea <nazo_state::journal::write_frame+0x1ba>
   2ae85:	89 ef                	mov    %ebp,%edi
   2ae87:	4c 89 ee             	mov    %r13,%rsi
   2ae8a:	48 89 da             	mov    %rbx,%rdx
   2ae8d:	41 ff d6             	call   *%r14
   2ae90:	48 83 f8 ff          	cmp    $0xffffffffffffffff,%rax
   2ae94:	74 1a                	je     2aeb0 <nazo_state::journal::write_frame+0x180>
   2ae96:	48 85 c0             	test   %rax,%rax
   2ae99:	74 72                	je     2af0d <nazo_state::journal::write_frame+0x1dd>
   2ae9b:	48 89 d9             	mov    %rbx,%rcx
   2ae9e:	48 29 c1             	sub    %rax,%rcx
   2aea1:	0f 82 8e 00 00 00    	jb     2af35 <nazo_state::journal::write_frame+0x205>
   2aea7:	49 01 c5             	add    %rax,%r13
   2aeaa:	48 89 cb             	mov    %rcx,%rbx
   2aead:	eb d1                	jmp    2ae80 <nazo_state::journal::write_frame+0x150>
   2aeaf:	90                   	nop
   2aeb0:	ff 15 82 72 05 00    	call   *0x57282(%rip)        # 82138 <__errno_location@GLIBC_2.2.5>
   2aeb6:	4c 63 20             	movslq (%rax),%r12
   2aeb9:	48 8b 0d 80 70 05 00 	mov    0x57080(%rip),%rcx        # 81f40 <_DYNAMIC+0x3f8>
   2aec0:	48 8b 01             	mov    (%rcx),%rax
   2aec3:	48 8d 15 76 5f 05 00 	lea    0x55f76(%rip),%rdx        # 80e40 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2aeca:	48 39 d0             	cmp    %rdx,%rax
   2aecd:	75 0f                	jne    2aede <nazo_state::journal::write_frame+0x1ae>
   2aecf:	48 8b 01             	mov    (%rcx),%rax
   2aed2:	44 89 e7             	mov    %r12d,%edi
   2aed5:	ff 50 10             	call   *0x10(%rax)
   2aed8:	84 c0                	test   %al,%al
   2aeda:	75 a4                	jne    2ae80 <nazo_state::journal::write_frame+0x150>
   2aedc:	eb 24                	jmp    2af02 <nazo_state::journal::write_frame+0x1d2>
   2aede:	48 8d 05 5b 5f 05 00 	lea    0x55f5b(%rip),%rax        # 80e40 <anon.69792fb876d220eab60152b786feefbd.75.llvm.2672811731617726288>
   2aee5:	48 89 01             	mov    %rax,(%rcx)
   2aee8:	eb e5                	jmp    2aecf <nazo_state::journal::write_frame+0x19f>
   2aeea:	45 31 ff             	xor    %r15d,%r15d
   2aeed:	eb 1e                	jmp    2af0d <nazo_state::journal::write_frame+0x1dd>
   2aeef:	4c 8d 3d e2 4a 05 00 	lea    0x54ae2(%rip),%r15        # 7f9d8 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x3f0>
   2aef6:	eb 15                	jmp    2af0d <nazo_state::journal::write_frame+0x1dd>
   2aef8:	49 c1 e7 20          	shl    $0x20,%r15
   2aefc:	49 83 cf 02          	or     $0x2,%r15
   2af00:	eb 0b                	jmp    2af0d <nazo_state::journal::write_frame+0x1dd>
   2af02:	49 c1 e4 20          	shl    $0x20,%r12
   2af06:	49 83 cc 02          	or     $0x2,%r12
   2af0a:	4d 89 e7             	mov    %r12,%r15
   2af0d:	4c 89 f8             	mov    %r15,%rax
   2af10:	48 83 c4 28          	add    $0x28,%rsp
   2af14:	5b                   	pop    %rbx
   2af15:	41 5c                	pop    %r12
   2af17:	41 5d                	pop    %r13
   2af19:	41 5e                	pop    %r14
   2af1b:	41 5f                	pop    %r15
   2af1d:	5d                   	pop    %rbp
   2af1e:	c3                   	ret
   2af1f:	48 8d 0d ca 4a 05 00 	lea    0x54aca(%rip),%rcx        # 7f9f0 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x408>
   2af26:	48 89 c7             	mov    %rax,%rdi
   2af29:	4c 89 e6             	mov    %r12,%rsi
   2af2c:	4c 89 e2             	mov    %r12,%rdx
   2af2f:	ff 15 63 6e 05 00    	call   *0x56e63(%rip)        # 81d98 <_DYNAMIC+0x250>
   2af35:	48 8d 0d b4 4a 05 00 	lea    0x54ab4(%rip),%rcx        # 7f9f0 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x408>
   2af3c:	48 89 c7             	mov    %rax,%rdi
   2af3f:	48 89 de             	mov    %rbx,%rsi
   2af42:	48 89 da             	mov    %rbx,%rdx
   2af45:	ff 15 4d 6e 05 00    	call   *0x56e4d(%rip)        # 81d98 <_DYNAMIC+0x250>
   2af4b:	cc                   	int3
   2af4c:	cc                   	int3
   2af4d:	cc                   	int3
   2af4e:	cc                   	int3
   2af4f:	cc                   	int3

