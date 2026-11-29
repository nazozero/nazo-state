# Independent static review of adaptive heap maintenance

Date: 2026-11-29 UTC. Scope: this branch's new adaptive inbox/eager heap controls,
the diagnostic harness, and the first batch's own summary/data. No other
contemporaneous round-two candidate was read. No implementation file was edited,
and no build, test, timing experiment, commit, or push was performed by the
reviewers. The matrix/data cross-check was delegated to an internal subreviewer
while the protocol was reviewed separately. This is an internal independent
review of the implementation, not external scientific validation or permission
to merge the research branch.

## Decision

**Continue to the source checkpoint and the explicitly classified, risk-directed
shared-host diagnostic batch. No blocking protocol or measurement defect was
found in the reviewed source.** The adaptive variants are established bulk
refresh/heapify controls; this review establishes no originality claim.

The intended 294-case invocation must explicitly select seven variants:

```text
--suite strengthened --variants scan,flat,tree,heap,inbox,inbox_bulk,heap_bulk --trials 3
```

That count additionally assumes at least eight allowed logical CPUs. The
runner's default remains five variants, so using only `--suite strengthened`
would produce 210 cases on that host, not 294. This is an invocation requirement,
not a request to change the implementation.

The main remaining boundaries are unchanged: no exclusive physical resources,
no concurrent writer/cleaner timing, no durable general-purpose storage contract,
and no evidence that the chosen threshold is optimal. Nothing in this approval
turns a diagnostic result into a formal performance comparison with complete
Nazo-State, Valkey, or Kevy Embedded engines.

## Source identity and validation status

HEAD when read: `a0a1b139c25c159404aff3edf0654aa2f42490f5`, containing the first
285-case checkpoint. The adaptive sources were working-tree changes, identified
below by SHA-256. The same adaptive hashes were checked again after the focused
review. The prototype author independently reported 51 release tests, Clippy
with `-D warnings`, and formatting checks passing; those are the author's
execution results, not tests rerun by this reviewer.

| Source, relative to this research directory | SHA-256 |
|---|---|
| `prototype/src/inbox.rs` | `a1ae3c7b32b9eeacfdeae97ce7c3e7f5e538114f367a223349538c9e40a58e87` |
| `prototype/src/lib.rs` | `6a58247db6cc230075d1bc9eeb66b764882cf6c6ace45d8a0efcd979054cd3be` |
| `prototype/src/bin/measure.rs` | `db907989c87574584087199967ea8c6a7661cdcef84cff5c8aa5edbe97074d26` |
| `prototype/tests/inbox_tests.rs` | `cfc019e0f010924b60cf8f919fcf2bbac059af4641f1485d92fc02bdce9942b3` |
| `run_diagnostics.py` | `0e7ad9748c8b1e564d463438def61ffdf7dee0db363370cdb5c36f1f3b6619c5` |
| `results/initial/summary.md` | `250c4e4de74001c07ca61bba434a494f5725fd56f1fad1884d0eb3d1682ae195` |
| `results/initial/trials.csv` | `e1666cf3651f24958737a690a1cad338fde1479c5563032b3e32fbb93dde214e` |

## 1. Coverage during repair and bulk refresh

For a slot, let `a` be its actual encoded deadline (`NEVER` if empty or
nonexpiring), `b` its local conservative bound, `q` its notification bit, and
`H` its existing heap-node key. The useful coverage assertion, at leaf publication
boundaries, is:

\[
b\le a,\qquad q=1\ \lor\ H\le b\ \lor\ P\le b,
\]

where `P` is the sole cleaner's captured-but-not-yet-installed key. `P` is a
proof object, not a second allocated index. During a writer's record/bound/bit
transition the leaf remains exclusively locked; assertions about published
state should not pretend that every intermediate assignment is separately
visible as a completed leaf operation.

The existing `repair` function acquires the leaf, removes the current record
only if it is expired at the supplied cutoff, sets `b` to the surviving exact
deadline, and clears only that leaf's bit. It returns its captured key `C` after
releasing the leaf. Necessarily `C > cutoff` or `C == NEVER`. Until the cleaner
installs `C`, the private witness `P=C` explains the possible gap between a
cleared bit and a stale heap key.

There are two relevant subsequent writer cases:

* A writer publishes a deadline at least `C`. The captured key remains a valid
  conservative witness, whether still private or already installed.
* A writer publishes a deadline below the repaired bound. Holding the same
  leaf lock, it lowers `b` and sets the dirty bit. It cannot lose a 0-to-1
  transition against a concurrent clear of this leaf, because that clear needs
  the same lock. Clearing another slot in the word uses `fetch_and` on a
  different bit and preserves this notification.

If a writer completes before `repair` obtains the leaf, `repair` captures that
writer's current state before clearing its bit. If a writer completes after
`repair`, it follows the cases above. The old-bit shortcut therefore does not
erase the only coverage witness.

### Why bulk refresh does not introduce a new gap

`refresh_for_rebuild` uses the same `repair` operation and writes `C` into
`heap.nodes[heap.position[slot]].deadline`. The sole cleaner retains
`maintenance` throughout the refresh and heapify. No heap-root decision is made
while the keys are unordered. Direct key replacement does not change slot
identity or the inverse-position bijection.

After refreshing all `n` leaves, every stored key is after the cutoff or
`NEVER`. A writer that shortens a leaf already refreshed may leave a new due
record, but it also leaves the coverage described above. In particular, when
the new deadline is at or before the cutoff, it must be below the captured key
and therefore leaves a dirty notification. Later refreshes of other leaves
cannot clear it. Bottom-up heapify only permutes `(slot, key)` pairs and updates
their inverse positions; it does not discard coverage.

It is consequently correct to stop the current sweep immediately after the
rebuild, without another root-drain or bitmap pass. A record completed before
sweep entry and unchanged throughout the call is inspected by the full refresh
and removed if due. A new or newly shortened record overlapping that refresh
may wait for the next call, exactly as the documented weak sweep contract
allows. This is not a global snapshot or a promise to reclaim every record
that happens to be expired at return.

The same reasoning covers a slot repaired once in the individual prefix and
again in the bulk pass. An intervening insertion can legitimately cause two
different records in that slot to be retired in one call. The source correctly
does not retain the old universal `removed <= n` claim for adaptive concurrent
sweeps. The benchmark's `removed == n` assertions remain valid because its
writers have already stopped.

### Eager adaptive mode

Eager writers acquire `maintenance` before their leaf, so they cannot modify
records during the bulk pass. Reads need only their leaf lock and never consult
the private heap. Once heapify completes, the keys are exact for all current
records. Temporary inexactness during a leaf repair is private under
`maintenance`; it is not exposed as an available exact heap operation. The
locked eager bound accesses remain `Relaxed`, while the delayed protocol retains
its prior `SeqCst` accesses.

## 2. Heap order, lock order, and value destruction

The new `heapify` applies bottom-up `sift_down`. At each node its child subtrees
already satisfy heap order; swapping a violating child upward carries the
original node/key downward until both children are no smaller. `Heap::swap`
updates both inverse positions. Neither equal keys nor the infinity sentinel
needs a special swap rule. The empty and single-node heaps have empty heapify
loops. The child-index guard `index < len/2` also avoids constructing child
indices for leaves.

The lock graph remains acyclic for the implementation's own operations:

| Operation | Lock order |
|---|---|
| Delayed writer | leaf only |
| Eager writer | maintenance, then leaf |
| Individual or bulk cleaner | maintenance, then one leaf at a time |
| Read | leaf only |

No internal operation obtains maintenance while already holding a leaf, and
the bulk pass does not retain one leaf while acquiring another. User callbacks
still must not re-enter the same store. Ordinary blocking locks provide no
starvation or elapsed-time guarantee.

Removed records are moved into `retired`; their native values are destroyed
after the maintenance guard's scope ends. This includes records removed by the
bulk path. Heapify invokes no user comparison callback or value destructor.
Thus a destructor that blocks or panics does not strand the heap in its
temporarily unordered rebuild state. The working-step bound deliberately
excludes destructor execution and lock waiting.

Callback panics occur before the staged record mutation; the existing poison
recovery argument therefore continues to apply. The review does not extend
that argument into arbitrary recovery from allocation failure or a violated
internal invariant halfway through heap rebuilding. It also does not promise
that arbitrary callback-owned temporaries or rejected replacement values have
their destructors delayed until after all locks. The established guarantee is
about retired stored values on these completed operations. No new unsafe code
or custom reclamation mechanism is introduced.

## 3. Work and inventory bounds

For `n > 0`, define

\[
L=\lfloor\log_2 n\rfloor+1,\qquad T=\lceil n/L\rceil.
\]

At `n=0`, the constructor uses `T=1` without calling `ilog2(0)`; no leaf is
visited. `T >= 1` otherwise follows directly from the formula.

The threshold check occurs **before the next required individual repair**.
Exactly `T` repairs with no remaining obligation therefore do not cause an
unnecessary full scan. If an additional obligation exists, there are precisely
`T` completed individual repairs before the one full refresh of `n` leaves.
Both the dirty-bit loop and the due-root loop exit their individual-processing
path after this fallback, so they cannot initiate a second rebuild in the same
call.

Consequently:

\[
\mathrm{examined}=\mathrm{repaired}\le n+T.
\]

The individual prefix visits distinct slots: once a slot is repaired, its heap
key exceeds the cutoff, writers cannot modify the private heap, and each bitmap
word's snapshot is enumerated only once. The full refresh may revisit those
prefix slots, accounting for the extra `T` term rather than an incorrect `n`
bound. A finite slot inventory alone would not justify omitting this term.

With `W=ceil(n/64)`, the local index/record work on fallback is

\[
O(W+T\log(n+1)+n)=O(n).
\]

Indeed, `T*L < n+L <= 2n` for `n > 0`, and bottom-up heapify has linear total
height work. The cost of a no-fallback call is `O(W+k log(n+1))` for its actual
`k <= T` repairs. These are operation-work bounds, not CPU-cycle measurements
or lock-wait bounds. The threshold is a balancing heuristic based on those
asymptotic costs, not an empirically calibrated optimum.

There remains one heap node and one inverse-position entry per fixed slot.
Bulk refresh allocates no second deadline array or secondary timer inventory.
Transient retired-record storage can hold up to `n+T` records under concurrent
reinsertion, and its native-value size and destructor cost are not captured by
the permanent `layout_bytes` number. This does not contradict the stated
`O(n)` auxiliary-space class, but it matters when interpreting peak memory.

## 4. Existing checks cover the relevant new mechanisms

Static inspection found focused checks for arbitrary-key batch heapify and
inverse consistency, a writer updating an already refreshed leaf while another
same-word leaf remains unrefreshed, dense fallback, exactly `T` obligations
without fallback, sparse cleanup, and destruction after lock release including
the bulk path. The generic four-mode cases cover state/oracle agreement,
deadline boundaries, value ownership, callbacks, and concurrent cleanup.

The pause-controlled refreshed-leaf test addresses the actual coverage window;
it is more informative here than merely running a large number of unrelated
operations. The source also makes the threshold condition directly inspectable.
This review requests no additional test expansion before the planned batch.
Tests and this written argument remain distinct from a machine-checked proof.

## 5. Strengthened diagnostic matrix and prior result interpretation

For each of seven explicitly selected variants, each trial contains:

| Group | Cases |
|---|---|
| Foreground | `shorten_partitioned`, `read_hot`, `reset_hot`, each at 1/4/8 workers, 16,384 slots, 262,144 total operations: 9 cases |
| Maintenance | `quiet`, `sparse`, `dense`, `stale`, `dirty`, each at 65,536 slots and five in-process rounds: 5 cases |

This gives `7 * (9 + 5) * 3 = 294` process runs when all worker counts are
available. The new dispatches correctly select `new_adaptive` for `inbox_bulk`
and `new_eager_adaptive` for `heap_bulk`. All seven use the same harness and
phase accounting; there is no adaptive-only exclusion of maintenance work.

The matrix addresses concrete first-batch risks: quiet/sparse regression,
dense/stale cleanup cost, and foreground contention. At 65,536 slots the
threshold is 3,856; the matrix's maintenance populations are essentially zero,
one, or the entire array. Thus it does **not** measure the performance crossover
at `T` versus `T+1`, prove the threshold optimal, or rule out a constant-factor
cost jump there. Such conclusions must not be attached to this batch. A
separate threshold investigation is warranted only if that becomes the next
specific research question.

The previous timing corrections remain intact: both notification drain and
terminal expiry are charged; there is no intervening unmeasured full-record
read; stale-state creation is charged; and population/reset exclusions remain
explicit. Initialization or reset may themselves exercise bulk normalization,
but they establish the same declared starting condition for the next measured
cycle. They must not be silently added back as a claim of whole-engine cost.

The initial CSV cross-check found 285 rows, 95 cases with three trials each,
correct lifecycle sums, 262,144 successful operations and 2,048 samples in each
foreground run, complete terminal expiry, and the expected maintenance removal
counts. The inspected summary's reported medians/ranges agree with the data.
Its statements are limited to shared-host fixed-slot diagnostics and explicitly
exclude novelty, isolated-hardware conclusions, steady-state tails, and complete
engine comparisons. No overclaim requiring correction was found.

Retaining the original five variants while adding two bulk controls is an
appropriate response to the observed dense-maintenance cost. A poor result for
one tree or one incremental heap implementation is evidence about that concrete
implementation/workload pair, not a universal lower bound for the data-structure
family. Shared hot-key trials still do not overlap the cleaner, and `reset_hot`
is globally a mixture of shortening and extension, as already documented.

## Final disposition

No code correction is required by this review before the targeted diagnostic
batch. Save the source identity and review, invoke all seven variants explicitly,
and verify the manifest's planned case count before interpreting the result.
Preserve both favorable and unfavorable raw observations. Any later originality,
engine-equivalence, physical-cost, or merge decision requires evidence beyond
this approval.
