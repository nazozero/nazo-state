# C2 semantic and measurement-plan review

> Historical C2 experiment review; this combination is not adopted. See [ADOPTION_REVIEW.md](ADOPTION_REVIEW.md) for the final extraction and [COORDINATION.md](COORDINATION.md) for later timing-evidence limits.

This is independent source review of the proposed C2 follow-up after all 408
C1 full-path observations completed. C1 stays immutable, including its adverse
maintenance and finite-TTL transaction observations. This reviewer changed no
production or benchmark source and did not run performance experiments.

## Reviewed source identities

| File | SHA-256 |
| --- | --- |
| `src/store.rs` | `1d0fa39be2d56370fc3bcebab3cffdad21bc76a5672af0dd98559c198ad6d5b6` |
| `src/durable.rs` | `9dd8eb91a2ff6dbd866a5a4ba61ce16dc73333606c6b62bfc296a6856e10f63a` |
| `bench/src/main.rs` | `c988b51cff9115275c496a7031b04b3225bf454326998b33601acb9d724c34dc` |
| `bench/runner.py` | `d13e798ee0bdb8d4be43e94085182c8ad45ec87a26de28b3a65843702fa2fdab` |

`c1_store.rs` was independently compared byte-for-byte with
`7eb44e102a1e58f635c2f2cd539dae6bbca9cd10:src/store.rs`. It matches exactly,
SHA-256 `904a3bc1e98c6d9103af3ba0db15ada829f303e509dc4c4e5b7dbef40a464b61`.
The C2 runner repeats this check and includes the snapshot in its build source
map. F7 retains its independent `ac8f724` identity check.

## Decision

**No remaining correctness blocker found in the reviewed C2 diff.** The selected
changes delete the mutable lazy-time state from sweep and per-finite transaction
filtering. They require new linked-code and complete-path evidence before a
performance or adoption claim. C1 test/performance identities must not be reused
as if they were C2 results.

## Transaction observation and native lifetime

All affected shards are still acquired in sorted order before resolving bucket
indices. The new `current` array contains only protected references returned by
those already-resolved indices. `any(expires_at.is_some())` determines whether
the observation actually depends on time.

If any resident has a finite deadline, one `Instant::now` is taken after the
complete key set is protected and all declared records are resolved. The pure
`Record::at(now)` then compares every finite deadline to that same sample.
Records with no deadline remain live independently of that value. Missing
records remain absent. This supplies exactly one protected expiration instant.

If all records are absent or permanent, the old store `expiry_origin` is an
implementation placeholder that no finite comparison can consume. The returned
state is time-independent, so any actual instant during the protected interval
witnesses the documented semantics. It would be incorrect to expose the origin
as a real observation timestamp or allow mutation between the predicate and
filter; neither occurs in this source.

`current.map` consumes the reference array when constructing callback entries.
Those immutable borrows end before publication's mutable table access. No
native owner is copied, cloned, moved, retired or freed by the pre-check. Existing
callback-result lifetime constraints, index invalidation after structural
updates, sync-before-publication hooks and lock-release-before-Drop logic remain
unchanged. Rust's borrow checker additionally guards against using a retained
reference across the later mutable publication phase; this review does not
replace the author's build gate.

The price is an N-reference local temporary and a short-circuit pre-check. The
all-permanent case inspects every record, whereas a first finite record stops
that pass. This is not a zero-work optimization for arbitrary N. The test plan's
larger declared sets are therefore material, not optional extrapolation.

## Sweep

Empty budget still returns before cursor or clock work. Full-budget passes
still load the cursor, whose modulo-shard equivalence was proved in
`SEMANTIC_AUDIT.md`; partial passes retain the cursor fetch-add.

One `Instant::now` and one encoded tick now occur before the shard loop. A single
Acquire `gate > tick` skip handles both finite future bounds and the infinity
sentinel. This removes C1's extra sentinel test and mutable observation Option
from each iteration. It restores the F7-style decision without removing its
atomic summary, write-lock recheck, exact deadline scan, repair, or unlocked
destruction. The code-generation reason for testing this deletion is recorded
against the actual C1 ELF in `SWEEP_CODEGEN.md`.

A nonempty all-permanent maintenance pass again reads one clock. Ordinary
permanent point reads/updates are unchanged and gain no such read. This is a
deliberate complete-operation tradeoff to be measured, not a claim that avoiding
every possible clock read is always cheaper.

## New controls and plan

The same new ELF contains F7, immutable C1 and C2 native/payload/byte controls.
This permits a contemporaneous comparison without replacing C1's old campaign.
The C2 plan covers two-key no-TTL/all-TTL/mixed-TTL updates; 8- and 32-key
read-only transactions; 32-key finite-TTL reads; ordinary reads; two shard counts
for no-due maintenance; sparse/dense expiry; payload renewal/cancellation;
four-worker byte paths with Kevy; and native owned lifecycle.

`group_read<N>` aligns the first selected key down to an N-key group and declares
each distinct key once. With the planned power-of-two population of at least N,
all keys are in range. The independent oracle sums that exact aligned slice.
Full final values, residency and deadlines remain checked outside timing. The
32-key TTL case uses the same future deadlines and never substitutes a weaker
expiration contract. These workloads are **read-only declared transactions**;
their results must not be mislabeled as 8/32-key modifying transactions.

The runner continues to enforce source-before/after and actual-ELF binding,
exact snapshot identity, a shared measurement lock, deterministic shuffled
repetitions, retained failure output, actual operation counts and independently
recomputed histograms. C2 failures must receive a new explicit source identity;
successful C1 rows must not be overwritten or selectively replayed.

## Validation boundary

This note is source and plan review. The parent owns C2 compilation, formatting,
strict Clippy, smoke execution and the complete result receipt. No C2 throughput,
CPU, memory or percentile result is asserted here. In particular, source removal
of a branch does not establish its absence in the final executable or a portable
speedup. Shared-host limits and all measured adverse cases remain binding.
