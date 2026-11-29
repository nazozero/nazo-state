# Round-seven independent contract review

Reviewer: contract agent, separate from the implementation and benchmark author.
This is a source review of the restored round-six tree, not a new timing result,
formal weak-memory proof, or production merge approval. The reviewed starting
commit is `2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`.

## Sources and unchanged obligations

Read in full: `src/store.rs`, `docs/semantics.md`,
`research/local-frontier/inline-prototype/src/lib.rs`, its ten contract tests,
the prior `INLINE_REVIEW.md`, `CONTRACT_AND_COMPATIBILITY.md`, and
`theory/COST_BOUNDARIES.md`. Also inspected the production state tests,
history-based linearizability checker and durable call sites. These are local
source observations. No benchmark was run by this reviewer.

Production Baseline is still the source of the ordinary required contract:
[fixed semantics](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/semantics.md),
[fixed Store](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/store.rs).
The prior Inline prototype is an experiment with fixed participants, not a
complete Store replacement.

| Required property | Obligation for any new lock/guard implementation |
|---|---|
| Native non-Clone values | No implicit cloning, encoding, per-value Arc or stable outer address requirement |
| Scoped borrowed read | Retain permission until the callback's last value access, including unwind; no borrowed V escapes in R |
| One-shot update | Execute arbitrary `FnOnce` exactly once against a protected current observation; do not replay callback or add a conflict outcome |
| Owned replacement/removal | Return unrestricted old V only after usable borrows of that identity end; include that wait in the completed endpoint |
| Multi-key atomicity | Acquire complete declared footprint, including absent/Keep keys; publish every change before releasing any footprint guard |
| Native destruction | Exactly one destruction responsibility; release every affected guard before destroying published-operation retired values/records |
| Expiry | Point check after admission; one transaction timestamp after full admission; expired identity is absent even before sweep |
| Callback panic | No staged changes publish; RAII releases partially or fully acquired guards |
| Hash/Eq/Drop | Existing no-panic/no-reentrancy collection contract remains; arbitrary callback side effects/interior mutations are outside rollback |
| Durability | If adopted into `transact`, preserve `before_publish` under all required guards and publish only after its success |

## Direct costs that can be removed without a new protocol

### Transaction guard storage

Baseline and Inline both allocate a `Vec` of guard/id pairs with capacity N
before their transaction callback, including all-Keep transactions. The key
array already gives a compile-time maximum of N guards; the number of distinct
shards is at most N. A safe fixed array of optional guards can remove this heap
allocation while retaining the identical sorted shard order and admission
mechanism. This touches no point-read/point-write path.

Safety conditions for this small change:

1. Initialize every slot as `None`, then store one guard per distinct ordered
   shard. Do not reacquire a repeated shard; N=0 must remain valid.
2. Derive original-key positions only from initialized guards/ids. Complete
   hash collisions and multiple distinct keys in one shard remain supported.
3. Let RAII release all acquired guards on every unwind/early return. Avoid
   `MaybeUninit`, raw ownership, manual `set_len`, or `mem::forget`: none is
   required to remove this allocation.
4. For a successful changed transaction, explicitly release **all** guards
   before dropping retired values/records. Array drop order need not reproduce
   the Vec's exact unlock order: all changes already precede the first unlock.
5. Do not interpret stack placement as permission to change transaction reads
   to individually locked point reads. A Keep-only pair still requires one
   atomic protected observation.

This is an allocation-removal hypothesis, not a measured throughput win.
The existing retired-V and retired-Record vectors are separate costs. Moving
both to `[Option<_>; N]` scales stack usage with N times native payload size;
the guard-only change does not incur that payload-size hazard. A separate
single retirement enum/vector can be investigated only if its changed layout
has a concrete measured benefit; it is not needed for the guard result.

### Rejected conditional-insert payload destruction

Both restored implementations currently write `insert_if_absent` using a
closure that owns the candidate V. On the occupied-key branch that closure
returns `Change::Keep`; the unused captured V is destroyed before the closure
returns, while the shard guard remains held. Thus previous reports' correct
statement about retired old-value Drop outside locks does **not** cover every
possible native Drop in every API.

A minimal safe remedy is to keep the candidate in an outer `Option<V>` and
borrow that option in the update closure. Take it only on the absent branch.
On rejection, the outer candidate is destroyed after `update` returns and its
guard has been released. This adds no allocation, clone, reference count,
retirement queue or mode. Code generation and stack/move cost still require
inspection before claiming an ordinary-operation performance improvement.

Callback-created locals dropped during a callback panic are different: stack
unwinding drops them while unwinding through the callback before reaching its
outer guard. No generic storage rewrite can promise that every arbitrary
user-created destructor runs outside the callback's protection. Keep the claim
limited to the engine-owned retired/rejected objects actually moved out.

## Lock replacement and transaction fairness boundary

A mature per-shard Mutex is a legitimate control under this semantic contract:
simultaneous reads are a performance opportunity, not an API obligation.
RwLock permits simultaneous readers but makes reader admission state shared.
The Inline distributed permission matrix changes that tradeoff; it does not
remove synchronization or all shared writes.

An explicit fair-unlock variant can change admission scheduling without
changing values or callbacks. If implemented, fair handoff must consume each
owned guard exactly once and only after all transaction publications. It must
also cover all-Keep and callback-unwind paths if the advertised policy claims
to cover every transaction. Unwind may use ordinary unlock if the experiment
explicitly limits fairness to completed calls; neither case establishes a
bounded scheduler delay or prevents an application callback from blocking.

Keeping a lower-numbered shard while waiting for a higher one can convoy
unrelated accesses to the lower shard. Sorted order prevents cyclic acquisition
deadlock among conforming transactions; it does not guarantee FIFO fairness,
bounded wait, or minimal convoying. Try-all/retry acquisition would add another
protocol and must preserve one-shot callbacks by retrying admission only,
before the callback. Such a change is not required to evaluate guard storage.

No per-object Arc/reference-counting cost exists on the Baseline's ordinary
read path. A proposed removal must identify actual code rather than import
costs from the retired Node/Projected/Root prototypes.

## Paused readers and reclamation

Baseline RwLock and Inline both retain the whole shard permission throughout
a read callback. A paused reader therefore blocks an overwrite/remove and
also unrelated-key writes whose hash maps to the same shard. Other shards can
progress. Inline does not inherit the earlier Projected prototype's stronger
same-shard unrelated-key progress.

For the same native identity, waiting for a usable non-Clone borrow to end is
necessary before returning unique owned V. Changing the endpoint to a ticket,
queued retired value, or still-shared handle would change the contract. For an
unrelated identity in the same shard, the waiting is representation/protection
granularity rather than a universal lifetime lower bound. Exploiting that
distinction requires paid lookup/relocation protection and must not silently
introduce stable-value allocation or per-key metadata into every ordinary call.

After a fully drained exclusive shard admission, inline removal already owns
the exact old Record/V. A background epoch or reference-counting reclamation
system is unnecessary for this scoped contract. TTL becoming due does not
itself revoke an existing Rust borrow.

## Minimal new correctness experiments

The ten round-six tests are inherited evidence, not missing work to replay
wholesale. Choose new tests tied to the exact proposed change:

1. **Guard-array transaction contract.** Distinct keys in one shard, keys in
   reversed multi-shard order, N=0, duplicate rejection before callback, and a
   callback that constructs a non-Clone staged value then panics. Check old
   state, exactly one staged Drop, and immediate reacquisition of every shard.
   Add a production history-checker run for the changed implementation if it
   changes admission/guard handling, with fractured-pair negative control.
2. **All-guards-before-retirement.** Replace/delete a two-shard set whose old
   native Drop pauses on a channel. After receiving an explicit Drop-entered
   signal, complete operations on both affected shards before releasing Drop.
   Check exact destruction totals after final Store destruction. This is a
   positive release witness, not a negative sleep-based scheduling inference.
3. **Rejected candidate Drop.** Existing key, candidate with a channel-paused
   Drop, a concurrent same-shard operation. After the Drop-entered signal,
   require same-shard completion before releasing the destructor. The old
   source is expected to block until release; the minimal fix should complete.
   Ensure cleanup releases the destructor even if the assertion fails.
4. **Borrow/owned endpoint and footprint.** Pause a callback holding a native
   Vec/String value. Same-value owning removal must not complete until release;
   a separate-shard operation must complete before release. Do not treat a
   short timeout alone as proof that a competing writer actually ran.

For a new fairness policy, semantic tests establish safety, not fairness or
tail bounds. Report real per-role completed work and latency sample counts in
the author's separate measurements. A higher aggregate rate caused by reader
starvation is not an equivalent mixed-workload improvement.

## Initial verdict and next review

The restored Baseline/Inline ordinary contracts are consistent with the
sixth-round review. Two precise new hypotheses need no new lifetime machinery:
guard scratch storage and rejected-candidate Drop placement. No changed source
has been reviewed or dynamically validated at this initial checkpoint. Append
the final implementation identity and delta verdict after the author provides
its source; do not reuse this initial review as approval of unseen changes.

## Completed delta review and independent admission

The author subsequently supplied `candidate-store.rs`, the derivation script,
and the separately compiled Stack, Fair, Mutex and Parked control modules.
The exact reviewed files and executed checks are bound by
[`CONTRACT_VALIDATION.json`](CONTRACT_VALIDATION.json). In-memory experimental
admission verdict: **no remaining contract or source-safety blocker found in
the stated scope**. This is not a claim of exhaustive Rust weak-memory proof,
benchmark superiority, or approval to merge a production engine.

### Small candidate and fair diagnostic

The candidate is exactly the two deltas identified above. The guard compaction
maintains an ascending unique prefix of the sorted original shard array. At
iteration i its write index is at most i, so it does not overwrite an unread
future shard id. Each original id occurs in that prefix, and its matched
guard is initialized before any lookup. N=0 has an empty prefix, no guards and
an empty callback input. Shared-shard distinct keys acquire one guard.

Only optional guard handles are newly on the stack. Retired native values and
records retain the original Vec representation. The callback, TTL timestamp,
pre-publication hook and publication loop are unchanged. All changes complete
before explicit array destruction, and old owners are then destroyed. Array
destruction has forward element order; Vec's destruction order is not a
language contract. This is not an application-level semantic difference, but
without inspecting the original actual code generation it must not be claimed
that measured scheduling differences isolate only heap allocation removal.

The rejected candidate remains in an outer Option until the update returns;
only accepted insertion takes it. Consequently both owned rejection and its
Drop complete synchronously, while the rejected Drop no longer extends shard
exclusion. No new lifetime protocol, unsafe code, backend mode or public API
is introduced in `candidate-store.rs`.

The Fair diagnostic wraps transaction guards only. Its Drop takes each owned
RwLockWriteGuard once and passes it to `unlock_fair`; early Keep return and
callback unwind use the same wrapper. No point-read or point-write lock policy
changes. A fair handoff is not a fairness or real-time guarantee for the full
multi-shard operation or OS scheduler.

### Mutex and Parked controls

Mutex is the restored Baseline body with its per-shard RwLock/guard and read/
write acquisition names substituted by Mutex/guard/lock. It deliberately keeps
the original transaction Vecs and original conditional-insert Drop behavior.
It is a mature-exclusive-admission control, not the small candidate plus
another feature. Native reference lifetimes remain under its mutex guard.

Parked retains the round-six read protocol and adds an ordinary writer mutex.
A writer owns that mutex, closes the gate with an SC store, drains every reader
slot and then accesses the mutable table. The mutex replaces the old writer
CAS's exclusivity role; SC close/scan retains the reader-exclusion argument.
On WritePermit destruction, the Drop body performs the gate's Release reopen
**before** Rust drops its `_writer` mutex-guard field. Therefore an old writer
cannot reopen the gate after a new writer has already acquired and closed it.
Reversing those actions would permit precisely that dangerous overwrite.
Once reopened, readers may enter while the old writer is finishing mutex
release, but no Table access remains in that destructor.

Parked still spins/yields while draining active readers; only waiting writer
admission uses the mature parking mutex. It is not a complete parking protocol,
does not remove O(P) scans/O(SP) slots, and does not promise reader fairness or
progress during a paused callback. No new unsafe access site was introduced.

### Executed correctness gates

The reviewer authored seven targeted native tests, instantiated for Stack and
Fair: **14 tests pass in debug and release**. They check Vec/String/Box native
content, scoped-borrow to owned-return order, another-shard progress, rejected
candidate Drop, all-footprint release before retired Drop, staged owner unwind,
empty/duplicate/same-shard/N=257 transactions, full-hash collisions, once-only
callbacks, equal cross-shard versions, and final destruction counts. The
two-writer pair case performs exactly 2,000 successful callbacks and verifies
exactly 4,002 native object destructions after final Store Drop.

`parked_contracts.rs` reuses the ten immutable round-six Inline tests with only
the imported Store redirected to Parked. **All ten pass in debug and release**.
They are new correctness admission for a changed synchronization backend, not
newly authored tests or a rerun of any old performance campaign. The inherited
paused-reader negative-timeout limitation remains disclosed in the prior review.

Strict all-target Clippy passes. Four compile-fail doctests pass and now target
their actual Stack/Fair/Mutex/Parked types, rejecting native references that
escape the callback. No benchmark was run by this reviewer.

### Shared native harness inspection

The reviewer also read the new complete-work harness and its README in full,
independently of its author. No semantic/counting/lifecycle admission blocker
was found: pair groups contain distinct shards without overlapping pairs;
pair reads use the same exclusive transaction API; churn has private worker
keys and includes native owned extraction, byte access and Drop; every worker
finishes an exact per-100-operation mix; expected per-key versions come from
trace replay; final validation inspects every key and payload byte/String.

These are finite-batch makespan measurements. Faster workers finish earlier,
so the remaining workers encounter less end-of-run contention. Deterministic
affine key order and period-100 read/write selection are not independent random
traffic. The author was asked to state both limits explicitly. Actual measured
ELF retention and allocation/destruction census remain separate evidence; this
source inspection does not claim to have counted executed allocations or CPU
cache traffic.

The final harness revision adds `op / 100` to the uniform key index. Writing
`op = 100b + r`, a fixed read/write phase r advances its index by the odd
constant 10,472,901 per block. This traverses the power-of-two index space
instead of pinning a phase to one congruence class. The exact per-100-operation
mix and independent expected-version replay remain intact. It is still a
deterministic trace, not independent random traffic. A second final revision
moves key/expected construction outside all engine clocks and adds explicit
full-lifecycle clocks from Backend construction through final validation and
Drop. Static inspection confirms those boundaries; preparation/thread/warmup
and ready memory-observation costs remain included in that full interval.

### Durable conditional-insert extension

`candidate-durable.rs` differs from the restored durable implementation only
by the same outer `Option<V>` treatment in `insert_if_absent`. The accepted
candidate still becomes the original staged Change and passes through the
unchanged serialization, append/sync, publication and journal-health checks.
The returned `io::Result<bool>` is retained across rejection Drop without
altering its value. No journal ordering or acknowledgment rule changes.

The independently authored test in
`../validation-tests/durable_rejected_drop.rs` is copied into the isolated
patched candidate checkout, rather than modifying the production root tree.
It pauses a rejected candidate's destructor in a one-shard DurableStore,
observes that rejection has not appended to WAL, and requires same-shard read
and a subsequent synchronous write to complete before releasing that Drop.
It also exercises accepted conditional insertion, checks exactly one Drop
for each of five original native Vec/String objects, reopens the journal and
checks the exact accepted/current values. Serialization skips only the
test-only destruction counter and pause capability. This is a filesystem
smoke/recovery check, not a device power-loss experiment.

The targeted durable test passed in debug and release with all features, and
its strict Clippy check passed. The receipt verifies that both candidate source
files and the archived test exactly match the isolated tested checkout.

The lock-exclusion improvement is specifically for an **unaccepted occupied-key
candidate**. If an absent-key candidate has already become a staged Change and
encoding/commit subsequently fails, that staged owner's Drop can still occur
inside `mutate`'s guard. This patch does not claim that every possible failed
write or arbitrary callback destructor is moved outside protection.
