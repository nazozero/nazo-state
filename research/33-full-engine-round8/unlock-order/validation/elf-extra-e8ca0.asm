
research/33-full-engine-round8/unlock-order/bin/bench-unlock-order-normal:     file format elf64-x86-64


Disassembly of section .text:

00000000000e8ca0 <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>>:
   e8ca0:	41 57                	push   %r15
   e8ca2:	41 56                	push   %r14
   e8ca4:	41 54                	push   %r12
   e8ca6:	53                   	push   %rbx
   e8ca7:	50                   	push   %rax
   e8ca8:	48 89 fb             	mov    %rdi,%rbx
   e8cab:	4c 8b 7f 08          	mov    0x8(%rdi),%r15
   e8caf:	48 8b 47 18          	mov    0x18(%rdi),%rax
   e8cb3:	4c 29 f8             	sub    %r15,%rax
   e8cb6:	74 42                	je     e8cfa <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0x5a>
   e8cb8:	48 c1 e8 04          	shr    $0x4,%rax
   e8cbc:	49 83 c7 18          	add    $0x18,%r15
   e8cc0:	41 bc 01 00 00 00    	mov    $0x1,%r12d
   e8cc6:	49 29 c4             	sub    %rax,%r12
   e8cc9:	0f 1f 80 00 00 00 00 	nopl   0x0(%rax)
   e8cd0:	49 8b 7f f0          	mov    -0x10(%r15),%rdi
   e8cd4:	48 c7 c0 f8 ff ff ff 	mov    $0xfffffffffffffff8,%rax
   e8cdb:	f0 48 0f c1 07       	lock xadd %rax,(%rdi)
   e8ce0:	a8 01                	test   $0x1,%al
   e8ce2:	75 0f                	jne    e8cf3 <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0x53>
   e8ce4:	49 83 c7 10          	add    $0x10,%r15
   e8ce8:	49 ff c4             	inc    %r12
   e8ceb:	49 83 fc 01          	cmp    $0x1,%r12
   e8cef:	75 df                	jne    e8cd0 <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0x30>
   e8cf1:	eb 07                	jmp    e8cfa <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0x5a>
   e8cf3:	e8 68 5b 03 00       	call   11e860 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow>
   e8cf8:	eb ea                	jmp    e8ce4 <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0x44>
   e8cfa:	48 83 7b 10 00       	cmpq   $0x0,0x10(%rbx)
   e8cff:	74 14                	je     e8d15 <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0x75>
   e8d01:	48 8b 3b             	mov    (%rbx),%rdi
   e8d04:	48 83 c4 08          	add    $0x8,%rsp
   e8d08:	5b                   	pop    %rbx
   e8d09:	41 5c                	pop    %r12
   e8d0b:	41 5e                	pop    %r14
   e8d0d:	41 5f                	pop    %r15
   e8d0f:	ff 25 9b a0 17 00    	jmp    *0x17a09b(%rip)        # 262db0 <free@GLIBC_2.2.5>
   e8d15:	48 83 c4 08          	add    $0x8,%rsp
   e8d19:	5b                   	pop    %rbx
   e8d1a:	41 5c                	pop    %r12
   e8d1c:	41 5e                	pop    %r14
   e8d1e:	41 5f                	pop    %r15
   e8d20:	c3                   	ret
   e8d21:	49 89 c6             	mov    %rax,%r14
   e8d24:	4d 85 e4             	test   %r12,%r12
   e8d27:	75 18                	jne    e8d41 <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0xa1>
   e8d29:	48 83 7b 10 00       	cmpq   $0x0,0x10(%rbx)
   e8d2e:	74 09                	je     e8d39 <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0x99>
   e8d30:	48 8b 3b             	mov    (%rbx),%rdi
   e8d33:	ff 15 77 a0 17 00    	call   *0x17a077(%rip)        # 262db0 <free@GLIBC_2.2.5>
   e8d39:	4c 89 f7             	mov    %r14,%rdi
   e8d3c:	e8 ef 0f 17 00       	call   259d30 <_Unwind_Resume@plt>
   e8d41:	49 f7 dc             	neg    %r12
   e8d44:	eb 09                	jmp    e8d4f <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0xaf>
   e8d46:	49 83 c7 10          	add    $0x10,%r15
   e8d4a:	49 ff cc             	dec    %r12
   e8d4d:	74 da                	je     e8d29 <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0x89>
   e8d4f:	49 8b 3f             	mov    (%r15),%rdi
   e8d52:	48 c7 c0 f8 ff ff ff 	mov    $0xfffffffffffffff8,%rax
   e8d59:	f0 48 0f c1 07       	lock xadd %rax,(%rdi)
   e8d5e:	a8 01                	test   $0x1,%al
   e8d60:	74 e4                	je     e8d46 <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0xa6>
   e8d62:	e8 f9 5a 03 00       	call   11e860 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow>
   e8d67:	eb dd                	jmp    e8d46 <core::ptr::drop_glue::<core::iter::adapters::rev::Rev<alloc::vec::into_iter::IntoIter<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>+0xa6>
   e8d69:	ff 15 61 a1 17 00    	call   *0x17a161(%rip)        # 262ed0 <_DYNAMIC+0x318>
