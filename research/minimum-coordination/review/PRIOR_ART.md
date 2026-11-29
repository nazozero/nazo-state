# Independent admission and lifetime audit

Review date: 2026-11-29. Parent source: `2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`.
This note is source analysis and conditional reasoning, not a new timing result.
No benchmark or library modification was performed by this reviewer.

## 1. Bind the actual mature control

Both the repository and the round-six inline harness resolve **parking_lot
0.13.0**, **parking_lot_core 0.10.0**, and **lock_api 0.5.0**. The old 0.12.x
description of automatic eventual fairness (approximately 0.5 ms, with long
critical sections forcing fair handoff) **does not describe this control**.
The upstream 0.13.0 changelog, dated 2026-10-21, explicitly removes automatic
eventual fairness and retains explicit fair-unlock APIs. Local 0.13.0 `rwlock.rs`
also explicitly says default unfair unlocking can starve waiters.

Inspected exact dependency files (SHA-256):

The cached crate's `.cargo_vcs_info.json` records upstream source commit
`1a5c3dd5c328b574234082e3ae4d8de078090d87`; the raw-source link below is pinned
to that commit.

| File in parking_lot 0.13.0 | SHA-256 |
|---|---|
| `src/raw_rwlock.rs` | `a4f071d3dd00512a07bc7301ea14b50aa28a2f12bfa04566b1d44f2d4d55e794` |
| `src/rwlock.rs` | `4f89c2f73207e7db5fe31ee91a12eb909fcc3c7fe3724ca064ab2cf4ecb69ea0` |
| `src/raw_mutex.rs` | `cc0e10037f14cc2d5f535a7d9ae57ff16258dd7b6eb8ed36cb59d2c6f4666fdd` |

Actual paths in `raw_rwlock.rs`:

- `try_lock_shared_fast` increments the shared count through Acquire CAS;
  `unlock_shared` uses Release `fetch_sub`. Concurrent readers modify one
  shared atomic state even though they only read the payload.
- `lock_exclusive_slow` can claim `WRITER_BIT` even when waiters are parked.
  Once claimed, it prevents ordinary new readers while existing readers drain.
- Ordinary `unlock_exclusive` clears ownership before waking waiters.
  `unlock_exclusive_or_upgradable_slow` delivers `TOKEN_NORMAL`, so a woken
  waiter must compete again.
- `unlock_exclusive_fair_slow` instead retains ownership and transfers it with
  `TOKEN_HANDOFF`. This can prevent barging but can force scheduler handoff.
- The slow path uses adaptive spinning and then parks. The current Inline
  prototype instead spins 32 times and subsequently repeatedly calls
  `yield_now`; yielding is not parking and does not establish queue fairness.

Sources: [upstream changelog][changelog], [versioned raw RwLock source][raw],
[explicit fair-unlock contract][fair]. These identify mechanisms; they do not
prove which mechanism caused any measured outlier.

## 2. Why the pure-read result is plausible, and where it ends

The frozen Inline implementation uses one padded reader slot per exclusive
participant and shard. With no writer, each reader writes its own slot and
reads a common gate that stays unchanged. It avoids many readers modifying the
same reader-count word. It **does not eliminate synchronization**: admission
still uses a SeqCst slot store, a SeqCst gate confirmation and a Release exit.

This is the established distributed-reader-indicator tradeoff described by
Dice and Kogan, not an additional property of Local Seal, historical views or
native-object projection. The advantage is most plausible for frequent short
reads sharing a small number of locks. It need not persist when lookup or
callback work dominates, when few readers share a shard, or when writes are
frequent. Parent timings establish a scoped observed benefit; without PMU
evidence, no particular cache-coherence traffic reduction has been measured.

A writer closes the gate, reads every participant slot, and waits for active
callbacks. Those reads interact with cache lines readers subsequently modify;
each gate change also interacts with reader loads. Metadata is O(SP), scan work
is O(P) per admitted writer, and consecutive writers can repeatedly close the
gate before a waiting reader completes admission. Removing per-value Nodes did
not remove any of these costs. The sequential slot scan can wait first for one
paused reader, but no scan reordering can make native table mutation safe while
that reader still holds permission for the same shard.

BRAVO is useful prior art, not a free replacement: it combines a visible-reader
table with an underlying lock and a bias/revocation policy. The paper's
revocation-cost bound uses a simplified cost model that explicitly excludes
collision and near-collision costs. Its extra mode, timestamps, fallback and
global table do not establish zero overhead for ordinary nazo-state operations.
Do not add this machinery merely to preserve a headline pure-read ratio.
Sources: [USENIX paper entry][bravo], [author paper, sections 2–3][bravo-pdf].

## 3. Native lifetime prevents several apparent shortcuts

The required read callback executes once over an actual `&V`; `V` may be
non-Clone and contain pointers, allocations and a destructor. If that borrow
is paused indefinitely, the same value cannot safely be moved out and handed
to an unrestricted owning caller until the borrow ends. The owning caller may
immediately mutate or destroy it. This is an ownership argument, not a claim
that all unrelated keys must wait.

- Baseline and Inline intentionally wait at shard admission; the lock protects
  both the table layout and all borrowed native values in the shard.
- RCU separates unlink/publication from reclamation and waits for preexisting
  readers before reclaiming. Replacing synchronous owning return with
  `call_rcu`, a retirement ticket or a deferred result changes the contract.
  If owning return remains synchronous, the corresponding reader wait remains.
- Hazard pointers protect specific retired nodes and can permit unrelated-node
  progress. They still require a protected acquisition/validation protocol and
  a retirement scan. They do not by themselves protect a moving inline table
  or implement atomic multi-key publication.
- A seqlock-style retry after speculative non-atomic native reads does not
  retroactively make a Rust data race, use-after-free or repeated `FnOnce`
  side effect valid. This is not an equivalent drop-in control.
- `Arc` can prolong lifetime but moving out an owned non-Clone `V` still needs
  unique ownership. A permanently stable native address is an extra contract;
  ordinary scoped borrowing does not require that address between operations.

The Linux RCU documentation explicitly keeps updater serialization separate
from reader lifetime and distinguishes synchronous grace periods from deferred
callbacks. It is evidence about the mechanism, not a recommendation to use a
kernel-specific RCU API in this synchronous Rust library. The IBM hazard-pointer
paper is a separate reclamation mechanism, not a universal transaction result.
Sources: [Linux RCU documentation][rcu], [Michael's original publication][hp].

Consequently there is no finite universal writer tail bound with arbitrary
callback pauses under this contract. Report callback residence, scheduler
delay, operation completion and reclamation separately. A low P99.9 from short
callbacks is evidence for that workload only.

## 4. Two minimal, separately testable changes

These are hypotheses, not accepted improvements. Do not combine them before
measuring their individual effects. Ordinary read paths need no new mode,
registration, timestamp or instrumentation for either experiment.

### A. Explicit fair release as a mature admission control

Compare exact Baseline against the same table and operations with exclusive
guards released using the existing `RwLockWriteGuard::unlock_fair`. A small RAII
wrapper is needed if the same policy is intended for early returns and unwind,
not just successful transaction completion. This changes admission policy,
without adding reader slots, histories, a timer or a new reclamation scheme.

Prediction to falsify: hot-write per-thread service gaps and CPU wasted on
recompetition may improve while maximum throughput may fall because ownership
must reach a parked waiter. Reader-count contention and ordinary pure-read
cost are unchanged. Measure per-thread progress as well as aggregate roles;
otherwise repeated wins by one writer can masquerade as fairness. Include
uncontended write and disjoint-write controls, because fair unlock has a
different fast-path instruction sequence.

Counterexample to overclaim: if the next waiter is descheduled, strict handoff
can delay a runnable thread that unfair acquisition would allow to proceed.
Fairness does not imply a real-time bound or minimum CPU cost.

### B. Release transaction shards in reverse acquisition order

Both frozen implementations acquire distinct shard IDs in ascending order and
store guards in a Vec. Baseline currently uses ordinary Vec destruction to
release them; [Rust documents][vec] that Vec does **not** guarantee element drop
order. Any currently compiled forward-release behavior should be established
by code generation or a witness, not treated as a stable language contract.
Explicit reverse release would keep the first/common acquisition shard closed
until every later shard is open. All staged changes already precede any unlock,
so this does not change transaction atomicity or callback invocation count.
It can be implemented only in the transaction guard collection; point reads,
point writes and per-record representation are unchanged.

Prediction to falsify: for transactions on the same shard set, a newly admitted
transaction no longer acquires the first shard while its predecessor is still
releasing a later shard. This may reduce a handoff/wakeup window. It need not
help arbitrary overlapping shard sets or point operations. Include same-shard,
same-pair, disjoint-pair and overlapping-pair controls and retain adverse cases.

Counterexample to overclaim: a transaction using only a later shard can arrive
as soon as it is released, so reverse release does not make all subsequent
transactions nonblocking. Neither release order changes sorted-acquisition
deadlock avoidance. An RAII collection is needed to make reverse release apply
consistently to all-Keep callbacks, callback panic and commit errors as well as
successful publication. No callback retry is needed.

Earlier exploratory consideration: serializing Inline writers with an added
parking_lot Mutex leaves its read path unchanged and can reduce busy waiting,
but adds a second writer synchronization object beside the closed-reader gate.
It also does not by itself admit waiting readers. It is therefore a secondary
control, not a recommendation to enlarge the protocol before the two smaller
tests above establish the remaining problem.

## 5. Evidence limits

This reviewer read the local frozen native implementation, Baseline
`src/store.rs`, the resolved lockfile and the actual cached 0.13.0 source, plus
the primary sources below. No numeric speedup, fairness guarantee or new
memory-safety certification is asserted here. BRAVO's accessible author PDF
contains draft/editorial text; this review relies on its algorithm section and
the published USENIX entry, and does not treat its editorial notes as results.

[changelog]: https://github.com/Amanieu/parking_lot/blob/master/CHANGELOG.md
[raw]: https://github.com/Amanieu/parking_lot/blob/1a5c3dd5c328b574234082e3ae4d8de078090d87/src/raw_rwlock.rs
[fair]: https://docs.rs/lock_api/0.5.0/lock_api/struct.RwLockWriteGuard.html#method.unlock_fair
[bravo]: https://www.usenix.org/conference/atc19/presentation/dice
[bravo-pdf]: https://arxiv.org/pdf/1810.01553
[rcu]: https://docs.kernel.org/RCU/whatisRCU.html
[hp]: https://research.ibm.com/publications/hazard-pointers-safe-memory-reclamation-for-lock-free-objects
[vec]: https://doc.rust-lang.org/std/vec/struct.Vec.html#guarantees
