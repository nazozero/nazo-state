# Session A — counter-bank common controls

Actual date: 2026-12-12 UTC. Research only; not adopted and not on PR #158.

- Product parent: `c776ac89d4a645539c3fa47358a83733aeb9d73c`.
- This common layer adds three Stats semantic controls and their cfg(test) module declaration. Production accounting is unchanged.
- Controls: all 32 histogram boundaries and clamped durations; tracking/rejection/failure/reset contracts; 33 real threads with exact joined totals and reset reuse.
- Shared control SHA256: `31b4a5a474ffe2032082992e6657fadde4e1e3da768f485dde8d209aab369696`.
- Static independent review complete. rustfmt/diff checks only so far; no Cargo, runtime, release ELF or performance result for these controls.
- Inherited C counter repr(C) `dd01a199969b252b028e69e1d91aa69b3b14075d` remains HOLD with ARM adverse results. It is not this candidate and is not being repeated.
- Proposed follow-up partitions each command's existing 16 x 36 AtomicU64 cells into aligned scalar/prefix regions and tail buckets. Same logical bytes alone would not establish equal allocator or PSS cost.
- Next: freeze the minimal product child, run the same three controls on both arms, then consider a bounded actual-default-release screen. No independent result may be added to H/C or lifecycle gains.
