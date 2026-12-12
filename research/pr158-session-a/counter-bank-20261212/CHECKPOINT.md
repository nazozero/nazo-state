# Session A — counter-bank layout candidate

Actual date: 2026-12-12 UTC. HOLD: independent research; not on PR #158.

## Identities and inherited evidence

- Product parent: `c776ac89d4a645539c3fa47358a83733aeb9d73c`.
- Common controls tree: `1b7fa3a4d33885ec854cf9fef256d1b63d32a425`; its product accounting is unchanged.
- Shared control SHA256: `31b4a5a474ffe2032082992e6657fadde4e1e3da768f485dde8d209aab369696`.
- C's separate 288-byte repr(C) candidate `dd01a199969b252b028e69e1d91aa69b3b14075d` remains HOLD with ARM adverse evidence. No repeated experiment or adoption inference.

## Frozen mechanism and limits

- One command still owns 16 stripes, four scalar AtomicU64 cells and all 32 histogram cells per stripe: 4608 requested bytes, one lazy Box. Scalar/prefix regions are 128-byte aligned; each holds the first 12 buckets, with the other 20 buckets in a separate array inside the same allocation.
- Preserve every atomic update/order, command identity, tracking switch, histogram boundary/clamp, and per-stripe scalar-then-bucket snapshot/reset order. RESETSTAT remains the existing non-atomic sequence.
- The 12-bucket prefix follows region capacity; it is not an observed latency distribution. Tail regions can share boundary cache lines; more than 16 threads still share stripes. The tracked record path adds a bucket-region branch.
- Equal requested bytes do not establish equal allocator usable size, cold initialization, CPU, P99 or PSS. Allocation alignment increases from 8 to 128. Long-duration recording and INFO/RESET access both regions; costs must remain visible.
- No scheduling, new clock, delayed statistics publication, global allocator, opcode specialization or feature removal.

## Evidence and next action

- Independent static product/control review and rustfmt/diff checks only. No Cargo/runtime/default-release result yet; no false-sharing root-cause or performance claim.
- The three identical Stats controls cover every histogram boundary and clamped duration; tracking/rejection/failure/reset; 33 real threads with exact joined totals. Reset assertions are quiescent, not a new concurrency guarantee.
- Next: exact common/candidate all-feature correctness gate, then a bounded actual-default-release screen with cold allocation/memory and longer-duration costs included. Keep H/C/lifecycle candidates separate; measure any later composition independently.
