# Hardware-facing prior art and experimental contract

Date: 2026-11-29. Independent hardware/prior-art review for the fourth round.
Inherited source: `35379f847c97405391c0cd38ada2b287a19476a8`, especially
`research/local-residual-publication/{prototype/src/seal.rs,theory/LOCAL_SEAL.md}`.
This document proposes tests and a representation reduction. It contains no
new benchmark results and does not claim a world-first algorithm.

## 1. What the inherited prototype actually promises

The scalar Rust type has one writer, a fixed visible row set, `u16` values,
`AtomicU64` cells, sequentially consistent shared accesses, and a checked finite
31-bit generation budget. It implements point replacement and point reads.
The reader's two collections justify a coherent incident-row snapshot. A read
may retry; its progress is not wait-free. A stalled writer can leave a valid
old logical state. Dropping an incomplete `Repair` finishes the replacement;
that is not an abort-on-panic transaction contract.

The fixed-group extension in the parent is mathematical/finite-checker
evidence, not an accepted Rust group implementation. A scalar implementation
cannot be described as providing arbitrary transactions because the group
proof exists. Stable native borrowing, reclamation, dynamic layouts, competing
writers, finite-generation reuse and durable recovery remain separate proofs.

For this scalar contract the first fair comparator is a direct atomic value.
The original tree representation gives readers several incident loads and
writers a root path; those costs are representation choices, not established
lower bounds for a point register.

## 2. Primary sources checked

### Rust and LLVM memory semantics

The [Rust atomic module](https://doc.rust-lang.org/std/sync/atomic/) specifies
C++20-style atomics without consume ordering. Concurrent conflicting accesses
with a non-atomic participant are data races unless synchronized. Differently
sized, partially overlapping conflicting atomics are also restricted. Thus an
ordinary-data `unsafe` seqlock is not made sound by checking a version afterward;
the payload must use a valid atomic access representation or another proved
protection mechanism. Address dependency is not a portable Rust substitute for
the required ordering.

The [LLVM Atomic Instructions and Concurrency Guide](https://www.llvm.org/docs/Atomics.html),
section **Atomics and Codegen**, describes x86 atomic loads as MOV, SC stores as
XCHG, and other stores as MOV. This is a reason to inspect the exact emitted
Rust 1.100.0 assembly, not a promise of a fixed cycle cost. A source-level
`store(SeqCst)` can require a hardware read-modify-write instruction even when
the algorithm counts zero explicit CAS/RMW calls. Equal x86 opcodes for two
load orderings do not establish equal compiler transformations or a portable
weak-memory proof. The guide also notes that atomic accesses cannot simply be
combined into an ordinary memcpy/memset.

The [Intel architecture manual index](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html)
is the primary architectural source for the XCHG/LOCK rules, atomic access
guarantees, memory ordering and the distinction between ordinary cache
coherence and architectural ordering. This review verified the index and
document organization, not every instruction page in the current PDFs. No
processor-specific latency number is imported from it here. A 64-byte layout
is an experimental target to confirm on the execution host, not an assertion
that an entire cache line is atomically updated.

### Cache-line contention measurements

The Linux [false-sharing documentation](https://kernel.org/doc/html/v6.5/kernel-hacking/false-sharing.html)
and the kernel's [perf-c2c documentation](https://kernel.googlesource.com/pub/scm/linux/kernel/git/stable/linux-stable/+/master/tools/perf/Documentation/perf-c2c.txt)
describe locating shared-line contention and associating samples with offsets
and accesses. `perf c2c` depends on hardware/kernel sampling support. HITM is
not synonymous with all coherence traffic, and a count of cache lines in source
code is not a measurement of transfers. Where counters are denied or absent,
report that limitation and retain wall-clock timing, instruction inspection
and exact layout separately.

### Sequence counters

The Linux [sequence-counter documentation](https://www.kernel.org/doc/html/latest/locking/seqlock.html)
describes begin/end validation, external writer serialization, retries, and
the effect of a paused writer. Its ordinary mechanism cannot protect a pointer
that a writer may invalidate while a reader follows it. Latch counters use two
copies. These are pertinent baselines, but kernel access rules cannot be copied
unchanged into Rust. For the current finite scalar experiment, a sequence
counter with entirely atomic payload words is a straightforward sound
comparison; its exact ordering must still be justified. A seqcount-only
implementation does not supply native lifetime protection.

### ArcSwap: an applicable native-snapshot comparator

The [ArcSwap performance documentation](https://docs.rs/arc-swap/latest/arc_swap/docs/performance/)
and [DefaultStrategy contract](https://docs.rs/arc-swap/latest/arc_swap/strategy/type.DefaultStrategy.html)
describe a read-focused, reference-counted publication mechanism with a bounded
number of fast borrowing slots and a fallback. Its published timing examples
are not results for this host. `load` and `load_full` have different retention
and reference-count costs; record which is used.

The current GitHub master was resolved through the connector to release commit
[`c88f8bfad9e013fad3fd6e2bba26ac6b975edb55`](https://github.com/vorner/arc-swap/commit/c88f8bfad9e013fad3fd6e2bba26ac6b975edb55)
(`Release 1.9.5`). Inspection of
[`Cargo.toml`](https://github.com/vorner/arc-swap/blob/c88f8bfad9e013fad3fd6e2bba26ac6b975edb55/Cargo.toml)
confirms the version. The public
[`src/lib.rs`](https://github.com/vorner/arc-swap/blob/c88f8bfad9e013fad3fd6e2bba26ac6b975edb55/src/lib.rs)
implements `load_full` through guard conversion, and `store` through `swap`;
the latter performs a SeqCst pointer swap and pays reader protection costs.
Inspection of
[`src/strategy/hybrid.rs`](https://github.com/vorner/arc-swap/blob/c88f8bfad9e013fad3fd6e2bba26ac6b975edb55/src/strategy/hybrid.rs)
shows pointer sampling, reader debt registration and confirming sampling, with
explicit attention to ABA/provenance. Its native lease costs are real work
that the scalar Local Seal does not yet perform. A comparison must either add
equivalent lifetime semantics to Local Seal or label the broader contract.
Before a run, lock the actually built crate version and checksum in Cargo.lock;
a documentation version or this source audit does not prove which crate was
compiled.

### Left-right and epoch reclamation

[left-right 0.11.8](https://docs.rs/left-right/0.11.8/left_right/) keeps two data
copies, records operations and replays them. Visibility occurs at publication,
not at enqueue. Publication can wait for existing readers; a retained guard
therefore belongs in the writer latency and memory-pressure experiment.
Operation replay also differs from an unrestricted `FnOnce` request. Compare
only prepared deterministic assignments unless a separate exactly-once
staging layer is included. A throughput count of appended but unpublished
operations is not a count of visible commits.

The Linux [RCU overview](https://www.kernel.org/doc/html/latest/RCU/whatisRCU.html)
separates removal from reclamation and explains why reclamation must wait for
relevant prior readers. The
[Crossbeam epoch documentation](https://docs.rs/crossbeam-epoch/latest/crossbeam_epoch/)
likewise requires pinning before protected pointer access and defers destruction
while references may survive. These sources motivate a paid lifetime protocol;
they do not prove that Local Seal inherits one by publishing a scalar handle.

### Multiword CAS

Guerraoui, Kogan, Marathe and Zablotchi,
[*Efficient Multi-Word Compare and Swap*, DISC 2020](https://drops.dagstuhl.de/storage/00lipics/lipics-vol179-disc2020/LIPIcs.DISC.2020.4/LIPIcs.DISC.2020.4.pdf),
Sections 2–6, provides a `k+1`-CAS uncontended construction with delayed cleanup
and a persistent-memory extension. Theorem 4 is existential over executions of
lock-free, disjoint-access-parallel `k`-CAS with more than `k` processes. It is
not a per-operation bound on single-writer unconditional assignments or coded
uniform-delta updates. The paper explicitly discusses the read-indirection
tradeoff of retained descriptors. It is a conceptual benchmark for stronger
transactions, not evidence that a small Local Seal prototype beats a leading
MCAS implementation. Its persistent-memory fences are not interchangeable
with filesystem `fsync` durability.

## 3. Representation reduction: eliminate a gratuitous tree path

This is a deduction from the inherited Local Seal theorem, not an independently
invented algebraic identity.

The binary tree bounded the degree of every vertex. The root is now hidden and
never read. Therefore a high-degree hidden center is permitted: a star with
one visible leaf per row makes every visible point depend on one edge. A
single replacement then needs one store. With no group operation, this
collapses to a direct atomic register; the extra residual fields buy nothing
for that contract. This observation identifies the old path cost as avoidable
without rejecting the local-publication theorem.

For a fixed group of `k` rows add one common cell. The observed representation
is

```
A = [ I_k | 1_k ],        x_i = c_i XOR g.
```

Every reader observes exactly its correction cell and the group cell. The
omitted hidden-center term balances the full incidence interpretation but is
not stored as a queryable object. Apply the parent's packed base/delta/tag/seal
cell grammar to both types of cell.

For a prepared request with logical delta vector `delta`, choose nonzero
`epsilon` and install

```
q_i = delta_i XOR epsilon,       q_group = epsilon.
```

Install the nonzero correction cells unsealed first; seal the group cell last.
Every changed row observes the final cell, so the parent's coverage theorem
applies. A point-only replacement can instead seal its own correction cell
directly. Older group terms remain valid committed terms and are folded when
their cell is next touched. A nonzero common delta uses only the group store.

Within the nonzero-group-final grammar, the exact store count is

```
C(epsilon) = 1 + k - count(delta_i == epsilon).
```

A most frequent nonzero delta minimizes that count. A zero request is a no-op;
a request changing only one member may use the scalar special case rather
than forcing a group publication. These admitted cases, the current completed
operand reads, mode computation, generation ownership and snapshot collection
must appear in the API and cost accounting. This formula alone does not prove
a usable multiwriter transaction implementation.

The point reader can use a four-load double collection under SC/no-wrap. A
coherent multirow read needs validation of its complete union footprint, not
independent successful point reads. Whether the new layout wins on hardware is
a testable hypothesis. The potential contribution remains the local seal's
complete publication rule and its evolution, not the identity basis, star
graph, XOR factoring, redundant column or mode calculation themselves.

### Physical layout variants

For `k=5`, six 8-byte cells occupy 48 bytes before alignment/padding. A
64-byte-aligned group can therefore fit in one target cache line. Compare at
least these layouts:

1. Compact aligned group: group cell and corrections together. It minimizes
   lines per point read and may keep several writer stores on an owned line.
2. Isolated group cell plus compact corrections. It separates group-only and
   single-member traffic but requires a second line for readers.
3. Padded corrections. It diagnoses false sharing at a deliberately higher
   footprint; it is not automatically the recommended representation.

A compact line does not imply one ownership transfer per update: readers can
reacquire it between writer stores. Conversely, several stores while the writer
already owns a line need not cause several transfers. Count transfers when
possible; otherwise call the line-support count a structural predictor.

## 4. Falsifiable early performance hypotheses

| Hypothesis | Matched intervention | Evidence that would falsify the proposed mechanism |
|---|---|---|
| H1: generic diagnostic state-machine overhead matters | Parent SC code versus straight-line SC decoding with identical cells/operations | Emitted code and timing unchanged after eliminating diagnostic state |
| H2: degree-one reads need no validation | One packed load versus parent's two loads on the same leaf workload | No repeatable gain, or instruction inspection shows validation was already removed |
| H3: path stores dominate scalar replacement | Binary-tree SC versus star/direct SC with same values and requests | Costs fail to track path depth after cache/trace control |
| H4: compact fixed groups reduce access cost | Same star-group protocol and trace under the three layouts | No repeatable timing improvement or a countervailing contention increase |
| H5: correlated deltas reduce physical publication work | Uniform, mode-heavy and independent deltas with the same group API | Preparation/validation/retries consume the eliminated store savings |
| H6: reduced stores reduce ownership traffic | Same group workload with actual supported coherence counters | Stores fall while transfers, retries or tail latency rise |
| H7: a native lifetime scheme remains competitive | Equal `&T`/guard lifetime, updates, drops and retained-reader pressure | Guard/retirement cost dominates scalar gains or retention becomes unbounded |

SC-to-Release substitution is **not** an accepted intervention under H1–H7.
It is a separate correctness candidate. Atomic instruction microbenchmarks may
measure both orderings, but the relaxed variant must not be reported as a
correct Local Seal algorithm until a new memory-model proof and checker cover
it. An x86 stress run cannot discharge that proof.

## 5. Semantic comparison matrix

| Comparator | Apples-to-apples workload | Costs/limitations to retain |
|---|---|---|
| `AtomicU16` and equal-width `AtomicU64` | Single `u16` point reads/replacements, one writer | Width/density differ; record both, match ordering for the primary result |
| Packed `AtomicU64` | Atomic assignment/snapshot of up to four `u16` fields | Must include it for a fitting group; concurrent read-modify-write needs its own CAS/ownership rule |
| Per-group `Mutex` | Arbitrary atomic fixed-group assignment/read | Stage request creation fairly; retain lock acquisition and poisoning/panic policy |
| Per-group `RwLock` | Same group API with concurrent read guards | Read-side synchronization, writer waiting and guard lifetime are charged |
| Atomic-payload sequence counter | Same fixed scalar group, serialized writer | Counter stores, payload stores, retries, wrap policy, stalled-writer cost; no unprotected native pointers |
| ArcSwap immutable group | Atomic immutable group snapshot/native retained guard | Allocation, reference/debt work, dereference and destruction included or explicitly separated |
| Left-right | Prepared deterministic group assignment and immediate publication | Both copies, replay, reader epochs and publication waiting included |
| General MCAS | Conditional overlapping multiwriter transaction with stated progress | Stronger contract; do not rank from scalar Local Seal numbers |

For five `u16` fields the logical width is 80 bits and does not fit an
`AtomicU64`. That does not prove that the machine lacks a useful wider atomic
primitive: inspect compiler/target support and implementation before deciding
whether to include an `AtomicU128`/CMPXCHG16B baseline. A plain SIMD load/store
is not by itself an atomic multiword snapshot.

Equal initialized datasets and request traces are necessary but insufficient.
Match commit visibility, returned point versus full snapshot, conditional versus
unconditional writes, number of writers, reader lifetime, panic behavior and
durability. When a baseline supplies a stronger contract, label it rather than
silently crediting the weaker candidate with those capabilities.

## 6. Minimal experiment matrix and reporting rules

Use exact Rust 1.100.0, Edition 2024 and a frozen Cargo.lock. Save `rustc -Vv`,
target features, optimization flags, executable hash, OS/kernel and observed
CPU/cache/topology/cgroup details. Separate diagnostic counter builds from
uninstrumented timing. Inspect representative point-read, group-read and write
assembly; a non-inlined test wrapper is acceptable when its call overhead is
not confused with the inlined production path.

Use small bounded sweeps first. A proposed sequence is:

| Axis | Early values | Reason |
|---|---|---|
| Structure size | Tiny/L1-resident, several cache lines, larger than available private cache | Distinguishes arithmetic from access cost; report actual footprint |
| Point class | Leaf, internal, root-adjacent, uniform | Parent's different degree/path costs must not be averaged away |
| Access locality | Single hot row/group, disjoint groups, uniform, concentrated hot set | Separates true sharing, unrelated physical sharing and cold access |
| Readers/writers | 1/0, 1/1, 2/1, 4/1; then independently owned writers | Keep writer activity constant or report it explicitly |
| Group delta | All equal, high-frequency nonzero mode, independent values, single-member, no-op | Shows where algebraic compression helps and where preparation dominates |
| Publication/read type | Point read; complete group snapshot | These are distinct operations |
| Lifetime | Short read, held guard, paused acquisition, permanently held guard | Exposes acquisition gaps and retention costs |

Pre-generate requests for a kernel-only experiment. In a second end-to-end
experiment include request preparation/selection and allocations equally.
If the writer rate differs across variants, read throughput is under different
interference; report reader and writer throughput together and add a fixed
publication-rate comparison. A writer that finishes early turns remaining
reads into a read-only benchmark. Avoid that interpretation by synchronizing
start/end and recording active intervals.

Pinning is useful only if supported and recorded. Virtual CPUs do not establish
distinct physical cores or NUMA nodes. This environment was reported by the
root researcher as a hypervisor with nine exposed vCPUs; until physical topology
is verified, results are virtualized exploratory measurements.

For timing retain operation count, elapsed wall time, ns/op, read/write rates,
per-thread counts, retry totals/maxima and individual repeated-run results.
An elapsed/count average is not P95. Sample actual latency separately with the
sampling method, clock cost and sample count recorded; report P50/P95/P99/P99.9
only when enough real samples support them. Timer overhead and pauses can
dominate tiny operations, so give the unadjusted values and explain the setup.
Do not manufacture per-operation tails from batch averages. Measure empty-loop
or instrumentation controls as diagnostics, without silently subtracting them
from the principal result.

For memory use record live object bytes, retired bytes, allocations/frees,
resident and proportional-set measurements when available, and recovery after
the paused reader resumes. For optional hardware counters use only events the
host actually supplies; distinguish instructions/cycles/cache misses from
coherence-specific evidence. Retain a compact result summary plus exact
commands, seeds and hashes; do not store large perf recordings in the repo.

## 7. Adversarial checks that belong before scaling

1. Pause a reader after its first sample, after its scalar handle is decoded,
   and after the lifetime grant but before the first dereference. Continue
   updates, then resume. These are different safety boundaries.
2. Use deliberately tiny generation fields in a model. Keep the parent's wrap
   counterexample. A reset requires an observation/quiescence rule, not merely
   a large practical counter or equal wrapped fields.
3. Exercise two writers on the same row/group with stale prepared operands.
   A lock around writer admission is a valid measured baseline, but must not be
   relabeled an unrestricted lock-free construction.
4. Panic before first shared install, after a correction install and just before
   final seal. Distinguish the parent's commit-on-drop policy from no-publication
   on failed request. Destructors and user callbacks may introduce additional
   panic boundaries.
5. Keep old native values alive while replacing their slots and applying memory
   pressure. An exact scalar handle is not proof that its referent remains live.
6. Crash-inject before and after log synchronization and publication. Define
   whether replay of a durable but unobserved operation is allowed and how the
   recovery prefix is chosen. Never let a durable-mode reader observe a seal
   whose required stable record is absent.

## 8. Interpretation gate

The next valid outcome can be a faster finite construction, a negative timing
result identifying a concrete bottleneck, or a counterexample that demands a
different representation. A store-count reduction is mathematical evidence.
A reproducible timing reduction on this host is hardware evidence with a
declared scope. A general engine or comparative performance conclusion needs
matching lifetimes, contention, dynamic layout and durability semantics and
independent review. None of these evidence categories can substitute for the
others.

## 9. Independent harness review during implementation

This review was performed before timing runs and was reported to the root
researcher. It is a source audit, not an independent reproduction of results.

- The initial uniform-index multiplier `0x9e3779b9` had gcd 3 with 4,095 and
  65,535, so it visited only a third of those row sets. The harness was changed
  to multiplier 104,729, coprime to all three tested sizes. Full traversal is
  still a deterministic permutation, not an IID-random access process.
- The initial purported independent group values were odd multiples of one
  `u16`; the vector thus had only one 16-bit input. The harness was changed to
  per-member deterministic mixing and labeled `mixed`. Its distribution and
  delta-mode frequency must be recorded before making a workload-general claim.
- A dependent stride-1,009 address chain and an independent sequential scan
  confound dependency with locality/prefetch. The recommended control uses the
  same stride/address sequence without the loaded-value dependency, or labels
  the two distinct access patterns explicitly.
- Concurrent timing uses separately recorded elapsed times after a common
  barrier and takes the maximum reader duration for aggregate throughput. This
  is an exploratory estimate, not a perfectly shared wall-clock interval.
  Reader rates are under each variant's own writer throughput and must be read
  alongside that throughput. Sample counts and timer overhead constrain tails.
- `ArcSwap::load`/`load_full` and borrowed/owned `RwLock` accesses have different
  guard/retention behavior. Keep those variants distinct in interpretation.
- The compact tree's SC variant uses relaxed loads on the exclusive writer's
  own data while preserving SC publication/reader operations. It should not be
  described as retaining SC on every shared access of the diagnostic parent.

The actually downloaded `arc-swap` dependency is now locked to 1.9.5 in the
prototype Cargo.lock with checksum
`84a22b5d51209f6de83d37a0b33d320acb8da88823e42a94c075140708f032a5`.
This records implementation selection, not a performance assertion.
