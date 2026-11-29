# Inline followup: final ELF admission

This inspection binds the exact three-backend release executable before the
campaign. Binary SHA-256:
`d9fdc5d7e46efe30789135849bfeac8056955e60f23af876bda839bcd990dd71`.
The accompanying JSON binds library, benchmark and manifest source hashes plus
hashes of relevant symbol disassemblies. Inline library SHA-256:
`7f7eaddd1c91aacff4751f0ae60166d63df5efa18f43a63096182404d01d7fbd`.

Rust 1.100.0 release, thin LTO, one codegen unit and debug=1 were used; strict
clippy and formatting checks passed. `bench-inline` contains Baseline, the
original node-based Scoped implementation and the new inline implementation.
The benchmark author's ELF inspection is not an independent unsafe-code audit;
that review and native contract tests are separately required.

The compiled worker retains calls into the full read/write operations. In the
Inline point-read branch, the participant announcement is an `xchg` at
`0x29a92`, followed by the confirming gate load at `0x29a99`. The payload length
mask and selected byte load remain at `0x2ba01`–`0x2ba16`, and the String pointer
and first-byte load at `0x2ba47`–`0x2ba4b`. Both validation comparisons survive.
The reader slot is cleared after the callback at `0x2ba65`.

The Inline point-write branch loads the closed gate at `0x2da00`, attempts the
SC CAS at `0x2da22` after seeing it open, and scans participant slots with byte
loads at `0x2dc83` and 64-byte stride. Native payload allocation survives at
`0x2e71f`; OR-with-one establishes nonzero fill, `memset` is at `0x2ece3`, and a
separate 20-byte String allocation is at `0x2ecee`. The ordinary overwrite
installs the value directly into the existing inline record, opens the gate,
and frees the replaced payload. This traced hit/overwrite path has the two
payload allocations and no extra 72-byte Node allocation. That statement does
not apply to table growth, transaction scratch vectors or other branches.

The destructor at `0x1e5e0` retains separate Vec and String frees. The write
symbol has malloc/memset calls and no calloc call, so the nonzero full-write
workload is not the earlier smoke's occasional lazy-zero allocation. All
stored instruction counts are static symbol mentions across multiple backend
branches, not dynamically executed operations or PMU observations.

These findings establish retained native work and the intended emitted local
admission pattern for this binary. They do not prove weak-memory correctness,
fairness, a performance improvement or an end-to-end latency bound. The run
receipt must match this binary hash and all frozen source hashes before its
results can be attributed to this inspection.
