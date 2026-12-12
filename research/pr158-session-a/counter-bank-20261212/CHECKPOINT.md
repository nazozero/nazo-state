# Session A — counter-bank checkpoint

Updated 2026-12-12 UTC. Correctness PASS; default-performance HOLD. Not on PR #158.

## Frozen sources and decision

- Parent: `c776ac89d4a645539c3fa47358a83733aeb9d73c`.
- Public common: `b549c0fdfff1806cde312bcba2aee57077c35236`; tested candidate: `b01b52aa5ef03fb6733ed599e7e84870e374d700`. These remain the measurement sources; this docs successor creates no new ELF.
- Shared control SHA256: `31b4a5a474ffe2032082992e6657fadde4e1e3da768f485dde8d209aab369696`.
- C's separate repr(C) candidate `dd01a199969b252b028e69e1d91aa69b3b14075d` remains HOLD with ARM adverse evidence; its experiment is not repeated or adopted here.

## Mechanism and limits

- Retain 16 stripes, four scalar AtomicU64 cells and all 32 histogram cells per stripe: 4608 requested bytes in one lazy Box. A 128-byte aligned scalar/prefix region holds 12 buckets; the other 20 stay in a separate array within that allocation.
- Preserve atomic orders, command identity, tracking, every boundary/clamp and scalar-then-bucket snapshot/reset order. RESETSTAT remains non-atomic. The prefix follows region capacity, not observed latency distribution.
- Tail regions can share boundary cache lines; more than 16 threads still share stripes. Tracking adds a region branch. Alignment rises from 8 to 128; equal requested bytes do not prove equal allocator usable size, cold initialization, CPU, P99 or PSS. Long durations and INFO/RESET still access both regions.
- No new clock, delayed publication, allocator, opcode specialization, feature removal or scheduling policy.

## Verified evidence and next action

[Run 48942992797](https://github.com/nazozero/nazo-state/actions/runs/48942992797), job 150532160280: common 3/3 and candidate 3/3 actual passes; zero timeout, stray, unrun or incomplete. Linux Rust 1.100.0, all-features, O0/debug0/CGU128/LTO-off. Existing logs/artifact are the evidence.

Controls cover histogram boundaries/clamps; tracking/rejection/failure/reset; and 33 joined threads with exact totals. Reset assertions are quiescent, not a new concurrent-reset guarantee.

Default release has not been built or measured. Next: bounded default-release paired screening, including cold allocation/memory and long-duration costs. Keep H/C/lifecycle leaves separate; any composition needs its own measurement.
