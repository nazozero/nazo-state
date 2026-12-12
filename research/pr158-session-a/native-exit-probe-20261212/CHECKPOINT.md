# A/F explicit native exit probe — 2026-12-12

- Public parent: 35c2cc35a8b550c147c714d0bfae50dd10853fab / tree f6e31a762f5048e781d63ae9a08631fb3531c4ea. Independent research leaf; no lifecycle-tree change, product wiring, reaper, forced thread termination, or fallback join policy.
- API: `probe(&JoinHandle<T>) -> ExitProbe::{Running, Exited, Unknown(io::Error), WrongOwner}`. A different ThreadId is rejected before checking Rust completion or entering native code. `exited()` remains compatible and returns true only for Exited. Capture remains `io::Result`.
- Running means this observation has no native exit witness; it is not a future-liveness or no-error guarantee. Unknown retains native errors and never authorizes joining while holding work locks. Standard Rust join alone consumes the owned handle and supplies synchronization/resource release.

| Backend | Running | Exited | Unknown |
| --- | --- | --- | --- |
| GNU Linux | pthread query returns 0 | direct ESRCH | other direct pthread error, retaining its numeric code |
| non-GNU Linux procfs | pread returns one byte | pread fails with ESRCH | other errno retained; EOF/unexpected count is an explicit diagnostic |
| macOS | retained port has SEND right | retained port has DEAD_NAME right | query failure preserves typed MachPortTypeError/kern_return_t; unexpected rights are diagnostic |
| Windows | WAIT_TIMEOUT | WAIT_OBJECT_0 | WAIT_FAILED retains LastError; unexpected wait status is diagnostic |

- Original three common tests are retained byte for byte. Added a WrongOwner/real TLS Running-to-Exited control. GNU/Windows add error-result controls; macOS preserves the Mach error domain in its control; proc's existing invalid-descriptor control now requires Unknown(EBADF). No fabricated native handle or fallback resource policy.
- Existing GNU CI 48920331496/job150457662365, head1437944a8dc18dda7cc882d8c20e823831d8db9a: original source SHA256 627a5ac57487dc07faa0c3e0ec083e7f2682b31364e29dba2fc7d7df0aca379a and tests fc61831ecbec018ae23b2bb495be8aebf297b3069aa68d58de8a3f6f2a6eb5e7 verified; Rust1.100.0; all three exact cases pass. This does not validate the new enum.
- Candidate source SHA256 af83c7f4eb71e42cab49af85968003091be4d1ff4357257bb89b5c2ae8208362; common tests a0237ccc50ca7d0234386d53614905c86f2a0bd49ed2c677dc8748da7126d774. Static diff/fmt passed (rustfmt from toolchain1.100.1).
- Actual local GNU gate: commit 523a8791976ac7bac569269b78e42bf490e641a7 / tree d5ac55a2e274e9121d842bd327e62dac8ec478ba; Rust1.100.0, O0/debug0, CPU8, existing libc0.2.191 rlib, glibc2.41. Build 0.869 s/maxRSS150820 KiB; 5/5 tests pass, no timeout. ELF SHA256 f2dc3d49d531d6067835f30b8618bee5effee8f19cf37e2c0d7c75dd2c70f232. Single shared-lock lifetime (inode265119), disk preflight, actual4MiB reserve released before receipt, source/ELF identities verified. Receipt: /workspace/scratch/4d4e8a4886fb/native-exit-probe-523-r1/receipt.json; adjacent build/tests logs retained.
- Next: root publishes new platform gates. New Mac/Windows and non-GNU proc execution remain unverified locally. No full lifecycle gate, default-release or performance rerun; current checkpoint-only commit leaves the tested source/tests bytes unchanged.

Return-code references: [pthread_getcpuclockid](https://man7.org/linux/man-pages/man3/pthread_getcpuclockid.3.html), [WaitForSingleObject](https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject), [Apple mach_port_type](https://developer.apple.com/documentation/kernel/1578714-mach_port_type). The GNU-specific exit proof remains the parent's frozen glibc-source audit.
