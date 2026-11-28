# Prior art and falsification constraints for space–time state storage

Research date: 2026-11-29 (Asia/Shanghai).

This is an independent first-round literature and external-source review. No other
`nazozero/nazo-state` research issue, branch, prototype, or candidate result was
read. The references establish prior art and useful constraints; this is not an
exhaustive novelty search, nor evidence that a new model is impossible.

## Finding

A common mathematical vocabulary for state validity, publication, and retention
is plausible. Several important forms of that vocabulary already exist:
multidimensional temporal relations, partial-order progress frontiers, kinetic
certificates, and lifetime/reservation interval intersection. Likewise, a single
record can participate in both key lookup and expiration indexing without
duplicating its payload. These are starting points, not original contributions.

The substantive open question is whether a precisely specified combination can
remove measured physical work without weakening its API. In particular, exact
visibility, discovery of all expired entries, completion of reclamation, and
crash-durable acknowledgement are different obligations. A shared representation
does not by itself discharge all four.

## Primary-source map

### S01 — Transaction time and valid time were separated explicitly in 1985

Richard Snodgrass and Ilsoo Ahn, *A Taxonomy of Time in Databases*, SIGMOD 1985,
pp. 236–246. [Author-hosted paper](https://www2.cs.arizona.edu/~rts/pubs/SIGMOD85.pdf).
Read: §4.2–4.4; the distinction between database history and modeled validity.

**Established result:** A fact's validity in the modeled world and the database
interval during which the fact is recorded answer different questions. Historical
correction demonstrates why one timestamp is insufficient for general temporal
queries.

**Boundary for this research:** Application TTL can be modeled as a validity
interval and commit visibility as a transaction/version interval. Calling their
product a new space–time model is not a novelty claim. This paper supplies
semantics, not an implementation-level lower bound on hashing, reclamation, or
cache coherence.

### S02 — One structure for ordered location and priority is established

Edward M. McCreight, *Priority Search Trees*, SIAM Journal on Computing 14(2),
1985, pp. 257–276, DOI
[10.1137/0214021](https://epubs.siam.org/doi/10.1137/0214021).
Read: publisher abstract and operation definitions; the full Duke-hosted PDF was
not retrievable in this environment, so no uninspected theorem details are used.

**Established result:** For a dynamic set of pairs `(x,y)`, the listed variants
support insertion/deletion and range-restricted minimum queries in `O(log n)`,
three-sided reporting in `O(log n + k)`, and `O(n)` space.

**Boundary:** Representing a key coordinate together with its deadline already
has a strong unified-index precedent. Arbitrary-key hashing plus deadline
summaries must be compared against this family. Ordered-coordinate bounds do not
imply expected `O(1)` arbitrary-key lookup, and they are not universal lower
bounds for word-RAM, hashing, bounded timestamps, or restricted workloads.

### S03 — Time evolution through local validity certificates is established

Julien Basch, Leonidas Guibas, and John Hershberger, *Data Structures for Mobile
Data*, SODA 1997, pp. 747–756; expanded journal version, Journal of Algorithms
31(1), 1999, pp. 1–28, DOI 10.1006/jagm.1998.0988.
[Conference paper](https://users.cs.fiu.edu/~giri/teach/6405/s04/MobileDataStruct.pdf)
and [author publication index](https://graphics.stanford.edu/~guibas/kinetic_papers.html).
Read: conference paper §1 and the certificate/event-queue framework.

**Established result:** Kinetic structures maintain a combinatorial answer using
certificates whose failures trigger repairs. Objects expose motion descriptions;
those descriptions can change online. Work is related to certificate events,
rather than repeated uniform sampling of all objects.

**Boundary:** Deadline validity is an unusually simple certificate. Scheduling
only certificate failures is not by itself new. High-frequency arbitrary renewal
changes the certificate itself and must be included in the cost model.

### S04 — Timer cost tradeoffs already include event-driven and wheel models

George Varghese and Tony Lauck, *Hashed and Hierarchical Timing Wheels: Data
Structures for the Efficient Implementation of a Timer Facility*, SOSP 1987,
pp. 25–38. [Original paper](https://www.cs.columbia.edu/~nahum/w6998/papers/sosp87-timing-wheels.pdf).
Read: §4 and the hashed/hierarchical wheel schemes.

**Established result:** The paper connects timer management to sorting and
discrete-event simulation. A basic wheel has constant-time timer operations
within its configured range; hashed and hierarchical schemes extend the range.

**Boundary:** State the tick resolution, supported horizon, distributional
assumptions, and due-event output size. Constant timer insertion does not make
processing `k` due objects constant. Logical exact TTL can coexist with delayed
physical cleanup if reads check the exact deadline.

### S05 — Multidimensional versions and indexed state changes are established

Frank McSherry, Derek Murray, Rebecca Isaacs, and Michael Isard, *Differential
Dataflow*, CIDR 2013. [Original paper](https://www.cidrdb.org/cidr2013/Papers/CIDR13_Paper111.pdf).
Read: §3, especially reconstruction from partially ordered differences.

**Established result:** State is represented through indexed changes over a
partially ordered version domain. Reconstruction at a version combines the
appropriate preceding changes. Multiple time coordinates allow reuse that a
single current-state sequence cannot express as directly.

**Boundary:** A key/time/difference algebra is prior art. It introduces retained
updates and indexing work; it does not promise a cheaper single-key mutable
store. Treating expiry as a negative update still requires handling renewal,
cancelled future updates, and safe compaction.

### S06 — Progress frontiers require evidence about possible future work

Timely Dataflow project, [Progress Tracking](https://timelydataflow.github.io/timely-dataflow/chapter_5/chapter_5_2.html).
Read: Maintaining Capabilities, Communicating Implications, and the safety
argument. This is primary implementation documentation associated with Naiad.

**Established mechanism:** Outstanding timestamp capabilities and in-flight
messages constrain progress. Workers maintain and communicate changes, using the
could-result-in relation between locations and timestamps. Logical timestamps
need not be physical clock readings.

**Boundary:** A retention frontier cannot advance solely because the wall clock
advanced if a reader or producer still holds a capability. The frontier is a
proof object derived from participation, not free metadata. Sharing one frontier
may simplify bookkeeping, but its update/aggregation cost must be measured.

### S07 — Logical deletion and safe reuse have separate conditions

Keir Fraser, *Practical Lock-Freedom*, Cambridge Technical Report UCAM-CL-TR-579,
2004. [Author thesis](https://www.cl.cam.ac.uk/techreports/UCAM-CL-TR-579.pdf).
Read: §5.2.1 and §5.2.3, printed pp. 77–81.

**Established mechanism:** Detached objects enter limbo only after new shared
references cannot be created. Epoch participation then rules out old private
references before reuse. The thesis also notes that aggregating objects is useful
when their lifetimes correlate, and that a stalled operation can prevent ordinary
epoch reclamation indefinitely.

**Boundary:** Deadline expiry or generation invalidation alone is not a
reclamation proof. A region's memory lifetime is limited by its longest surviving
reference, even if all newly initiated lookups reject its contents. Do not import
the thesis's architecture-specific barrier costs as modern hardware results.

### S08 — Lifetime intervals versus reader intervals are direct prior art

Haosen Wen, Joseph Izraelevitz, Wentao Cai, H. Alan Beadle, and Michael L. Scott,
*Interval-Based Memory Reclamation*, PPoPP 2018, pp. 1–13, DOI
10.1145/3178487.3178488.
[Author paper](https://www.cs.rochester.edu/u/scott/papers/2018_PPoPP_IBR.pdf).
Read: abstract/introduction and the algorithm family description.

**Established result:** IBR compares detached-object lifetimes with bounded
thread reservation intervals to establish safe reclamation. Variants trade
applicability, metadata, and synchronization costs. The approach limits retention
by a stalled thread more tightly than ordinary EBR and avoids fences on many
pointer-following operations.

**Boundary:** Birth/death coordinates and interval-disjointness reclamation are
not a new discovery. Any proposed unification must identify exactly what work it
removes beyond existing interval reservation, and must preserve the protection
protocol that makes the interval certificate sound.

### S09 — Visibility and persistence have distinct correctness criteria

Joseph Izraelevitz, Hammurabi Mendes, and Michael L. Scott, *Linearizability of
Persistent Memory Objects under a Full-System-Crash Failure Model*, DISC 2016,
pp. 313–327. [Author paper](https://www.cs.rochester.edu/u/scott/papers/2016_DISC_persistence.pdf).
Read: §2 Definition 3 and the distinction from buffered durable linearizability.

**Established result:** Durable linearizability requires completed operations to
remain represented after a crash. The buffered variant permits a consistent but
not fully current recovered state, with an explicit synchronization operation.
The paper develops persistence ordering separately from ordinary visibility.

**Boundary:** Publishing an in-memory root or timestamp does not prove the
corresponding data reached the persistence domain. A disk WAL additionally needs
its own filesystem/device failure model. Replacing synchronous durability with
buffered persistence is a semantic change, not a performance win under equivalent
guarantees.

### S10 — Redis already fuses expiration metadata with data and defers summaries

Source inspected through the GitHub connector at release tag `7.4.0`:
[src/ebuckets.c](https://github.com/redis/redis/blob/7.4.0/src/ebuckets.c) and
[src/t_hash.c](https://github.com/redis/redis/blob/7.4.0/src/t_hash.c).
Relevant symbols: `EB_SEG_MAX_ITEMS`, `ExpireMeta`, `ebSingleSegExpire`,
`ebExpire`, `hashTypeSetExDone`, `hashTypeActiveExpire`, and
`hashTypeGetMinExpire`. Also see the
[implementation authors' design discussion](https://redis.io/blog/hash-field-expiration-architecture-and-benchmarks/).

**Observed implementation:** `ebuckets` uses an embedded expiration record and
small linked segments under a radix tree. Hashes have local expiration structures
and a global structure tracks hash-level expiration. `hashTypeSetExDone` skips
the global update when the minimum is unaffected, and can skip small changes
under `HASH_NEW_EXPIRE_DIFF_THRESHOLD`. Its comment explicitly accepts delayed
active cleanup. Expiration callbacks can request reinsertion with an updated
deadline.

**Boundary:** Embedded metadata, hierarchical minimum summaries, and deferred
summary repair have direct code precedents. The release uses cleanup precision
tradeoffs; distinguish these from the correctness of reads and from an API that
promises complete exact due-item enumeration at each call.

### S11 — Caffeine revalidates the current deadline when an old timer is visited

Source inspected through the GitHub connector at `v3.1.8`:
[TimerWheel.java](https://github.com/ben-manes/caffeine/blob/v3.1.8/caffeine/src/main/java/com/github/benmanes/caffeine/cache/TimerWheel.java).
Relevant methods: `expire`, `schedule`, `reschedule`, and `advance`.

**Observed implementation:** Wheel entries link through the cache node.
Expiration rechecks `getVariableTime()` and schedules the node again when its
current deadline remains in the future or eviction fails. Explicit rescheduling
unlinks and schedules an active node.

**Boundary:** A timer visit need not mean an object is logically expired; stale
placement plus authoritative per-node deadline checking is established. This
inspection alone does not establish that every Caffeine renewal avoids a wheel
update, or that its cleanup API provides exact due-item enumeration.

### S12 — Practical timer unification can lose on workload and precision

Linux kernel project,
[hrtimers design notes](https://www.kernel.org/doc/html/latest/timers/hrtimers.html).
Read: motivation and implementation details.

**Observed design rationale:** Linux documents why its historical timer-wheel
implementation was unsuitable for high-resolution timing, and explains a
time-ordered red-black-tree design for high-resolution timers. The use cases
distinguish frequently cancelled timeouts from precise events expected to fire.

**Boundary:** This is implementation evidence, not an impossibility theorem about
every future wheel or unified structure. A candidate must be tested across
cancellation-heavy, renewal-heavy, sparse, and bursty event distributions instead
of inferring universal superiority from one distribution.

## Derived constraints and executable counterexamples

The arguments below are reasoning for this research, not claims that a cited
paper proves these exact propositions.

### C1 — A scalar threshold cannot represent every independent two-axis cut

Let independent coordinates be ordered componentwise. Consider `a=(0,1)` and
`b=(1,0)`. The downset ending at `a` contains `a` but not `b`; the downset ending
at `b` contains `b` but not `a`. If both downsets were represented by a single
threshold over one fixed scalar order, they would be prefixes of that order.
Prefixes are nested, but these two sets are not. Contradiction.

This rules out **that exact scalar-prefix representation** for unrestricted
two-axis cuts. It does not rule out packing coordinates into an integer, arbitrary
predicates over the packed value, multidimensional indexes, multiple frontiers,
restricted queries, or a faster practical implementation.

### C2 — Expired does not imply reclaimable

1. Reader obtains a protected reference just before deadline `d`.
2. The reader is descheduled.
3. Time passes beyond `d`; new lookups correctly return absent.
4. A collector frees the payload solely because `now >= d`.
5. The first reader resumes and dereferences freed memory.

The fix is a protection/lifetime rule, not another check after dereferencing.
With an owned `Arc`, the map can drop its reference while the payload remains
alive; benchmark retained bytes separately from logical map membership. With a
borrow tied to a read guard, reclamation waits for that guard.

### C3 — Commit progress does not imply clock progress, or conversely

With no writes, physical time can pass an expiration deadline while a commit
counter remains fixed. Conversely, many commits can occur between two clock
ticks. Equating these coordinates changes one of the semantics. A model may
relate them through explicit bounds or sampling, but must state that relation.

### C4 — A conservative deadline summary admits cheap extensions, with caveats

For a region `R`, maintain `b_R <= min(deadline(x) for x in R)`. If
`now < b_R`, no member is due. Extending a member's deadline preserves this
inequality without increasing `b_R`. Shortening a deadline below `b_R` requires
lowering the summary before the new deadline is relied upon. A scan can later
repair the stale lower bound.

This elementary invariant is promising for avoiding renewal writes, but it is
not a novelty claim (see S10 and S11). An adversary can repeatedly arrange an
early summary and then extend all members, causing a full scan with no expiry.
Also, a concurrent scanner must not overwrite a newly lowered summary with a
larger old snapshot result: that is a lost-wakeup counterexample. A lock, version
check, or other proven publication protocol is required for that update.

### C5 — Logical bulk invalidation and destructor work differ

Changing a namespace generation can invalidate `m` entries with one visible
update. If each entry owns a resource with an arbitrary observable destructor,
completing every destructor generally requires touching all `m` resources.
Similarly, a region containing one protected live object cannot be returned in
its entirety merely because its other objects expired. Claims of `O(1)` bulk
reclamation must specify what completion means and which values are permitted.

### C6 — Reuse needs incarnation identity and safe access to that identity

An expiration event carrying only slot `s` can target a new occupant after the
old occupant is removed and `s` is reused. An incarnation number or equivalent
check prevents the logical ABA case, provided its wraparound/lifetime rules are
sound. Checking a generation stored in already freed memory is still unsafe.

### C7 — Visibility publication alone does not provide atomic recovery

Let a transaction update `A` and `B`, then publish commit `c`. Crash after `c`
is visible and acknowledged but before the recoverable representation of `B`
reaches durable storage. Recovery cannot infer the missing value from `c`.
Recovery needs a complete durable commit representation or a proven undo/redo
protocol, with acknowledgement ordered accordingly.

## Experimental obligations suggested by the review

Use identical exact read-validity rules, renewal rules, logical invalidation
semantics, and cleanup completion definitions for every compared candidate.
Do not label a cleanup-latency tradeoff as a free performance improvement.

| Workload or transition | Specific failure it can expose |
| --- | --- |
| Many extensions of a small hot key set | Event duplication, summary churn, allocation growth |
| Extensions distributed across every spatial region | Stale summaries and scans with no useful expiry |
| Deadline shortening, including below the current summary | Missed expiry or a lost wakeup |
| TTL to immortal, immortal to TTL, delete and immediate reuse | Stale event removal and incarnation errors |
| One due entry among millions, then zero due entries | Full scans hidden by dense-expiry benchmarks |
| Equal deadlines and a large due burst | Output-sensitive work and cleanup tail latency |
| One long-lived entry per otherwise dead region | Region pinning and delayed memory return |
| A reader held past TTL, then replacement | Confusion between visibility and memory lifetime |
| Namespace invalidation with outstanding owned values | Difference between map membership and live allocation |
| Index growth, rehash, and spatial relocation during renewal | Address instability and summary ownership errors |
| Long idle time or a large clock jump | Empty tick traversal and horizon assumptions |
| Crash before/after each commit publication/persistence stage | Acknowledged-loss and partial-transaction recovery |

Record time per operation, cleanup work actually performed, number of entries
examined per expired entry, metadata bytes, duplicate/stale events, payload bytes
still retained, and bounded-window tail latency. Report the cost of eventual
repair in the same experiment as the cheap renewal that deferred it.

For arbitrary byte keys, include key length and hashing/equality work. An
expected-constant hash probe does not make reading an unbounded key free. For
integer timestamps, distinguish fixed word-size assumptions from comparison
model claims. For exact TTL, define the observation or linearization instant;
requiring absence at response delivery is stronger than checking at a valid
linearization point during the operation.

## Responsible originality statement

At this stage the evidence supports researching a more efficient implementation
and a more precise composition theorem. It does not support claiming the first
key/time index, the first lifecycle interval model, the first shared temporal
frontier, the first embedded expiration record, or the first deferred timer
repair. A stronger contribution would identify a new invariant or algorithm,
prove it under explicit concurrent and recovery semantics, and demonstrate a
measured reduction in physical work against the closest applicable existing
mechanisms—not only against a naive heap with duplicated keys.
