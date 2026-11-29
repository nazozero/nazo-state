# P round eight: remove measured work from the complete engine

This continuation of issue #33 starts from F's complete engine at
`ac8f72426d1563c524b933df5c50b9980f461033`, including the two-method
rejected-candidate synchronous Drop fix. P's accepted seventh-round evidence is
`8250e7456092ccb880f4ef38478255d44b47d9f5`; Q's is
`934fb464bcb800d6c4445d6ec83d191ff4fdcc5e`. These fixed results and all adverse
observations remain binding. No completed historical campaign is rerun.

The branch is `research/33-full-engine-round8`. The project target remains better
complete-path throughput, CPU, memory and P95/P99/P99.9 under equivalent semantics
and persistence. This task does not replace the shard lock, introduce a participant
protocol or add a production mode. Main and other researchers' branches are not
modified or merged.

## Concrete hypothesis

The complete transaction path allocates both a `Vec<V>` and a `Vec<Record<K,V>>`
after callback/commit, even for an overwrite-only pair. The callback has already
returned an owned `[Change<V>; N]`. Keep replaced values in those existing slots
until all shard guards are released, and allocate deleted-record storage only
when an actual deletion needs it. This is a falsifiable source-level hypothesis:
extra native moves, larger stack frames, tails and contention can overturn the
allocation advantage. Allocation counts alone do not authorize adoption.

Other identified work is tracked separately: transactions take a clock even
without TTL; staged commit failures destroy candidates before guard release.
Neither is silently bundled with the retirement experiment.

## Evidence required

- Exact Rust 1.100.0 / Edition 2024; frozen source and ELF identities.
- Actual complete Baseline and candidate in the same executable; no bare table
  or restricted scalar substitute for native engine work.
- Fixed completed mixed work, ordinary/hot/disjoint keys, multi-key transactions,
  non-Clone Vec and large inline values, and synchronous native final destruction.
- Throughput and latency passes kept separate, per-role operation counts, exact
  nanosecond histograms, phase CPU, worker CPU and context switches, start/end
  lag, RSS/PSS, and exact final-state validation.
- Kevy Embedded 7.0.0 source comparison and matched public byte read/write paths.
  `get_with` is required; cloning `get` is not the borrowed-read control.
  Its generic-native and durable transaction differences are not erased.
- Source instrumentation and allocation census are separate diagnostics. They
  cannot supply uninstrumented performance claims or PMU/cache-traffic claims.
- Retain all planned repeats, failures and regressions. No selective reruns.

Read [RESUME.md](RESUME.md) for the latest state. A final report and F handoff
will name only improvements admitted by complete-path evidence and preserve any
negative decision.
