# A composition: isolated H3 guard reuse

Created 2026-12-12 17:03:57 UTC. Candidate for combination correctness and subsequent performance qualification; not an adoption or final acceptance.

## Frozen delta

- Parent: `3737fc35c8efe0d2ec1b2baa2989c8ba59e11959`, tree `ad1ba607171d26c909f746cb6d6ece449edf5fd8`.
- Take only H3 `5049a249a37efcae02f5d4d4566426cd0dcf0b4b` versus its parent `8a6f777ec8c89c9632d41f7483a1a2297e66872e`, paths `src/byte_memory/mod.rs` and `src/byte_memory/usage.rs`.
- Both resulting files match H3 byte for byte. H3's source starts from the same H2 core `6f0fa0b8` as 3737. Service product code, Cargo inputs, existing R4 lifecycle and C D1/D2 remain unchanged; one existing service test is extended below. No H4, H5, Counter, Native N or admission-summary candidate is included.

## Why this leaf

H3 passes the already acquired `Prepared` write guard to the observed update instead of dropping it and acquiring the same table again. Search admission is rechecked under the original guard; the normal observer/access/expiry path still performs the mutation and notification. The new helper is private; no storage layout, durability contract, allocator or public interface changes.

H's [existing evidence](https://github.com/nazozero/nazo-state/blob/844119b8b0da9f1dd50bc05b2ebe32ba088c3606/research/pr158-session-h-embedded/third.md) reports 40/75/40/40 acquisitions for head/H2/H3/H4 over the fixed policy/WATCH/operation control, and H3 LRU Native SET CPU versus H2 -11.40% paired median. These are H's original standalone records, not measurements on this composition. Its 110-case panel has no throughput/CPU warning versus the old PR, but still has 39 throughput and 42 CPU warning cases versus main, and a Byte GET tail counterexample. All remain applicable limits.

H4's ownership-transfer leaf is excluded: its large-value benefits coexist with small-value and P64 counterexamples. H5 remains HOLD for Request GET, high-frequency full-statistics overhead, added per-database memory and its recorded CI timeout.

## Qualification boundary

Independent source review found no new Search lock order: a rejected generation check drops the original guard before the outer indexed transaction. Existing H3 observer/subexpiry and unwind controls cover that branch. A specific gap remains in the existing service expiry test, which never attached an observer. This branch extends only `service_put_preserves_expiry_controls_for_expired_predecessors` with observed off/on after setup, checks one actual Write publication and retains all value/TTL/no_evict/lazy/active-expiry assertions (24 cases with replication,16 without). A token on an already expired row would not be a reliable mutation oracle. This new test is not yet executed.

The new risk is the H3 storage leaf combined with 3737's service/lifecycle changes, particularly feature-reduced Search admission, WATCH/LFU and expiration pause. Existing H3 controls are inherited rather than rerun as new evidence; this branch's actual correctness CI must identify the new source. Stock default-release ordinary performance and combination memory remain unqualified.

No local product build or measurement was attempted. Local `cargo fmt` could not start because `cargo` is absent from this execution path; formatting and compilation remain pending the source CI. CI success alone will not qualify performance. H owns ongoing ordinary shared-cost work on 655; this branch does not start a performance job or replace that frozen study.

CI receipt-only delta from latest PR `e055ad10574c3c5e7cf5ac4a3bfd40444dbb6ae6` is inherited exactly: retain stderr for the existing reply/PubSub comparisons. Test scripts, cases, timeouts and failure propagation are unchanged. Prior PR comparison failure is not declared fixed.

First source CI `49002318409` / correctness job `150721717553` rejected the added test formatting at memory/tests.rs:207. This successor applies precisely the emitted rustfmt block layout; no assertion or product change. The original failure remains recorded; its other capability jobs do not override it. The successor requires its own source CI.
