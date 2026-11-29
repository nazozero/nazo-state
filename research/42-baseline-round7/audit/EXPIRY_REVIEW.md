# Independent review: existing expiry bound without read-lock admission

Reviewer: the P evidence/review agent, independent of the gate implementation,
transaction patch and their tests. This is a source and contract review. The
reviewer did not compile, run tests or execute performance measurements.

## Reviewed snapshot and decision

The reviewed working tree is based on transaction commit
`6d26ee67d0b46bc725badda334b84f2499590129`, over production Baseline
`306d40af3cbf2fa591ddc7735064078ce2000903`. The gate change was uncommitted
when reviewed. These hashes identify the source and tests actually read:

| File | SHA-256 |
| --- | --- |
| `src/store.rs` | `76577504c74a7b9f96e0f78a0ae52a83de09290e0b70ccf7e2703882a78b6196` |
| `src/durable.rs` | `888e2dcac27b0c79fc30618e1b6c76fc9ef3a77d3edbece8b4dcc9e47fc67663` |
| `tests/state.rs` | `c208ba504bd96c2576f65dd87431391903c2781f952b33eed6f4bad46dcec32b` |
| `docs/semantics.md` | `f6a07cce36053ea6bcc5db07b02301b4796e0293a852a192a8f127641b5b9dad` |

**No remaining correctness blocker found for the stated source and ordinary
Store contract.** Proceed to the author's correctness gates and source-frozen
measurement. This is not a proof of complete Rust weak-memory semantics, a
performance result, or permission to merge production.

This change removes the read-lock acquisition needed to discover that a shard
is not due. It does not remove the scan of a due shard, provide an exact timer
index, or establish a new sparse-expiration algorithm. The native record and
ordinary read path remain unchanged at source level; compiler effects and the
cost of finite-deadline publication still require measurement.

## Invariant and encoding

Let `M = u64::MAX`, let the store's immutable origin be `o`, and define

`phi(t) = min(max(t - o, 0).as_nanos(), M - 1)`.

`phi` is monotone. Every finite deadline maps below `M`; `M` represents the
absence of finite deadlines. For every shard at an unlocked publication
boundary, its gate `g` satisfies

`g <= min(phi(d) for every resident finite deadline d)`,

with the minimum of an empty set equal to `M`. The invariant concerns physical
resident records, including already expired records awaiting collection.

If a coherent gate observation satisfies `g > phi(now)`, no record in the
associated published shard state has `d <= now`: such a record would imply
`phi(d) <= phi(now) < g`, contradicting the bound. The implementation correctly
uses strict `>` for the skip test. Equality must take the checked path.

Deadlines earlier than the origin map to zero and only cause early checking.
Encoding first uses `u128` nanoseconds and clamps before converting to `u64`,
so no truncation or wrap can produce a late bound. At and beyond the largest
finite tick, future deadlines may cause repeated conservative scans, but the
native `Instant` comparison still prevents early deletion. A finite tick can
never become the no-expiry sentinel. The same captured `now` supplies both the
encoded cutoff and all exact comparisons in that sweep.

## Concurrency and the inherited Issue #12 failure

[Issue #12](https://github.com/nazozero/nazo-state/issues/12) preserves this
failure: an upward repair observes actual minimum 100 while the scalar is a
stale 3; a concurrent writer inserts deadline 5, whose atomic-min leaves 3
unchanged; the cleaner then raises 3 to 100 and hides the newly due record.
Release/acquire alone does not prevent that failure, even if the scalar CAS
succeeds.

The new source excludes the interleaving using the **existing shard write
lock**. Every lowering publication, including an update that leaves the gate
numerically unchanged, occurs while holding that lock. The exact scan and its
upward repair hold the same lock continuously. A writer is therefore either
before the scan, in which case its record is included, or after the repair, in
which case it compares against and lowers the repaired gate. No writer can be
inserted between the scan and the raise. This exclusion, not a new memory-order
claim, resolves the old witness for this local summary.

`note_expiry` uses a Relaxed load followed by a conditional Release store.
There is no competing gate writer while its shard write guard is held, so a
read-modify-write or CAS is unnecessary. Lock handoff orders consecutive
publishers. A due sweep takes the same write lock and rechecks the gate with
Relaxed ordering before reading the table. It repairs the gate with a Release
store before releasing the lock. Two simultaneous sweepers therefore cannot
publish repairs computed from mutually inconsistent table states.

The initial Acquire load reads only the atomic scalar. It never authorizes an
unlocked access to a record, bucket, deadline or borrowed value. A concurrent
insertion can lower the gate after a sweep's observation and be collected by a
later sweep; the clarified contract does not promise to collect writes
overlapping each shard's observation. Logical expiration remains exact on
every ordinary operation. A sweep is not an atomic whole-store snapshot.

## Publication, failure, ownership and transactions

The source was searched for every `note_expiry`, gate store, table mutation and
direct durable access. There are two finite-deadline note sites: point
`mutate` and the Put arm of `transact`. Both execute only after their
`before_publish` hook succeeds and while the affected shard is exclusively
held. Note publication precedes native insertion/replacement, so an observer
can see an unnecessarily early bound during an in-flight write, never use that
observation to read native data, and will wait for the lock if it needs to scan.

| Path | Required behavior and inspected implementation |
| --- | --- |
| Native read / prepared read / miss | No gate access or new clock; original scoped borrowing and exact native TTL checks remain |
| Put without TTL | The `None` branch performs no gate load/store; an older low bound may remain conservatively stale |
| Put with TTL | Lower the bound under the shard write guard after the publication hook succeeds |
| Deadline extension / TTL removal / deletion | Leaving the bound early is sound; the next due scan repairs it |
| Keep / callback panic | Return or unwind before either note site; no staged TTL is published |
| Encoding or commit error | `before_publish(...)?` returns before the note; no uncommitted deadline changes the gate |
| Sweep | Recheck under exclusive guard, compare exact current deadlines, collect removed native owners, repair gate, unlock, then Drop |
| Store destruction | Ordinary native owners remain in the table; no extra owning pointer, generation, timer record or retirement queue is introduced |

The transaction patch is compatible with the gate. All declared dependencies
are still admitted in sorted shard order; one protected time is sampled before
the callback. A gate note does not relocate the table and therefore does not
invalidate a saved bucket index. Insertions/removals still invalidate saved
indices for that locked shard, including any later Put that needs to be found
again. Every note targets `shard_ids[i]`, matching the locked table selected by
`positions[i]`. All table and gate changes finish before any transaction guard
is released. Retired native values and records are dropped after all guards.

The change preserves the existing assumptions that Hash/Eq/destructors do not
panic or reenter and that allocation failure is not a recoverable transaction
rollback guarantee. It introduces no additional user-defined comparison or
destructor into gate maintenance. The review does not make stronger claims
about private staged-value Drop during an existing error/unwind path.

## Synchronous persistence and recovery

`DurableStore::change` and `transaction` retain their serialization/append/sync
hooks before publication. A failed hook cannot update the gate. The gate is a
derived in-memory bound and is not part of the WAL format. Recovery already
calls `inner.insert`, `insert_until` and `remove`; it rebuilds bounds relative
to the new store's origin while preserving the recorded absolute deadline
policy. It need not persist a process-local `Instant` or the encoded tick.

Checkpoint still locks all shards and serializes actual live records. It
neither trusts nor modifies the gate. Sweep needs no new journal entry because
the original deadline already governs logical expiration on recovery. The
existing I/O-failure/reopen requirement remains unchanged. No power-loss
property is inferred from this source review.

## Tests read and remaining validation boundary

The reviewer inspected the newly added tests, but did not execute them:

- `expiry_encoding_is_conservative_and_keeps_infinity_distinct` checks the
  pre-origin/equal-origin case, finite tick boundaries, saturation, distinct
  infinity and preservation of a far-future native value.
- `a_failed_commit_cannot_lower_the_expiry_gate` rejects point and transaction
  hooks with staged past deadlines and checks that the gate and state remain
  unchanged. The earlier transaction-hook test separately checks callback and
  commit invocation counts.
- `unready_sweep_does_not_wait_for_an_unrelated_callback` uses channels to hold
  a write callback while a no-TTL or future-TTL sweep completes without it.
- `concurrent_sweeps_and_deadline_changes_keep_exact_native_state` combines
  point changes, mixed-deadline transactions and two sweep workers, then joins
  and validates a final quiescent sweep and exact surviving values.

Existing tests cover stale minima after repeated extension, callback panic,
expired observations, native borrowing/owned extraction, structural transaction
changes and native Drop after the sweep guard is released. Durable reopen,
expired overwrite and checkpoint-failure tests exercise the unchanged recovery
integration. Concurrent tests are finite executions, not an exhaustive
weak-memory proof or a fairness guarantee. Author debug/release/all-feature
results belong in the separate validation receipt.

## Cost and stopping boundary

Finite TTL publication now pays the origin-relative conversion and atomic gate
access when lowering; no-TTL point operations bypass it. One origin is added to
Store, while the old `Option<Instant>` table summary is removed. Do not claim
unchanged memory or timing solely from source similarity. Charge actual
RSS/PSS, TTL changes, no-due sweeps, sparse due shards and dense scans in the
complete same-binary comparison. The experiment must retain any regression.

An ordered TTL index was considered and rejected before implementation. The
repository already contains `docs/expiry-experiment.md` and
`experiments/src/bin/expiry.rs`, including an exact BTreeSet and substantial
renewal/dense-expiry regressions. Those are logical-clock scalar experiments
with Rust 1.100.1, not a complete Rust 1.100.0 native/durable comparison. They
justify trying this smaller change first; they do not prove that every ordered
index is unsuitable. No new tree, adaptive layer or participant protocol is
needed to validate the gate deletion above.
