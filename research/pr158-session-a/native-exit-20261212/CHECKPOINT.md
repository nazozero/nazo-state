# A native exit witness research leaf

- Base: `e08ec3a4` (independent leaf). No product module declaration, call sites,
  dependency changes, native join, or detach. Not adopted.
- API: worker-entry `ExitWitness::capture() -> io::Result<Self>`; the owner keeps
  it with the original handle and calls `exited(&JoinHandle<T>)`. ThreadId must
  match and Rust `is_finished()` must be true before the native query. Only a
  true witness permits ordinary Rust `join`; retain the witness through join.
- Linux: owned `/proc/thread-self/stat` FD; `fstatfs` checks `PROC_SUPER_MAGIC`.
  A fresh, nonempty, offset-zero `pread` must fail specifically with ESRCH.
  The proc mount at capture must be the genuine task view, without privileged
  substitution of a different proc inode. The FD is never reopened by TID.
- macOS: entry `mach_thread_self` acquires a send uref. Reject null/dead names
  and non-send rights; compare with the live current pthread's cached control
  port to reject a substituted thread-self port. Query DEAD_NAME; Drop releases
  only this uref. No post-exit pthread lookup or extra borrowed-port retention.
- Windows: borrow the actual JoinHandle HANDLE and accept only
  WaitForSingleObject(handle, 0) == WAIT_OBJECT_0. No capture resource is needed.
- All query errors are unknown/false. Capture returns an explicit error; A/F
  must decide bounded spawn rollback before integration. No unbounded fallback.
  Native code must not detach the target or alter its libc exit registration.
- Five standalone oracles cover return, panic and blocked TLS despite
  `is_finished`, mismatched handles, non-proc files/invalid fds, and FD release.
  Source parsed with rustfmt. Linux standalone compile and all five tests
  passed on Rust 1.100.0 / glibc 2.41, O0/debug0, CPU 8, test-threads=1, while
  holding the shared lock nonblockingly. macOS/Windows execution and target
  compilation are not validated.

## Source evidence

- Rust [JoinHandle contract](https://doc.rust-lang.org/std/thread/struct.JoinHandle.html).
- Linux v6.12 [proc inode/show](https://github.com/torvalds/linux/blob/v6.12/fs/proc/base.c),
  [offset-zero seq reset](https://github.com/torvalds/linux/blob/v6.12/fs/seq_file.c),
  [clear_child_tid/wake](https://github.com/torvalds/linux/blob/v6.12/kernel/fork.c),
  [exit before detach_pid](https://github.com/torvalds/linux/blob/v6.12/kernel/exit.c).
- Apple XNU `f6217f891ac0bb64f3d375211650a4c1ff8ca1ea`:
  [self rights/reset/termination](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/ipc_tt.c),
  [dead-name conversion](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/ipc/ipc_right.c),
  [TH_TERMINATE2 before port destruction](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/thread.c).
  [libpthread TLS before exit gate](https://github.com/apple-oss-distributions/libpthread/blob/42d026df5b07825070f60134b980a1ec2552dfee/src/pthread.c).
- Windows [zero-time wait](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject)
  and [thread termination](https://learn.microsoft.com/en-us/windows/win32/procthread/terminating-a-thread).
- ABI source review: existing libc `0.2.191` supplies Linux statfs/pread and
  Darwin mach_port_t=c_uint, kern_return_t=c_int and pthread/self APIs. The two
  Mach extern declarations use those exact types. Windows uses system ABI,
  pointer HANDLE and u32 DWORD. These checks are not cross-target compilation.

## Next

Evidence: `standalone-linux.txt` (compiler identity, source hashes and raw
five-test result). No full Cargo build was run. Evaluate F's GNU
pthread_getcpuclockid proposal as a separate leaf; do not silently replace this
proc implementation or extrapolate its tests. A/F still owns capture-failure
rollback and integration policy.
