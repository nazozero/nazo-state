# Finite scans with migrating records: a concrete publication barrier

Status: a new cross-track *restricted positive control* in this audit, with a parameterized proof and independent finite microstep checks. It uses established mutator-barrier reasoning; it is not claimed to be a new garbage-collection or storage algorithm. It resolves one gap left by #17's ideal fixed-incarnation-inventory control without solving general directory, ownership, memory, or durability costs.

## 1. The gap it addresses

#17 proves that a physical cursor can repeatedly miss a continuously due incarnation that migrates behind it. Its positive control instead assumes a complete initial incarnation list and atomic identity resolution. #5 supplies the distinction between current-state TTL deletion and instance-directed deletion; #2 supplies the exclusion necessary to transfer an arbitrary borrowed value safely.

An alternative is to make migration preserve the scan's coverage. This does not require forbidding migration or pretending that a handle load and location protection are one atomic operation.

## 2. Exact component model

At phase start freeze a finite set of physical scan positions `[0,N)`. The positions and their locks remain alive through this phase. Records may migrate, including to newly allocated positions outside this set. There is one cleaner; its sequentially consistent cursor `c` ranges from zero through `N`. The pending domain is `R(c) = {c,...,N-1}`.

Each record has an exact current deadline. The fixed phase cutoff is `t`. The completeness target is any incarnation present at phase start which remains live and due at `t` throughout this phase except for relocation. An explicit deletion discharges the target; a renewal above `t` cancels that continuous-due premise. New or newly shortened records need not be covered by this phase. These are exactly the restricted current-state obligations, not a historical-snapshot or instance-directed API.

All accesses to a position use its lock. A borrow holds the position's read lock for its lifetime. Migration holds exclusive locks for both source and destination, in a fixed global lock order; these locks also protect payload transfer and the source/destination revalidation. The cleaner holds an exclusive lock on its current scan position. These are real synchronization costs, not a zero-copy/lock-free claim.

No elapsed-time guarantee follows from lock operations. The proof below assumes each requested lock eventually becomes available. Generic destructors are performed after releasing locks and charged separately.

## 3. Protocol

**Cleaner at `c<N`:** lock position `c`; inspect its current record and remove it iff its current deadline is at most `t`; publish `c:=c+1` **while still holding that position's lock**; unlock. Repeat until `c=N`.

**Migrator:** protect and revalidate source and destination; read `c` while both locks are held. If the record is due and the destination is outside `R(c)`, discharge it by current-state expiry removal instead of moving it. Otherwise publish the ordinary move. Unlock both positions. The extra work is a cursor read, a range test, and a deadline test on a relocation that already has the record protected. Removal/destruction and any index changes remain explicit work.

A more general variant could transfer a pending obligation to a persistent notification instead of removing the due record. That variant needs a new finite-notification/progress proof and is **not** established here.

## 4. Parameterized proof

Fix an arbitrary target incarnation satisfying the continuous-due premise. The invariant is:

> If this target has not been removed, its physical position lies in the pending domain `R(c)`.

It holds initially because every phase-start record is in `[0,N)` and `c=0`.

For a cleaner step, a target in the current position is removed under the exclusive lock before `c` advances. A target elsewhere in `R(c)` remains in `R(c+1)`. Publishing the cursor before unlocking ensures that another actor cannot insert the unprocessed target into the just-processed position while still seeing that position as pending.

For migration, source and destination are protected. If its destination is outside the captured pending domain, the due target is removed. If its destination is inside that domain, the cleaner cannot advance past that destination without taking its lock. Thus a cleaner advance through other positions cannot make the destination already processed before the move is published. If the move is published first, the cleaner subsequently sees the target when processing that position. Revalidation under both locks prevents movement of a removed or superseded source record.

The invariant is preserved. At `c=N`, the pending domain is empty, so no such target remains. Exactly `N` completed slot inspections suffice for the cleaner, regardless of the number or direction of migrations. This is a bound on its own completed scan steps; waiting and relocator work are not bounded by it.

The proof is target-wise and therefore applies to multiple records, provided relocation cannot duplicate logical incarnations and the same locking/publication rules hold. The finite executable deliberately checks one arbitrary target and leaves other slots empty; it does not claim that this finite model is a proof of a full dynamic dictionary.

## 5. Necessary distinctions exposed by negative controls

**Omitting the crossing barrier:** the target moves from unscanned slot 1 to already scanned slot 0, so a two-slot phase finishes without observing it. This is the frozen #17 obstruction in a finer lock model.

**Advancing the cursor after unlocking:** cleaner inspects empty slot 0 and unlocks while `c=0`. Migrator protects slots 0 and 1, sees `c=0`, and moves a due target from 1 to 0 as if destination 0 were still pending. Cleaner then advances to 1 and scans the now empty slot 1. It finishes without the target. All slot accesses are locked, so ordinary data-race freedom does not repair this coverage failure.

The shortest executable witnesses are retained in `connection-checks.json`; the independent model uses separate lock acquisition, inspection, cursor read, publication and release actions.

## 6. What it buys and what it costs

The positive control uses a fixed physical-address inventory plus one cursor; it does not allocate an `M`-token incarnation list or assume a bounded retrying handle resolver. In return it pays `N` slot inspections, preserves the old physical scan positions until phase completion, and requires migration to cooperate. When capacity `N` is much greater than the live population `M`, an identity snapshot can still be better. Relocation of payload bytes is not zero-copy; relocation of an owning pointer changes that cost but still has routing and lifetime obligations.

The protocol cannot reclaim a directory while another reader can use its locks or mappings. It does not bound retained historical capacity, allocator work, borrowed-value stalls, storage bytes, or per-relocation cost. Ordinary TTL semantics permit deleting a new due incarnation found at a destination; an instance-directed deletion contract would require extra identity checks. Full-engine transactions and synchronous durable publication remain separate.

## 7. Exact finite evidence

`check_connections.py` independently explores SC lock-level transitions for 11 positive cases: two, three and four positions; all initial target positions; and a three-position directory with a two-position phase inventory to exercise migration into growth outside the frozen range. Both negative variants produce a missed-target terminal state. Across all 13 cases there are **2,473 reachable states and 4,061 transitions**. The full case counts and shortest counterexamples are saved, with a source hash.

Run from the repository root:

```sh
python research/cross-track-audit/lifecycle/check_connections.py --out /tmp/lifecycle-connections.json
```

The same file also checks the distinct frontier-ideal proposition. It invokes no original research model and no timed workload.

## 8. Prior art and next falsifier

The source audit in frozen #17 already identifies Cheney, Baker, Dijkstra et al., Shenandoah, and structural snapshots. In particular, mutator cooperation and monotone collector progress are established. This contribution is a concrete adaptation and counterexample to a misplaced publication point, not a renamed foundational invention.

Before implementation, challenge multiple cleaners, overlapping phases, migration into occupied slots, batch remapping, shrink/reclamation, cancellation/panic in the movement operation, and non-SC cursor observation. Any claimed improvement over a captured-identity list must include old-directory retention and total relocation work. The next useful comparison is a mathematical cost/retention comparison under one explicit directory model, not another timing matrix.
