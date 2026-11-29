# Frozen first-round audit for mathematical-physics research

Audit date: 2026-11-29 (Asia/Shanghai). This is a source-and-evidence audit,
not a new benchmark, formal proof, originality certification, or claim that
the first-round prototypes should be merged.

## 1. Independence and exact inputs

Only the following frozen commits were read with `git show` / `git ls-tree`.
No newer research branch, concurrent second-round Issue, or other researcher's
working directory was consulted. Documents called `ROUND2.md` or
`SECOND_ROUND.md` **inside these frozen first-round commits** describe iterations
of those first-round studies; they are not this new independent round.

| Role | Frozen commit | Primary entry |
| --- | --- | --- |
| Production Baseline | `306d40af3cbf2fa591ddc7735064078ce2000903` | [semantics](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/semantics.md), [design](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/design.md) |
| Concurrency, Issue #2 | `176f2823da04b5c55d5f4d38bcc2077657a9303b` | [STATUS](https://github.com/nazozero/nazo-state/blob/176f2823da04b5c55d5f4d38bcc2077657a9303b/research/concurrency/STATUS.md), [claim review](https://github.com/nazozero/nazo-state/blob/176f2823da04b5c55d5f4d38bcc2077657a9303b/research/concurrency/claim-review.md) |
| Data layout, Issue #3 | `5fc11dd75f7d51daad150d85bee7c238cb87e671` | [README](https://github.com/nazozero/nazo-state/blob/5fc11dd75f7d51daad150d85bee7c238cb87e671/research/data-layout/README.md), [STATUS](https://github.com/nazozero/nazo-state/blob/5fc11dd75f7d51daad150d85bee7c238cb87e671/research/data-layout/STATUS.md) |
| Independent models, Issue #4 | `077272bbb76d34bf13019087d81b9240439d0a9b` | [RESUME](https://github.com/nazozero/nazo-state/blob/077272bbb76d34bf13019087d81b9240439d0a9b/research/independent-state-model/RESUME.md), [final confirmation](https://github.com/nazozero/nazo-state/blob/077272bbb76d34bf13019087d81b9240439d0a9b/research/independent-state-model/ROUND2.md) |
| Spacetime, Issue #5 | `9353124e2b9ad346e434d823a42eb5c6b073d64f` | [REPORT](https://github.com/nazozero/nazo-state/blob/9353124e2b9ad346e434d823a42eb5c6b073d64f/research/spacetime/REPORT.md), [model](https://github.com/nazozero/nazo-state/blob/9353124e2b9ad346e434d823a42eb5c6b073d64f/research/spacetime/model.md) |

All four reports explicitly leave the general originality/performance objective
open. None establishes a new general state engine beating the complete Baseline,
Kevy and Valkey under all equivalent semantics. This audit does not reopen their
completed timing matrices merely to seek a favorable result.

## 2. Baseline contract checked against implementation

Sources: [store.rs](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/store.rs),
[durable.rs](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/durable.rs),
[commit.rs](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/src/commit.rs),
and [implementation review](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/docs/review.md).

### Representation, lookup and borrowing

`Store<K,V,S>` uses a fixed power-of-two shard array, `parking_lot::RwLock`, and
`hashbrown::HashTable<Record<K,V>>`. Each record contains a cached full hash,
native key, native value and optional `Instant`. Default hashing is keyed
`RandomState`; equality still checks the full borrowed key. Shard selection
starts at hash bit 32 to avoid reusing the ordinary table's low indexing and
highest fingerprint bits. A new algorithm must not silently obtain a timing win
by weakening the untrusted-key model.

`read` and `PreparedRead::read` execute an `FnOnce(Option<&V>) -> R` callback
while a shard read lock protects the actual native value. No `Clone` or per-read
payload copy is required, and a reference cannot escape through `R`. Prepared
reads retain a shard reference, stable query reference and hash; they retain no
entry address or bucket index, so every call resolves the current entry after
growth/replacement/reinsertion. Their preparation and storage costs are not free.

`insert`, `insert_until`, and `remove` return the **owned previous live value**.
An arbitrary non-Clone value cannot be handed to a remover who may immediately
destroy or mutate it while an earlier reader can still use a borrow of the same
value. Epoch-delayed deallocation alone does not discharge this ownership
obligation. A reference-counted result, deferred token or lease API would change
the contract. Replaced or removed values on the successful paths are dropped
after protection is released; arbitrary unwind-path temporaries are not promised
the same destruction order.

### Mutations and transactions

Updates see an immutable entry and produce `Keep`, `Put` or `Delete`. The callback
runs **once**. Staged mutations do not publish before callback success; callback
panics apply none of those staged changes. Interior mutability, external side
effects and arbitrary panics/re-entry in `Hash`/`Eq`/destructors are outside this
rollback promise. A validation failure cannot transparently rerun an opaque
`FnOnce`, rebase its opaque return result, or undo external effects.

Transactions supply their entire fixed-size key array. Duplicate logical keys
are rejected before callback invocation. Hashes are computed once, shard IDs are
sorted/deduplicated, and write guards are acquired in increasing shard order.
Read-only transactions use those same write guards. Ordinary point operations
use the same protections, so they cannot bypass the transaction's publication.
The commit loop re-probes later keys because earlier insertions can grow a shared
table; carrying all old bucket indices through the loop would be unsound.

`Keep` for every key bypasses durable append. Only affected shards are held by an
ordinary transaction; there is no global transaction lock. A callback must not
re-enter the same store, and a stalled callback can keep affected operations
blocked. The implementation does not promise lock-freedom or starvation-freedom.

### Time and cleanup

An entry is live exactly when `observation_time < deadline`; the deadline itself
is exclusive. Expired entries are absent to reads, claim, update, removal and
transactions regardless of whether maintenance has reclaimed storage.

For ordinary reads and single-key mutations, `Record::live` observes `Instant`
**after acquiring protection**. Nonexpiring entries skip the clock. Transactions
sample one `Instant` after acquiring their complete lock set and use it for the
whole observation. An already admitted read callback may run beyond its deadline;
TTL does not revoke a live Rust reference in the middle of that callback.

There is a relevant distinction for maintenance: `sweep` samples its cutoff once
before iterating/acquiring shard locks. It removes records due at that cutoff,
after rechecking each shard under its write lock. Newly elapsed deadlines during
a wait can remain resident until a later sweep. Thus a sweep is not a promise to
drain all values expired by its return time, and its statistics do not define a
globally atomic snapshot. The public logical-visibility rule remains lock-time
observation for ordinary APIs.

Each table has one conservative `next_expiry <= every current finite deadline`.
Insert/shorten lowers it. Extension, deletion, or removal of TTL may leave it
early. A due sweep scans entries, removes only currently due records, recomputes
the minimum, unlocks, then drops the removed records. Renewal and sweep serialize
through the same write lock; there is no stale timer that can remove a renewal.

The budget is **shard positions**, not records, bytes or elapsed time. Actual
due-shard traversal is O(table capacity); `SweepStats.examined` adds resident
length and does not count empty bucket work. Repeated renewal already incurs
no accumulating per-renewal timer nodes in Baseline. A new comparison against an
unbounded event heap would be a weak control.

### Durability and recovery

`DurableStore` reuses table and lock paths. It encodes the complete staged operation
list as one framed checksummed WAL payload. Its pre-publication hook must append
and sync successfully **before values become visible to concurrent readers**, not
merely before the mutating caller receives success. A claim about recoverable
acknowledged writes that permits earlier unsynced visibility is not equivalent.

The caller-driven coordinator assigns checked, nonwrapping `u64` tickets under a
mutex. A leader takes the entire queued prefix, appends complete frames and syncs
them together. Followers return only when their own tickets are covered by the
completed prefix. Leadership is released after one batch; callers can enqueue
while I/O is active. Queued writers already retain their shard sets, hence writers
coexisting in a batch have disjoint protected sets; different RAM publication
order among them is safe for this implementation. One paused business callback
does not constitute evidence that a global background writer exists.

I/O failure poisons the durable handle; it must be reopened. Failure does not
guarantee the transaction is absent on disk. Serializer errors happen before
append. Complete corrupt records are rejected; only an incomplete final append
may be discarded. A stable directory lock is separate from the replaced WAL
inode. Checkpoints take all shards, encode the current live state, sync a temporary
file, rename it and sync the directory. This is a blocking whole-store checkpoint.

Persisted TTLs use absolute `SystemTime` deadlines. Reopening samples wall and
monotonic clocks, reconstructs future monotonic deadlines, and removes the key
for an expired Put so an older value cannot revive. A trustworthy restart wall
clock and the wall/monotonic sampling interval are part of the contract. In-memory
cleanup need not append deletion records because the recorded deadline supplies
logical absence during recovery. No metadata-only TTL update operation exists
in the production API; `Put` replaces a value and durable encoding includes it.

## 3. Previously rejected hypotheses and remaining scope

### Concurrency study

The [theory](https://github.com/nazozero/nazo-state/blob/176f2823da04b5c55d5f4d38bcc2077657a9303b/research/concurrency/theory.md)
and claim review preserve these counterexamples:

| Shortcut | Existing rejection |
| --- | --- |
| Acquire/Release alone provides a common multi-location order | Store-buffering and IRIW witnesses; independent readers can accept opposite snapshots with no global serialization. |
| Seqlock validation legalizes ordinary racing `V` reads | The data race occurs before validation; retry, volatile access or `UnsafeCell` do not legalize it. |
| Individually linearizable point reads compose into a transaction | Read one key before and another after a two-key publication; fractured pair. |
| Stable descriptor pointers prove stable logical values | A decision switches prepared→committed between member reads although pointers do not change. |
| Reading old values through prepared writers plus double-collect is sufficient | T1 reads old y/reserves x; T2 commits new y; T3 sees old x/new y; T1 publishes: dependency cycle T1→T2→T3→T1. |
| Independent write sets imply serializable transactions | Write skew from unprotected read dependencies. |
| Value/address equality proves no change | ABA, address reuse and counter wrap. |
| Independent WAL acknowledgments imply durable consistency | A durable dependent transaction can survive an unsynced predecessor. |
| TTL is irrelevant to snapshot validation | Crossing the common expiry instant fractures otherwise unchanged key observations. |

The accepted prototypes use **SC**, ordered footprint reservations and stamped
validation for permanent scalar cells. Packed cells have a 31-bit generation
budget, split cells a 63-bit stamp; exhaustion is rejected before the callback.
At one million advances/second, the packed budget lasts about 35.8 minutes.
Neither prototype handles generic owned values, dynamic keys, TTL, reclamation,
or durable publication. They are blocking and may retry reads.

The second matrix's stronger pair-lock controls removed a misleading broad write
advantage. At eight workers, packed/split rate ratios against the better pair
lock were 68.23/58.31 for pure hot reads, 2.03/1.275 for 95% reads, 0.228/0.210
for hot writes, and 0.508/0.358 for disjoint writes. These are old scoped results,
not new evidence or forecasts. The full 336-run dataset, finite history checks,
Loom limits, instruction inspection and independent agent review are retained.

Prior art explicitly covers Silo, MCAS/descriptors, atomic snapshots, RCU/hazard
pointers, Read-Log-Update, TicToc, SiloR and Taurus. Dependency certificates and
session-based lifetime amortization remain unimplemented questions in the frozen
study, not accepted inventions. Its next gates are native ownership and
stable-before-publication recovery evidence, rather than another scalar matrix.

### Data-layout study

Existing mechanisms include exact quotienting of bijective `u64` keys into
64-byte pages, fixed-partner vacancy borrowing with explicit owner information,
and rank/bitmap addressing of dense native payload vectors. The latter has O(m)
insertion/deletion moves in a page of m entries; average page occupancy is not a
worst-case per-page bound. Retained vector/overflow capacities and old+new resize
allocations are charged. None is a concurrent, TTL-aware or durable engine.

Its 1,368 trials separate dictionary tests from unchanged full-engine references.
The word-paired dependent-read signal survives every matched seed in one scoped
confirmation (202.505 vs 295.883 aggregate ns at 8,388,608 keys), while independent
hits lose (47.518 vs 35.262 ns). Those are trial means, not operation quantiles or
hardware-load latency. No PMU evidence proves cache-miss attribution. Active
footprint may fit within the reported cache even if total allocation does not.

The same final logical map after rotations retains more overflow: paired counts
8,827→32,198, unpaired 39,387→101,217 at 1,048,576 keys. Primary holes do not promote
old overflow automatically; no shrink is implemented. Rank's fresh space advantage
also reverses. First-fill occupancy formulas cannot discharge history-dependent
repair costs.

Existing formal-model outcomes are deliberately restricted:

- Metadata-free **and movement-free** origin encoding has a half-capacity bound
  under its fixed-region/canonical-hole/opaque-payload assumptions.
- A unique last-hole argument rules out another full-capacity zero-move case.
- A four-slot, three-residue K4 construction permits one old-record move; its
  151 layouts and 846 state/request transitions were exactly checked. This is a
  finite six-key universe using existing matching ideas, not a general algorithm.
- Local `(residue, slot)` decoding has a separate obstruction; whole-arrangement
  decoding is not thereby excluded.
- Leave-one-out permutation parity represents at most six of sixteen home-bit
  assignments at four slots and is refuted algebraically.
- Two bounded numerical searches timed out without a witness; they are not UNSAT
  proofs. The general zero-state/one-relocation question remains unresolved.

The source uses quotienting/rank/select/implicit dictionaries under their known
names. A physical or multiscale relabeling must not claim those mechanisms as new.

### Independent deadline-model study

The common model is fixed stable slots, exact integer deadlines and serialized
updates/collection. It omits arbitrary keys, native borrowing, concurrency,
monotonic wall-clock admission, transactions and persistence. Eleven final
controls include global/block scans, eager/lazy tournament summaries, eager/lazy
indexed heaps, a heap with dense rebuild, CoverageTree/BlockTree and stronger
occupancy-only/finite-active controls.

CoverageTree raises a conservative group bound after witnessing complete fresh
update coverage. Its elimination of some active deadline rereads is valid, but
the extra update work lost all three predeclared confirmation comparisons. Across
two matrices there are 3,036 timed aggregates. An occupancy-only tree explains
the sole earlier sparse-occupancy exception more cheaply. The final dense case
reads zero actual deadlines under Coverage yet loses to a simple scan; logical
read reduction is not total-cost improvement. Dense heap repair must be compared
with linear rebuilding, not just repeated logarithmic pops.

The [limits](https://github.com/nazozero/nazo-state/blob/077272bbb76d34bf13019087d81b9240439d0a9b/research/independent-state-model/LIMITS.md)
already derive exact-time knowledge, ownership, opaque-once-callback and deadline
information constraints. If extensions change only records and leave **all**
summary evidence unchanged, a zero-output cleanup may need every record probe:
all-extended versus all-but-one-extended histories are indistinguishable until
that record is read. This is not a lower bound on arbitrary constant-update
indexes with richer metadata.

The [horizon lemma](https://github.com/nazozero/nazo-state/blob/077272bbb76d34bf13019087d81b9240439d0a9b/research/independent-state-model/HORIZON_LIMIT.md)
likewise assumes the only group evidence is `(old horizon H, count of d_i<=H)`.
At a larger unknown-in-advance H', exact zero-output queries need W probes in
the worst case. An exact minimum in one word can answer every empty query with
zero probes, refuting a general small-summary lower-bound overstatement; its
maintenance cost must instead be charged. This distinction is important for any
new claimed “certificate” result.

### Spacetime study

The common observation-region notation `committed && born<=snapshot<retired &&
time<deadline && captured_generation==group_generation` is a specification, not
one efficient physical representation. Two independent product-order cuts can
select disjoint singleton sets, while prefixes of one total order are nested;
this refutes the exact single-prefix form only. Logs/derived views still need
materialized lookup indices and progress/recovery work.

The existing **spatial conservative-minimum hierarchy** already includes lazy
extension, earlier-deadline propagation, exact-record filtering and repair.
Its implementation uses unbounded HashMap cells; bounded-block formulas cannot
be claimed for it. A global minimum alone gives the no-due shortcut; a tree must
pay by improving discovery after that minimum becomes due. At one due record
the tree can help, but multiple due records, downward changes and stale minima
erase or reverse the advantage. First-round final source counted 13 million
tree summary assignments versus 2 million global-flat assignments for a million
globally decreasing deadlines over 4,096 cells. They are logical assignments,
not measured hardware stores/coherence messages.

The min-renewal adversary renews one minimum in each cell just before cleanup;
over 16 cycles every summary variant inspects 16n resident records and expires
none. A hierarchy does not eliminate leaf repair debt. A hash-concentration
adversary puts every record in one cell and restores a whole-cell scan.

Concurrent upward repair has an existing **SC** counterexample: bound=3,
cleaner computes 100, writer publishes deadline=5 and `atomic_min(3,5)` does not
change the bound, cleaner CAS(3,100) succeeds. No Release/Acquire tuning fixes
the missing logical change witness. Writer exclusion, an adequate generation/
dirty witness or another proved protocol is needed; this is not a theorem that
all CAS repairs are impossible.

Shared lifetime domains save updates only under a true shared-future-update
contract. Equal current deadlines are insufficient: later independent updates
need a split, override, movement or rebinding. Singleton domains can fuse the
extra record. Known generations/leases are not original. Epoch wrap can revive
old incarnations, and one immortal per page prevents whole-page reclamation
with bounded retention unless holes are reused or live objects move. Memory
expiry does not prove borrowed-reference safety; a durable renewal-only record
also needs its own replay proof.

The 1,150 retained trials include stronger controls and corrected heap tie
handling. Cross-round timings drifted; only within-final-round ratios are
admissible. The original final heap removes unnecessary key ordering among equal
deadlines. Reintroducing that overhead would weaken the reference unfairly.

## 4. Experimental evidence limits to carry forward

All four first-round studies report a virtualized Xeon Platinum 8573C environment
with nine exposed guest CPUs and about 9.7 GiB RAM. Affinity is recorded, but
exclusive physical cores, fixed frequency and independent NUMA topology were
not established. No PMU cache/coherence attribution or power-loss experiment was
performed. The current user's isolated-hardware requirement is stronger than
these first-round conditions. Old timings cannot be promoted into compliant
formal second-round performance results.

Finite random/exhaustive tests support specified models; they do not prove an
unbounded concurrent implementation. Finite-history checks are useful only with
negative controls and their exact clock/isolation models. First-round reviews
are independent **agent** reviews, not external academic novelty certification.
The first-round `rust-version` in the root manifest is 1.95 and benchmark manifest
is 1.97; these are minima, not evidence of the compiler actually used. Reported
research toolchains were Rust 1.100.0, commit
`0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5. Reverify actual binaries.

Important interpretation traps already documented:

- Closed-loop service quantiles are not independently paced arrival tails.
- Sampled P99 values need sample counts; medians of trial quantiles are not a
  pooled operation distribution. Short trials do not establish stable extremes.
- Logical summary reads/writes are not CPU instructions, cache misses or bytes.
- Total allocated bytes, container capacity, RSS/PSS and retained native payloads
  answer different questions and must not be mixed.
- Final drainage and eventual repair belong in lifecycle cost. Cheap updates
  before an uncharged cleanup are incomplete evidence.
- Local traffic/loopback differences are not new dictionary algorithms.
- Process termination tests do not emulate power interruption or controller cache
  loss; correctness remains conditional on documented sync behavior.

## 5. Reusable sources, without reusing conclusions as new results

The Baseline [benchmark workspace](https://github.com/nazozero/nazo-state/blob/306d40af3cbf2fa591ddc7735064078ce2000903/benchmarks/README.md)
pins Kevy Embedded 7.0.0 and uses Valkey 9.2.1. Retained Valkey archive SHA-256 is
`fec5d34ac6f5c7f35cddcaae368734d8a789f1af2f7c29853e790f093d848d71`;
its C build uses default jemalloc, `BUILD_TLS=no`. Rust engines and harness should
be rebuilt with exact 1.100.0; “same Rust toolchain” does not apply to Valkey's C
compiler, whose version/options also need recording.

Reusable files include `benchmarks/src/backend.rs`, `runner.rs`, `resources.rs`,
`resp.rs`, and scripts `study.py`, `run_matrix.py`, `report.py`, `full_study.sh`,
`group_commit_ab.py`. They preserve source/binary/script identities and per-run
aggregates. The source-only serial-sync baseline supports a same-harness group
commit comparison. It must not be confused with the current grouped Baseline.

Comparators' contracts are explicit:

- Borrowed byte reads use Kevy's `get_with`; owned-copy reads are a separate case.
- Both embedded writes own fresh payload copies where required. Prepared-query
  results remain separate from ordinary queries.
- `churn` is GETDEL then TTL SET, not an atomic transaction. `nx` counts successful
  claims and rejected claims separately; one successful claim includes release.
- Integer transaction comparisons cover successful valid-integer paths only.
  Kevy uses `atomic()` only with one shard and `atomic_all_shards` otherwise;
  Valkey uses a Lua script. General callback/error semantics are not equal, and
  durable cross-shard transaction comparisons are explicitly rejected until
  equivalent crash atomicity is established.
- TTL maintenance includes Nazo sweep, Kevy tick and expired-key queue draining
  for the configured state-only workload; the queue is not universally ignorable.
- Synchronous mode is Nazo synced journal, Kevy `AppendFsync::Always`, and Valkey
  AOF `appendfsync always` with `no-appendfsync-on-rewrite no`. EverySec/no-sync
  cannot substitute for the same durability contract.
- Valkey pipeline depth and I/O workers must be tuned/reported; pipeline one is
  not its inherent server capacity ceiling. Include server resources and client
  resources separately and together as appropriate.

Known algorithm controls in the frozen experiment workspace are hashbrown
0.17.2, parking_lot 0.13.0, Papaya 0.2.5 (with explicit `fast-barrier` policy),
and scc 3.9.3. Bare-map experiments are useful mechanism controls, not complete
state-engine equivalence. A new prototype requires its own fresh source freeze,
manifest and exact semantic matching rather than adopting old timing claims.

## 6. Carry-forward gate

Before a new mathematical-physics candidate is implemented, identify the
specific discrete transition/invariant it changes and the known technique it
improves upon. Reuse the counterexamples above, especially arbitrary native
ownership, opaque once-only callbacks, lost upward repair, false-minimum floods,
new-horizon indistinguishability, mixed transaction expiry and
sync-before-publication. A genuine new theorem must state the restricted model;
a genuine speed claim must repay all metadata, repair, lifetime and recovery
costs under that model. No candidate is proposed by this audit.
