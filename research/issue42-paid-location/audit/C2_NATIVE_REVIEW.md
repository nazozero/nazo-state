# C2 native harness source review

Reviewer: `/root/direct_native`. The reviewed harness and grouped-Swiss
implementation were written by `/root`; I did not author either. I did author
the direct-native engine and the separate external byte harness. This is an
independent review of the native **harness**, not an independent certification
of my direct-native engine, a second external-harness review, or external
academic peer review.

Status: **accepted after the requested presence-validation correction**. No timing
was run by this review. Matrix/source/actual-ELF binding and result arithmetic
remain separate subsequent gates.

## Reviewed scope

- `hardware/native/src/main.rs`, SHA-256
  `368a003596fc3022cd9f45c1ed06d6fbdc1b1f8bf7761f06dd7bbe80e04fa8be`
  after correction. The initial reviewed body hash was
  `caa7887908e92a15aaaf7eafaa94a155e2b00bde0d73200d957d2e2309b30784`.
- `hardware/native/Cargo.toml`, SHA-256
  `349506609e18a0ec90717ada812e1df741b6cf8adfad816fc678d51e9a12825f`.
- Baseline scalar-renewal adaptation and public Store contracts needed to
  interpret the macro instantiations. This does not repeat the parent engine
  audits or count their tests as new work.

The intended new matrix is Baseline / box-direct / arena-direct /
direct-native / grouped targets 16, 64, 256; the seven full operations are
read, miss, live TTL read, tx2, churn, renewal and complete sparse-expiry cycles.
Prepared and old-wrapper cases remain callable in the copied driver, but are
not new executed C2 evidence and must not be silently included in its report.

## Requested correction: absence cannot be the zero-value sentinel

The timed reader wrappers return `unwrap_or(0)` so a negative query has a
stable scalar checksum. The original final-state loop called that same
wrapper. A tx2 operation performs wrapping +1/-1 on native u64 values, so an
actual final value of zero is legal. The final loop could therefore conflate
a missing key with a present zero-valued key. Resident count alone does not
prove the membership of each requested key.

Use a presence-requiring untimed access for final validation, e.g.
`s.read(key, |v| v.copied().expect("exact final key presence"))`, then compare
with the independently reconstructed wanted value. This affects verification,
not the declared operation semantic or measured timer boundary. The source
receipt has been refreshed after checking the correction. The final loop
now uses the required `expect` and compares every exact value. No further
blocking issue was found in the reviewed native harness source.

The new `native_matrix.py` was also read. It now binds the plan and transitive
sources, prepends the exact toolchain PATH, requires three repeats and at least
100,000 samples in every tail workload, checks both before/after ELF hashes,
and validates returned kind/workload/size/shards/operation counts. A rejected
row is written before stopping. Arithmetic/source/ELF verification after the
complete campaign is still separate.

## Source conclusions that passed inspection

1. All stores use `BuildHasherDefault<DefaultHasher>` and the same u64 keys,
   u64 values, declared capacity and shard count. New ordinary readers use
   `read_direct`; Baseline uses its ordinary public read. All wrappers are
   consistently `inline(never)` for actual-ELF inspection.
2. Ordinary hit/miss and live-TTL operations share the same continuous
   xorshift stream, with 10,000 preceding warmup actions. Each record starts
   with exact value `key+1`, making the ordinary miss sentinel distinct from
   every untouched resident value.
3. The tx2 oracle reconstructs every warmup and measured action from the
   same starting stream. It updates both exact selected keys using wrapping
   arithmetic, checks each final native value, and separately checks the
   invariant total sum. Its single-thread sequence avoids pretending that
   an arbitrary concurrent transaction linearization is known.
4. Churn includes owned removal, insertion and the insertion result check in
   each measured action. The complete sparse-expiry cycle includes renewal
   to the current instant, sweep over every declared shard, assertion of
   exactly one retired record, and reinsertion. It uses 100 warmup cycles,
   explicitly different from the ordinary 10,000-action warmup.
5. Deadlines for live-TTL/renewal and reinsertion are one hour in the future.
   Native `Instant` remains authoritative. The experiment is not an expiry
   timer-resolution test or an arbitrary native-Value renewal comparison.
6. Baseline renewal is clearly a scalar-copy `update(Put)` preserving the
   same u64 value and requested deadline. It supplies equivalent logical
   state in this scalar workload, but must not be advertised as Baseline's
   native non-Clone TTL-only API or as zero native-object movement.
7. Throughput has no per-operation timestamp reads. Tail mode times every
   action separately and reports nearest-rank P95/P99/P99.9; P99.9 is null
   below 100,000 samples. Each displayed latency is a closed-loop operation
   duration, not a scheduled-arrival service latency. Multiple repeats must
   retain their own distributions.
8. Process CPU nanoseconds come from `CLOCK_PROCESS_CPUTIME_ID`; unavailable
   readings remain null. Wall and CPU timer boundaries are explicit. RSS/PSS
   snapshots are process endpoints and include driver state/sample buffers;
   they are not allocator live bytes. The FFI is confined to the benchmark,
   not an added unsafe path in the engines.

## Acceptance limits for the eventual report

The native matrix is a **single-thread, scalar-value** full-API experiment.
Native non-Clone/large-inline lifecycle costs, concurrent byte paths and
allocation census are separate observations. No universal full-engine,
persistence, PMU or physically exclusive-host result follows from these
measurements. Sparse-expiry, prepared hints or one target group size cannot
stand in for ordinary negative-query, update and transaction performance.

Before accepted timing, verify the corrected exact source, release compiler
and actual ELF; bind shared Store/prototype/lifecycle dependencies and any
compiled Baseline sources. The matrix must retain all runs, including slow
ones and failures, and record exact operation/warmup counts. In particular,
5,000-cycle throughput evidence cannot yield P99.9: a separate at-least-100,000
cycle tail pass is required if that quantile is displayed.
