# Independent C4 ownership-partition review

**Verdict:** no confirmed native-lifetime, ownership-transfer or panic-cleanup
blocker was found in the reviewed `edge-ownership` implementation. The exact
death record can carry the unique destruction responsibility in this
restricted protocol; C3's separate birth-owner index is not required by its
semantics. This is a conditional source/proof review plus executable tests,
not a full Rust/provenance/weak-memory proof, a hardware result, or approval
to merge the main branch.

## 1. Reviewed bindings

| Artifact | SHA-256 |
| --- | --- |
| `prototype/src/lib.rs` | `1cd55f7e01bf80210c3779532e9ec804e24ad114be175506eee7d5d9b7aa25c3` |
| `theory/OWNERSHIP_PARTITION.md` | `f01ad25d2bd326ea868f22ae6d6ec7c4f27af3c47fa452864b64f2ff43501b60` |
| `model/ownership_partition.py` | `1309697714a6433805869f2280532c1bbc8c8e9cb2d40cb2b4669de4ddde0a5e` |
| `prototype/tests/partition_review.rs` | `fb2f6f337a2ca8c6c9765d0200f2d9f6ab5b5255457acacf16baf95e3cc138c9` |
| `prototype/tests/edge_review.rs` | `7d76a031f1218af813611f66ed546b6294b3440118b83e952af40b034d7733ba` |
| `prototype/tests/return_review.rs` | `61e495398a9f95954f4b1bb1510417f52ddcbd2ff64fdb0ce96aa857738a3010` |

`edge-ownership` depends on `edge-support`. The source retains the established
expected-root acquisition, confirming-pointer provenance, SC publication and
scanning, and optional Release-only same-slot narrowing. Those unchanged
arguments remain required inputs; ownership bookkeeping does not replace them.

## 2. Why removing the index is sound here

At operation boundaries, the native allocations still owned by the Domain
are partitioned by current support, unconsumed owning-edge deaths, and pending
deaths. During an operation, add the collector's detached cut bundle and local
destruction batch. Unpublished fresh entries remain private until CAS; a
successfully returned value belongs to the external caller instead.

This is a multiset invariant: every live allocation has exactly one active
destruction responsibility. It is not a count of every raw pointer occurrence.
Historical directories, already consumed D vectors and inert post-CAS private
token bytes can contain the same address without creating another Owner.

For old support `I + D` and new support `I + B`, successful CAS moves I's
responsibility into the new current support, D's into the new predecessor
edge, and the fresh B's into current support. D is disjoint from later supports
by no-resurrection. Failed CAS moves none of those published responsibilities.
Cut and pending transitions move their existing unique responsibilities;
they do not recreate ownership by looking up a numerical address.

Thus a pending D is enough to form a temporary raw Owner after the guard
checks. There is no separate birth arrival to await or correlate. A paused
birth Root still blocks reclamation through its full native support, even
though its View no longer stores a birth-owner container.

The current API's unique Entry membership, exact D construction, fresh native
allocation and one-shot edge consumption are essential. Physical aliases,
historical Entry resurrection, failed-proposal death delivery, or repeated D
delivery would invalidate the partition. Removing the map does not relax any
of these restrictions.

## 3. Actual publication and private cleanup

`Domain::new` retains ordinary private Owner cleanup until the whole Domain
has been constructed. The following length-clear is a local metadata operation
with no intervening user code. The empty private Vec's storage is then released
normally. The constructor does not publish access while keeping a reachable
automatic native destructor path for those same entries.

`commit` performs hashing/equality, directory construction, exact death
recording, and superseded-private-birth cleanup before it arms the private
`ManuallyDrop<Vec<Owner>>`. These Owners already contain raw native pointers;
there is no temporarily duplicated owning Box for an inherited value.

On successful CAS, the source touches only the private Vec length and storage.
It does not read the proposed View, its directory, or the fresh Entries. This
is necessary because another writer can replace the new Root and the collector
can reclaim that Root and some fresh entries while the first publisher is
still paused after its success. Protecting the first writer's old expected
Root does not protect allocations born in its new Root.

On failed CAS, the unpublished View contains only non-owning native descriptor
metadata. It is freed, and the private Owner Vec is explicitly destroyed once.
If a native destructor panics there, Vec cleanup still owns the remaining
private entries, and the ManuallyDrop container is not subsequently moved or
used. The unpublished D never enters the owning chain.

Pre-CAS arming is a sufficient small construction. The necessary semantic
condition is the absence of any reachable post-success native cleanup path;
it is not a universal theorem about the textual placement of ManuallyDrop.
The theory note was clarified accordingly during this review.

## 4. Collector, recovery and pointer provenance

The one-shot cut is unchanged from C3, including delivery of the cut root's
own D and skipping earlier null-cut boundaries. All potential candidates have
already left current and every later supported Root. Only matching Entry
guards and exact membership in known retained Roots can block their deaths.

An unblocked pending descriptor becomes `Owner(death.entry)` in a local
destruction batch. Constructing that raw wrapper creates no unique native
Box alias. Pending and retained-View state are restored before native user
Drop executes. A naked Vec of descriptors followed by a direct-Box loop would
not suffice: a first destructor panic could lose the remaining obligations.
The reviewed source instead preserves them through the owning batch.

`try_recover` requires a delivered pending death, then performs the same
second SC scan of other slots. Success removes the exact pending record into
a suppressed raw Owner, clears the ticket, and forms the native Box using
that record's original typed pointer. It does not require or reconstruct an
Owner through an address index. Failed recovery keeps both ticket and pending
responsibility. The old birth-Root and inherited-Root blocking cases remain.

After recovery, an old View kept until the next collection can still contain
the returned Entry's now-dangling descriptor. Historical membership is safe
because it reads only cached hash and raw pointer values, never the native
key/value through that descriptor. Native dereference still requires a valid
guard; integer equality does not supply pointer provenance.

## 5. Exclusive Domain destruction

The new exclusive destructor collects raw Owners from exactly three places:
the current directory, D vectors on the current owning chain whose predecessor
is non-null, and pending deaths. It frees already-detached known Views as
metadata, without following their historical previous links or consuming
their D again. It also skips the D bytes at the null boundary in the current
chain. All remaining native Owners are gathered before user Drop begins.

This handles a case that a simple "drop every stored descriptor" implementation
cannot: an old known View may retain a D for an already freed allocation,
while a null-boundary View repeats the bytes of a death already held by pending.
Those bytes must not create second Boxes. The multiset partition and one-shot
edge rule establish the destructor's disjoint enumeration.

The local Vec of active raw Owners preserves the other native responsibilities
if one native destructor unwinds. The independent test checks this with current,
active-edge and pending ownership present simultaneously, rather than only
testing a current-root-only Domain. A second destructor panic can abort as
usual. No recoverable allocation failure, asynchronous cancellation or process
termination guarantee is inferred from this code or the model.

## 6. Independent execution checks

The reviewer independently ran the final finite model. It produced:

| Conditional writers | States | Transitions | Final Domain enumerations | Violations |
| --- | ---: | ---: | ---: | ---: |
| Same key | 13,372 | 46,708 | 105 | 0 |
| Different keys | 11,989 | 42,785 | 84 | 0 |
| Total | 25,361 | 89,493 | 189 | 0 |

The model includes distinct successful-CAS and publisher-cleanup transitions,
separate cut-bundle/pending states, private preparation failure, and explicit
destructor/reuse negative controls. Its acquisition grants are prevalidated,
its collection classification observes capabilities together, and its explored
updates are replacements in a two-entry state. It does not exhaust real per-slot
interleavings, changing allocation addresses, Rust unwind machinery or weak
memory. The old admission/narrowing proof supplies the non-simultaneous scan
argument; the numerical count is not a substitute for it.

Four new independent Rust tests passed:

1. Exclusive Domain destruction with current support, an unconsumed death,
   a pending death, and already consumed historical D bytes all present.
2. The same mixed ownership state with a native destructor panic, verifying
   every created identity is still destroyed exactly once.
3. A failed conditional proposal whose first private native destructor panics,
   verifying cleanup of all remaining private births and unchanged publication.
4. A recovered non-Clone native value outliving Domain destruction, retaining
   its original nested allocation and unrestricted owned mutation afterward.

The entire integration suite passed **27/27** under each of
`edge-ownership` and `edge-ownership,release-narrowing`, using Rust 1.100.0 and
Edition 2024. This preserves all 23 existing semantic cases and adds the four
tests above. The three independently owned review-test targets also passed
Clippy with both features and `-D warnings`.

Only four old assertions were adapted: three `indexed_births` expectations
become zero under C4, and one `retained_objects` expectation becomes the pending
death count. All native identity, lookup, address, reclamation and exactly-once
destruction assertions remain unchanged. These tests do not force a real writer
pause immediately after CAS; that boundary is covered by the explicit model
witness and the actual success-branch source inspection, without source hooks.

## 7. Cost and measurement boundary

C4 removes the persistent birth-owner vectors and the collector Owner HashMap
from this construction. It retains private fresh-owner staging, exact D vectors,
pending records, historical support tests, metadata copying, atomic admission
and publication, and temporary owning destruction batches. Successful writers
now release their private Vec storage themselves; this moves some allocation
cleanup onto the writer path and must be timed. Exclusive Domain teardown also
enumerates the native partition into a charged temporary batch.

`Collection::retained_objects` now counts pending deaths only. C3's value also
counts indexed still-live entries and birth Owners in retained Views. Comparing
these fields directly would falsely suggest that unchanged current native
objects disappeared in C4. Native allocation counts, destruction receipts and
actual memory observations must carry that comparison.

The initial C3 fixed-count harness derived index sizes as
`indexed_births - reclaimed_objects` whenever edge support was enabled. C4
enables that parent feature but has zero indexed births, so that unchanged
formula would underflow or wrap once reclamation occurred. This was reported
before measurement and is resolved in the source independently reread in
section 8. This reviewer did not edit the harness or run C4 timing.

The reviewed result refutes the necessity of C3's particular owner index under
its own restrictions. It does not establish that native reclamation has no
cost, that a common root avoids writer contention, or that the composition has
no prior-art analogue. The theory note records the directly overlapping
retirement-responsibility prior art and keeps the originality claim scoped.

## 8. C4 measurement integration resolution

The reviewer independently reread the updated fixed-count harness and runner:

| Artifact | SHA-256 |
| --- | --- |
| `prototype/src/bin/edge.rs` | `fe7a2b723055ae97238c6fd28a20dc7458633ccc99794e79676c6f607e3d1de8` |
| `scripts/run_edge.py` | `e62948371dacdf1ffe5afbfa573e8891303e87cd41afaafc61bc3684bfca9caf` |

All three index-size expressions now require `edge-support` **and the absence
of `edge-ownership`**. C4 emits zero for these absent-index diagnostics and uses
the distinct `partition_release` or `partition_sc` label. Held and final
`retained_objects` assertions use pending-death counts for C4; the same
independent live-native, per-identity destruction, final key/version and full
coverage assertions remain in force for every build. The index underflow and
variant-label integration blockers are therefore resolved in these bindings.

The runner's optional `--partition-binary` adds C4 alongside fresh Trace and
Edge controls, uses a separate default result directory, records the three
feature sets, and requires the emitted algorithm label to match its selected
binary. Its default three rounds rotate each of three builds through every
position once per condition; reversing a condition's cyclic order does not
change that balance. Twelve conditions therefore require 108 processes for a
complete default C4 campaign. The runner retains its condition checksum,
identity/destruction, parameter, lifecycle endpoint and source/binary receipt
checks. Its metadata explicitly distinguishes the incompatible meanings of
`retained_objects`; zero index counters do not claim zero ownership or memory.

Successful-writer Vec-storage disposal and the changed Domain teardown both
remain inside the existing full lifecycle endpoints. This source review does
not certify optimized assembly or measured performance. Those gates and new
hardware samples are still separate from this review; no C4 timing evidence
was produced by the reviewer.
