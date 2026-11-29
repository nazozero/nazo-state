# First declared discriminators

This document precedes timing. Each phase freezes its source and actual ELF;
concrete commands, deterministic order, repetitions and traces are bound in its
manifest. All runs, including errors and slow tails, remain in compact evidence.

## C1: ordinary location and hint width

One release executable contains Baseline, Box old/direct/narrow and arena
old/direct/narrow paths. Use identical deterministic hashes, keys, shard counts,
full-key checks, exact TTL and locking contract. Cases cover ordinary hit/miss,
live-TTL hit, old/narrow prepared construction, first resolution, fully resolved
reuse, and the inherited random partial warmup. Use two current-state sizes
(4,096 and 65,536) and three balanced repeats; no subset is rerun for selection.

First resolution measures a complete pass with fresh hints and records its
operation count. Fully resolved reuse first resolves every hint outside the
timed pass. Construction is measured separately. Record old and new handle
widths and allocated vector capacities. Record direct vs old optimized call
paths. Single-thread throughput uses no per-op clock; a separate latency pass
records at least 100,000 samples for P99.9. No timer cost is subtracted.

## C2: direct native and full paths

After C1 and review, compare direct native with the strengthened Box/arena,
Baseline and the same executable's Kevy Embedded byte adapter. Include reads,
negative queries, updates, deletion/reinsertion, declared-key transactions,
sparse expiry, high-frequency renewal and growth. Match each semantic tier;
Kevy's byte API does not establish the non-Clone native contract. Record
throughput, software CPU, actual RSS/PSS endpoints and closed-loop latency.

Separately census native storage with a small scalar, owned buffer and large
inline payload. Initialization, reserve/growth, deletion, post-deletion retained
capacity and destruction are operations with paid costs. Type size is layout,
not an allocator census. The direct table must preserve incoming expiry gates
through every relocation, including hidden native movements if any.

## Admission and scope

Serialize our timing via the inherited advisory lock. Logical CPU affinity is
observed; it is not physical isolation. Reprobe exact compiler, kernel, PMU and
resource visibility. #35 still blocks formal cross-host rankings. Use raw
per-run aggregates with independent arithmetic checks. Retain explicit checksum
and final-state observations; aggregate sums alone cannot prove semantics.

After the first concrete reversal, derive the next falsifiable representation
change rather than silently tuning or broadening the same matrix.
