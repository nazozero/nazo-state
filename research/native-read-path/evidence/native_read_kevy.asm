
/tmp/c78-target/release/native-read:     file format elf64-x86-64


Disassembly of section .text:

0000000000152360 <native_read_kevy>:
  152360:	55                   	push   %rbp
  152361:	41 57                	push   %r15
  152363:	41 56                	push   %r14
  152365:	41 55                	push   %r13
  152367:	41 54                	push   %r12
  152369:	53                   	push   %rbx
  15236a:	48 83 ec 28          	sub    $0x28,%rsp
  15236e:	48 89 f3             	mov    %rsi,%rbx
  152371:	48 83 7f 28 00       	cmpq   $0x0,0x28(%rdi)
  152376:	0f 84 d4 00 00 00    	je     152450 <native_read_kevy+0xf0>
  15237c:	0f b6 87 85 00 00 00 	movzbl 0x85(%rdi),%eax
  152383:	83 f8 05             	cmp    $0x5,%eax
  152386:	0f 87 c4 00 00 00    	ja     152450 <native_read_kevy+0xf0>
  15238c:	b9 36 00 00 00       	mov    $0x36,%ecx
  152391:	0f a3 c1             	bt     %eax,%ecx
  152394:	0f 83 b6 00 00 00    	jae    152450 <native_read_kevy+0xf0>
  15239a:	48 8b bf 88 00 00 00 	mov    0x88(%rdi),%rdi
  1523a1:	ba 10 00 00 00       	mov    $0x10,%edx
  1523a6:	48 89 de             	mov    %rbx,%rsi
  1523a9:	e8 82 8c f4 ff       	call   9b030 <<kevy_embedded::store::Store>::shard_for>
  1523ae:	4c 8b 20             	mov    (%rax),%r12
  1523b1:	4d 8d 74 24 10       	lea    0x10(%r12),%r14
  1523b6:	b9 ff ff ff 3f       	mov    $0x3fffffff,%ecx
  1523bb:	31 c0                	xor    %eax,%eax
  1523bd:	f0 41 0f b1 4c 24 10 	lock cmpxchg %ecx,0x10(%r12)
  1523c4:	0f 85 4c 01 00 00    	jne    152516 <native_read_kevy+0x1b6>
  1523ca:	4c 8b 2d 47 7c 04 00 	mov    0x47c47(%rip),%r13        # 19a018 <_DYNAMIC+0x950>
  1523d1:	49 8b 45 00          	mov    0x0(%r13),%rax
  1523d5:	48 d1 e0             	shl    $1,%rax
  1523d8:	48 85 c0             	test   %rax,%rax
  1523db:	0f 85 43 01 00 00    	jne    152524 <native_read_kevy+0x1c4>
  1523e1:	31 ed                	xor    %ebp,%ebp
  1523e3:	41 0f b6 44 24 18    	movzbl 0x18(%r12),%eax
  1523e9:	49 8d 74 24 20       	lea    0x20(%r12),%rsi
  1523ee:	48 8d 7c 24 08       	lea    0x8(%rsp),%rdi
  1523f3:	48 89 da             	mov    %rbx,%rdx
  1523f6:	e8 b5 75 fe ff       	call   1399b0 <<kevy_store::Store>::get_shared_with::<u64, native_read::native_read_kevy::{closure#0}>>
  1523fb:	44 0f b6 7c 24 08    	movzbl 0x8(%rsp),%r15d
  152401:	0f b6 5c 24 09       	movzbl 0x9(%rsp),%ebx
  152406:	48 8b 44 24 10       	mov    0x10(%rsp),%rax
  15240b:	40 84 ed             	test   %bpl,%bpl
  15240e:	75 17                	jne    152427 <native_read_kevy+0xc7>
  152410:	48 b9 ff ff ff ff ff 	movabs $0x7fffffffffffffff,%rcx
  152417:	ff ff 7f

  15241a:	49 8b 55 00          	mov    0x0(%r13),%rdx
  15241e:	48 85 ca             	test   %rcx,%rdx
  152421:	0f 85 0e 01 00 00    	jne    152535 <native_read_kevy+0x1d5>
  152427:	be 01 00 00 c0       	mov    $0xc0000001,%esi
  15242c:	f0 41 0f c1 36       	lock xadd %esi,(%r14)
  152431:	81 c6 01 00 00 c0    	add    $0xc0000001,%esi
  152437:	81 fe 00 00 00 40    	cmp    $0x40000000,%esi
  15243d:	72 7d                	jb     1524bc <native_read_kevy+0x15c>
  15243f:	4c 89 f7             	mov    %r14,%rdi
  152442:	49 89 c6             	mov    %rax,%r14
  152445:	ff 15 55 7c 04 00    	call   *0x47c55(%rip)        # 19a0a0 <_DYNAMIC+0x9d8>
  15244b:	4c 89 f0             	mov    %r14,%rax
  15244e:	eb 6c                	jmp    1524bc <native_read_kevy+0x15c>
  152450:	48 8b bf 88 00 00 00 	mov    0x88(%rdi),%rdi
  152457:	ba 10 00 00 00       	mov    $0x10,%edx
  15245c:	48 89 de             	mov    %rbx,%rsi
  15245f:	e8 cc 8b f4 ff       	call   9b030 <<kevy_embedded::store::Store>::shard_for>
  152464:	48 8b 30             	mov    (%rax),%rsi
  152467:	4c 8d 76 10          	lea    0x10(%rsi),%r14
  15246b:	8b 46 10             	mov    0x10(%rsi),%eax
  15246e:	3d fd ff ff 3f       	cmp    $0x3ffffffd,%eax
  152473:	77 5b                	ja     1524d0 <native_read_kevy+0x170>
  152475:	8d 48 01             	lea    0x1(%rax),%ecx
  152478:	f0 41 0f b1 0e       	lock cmpxchg %ecx,(%r14)
  15247d:	75 51                	jne    1524d0 <native_read_kevy+0x170>
  15247f:	0f b6 46 18          	movzbl 0x18(%rsi),%eax
  152483:	48 83 c6 20          	add    $0x20,%rsi
  152487:	48 8d 7c 24 08       	lea    0x8(%rsp),%rdi
  15248c:	48 89 da             	mov    %rbx,%rdx
  15248f:	e8 1c 75 fe ff       	call   1399b0 <<kevy_store::Store>::get_shared_with::<u64, native_read::native_read_kevy::{closure#0}>>
  152494:	44 0f b6 7c 24 08    	movzbl 0x8(%rsp),%r15d
  15249a:	0f b6 5c 24 09       	movzbl 0x9(%rsp),%ebx
  15249f:	48 8b 44 24 10       	mov    0x10(%rsp),%rax
  1524a4:	be ff ff ff ff       	mov    $0xffffffff,%esi
  1524a9:	f0 41 0f c1 36       	lock xadd %esi,(%r14)
  1524ae:	ff ce                	dec    %esi
  1524b0:	89 f1                	mov    %esi,%ecx
  1524b2:	81 e1 ff ff ff bf    	and    $0xbfffffff,%ecx
  1524b8:	f7 d9                	neg    %ecx
  1524ba:	70 83                	jo     15243f <native_read_kevy+0xdf>
  1524bc:	45 84 ff             	test   %r15b,%r15b
  1524bf:	75 20                	jne    1524e1 <native_read_kevy+0x181>
  1524c1:	48 83 c4 28          	add    $0x28,%rsp
  1524c5:	5b                   	pop    %rbx
  1524c6:	41 5c                	pop    %r12
  1524c8:	41 5d                	pop    %r13
  1524ca:	41 5e                	pop    %r14
  1524cc:	41 5f                	pop    %r15
  1524ce:	5d                   	pop    %rbp
  1524cf:	c3                   	ret
  1524d0:	4c 89 f7             	mov    %r14,%rdi
  1524d3:	49 89 f7             	mov    %rsi,%r15
  1524d6:	ff 15 9c 7f 04 00    	call   *0x47f9c(%rip)        # 19a478 <_DYNAMIC+0xdb0>
  1524dc:	4c 89 fe             	mov    %r15,%rsi
  1524df:	eb 9e                	jmp    15247f <native_read_kevy+0x11f>
  1524e1:	c6 44 24 08 00       	movb   $0x0,0x8(%rsp)
  1524e6:	88 5c 24 09          	mov    %bl,0x9(%rsp)
  1524ea:	48 89 44 24 10       	mov    %rax,0x10(%rsp)
  1524ef:	48 8d 3d 94 b9 ec ff 	lea    -0x13466c(%rip),%rdi        # 1de8a <anon.af90fc4d85263f9192b64d134a6f72ec.35.llvm.3257635555616788577+0xa3c>
  1524f6:	48 8d 0d 03 55 04 00 	lea    0x45503(%rip),%rcx        # 197a00 <anon.881b879a0ca46f28e872f9f77a2bf0a1.22.llvm.13086270915899015235+0x19c8>
  1524fd:	4c 8d 05 14 59 04 00 	lea    0x45914(%rip),%r8        # 197e18 <anon.881b879a0ca46f28e872f9f77a2bf0a1.22.llvm.13086270915899015235+0x1de0>
  152504:	48 8d 54 24 08       	lea    0x8(%rsp),%rdx
  152509:	be 2b 00 00 00       	mov    $0x2b,%esi
  15250e:	ff 15 e4 74 04 00    	call   *0x474e4(%rip)        # 1999f8 <_DYNAMIC+0x330>
  152514:	0f 0b                	ud2
  152516:	4c 89 f7             	mov    %r14,%rdi
  152519:	ff 15 b9 7e 04 00    	call   *0x47eb9(%rip)        # 19a3d8 <_DYNAMIC+0xd10>
  15251f:	e9 a6 fe ff ff       	jmp    1523ca <native_read_kevy+0x6a>
  152524:	ff 15 0e 7b 04 00    	call   *0x47b0e(%rip)        # 19a038 <_DYNAMIC+0x970>
  15252a:	89 c5                	mov    %eax,%ebp
  15252c:	40 80 f5 01          	xor    $0x1,%bpl
  152530:	e9 ae fe ff ff       	jmp    1523e3 <native_read_kevy+0x83>
  152535:	49 89 c5             	mov    %rax,%r13
  152538:	ff 15 fa 7a 04 00    	call   *0x47afa(%rip)        # 19a038 <_DYNAMIC+0x970>
  15253e:	89 c1                	mov    %eax,%ecx
  152540:	4c 89 e8             	mov    %r13,%rax
  152543:	84 c9                	test   %cl,%cl
  152545:	0f 85 dc fe ff ff    	jne    152427 <native_read_kevy+0xc7>
  15254b:	41 c6 44 24 18 01    	movb   $0x1,0x18(%r12)
  152551:	e9 d1 fe ff ff       	jmp    152427 <native_read_kevy+0xc7>
  152556:	48 89 c3             	mov    %rax,%rbx
  152559:	be ff ff ff ff       	mov    $0xffffffff,%esi
  15255e:	f0 41 0f c1 36       	lock xadd %esi,(%r14)
  152563:	ff ce                	dec    %esi
  152565:	89 f0                	mov    %esi,%eax
  152567:	25 ff ff ff bf       	and    $0xbfffffff,%eax
  15256c:	f7 d8                	neg    %eax
  15256e:	71 2f                	jno    15259f <native_read_kevy+0x23f>
  152570:	4c 89 f7             	mov    %r14,%rdi
  152573:	ff 15 27 7b 04 00    	call   *0x47b27(%rip)        # 19a0a0 <_DYNAMIC+0x9d8>
  152579:	eb 24                	jmp    15259f <native_read_kevy+0x23f>
  15257b:	48 89 c3             	mov    %rax,%rbx
  15257e:	40 0f b6 f5          	movzbl %bpl,%esi
  152582:	4c 89 f7             	mov    %r14,%rdi
  152585:	e8 26 92 fe ff       	call   13b7b0 <core::ptr::drop_glue::<std::sync::poison::rwlock::RwLockWriteGuard<kevy_embedded::store_inner::Inner>>>
  15258a:	eb 13                	jmp    15259f <native_read_kevy+0x23f>
  15258c:	ff 15 36 74 04 00    	call   *0x47436(%rip)        # 1999c8 <_DYNAMIC+0x300>
  152592:	48 89 c3             	mov    %rax,%rbx
  152595:	48 8d 7c 24 08       	lea    0x8(%rsp),%rdi
  15259a:	e8 01 97 fe ff       	call   13bca0 <core::ptr::drop_glue::<kevy_store::error::KevyError>>
  15259f:	48 89 df             	mov    %rbx,%rdi
  1525a2:	e8 79 eb 03 00       	call   191120 <_Unwind_Resume@plt>
  1525a7:	ff 15 1b 74 04 00    	call   *0x4741b(%rip)        # 1999c8 <_DYNAMIC+0x300>

Disassembly of section .init:

Disassembly of section .fini:

Disassembly of section .plt:
