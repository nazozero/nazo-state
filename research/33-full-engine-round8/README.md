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

## Completed result and handoff

The eight-condition, three-control normal panel completed all 144 processes and
180 million operations. All available primary throughput/CPU/P99/P99.9 metrics
improved in each of three repeats for four hot transaction conditions after
reversing the two normal guard-release exits. Disjoint tails regressed, including
all four Vec64 role-tail metrics in all three repeats against the retirement-only
control. The general default is **not promoted**.

The handoff to F8 is only 6 additions / 1 deletion, with the receiver's exact
source and completed correctness gate separated from the measured C2 ELF.
The source at this research branch's root remains the frozen C1 candidate; C2
has its own frozen engine and patch. No new automatic mode is introduced.

- [Chinese findings and decision](REPORT.zh_CN.md)
- [Minimal F8 handoff](F_HANDOFF.md) and [exact patch](candidates/f8-normal-reverse-release.patch)
- [All C2 absolute/paired results and negative repeats](results/processed-c2/SUMMARY.md)
- [All C1 observations, protocol segments and missing attempt](MEASUREMENTS_C1.md)
- [Diagnostic interpretation](audit/DIAGNOSTIC_FINDINGS.md)
- [Recovery state and immutable inputs](RESUME.md)

Both diagnostic panels completed (34 + 16 processes, 115.2 million operations)
with independent audits. Original C1 has 281 verifiable records and one attempted
but unavailable result. Its 164 nonexclusive prefix observations are ineligible
for causal adoption, and are never pooled with the 117 locked suffix records.
Original distributions and failure provenance have byte-exact restoration checks.

## Concrete hypothesis tested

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

The report and handoff distinguish measured facts, source mechanisms and
unobserved coherence/scheduling details. Allocation savings alone did not admit
C1; hot-path C2 evidence did not erase the disjoint regressions. All finite panels
have ended. Do not rerun their jobs or select replacement repeats.
