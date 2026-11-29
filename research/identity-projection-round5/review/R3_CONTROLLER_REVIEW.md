# R3 controller contract review

Reviewed source: `e3044069ffa13af9d0ee42740cb25db460f3d146`.
Review scope: source inspection of the compiled quartet controller, its
generator, the map's active/inactive dispatch and migration path, and the
source-bound correctness receipt. No benchmark, compilation or test was
run during the R3 timing window for this review.

This is an internal second-pass review, **not external peer review**. The
reviewer contributed the reference helper, generator and mathematical
notes; the map integration and its broad differential tests were written
and reviewed by other project agents. This document therefore does not
claim independent authorship of every reviewed component. It does not
validate real hardware performance, concurrency, or readiness to merge.

## Finding

No correctness blocker was found in the stated sequential controller
contract. Compiling the decisions preserves the inherited admitted family
and exact chosen transition; it does not create a new movement theorem or
establish a performance advantage. The implementation still pays address
ranking, table access, plan extraction, owner transfer and tag maintenance.

## 1. Why the finite equivalence check covers arbitrary live addresses

Each quartet has at most four distinct, nonzero live native addresses.
Replace the smallest occupied address by 1, the next by 2, and so on; retain
zero in empty slots. The four digits form a base-five signature. Every
order-preserving relabeling gives the same signature. The position of an
incoming address in this ordering is likewise determined by its insertion
rank. Removal supplies a physical slot.

The reference controller uses this ordering and the requested home bit;
it does not depend on address distances, alignment, or key/tag equality.
Thus matching the decoder and every valid insertion/removal decision on
all 46 admitted normalized distinct-address states suffices to transfer
the decision to every actual address alphabet under the contract. The
compiled table stores the reference's selected plan, including its tie
order. It is stronger than checking only the final abstract key set.

The generator derives the 46 states from the fixed inherited family and
invokes the unchanged reference for every table entry. The map keeps the
reference implementation as a control. The correctness receipt records
the generator, reference, compiled module, integration and test source
hashes; its test results are reported evidence, not a new execution by
this review.

## 2. Representation and request boundaries

The home-bit decoder uses 625 two-byte entries. Insertions use 460 two-byte
entries and removals use 184, giving **2,538 bytes of static table payload**.
The decoder combines a state index below 46 with four home bits. Packed
plans use at most twelve bits for the move count, insertion slot and two
ordered source/destination pairs. Neither valid encoding can equal the
`u16::MAX` sentinel.

Occupied pointers must be unique and nonzero. The map supplies addresses
borrowed from live owning `Box<Node<K,V>>` values and never reconstructs a
pointer from an integer. `Node` includes a cached hash and a next owner,
so its allocation is nonzero-sized even when user key/value types are
zero-sized. Distinct live native nodes satisfy the identity precondition.
Identical tags, hashes or key byte strings do not substitute for identity.

Inserting into a full quartet, reusing an occupied address, supplying a
home value outside `0..=1`, or removing an empty slot is outside the helper
contract. The map chooses a quartet containing a vacancy before insertion
and supplies the low bit of a hash-derived value. A removed slot is known
from exact key equality. The invalid-entry and bounds checks are executed
cost, not an invitation to use invalid inputs as ordinary control flow.

For each valid local update, the plan has at most two surviving
source-to-vacancy transfers. Owners and their query tags move together.
Removal plans are computed from the complete old quartet, then the
requested owner is taken before the survivor transfers. This matches the
reference controller's vacancy contract.

## 3. Map and resize integration

MODE6 takes the same active-pointer branches as MODE4 and replaces only
the decoder/planner calls. The active representation stores the next route
bit in the pointer family and fifteen following bits in the explicit tag.
On a projected growth, all hidden bits of each complete source quartet
are decoded **before any of its owners are drained**. This ordering is
necessary: a partially drained quartet need not represent the original
survivors' bits.

After the hidden bit has been consumed, the destination uses the ordinary
free-placement path until a paid refinement restores the active family.
The decoder is not invoked on this inactive free arrangement. Shrink,
explicit refresh and growth beyond the retained window obtain new bits
from cached native hashes and reencode the active family. Main projected
routes use old tile identity, decoded home bits and explicit tag bits;
overflow routing still reads native hashes.

The release-path statement about avoiding main native hash reads remains
properly scoped. Debug assertions may inspect native fields, and logical
counters do not establish which lines the processor fetched. Native
allocation lifetime is preserved by moving ownership handles, but this
does not itself prove a concurrent reader protocol.

The local two-survivor bound is not a whole-dictionary-operation bound.
A deletion followed by promotion from overflow can invoke two local
controllers, accounting for up to four survivor transfers plus the
promoted owner placement. Overflow traversal, full key equality and
capacity migration are additional charged work. Adversarial full-hash
collisions do not have a constant-time guarantee.

All modes now drain old tiles by mutable reference instead of moving each
whole tile by value. This common implementation change must be evaluated
using newly measured controls from R3. Historical R2 measurements remain
valid for R2 source but cannot isolate the compiled controller on R3.

## 4. Correctness evidence and remaining performance question

The bound receipt reports 16 passing library tests and strict all-target
Clippy, with exhaustive normalized plan equivalence, two numeric address
alphabets, a 4,000-step real-allocation/reuse plan comparison and 168,000
generated public-map operations across seven modes. This evidence checks
finite family preservation, exact collision handling and integration
behavior; it is not a model check of Rust's concurrent memory semantics.

The fair physical comparison retains the same-layout explicit packed-bit
mode. Its 24 bits fit the already available header word, so the implicit
quartet does not gain a cache line in this layout. Its potential benefit
cannot be inferred merely from removing a field or counting fewer native
hash reads. The immutable table payload is also distinct from total code,
linker padding, the original controller retained in the executable, and
the cache working set reached by actual queries and updates.

For C3, the decisive comparisons are construction plus maintenance,
preallocated single-split migration, sustained dictionary deletion and
reinsertion, and complete query paths under matched filter schedules.
The early-growth schedule confound remains excluded: changing when tags
are refreshed can reproduce a later filtering advantage without requiring
implicit pointer bits. The standalone three-bit fixture has a separate
contract: its timed churn changes an independently supplied class while
reusing a serial key, and is a local retagging comparison rather than
fixed-hash dictionary churn.

No C3 timing conclusion is made here. A successful finite compilation may
remove the transparent search overhead while leaving physical movement,
ranking dependencies or explicit same-line storage decisive. Reporting
that outcome requires the frozen-source measurements and their complete
path accounting.
