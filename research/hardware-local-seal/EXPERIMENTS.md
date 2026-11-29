# Pre-registered experimental contract

Semantic tracks:
1. Single u16 point replacement/read: parent Local Seal; compact SC Local Seal;
   candidate proved release/acquire Local Seal; equal-width direct AtomicU64;
   direct AtomicU16; per-point Mutex. No multi-key transaction claim here.
2. Fixed-group snapshot and replacement: packed atomic if the complete state
   fits; fixed-group Local Seal; per-group Mutex; conventional atomic-word
   seqlock. Equal native value semantics, single writer first. Count whole-group
   read/write as one operation in this track. Contending writers serialized in
   a separate matched variant, never silently admitted into a serial protocol.
3. Native owned object acquisition: compare safe Arc/RwLock/ArcSwap where
   available, keep its lifetime/retention cost separate from scalar labels.

Inputs: deterministic seed; hot point/group versus uniform footprint; sizes
covering one line through beyond L1; no-op policy explicit; stable reads, 1W1R,
1W3R and read-only multithread. Throughput and separate writer/reader rates,
retries per successful read, batched nanoseconds/op and sampled p50/p95/p99/
p99.9 with sampling overhead declared. Prefer minimum and median across three
runs and full range; do not turn noisy microbenchmarks into universal rankings.

Instruction probes distinguish SC load, Acquire load, Relaxed load, Release
store, SC store, swap and dependent-address loads. Generated assembly decides
what the compiler actually emits. Static distinct line touches are not measured
cache coherence transfers. Hardware counters used only if genuinely available;
permission failure stays a recorded limitation.

Correctness precedes timing. Frozen parent tests, every visible intermediate
state, bounded interleavings, paused-reader/generation exhaustion, native drop
and panic, and crash cut-point negative controls address different obligations.
Stress success is not a weak-memory proof. Unsafe concurrent non-atomic payload
reads are forbidden even if a seqlock later detects a conflict.
