
/workspace/scratch/9a14c82de1a3/nazo-state/research/33-full-engine-round8/unlock-order/bin/bench-unlock-order-normal:     file format elf64-x86-64


Disassembly of section .text:

00000000000e80f0 <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>>:
   e80f0:	41 57                	push   %r15
   e80f2:	41 56                	push   %r14
   e80f4:	41 55                	push   %r13
   e80f6:	41 54                	push   %r12
   e80f8:	53                   	push   %rbx
   e80f9:	49 89 fe             	mov    %rdi,%r14
   e80fc:	48 8b 5f 08          	mov    0x8(%rdi),%rbx
   e8100:	48 8b 47 10          	mov    0x10(%rdi),%rax
   e8104:	48 85 c0             	test   %rax,%rax
   e8107:	74 42                	je     e814b <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0x5b>
   e8109:	4c 8d 63 18          	lea    0x18(%rbx),%r12
   e810d:	41 bd 01 00 00 00    	mov    $0x1,%r13d
   e8113:	49 29 c5             	sub    %rax,%r13
   e8116:	66 2e 0f 1f 84 00 00 	cs nopw 0x0(%rax,%rax,1)
   e811d:	00 00 00 
   e8120:	49 8b 7c 24 f0       	mov    -0x10(%r12),%rdi
   e8125:	48 c7 c0 f8 ff ff ff 	mov    $0xfffffffffffffff8,%rax
   e812c:	f0 48 0f c1 07       	lock xadd %rax,(%rdi)
   e8131:	a8 01                	test   $0x1,%al
   e8133:	75 0f                	jne    e8144 <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0x54>
   e8135:	49 83 c4 10          	add    $0x10,%r12
   e8139:	49 ff c5             	inc    %r13
   e813c:	49 83 fd 01          	cmp    $0x1,%r13
   e8140:	75 de                	jne    e8120 <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0x30>
   e8142:	eb 07                	jmp    e814b <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0x5b>
   e8144:	e8 17 67 03 00       	call   11e860 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow>
   e8149:	eb ea                	jmp    e8135 <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0x45>
   e814b:	49 83 3e 00          	cmpq   $0x0,(%r14)
   e814f:	74 12                	je     e8163 <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0x73>
   e8151:	48 89 df             	mov    %rbx,%rdi
   e8154:	5b                   	pop    %rbx
   e8155:	41 5c                	pop    %r12
   e8157:	41 5d                	pop    %r13
   e8159:	41 5e                	pop    %r14
   e815b:	41 5f                	pop    %r15
   e815d:	ff 25 4d ac 17 00    	jmp    *0x17ac4d(%rip)        # 262db0 <free@GLIBC_2.2.5>
   e8163:	5b                   	pop    %rbx
   e8164:	41 5c                	pop    %r12
   e8166:	41 5d                	pop    %r13
   e8168:	41 5e                	pop    %r14
   e816a:	41 5f                	pop    %r15
   e816c:	c3                   	ret
   e816d:	49 89 c7             	mov    %rax,%r15
   e8170:	4d 85 ed             	test   %r13,%r13
   e8173:	75 17                	jne    e818c <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0x9c>
   e8175:	49 83 3e 00          	cmpq   $0x0,(%r14)
   e8179:	74 09                	je     e8184 <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0x94>
   e817b:	48 89 df             	mov    %rbx,%rdi
   e817e:	ff 15 2c ac 17 00    	call   *0x17ac2c(%rip)        # 262db0 <free@GLIBC_2.2.5>
   e8184:	4c 89 ff             	mov    %r15,%rdi
   e8187:	e8 a4 1b 17 00       	call   259d30 <_Unwind_Resume@plt>
   e818c:	49 f7 dd             	neg    %r13
   e818f:	eb 09                	jmp    e819a <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0xaa>
   e8191:	49 83 c4 10          	add    $0x10,%r12
   e8195:	49 ff cd             	dec    %r13
   e8198:	74 db                	je     e8175 <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0x85>
   e819a:	49 8b 3c 24          	mov    (%r12),%rdi
   e819e:	48 c7 c0 f8 ff ff ff 	mov    $0xfffffffffffffff8,%rax
   e81a5:	f0 48 0f c1 07       	lock xadd %rax,(%rdi)
   e81aa:	a8 01                	test   $0x1,%al
   e81ac:	74 e3                	je     e8191 <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0xa1>
   e81ae:	e8 ad 66 03 00       	call   11e860 <<parking_lot::raw_rwlock::RawRwLock>::unlock_exclusive_or_upgradable_slow>
   e81b3:	eb dc                	jmp    e8191 <core::ptr::drop_glue::<alloc::vec::Vec<(usize, lock_api::rwlock::RwLockWriteGuard<parking_lot::raw_rwlock::RawRwLock, nazo_state::store::Table<u64, bench_full_engine::NativeInline>>)>>+0xa1>
   e81b5:	ff 15 15 ad 17 00    	call   *0x17ad15(%rip)        # 262ed0 <_DYNAMIC+0x318>
