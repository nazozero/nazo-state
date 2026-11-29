; STATIC selected instructions from the C1 measured ELF.
; source_commit: fb36243217146078742078e290151b63f491d231
; binary_sha256: fb03adf898ef150eb24eaf95da351d6ba9ce0728183f7f1e92e30d58aadbc879
; Address and mnemonic/operand text from GNU objdump 2.44, Intel syntax.
; Raw bytes and symbol annotations are omitted; instructions are not synthesized.
; See BINARY.md and binary_receipt.json for interpretation, scope and exact ranges.

; u64 mode 0 actual rebuild call
; range [0xe6712, 0xe6717)
   e6712:	call   dedf0

; u64 mode 1 actual rebuild call
; range [0xe6b92, 0xe6b97)
   e6b92:	call   df6d0

; u64 mode 2 actual rebuild call
; range [0xe7082, 0xe7087)
   e7082:	call   e0070

; u64 mode 3 actual rebuild call
; range [0xe7324, 0xe7329)
   e7324:	call   e0070

; mode 0 in-place owner drain and projected/fallback routing
; range [0xdf526, 0xdf5a9)
   df526:	mov    rbx,QWORD PTR [r11+r13*8]
   df52a:	mov    QWORD PTR [r11+r13*8],0x0
   df532:	test   rbx,rbx
   df535:	je     df519
   df537:	mov    rdi,r10
   df53a:	cmp    r15d,r12d
   df53d:	jbe    df575
   df53f:	test   r9b,r9b
   df542:	je     df56f
   df544:	mov    rdx,QWORD PTR [rsp+0x30]
   df549:	shrx   rdi,rbx,rdx
   df54e:	and    edi,0xf
   df551:	mov    rdx,QWORD PTR [rsp+0x38]
   df556:	shrx   rdi,rdi,rdx
   df55b:	mov    rdx,QWORD PTR [rsp+0x28]
   df560:	andn   edi,edx,edi
   df565:	shlx   rdi,rdi,r12
   df56a:	or     rdi,rcx
   df56d:	jmp    df575
   df56f:	mov    rdi,QWORD PTR [rbx]
   df572:	and    rdi,r8
   df575:	cmp    rdi,rsi
   df578:	jae    df683
   df57e:	lea    r14,[rdi+rdi*2]
   df582:	shl    r14,0x6
   df586:	lea    rdi,[rax+r14*1]
   df58a:	vpcmpeqw ymm1,ymm0,YMMWORD PTR [rax+r14*1]
   df590:	vpmovmskb r14d,ymm1
   df594:	test   r14d,r14d
   df597:	jne    df500
   df59d:	mov    r14,QWORD PTR [rdi+0x28]
   df5a1:	mov    QWORD PTR [rbx+0x30],r14
   df5a5:	mov    QWORD PTR [rdi+0x28],rbx

; mode 0 old spill hash and next loads
; range [0xdf5f8, 0xdf619)
   df5f8:	mov    r10,QWORD PTR [rcx]
   df5fb:	mov    rdi,QWORD PTR [rcx+0x30]
   df5ff:	mov    QWORD PTR [rcx+0x30],0x0
   df607:	mov    r11,r10
   df60a:	and    r11,r8
   df60d:	lea    rbx,[r11+r11*2]
   df611:	shl    rbx,0x6
   df615:	lea    r11,[rax+rbx*1]

; mode 1 destination explicit route maintenance
; range [0xdfe3e, 0xdfe66)
   dfe3e:	shl    r15d,0x2
   dfe42:	mov    ecx,0xf
   dfe47:	shlx   rdx,rcx,r15
   dfe4c:	andn   rdx,rdx,QWORD PTR [rdi+0x20]
   dfe52:	shlx   r9,r13,r15
   dfe57:	or     r9,rdx
   dfe5a:	mov    rdx,QWORD PTR [rsp+0x128]
   dfe62:	mov    QWORD PTR [rdi+0x20],r9

; mode 1 in-place owner drain and explicit/fallback routing
; range [0xdfe78, 0xdfef4)
   dfe78:	mov    r9,QWORD PTR [r8+r14*2+0x40]
   dfe7d:	mov    QWORD PTR [r8+r14*2+0x40],0x0
   dfe86:	test   r9,r9
   dfe89:	je     dfe66
   dfe8b:	shrx   r13,QWORD PTR [r8+0x20],r14
   dfe91:	and    r13d,0xf
   dfe95:	mov    rdi,r10
   dfe98:	cmp    r12d,edx
   dfe9b:	jbe    dfeca
   dfe9d:	cmp    BYTE PTR [rsp+0x17],0x0
   dfea2:	je     dfec4
   dfea4:	mov    rcx,QWORD PTR [rsp+0x38]
   dfea9:	shrx   rdi,r13,rcx
   dfeae:	mov    rcx,QWORD PTR [rsp+0x30]
   dfeb3:	andn   edi,ecx,edi
   dfeb8:	shlx   rdi,rdi,rdx
   dfebd:	or     rdi,QWORD PTR [rsp+0x20]
   dfec2:	jmp    dfeca
   dfec4:	mov    rdi,QWORD PTR [r9]
   dfec7:	and    rdi,r11
   dfeca:	cmp    rdi,QWORD PTR [rsp+0x18]
   dfecf:	jae    e001c
   dfed5:	lea    r15,[rdi+rdi*2]
   dfed9:	shl    r15,0x6
   dfedd:	lea    rdi,[rax+r15*1]
   dfee1:	vpcmpeqw ymm1,ymm0,YMMWORD PTR [rax+r15*1]
   dfee7:	vpmovmskb r15d,ymm1
   dfeeb:	test   r15d,r15d
   dfeee:	jne    dfe10

; mode 1 old spill hash and next loads
; range [0xdff8b, 0xdffa0)
   dff8b:	mov    r9,QWORD PTR [rdi]
   dff8e:	mov    rcx,QWORD PTR [rdi+0x30]
   dff92:	mov    QWORD PTR [rdi+0x30],0x0
   dff9a:	mov    r8,r9
   dff9d:	and    r8,r11

; mode 2 shared eager main-owner routing
; range [0xe06aa, 0xe06e6)
   e06aa:	mov    rbx,QWORD PTR [r10+r11*8-0x8]
   e06af:	mov    QWORD PTR [r10+r11*8-0x8],0x0
   e06b8:	test   rbx,rbx
   e06bb:	je     e06ff
   e06bd:	mov    r14,r9
   e06c0:	cmp    r15d,edx
   e06c3:	jbe    e06c8
   e06c5:	mov    r14,QWORD PTR [rbx]
   e06c8:	and    r14,rsi
   e06cb:	lea    r12,[r14+r14*2]
   e06cf:	shl    r12,0x6
   e06d3:	lea    r14,[rcx+r12*1]
   e06d7:	vpcmpeqw ymm1,ymm0,YMMWORD PTR [rcx+r12*1]
   e06dd:	vpmovmskb r12d,ymm1
   e06e1:	test   r12d,r12d
   e06e4:	je     e0760

; mode 3 single-head pop
; range [0xe7329, 0xe733a)
   e7329:	mov    rax,QWORD PTR [r14+0x40]
   e732d:	test   rax,rax
   e7330:	je     e733a
   e7332:	mov    rdx,QWORD PTR [rax]
   e7335:	jmp    e771b

; mode 3 new-slab link loop start, not color selection
; range [0xe766e, 0xe76a6)
   e766e:	mov    rdi,rcx
   e7671:	shl    rdi,0x4
   e7675:	mov    r8d,0x200
   e767b:	xor    esi,esi
   e767d:	mov    r9,rax
   e7680:	mov    r13,QWORD PTR [rsp+0x8]
   e7685:	mov    rbp,QWORD PTR [rsp]
   e7689:	nop    DWORD PTR [rax+0x0]
   e7690:	mov    QWORD PTR [r9],rdx
   e7693:	lea    rdx,[r9+rcx*1]
   e7697:	mov    QWORD PTR [r9+rcx*1],r9
   e769b:	mov    QWORD PTR [rcx+rdx*1],rdx
   e769f:	add    rdx,rcx
   e76a2:	mov    QWORD PTR [rcx+rdx*1],rdx

; mode 3 new-slab loop end and single-head publication
; range [0xe76f6, 0xe7738)
   e76f6:	mov    QWORD PTR [rcx+rdx*1],rdx
   e76fa:	add    rdx,rcx
   e76fd:	sub    rsi,rdi
   e7700:	add    r9,rdi
   e7703:	add    r8,0xfffffffffffffff0
   e7707:	jne    e7690
   e7709:	mov    rdx,rax
   e770c:	sub    rdx,rcx
   e770f:	sub    rdx,rcx
   e7712:	sub    rdx,rsi
   e7715:	sub    rax,rcx
   e7718:	sub    rax,rsi
   e771b:	mov    QWORD PTR [r14+0x40],rdx
   e771f:	mov    QWORD PTR [rax],r15
   e7722:	mov    QWORD PTR [rax+0x8],r12
   e7726:	vmovdqu ymm0,YMMWORD PTR [rbp+0x0]
   e772b:	vmovdqu YMMWORD PTR [rax+0x10],ymm0
   e7730:	mov    QWORD PTR [rax+0x30],0x0

; mode 3 single-head return after owned value load
; range [0xe799d, 0xe79ba)
   e799d:	vmovups ymm0,YMMWORD PTR [r8+0x10]
   e79a3:	vmovups YMMWORD PTR [rsp],ymm0
   e79a8:	mov    rax,QWORD PTR [rsi+0x40]
   e79ac:	mov    QWORD PTR [r8],rax
   e79af:	mov    QWORD PTR [rsi+0x40],r8
   e79b3:	dec    QWORD PTR [rsi+0xd0]

; colored new-slab shift-based class and head update
; range [0xd5f4b, 0xd5f9b)
   d5f4b:	mov    rcx,QWORD PTR [r15+0xa8]
   d5f52:	mov    edx,DWORD PTR [r15+0xb0]
   d5f59:	and    edx,0x3f
   d5f5c:	lea    rsi,[rcx+rcx*2]
   d5f60:	add    rsi,rax
   d5f63:	lea    rdi,[rcx*4+0x0]
   d5f6b:	lea    r8,[rax+rcx*2]
   d5f6f:	add    rcx,rax
   d5f72:	mov    r9d,0x200
   d5f78:	xor    r10d,r10d
   d5f7b:	nop    DWORD PTR [rax+rax*1+0x0]
   d5f80:	lea    r11,[rax+r10*1]
   d5f84:	shrx   r12,r11,rdx
   d5f89:	and    r12d,0xf
   d5f8d:	mov    r13,QWORD PTR [r15+r12*8+0x28]
   d5f92:	mov    QWORD PTR [rax+r10*1],r13
   d5f96:	mov    QWORD PTR [r15+r12*8+0x28],r11

; colored vacant-slot pop and native node initialization
; range [0xd5ff5, 0xd6029)
   d5ff5:	mov    rax,QWORD PTR [r15+r14*8+0x28]
   d5ffa:	test   rax,rax
   d5ffd:	je     d603d
   d5fff:	mov    rcx,QWORD PTR [rax]
   d6002:	mov    QWORD PTR [r15+r14*8+0x28],rcx
   d6007:	vmovups ymm0,YMMWORD PTR [rbx]
   d600b:	vmovups ymm1,YMMWORD PTR [rbx+0x18]
   d6010:	vmovups YMMWORD PTR [rax+0x18],ymm1
   d6015:	vmovups YMMWORD PTR [rax],ymm0
   d6019:	add    rsp,0x10
   d601d:	pop    rbx
   d601e:	pop    r12
   d6020:	pop    r13
   d6022:	pop    r14
   d6024:	pop    r15
   d6026:	vzeroupper

; colored remove shift-based return
; range [0xe697d, 0xe69ab)
   e697d:	movzx  eax,BYTE PTR [rsi+0xc8]
   e6984:	vmovups ymm0,YMMWORD PTR [r8+0x10]
   e698a:	vmovups YMMWORD PTR [rsp],ymm0
   e698f:	shrx   rax,r8,rax
   e6994:	and    eax,0xf
   e6997:	mov    rcx,QWORD PTR [rsi+rax*8+0x40]
   e699c:	mov    QWORD PTR [r8],rcx
   e699f:	mov    QWORD PTR [rsi+rax*8+0x40],r8
   e69a4:	dec    QWORD PTR [rsi+0xd0]

; mode 0 remaining new-Tile template and full-extent vector transfer
; range [0xdef10, 0xdef8c)
   def10:	vmovdqa YMMWORD PTR [r10+0x60],ymm0
   def16:	vmovdqa YMMWORD PTR [r10+0x40],ymm0
   def1c:	vmovdqa YMMWORD PTR [r10+0x20],ymm0
   def22:	vmovdqa YMMWORD PTR [r10],ymm0
   def27:	vmovdqu YMMWORD PTR [rsp+0x50],ymm0
   def2d:	vmovdqa YMMWORD PTR [rsp+0x40],ymm0
   def33:	vmovaps ymm1,YMMWORD PTR [rsp+0xa0]
   def3c:	vmovaps ymm2,YMMWORD PTR [rsp+0xe0]
   def45:	vmovaps YMMWORD PTR [r11+0x60],ymm1
   def4b:	vmovaps YMMWORD PTR [r11+0xa0],ymm2
   def54:	vmovaps ymm1,YMMWORD PTR [rsp+0x80]
   def5d:	vmovaps ymm2,YMMWORD PTR [rsp+0xc0]
   def66:	vmovaps YMMWORD PTR [r11+0x80],ymm2
   def6f:	vmovaps YMMWORD PTR [r11+0x40],ymm1
   def75:	vmovaps ymm1,YMMWORD PTR [rsp+0x60]
   def7b:	vmovaps YMMWORD PTR [r11+0x20],ymm1
   def81:	vmovaps ymm1,YMMWORD PTR [rsp+0x40]
   def87:	vmovaps YMMWORD PTR [r11],ymm1

; mode 2 corresponding new-Tile initialization
; range [0xe0160, 0xe01d4)
   e0160:	vmovdqa YMMWORD PTR [r10+0x60],ymm0
   e0166:	vmovdqa YMMWORD PTR [r10+0x40],ymm0
   e016c:	vmovdqa YMMWORD PTR [r10+0x20],ymm0
   e0172:	vmovdqa YMMWORD PTR [r10],ymm0
   e0177:	vmovdqu YMMWORD PTR [rsp+0x10],ymm0
   e017d:	vmovdqa YMMWORD PTR [rsp],ymm0
   e0182:	vmovaps ymm1,YMMWORD PTR [rsp+0x60]
   e0188:	vmovaps ymm2,YMMWORD PTR [rsp+0xa0]
   e0191:	vmovaps YMMWORD PTR [r11+0x60],ymm1
   e0197:	vmovaps YMMWORD PTR [r11+0xa0],ymm2
   e01a0:	vmovaps ymm1,YMMWORD PTR [rsp+0x40]
   e01a6:	vmovaps ymm2,YMMWORD PTR [rsp+0x80]
   e01af:	vmovaps YMMWORD PTR [r11+0x80],ymm2
   e01b8:	vmovaps YMMWORD PTR [r11+0x40],ymm1
   e01be:	vmovaps ymm1,YMMWORD PTR [rsp+0x20]
   e01c4:	vmovaps YMMWORD PTR [r11+0x20],ymm1
   e01ca:	vmovaps ymm1,YMMWORD PTR [rsp]
   e01cf:	vmovaps YMMWORD PTR [r11],ymm1
