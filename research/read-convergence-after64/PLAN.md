# Read convergence after independent acceptance #64

## Frozen subject and scope

- Candidate: af3f425c13d345e168eddb91dec60ee53baee237 (PR #63).
- Keep core architecture, native storage, transactions, TTL, writes and default RandomState unchanged.
- Formal comparator: official Kevy Embedded 7.0.0; never substitute a modified route or weak-hash Nazo for default-read ranking.
- Existing #64 methods/results archives must verify their published SHA-256 before reanalysis. Published tables are not the unavailable complete original HDR/receipts.

## Questions fixed before new runs

1. Does the shard-count ratio primarily change because Nazo becomes slower, or because the reference changes? Recompute absolute and paired measures for all original rounds, including adverse rounds and transfer sensitivity.
2. Does ordinary read repeat hashing or table lookup? Check frozen source and use non-timed counting diagnostics. Distinguish Hasher::write calls from complete hash invocations.
3. Can full-key equality be skipped under collisions? Exercise distinct keys with identical hashes without changing production.
4. For stable application keys, when does existing prepare_read amortize setup and resident handle costs? Compare same-store ordinary and prepared lifecycles; include allocation/build/read/drop CPU and wall, actual handle type size, key lifetime, and resident memory. These are application-shaped synthetic traces, not user production traces.
5. Are local timing and hardware counters usable? Record compiler/ELF/source, resource visibility and limitations. Do not substitute simulated instruction counts or guest wall time for hardware cycles. Do not merge local results into #64.

## Minimal local validation

- Rust 1.100.0, Edition 2024, locked official dependencies; ThinLTO, one codegen unit, default target CPU. No native target tuning.
- One timing process at a time under /tmp/nazo-state-round5-timing.lock. Builds also take the lock; no concurrent benchmark agents.
- Reuse the frozen acceptance read adapter for a narrow 1/4 caller, 64/256/1024 shard confirmation: throughput only, 5 repetitions, 2 engines, 60 processes. This tests whether the configuration dependence transfers to a second host; it does not identify cache/coherence cycle shares. Single caller binds logical CPU 0; four callers share the process allowlist 0-3. Physical topology is unavailable. No local tail-latency rerun is needed without a changed production candidate; retain #64's independent sampled pass and its own population thresholds.
- Prepared lifecycle study is a separate diagnostic, not a fair default-read ranking. Preserve all runs, checksums, failure IDs and order.
- New production change is admissible only with a concrete attributable removable cost and reproducible general benefit. Otherwise retain the frozen implementation. No unconditional switch to another hash or shard count.
- Recheck S issue #49 at handoff; integrate only an actual qualified candidate with complete semantic and performance evidence.
