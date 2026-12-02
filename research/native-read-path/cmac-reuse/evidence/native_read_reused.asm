
/tmp/nazo-native-read/cmac-target/release/native-read:     file format elf64-x86-64


Disassembly of section .text:

0000000000050520 <native_read_reused>:
   50520:	55                   	push   %rbp
   50521:	41 57                	push   %r15
   50523:	41 56                	push   %r14
   50525:	53                   	push   %rbx
   50526:	48 81 ec d8 00 00 00 	sub    $0xd8,%rsp
   5052d:	49 89 f6             	mov    %rsi,%r14
   50530:	48 89 fb             	mov    %rdi,%rbx
   50533:	48 83 c7 40          	add    $0x40,%rdi
   50537:	48 8d 44 24 08       	lea    0x8(%rsp),%rax
   5053c:	0f 57 c0             	xorps  %xmm0,%xmm0
   5053f:	0f 11 44 24 08       	movups %xmm0,0x8(%rsp)
   50544:	0f 28 43 20          	movaps 0x20(%rbx),%xmm0
   50548:	0f 29 84 24 b0 00 00 	movaps %xmm0,0xb0(%rsp)
   5054f:	00
   50550:	0f 28 4b 30          	movaps 0x30(%rbx),%xmm1
   50554:	0f 29 8c 24 c0 00 00 	movaps %xmm1,0xc0(%rsp)
   5055b:	00
   5055c:	48 89 3c 24          	mov    %rdi,(%rsp)
   50560:	0f 11 44 24 18       	movups %xmm0,0x18(%rsp)
   50565:	0f 11 4c 24 28       	movups %xmm1,0x28(%rsp)
   5056a:	48 8d 4c 24 38       	lea    0x38(%rsp),%rcx
   5056f:	48 c7 44 24 38 10 00 	movq   $0x10,0x38(%rsp)
   50576:	00 00
   50578:	c6 44 24 48 08       	movb   $0x8,0x48(%rsp)
   5057d:	48 8b 16             	mov    (%rsi),%rdx
   50580:	48 89 54 24 40       	mov    %rdx,0x40(%rsp)
   50585:	48 89 44 24 50       	mov    %rax,0x50(%rsp)
   5058a:	48 89 4c 24 58       	mov    %rcx,0x58(%rsp)
   5058f:	48 c7 44 24 60 01 00 	movq   $0x1,0x60(%rsp)
   50596:	00 00
   50598:	48 8d 74 24 50       	lea    0x50(%rsp),%rsi
   5059d:	e8 8e 71 fe ff       	call   37730 <<aes::Aes128Enc as cipher::block::BlockCipherEncrypt>::encrypt_with_backend::<<cmac_reused::block_api::CmacCore<_> as digest::block_api::UpdateCore>::update_blocks::Closure<typenum::uint::UInt<typenum::uint::UInt<typenum::uint::UInt<typenum::uint::UInt<typenum::uint::UInt<typenum::uint::UTerm, typenum::bit::B1>, typenum::bit::B0>, typenum::bit::B0>, typenum::bit::B0>, typenum::bit::B0>>>>
   505a2:	c6 44 24 48 08       	movb   $0x8,0x48(%rsp)
   505a7:	49 8b 46 08          	mov    0x8(%r14),%rax
   505ab:	48 89 44 24 38       	mov    %rax,0x38(%rsp)
   505b0:	48 8b 44 24 40       	mov    0x40(%rsp),%rax
   505b5:	48 89 84 24 90 00 00 	mov    %rax,0x90(%rsp)
   505bc:	00
   505bd:	0f b6 44 24 48       	movzbl 0x48(%rsp),%eax
   505c2:	88 84 24 98 00 00 00 	mov    %al,0x98(%rsp)
   505c9:	8b 44 24 49          	mov    0x49(%rsp),%eax
   505cd:	89 84 24 99 00 00 00 	mov    %eax,0x99(%rsp)
   505d4:	0f b7 44 24 4d       	movzwl 0x4d(%rsp),%eax
   505d9:	66 89 84 24 9d 00 00 	mov    %ax,0x9d(%rsp)
   505e0:	00
   505e1:	0f b6 44 24 4f       	movzbl 0x4f(%rsp),%eax
   505e6:	88 84 24 9f 00 00 00 	mov    %al,0x9f(%rsp)
   505ed:	48 8b 44 24 30       	mov    0x30(%rsp),%rax
   505f2:	48 89 84 24 80 00 00 	mov    %rax,0x80(%rsp)
   505f9:	00
   505fa:	48 8b 44 24 38       	mov    0x38(%rsp),%rax
   505ff:	48 89 84 24 88 00 00 	mov    %rax,0x88(%rsp)
   50606:	00
   50607:	0f 10 04 24          	movups (%rsp),%xmm0
   5060b:	f3 0f 6f 4c 24 10    	movdqu 0x10(%rsp),%xmm1
   50611:	f3 0f 6f 54 24 20    	movdqu 0x20(%rsp),%xmm2
   50617:	66 0f 7f 54 24 70    	movdqa %xmm2,0x70(%rsp)
   5061d:	66 0f 7f 4c 24 60    	movdqa %xmm1,0x60(%rsp)
   50623:	0f 29 44 24 50       	movaps %xmm0,0x50(%rsp)
   50628:	48 8d bc 24 a0 00 00 	lea    0xa0(%rsp),%rdi
   5062f:	00
   50630:	48 8d 74 24 50       	lea    0x50(%rsp),%rsi
   50635:	e8 56 ec ff ff       	call   4f290 <<cmac_reused::Cmac<cmac_reused::block_api::CipherRef<aes::Aes128Enc>> as digest::FixedOutput>::finalize_fixed>
   5063a:	4c 8b bc 24 a0 00 00 	mov    0xa0(%rsp),%r15
   50641:	00
   50642:	49 0f cf             	bswap  %r15
   50645:	4c 89 ff             	mov    %r15,%rdi
   50648:	48 c1 ef 20          	shr    $0x20,%rdi
   5064c:	48 8b 43 18          	mov    0x18(%rbx),%rax
   50650:	8d 48 ff             	lea    -0x1(%rax),%ecx
   50653:	21 cf                	and    %ecx,%edi
   50655:	48 85 c0             	test   %rax,%rax
   50658:	0f 84 65 01 00 00    	je     507c3 <native_read_reused+0x2a3>
   5065e:	48 8b 43 10          	mov    0x10(%rbx),%rax
   50662:	48 c1 e7 07          	shl    $0x7,%rdi
   50666:	48 8d 1c 38          	lea    (%rax,%rdi,1),%rbx
   5066a:	48 8b 04 38          	mov    (%rax,%rdi,1),%rax
   5066e:	89 c1                	mov    %eax,%ecx
   50670:	83 e1 08             	and    $0x8,%ecx
   50673:	c1 e9 03             	shr    $0x3,%ecx
   50676:	48 83 f8 f0          	cmp    $0xfffffffffffffff0,%rax
   5067a:	0f 93 c2             	setae  %dl
   5067d:	08 ca                	or     %cl,%dl
   5067f:	74 0a                	je     5068b <native_read_reused+0x16b>
   50681:	48 89 df             	mov    %rbx,%rdi
   50684:	e8 77 91 ff ff       	call   49800 <<parking_lot::raw_rwlock::RawRwLock>::lock_shared_slow>
   50689:	eb 0b                	jmp    50696 <native_read_reused+0x176>
   5068b:	48 8d 48 10          	lea    0x10(%rax),%rcx
   5068f:	f0 48 0f b1 0b       	lock cmpxchg %rcx,(%rbx)
   50694:	75 eb                	jne    50681 <native_read_reused+0x161>
   50696:	4c 89 f8             	mov    %r15,%rax
   50699:	48 c1 e8 39          	shr    $0x39,%rax
   5069d:	48 8b 4b 08          	mov    0x8(%rbx),%rcx
   506a1:	48 8b 53 10          	mov    0x10(%rbx),%rdx
   506a5:	66 0f 6e c0          	movd   %eax,%xmm0
   506a9:	66 0f 60 c0          	punpcklbw %xmm0,%xmm0
   506ad:	f2 0f 70 c0 00       	pshuflw $0x0,%xmm0,%xmm0
   506b2:	66 0f 70 c0 44       	pshufd $0x44,%xmm0,%xmm0
   506b7:	49 8b 36             	mov    (%r14),%rsi
   506ba:	49 8b 7e 08          	mov    0x8(%r14),%rdi
   506be:	31 c0                	xor    %eax,%eax
   506c0:	66 0f 76 c9          	pcmpeqd %xmm1,%xmm1
   506c4:	45 31 c0             	xor    %r8d,%r8d
   506c7:	49 21 d7             	and    %rdx,%r15
   506ca:	f3 42 0f 6f 14 39    	movdqu (%rcx,%r15,1),%xmm2
   506d0:	66 0f 6f da          	movdqa %xmm2,%xmm3
   506d4:	66 0f 74 d8          	pcmpeqb %xmm0,%xmm3
   506d8:	66 44 0f d7 cb       	pmovmskb %xmm3,%r9d
   506dd:	45 85 c9             	test   %r9d,%r9d
   506e0:	74 3e                	je     50720 <native_read_reused+0x200>
   506e2:	f3 45 0f bc d1       	tzcnt  %r9d,%r10d
   506e7:	4d 01 fa             	add    %r15,%r10
   506ea:	49 21 d2             	and    %rdx,%r10
   506ed:	49 c1 e2 06          	shl    $0x6,%r10
   506f1:	49 89 ce             	mov    %rcx,%r14
   506f4:	4d 29 d6             	sub    %r10,%r14
   506f7:	4d 8b 56 f8          	mov    -0x8(%r14),%r10
   506fb:	49 31 fa             	xor    %rdi,%r10
   506fe:	4d 8b 5e f0          	mov    -0x10(%r14),%r11
   50702:	49 31 f3             	xor    %rsi,%r11
   50705:	4d 09 d3             	or     %r10,%r11
   50708:	74 31                	je     5073b <native_read_reused+0x21b>
   5070a:	45 8d 51 ff          	lea    -0x1(%r9),%r10d
   5070e:	66 45 21 ca          	and    %r9w,%r10w
   50712:	45 89 d1             	mov    %r10d,%r9d
   50715:	75 cb                	jne    506e2 <native_read_reused+0x1c2>
   50717:	66 0f 1f 84 00 00 00 	nopw   0x0(%rax,%rax,1)
   5071e:	00 00
   50720:	66 0f 74 d1          	pcmpeqb %xmm1,%xmm2
   50724:	66 44 0f d7 ca       	pmovmskb %xmm2,%r9d
   50729:	45 85 c9             	test   %r9d,%r9d
   5072c:	75 61                	jne    5078f <native_read_reused+0x26f>
   5072e:	4d 01 c7             	add    %r8,%r15
   50731:	49 83 c7 10          	add    $0x10,%r15
   50735:	49 83 c0 10          	add    $0x10,%r8
   50739:	eb 8c                	jmp    506c7 <native_read_reused+0x1a7>
   5073b:	41 8b 6e e0          	mov    -0x20(%r14),%ebp
   5073f:	83 fd ff             	cmp    $0xffffffff,%ebp
   50742:	74 20                	je     50764 <native_read_reused+0x244>
   50744:	4d 8b 7e d8          	mov    -0x28(%r14),%r15
   50748:	bf 01 00 00 00       	mov    $0x1,%edi
   5074d:	e8 de e9 01 00       	call   6f130 <<std::sys::pal::unix::time::Timespec>::now>
   50752:	4c 39 f8             	cmp    %r15,%rax
   50755:	75 08                	jne    5075f <native_read_reused+0x23f>
   50757:	39 ea                	cmp    %ebp,%edx
   50759:	72 09                	jb     50764 <native_read_reused+0x244>
   5075b:	31 c0                	xor    %eax,%eax
   5075d:	eb 30                	jmp    5078f <native_read_reused+0x26f>
   5075f:	4c 39 f8             	cmp    %r15,%rax
   50762:	7d f7                	jge    5075b <native_read_reused+0x23b>
   50764:	49 8b 4e d0          	mov    -0x30(%r14),%rcx
   50768:	48 c7 c0 ff ff ff ff 	mov    $0xffffffffffffffff,%rax
   5076f:	48 83 f9 10          	cmp    $0x10,%rcx
   50773:	72 1a                	jb     5078f <native_read_reused+0x26f>
   50775:	49 8b 56 c8          	mov    -0x38(%r14),%rdx
   50779:	48 8b 32             	mov    (%rdx),%rsi
   5077c:	48 c1 c6 11          	rol    $0x11,%rsi
   50780:	48 89 c8             	mov    %rcx,%rax
   50783:	48 c1 e0 20          	shl    $0x20,%rax
   50787:	48 33 44 0a f8       	xor    -0x8(%rdx,%rcx,1),%rax
   5078c:	48 31 f0             	xor    %rsi,%rax
   5078f:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   50796:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   5079b:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   5079f:	48 83 f9 12          	cmp    $0x12,%rcx
   507a3:	74 0e                	je     507b3 <native_read_reused+0x293>
   507a5:	48 81 c4 d8 00 00 00 	add    $0xd8,%rsp
   507ac:	5b                   	pop    %rbx
   507ad:	41 5e                	pop    %r14
   507af:	41 5f                	pop    %r15
   507b1:	5d                   	pop    %rbp
   507b2:	c3                   	ret
   507b3:	48 89 df             	mov    %rbx,%rdi
   507b6:	48 89 c3             	mov    %rax,%rbx
   507b9:	e8 d2 94 ff ff       	call   49c90 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   507be:	48 89 d8             	mov    %rbx,%rax
   507c1:	eb e2                	jmp    507a5 <native_read_reused+0x285>
   507c3:	48 8d 15 a6 ba 03 00 	lea    0x3baa6(%rip),%rdx        # 8c270 <anon.649ecabb9e332bb1a240e71ce869be46.1812.llvm.17552640369805532478+0x530>
   507ca:	31 f6                	xor    %esi,%esi
   507cc:	ff 15 ce e3 03 00    	call   *0x3e3ce(%rip)        # 8eba0 <_DYNAMIC+0x240>
   507d2:	48 c7 c1 f0 ff ff ff 	mov    $0xfffffffffffffff0,%rcx
   507d9:	f0 48 0f c1 0b       	lock xadd %rcx,(%rbx)
   507de:	49 89 c6             	mov    %rax,%r14
   507e1:	48 83 e1 f2          	and    $0xfffffffffffffff2,%rcx
   507e5:	48 83 f9 12          	cmp    $0x12,%rcx
   507e9:	74 08                	je     507f3 <native_read_reused+0x2d3>
   507eb:	4c 89 f7             	mov    %r14,%rdi
   507ee:	e8 fd 9c 03 00       	call   8a4f0 <_Unwind_Resume@plt>
   507f3:	48 89 df             	mov    %rbx,%rdi
   507f6:	e8 95 94 ff ff       	call   49c90 <<parking_lot::raw_rwlock::RawRwLock>::unlock_shared_slow>
   507fb:	eb ee                	jmp    507eb <native_read_reused+0x2cb>
   507fd:	ff 15 35 e4 03 00    	call   *0x3e435(%rip)        # 8ec38 <_DYNAMIC+0x2d8>

Disassembly of section .init:

Disassembly of section .fini:

Disassembly of section .plt:
