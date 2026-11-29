# Baseline contract, optional history, and cross-track compatibility

Round-six independent contract review for Issue #33. This note was written by
the contract reviewer, separately from the prototype author. It is a source
review and scoped derivation, not a new benchmark, weak-memory proof, or claim
that the next prototype already implements every operation below.

## 1. Frozen sources actually inspected

| Source | Fixed commit | Inspected material |
|---|---|---|
| Production Baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` | `src/store.rs`, `src/durable.rs`, `src/commit.rs`, `docs/semantics.md`, `README.md`, relevant state/linearizability tests |
| P, completed round five | `94f52885509d9a7ae08798ee3c8f7d790ca2bac7` | Native prototype API; `theory/COMPATIBILITY.md`; disjoint-commit frontier and review |
| Q, completed round five | `b2d44bb17dd83dab6396c24504306b1cb71eec11` | `theory/PROJECTION_CLOSURE.md`, `publication/COMPATIBILITY.md`, recovery scope |
| F, completed integration | `1913b57fa0e561acf9b83e95c1f75e26e9434886` | Recovery; `theory/OBSERVATION_GATES.md`; `theory/RELOCATION_GATES.md`; Issue #37 fixed-checkpoint declaration |

Baseline source and contract files are byte-identical between production and
the P parent checkout. F's latest checkpoint was checked against the remote
Issue #37 body; Q's checkpoint is the fixed Issue #34 input. No live research
branch was modified or accepted as a silently moving dependency.

## 2. The required API is materially smaller than C4's retained-View API

The authoritative production contract is
[the fixed semantic document](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/semantics.md),
implemented by
[the fixed Store](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/store.rs).

| Property | Production Baseline | C4 research API | Consequence for the new ordinary path |
|---|---|---|---|
| Native payload | Arbitrary native `V`; no `Clone`, codec, or `Unpin` requirement in memory mode | Native non-Clone entries behind stable retained pointers | Keep non-Clone ownership; permanent outer-address stability is optional |
| Read permission | Borrow only inside one `FnOnce` callback; returned result cannot borrow `V` | `SnapshotGuard` and projected `ValueGuard` can survive across operations | No ordinary retained-version handle or full-map history is required |
| Atomicity | Each single-key operation is linearizable | Conditional root publication is linearizable | Retain complete single-key semantics, including absence |
| Update result | Callback executes once; update succeeds without a conflict-result variant | Snapshot-relative commit may return `Conflict` | An optimistic conflict API is a separate experiment, not a Baseline replacement |
| Multi-key operation | Declare complete distinct key array; once-called callback; all staged changes publish together | Complete expected-View identity is a commit precondition | Protect/validate the declared dependencies, not unrelated keys |
| Owning return | `insert`/`insert_until` return previous live `V`; `remove` returns owned live `V` | `remove_owned` produces a ticket; extraction can be delayed until protections drain | A ticket is not an equivalent timed endpoint; wait through owned extraction or label a different contract |
| Full snapshot | No ordinary full-map snapshot API | One retained Root permits complete stable iteration | Do not charge ordinary operations for an unused snapshot capability |
| Whole-version compare | No expected-View token and no same-base failure rule | Any successful publication, even an application-level no-op, invalidates the old expected View | The C4 same-base-exclusion theorem is not a Baseline global-coordination lower bound |
| Prepared query | Stores hash, query reference, and shard reference; no version/borrow retention | Participant slots are lifetime capabilities | Preparation must not be substituted for ordinary lookup in timings |
| Resident count | Documented cross-shard observation, explicitly not an atomic global snapshot | Snapshot `len` observes one retained View | No exact global length certificate is needed on the hot mutation path |
| Native layout | Records may move during growth between callbacks | Old Views retain stable native entries | Scoped exclusivity permits movement once all affected borrows end |

Removing C4's optional long-lived API from a **separately named prototype** does
not weaken Baseline. The frozen C4 source remains the implementation of its
stronger/different historical contract. Conversely, claiming that a new local
conditional commit implements C4's whole-View comparison would be incorrect.
There is no requirement to carry the historical C4 interface through every new
experimental ordinary-operation design merely because that interface was used
to explore reclamation in the previous round.

### Once-only callbacks are a real constraint

Suppose two operations both run their increment callback on `x=0`, both stage
`x=1`, and both report unconditional update success. No sequential order of two
increments explains the result. Replaying either arbitrary `FnOnce` callback
is not permitted: it may consume an owned object or produce external effects.
Returning a new `Conflict` error is also not the Baseline interface.

Thus an implementation must coordinate conflicting dependencies **before the
once-only callback makes its observation**, or supply an equivalent protocol
that does not invalidate/replay that observation. Sorted footprint admission
is one correct known construction. This argument does not mandate a global
lock, a particular atomic primitive, or serialization of disjoint footprints.

The implementation currently holds shard guards during callbacks; its docs
warn that blocking callbacks retain their protection and cannot re-enter the
store. This does not make the exact lock holding schedule an application-visible
ordering primitive. The promised borrow remains valid through its callback;
the contract explicitly excludes external aliases, interior mutations and
callback side effects from rollback/isolation. A writer overlapping an ordinary
read invocation may complete while the read retains the old immutable value:
the read can linearize before that writer. This preserves read results and
native lifetime without preserving the Baseline implementation's incidental
blocking. In particular, a callback's external logging or channel operation
does not strengthen the state API into a guaranteed whole-callback mutex.

### Owned return exposes the lifetime boundary

Let a paused callback retain `&V` for an old value. Returning unrestricted owned
`V` for that same allocation permits the recipient to move, mutate, or destroy
it. A safe implementation must end the borrow before transfer, preserve a
separate owned copy when the type supports it, or change the API. The first is
allowed by Baseline; the second cannot be assumed for arbitrary non-Clone `V`;
the third must be labelled. Expiry of a deadline does not end a granted Rust
borrow. A background collector is therefore not automatically an ordinary-path
requirement: exclusion plus a completed borrow frontier can already prove
immediate unique ownership.

## 3. Atomicity, expiry, failure, and durable obligations

### Declared-footprint transactions

`Store::transact` hashes every declared key, rejects exact duplicates before
the callback, locks distinct affected shards in sorted order, observes entries
at one time after all locks have been acquired, calls the callback once, and
applies staged changes before releasing any of the guards. It then destroys
retired values and records outside those guards. Empty key arrays and all-Keep
transactions are valid; all-Keep returns without publication.

The new protocol need not reproduce the specific locks. It must preserve the
following distinctions:

- A read dependency remains a dependency even when its final change is Keep.
- An absent key is a read observation requiring protection against insertion.
- Disjoint write sets alone do not prevent write skew; the complete declared
  read/write footprint determines conflicts.
- A transaction's pair of results cannot be validated by re-reading unchanged
  raw descriptor addresses when the descriptors' interpretation can change.
- Retaining native memory is different from validating a consistent aggregate
  observation. Both are needed if aggregate snapshots are exposed.

### TTL and native death are separate predicates

Production deadlines are exclusive: `now >= deadline` means absent. Single-key
operations test after acquiring relevant protection. Transactions use one time
after acquiring the complete footprint. Non-expiring reads avoid a clock read.
An old timestamp acquired before waiting for ownership cannot authorize a later
renewal or a false live result. Sweep and renewal serialize; a stale sweep
cannot destroy the new incarnation. Cleanup remains explicit and logical
absence does not depend on it running.

`Store::sweep` is a budget of shard positions, not an operation-time bound. It
maintains a conservative next-expiry hint and scans due shard contents under
exclusive access. Its scan instant is captured before shard traversal; that
can defer cleanup of newly due entries, while ordinary reads still enforce
current logical expiry. A candidate does not need a stronger exact global
earliest-deadline API, but must preserve the contract of its own advertised
sweep and report the actual work performed.

### Panic and Drop

Callback panic applies none of the staged changes. Mutations through interior
mutability, external aliases, and external side effects are outside rollback.
Hash, Eq, and destructors must not panic or re-enter, as explicitly documented.
This is not an invitation to add arbitrary global poisoning or defensive
history retention. The real obligations are dropping private staged owners
exactly once on unwind and releasing all admissions. After publication, every
retired owner must still have one destruction responsibility.

Tests should check that slow Drop occurs after affected locks/admissions are
released, as production already does. A benchmark that reports publication
but defers all native Drop beyond its measured endpoint is incomplete unless
that deferred work is separately included and disclosed.

### Synchronous persistence

[The durable source](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/durable.rs)
keeps affected keys protected while serializing/appending/synchronizing a
complete transaction, and only then publishes. The
[caller-driven Committer](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/commit.rs)
allows callers to share an actual sync; every successful caller waits until
its record is synchronized. A checkpoint is explicitly global, may block all
shards, and is not an ordinary read requirement. I/O failure requires reopening;
the failed operation may already be durable. Encoding failure before append
does not poison the journal.

Local memory publication does not remove this durable decision requirement.
Two synchronized competing intents followed by one volatile CAS winner are
insufficient to recover the winner. A new journal protocol must establish its
own recovery decision; memory benchmarks cannot imply that it has done so.
The first in-memory prototype can honestly defer persistence while retaining
this boundary as an explicit missing capability.

## 4. What a smaller publication frontier can legitimately eliminate

Let an operation's admitted physical support be `F`, covering exact key lookup,
negative-query evidence, native records it may access, and any mutable routing
needed to interpret them. Under a scoped exclusion protocol, suppose:

1. Every current callback obtains permission before accessing ordinary bytes.
2. Writer admission closes new conflicting grants and waits for all earlier
   grants intersecting `F` to end.
3. No delayed grant can validate against that closed admission and then access
   data without re-entering the protocol.
4. Every mutation, relocation, and owned return obeys that same support rule.

Then, at admitted mutation time, the permission incidence of replaced native
objects within `F` is empty. Their exact death set can transfer directly to
the writer's local destruction/return bundle; retaining versions inaccessible
through any API has no semantic purpose. No full-map Root, O(N) copy, or global
epoch is needed **by this conditional argument**. The argument does not supply
a cheap admission mechanism: proving its race freedom, memory ordering, reader
cost, and progress is the actual protocol task.

This reframes C4's native partition rather than discarding it. In C4, retained
Root/Entry grants create a nonempty historical support set. In the ordinary
scoped contract, a completed local admission can make that set empty before
changing owners. Current ownership plus a postcommit local drop/return bundle
is then sufficient. Historical roots and reusable generations should not be
introduced unless a required API creates a real remaining capability.

Using standard per-shard RwLocks to satisfy these premises is established
reader-writer exclusion and strict footprint locking. It is a necessary strong
control, not a new algorithm. The user's latest direction puts performance and
minimum necessary cost first; originality is not an acceptance requirement.
An ordinary known mechanism is the right result when it is the smallest correct
fast path. Any claimed improvement still needs to identify the physical work
removed and compare against the same native layout under competent locks.

## 5. F and Q can share a frontier only when their actual supports match

### F: numerical exclusion never grants native ownership

F's conservative expiry certificate is `L_g <= min(phi_g(deadline))`. Its
incoming-only rule is

`L'_g = min(L_g, min(phi_g(deadline) for actual arrivals into g))`.

It permits skipping a group whose encoded now is strictly below the gate and
avoids repairing departures' minimum contributions. Exact native deadlines
remain authoritative. F explicitly requires coherent gate/content publication
and an independent borrow guard; its law does not end any reader permission.
Destination encoding/anchor conversion and actual incoming deadline reads are
paid. A hidden relocation without destination gate maintenance is a fixed
counterexample, not something a new publication word repairs afterward.

It is compatible to update F's gate and native records within a sound local
frontier. It is not valid to treat expiry, logical deletion, metadata retirement,
and native destruction as the same event. No forced integration is warranted
until the candidate has a complete footprint and a measured need for this gate.

### Q: a query's interpretation includes route and negative evidence

Q's local projected representation can use the same compact lanes to discover
query candidates and legal owner moves, but its endpoint movement theorem is
sequential. All non-atomic owner/tag moves require actual exclusion, or a new
atomic decoder for every concurrently observable prefix. Stable pointee
addresses alone do not prevent tag/owner identity mismatches or false misses.

Q's adaptive validated-cover result requires a single writer installation
order, every complete installation Release, first samples Acquire, all samples
before all validations, complete nonrepeating words, protected addresses, and
a correct decoder at every admitted prefix. It does not automatically compose
with independent writers. Its six 64-bit words of header payload do not become
one atomic 64-byte object merely because they share a line. Count words reused
as stamps still need a real no-ABA/generation argument.

A fixed-shard scoped frontier can permit Q's mutable sequential kernel inside
each admitted region. Concurrent resize or cross-region moves expand the
required footprint and must account for old-route readers. Claiming the old
two-survivor-move bound as the total publication/reclamation cost would omit
that extra work. Likewise, borrowing from F's movable arena across the frontier
would invalidate its current-key contract; a generation number does not keep
an old reused allocation alive.

## 6. Prior art and fair controls

The following primary sources were checked directly during this review:

- [Harris et al., DISC 2002, practical multi-word CAS](https://www.microsoft.com/en-us/research/publication/a-practical-multi-word-compare-and-swap-operation/): nonoverlapping descriptor-mediated updates were already allowed to proceed concurrently. This is not a new property of the proposed frontier.
- [Guerraoui et al., DISC 2020, Efficient Multi-Word Compare and Swap](https://drops.dagstuhl.de/storage/00lipics/lipics-vol179-disc2020/LIPIcs.DISC.2020.4/LIPIcs.DISC.2020.4.pdf): deferred descriptor detachment and reclamation are distinct stages; stale installers and ABA require a protocol, with epoch-based reclamation given as one solution. The distinct-location CAS bound is restricted to lock-free DAP MCAS, not arbitrary native callback stores.
- [Michael, 2004, hazard pointers](https://research.ibm.com/publications/hazard-pointers-safe-memory-reclamation-for-lock-free-objects): reader-announced protection and delayed reclamation are established techniques; removing a per-object Arc does not itself establish originality.
- [Dice and Kogan, ATC 2019, BRAVO](https://www.usenix.org/conference/atc19/presentation/dice), also [the authors' manuscript](https://arxiv.org/pdf/1810.01553): distributing visible reader indications and making writers scan them is established. Reducing centralized reader writes trades space and writer scanning work; it is not a new consequence of using local-frontier terminology.
- [Lev, Luchangco and Olszewski, SPAA 2009, Scalable Reader-Writer Locks](https://people.csail.mit.edu/mareko/spaa09-scalablerwlocks.pdf): C-SNZI explicitly provides reader arrival/departure plus Open/Close. A closed indicator that reaches zero cannot admit new readers before reopening. A close-and-drain gate therefore needs a more specific contribution than that abstract property.
- [MemC3, NSDI 2013](https://www.cs.cmu.edu/~dga/papers/memc3-nsdi2013.pdf): compact filtering, relocation planning and optimistic version validation are relevant layout/publication controls; a relocation-induced false miss is a known concern.
- [Rust atomic memory model](https://doc.rust-lang.org/std/sync/atomic/): plain accesses racing writes are undefined behavior, and incompatible overlapping atomic widths are restricted. The inspected live documentation reports 1.100.1; the executable experiment must still use the separately pinned 1.100.0 compiler. Later validation cannot legitimize an earlier data race.

Mandatory comparison tiers are therefore:

1. Actual production Baseline, with ordinary hash lookup, identical native key
   and value ownership, matched shard count, callback, return and TTL endpoint.
2. Same-layout control using `parking_lot::RwLock` (and a simple Mutex where
   appropriate), so a benefit is not merely changing HashMap/record allocation.
3. C4 only on separately labelled common operations: count full proposal,
   collector, failed preparation and final native destruction. Do not call
   conditional-root throughput a Baseline update comparison.
4. A descriptor/MCAS control only for the conditional operation contract it
   actually implements; history-retaining and callback-exclusive APIs are
   different axes.

Include arbitrary exact keys, forced complete hash collisions, native non-Clone
values with nested allocation and Drop accounting, independent and overlapping
writers, hot keys, pauses before/after grant validation, paused callbacks,
late installers, and complete final drain. Include growth/delete/reinsert if
claiming a dynamic map. A fixed indexed-cell model may settle the admission
question but must not masquerade as a full dictionary benchmark.

Measure the achieved writer and reader rates together; sample per-operation
latency separately and report sample counts and all repeats. Publication-only
rate is not completed owned-return/drop rate. Tail improvements with a smaller
achieved writer load do not establish a better saturated system. The current
shared guest still lacks verified exclusive physical admission and PMU traffic
evidence; Issue #35's gate remains unchanged.

## Review conclusion

The principal source-level finding is that C4's full historical View semantics
are not the ordinary Baseline contract. Removing those extra permissions opens
a valid smaller research object: local borrow/admission closure coupled to
immediate unique owner transfer. This can remove Root rebuilding and retained
history by construction without pretending that every form of nonblocking
retained snapshot has been solved. The open scientific question is a physically
cheaper, proved admission/frontier mechanism, followed by a full native matched
comparison. This mechanism may use established techniques: there is no reason
to add a novel layer when a smaller known construction wins. Ordinary sharding,
ordered locks, MCAS, hazard pointers and expiry minima remain attributed prior
art. Descriptor unification is not an objective independent of paid path cost.

## Addendum: review of the proposed lookup-to-entry projection

This addendum reviews the root author's proposed protocol before seeing its
Rust implementation. It does not constitute code acceptance or a completed
memory-order proof. The proposal uses fixed shards and fixed participant
slots; a reader first announces directory-lookup permission, then narrows the
same slot to one exact immutable native Node. A writer closes affected shard
gates, drains directory-lookup permission, stages/applies its once-only update,
opens all gates, and waits only for native Nodes in its exact death bundle
before synchronously returning/destroying them. It publishes no shared
transaction descriptor and delegates no installation to helpers.

### Contract assessment

This construction can implement Baseline's ordinary outcomes without a global
Root or persistent metadata history. An already projected reader of unrelated
Node `a` does not require blocking replacement of `b`, even if both share a
directory shard. The same read of `a` postpones returning/destroying that exact
incarnation when `a` itself is removed. Reopening directories before waiting
for this native death avoids holding directory admission during a long
callback or slow Drop. These costs remain in operation completion latency.

Required implementation conditions are:

1. **One atomic permission transition.** Directory permission must change to
   exact Node permission without a gap. Clearing directory permission and
   subsequently publishing the Node pointer permits a writer to reclaim in
   between. A single appropriately ordered tagged slot is one possible repair.
2. **No directory access after projection.** Finish hash-table, Key, route and
   negative evidence use before narrowing. Thereafter access only immutable
   bytes covered by the exact Node grant. A directory Key, bucket pointer or
   lazily resumed iterator is not protected merely by a value Node address.
3. **No mutation of granted native bytes.** Replace a Node rather than mutating
   its granted value/deadline in place. Moving the owning handle is allowed;
   moving its pointee while a callback borrows it is not. Direct directory keys
   may move only after directory permissions drain.
4. **No late old-Node acquisition.** After close/drain and physical removal,
   no outstanding capability may turn into a grant of that old Node. A delayed
   lookup must validate admission before first table access, or retry from the
   new table after reopening. A stale pointer obtained before admission cannot
   simply be reused. No transfer of grants between slots is allowed unless the
   scanner proof explicitly covers it.
5. **Exact once-only writer responsibility.** A removed Node moves from the
   current table to exactly one operation-local owning death bundle. On every
   unwind/return path, that owner must wait for its exact grants before freeing
   or unboxing. Another writer may replace a later incarnation while the first
   waits; the two owners and pointer identities remain distinct.
6. **Full transaction staging.** Acquire/close the complete sorted footprint
   before its single callback and shared TTL instant. Stage user work before
   applying any change; complete all writes before opening any involved gate.
   Read-only declared keys still participate in isolation.
7. **Explicit capacity and waiting contract.** Fixed participant slots are a
   current prototype limit, not a Baseline restriction. Per-shard slot padding,
   registration, scan cost, gates, waits and native allocations are charged.
   A paused lookup can block its directory writer; a paused exact borrow can
   block the returning/dropping operation. Neither path is lock-free merely
   because no Mutex type appears in its Rust source.

The first scanner/reader admission handshake must reject the standard store
buffering execution: reader announces but sees gate open while writer closes
but sees the old empty slot. Acquire/Release on unrelated locations alone is
not proof that this execution is impossible. A conservative SC construction
is a reasonable first implementation; a reduced-order variant needs its own
relation argument and counterexample controls.

Plain open/closed reuse does not automatically need a numeric generation:
if no table pointer is obtained until after successful validation, a reader
that validates after a complete close/change/reopen cycle can use the new
table. That is specific to this acquisition grammar, not permission to reuse
captured expected pointers or descriptor phases across the cycle.

### Descriptor obligations are removed by scope, not solved for helping

The ordinary proposal does not expose partially installed descriptors to
readers; a paused exclusive installer still owns the gates, and nobody else
can declare its shared descriptor retired. Thus the inherited changing-status
and late-helper witnesses have no corresponding transition in this grammar.
Cross-shard atomicity comes from complete footprint exclusion. This is a
legitimate smaller construction, but does not establish a lock-free helped
MCAS protocol or safe descriptor recycling. A separate helped protocol still
needs the inherited interpretation-closure and delayed-installer proofs.

### Originality assessment

The components overlap distributed read indicators, hazard protection and
strict footprint locking. Under the user's performance-first correction,
global originality is not required. At this stage the defensible result is a
precisely delimited composition question: whether narrowing directory rights
to exact native rights lets one local admission prove both safe in-place
directory evolution and unique operation-local death responsibility, while
avoiding unnecessary historical versions. This exact path should be tested
against a same-layout nonprojecting admission mode and competent RwLock
control. Its name and removal of the previous overgeneral Root interface do
not establish worldwide novelty or performance superiority. If the smaller
nonprojecting or ordinary lock path wins a workload, retain that result rather
than adding protocol machinery solely to keep a theory-unification story.
