# Independent review of the atomic-payload sequence-counter baseline

This review addresses the concrete baseline ordering proposed for the fourth
round, not every algorithm called a seqlock. The proof below is independently
derived for atomic scalar payload and a serial writer. It is not evidence
that sequence counters are an original contribution of this project.

## Protocol and premises

For transaction n, with a fresh nonwrapping even completion value `2*n`:

```
writer:
    version.store(2*n - 1, Relaxed)
    for each payload word i:
        payload[i].store(next[i], Release)
    version.store(2*n, Release)

reader:
    a = version.load(Acquire)
    if a is odd: retry
    for each payload word i:
        result[i] = payload[i].load(Acquire)
    b = version.load(Relaxed)
    accept iff a == b
```

Premises:

1. One serial writer order. Concurrent producers need a charged exclusion
   mechanism; arbitrary concurrent version stores do not satisfy the premise.
2. Every payload is an atomic object. A non-atomic load concurrent with a
   non-atomic write would be a data race even if validation later retries.
3. Version values do not wrap or repeat. Exhaustion is checked before entering
   the odd phase. Initialization is safely published to the reader.
4. The preparation of all next values precedes the odd store. The exposed
   install loop contains no callback, allocation or recoverable exception.
5. The whole requested snapshot is read between the two version observations.

The Rust atomic ordering documentation identifies its orders with C++20:
[Rust Ordering](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html).
The proof uses release/acquire synchronization and per-object write-read
coherence, as specified in the working draft
[intro.races](https://eel.is/c++draft/intro.races). These rules order writes
before later observations connected by happens-before; relaxed final loads
still obey atomic coherence. The public documentation inspected on 2026-11-29
showed Rust 1.100.1; all executed project code remains pinned to Rust 1.100.0.

## Accepted-snapshot proof

Suppose an attempt accepts `a=b=2*n`. If n=0, interpret state n as the safely
published initial vector. Otherwise the first acquire reads the release
completion store of transaction n, which follows every payload write of that
transaction. Consequently each such payload write happens-before its reader
load. Write-read coherence prevents that reader load from observing a value
older than the last relevant write at completed state n.

Now suppose some payload load obtains its value from a later transaction m,
where m>n. Its source store is Release and the load is Acquire. The writer's
odd marker `2*m-1` precedes that payload store, and the reader's final version
load follows the payload load. Therefore the odd marker happens-before that
final version load. Atomic coherence requires the final load to observe that
odd marker or a still later version modification. Since versions never
repeat, it cannot observe the earlier `2*n`, contradicting acceptance.

Thus every payload observation of an accepted attempt comes from the logical
state selected by even version n: it is neither older than that state nor
from a later transaction. The vector is a complete committed snapshot.
Repeated equal payload values do not invalidate this argument, because the
proof concerns the actual source write of each atomic load; no uniqueness
of payload bit patterns is assumed.

For an unchanged payload that a writer elects not to store, use its last
source write at or before n instead; it is still sequenced before the final
release marker and the same proof applies. Skipping stores is not assumed
in a benchmark unless the implementation actually does it and charges
preparation work.

The final version load may be Relaxed because the required happens-before
edge is supplied by the acquired payload or first acquired version. It does
not independently need to acquire another event. The initial odd version
store may be Relaxed because its ordering reaches the reader through each
Release payload store. Replacing those payload stores or loads with Relaxed
removes that bridge and needs a different fence/proof; it is not a free
optimization of this protocol.

This establishes committed writer-prefix snapshots under the stated language
memory model. It does not establish a total SC order with unrelated external
objects, stronger real-time guarantees than the synchronization contract,
bounded retries, or a wait-free reader. A paused writer after setting odd can
make every reader spin; that behavior must be reported in the paused-writer
comparison with Local Seal, whose finite prefix can remain decodable.

## Why this is a useful performance baseline

The payload-release variant can lower to ordinary x86 stores instead of
requiring SC payload exchanges, while remaining a safe atomic-payload model.
It pays a shared version word, two version stores, K payload stores, and K+2
loads for an uncontended K-word snapshot. Layout and a mode that avoids
unchanged payload writes can change these counts and must be stated.

Its point read needs two version observations and one payload observation.
Its group snapshot can therefore have a shorter successful read path than a
Local Seal union double collection, while its version word can make unrelated
points retry during updates. It is a strong, semantically relevant baseline;
using an unnecessarily all-SC or lock-heavy baseline alone would bias the
comparison. Native Rust `V` borrowing remains outside both finite atomic-word
models and needs a separate ownership-safe baseline.

## Quiescent finite-generation rebase

This extension is implemented in `group.rs`, separately from the sequence
counter baseline. The type has private Arc-owned cells, a noncloneable Writer, and
cloneable Readers. A safe zero-copy reset can consume one Writer and one
matching Reader:

```
rebase(writer, reader)
  -> Result<(writer, reader), (reason, writer, reader)>
```

Check matching allocation identity and absence of pending repair first. Drop
the consumed reader, then call `Arc::get_mut` on the writer's private Arc.
Success is an actual unique-ownership witness: no other Arc or Weak may
reference the allocation. Failure returns the unchanged writer and a
reconstructed matching Reader. Do not substitute a `strong_count` sample for
the exclusive witness.

On success, use exclusive `AtomicU64::get_mut` access to compute each completed
visible scalar from its member and group words. Rewrite each member to that
base with delta, generation and seal zero; zero the group word and reset the
writer generation. The same allocation is retained. Recreate the sole reader
and return the pair. All existing reader clones, including paused ones, cause
rejection; ordinary Rust borrowing also prevents consuming a Reader that is
currently borrowed by a read attempt.

The relevant ownership contract is documented by
[Arc::get_mut](https://doc.rust-lang.org/std/sync/struct.Arc.html#method.get_mut):
it grants mutable access only without other strong or weak references and
does not clone the payload. `Arc::try_unwrap` could also witness ownership but
moving the cells into a newly allocated Arc is unnecessary for this reset.

This is O(K) quiescent normalization with an explicit pause and handle
handoff, not concurrent wrap, online reclamation, or a native-value borrowing
solution. Tests reject a paused extra Reader, reject mismatched allocations
and pending repairs, preserve values and allocation identity on success, and
permit a subsequent generation-one publication. The API returns ownership on
every failure so that failed quiescence does not destroy the caller's live
state. These checks establish this bounded ownership transition; they do not
remove the earlier no-wrap requirement while any reader remains admitted.
