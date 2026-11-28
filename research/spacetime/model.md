# Independent first-round models and refutations

Date: 2026-11-29. Research role: mathematical modeling and adversarial review.

This note was developed without reading the repository's other research issues,
branches, candidate notes, or the parent researcher's candidate designs. It makes
no assertion about the implementation at any particular `nazo-state` commit.
The external references below are prior art, not inspiration that can be claimed
as a new invention. The constructions and counterexamples below are research
working notes; none currently establishes a novel general-purpose algorithm.

## 1. Define what must be unified

Let a version be

\[
v=(k,i,x,b,e,d,g,\tau),
\]

where `k` is an arbitrary key, `i` is an incarnation identifier, `x` is its
payload, `[b,e)` is its transaction visibility interval, `d` is its exact
expiration deadline (possibly infinity), `g` is an optional invalidation-group
generation, and `tau` identifies its committing transaction. An observation is
`q=(s,t)`: transaction snapshot `s` and a clock observation `t`.

For one explicit policy, expiration is evaluated at the observation's current
clock, while transaction visibility and group membership are evaluated at the
snapshot:

\[
\operatorname{visible}(v;s,t)=
 \operatorname{committed}(\tau)
 \land b\le s<e
 \land t<d
 \land g=\Gamma_{\operatorname{group}(v)}(s).
\]

The group clause disappears when group invalidation is unsupported. If the
system has current-state reads only, `s` is the operation's chosen serialization
position; the equation does not require introducing MVCC into that system.

**This is a policy, not an inevitable definition.** A repeatable historical
snapshot may instead evaluate TTL at its creation time `t_s`. An immediate
revocation policy may compare group generations at current time instead of `s`.
Those semantics differ. Every experiment must select one and use it for all
implementations.

The end `e` is the next committed replacement/deletion position, whether or not
that newer version has expired. Equivalently, select the newest committed
version eligible for the snapshot, including tombstones, and then check TTL.
Searching for the newest *unexpired* version is incorrect: an expired
replacement must not reveal an older value that has a longer deadline.

If TTL changes must be repeatable under snapshots, changing `d` is itself
versioned state. Modifying an old version's deadline in place changes what an
older snapshot sees. This is harmless only if the declared API permits it.

### 1.1 Four distinct predicates

1. **Logical validity:** does the observation return the value?
2. **Acquisition eligibility:** can a future permitted operation still acquire
   this particular incarnation?
3. **Reference safety:** can an already-started operation still dereference it?
4. **Recovery sufficiency:** is there enough persistent state to reconstruct
   every acknowledged durable operation after failure?

Define `O(v)` as the set of observations for which the version is visible. A
necessary logical retirement condition is that `O(v)` has no intersection with
the set of observations still allowed to start. Physical reclamation also
requires that no previously granted reference remains usable. A recoverable
representation must additionally survive until a replacement durable
representation exists. These conditions can share metadata but do not imply
one another.

**Minimal TTL/reclamation counterexample:** a reader obtains `&V` at `t=9`,
before deadline `10`, and is descheduled. A cleaner reaches `t=11`. TTL makes
new acquisitions invalid, but freeing `V` now makes the reader's later
dereference unsafe. No choice of a more precise timer repairs this. A guard,
ownership protocol, lock, or enforced revocation mechanism is still needed.

**Minimal visibility/durability counterexample:** a transaction publishes its
new root in memory and returns success before its commit record is forced to
persistent storage. An observer can see it; a power loss can erase it. A shared
numeric timestamp does not establish the missing persistence event.

**Clock assumption:** the proofs below use a nondecreasing observation clock.
With an ordinary wall clock that may step backward, the rule `t < d` alone is
not irrevocable expiration: absent at `t=101`, a record with `d=100` can appear
again at `t=99`. Across restart, a process-local monotonic clock cannot simply
be reused as a persistent timestamp. A deployment must explicitly define the
restart/clock policy; this is a semantic choice, not a reason to add an
unrequested distributed clock protocol.

## 2. What the strongest unification claims cannot mean

### 2.1 One ordered scalar cannot exactly replace independent predicates

Take two records with `(commit position, deadline)` equal to

\[
a=(0,1),\qquad b=(1,0).
\]

A commit cutoff selecting only `a` requires `a` first. An expiry cutoff
selecting only `b` requires `b` first. Therefore no common total ordering makes
both families of selected sets initial prefixes.

More generally, the componentwise order on a product contains incomparable
points. It cannot embed in a chain while preserving and reflecting order:
for incomparable `a,b`, a chain must still order their images. A linear
extension can preserve one-way implications, but necessarily introduces extra
comparisons. Those extra comparisons can create conservative waiting or force
additional filtering.

This refutes **one exact ordering plus one prefix cutoff for all lifecycle
questions**, not tuple encoding, multidimensional indexes, or all forms of
unification. Packing several coordinates into one machine word still requires
the relevant coordinate tests. Antichains and product-order frontiers are
established techniques; using them is not by itself a new algorithm [R3, R4].

### 2.2 Independence is information, not necessarily duplicated metadata

For fixed distinct keys and fixed distinct deadlines, assigning the deadlines
to the keys permits `n!` permutations. Therefore a representation must somehow
distinguish `log2(n!)` bits of association. This information may already reside
in each record's deadline, in the layout, or in a secondary structure. It is
**not** a proof that an additional `n log n`-bit index is mandatory.

If no order information is maintained, finding the least of `n` arbitrary
deadlines needs to inspect all candidates in the ordinary comparison model.
Conversely, if a data structure supports arbitrary comparison-valued insertion
and repeated extraction of the exact minimum, the familiar sorting reduction
applies to the whole sequence. This does **not** establish a blanket
`Omega(log n)` lower bound for every renewal or threshold cleanup API.
Fixed-width integer deadlines, restricted update directions, and unordered
threshold reporting change the available algorithms and assumptions.

### 2.3 Constant-time bulk invalidation has a restricted meaning

A named cohort can be invalidated by changing a shared generation. An
explicitly supplied list of `m` arbitrary keys still costs `Omega(m)` just to
consume the list in the usual word-RAM model. Arbitrary overlapping subsets
also require a representation of their membership; a single cohort counter
cannot encode every possible subset operation.

Likewise, logical invalidation of `m` records can be constant-time while
physical destruction is not. If generic Rust values have arbitrary observable
`Drop` behavior, running all `m` destructors requires `m` actions. Releasing a
page without visiting records is a different contract, applicable to a
representation whose destruction does not require those individual actions.

### 2.4 Renewal can avoid order repair only by accepting information debt

Extending a deadline never creates a newly early expiration. A conservative
lower bound may therefore remain unchanged. Shortening a deadline can create
a newly early expiration and cannot be ignored by an exact discovery scheme.
This asymmetry is the most promising restricted opportunity in this note.
It removes selected updates, not the need to discover and eventually repair
the resulting obsolete information.

## 3. Candidate models

### M1. Product-order validity regions and observer frontiers

**Construction.** Treat each version as a region of possible observations:
transaction interval times wall/monotonic-time interval, optionally intersected
with a group-generation predicate. Reclamation asks whether any permitted
observer can still intersect that region. Commit, reader completion, and
durability are separate monotone progress coordinates.

**What it unifies.** One semantic language can describe TTL, version
supersession, group invalidation, reader lifetimes, and recovery retention. It
can identify duplicated metadata or impossible state transitions.

**Correctness obligation.** Every coordinate represented as progress must in
fact be monotone under the declared policy. The maintained frontier must
conservatively include every observer that can still acquire or use the
version. Omitted observers produce premature reclamation; extra observers
produce retention.

**Counterexample to a cheap universal frontier.** A product order can contain
an antichain of width `n`; no member dominates another. Representing its exact
minimal elements explicitly can require `n` entries. Replacing this by one
minimum per coordinate overapproximates the possible observers and may retain
objects no real observer needs. A stalled observer can hold the relevant
frontier back indefinitely.

**Verdict.** Keep as a specification and proof framework. There is no evidence
that the semantic unification alone accelerates arbitrary-key access or
eliminates index structures. Bitemporal validity and product-order progress
already exist in the literature [R1, R3, R4]; novelty must be in a specific new
algorithm or proved improvement, not in renaming them.

### M2. One tree ordered by key and expiration

**Construction.** Store each record once in a Cartesian tree: binary-search
ordering by key and min-heap ordering by deadline. Key lookup follows the
search order; expiration starts at the minimum root. The deadline is both a
validity field and a structural priority.

**Attractive property.** It appears to merge key lookup and expiration without
a second node per record. Same-priority ties can use a randomized secondary
priority.

**Refutation of general performance.** Choose keys in increasing order and
strictly increasing deadlines. The Cartesian tree is a chain, so lookup and
renewal can be `Theta(n)`. Randomizing only the equal-deadline tie breaker does
nothing. Hashing keys helps for oblivious workloads where deadlines are
independent of the hash order; it is not a worst-case guarantee for arbitrary
keys and deadlines. Using deadlines as priorities forfeits the usual treap
argument that priorities are independent random values.

**Repair and originality boundary.** Balanced priority search trees are
established structures for joint key-range and priority queries [R2]. Their
existence demonstrates that unification is possible, but does not turn this
candidate into original work or give expected constant-time hash lookup.

**Verdict.** Reject the unbalanced Cartesian construction as a general
replacement. A priority search tree is a legitimate reference baseline when
range functionality matters; it should be described under its existing name.

### M3. Address-anchored conservative deadline summaries

**Construction.** Keep values at their key-oriented physical locations.
Partition slots into spatial blocks of at most `B` slots. Every record carries
its exact deadline. Each block carries a conservative summary

\[
L_b\le \min_{v\in b} d_v,
\]

with the minimum of an empty block defined as infinity. Optional internal
nodes hold the minimum of their children's summaries. They form a small
summary hierarchy; they do not move payloads into time order.

Sequential operations, or operations under an adequate shared lock, are:

- Insert or shorten: publish the new deadline with all relevant summaries
  reduced to at most that deadline.
- Extend deadline, remove TTL, or delete: leave summaries unchanged.
- Read: locate by key and check the record's exact deadline.
- Clean at time `t`: prune a subtree when its summary is greater than `t`.
  Inspect each selected leaf; remove only records whose exact deadline is at
  most `t`. Recompute the leaf minimum and then the affected parent minima.

**No-false-negative proof.** If a leaf is pruned, every record has
`d_v >= L_b > t`, so no record in it is due. Conversely, any due record has
`L_b <= d_v <= t`, as do all ancestor summaries, and therefore its leaf cannot
be pruned. Exact deadline checks prevent removal of renewed values. The
invariant is preserved by taking minima on insert/shorten; by leaving a lower
bound unchanged when the true minimum rises; and by exact repair at cleanup.

**Why high-frequency renewal may improve.** Extending a deadline performs no
summary update. Many extensions to a block before the next relevant cleanup
can coalesce into one repair. Payload bytes do not move. A block hierarchy
also shares discovery metadata across several records, instead of maintaining
one scheduler node per renewal event.

**Complexity, with explicit parameters.** Let the hierarchy fanout be `f`, its
height `h`, the number of leaves containing truly expired records be `s`, and
the number of stale leaves visited without expiring a record be `z`. A simple
implementation that descends from the root to each selected leaf costs at
most `O(f*h*(s+z+1) + B*(s+z))`, plus the actual key removal cost. With `k`
expired records, `s <= k`. It is incorrect to omit `z` from this bound.
An extend-only renewal touches the record in `O(1)` once located; a shortening
can update up to `h` summaries. Approximate summary storage at full occupancy
is `8/[B*(1-1/f)]` bytes per record for 64-bit summaries, excluding alignment,
capacity slack, and the record's own deadline.

**Adversary.** Fill every block, place one early minimum in each, and renew
those minima just before their old deadlines. Cleanup visits all blocks but
expires nothing. Repeat after each repair. With `R` such renewals the leaf
inspection cost can be `Theta(B*R)`, and a single cleanup can still be
`Theta(n)` with zero actual expirations. This is a real tradeoff, not a sparse
expiration guarantee independent of workload.

**Amortization, carefully stated.** With fixed leaf membership and no
concurrent mutation, a stale leaf visit with no expiration can be charged to
at least one extend/delete event since that leaf's last exact repair. Thus
there is at most one such false leaf visit per relevant mutation in that
execution. Coalescing can make the observed ratio far lower, but the factor
`B` still applies and migration/rehash must be separately accounted for.

**Concurrency trap.** A cleaner computes an old minimum `100` and pauses. A
writer inserts an entry at deadline `5` and lowers the summary to `5`. The
cleaner then stores `100`, losing the update; cleanup at `6` misses the entry.
Release/acquire ordering by itself does not repair this logical race.
Concurrent repair needs appropriate mutual exclusion, a validated generation
protocol, or a proven CAS scheme at every affected level. First implement a
sequential or lock-scoped model so that the lifecycle idea is not confused
with an unproved lock-free algorithm.

**Other obligations.** A slot reuse must invalidate obsolete handles or
events; hash-table rehashing must rebuild or correctly transfer summaries;
shortening to an already-passed deadline must not disappear behind a stale
high summary; and cleanup must inspect the current incarnation/deadline.

**Originality boundary.** This is an engineering hypothesis combining
conservative summaries, lazy repair, and spatial grouping. Those principles
are established. Redis ebuckets, Caffeine timers, and bucket-based expiration
are relevant prior art [R6, R7, R8]. A novel claim requires finding a specific
nonexisting algorithm or a stronger result, beyond this description.

**Verdict.** Best restricted experiment in this note: measure whether saved
renewal writes outweigh stale block scans and extra read metadata under
identical semantics. Do not assume it wins.

### M4. Expiration-local arenas and cohort generations

**Construction.** Physically group records with correlated deadlines and
invalidations. Use a key directory to locate them, retain stable handles when
payload movement is unacceptable, and invalidate whole groups with a generation
change. A group's page can be reclaimed once every member is logically dead
and all reader protection has ended.

**Potential strength.** When groups have the same actual lifetime, one
invalidation and one page-retention decision can cover many records. This can
save scheduler metadata and allocator work, especially for byte-oriented or
trivially destructible values.

**Location/renewal tradeoff.** If physical address is `f(key, deadline)` and a
renewal changes the relevant deadline partition, either the record moves, an
indirection changes, or an old partition retains a record outside its original
lifetime. If lookup knows only the key, the missing time coordinate must be
recoverable from a directory, another index, or searching possible partitions.
This is not a proof against clever compression; it is the information that
every such implementation must account for.

**Retention counterexample.** Put one immortal or perpetually renewed item in
each of `P` pages holding `B` items each; let all other items expire. If pages
can only be released whole and live values cannot move, `P*B` slots remain
allocated for `P` live values: amplification `B`. Reusing individual holes or
compacting live records can repair the symptom, but reintroduces slot
management or copying/indirection work.

**Generation counterexample.** A record stamped generation `7` is absent
after the group advances to `8`. Counter wrap to `7` can revive it unless the
representation prevents stale incarnation reuse. With snapshot reads, simply
reading the newest group generation also changes old snapshots' answers; the
chosen group policy must decide whether that is allowed.

**Verdict.** Retain as a workload-specialized path or comparator. It does not
unify arbitrary independent lifetimes with zero-copy, bounded retention, and
constant-time renewal in the strong general sense. Region allocation and
generation invalidation are not new inventions.

## 4. Minimal falsification suite

The following are distinct obligations and should remain distinct tests:

| Case | Minimal sequence | What it falsifies |
|---|---|---|
| Exact boundary | Write `d=10`; read at `9`, `10`, `11` | Rounding early/late validity |
| Renewed event | Schedule `(i=0,d=10)`; renew to `100`; clean at `10` | Blind deletion using old event |
| Slot reuse | Remove incarnation `0`; put incarnation `1` in same slot; fire old event | Missing incarnation validation |
| Shortening | Current summary `100`; shorten record to `5`; clean at `6` | Ignoring earlier deadlines |
| Replacement | Old value `d=100`; replacement `d=10`; read at `11` | Falling back to old unexpired value |
| Reader stall | Borrow at `9`; sleep through expiry `10`; read reference at `11` | TTL-based immediate free |
| Snapshot change | Start snapshot; mutate TTL/group afterward | Mixing incompatible snapshot policies |
| Lost repair | Cleaner computes `100`; writer lowers to `5`; cleaner stores `100` | Incorrect concurrent summary repair |
| Persistent publish | Publish in RAM; acknowledge; crash before durable evidence | Confusing visible with durable |
| Clock reversal | Absent at `101`, deadline `100`; clock returns to `99` | Irrevocable expiry without a clock policy |
| Cohort fragmentation | One immortal per otherwise expired page | Bounded-retention claims for whole-page freeing |
| False-summary flood | Renew one earliest member in every full block | Cleanup cost claimed only in expired-item count |

The sequential summary invariant was checked against an exhaustive-scan oracle
for 100,000 deterministic random operations, including inserts, shortening,
extension, deletion, no-TTL state, time advances, and complete cleanup. This
is model validation, **not a hardware performance result or a concurrency
proof**. The observed output was:

```text
one_order_two_independent_prefixes: 0 solutions / 2 orders
conservative_summary_randomized: 100000 operations; 19999 complete_sweeps; 27812 leaf_scans; all invariant and oracle checks passed; seed=0x5ACE71
renewal_adversary: renewals= 40960 record_inspections= 1310720 expired= 0 inspections_per_renewal= 32
stale_event_counterexample: {'scheduled_generation': 0, 'scheduled_deadline': 10, 'current_generation': 1, 'current_deadline': 100, 'now': 10, 'naive_would_remove': True, 'correct_would_remove': False}
time_arena_counterexample: {'slabs': 4096, 'slots_per_slab': 256, 'live_slots': 4096, 'allocated_slots': 1048576, 'slot_amplification': 256}
```

The adversary and arena numbers are calculated operation/space counts, not
timings. Reproduce the executed check with Python 3:

```python
from itertools import permutations
from random import Random

def is_prefix(order, subset):
    return set(order[:len(subset)]) == subset

valid = [p for p in permutations(range(2))
         if is_prefix(p, {0}) and is_prefix(p, {1})]
print('one_order_two_independent_prefixes:', len(valid), 'solutions / 2 orders')

B, M, INF = 16, 32, 10**30
N = B * M
rng = Random(0x5ACE71)
state, summaries = {}, [INF] * M
t = scans = checks = 0
for step in range(100_000):
    action, key = rng.randrange(10), rng.randrange(N)
    b = key // B
    if action < 6:
        d = INF if action == 0 else t + rng.randrange(-5, 301)
        state[key] = d
        summaries[b] = min(summaries[b], d)
    elif action == 6:
        state.pop(key, None)
    elif action == 7:
        t += rng.randrange(0, 7)
    else:
        expected = {k for k, d in state.items() if d <= t}
        removed = set()
        for b in range(M):
            if summaries[b] <= t:
                scans += 1
                for k in range(b * B, (b + 1) * B):
                    if state.get(k, INF) <= t:
                        removed.add(k)
                        del state[k]
                summaries[b] = min(
                    (state.get(k, INF) for k in range(b * B, (b + 1) * B)),
                    default=INF)
        assert removed == expected
        checks += 1
    for b in range(M):
        assert summaries[b] <= min(
            (state.get(k, INF) for k in range(b * B, (b + 1) * B)),
            default=INF)
print('conservative_summary_randomized:', 100_000, 'operations;', checks,
      'complete_sweeps;', scans,
      'leaf_scans; all invariant and oracle checks passed; seed=0x5ACE71')

B, M, cycles = 32, 4096, 10
scans = renewals = M * cycles
print('renewal_adversary:', 'renewals=', renewals,
      'record_inspections=', B * scans, 'expired=', 0,
      'inspections_per_renewal=', B)
print('stale_event_counterexample:', {
    'scheduled_generation': 0, 'scheduled_deadline': 10,
    'current_generation': 1, 'current_deadline': 100, 'now': 10,
    'naive_would_remove': True, 'correct_would_remove': False})
print('time_arena_counterexample:', {
    'slabs': 4096, 'slots_per_slab': 256, 'live_slots': 4096,
    'allocated_slots': 4096 * 256, 'slot_amplification': 256})
```

## 5. What a useful first hardware experiment must decide

Compare a minimal existing index with M3 using the same key/value representation,
hashing, exact TTL checks, serialization policy, and memory accounting. Keep
durability disabled in both when isolating in-memory maintenance; never present
that result as an equivalent durable-store result.

At minimum, vary:

- Renewal direction: extension-only, shortening-only, mixed.
- Spatial renewal concentration: many renewals in a few blocks versus one
  renewed minimum in every block.
- Actual expiration density: none, very sparse, moderate, simultaneous flood.
- Lifetime correlation: independent deadlines versus truly shared cohorts.
- Work done by cleaner: record inspections, false leaf visits, summary updates,
  expired outputs, bytes touched, and cleanup tail latency.
- Representation size and retention: allocated capacity, live values, scheduler
  bytes, retired bytes awaiting readers, and byte amplification.

Raw per-operation logs are unnecessary. A seed, exact commands, parameter table,
three or more raw trial totals, machine details, and the smallest counterexample
traces are enough to reproduce and challenge a result. Benchmarks must show the
adversarial cases, not only the coalescing-friendly case. A sustained advantage
must count eventual cleanup cost rather than stopping after cheap renewals.

## 6. Established sources and originality constraints

- **R1:** C. S. Jensen and R. T. Snodgrass, *Temporal Data Management*, IEEE
  TKDE 11(1), 1999.
  [Author-hosted paper](https://homes.cs.aau.dk/~csj/Papers/Files/1999_jensenIEEETKDE.pdf).
  Valid time and transaction time are established distinct temporal aspects.
  A validity-region notation does not make bitemporal semantics new.
- **R2:** E. M. McCreight, *Priority Search Trees*, SIAM J. Comput. 14(2), 1985.
  [Paper](https://courses.cs.duke.edu/cps234/fall08/handouts/SMJ000257.pdf).
  The paper gives linear-space structures with logarithmic dynamic operations
  and `O(log n + output)` three-sided reporting. Joint key/priority indexing
  predates this research by decades.
- **R3:** D. G. Murray et al., *Naiad: A Timely Dataflow System*, SOSP 2013.
  [Microsoft Research paper](https://www.microsoft.com/en-us/research/wp-content/uploads/2013/11/naiad_sosp2013.pdf).
  Logical multidimensional progress supports coordination; it is prior art for
  a product-order framing, not evidence that arbitrary TTL indexing is free.
- **R4:** M. Brun et al., *Verified Progress Tracking for Timely Dataflow*,
  ITP 2021.
  [Publisher paper](https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.ITP.2021.10)
  and [Timely project documentation](https://timelydataflow.github.io/timely-dataflow/chapter_5/chapter_5_2.html).
  Partially ordered timestamps and antichains are explicit established tools.
- **R5:** T. Brown, *Reclaiming Memory for Lock-Free Data Structures: There
  Has to Be a Better Way*, PODC 2015 / expanded manuscript 2017.
  [Author paper record](https://arxiv.org/abs/1712.01044).
  Stalled readers can prevent epoch-based reclamation and produce unbounded
  retention. The [Linux RCU API documentation](https://www.kernel.org/doc/html/latest/core-api/kernel-api.html)
  independently specifies waiting for pre-existing read-side critical sections.
- **R6:** M. Cohen, *Hash field expiration — Architecture and Benchmarks*,
  Redis, 2024-09-10.
  [Maintainer design article](https://redis.io/blog/hash-field-expiration-architecture-and-benchmarks/).
  Embedded expiry metadata, time buckets, and top-level indexing of per-hash
  expiration are concrete prior art. It does not establish M3's spatial-summary
  construction as new or old by itself.
- **R7:** Ben Manes/Caffeine project,
  [Cleanup](https://github.com/ben-manes/caffeine/wiki/Cleanup),
  [Eviction](https://github.com/ben-manes/caffeine/wiki/Eviction), and
  [maintainer design decisions](https://github.com/ben-manes/caffeine/blob/master/.claude/rules/design-decisions.md).
  Logical filtering and delayed physical maintenance are distinct; scheduling
  coalesces work, and extensions can defer timer movement. These ideas cannot
  be claimed as newly discovered here.
- **R8:** G. Xie and Y.-C. Chung, *Bucket-Based Expiration Algorithm: Improving
  Eviction Efficiency for In-Memory Key-Value Database*, MEMSYS 2020,
  DOI 10.1145/3422575.3422797.
  [Conference paper](https://www.memsys.io/wp-content/uploads/2020/10/p262-xie.pdf).
  The paper groups deadlines into buckets and combines deterministic cleanup
  with Redis sampling. Expiration bucketing is existing work; this is not a
  demonstration that every spatial-summary variant has already been published.
- **R9:** PostgreSQL project, [Reliability](https://www.postgresql.org/docs/current/wal-reliability.html).
  Persistence depends on forcing data through volatile layers under the
  storage contract. A logical commit coordinate is not that physical event.

## 7. Current conclusion and exact next action

The strong universal scalar-clock formulation is refuted under the stated
independence assumptions. A common semantic model survives, but it does not
erase the independent order/membership relations. Among these first-round
constructions, M3 has a precise restricted opportunity: coalesce monotone
deadline extensions while keeping exact validity in the record. Its known
failure mode is full spatial scanning caused by obsolete minima; a benchmark
must quantify that tradeoff.

Next action: implement M3 and one ordinary scheduler baseline with identical
current-state semantics, run the random oracle plus all twelve counterexample
classes above, then measure both coalescing-friendly and adversarial workloads.
Before any concurrency or durable-store claim, separately prove the summary
repair protocol and the commit/recovery ordering. No merge or originality claim
is justified by this note alone.

## Implementation refinement after independent review

The bounded-leaf `B` formulas above describe a candidate with a hard leaf size
bound. The implemented component uses unbounded HashMap cells instead. Its
cleanup bound includes the sum of the capacities of selected cells, plus visited
summary nodes. `examined` counts resident entries and is not a count of empty
buckets, cache lines, or all heap-repair reads. Hash concentration can put all
records in one leaf. See `prototype/README.md` for exact implementation scope.

Tree versus flat shares the same record layout. The indexed heap also changes
record placement to an arena and therefore is a separate representation, not
a pure timer-index ablation. These distinctions were identified in independent
review before the measured run.
