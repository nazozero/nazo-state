# Independent review of the minimal inline Scoped path

Reviewer: the contract/review agent, independent of the inline implementation,
its tests, and the benchmark author. This is a source and semantic admission
review for one targeted followup. It is not a production merge approval or a
complete Rust weak-memory/provenance certification.

## 1. Reviewed identity and verdict

| Artifact | SHA-256 |
| --- | --- |
| `inline-prototype/src/lib.rs` | `7f7eaddd1c91aacff4751f0ae60166d63df5efa18f43a63096182404d01d7fbd` |
| `inline-prototype/tests/contracts.rs` | `eeac924e375ddf3d79938301d905fd66d439fb5214ea15329024fcca464e5de8` |
| `inline-prototype/Cargo.toml` | `8a8bbcae4b06a9a06c5efb2a7f5191d80c5d285e5130bcb3ad9e6f15f186c300` |
| `inline-prototype/Cargo.lock` | `77fa719d66733d479af044074f0ce4661a72a33059e2c09e2e7b46ab388e21a5` |
| `inline-harness/src/main.rs` | `7bb02af4fda8035eb7044995a91f3355fe3c9bb5635cae6f12eaf9877eff050e` |
| `inline-harness/run_inline.py` | `2826a1d6198f74554248608cb02872442efbdeca58b6c62b4f56a152d2ec4121` |

**Verdict: no remaining code/ordinary-contract blocker found for the stated
fixed-participant, blocking, in-memory exploratory experiment.** The native
implementation was read in full. The source does not add a new reclamation
protocol: it removes the stable Node and exact-projection branch, retains full
callback reader permission, and uses the ordinary Baseline inline table
representation and mutation rules.

The implementation author reports, against the library hash above, ten native
integration tests plus one compile-fail doctest passing in debug and release,
and strict Clippy/fmt checks passing. This reviewer read the tests and checked
their scope but did not rerun them or claim independent dynamic execution.
The implementation's verification receipt is separate evidence,
`inline-prototype/VERIFICATION.json` SHA-256
`74062ef26d6c4c1415ddc33874daf6ecfb1ccb281613582e1142c831d658e684`.

## 2. Why inline values remain safe to borrow

Each shard has an exclusive writer gate, a mutable inline table inside
`UnsafeCell`, and one padded bool reader slot per admitted participant. The
public Client is not Sync and all its operations require `&mut self`. A second
claim of a participant index is rejected. Dropping the Client releases its
claim only after its operation-local permissions have ended. Acquire claim
and Release relinquishment order successive owners of the same slot.

A reader first polls the gate as a retry optimization, then stores true to its
own slot with SeqCst and confirms the gate is open with a SeqCst load. Only that
successful confirmation permits table access. The `ReadPermit` stays alive
through lookup, expiry observation and the **entire user callback**. Its Release
false store happens after the callback's last use of the borrowed value,
including on unwind. There is no early projection or narrowing to an object
address.

A writer first polls closed with Relaxed loads, then must win a successful
SeqCst compare-exchange from open to closed. It subsequently waits on a SeqCst
load of every reader slot until false. Only after the complete drain does it
return `WritePermit`, whose `DerefMut` can create a mutable Table reference.
The Relaxed polling result grants no table access; stale observations can
delay acquisition or provoke a failed CAS, without weakening admission.

The argument is the existing lookup-drain argument with only two slot states.
An admitted reader whose confirmation precedes writer close has an earlier SC
announcement. The scan cannot miss that still-active announcement; a later
false Release observation synchronizes after the reader's final access. A
reader announcing after its slot was scanned cannot confirm the old open gate
after the closing SC CAS. It rejects, or acquires a later Release reopening
after publication. Different slots need not be empty at one simultaneous cut:
once each prior permission has ended, it cannot be re-admitted into the old
table while that gate remains closed.

Consequently a writer's inline `mem::replace`, HashTable rehash/relocation,
record removal and mutable reference creation occur only after all admitted
borrows of that shard have ended. No value can move or be destroyed while an
old callback may still use its inline `&V`. All raw shared/mutable Table access
is concentrated in the private permit Deref implementations. The remaining
unsafe declaration gives Shard Sync only when both K and V are Send+Sync;
Store and Client retain their hasher/lifetime auto-trait requirements.

`ReadPermit::deref` lends a Table reference only for the permit borrow, and the
public callback signature does not let the native `&V` escape into R. The
compile-fail doctest exercises that boundary. Store destruction is ordinary
safe ownership destruction after its borrowed Clients have ended; there is
no raw-owning Node token or delayed collector to coordinate.

## 3. Ordinary Baseline contracts preserved

| Obligation | Source behavior |
| --- | --- |
| Native values need no Clone/codec/Unpin bound | Record stores V directly; no cloning is introduced |
| Read borrows only for one callback | Permission remains announced throughout callback and releases on unwind |
| An arbitrary update callback executes once | It runs once under an exclusive drained gate; no retry/conflict-return path exists |
| Callback panic publishes no staged changes | Publication starts only after callback returns; RAII reopens all acquired gates |
| Exact distinct transaction keys, including read-only dependencies | Duplicate keys are rejected before callback; union of shard footprints is acquired in sorted order |
| Atomic multi-key publication | One callback and one protected TTL time; all changes finish before any gate reopens |
| Synchronous owned old value on insert/remove | Prior borrows have drained; old V moves directly to the caller, or is dropped before completion if already expired |
| Expired values are absent | Exclusive `< deadline` checks occur after acquiring the applicable permission |
| Conservative expiry sweep | `next_expiry` is read with permission and rechecked under the writer gate; actual current deadlines control removal |
| Destruction after directory release | Explicit permit release precedes retired native/key destruction in point operations, transactions and sweep |
| Non-atomic global length | `resident_len` observes one shard at a time and explicitly promises no cross-shard snapshot |

The transaction callback returns an owned Change array before any publication.
Keep-only transactions return before retirement-vector allocation. Actual
changes use the same retirement vectors and ordinary hash-table growth work
as the Baseline. Keys may move during resize only after all read permissions
for that shard have drained. The prototype retains the Baseline assumptions
that Hash/Eq/destructors do not panic or reenter and allocation failure is not
a transactional rollback guarantee. It does not claim to undo arbitrary
external callback side effects.

The TTL fast path avoids a clock read for non-expiring single-key entries.
Transactions use one timestamp after acquiring every required shard. An old
lower expiry hint may cause extra sweep work but cannot hide an earlier actual
deadline; new deadlines are noted inside the same exclusive publication.
The sweep releases its preliminary read permission before acquiring a writer
permit, so it does not wait on its own slot.

## 4. Costs actually removed and costs retained

For present-key point replacement, the source adds no stable Node allocation,
extra clone, exact-address scan, ownership registry or history record. V is
replaced inline and its old ownership is returned/destroyed synchronously.
Vec/String payload allocations in the workload remain real user-value costs.
Absent-key insertion and growth still pay ordinary HashTable allocation.
Transactions still allocate their footprint/retirement vectors as implemented
by the Baseline; this review does not call the entire API allocation-free.

Reader-slot metadata is provisioned for every shard and fixed participant
when constructing the store. Per-operation readers write their own slot and
observe the gate; writers scan that shard's configured participants. These are
real O(participants) admission costs, not a constant-time claim for an unbounded
participant population. Different shard footprints use independent gates and
slot arrays. Different keys in one shard can still conflict.

The removal of projected permissions deliberately restores the wider scoped
exclusion interval: a paused read callback can block writers to its whole
shard. A different shard can progress. The new implementation must not inherit
the older Projected prototype's stronger same-shard unrelated-key progress
claim. This is the ordinary Baseline contract and a known blocking reader-writer
admission technique, not a new global originality claim. A value can change
address between callbacks, as it already may in the Baseline.

The prototype still omits dynamic participant registration, prepared reads,
durable commits, helpable descriptors and complete snapshots. Fixed participant
claiming makes it a research interface rather than a drop-in public Store
replacement. No fairness, lock-freedom or bounded wait is established.

## 5. Native tests inspected

The ten integration cases cover complete String-key hash collisions and real
growth with per-object destruction counts; deterministic differential churn;
four conflicting native Vec writers with exactly 8,000 callback updates and
8,001 final deaths; opposite-key-order transactions and a paired observer;
read/update/transaction panic and duplicate/empty transactions; expiry,
renewal and conservative sweep; paused scoped borrowing with a distinct-shard
operation; expiry after waiting for admission; native Drop after gate release;
and exclusive participant claim/reuse. The doctest rejects an escaping native
borrow.

These are runtime correctness checks, not timing claims or exhaustive history
enumeration. In particular a short negative timeout in the paused-reader test
does not by itself prove when the attempted writer was scheduled; the source
admission argument supplies that safety obligation. The unrelated-shard and
Drop progress witnesses use coordinated channels. No benchmark speed or
fairness conclusion is inferred from these tests.

## 6. Targeted harness admission

The reviewer independently compared the new harness with Git blob
`e6365ab504eba8e254b7bf10d09a447700c22b2b:research/local-frontier/prototype/src/bin/bench.rs`.
The entire suffix starting at `fn shard` is byte-identical; its SHA-256 is
`b839e493f8fe68a859e9485f36b9e8a7241c0b762ef30bca4114d7b909adefcc`.
This includes key generation, routing, operation patterns, common start epoch,
warmup, sampling, all counters, deadlines, lifecycle accounting and output.
Earlier changes are confined to the new Inline adapter/enum branches and
selection of the three accepted backends. The callback code is identical.

The runner declares six targeted conditions, three backends, three repeats and
two passes: 108 processes. Every backend appears in all three relative order
positions across repetitions within a condition. The conditions retain hot
pure reads, sweeping pure reads, pure disjoint writes, ordinary mixed-disjoint,
hot writes and hot paired transactions. This followup does not silently select
only the favorable read-only case. All variants are remeasured in one newly
frozen executable; old campaign timings cannot serve as its denominator.

The runner reuses the original runner's hardware and summary helpers, so those
helper sources are included in its new frozen manifest. Numerical results
require a separate independent raw-data audit after this followup completes.
The existing R3 campaign and its negative results remain unchanged.

The harness author's final native-work inspection binds binary SHA-256
`d9fdc5d7e46efe30789135849bfeac8056955e60f23af876bda839bcd990dd71`.
It traces the Inline hit/overwrite path to two payload allocations, direct
inline installation and old-payload frees, with no extra stable-Node allocation.
It does not claim that transaction scratch allocation or table growth disappears.
The author/provenance boundary is explicit in `inline-harness/ELF_REVIEW.md`;
this reviewer did not perform an independent machine-code tracing session.
