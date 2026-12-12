# A/F GNU native exit witness candidate

- Parent / retained proc baseline: `443b71236bdb3270f09000cd325907b7c3e8c684`.
  Original worktree `/workspace/scratch/4d4e8a4886fb/native-exit` is unchanged.
- Candidate changes only Linux GNU's native backend. The same capture/exited
  API, ThreadId binding, `is_finished` gate and three common oracles remain
  unchanged. Non-GNU Linux retains the proc implementation; Mac/Windows are
  byte-identical to the baseline. No product wiring or dependency changes.
- GNU capture needs no FD or extra native reference. The query borrows the
  still-unconsumed JoinHandle's pthread_t and accepts only the direct return
  code ESRCH from pthread_getcpuclockid. It does not inspect the clock value,
  consume join responsibility, detach, or read glibc's private layout itself.
- Required contract: a valid joinable Rust handle keeps the descriptor alive;
  no external join/detach, descriptor corruption, or replacement of the libc
  exit registration. This is a GNU implementation witness, not a POSIX-wide
  rule and not an inference about musl.

## Primary source check

| glibc source | ESRCH condition | Kernel-cleared field |
| --- | --- | --- |
| 2.17 | active INVALID_TD_P macro: tid <= 0; alternate debug macro is under #if 0 | tid |
| 2.39 / 2.41 / 2.42 | INVALID_TD_P: tid <= 0 | tid |
| master resolved to 04e750e75b73957cf1c791535a3f4319534a52fc | descriptor_valid false: joinstate == THREAD_STATE_EXITED (0) | joinstate |

Each inspected pthread_create path registers CLONE_CHILD_CLEARTID against the
listed field, and runs TLS/TSD/libc cleanup before the exit syscall. In the
master implementation THREAD_STATE_EXITING is nonzero; that earlier state
cannot produce this witness. A race still returning success is conservative.
Standard join remains necessary for Rust synchronization and resource release.

Sources: glibc 2.17 [query](https://github.com/bminor/glibc/blob/glibc-2.17/nptl/pthread_getcpuclockid.c),
[active macro](https://github.com/bminor/glibc/blob/glibc-2.17/nptl/pthreadP.h),
[clone](https://github.com/bminor/glibc/blob/glibc-2.17/nptl/sysdeps/pthread/createthread.c),
[exit](https://github.com/bminor/glibc/blob/glibc-2.17/nptl/pthread_create.c);
2.39 [query](https://github.com/bminor/glibc/blob/glibc-2.39/nptl/pthread_getcpuclockid.c),
[macro](https://github.com/bminor/glibc/blob/glibc-2.39/sysdeps/nptl/pthreadP.h),
[exit](https://github.com/bminor/glibc/blob/glibc-2.39/nptl/pthread_create.c);
2.41 [query](https://github.com/bminor/glibc/blob/glibc-2.41/nptl/pthread_getcpuclockid.c),
[macro](https://github.com/bminor/glibc/blob/glibc-2.41/sysdeps/nptl/pthreadP.h),
[exit](https://github.com/bminor/glibc/blob/glibc-2.41/nptl/pthread_create.c);
2.42 [query](https://github.com/bminor/glibc/blob/glibc-2.42/nptl/pthread_getcpuclockid.c),
[macro](https://github.com/bminor/glibc/blob/glibc-2.42/sysdeps/nptl/pthreadP.h),
[exit](https://github.com/bminor/glibc/blob/glibc-2.42/nptl/pthread_create.c);
master [descriptor predicate](https://github.com/bminor/glibc/blob/04e750e75b73957cf1c791535a3f4319534a52fc/sysdeps/nptl/pthreadP.h),
[exit](https://github.com/bminor/glibc/blob/04e750e75b73957cf1c791535a3f4319534a52fc/nptl/pthread_create.c),
[state values](https://github.com/bminor/glibc/blob/04e750e75b73957cf1c791535a3f4319534a52fc/nptl/descr.h).

## Validation and next

`standalone-linux.txt`: Rust 1.100.0 / glibc 2.41, existing libc 0.2.191 rlib,
O0/debug0, CPU 8, nonblocking shared heavy lock, test-threads=1. All three
unchanged common tests pass: ordinary return with standard join; true
is_finished while ordinary/panic TLS is still blocked; wrong-handle rejection.
The two proc FD tests belong to the retained baseline, not this GNU backend.
No full Cargo build, performance comparison, Mac/Windows run, or other glibc
runtime-version execution was performed. This removes GNU FD acquisition and
syscall requirements by source inspection; no throughput gain is claimed.
Pending: A/F integration and bounded lifecycle policy; other platform gates.
