# Frozen first-round findings and the new research boundary

Baseline `306d40af3cbf2fa591ddc7735064078ce2000903` was verified as main at intake.
Only the immutable first-round checkpoints named in RESUME.md were read. Their
internal phase names such as ROUND2/SECOND_ROUND are earlier experiments inside
those frozen first-round commits, not other concurrent second-round work.

| Track | Read evidence | Finding that must not be rediscovered as success |
|---|---|---|
| Independent model, `077272b` | RESUME, LIMITS, results synopsis | Coverage certificates lost to stronger controls. A stale horizon count cannot answer every later horizon. Record-only extensions retain worst-case scan debt. |
| Data layout, `5fc11dd` | STATUS, theory/RESULTS, report synopsis | Address residues/quotienting, rank, fixed partner borrowing are known mechanisms. K4 gives a finite one-move construction, not a general new dictionary. Four-residue search timed out; timeout is not a lower bound. |
| Concurrency, `176f282` | RESULTS, semantic proof/rejection discussion | Acquire/Release double collection fails via IRIW. SC fixed-scalar reads can avoid shared writes but stronger pair-lock controls win write-heavy cases. Arbitrary native borrows and owned removal remain separate obligations. |
| Spacetime, `9353124` | REPORT, STATUS | One exact key/time prefix order fails; tree summaries trade sparse discovery against maintenance. Shared leases require real shared-update semantics. Repeated minimum extensions retain stale-leaf scans. |

## Actual baseline mechanisms inspected

`src/store.rs` uses hashbrown HashTable and aligned parking_lot RwLock shards.
PreparedRead stores a hash, query reference and shard; it does not cache a value
or position. Non-expiring reads skip the clock. Each table maintains a stale-safe
lower deadline bound; sweep checks it under exclusive protection, filters exact
deadlines when due and rebuilds the bound. Transaction keys are hashed, duplicate
keys rejected, shard locks acquired in a consistent order, the callback runs
once, and effects publish while the full footprint remains protected.

`src/durable.rs` encodes complete effects before calling the caller-driven group
committer. `src/commit.rs` serializes durable queue tickets, waits for the relevant
synced prefix, then allows publication. Queue failure poisons subsequent writes.
An algebraic certificate must not silently move publication before successful
sync, retry an opaque FnOnce callback, or return an expired entry.

## New question selected for an exact mathematical screen

Recent proofs repeatedly compare the same invariant through different views,
cancel large common terms, and isolate a small nonnegative defect. Test whether
an **exactly maintained low-order moment summary of deadlines** can certify a
negative expiration query after renewals without rebuilding a stale minimum.

This is a transfer hypothesis, not a novelty claim. Cauchy/Samuelson moment
bounds, Prouhet equal-power collisions and aggregate filtering are established
mathematics. The scientific targets are the exact certificate, its integer and
finite-word boundary, a scoped residual-probe lower bound, and falsification
against competent extrema controls. A useful constant-work sufficient condition
must not be mistaken for a universally exact decoder.

This differs from the earlier stale-horizon count: every changed deadline
updates the new moments, so the record-only-extension impossibility does not
apply directly. Its update arithmetic, extra metadata and remaining ambiguity
must therefore be charged and proved afresh. No timing rerun of a rejected
first-round candidate is justified.

## Gates

1. Prove sufficient conditions and find exact equal-summary counterexamples.
2. Audit prior art before any originality language.
3. Bound all arithmetic, overflow and arbitrary-deadline fallbacks.
4. Differentially check mutation, shortening, expiry, deletion and slot reuse.
5. Count all updates and fallback probes before benchmarking.
6. Only if a substantial new mechanism survives should it be integrated with
   generic ownership, concurrent transactions and durable publication.

No whole-engine candidate has passed these gates. Baseline/Valkey/Kevy formal
comparisons remain a later requirement, not something component results imply.
