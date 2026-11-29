# Independent native-path code review

Reviewer: the contract/review agent, not the implementation author. This review
also authored and ran the independent integration tests. It is therefore
independent of the native implementation, but not an external third-party
certification. No main merge, production replacement, universal performance
claim or full Rust weak-memory verification follows from this review.

## Reviewed bytes and verdict

| Artifact | SHA-256 |
|---|---|
| `prototype/src/lib.rs` | `f9bad4eee54bd74f2201d5ea180335f433ed3d5247ac3494f0936623c418be27` |
| `prototype/tests/contracts.rs` | `b009e956a93d6a4501878e2ad77928add4fde9b5c164eead1bf146a13d56bb36` |
| `prototype/Cargo.toml` | `ec1a6b691e779313f478c08e8e92903846dc4c2783f627c88006c69f699f12d1` |
| `prototype/Cargo.lock` | `c4aedc2102a36ede915c6f445d80a7dcdbc475ec01b6e7220e63c4c0d2d578d1` |

**Verdict: no remaining code/contract blocker found for the stated blocking,
fixed-participant, in-memory research prototype and matched exploratory
measurement.** The earlier unnecessary control-side death scan was a concrete
fairness blocker and is fixed in these bytes. The source was inspected in
full after that fix and the admission-observation reuse change. The final
test-before-CAS writer polling change was independently inspected as a narrow
delta, with unchanged successful SC admission. Independent test execution used
the immediately preceding library hash `997a29ed8c2b009edc395d3ce49e2e9e7b8bd22347ac028d2e320622e59ba6b3`;
the implementation author reports the same nine tests passing again after
the polling change. This review does not claim a second independent runtime
execution of that final delta. This verdict covers the library and tests, not the separate
benchmark runner or eventual numerical report.

## 1. Ownership, aliases, and actual object lifetime

The directory owns `Record<K,V>` with a direct Key and an `Owner<V>` raw
non-null pointer. The pointed-to Node contains only V and its immutable
deadline. Directory relocation moves raw owning tokens and Keys; it does not
move or temporarily duplicate an owning Box for a Node with outstanding
shared references. `Owner::node` creates only an immutable reference.

`Owner::into_value` reconstructs a Box only after the relevant `Death::wait`
or when the Node is unshared. `ManuallyDrop` prevents a second Owner destructor.
Moving V out releases the Node envelope once while preserving V's nested
ownership for the caller. `Owner::drop` reconstructs and destroys the Box once.
No raw pointer is reconstructed from an integer slot: reader dereference uses
the original `NonNull` copied during the protected lookup; death uses the
unique retained Owner. Slots supply address comparisons only.

`Node` is aligned to at least eight bytes and contains deadline storage even
for a zero-sized V. Its live allocation address is distinct from EMPTY=0 and
LOOKUP=1. While a Death holds the Owner, the allocation cannot be returned to
the allocator and reused at the same address. Reinserting the same logical Key
creates a new Node; no API republishes a still-retired Node identity.

`Owner` Send/Sync bounds match native transfer/read requirements; shared Shard
access requires both K and V to be Send+Sync. `Store` also inherits the hasher's
auto-trait requirements. Each Client claims one participant index, is not Sync,
and exposes mutation/reads through `&mut self`. This prevents safe concurrent
reuse of a slot through one Client. A second claim of the same index is rejected;
dropping a Client releases its claim after its operation-local permits end.
The finite participant count and possible claim panic are prototype restrictions.

## 2. Directory permission and exact projection

The initial Acquire gate poll is an optimization, not the acceptance event.
The actual reader admission is SC LOOKUP announcement followed by an SC gate
confirmation. Writer close is a successful SC CAS, followed by SC slot loads.
Projection and final clear are Release stores to that same slot. A read's full
key/hash lookup and TTL check finish before projection. Only the selected
immutable Node is dereferenced afterward; no table Key, bucket or route is
used after directory permission is relinquished.

Consequently an unrelated same-shard directory mutation can overlap a projected
callback without changing the bytes it borrows. A callback panic runs the
ReadPermit destructor and clears its slot. Missing/expired reads may release
lookup permission before their `None` callback because no native reference is
being granted.

The independent theory review in `theory/PROJECTED_PERMISSIONS.md` supplies
the mixed-order argument. This code review checked that its critical premises
are represented in the source: the announcement/confirmation/close/scanner SC
events are present; the scanner does not dereference announcements; Release
projection follows all directory accesses; Release clear follows final native
use; no slot-to-slot permission transfer or helper installation exists.
An SC-only interleaving model is not reported here as a proof of those weaker
Release operations.

The final writer loop first polls a known-closed gate with Relaxed loads and
attempts CAS only after observing open. The poll grants no permission and
does not read the protected directory. A stale closed observation can delay
progress; a stale open observation can only lead to a failed CAS. Only a
successful `compare_exchange(false, true, SeqCst, Relaxed)` exits acquisition,
and every required SC slot scan still follows it. The close event used in the
proof is therefore unchanged. This conventional test-and-test-and-set change
avoids deliberately issuing a failed read-modify-write on every closed-gate
spin, an unnecessary cost in a contended control/candidate comparison. It
does not establish fairness or nonblocking progress.

## 3. Admission observations reused for the no-projection case

`WritePermit::may_projected` begins false. For every slot the writer records
the actual SC observation that ended its LOOKUP wait and ORs whether that value
was nonempty. No speculative additional snapshot or global counter is used.
The flag remains attached to the same continuously closed shard gate through
the mutation and construction of its death bundles.

If it stays false, each prior directory user has ended without a surviving
native permission at the scan boundary. New readers cannot successfully access
the old directory through that closed gate. Delayed announcements either reject
or acquire after reopening and re-run lookup on the successor table. Thus an
old Node removed under this admission cannot gain a new exact grant later, and
its Death can carry an empty slot slice. The flag need not represent one
simultaneous all-empty snapshot.

If the flag becomes true, the source preserves the exact per-Node scan. This
can be conservative when the observed projection was unrelated or already
departed; it never infers absence from a nonzero observation. `Scoped` never
projects, so a successful drained admission has no such exact survivors.

## 4. Current owner to operation-local death

Point replacement/removal moves the old Owner from the directory into one
Death while still holding the directory writer permit. It then releases the
permit before dropping a retired Key or waiting for/destroying/returning V.
No collector enqueue, Owner registry, historical root or global membership scan
appears on this path. New operations may proceed on current Nodes while an
older operation waits on its exact prior Node.

`Death::wait` waits only on equal addresses. The first directory drain and later
death scan are in the same operation; there is no handoff to an independent
collector that would lose the ordering premise. An old native permission cannot
newly appear after its slot has been cleared for death. The still-owning Node
prevents allocator-address reuse during this scan. Once the grant ends, the
Acquire part of the observing SC load orders final native use before freeing.

Owned return and native Drop are included before the operation returns. A paused
exact reader can therefore delay the associated replacing/removing call, which
is required for safe unrestricted owning return of non-Clone V. It does not
force unrelated native objects into an old Root history. A paused LOOKUP can
still block the shard writer; no nonblocking/fairness guarantee is claimed.

## 5. Transactions, callback semantics, TTL and unwind

Transactions reject exact duplicate keys before invoking user code. Distinct
shard gates are acquired in sorted order, including read-only dependencies.
After all are acquired and drained, one `Instant::now` controls all initial
expiry observations, and the callback executes once. All native births are
staged before logical changes. Every install finishes before any gate is
released; retirement and Drop occur after all releases. Reverse input key order
does not change acquisition order. Empty transactions are valid.

The all-Keep path returns immediately after the callback. It does not allocate
the retirement vectors or perform a redundant table reserve. Table growth on
actual insertion remains ordinary HashTable work. This matches Baseline's
assumption that ordinary allocation failure aborts and user Hash/Eq/destructors
do not panic; it is not a claim of rollback for arbitrary failures during
partially applied insertion. Callback panic occurs before publication and
does release all gates while dropping any private callback-created values.

Single-key reads and updates observe expiry after acquiring their applicable
protection; reads check before projection, so old native lifetime does not cause
a false late absence after renewal/replacement. The sweep reads actual current
deadlines under a writer permit, moves expired Owners into Deaths, and releases
that permit before destroying them. Renewal cannot race physical deletion of a
new incarnation. Its pre-traversal sweep timestamp can delay physical cleanup
but does not weaken live-read expiry.

The semantic comparison is store-level linearizability and native lifetime.
Projected reads may allow a writer to finish logical publication while their
callback continues with old immutable V. Baseline's
[fixed semantics](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/semantics.md)
exclude callback side effects, external aliases and interior mutations from
the staged-change guarantee; they do not provide a separate cross-thread
scheduling API. The source does not replay callbacks or add optimistic conflict
failure to ordinary updates. `Scoped` and `Locked` retain wider callback
exclusion and remain separately measured controls.

## 6. Strong-control corrections verified

| Review item | Verified source behavior |
|---|---|
| Locked control must not pay projection retirement | Its WritePermit sets `may_projected=false`; `death_slots()` returns empty |
| Scoped control must not scan exact grants that cannot exist | It retains LOOKUP to callback end; drain only exits on empty, hence no death slots |
| Projected all-empty admission should reuse paid observations | Its flag derives from the required drain loop; deaths use empty slots when false |
| Locked control should not allocate unused per-shard slots | Constructor allocates zero shard slots for Mode::Locked |
| Actual permission footprint must match allocations | `permission_bytes()` sums actual slot lengths plus the common client-claim table |
| Read-only transaction should not allocate retirement structures | All-Keep returns before staging/retirement allocation |
| Gate contention should not intentionally repeat a known-failing CAS | Projected/Scoped first poll closed with Relaxed loads; successful ownership remains SC CAS |
| Slow Drop must not retain directory exclusion | Point and transaction permits are dropped before retirement; native tests exercise this |

The Locked mode still uses the common participant-facing wrapper and keeps
its client claim table for this experiment. That claim is outside the ordinary
operation hot loop when a client is reused. The actual Baseline remains the
separate stronger end-to-end control with its direct inline record layout;
the same-layout control isolates protocol/layout choices without claiming
to be an independent tuned production lock implementation.

## 7. Independent tests actually executed

Exact Rust 1.100.0 toolchain, Edition 2024, offline dependency resolution:

```sh
cargo test --manifest-path research/local-frontier/prototype/Cargo.toml \
  --test contracts --offline -- --test-threads=1
```

The independent execution passed **9 tests**, zero failures, zero ignored,
on library `997a29ed8c2b009edc395d3ce49e2e9e7b8bd22347ac028d2e320622e59ba6b3`.
The final polling-only delta is covered by the source review above and the
implementation author's reported nine-test rerun.
These are nine distinct cases, not a multiplication by their mode loops:

1. Arbitrary String keys, complete hash collisions, repeated deletion/reinsert,
   real HashTable growth, non-Clone buffers and per-object exact final Drop.
2. Once-called callbacks, callback panic with no staged publication, duplicate
   rejection before callback, reversed-key transactions, and empty transactions.
3. A paused projected callback while an unrelated same-shard update completes.
4. New same-key state becomes observable while old owning return waits for a
   paused callback. During 4,096 complete updates to another key in the same
   shard, the native ledger remains exactly two current values plus one old
   death, independent of history length. Releasing the reader and destroying
   the returned value leaves exactly two; final Store Drop leaves zero.
5. Four conflicting writers plus an observing transaction preserve a cross-shard
   pair and exactly 2,000 callback invocations/successful updates per mode.
6. Exclusive expired absence in read, update, removal and transaction.
7. Renewal defeats stale expiry evidence; sweeps consume only current expired
   native owners and preserve exact final destruction.
8. Private native births are destroyed on callback unwind while current values
   remain unchanged.
9. Slow native Drop leaves the directory available to another operation.

Pause tests use channels for ordering. Their multi-second timeouts are deadlock
guards, not asserted latency thresholds. No performance number is inferred from
these test durations. The suite does not enumerate all weak-memory histories,
prove allocator provenance under every Rust model, or replace device-level
durability tests.

## 8. Scope carried into the final result

The implementation supports native scoped point operations, declared-key
transactions, TTL and explicit sweep in a dynamic per-shard hash directory.
It intentionally does not implement the old complete snapshot/expected-View
API, helpable installers, descriptor reclamation, dynamic participant
registration, a prepared-read API, synchronous durable storage or native
cross-shard migration. Those omissions must remain visible in any completeness
claim. Retention is attached to in-flight operation deaths, not absent: a large
transaction/sweep or unbounded payload can retain substantial bytes while
waiting.

The user's latest priority is minimum correct full-path cost, with originality
optional. This review supports retaining whichever simple mode actually wins
the measured contract. It does not justify adding descriptor/helping machinery
to claim theoretical unification or relabelling established distributed read
indicators as a worldwide invention. Numerical conclusions require the
separate frozen-run and arithmetic audit.
