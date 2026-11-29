# Native addresses: baseline contract and a movable arena boundary

This is a source-only assessment made while the C4 measurements are running.
No implementation, build, test or timing was changed or executed for it.

## Fixed inputs and conclusion

The baseline is `306d40af3cbf2fa591ddc7735064078ce2000903`, specifically
`src/store.rs`, `docs/semantics.md`, `README.md` and its hashbrown 0.17.2
dependency. The compared boxed prototype is C4
`095bd6835349a3b89d384cc74752695ceefed2ff`.

**The baseline does not promise that the outer native V has the same address
across separate store operations.** It promises a valid, protected native
borrow during the callback, without copying the read payload or requiring V
to implement Clone. Moving an owned Record between callbacks under the same
exclusive shard protection can preserve that contract. Replacing individually
boxed Records by an arena is therefore an admissible research direction; it
still needs its own ownership, lookup, transaction and cost proof.

This is refinement of the published Store contract. It is not a claim that
every pointer-observing callback returns identical integers in the boxed and
movable implementations, or that the stronger C1–C4 resident-address invariant
has already been removed from those frozen implementations.

## What the baseline actually does

The fixed `Table<K,V>` contains `HashTable<Record<K,V>>`. A Record contains
`hash`, `key`, `value` and `expires_at` directly; it does not contain a Box<V>
or a Box<Record>. The README explicitly distinguishes an inline `[u8;64]`
value from a `Vec<u8>` with its own dynamic allocation. An absent-key insertion
calls `HashTable::insert_unique` while holding the shard write guard.

In the pinned dependency, `HashTable::insert_unique` documents that entries
may move to a new table. `RawTableInner::resize_inner` allocates the new table,
transfers each occupied record into it and frees the old table without dropping
the transferred values. This is direct source evidence that even a surviving
baseline inline value is not permanently address-stable when its shard grows.
The baseline need not expose a reserve method for this to happen: insertion
already reaches that path.

The API and normative semantics agree with the representation:

| Operation | Actual lifetime or ownership guarantee |
|---|---|
| `read` / `PreparedRead::read` | `&V` is valid during the callback under a shard read guard; its returned R cannot borrow that V |
| `update` | Its one callback observes `EntryRef<&V>` while the shard write guard is held; staged changes apply after the callback returns |
| `transaction` | All input references are observed under all affected write guards; one callback finishes before publication starts |
| `PreparedRead` between calls | Caches hash, query and shard only; the documentation explicitly excludes a cached value or location |
| `remove` / replacement | Returns an owned V after prior shard readers have finished; the outer V can move into the caller normally |
| Cleanup / growth | Runs under exclusive protection and may move out or drop resident Records; no surviving callback borrow is admitted concurrently |

The normative `docs/semantics.md` also says a read does not acquire an
application-visible lease beyond the call. None of these APIs returns `Pin<&V>`,
`Pin<&mut V>`, an owning stable-address entry guard or an incarnation handle.
No implementation inference is needed to weaken an explicit pinning promise:
there is no such baseline promise to begin with.

## Three different address observations

1. **A currently borrowed outer V.** It cannot be relocated or destroyed while
   the admitted reference may still be used. An arena must retain the shard
   read/write guard through the whole callback, just as the current Store does.
2. **A resident outer V between calls.** Its address is not fixed by the
   baseline. A safe callback can export its pointer as a raw pointer or integer
   and compare that integer later, but this does not extend the reference's
   validity or supply a promised equality on the next call. Dereferencing a
   stale raw pointer would need an independent valid lifetime guarantee.
3. **An allocation owned by V.** Moving a Vec, Box or Pin<Box<T>> owner does not
   require cloning or serializing its pointee. An ordinary safe move retains
   that ownership. The implementation must not replace the payload with a
   reconstructed copy just because it stopped preserving the outer V address.

Thus the paused-borrow and owned-buffer assertions in the independent tests
remain semantic requirements. Assertions comparing `&V as *const V as usize`
before and after unrelated insertions are additional tests of the boxed
representation. They correctly verify C1–C4, but should be labelled as such
in a future arena control. Historical passing results must remain unchanged.

Pointer-observing or address-tracking safe callbacks can distinguish two valid
implementations; logical equivalence must be stated at the published contract's
level, not as bit-for-bit equality of arbitrary allocation observations. This
is the same reason two independently allocated stores need not expose equal
pointer integers even when both use Boxes.

## Pin and non-Clone are separate properties

Rust's primary [`std::pin` documentation](https://doc.rust-lang.org/std/pin/index.html)
distinguishes a move between borrows from a permanent pinning promise. Its
[`Unpin` documentation](https://doc.rust-lang.org/std/marker/trait.Unpin.html)
explicitly explains that unpinned `!Unpin` values can be moved normally. An
arena accepting the same owned V as the baseline therefore does not need a new
blanket `V: Unpin` bound. Storing a `Pin<Box<T>>` as V moves the owning handle,
not its pinned T. Conversely, an arena must not extract or relocate an already
pinned pointee through an invented unsafe shortcut. These are ordinary Rust
ownership rules, not a newly proved pinning mechanism.

Non-Clone requires a unique move path with exactly one eventual destructor for
each owned value. It does not prohibit ordinary ownership transfers of the
outer V. C4's Box<Record> is stronger than the baseline in its resident-address
behavior, but it still does not pin V through owned removal: removal moves V
out to the caller.

## Sufficient integration obligations for an arena experiment

The following proof boundary follows from the existing callback contract:

- All references into a shard arena are created and consumed within an admitted
  region guard. Growth, compaction, removal and slot reuse require its exclusive
  guard. This includes cleanup, recovery loading and any future maintenance API.
- A transaction finishes the callback before relocating any observed Record.
  Its fixed logical keys and staged owned changes remain valid, but raw arena
  coordinates may require repair after the first publication step. Current
  exact-key revalidation cannot be replaced with trusting an old index.
- A read hint remains an untrusted candidate. Validate current occupancy,
  complete hash and exact Key under the current guard, otherwise perform the
  complete route search. A stale negative still has no absence authority.
- Each resident V has one owner; relocation transfers it without running user
  Clone or a codec. Removal/drop accounting and callback-panic atomicity remain
  unchanged. Replaced or removed values are retired only after the prescribed
  publication and guard-release sequence.
- All routing, gate and occupancy metadata that refers to a relocated Record
  must be consistent before releasing the first affected region guard. The
  absence of permanent addresses does not authorize partial transaction visibility.

FnOnce admission is unchanged: acquire all affected regions, sample the shared
transaction time, invoke the callback once and hold those guards through all
publication. Arena growth must not introduce an optimistic retry of that
callback. The TTL counterexample in `visibility-review.md` still excludes
substituting only writer reservations when concurrent readers can observe
expiry during a paused pending renewal.

Durable publication keeps the same ordering: validate and stage the complete
logical effect, append/sync its frame, install the assigned logical origin and
publish all native changes before releasing affected guards. Check new slot-ID
limits and any explicit fallible capacity admission before the journal decision;
do not introduce a recoverable post-sync refusal that allows the handle to
continue with an unapplied committed frame. Existing append-I/O fail-stop and
callback-panic rules remain in force. Moving authoritative residents under the
guard does not itself require a WAL record, but losing or duplicating an owner
while repairing directory IDs would still violate both volatile and durable
state semantics.

The existing gate modes H1–H4 encode the route bit and conservative deadline
certificate directly. Their route representation does not require the Box
address ordering used by earlier implicit-pair modes. An arena experiment
must not silently apply that conclusion to C1–C3's address-ranked algorithms.
Those algorithms would require a new stable rank or another proved encoding.

## Slot coordinates are not durable origins or access permissions

A private arena slot can be reused without a generation if every use treats
it only as an untrusted coordinate and rechecks the current exact key under
the guard. That is current-key semantics, not old-incarnation semantics.
An exposed or queued incarnation handle needs a separate domain/identity
scheme and a proof against reuse; finite wrapping generations are not a proof
unless wrap/reuse is ruled out while any relevant handle can remain.

The current durable origin is a transaction epoch **scoped by the key**.
Several Put operations in one frame deliberately share the same epoch, so
that bare number cannot uniquely name several arena residents. Physical
compaction must not create a new payload origin, and replay may assign entirely
different slot coordinates. A claimed common identifier would need to preserve
those distinctions, uniqueness and recovery ordering explicitly; otherwise
it adds translation work instead of removing it. Mathematical identity still
does not authorize a native dereference or prove that a WAL decision reached
stable storage.

The representation assessment will separately account for arena capacity,
vacancies, freelists or dense-tail repairs, extra lookup loads and moved bytes.
Removing one allocation per Record is a cost hypothesis. This source review
does not establish a performance gain or originality for an arena by itself.
