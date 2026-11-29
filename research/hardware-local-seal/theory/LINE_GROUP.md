# Star groups, line ownership support, and executable boundaries

This is an independent fourth-round specialization of the frozen #25
`LOCAL_SEAL.md` observable-coverage theorem and `FIXED_GROUP_CELL.md` kernel
family at `35379f847c97405391c0cd38ada2b287a19476a8`. The inheritance is explicit:
XOR encoding, a redundant group coordinate, maximum-generation decoding and
the final locally observable seal are prior results. No worldwide novelty is
claimed for those ingredients or for this specialization.

The executable source is `../prototype/src/group.rs`. Its current contract is
one writer capability, a fixed nonempty group, 16-bit values, one 31-bit fresh
generation domain, and no concurrent generation reuse, raw native pointers,
reclamation, runtime layout changes or persistence. An explicit quiescent
rebase consumes all reader capabilities before restarting the generation
horizon. SC is the inherited order contract.
The separately parameterized Release/Acquire candidate relies on the new
writer-prefix argument in the independent review; stress tests are not a
weak-memory proof.

## 1. Remove tree routing when the admitted operation is a fixed group

Use one hidden root, K leaf cells `c_i`, and one redundant group cell `g`.
The visible state is

```
x_i = c_i XOR g.
```

Every point has the complete fixed two-cell footprint `{c_i,g}`. A whole-group
snapshot has the union footprint `{c_0,...,c_(K-1),g}`; repeating independent
point reads would not be an atomic snapshot.

For a prepared visible change `d_i = old_i XOR next_i`, choose nonzero epsilon
and use

```
q_i = d_i XOR epsilon,  q_g = epsilon.
```

Then `q_i XOR q_g=d_i`. Install every nonzero `q_i` unsealed at one fresh
generation, then install `g` sealed as the last store. All changed visible
rows contain `g`, so the parent's exact coverage condition applies. Every
coherent intermediate state decodes to the old vector before that last store
and to the new vector afterwards. Multiple earlier generations can remain in
different members; only seals at the local maximum generation participate.

A single-point replacement has a cheaper allowed support: install one sealed
`c_i` with increment `d_i`. Its only changed visible row contains that final
cell. Arbitrary alternation of these point and group operations preserves
the same coverage invariant and the serial-generation premise.

For a group operation, the exact word-store count is

```
C_word(epsilon) = 1 + K - count{i: d_i=epsilon},  epsilon != 0.
```

The implementation uses the first encountered nonzero mode, with O(K^2)
preparation and K temporary stack words. No-op groups consume no generation
and write nothing. A point update costs one store and two operand loads.
Group replacement reads all K member words and one group word before preparing
the correction array. Calling `update_with` additionally reads K+1 words to
pass an old vector to the closure; this extra preparation is charged in
`WriteCost`, not hidden behind a free input value.

This star representation trades global fixed-tree structure for a fixed local
group API. It does not automatically admit overlapping groups, arbitrary
transaction footprints, or a dynamic directory. It is useful as a minimal
hardware experiment because neither tree traversal nor group discovery can
obscure its publication cost.

## 2. A cache line is a support unit, not an atomic snapshot

`Cells<K>` is `repr(C,align(64))`, with K member `AtomicU64`s followed by the
group `AtomicU64`. K=7 occupies exactly 64 bytes; K=15 occupies 128 bytes.
The containing Arc allocation and its reference counts are additional
storage. Cloning a reader is outside the read loop; a read does not increment
the Arc counter. Alignment places the cell array at a line boundary on a
machine whose actual line size is 64 bytes; the layout test establishes Rust
layout, not the hardware's cache topology.

The key physical distinction is:

* Seven-plus-one words can require one line's ownership while still using up
  to eight independent store instructions.
* A 64-byte cache line is not guaranteed to be atomically read or written.
  The whole-group API validates the complete union footprint.
* With SC, each store can still lower to a locked `xchg`; line co-location does
  not eliminate its instruction or ordering cost.
* With the reviewed single-writer Release/Acquire candidate, the same support
  can use ordinary stores on the inspected x86 target. This is an instruction
  lowering hypothesis to verify against compiler output, not proof that
  coherence traffic vanishes.

For K<=4, the entire 16-bit logical vector fits in one `AtomicU64`; that direct
packed representation is a mandatory, stronger baseline. K=7 requires 112
logical bits, so it does not fit in a single 64-bit atomic. A lock-protected
array, safe atomic-word sequence counter, and an immutable snapshot algorithm
with its real acquisition/reclamation costs are appropriate group baselines.
None may silently weaken the returned whole-group snapshot semantics.

## 3. A line-support objective can disagree with the word mode

Partition the member coordinates into physical cache-line blocks B. Let
`B_g` be the block containing the group word. That block is always written for
a nonzero group request. For every other member-containing block, the line
is untouched exactly when **every** member delta in that block equals epsilon:

```
C_line(epsilon) = 1 + sum_(B != B_g) [exists i in B: d_i != epsilon].
```

If a block is homogeneous with common nonzero value v, choosing epsilon=v
removes its line from the write support. An inhomogeneous block cannot be
removed by any epsilon. A zero-homogeneous block cannot be removed within
the nonzero-final-group grammar. Therefore an exact line-optimal epsilon is
a mode of the common nonzero values of homogeneous eligible blocks, counting
each block once, instead of counting every word. If there are no such blocks,
all nonzero choices tie on the line objective, and a word mode is a valid
secondary criterion.

The proof is just the displayed equivalence per block, summed over disjoint
blocks. It does not assume that a line's actual invalidation traffic is fixed
or equal. With a separately justified fixed positive weight w_B per block,
the same proof gives a weighted block mode. Actual shared-cache residency,
sharer count, read traffic and temporal reuse need measurement before those
weights may be interpreted as time or transferred bytes.

### Concrete counterexample to optimizing only word support

Use K=24 with the group word on its own fourth line. The three member lines
contain these deltas:

| Line | Eight member deltas |
|---|---|
| B0 | `1,1,1,1,1,1,1,1` |
| B1 | `2,2,2,2,2,2,2,1` |
| B2 | `2,2,2,2,2,2,2,1` |

Epsilon 2 is the word mode, appearing fourteen times. Epsilon 1 appears ten
times, but is the only value that avoids a whole member line.

| Epsilon | Installed words including group | Written lines including group |
|---|---:|---:|
| 1 | 15 | 3 |
| 2 | 11 | 4 |

For a simplified cost `alpha*C_line + beta*C_word`, epsilon 1 is better
exactly when `alpha > 4*beta`. This threshold is a falsifiable performance
hypothesis, not a fitted constant or a hardware conclusion. On a resident
writer-owned footprint beta may dominate; when a hot read-shared line must be
invalidated, alpha can matter. The K=7 one-line implementation cannot
demonstrate this tradeoff: its line support is identically one for every
nontrivial group epsilon. It isolates instruction, decoding and retry cost.

The default Rust selector still minimizes word support. C3 adds
`begin_group_with_parameter(next, epsilon)` and its complete-operation wrapper
`replace_group_with_parameter`. They permit an explicit nonzero epsilon, so
the two policies can run on the same physical representation with the same
logical request. The shared preparation and installation code is unchanged;
there is no new shared metadata, pointer lookup or phase word. Explicit
parameter preparation is O(K), versus O(K^2) for the current word-mode scan.
A zero logical request remains a zero-store no-op for every supplied
parameter. A nonzero request with epsilon zero is rejected before any shared
write. This condition is necessary for the existing nonzero-final-cell grammar.

An explicit parameter is always a valid representative of the same kernel
coset, whether or not it appears among the deltas. Thus the change preserves
the logical specification and final-seal coverage; it changes only the
nonzero correction support. A uniform request with a different nonzero
epsilon deliberately writes all K corrections plus the group cell and still
has the same atomic outcome. This is a useful control against implementing
only the familiar one-store uniform case.

The K24 regression test toggles between the displayed target and zero in one
allocation, observing the actual member/group addresses and recording the
distinct address/64 units written by each repair step. It checks 15 stores /
3 lines for epsilon 1 and 11 stores / 4 lines for epsilon 2 while checking the
visible vector after every store. This establishes the implementation's write
support and correctness; it does not count hardware ownership transfers,
invalidations, misses or transferred bytes.

No automatic line-aware selector is implemented here. Selecting known epsilon
1/2 for the frozen adversarial request isolates the physical support effect
from parameter-search cost. A practical selector and its scan cost require a
separate experiment on K>7 with controlled placement and readership.

## 4. Reader, pause, generation, panic and conflict rules

Point reads first load member and group, then validate both. Whole-group reads
first load all K members and group, then validate that entire footprint. The
SC proof is the parent's no-ABA double-collect argument. No reader registration,
shared read-side increment or remote descriptor is used. Retries are returned
as a count. An arbitrarily paused reader can be safe within the remaining
generation horizon; it does not guarantee bounded retries or wait freedom.

Generation exhaustion is rejected before any mutation, including when all
preparation data have been computed. No-op groups remain allowed. Concurrent
wrapping is not implemented. `quiescent_rebase` instead consumes the writer
and a matching reader, then requires `Arc::get_mut` to establish exclusive
ownership of the encoded allocation. Any extra reader, including a paused
reader, prevents reset. With uniqueness established, it folds the committed
visible values into new generation-zero base words and retains the same
allocation. This is O(K) normalization plus a handle handoff, not online
reuse or reclamation. The independent ownership review appears in
`../sources/BASELINE_REVIEW.md`.

The sole `Writer` cannot be cloned. A Rust mutable borrow serializes API calls.
Multiple producers can explicitly share a Mutex around it; that is charged
writer serialization, not a new overlapping-writer publication algorithm.
Independent group objects have independent storage and generation domains.

`update_with` runs user preparation before physical mutation. A panic there
leaves the old state and generation unchanged. A `Repair` whose stores have
started completes on Drop, matching the parent contract. Forgetting it leaves
the pending bit set and rejects further writes. This is **commit-on-unwind
after exposure**, not general transaction rollback. The bounded prepared
installation path contains no user callback, allocation or fallible I/O.

## 5. Early persistence and native-ownership restrictions

The encoded value is a scalar or a lifetime-safe handle supplied by a future
ownership layer. XOR arithmetic on a 16-bit index does not establish validity
of a native reference, correct destructors, ownership transfer, or protection
between acquisition and first use. No such guarantee is attached to this API.

The current Drop-completes rule is incompatible with adding an arbitrary
fallible fsync between the first install and final seal: unwind could publish
without a durable record. A future persistence admission boundary must ensure
the durable record is already acknowledged before constructing a repair that
can commit on Drop, or introduce a separately proved reversible pending state.
Preparing a fully identified WAL record and syncing before the first physical
install is the simplest executable extension. The seal can then publish only
the state already recoverable from that record. Recovery still needs record
framing, torn-write detection, predecessor/order rules and acknowledgement
semantics; no current in-memory test supplies those guarantees.

## 6. Executable evidence and negative controls

The module's tests cover:

* Every installation prefix across 64 nonuniform three-member requests,
  alternating with point replacement, against a direct expected array.
* Exact one-store common-delta groups and charged arbitrary corrections.
* Paused first collection across nineteen later publications.
* Generation exhaustion, no-op at exhaustion and no mutation on rejection.
* Preparation panic, commit-on-unwind after exposure and forgotten repair.
* Quiescent rebase rejecting a paused extra reader, wrong allocation and
  pending repair; successful reset preserves the allocation and values and
  permits a new generation-one publication.
* Three real reader threads and a writer, both uniform and nonuniform
  seven-member groups, under SC and the Release/Acquire candidate.
* The encoded group's actual size and alignment.

The nonuniform threaded family is `next_i=t*(i+1)`, with t<=4999, so snapshots
can be checked against the exact invariant `value_i=value_0*(i+1)` without
16-bit overflow. Uniform-only stress would be weak evidence here because it
updates just the group word; the nonuniform family exercises corrections.
It remains a bounded stress test, not an exhaustive history or weak-memory
model checker.

Two rejected shortcuts share a minimal ghost. Start `[0,0]`, request `[1,2]`,
and choose epsilon=1; the correction is `[0,3]` and the final group increment is
1. An old second member combined with the new sealed group decodes to 1,
although that point's allowed states are 0 and 2. One unvalidated collection
can produce it. Storing the group seal before the member correction creates
the same ghost as a coherent state, which validation cannot fix.

Replay without the parent package or external dependencies:

```sh
/home/agent/.cargo/bin/rustc +1.100.0 --edition 2024 --test \
  research/hardware-local-seal/prototype/src/group.rs \
  -o /tmp/local-seal-group-tests
/tmp/local-seal-group-tests
```

Paths to the rustup binary are environment-specific; use the ordinary
`rustc +1.100.0` command when that binary is already on PATH. The root project's
new research crate also compiles this module. No main merge is implied.
