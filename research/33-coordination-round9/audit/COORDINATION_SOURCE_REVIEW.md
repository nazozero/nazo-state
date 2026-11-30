# Independent coordination source review

Reviewed F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5`, the locally cached
`parking_lot 0.13.0` / `lock_api 0.5.0` implementation selected by its Cargo lock,
and the initial P9 rotating-pivot acquisition candidate. This is a source and
algorithm review, not a timing result. No benchmark or build was run by this reviewer.

## Source identities

| Input | SHA-256 |
|---|---|
| F8 `src/store.rs` | `7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae` |
| F8 `src/durable.rs` | `c8b6599b0ef9a7fcc3e88e37b1888ab412e4ec213b18ba54095d438b148a4c83` |
| `parking_lot-0.13.0/src/raw_rwlock.rs` | `a4f071d3dd00512a07bc7301ea14b50aa28a2f12bfa04566b1d44f2d4d55e794` |
| `parking_lot-0.13.0/CHANGELOG.md` | `ab81443f8089746f8617b0e55963f6e29f63a8050ad86f543c8e6e84a1310506` |

The F8 copies are in `../baseline-f8/src/`. The dependency source was read from
the existing Cargo registry cache; no library implementation was substituted.

## Actual coordination scope

1. `Store::transact` hashes declared keys once, checks logical duplicates, sorts
   the affected shard IDs, and locks each affected shard once. It does **not**
   lock all store shards unless the declared keys cover all shards.
2. It takes write guards before calling the one-shot callback, including when
   the callback eventually returns all `Keep`. An arbitrary one-shot callback
   cannot be safely evaluated speculatively and then repeated after upgrading.
3. All affected guards are needed through publication: a `Keep` key may have
   influenced a change to another key. Releasing that key before publication
   generally breaks the atomic read/change contract.
4. The acquisition prefix is different: before all guards exist, the callback
   has not run and no borrowed values, staged changes or journal entries exist.
   A retained low-ID guard while blocking on a higher-ID guard is an avoidable
   cross-shard blocking dependency, subject to the cost of reacquisition.
5. Ordinary `read` takes only its shard's shared guard. The table's relocation
   and native-value lifetime make unrelated keys in that *same* shard genuinely
   share a protected physical object under the current representation. A
   per-key lifetime scheme would be a separate representation change, not a
   free reduction of the existing lock scope.
6. `DurableStore::checkpoint` really does acquire every shard's write guard in
   increasing order and retain them across serialization and journal sync.
   P9 acquisition changes must remain compatible with that unchanged path.

## Exact lock behavior relevant to the diagnosis

The raw lock has a main wait queue at its address and a reader-drain queue at
address plus one. `WRITER_BIT` means an exclusive holder if the reader count is
zero, and a writer waiting for existing readers otherwise.

- `write` first attempts `CAS(0, WRITER_BIT)`. Its slow path can claim
  `WRITER_BIT` even with readers or `PARKED_BIT` present, then waits for readers
  to drain. In the ordinary nonrecursive lock, new readers are excluded once
  `WRITER_BIT` is set.
- `try_write` performs only `CAS(0, WRITER_BIT)` and returns failure otherwise.
  A state containing only `PARKED_BIT` is therefore sufficient to fail a try,
  although there may be no active reader or writer. A retry counter is not an
  exact count of overlapping application critical sections.
- Normal exclusive unlock subtracts `WRITER_BIT` with Release ordering first,
  then visits the parking queue when needed. Selected waiters receive
  `TOKEN_NORMAL`: they must compete for acquisition again. A newly arriving
  thread may acquire before a woken waiter.
- Explicit fair unlock is a different path and can pass `TOKEN_HANDOFF` while
  retaining ownership in the raw state. It is not the normal guard Drop path.
- The 0.13.0 changelog explicitly removes automatic eventual fairness. The
  older 0.12 explanation involving periodic fair unlock cannot explain this
  measured version. The current public RwLock docs acknowledge starvation
  under default unfair unlocking.

Relevant source ranges are `raw_rwlock.rs` functions `lock_exclusive`,
`try_lock_exclusive`, `unlock_exclusive`, `lock_exclusive_slow`,
`unlock_exclusive_or_upgradable_slow`, `wake_parked_threads`, and
`wait_for_readers`. No hardware cache-coherence traffic or per-tail park/wake
sequence follows from this source inspection alone.

## Initial rotating-pivot candidate: safety and limitation

The proposed rule is: block only with an empty held set; keep the newly acquired
contended shard as a pivot; try the other declared shards; release everything
and select the next failed shard on failure. Only invoke the callback after the
complete set succeeds.

For memory safety and atomic state publication, this is compatible with the
existing typed guards. Before success there are no entry references or staged
values to invalidate. After success the existing lookup, common TTL instant,
one callback, sync-before-publication and synchronous lock-external retirement
can remain unchanged. A checkpoint waiting while retaining a prefix cannot form
a blocking cycle with a candidate that never blocks while retaining any shard.

The initial implementation can avoid an extra sort: keep the pivot in an
`Option<Guard>`, traverse the original sorted ID array, insert it when its ID is
encountered, and push successful try guards in that same order. Deduplicate using
the existing last-ID check. Reuse the original guard Vec with `clear`, so retry
does not introduce a new heap allocation. A failed iteration must drop both the
possibly uninserted pivot and every guard in the Vec before the next blocking
call. `continue` unwinds the local pivot scope; the next `clear` releases inserted
guards before `write`.

**Deadlock freedom is insufficient: this rotating-pivot rule admits a new
transaction-to-transaction livelock.** For two shards A < B and two transactions
requiring both:

| Step | T1 | T2 |
|---|---|---|
| Initial | Own A | Own B as recovery pivot |
| 1 | Try B fails; not yet released A | Own B |
| 2 | Own A | Try A fails; not yet released B |
| 3 | Release A, choose B | Release B, choose A |
| 4 | Blocking acquisition of B succeeds | Blocking acquisition of A succeeds |
| 5 | Try A fails before T2 releases A | Try B fails before T1 releases B |
| 6 | Release B, choose A | Release A, choose B |
| 7 | Acquire A | Acquire B |

Step 7 returns to the initial state. This schedule is fair to both threads, yet
neither callback ever runs. It is reachable after an initial high-shard blocker,
or after the original forward release lets a successor acquire A before B has
been released. No user callback needs to stay paused in the repeating cycle.
This is an algorithmic liveness counterexample, not a claim that the finite
hardware runs actually exhibit the cycle.

A bounded retry followed by the original holding-prefix path removes this
specific infinite retry but reintroduces the very blocking dependency and adds
a policy threshold. Random backoff or yielding adds CPU/scheduling policy and
does not prove starvation freedom. Neither should be silently introduced to
make this candidate appear generally acceptable.

## Smaller comparison worth evaluating

On try failure, release the acquired prefix, acquire the failed shard with no
other guards held, immediately release it, and restart from the smallest shard.
All successful partial sets then retain increasing acquisition order, avoiding
the rotating-pivot exchange above. The first shard may block; subsequent shards
only try. This adds a genuine extra acquisition/release of the failed shard and
may repeatedly lose its handoff, so CPU/op and ordinary mixed-load regressions
remain possible. This is not a starvation-free lock claim: the underlying raw
lock remains unfair and external operations can keep contending.

Preserve the F8 forward release order in the first acquisition comparison.
Combining reverse release at the same time would confound acquisition effects
with the already known P8 hotspot improvement and disjoint-tail regressions.

## Required narrowly targeted checks

- No keys; several distinct keys mapped to one shard; multiple distinct shards.
- Hash collision, growth/deletion invalidation, non-Clone values, one callback,
  and synchronous exact-once old-value Drop after all guards are released.
- A high shard with a paused reader, a transaction spanning low+high, and an
  ordinary low-shard reader. Observing the high shard's `try_read` fail confirms
  the writer has entered reader-drain; the low shard must then be available to
  the candidate. An arbitrary sleep alone does not prove this ordering.
- Full-shard and partially overlapping transactions alongside checkpoint and
  point reads/writes. Distinguish transaction acquisition time from callback,
  persistence, publication and destruction.
- Ordinary/disjoint mixed-load throughput, CPU per *completed* public operation,
  read/write P99 and P99.9, plus completion imbalance. Hotspot-only success cannot
  establish adoption. Instrumented acquisition counters are diagnostic and
  cannot replace uninstrumented performance results.

No production adoption is established by this review.

## Follow-up: cold conversion to an upgradable prefix

The parent proposed a second, nonretry candidate after rejecting rotating-pivot
liveness: on the first failed later `try_write`, consume the held write guards
into upgradable guards, continue acquiring the remaining upgradable guards in
increasing ID order, then upgrade the full set to write guards in that order.
The callback still runs only once after all upgrades complete.

**This is safe under the existing callback and key contracts.** The acquisition
phase keeps the global order, with upgradable mode exclusive against other
writers and upgraders. Once the complete upgradable set exists, upgrades wait
only for ordinary readers on those shards: a competing transaction or checkpoint
cannot hold a writer or upgrader on a shared shard simultaneously. Ordinary read
callbacks must not re-enter the store, so there is no new internal multi-lock
cycle. Point operations, the unchanged increasing-order checkpoint, and
partially overlapping transactions remain compatible. Converting guards does
not expose entry references or repeat callbacks; lookup, staging, persistence,
publication and retirement stay after complete write acquisition. RAII must
consume all intermediate guard owners on unwind.

**Its progress improvement is narrower than “prefix readers are never
blocked.”** Suppose A < B, a long-lived reader holds B, and a transaction needs
A and B:

1. The transaction owns write A and `try_write(B)` fails.
2. It downgrades A to upgradable, briefly allowing A readers.
3. `upgradable_read(B)` succeeds immediately alongside the existing B reader.
4. Upgrading A succeeds; A again excludes ordinary reads.
5. Upgrading B waits for the long-lived B reader. A readers are blocked for the
   remainder of that wait, just as in the original retained-prefix problem.

Thus the candidate helps the interval waiting for a *writer or upgrader* on a
later shard, while a *reader-drain* wait can recreate the exclusive prefix during
the upgrade phase. Reversing upgrade order merely moves this exposure to the
opposite side and is not a general solution. Both blocker kinds need distinct
tests and should appear in any handoff claims.

The cold path adds W-to-U and U-to-W atomic transitions for the already held
prefix. `Vec::into_iter().map(...).collect()` may reuse the allocation under the
actual Rust build, but this must be measured by an allocation census; it is not
a source-level guarantee to claim without checking. Do not use mixed guard enums
in the normal guard vector just to simplify the cold path, since that would
change normal-path representation. No extra retry loop, backoff, fairness policy
or mutable participant registry is needed by this specific candidate.

The rotating-pivot doc statement that a transaction never waits while retaining
other shard locks is false for this alternative. Documentation should describe
the upgradable acquisition interval accurately and preserve the full-write-set
requirement for the callback.

## Selected next candidate: relinquish the prefix once, then use F8 acquisition

After the pivot counterexample and the upgradable reader-drain limitation, the
parent selected a smaller candidate for correctness and measurement gates:

1. Acquire the first affected shard with the original blocking `write`.
2. Attempt later distinct shards with `try_write`.
3. At the first failed try, release the held prefix using `locked.clear()`.
4. With no other guards held, acquire and immediately release the failed shard.
5. Reacquire the entire original distinct shard set with the original increasing
   blocking order, without another try/restart phase. Continue normal execution.

### Safety and liveness assessment

This has no rotating pivot, no repeated transaction retry and no new retained
state. There is at most one preliminary wait with an empty held set. That wait
cannot form a multi-shard blocking cycle. Afterwards the original F8 global
order applies, including compatibility with checkpoint. The callback, entry
lookup, transaction TTL instant, staged changes and journal append are still
performed only after the complete final write set is held, so no user work or
observable mutation is repeated.

Unlike infinite “release, wait, restart” acquisition, this candidate always exits
the preliminary phase after that one wait and returns to the original progress
mechanism. The fair infinite pivot lasso above is impossible. This is not a
starvation-free guarantee: the underlying raw lock remains unfair, and there is
no finite wall-time guarantee for either its standalone wait or the original
fallback acquisition. No new policy parameter or adaptive threshold is needed.

The original Vec allocation is retained by `clear`. Normal successful paths do
not need another allocation, sort or guard representation. The fallback must
deduplicate the original sorted array just as F8 does. Empty transactions and
several keys in one shard require their usual behavior. Publication, return
values, normal release order and synchronous old-value destruction must remain
byte-for-byte equivalent outside acquisition and explanatory documentation.

### Precisely limited performance hypothesis

The first observed failed-shard waiting interval no longer retains unrelated
prefix write guards. This applies whether that lock is unavailable because of
a reader or writer. It does **not** remove every future retained-prefix wait:
the failed guard is released before the complete reacquisition, so another
thread may acquire it again. The fallback may then recreate the original
blocking dependency. A progress test for the first wait proves only that
specific interval.

The standalone acquisition/release is additional real work. A short conflict
that the original `write` would have resolved by spinning can become a larger
handoff, and a `PARKED_BIT`-only failure can cause relinquishing without an
active payload owner. Point-read source remains unchanged, but its concurrency
with transactions changes. Mixed-load throughput, CPU/op and both read/write
P99/P99.9 must therefore decide whether the net result warrants a handoff.

This review admits the bounded candidate to correctness gates and a finite
measurement, not to production adoption. The rejected pivot and upgradable
reasoning above must remain in the record; passing finite hardware runs cannot
erase their respective counterexamples.
