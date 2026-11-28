# Independent first round: concurrency and atomic commit

Status: frozen independent theory input; no performance or originality result is claimed.

Research lane: `/root/concurrency_theory`. Prepared 2026-11-29 (Asia/Shanghai).
This report was derived without reading another parallel researcher's branches,
Issues, candidate artifacts, or local experiments. Only the task description,
published literature, and official documentation were consulted. The coordinating
researcher must attach the repository baseline SHA when incorporating it. Rust
1.100.0 is the requested implementation target; this report does not claim to
have executed that toolchain.

## 1. Contract before optimization

The interesting target is a map of native, possibly non-`Copy` values with
linearizable single-record operations; strictly serializable multi-record
transactions; and an optional durable mode in which acknowledged effects survive
the declared crash model. These are different proof obligations. A linearizable
map does not automatically supply transactions. A serializable transaction
algorithm does not automatically preserve real-time order. A logical atomic
commit does not automatically give durable atomicity.

The first experiment should make its restrictions explicit: fixed records or
dynamic keys, native scalar or arbitrary value, read set known up front or
discovered, point queries or predicates, arbitrary reader suspension or bounded
sessions, persistence disabled or synchronous durable commit. Improving a
restricted primitive can be useful, but comparisons must preserve those
restrictions on both sides.

For dynamically discovered read sets, user code must not consume an inconsistent
intermediate snapshot in a way that can violate memory safety or perform an
external side effect before validation. Commit-time serializability alone does
not prove opacity. For point-lookup absence, a missing key is itself a read of
index state; ignoring insert/delete and phantom dependencies gives an incomplete
transaction proof.

## 2. Cost model and elementary constraints

For an operation or transaction, record the vector

`C = (dependent loads, cache lines read, cache lines written, RMWs, fences,
      retries, allocation bytes, retired bytes, logged bytes, durability waits)`.

Do not replace this with a universal nanosecond coefficient. A cache-hot local
CAS, a migrating contended cache line, and a remote-NUMA CAS have the same source
operation count and different physical costs. Likewise, a source-level atomic
load need not always compile to an ordinary machine load. The Rust documentation
explicitly distinguishes lock-free from wait-free atomic operations and notes
that some atomic loads may use compare-exchange internally [R1]. Assembly and
hardware measurements must accompany source-level counts.

### 2.1 Information must cross an actual conflict

Consider two increment operations on the same scalar initialized to zero. Both
must distinguish the history in which the other operation has not happened from
one in which it has already linearized. If each returns one without observing
or influencing a common ordering mechanism, the result is inconsistent with
the sequential specification. This is an information dependency, not a proof
that a global lock is needed.

Conversely, transactions whose effects and observations are independent need
not share a *per-operation writable* global sequence counter. A global timestamp,
global admission count, central allocator, or common WAL head can manufacture
coordination between otherwise independent operations. Removing those particular
bottlenecks is plausible. It is not a new concurrency paradigm by itself.

The relevant independence relation is the transaction conflict graph, including
read/write dependencies and reclamation or index-maintenance dependencies. Two
writers changing different keys may become logically connected by a transaction
reading both keys. Calling all different-key writes independent misses the
snapshot problem.

### 2.2 Multi-record publication needs an atomic observation rule

Suppose a transaction changes `(x,y)` from `(0,0)` to `(1,1)` using two ordinary
independent publications. Between them a reader can see `(1,0)`. Acquiring
writer-only mutexes does not stop that reader. At least one of the following is
required: a hardware atomic operation covering the whole logical state, one
indirection representing the combined state, reservations/descriptors interpreted
by readers, or read validation/retry that rejects partial states. This list
describes mechanisms, not a general lower bound on the number of machine
instructions.

Packing two values into one atomic word changes the representation and can
genuinely reduce the required number of atomic publications. It does not show
that arbitrary independent addresses can be atomically changed with one ordinary
store. The MCAS literature already studies the latter problem [R5, R6].

### 2.3 Invisible dereferencing and bounded reclamation cannot be assumed together

An elementary indistinguishability argument is useful. Reader R loads pointer P
and stops before dereferencing. Writer W unlinks P. If R has made no observable
announcement, and the implementation has no scheduler, tracing, lifetime, or
time-bound information, W cannot distinguish this execution from one with no
reader. If W eventually reuses P in the latter execution, it can do so in the
former; resuming R can then use freed or repurposed memory.

The escape routes have costs or restrictions: retain objects, establish a guard
or hazard, use externally known quiescent states, rely on managed tracing, or
bound reader lifetime and enforce that bound. A session can amortize this cost
over many lookups. It cannot honestly be counted as absent if the benchmark
omits session entry, exit, and accumulated retired memory.

This elementary argument is narrower than the ERA theorem. ERA formalizes a
different three-way tradeoff—ease of integration, robustness, applicability—and
must not be paraphrased as an unrestricted theorem that all reclamation is
impossible [R8].

## 3. Prior art that bounds originality claims

| Work | Established feature relevant here | Consequence for this research |
|---|---|---|
| Attiya et al., *Laws of Order* (2011) | Under its stated specifications/model, certain concurrent objects cannot eliminate both RAW and atomic write-after-read patterns. | Do not promise universal synchronization elimination; identify the operation and model. [R2] |
| Attiya–Hillel–Milani, DAP limitations | The studied disjoint-access-parallel STM model cannot combine invisible reads with always-successful wait-free read-only transactions. Its stronger lower bound requires writes to at least `t−1` base objects for a successful wait-free transaction reading `t` items, under the paper's assumptions. | Invisible optimistic readers must permit retry/starvation, abandon the relevant DAP guarantee, or change another assumption. [R3] |
| Silo | OCC with no shared-memory writes for records only read, no centralized transaction-ID allocator, plus epoch-related logging/recovery. | “Invisible readers” and “no global per-transaction TID increment” are established features. [R4] |
| Harris–Fraser–Pratt MCAS; Guerraoui et al. (2020) | Descriptor-based multi-word atomic changes; the latter obtains `k+1` CAS operations in its uncontended path and a persistent-memory variant. | A commit descriptor with one decision word is prior art. Its persistent-memory fences cannot be equated with disk `fsync`. [R5, R6] |
| RCU and hazard pointers | Lifetime protection separated from logical unlinking; differing read-side and reclamation tradeoffs. | Read-only shared-data access can still depend on lifetime coordination. [R7, R9] |
| Read-Log-Update | Concurrent readers and multiple writers using per-thread logs, version/time rules, and delayed propagation. | Log-backed old/new indirection is not by itself original. [R10] |
| TicToc | Data-associated time intervals and lazy derivation of transaction timestamps. | Locally derived timestamps are not an unoccupied idea. [R11] |
| SiloR; Taurus | Parallel logging and recovery; Taurus records dependencies with LSN vectors and compresses them. | Per-worker logs and dependency vectors/compression need a sharper contribution to count as original. [R12, R13] |

These citations establish comparison targets, not a claim that their oldest
published configurations are today's fastest implementation. This round did not
perform an exhaustive novelty or patent search. None of the directions below is
presented as an original achieved algorithm.

## 4. Concrete counterexamples to eliminate tempting shortcuts

### CE1: “release/acquire everywhere” does not establish a cross-location order

Initially `a=b=0`. P performs `a.store(1, Release)` then
`b.load(Acquire)`. Q performs `b.store(1, Release)` then
`a.load(Acquire)`. Both reads may observe zero. Neither acquire reads the other's
release, so neither supplies the proposed cross-thread synchronizes-with edge.

This is the shape of an incorrect “announce activity, then inspect a pointer” /
“unlink pointer, then scan activity” reclamation protocol, and of incomplete
read-set/write-reservation validation. Replacing a store by a lock operation
requires a new proof for the exact primitive and memory order; an x86 stress
test is not that proof. Begin a small control protocol with fully specified SC
operations, then weaken individual operations only after checking a
happens-before argument and a weak-memory model [R1].

### CE2: a sequence counter does not legalize racy Rust payload access

Reader: read even sequence; copy ordinary `T`; read sequence again; accept if
unchanged. Writer: mark odd; mutate ordinary `T`; mark even.

If the copy and mutation overlap without a happens-before relation, the program
has a data race even if the reader later rejects the copy. `UnsafeCell`, volatile
access, and a retry loop do not turn the overlap into defined behavior. Use
atomic payload components, immutable versions protected by a sound lifetime
scheme, or exclusion. Hardware intuitions about aligned word loads are not a
Rust language proof [R1].

### CE3: independently linearizable reads are not an atomic transaction

Writer transaction W changes `x=0,y=0` to `x=1,y=1`. Reader R reads `x=0` before
W and `y=1` after W. Each point read is legal, but the pair is not a snapshot of
this two-state system. R needs an explicit snapshot contract and validation.

### CE4: pointer stability does not mean descriptor-decision stability

W installs the same prepared descriptor in both x and y slots. R resolves x
through the descriptor's old value. W changes the descriptor decision to
committed. R resolves y through its new value. Checking that the slot pointers
are unchanged accepts `(0,1)`.

Validation must track the logical version and relevant decision, not only the
address of an immutable descriptor. A cached single decision per descriptor can
avoid this particular tear, but does not establish a globally consistent
snapshot across multiple descriptors.

### CE5: allowing old-value reads through prepared writers breaks naive OCC

Initially `x=y=0`.

1. T1 reads `y=0`, reserves x for `x=1`, validates y, and delays publication.
2. T2 writes `y=1` and finishes; y was not reserved by T1.
3. T3 reads `(x=0,y=1)` while T1 remains prepared, validates the same values,
   and finishes.
4. T1 publishes `x=1` and finishes.

The dependency graph contains `T1→T2` (T1's read of old y), `T2→T3` (new y),
and `T3→T1` (old x). No serial order exists. T3 can perform two identical full
collections, so double collection alone does not repair this schedule. A long
durability wait between validation and publication makes the window larger,
but is not required for the failure.

Candidate repairs each pay something: readers reject prepared records; writers
reserve their relevant read dependencies until publication; use a proved
multi-version/timestamp ordering protocol; or introduce coordinated publication
that constrains this schedule. A second validation *after visible publication*
is too late if other transactions have already consumed the result.

### CE6: write skew under snapshot isolation

With x=y=1 and invariant `x+y≥1`, T1 reads y=1 then writes x=0; T2 reads x=1
then writes y=0. Write sets do not overlap. Committing both violates the
invariant. Per-record writer locks or snapshot-isolation write conflict checks
alone are insufficient for serializable transactions.

### CE7: ABA defeats value-only or address-only validation

R observes record version V0. W replaces it with V1, then publishes the same
payload value or reuses the original address for a later V2. R's second payload
or pointer comparison passes. If the operation relies on “no intervening
change,” the conclusion is false. Use a no-reuse lifetime rule or sufficient
logical identity, and state how wraparound is excluded. Testing only a 64-bit
counter without forced wrap cannot validate a bounded-generation proof.

### CE8: independently acknowledged logs can lose an observed predecessor

T1 publishes x=1 but its log has not reached stable storage. T2 reads x=1,
logs y=1 to another durable stream, and acknowledges. A crash loses T1's stream
tail and keeps T2. The recovered state contains a committed consequence without
the value it observed. For the promised durable semantics, acknowledgment must
be closed over the dependencies required by the selected logging/replay
algorithm, or unpersisted values must not be externally consumable. Merely
putting a checksum and commit marker in each independent file does not provide
this closure.

### CE9: TTL can invalidate the snapshot without a writer

If x and y expire at the same logical instant and R checks x before the deadline
and y after it, two individually correct TTL checks can report a mixed snapshot.
Choose a single transaction observation time, or model expiration as a logical
state transition in the validation scheme. Cleanup and logical expiration are
different events; a collector must not resurrect data or invalidate outstanding
references by confusing them.

## 5. Candidate directions with falsifiable hypotheses

### A. Atomic native tuples as a lower-cost control

**Question.** For commonly co-accessed native states whose entire logical state
fits a supported atomic word, does one packed representation remove enough
coordination and allocation to justify a specialized path?

Use an `AtomicU64` representation for a deliberately small, fixed record. The
whole result and its necessary state flags must fit; no hidden adjacent mutable
field may participate in the atomic contract. `load` returns a snapshot;
conditional mutation uses a CAS loop; blind replacement may use a store when
the API permits it. If the value contains an external pointer, publication and
lifetime remain separate obligations and this simple proof no longer suffices.

**Proof sketch.** Each successful scalar atomic operation supplies its own
linearization point. Every decoded result comes from one atomic value. For
read-modify-write, a failed CAS retries against the new atomic state, preventing
lost updates. This is only a proof of the bounded scalar specification.

**Cost hypothesis.** A successful uncontended conditional update needs one RMW
after reading input; read needs one atomic load and decode. There is no
per-operation allocation or retirement for the fixed scalar representation.

**Rejection test.** Compare against a scalar `Mutex`, RWLock, and a map with the
same pre-resolved handle and same operation. Include true contention, false
sharing, and separately resolved key lookup. If the win disappears after
including mandatory TTL/identity bits or if word size is unavailable, do not
promote it to the general path.

**Novelty status.** Packed atomic state machines are established practice. This
is a useful physical-cost control and specialization, not an original algorithm.
A future contribution would need a new, justified method for choosing or
composing these units without weakening transaction semantics.

### B. Descriptor-aware invisible snapshots with bounded preparation exposure

**Question.** Can read-side validation group common commit decisions so that a
transaction reading k records written by d distinct commits checks only d
decision words, while preserving a sound snapshot proof and avoiding an extra
shared write for every read?

Start with immutable versions and descriptor publication. Keep slot identity
validation for every observed record; grouping decision reads does not remove
the need to detect replacement. For a **blind conditional multi-record update**,
reserve every compared location, install the descriptor, and make one monotone
commit decision. All old/new payloads and descriptor memory remain alive during
reads. The read transaction performs validated collections of **logical version
identities**, not payloads or pointers alone.

**Conditional proof lemma.** Under an SC model, if each collected logical version
has a linearizable observation, identities never revert/reuse, and the first
full collection precedes the second, equality of every identity implies a
common instant between the collections when all collected versions coexist.
Each version's unchanged interval spans its first and second observation; these
intervals all include the gap between full scans. This lemma proves the read
snapshot only after the single-observation and no-reversion premises are proved.
It does not prove arbitrary OCC writers correct: CE5 remains a counterexample.

For general read/write transactions, compare two correct baselines before
inventing a third: include the read dependencies in reservations, or reject
prepared records when validating transactions. Any attempt to preserve the old
value fast path must first defeat CE5 with a written serialization proof.

**Cost hypothesis.** Shared writes for a read transaction can be confined to
amortized lifetime-session entry/exit, with O(k+d) validation metadata accesses
and no per-value cloning. Writes still reserve O(r+w) locations in the simple
correct generalization. Retained versions and retries are charged.

**Rejection test.** Model CE4 and CE5, two competing descriptors, abort/cleanup,
forced reuse, and one permanently delayed participant. Measure whether grouping
is actually cheaper than a short vector scan when k is small. Do not count a
static never-freed arena as a demonstrated general reclamation solution.

**Novelty status.** MCAS, double collection, immutable versions, and descriptor
decisions are prior art. The grouping policy and bounded representation are a
research hypothesis; no novelty established. The unrestricted old-value/OCC
variant is already falsified by CE5 and must not be implemented as correct.

### C. Dependency-factored durable publication

**Question.** Can a transaction whose dependencies belong to a small set of
shared commit ancestors record and wait for a compact dependency certificate,
without forcing all independent transactions through one durable frontier?

Use distinct append streams and explicit stable log positions. An initial
conservative implementation records the necessary predecessor information and
requires durable dependency closure before acknowledgment. The speculative
representation stores a common immutable ancestor certificate once and lets
several successors reference it; independent operations have an empty external
dependency set. Do not turn this into command replay without revisiting
read-after-write, write-after-write, and anti-dependency requirements.

**Invariant.** If T is acknowledged, every predecessor that the selected replay
specification requires is recoverable, and all records necessary to reconstruct
T's atomic write set are recoverable. The durable acknowledged set is downward
closed under that dependency relation. No commit decision may be recovered
without its complete data and valid framing.

**Cost hypothesis.** For sparse dependency graphs, retained dependency metadata
and cross-stream wait checks depend on distinct ancestors/components, not on all
worker count entries for every transaction. A dense dependency graph may erase
the benefit; that is a required negative experiment.

**Rejection test.** Crash after every append/sync/publication/ack boundary; omit
one stream tail; construct the CE8 chain; alternate readers and writers across
all streams; saturate dependency diversity. Compare against SiloR-style epoch
group commit and a Taurus-style vector approach with the same durable semantics.

**Novelty status.** Parallel logs, vectors, vector compression, and dependency
DAGs are known. The certificate representation has no established novelty or
proof yet. The minimum useful next result is a precise representation and a
bound that differs from known compression, or an early disproof that it merely
reimplements Taurus at higher cost.

### D. Lifetime sessions as an explicit cost-transfer experiment

**Question.** For a native borrowed-value API, is registering one reclamation
session for B operations cheaper overall than per-read hazard/refcount activity,
at acceptable retired-memory and tail-latency bounds?

The API ties references to an explicit guard. A reader cannot keep a reference
after dropping the guard. The session owns or protects all relevant immutable
versions; reclamation runs after a proved grace condition. If users can suspend
forever, report the corresponding memory growth or backpressure behavior.

**Cost hypothesis.** Reader synchronization amortizes as `O(1/B)` per access,
while retained memory increases with retire rate and oldest protected lifetime.
For a simple global-epoch scheme, one stalled guard may prevent reclamation
across unrelated records; smaller protection domains trade metadata for that
retention cost. Measure both sides.

**Novelty status.** Guard/session APIs, QSBR/RCU, hazard pointers, and epoch
reclamation are established. This is a necessary control to prevent attributing
a removed per-call guard cost to a new lookup algorithm. The research opening is
a formally sound protection-domain choice, not renaming pinning.

## 6. Verification obligations before weakening memory order

For every atomic variable, write its states, sole or competing writers,
modification order, publication edge, and lifetime responsibility. A useful table
has one row for the record root, record version, reservation owner, descriptor
decision, participant activity, and durable frontier. Do not merge these roles
because they happen to fit in the same word without reproving the resulting
state machine.

Required invariant set:

1. A reader never dereferences storage whose lifetime is unprotected.
2. Immutable payload initialization happens-before every dereference.
3. At most one incompatible prepared writer owns a record reservation.
4. A transaction decision changes once from undecided to committed or aborted.
5. The chosen publication event atomically changes the abstract write set.
6. A successful snapshot corresponds to one legal point in its call interval.
7. Committed read/write transactions admit a real-time-consistent serial order.
8. Reuse does not make an earlier observation indistinguishable from a later
   generation when correctness depends on intervening changes.
9. Every acknowledged durable transaction is recovered atomically, with the
   dependency closure required by the specified failure/replay semantics.

A release store followed by an acquire load only helps when the actual
reads-from/synchronizes-with conditions hold. Atomics on different addresses do
not acquire an implicit global order. A compiler barrier is not automatically a
hardware barrier; a CPU fence is not a persistence operation [R1].

Use an exhaustive small-state interleaving model for abstract state/commit
logic, and a Rust weak-memory checker for the exact atomics. They test different
properties. Loom's own documentation states that its implementation is not the
full C11 model [R14]; passing a bounded Loom test is evidence, not a universal
formal proof. Also inspect the actual generated target instructions and test on
weakly ordered hardware when available. An x86-only result must remain labeled
as such.

## 7. Minimal experimental matrix and recoverable next actions

Measure at least four distinct workloads: independent record reads, independent
record mutations, true hot-key contention, and overlapping multi-record
transactions. Add a fixed read-only transaction and the CE5 three-transaction
history. Vary read/write footprint separately from thread count. Pre-resolved
handles and hash lookups are separate comparisons, since removing hashing is
not a concurrency improvement.

Report successful operations/second, retries/abort rate, P50/P95/P99/P99.9,
per-thread fairness, CPU use, resident and retired memory, allocation counts,
and available coherence/cache counters. Native-type tests should include scalar
and non-`Copy` immutable payloads. Durability-disabled, buffered, and synchronous
durable modes are different result groups.

Recommended next actions, in order:

1. Freeze the actual repository baseline and its stated semantics; enumerate
   every shared write in current read, mutation, transaction, and guard paths.
2. Encode CE1–CE9 as small counterexample models where they apply. Preserve the
   exact failing schedule and assumptions, rather than a large trace dump.
3. Establish candidate A and the existing baseline as cost controls on identical
   native operations. This does not require a general engine rewrite.
4. Model candidate B first in a fixed, never-reused arena. Prove only that
   restricted state machine, then introduce reuse as a separate proof step.
5. Reject any old-value transaction path that admits CE5. If a repaired path
   remains promising, count its read-set reservation or validation cost openly.
6. Explore candidate C only after the live serialization rule is fixed; preserve
   small crash schedules and log fragments sufficient to reproduce each result.
7. Use an independent reviewer who did not author the algorithm to challenge the
   proof assumptions, counterexamples, semantic equivalence, and novelty map.

This first round supports a concrete conclusion: several apparently free
optimizations merely move synchronization into reclamation, validation, or
durability, and the naive old-value descriptor/OCC combination is incorrect.
It does not support a claim of surpassing leading implementations or inventing
a new general concurrency algorithm.

## References

All references below were consulted in this independent round on 2026-11-29.
Explanations and counterexample schedules above are this report's derivations
unless explicitly attributed; they are not copied proofs from those sources.

- **R1.** Rust standard library, atomic memory model, ordering, and fences:
  <https://doc.rust-lang.org/std/sync/atomic/>,
  <https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html>,
  <https://doc.rust-lang.org/std/sync/atomic/fn.fence.html>.
- **R2.** Attiya et al., *Laws of Order: Expensive Synchronization in Concurrent
  Algorithms Cannot be Eliminated*, POPL 2011. Author/lab publication page:
  <https://www.sri.inf.ethz.ch/publications/attiya2011laws>.
- **R3.** Attiya, Hillel, Milani, *Inherent Limitations on Disjoint-Access Parallel
  Implementations of Transactional Memory*. Author-hosted paper:
  <https://hagit.net.technion.ac.il/files/2015/09/AHM-DAP.pdf>.
- **R4.** Tu et al., *Speedy Transactions in Multicore In-Memory Databases*,
  SOSP 2013. <https://read.seas.harvard.edu/~kohler/pubs/tu13speedy.pdf>.
- **R5.** Harris, Fraser, Pratt, *A Practical Multi-word Compare-and-Swap
  Operation*, DISC 2002. Microsoft Research publication page:
  <https://www.microsoft.com/en-us/research/publication/a-practical-multi-word-compare-and-swap-operation/>.
- **R6.** Guerraoui, Kogan, Marathe, Zablotchi, *Efficient Multi-Word Compare and
  Swap*, DISC 2020. <https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.DISC.2020.4>.
- **R7.** Linux kernel RCU documentation:
  <https://www.kernel.org/doc/html/latest/RCU/whatisRCU.html>,
  <https://cdn.kernel.org/doc/html/latest/RCU/Design/Requirements/Requirements.html>.
- **R8.** Sheffi, Petrank, *The ERA Theorem for Safe Memory Reclamation*, 2022.
  <https://arxiv.org/abs/2211.04351>.
- **R9.** Michael, *Hazard Pointers: Safe Memory Reclamation for Lock-Free
  Objects*, IEEE TPDS 2004. IBM Research publication page:
  <https://research.ibm.com/publications/hazard-pointers-safe-memory-reclamation-for-lock-free-objects>.
- **R10.** Matveev, Shavit, Felber, Marlier, *Read-Log-Update*, SOSP 2015.
  <https://sigops.org/s/conferences/sosp/2015/current/2015-Monterey/077-matveev-online.pdf>.
- **R11.** Yu et al., *TicToc: Time Traveling Optimistic Concurrency Control*,
  SIGMOD 2016. <https://db.cs.cmu.edu/papers/2016/yu-sigmod2016.pdf>.
- **R12.** Zheng et al., *Fast Databases with Fast Durability and Recovery Through
  Multicore Parallelism*, OSDI 2014.
  <https://www.usenix.org/conference/osdi14/technical-sessions/presentation/zheng_wenting>.
- **R13.** Xia et al., *Taurus: Lightweight Parallel Logging for In-Memory
  Database Management Systems*, PVLDB 14(2).
  <https://db.cs.cmu.edu/papers/2020/p189-xia.pdf>.
- **R14.** Loom project documentation, limitations:
  <https://github.com/tokio-rs/loom/blob/master/README.md>.
