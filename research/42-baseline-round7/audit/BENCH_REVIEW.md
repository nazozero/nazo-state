# Complete-path benchmark review

Reviewed source: `0c3f24eae79a6b86b495834d4e7562ad46414f57`.
Review scope: `bench/src/main.rs`, `bench/runner.py`, the fixed controls, and
the active campaign's build receipt. No benchmark, rebuild, or PMU experiment
was executed by this reviewer. This is internal cross-review: the reviewer
authored the transaction-index change, but did not author the benchmark or
its runner. It is not external independent peer review.

## Findings resolved before the campaign

1. Source and an arbitrary existing ELF could previously be hashed together
   without a build link. The runner now builds with Rust 1.100.0 under the
   shared timing lock, fixes its target directory, checks source bytes before
   and after, and binds the actual ELF, build log and build receipt. The active
   campaign's 14 source hashes, build-log hash, receipt hash and ELF hash match.
2. Successful stderr was discarded, and parse/validation failures could lose
   the child output. Successful rows now retain stderr; either nonzero exit or
   parsing/validation failure saves the original stdout/stderr and stops.
3. Operation and tail counts were insufficiently checked. The runner now
   checks per-worker operation counts, total operations, pooled latency sample
   count and each worker's count; nonsmoke latency requires a reported P99.9.
4. Lifecycle summaries omitted their measured memory endpoints. Each stage now
   includes RSS/PSS/high-water fields alongside wall and process CPU time.

The current manifest contains 450 tasks: 150 configurations in each of three
deterministically shuffled repetitions. This review does not yet assert that
all tasks have completed or that their numeric summaries have been audited.
The subsequent completed-campaign audit is recorded separately in
`NUMERIC_REVIEW.md` and `NUMERIC_CHECKS.json`; it verifies all 450 rows and
1,479 summary cells without changing this source-review scope.

## Semantic and measurement checks

- The Baseline snapshot matches `306d40af3cbf2fa591ddc7735064078ce2000903`
  byte-for-byte; the transaction-only snapshot matches `6d26ee6` byte-for-byte.
  Native controls share their hasher, key trace, shard count and operation scope.
- Native checks replay the complete warmup and measured trace into an
  independent value/occupancy model, check the measured checksum, then check
  every key and resident count. Sparse expiry charges setting a past deadline,
  the complete sweep and reinsertion. Dense expiry charges the whole batch.
- Byte controls use the public borrowed-read and copying-write interfaces.
  Kevy 7.0.0 accepts the configured 256 shards; its manual reaper returns no
  background-thread handle. Byte reads consume a stable length/endpoints
  projection; complete payload bytes are checked at the final state. This is
  not a concurrent-history linearizability proof.
- Throughput and latency use separate processes. Nearest-rank percentile code
  is correct; no timer cost is subtracted. These are closed-loop service times,
  not fixed-arrival queue latency. Raw per-operation vectors are discarded, so
  a subsequent numeric audit can check sample counts and summarize reported
  quantiles, but cannot independently reconstruct them from original samples.
- CPU covers the timed process/worker interval. RSS/PSS are process endpoints
  including harness buffers and thread/allocator effects; Store-drop snapshots
  are not net freed-engine bytes. Lifecycle time includes equal per-object
  relaxed counting atomics. No lifecycle or dense-batch P99.9 is claimed.
- Byte engines retain their public default hashers. This is a complete API
  comparison, not a causal comparison of one hash instruction or layout.
  Native ownership, transaction, TTL maintenance and persistence scopes are
  not silently attributed to the Kevy byte workload.

## Checked active build identity

Rust: `rustc 1.100.0 (0ef1bc386 2026-11-09)`; Edition 2024.

- Runner SHA-256: `c7683631a8636f832d7f7bc2d3a01186817337eec6a053acf6811c9a5698d168`
- Benchmark SHA-256: `7178da69d9318b4672a73eb84c91bf0a96af2b6b9ce56a08234a96b9778807fb`
- ELF SHA-256: `6ed35c576e97cf6ebf1fb423a3c3922f23085e733baea50539f90c402bfce17e`

No unresolved benchmark correctness blocker was found within the stated
contracts. Final completeness and summary arithmetic require the completed
campaign receipt; host sharing and missing PMU admission remain limitations.
