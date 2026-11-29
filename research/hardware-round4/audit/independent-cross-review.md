# Independent cross-review of the new physical-cost constructions

Date: 2026-11-29 (Asia/Shanghai), Issue #32. Reviewer: the residual/encoding/
frontier subtask, independently reviewing the layout and local-seal subtasks.
This is internal independent review, not external peer review. The block
observability/direct-sum theory is the reviewer's own derivation and is not
covered by the author's independent-review claims. A separate static review by
the local-seal researcher is recorded in the final section below.

## 1. #26 safe-successor enumeration and the 40-byte counterexample

Read `scripts/check_layout_line_cost.py`, its receipt, the exact 79-state
`harness/src/layouts/family.rs`, and `harness/src/layouts/orbit.rs`.

The endpoint enumeration preserves complete finite key identity
`2*residue_class+home`, not only residue. Distinct exact keys may share a residue;
the normalization preserves their home bit and relative residue order. Both
the candidate before state and each after state must be in the lifted family.
Deleting the actual requested key makes a vacancy before moving survivors;
insertion places the new key only after the survivor moves. A changed survivor
is moved once. With at most two survivor displacements, the only closed move
cycle is a two-cycle, which the checker rejects. All remaining displacement
graphs can be executed into a vacancy in topological order.

An independent forward search was implemented in
`tools/verify_layout_successors_independent.py`. It does not import the producer
checker. Starting after the requested deletion (or before the requested
insertion), it enumerates every zero-, one- and two-step move of a surviving
exact key into a vacancy, then inserts when applicable. It compares the complete
reachable family endpoints and their minimum move counts with the endpoint
predicate. The result is exact agreement for all 273 finite concrete states,
1,704 requests and 2,364 candidate endpoints. The 79 visible rank patterns also
have unique exact-home decoders. The source-hashed receipt is
`evidence/layout-successors-independent.json`.

The strict example is correct:

```
before = [0,3,2,1], delete exact key 0
after deletion = [-1,3,2,1]
one move:  slot 3 -> slot 0       gives [1,3,2,-1]
two moves: slot 2 -> slot 0,
           slot 1 -> slot 2       gives [2,-1,3,1]
```

At declared slot width 40 bytes, 64-byte line width and offset zero:

| Slot | Inclusive bytes | Address lines |
|---|---|---|
| 0 | 0..39 | 0 |
| 1 | 40..79 | 0,1 |
| 2 | 80..119 | 1 |
| 3 | 120..159 | 1,2 |

The one-move endpoint changes slots 0,3, with full-slot envelope {0,1,2}.
The two-move endpoint changes slots 0,1,2, with envelope {0,1}. Both retain
every surviving exact key and its associated value. This proves that minimizing
survivor moves need not minimize a full-slot address envelope.

The 40-byte width is a **declared geometric fixture**. Actual Rust slot size
must be obtained from `size_of`, since niche layout can change the size of
`Option<Entry<V>>`. The envelope includes every byte of a changed slot and can
overestimate bytes actually loaded/stored by generated code. It is not a PMU
miss/RFO/invalidation count. The move count is not memcpy traffic. These limits
must accompany both the theorem and any emitted metric names.

Choosing any feasible successor in a closed family preserves closure by
induction; minimizing an instantaneous geometric cost only changes that choice.
Relative-rank lifting preserves slot indices and therefore the cost when the
same physical slot geometry is used. Neither fact establishes a long-horizon
optimum, cheap successor discovery, concurrency, or a general variable-key
engine. No omitted ≤2-move endpoint was found in the declared finite domain.

## 2. #25 nonzero gauge choices and the final seal's line

Read the pinned `FIXED_GROUP_CELL.md` and `LOCAL_SEAL.md`, and the new
`harness/src/seals/gauge.rs` and `group.rs`. For a fixed request and layout:

- `epsilon=0` is not an admitted final-group-cell seal. The optimizer returns
  only nonzero u16 values. If all candidate savings vanish, any nonzero value
  ties; choosing 1 is correct for XOR-word scalars.
- Any epsilon not occurring among cancelable odd-cut values yields zero savings.
  Searching those values plus the nonzero fallback therefore covers the entire
  finite nonzero scalar universe, not only the sample alphabet.
- A line containing the final seal is forced even if its tree corrections can
  be canceled. The optimizer suppresses its line saving, and direct support
  enumeration counts it exactly once.
- A p=0 nonzero correction forces its line. Other p=0 zero corrections have no
  effect. A line with several p=1 coordinates can be canceled only when all their
  q0 values agree with the same nonzero epsilon. A zero common value cannot be
  used as the seal; mixed values force at least one correction write.
- Scalar-store savings and written-line savings may be added with fixed
  nonnegative weights. The beta callback must implement the declared stable
  weight function, not an uncharged state-dependent hardware oracle.

Independent direct-support enumeration in `verify_block_observability.py`
compares all epsilons in the two-bit test alphabet across every set partition
including the seal, for 205,746 parameter cases / 617,238 comparisons. It includes
cases outside the tree-realizable subset, which strengthens the support identity
check but does not add publication semantics. No mismatch was found.

The `Group` prototype explicitly stores six member leaves and the final seal
in the intended address classes. Fixed rows are complete and the decoder checks
the maximum generation, not an older seal. `apply` is a serial-writer primitive;
it does not enforce that callers choose globally fresh generations. Its caller
contract and bounded experiment budget must retain that requirement. The current
split-state test is useful evidence for intermediate logical values; it does
not extend the proof to multiple writers, tag reuse, native payload lifetime,
dynamic topology or weaker memory ordering.

## 3. Benchmark reading, with remaining limits

The common `measure` routine separates throughput and sampled-latency
invocations and does not subtract timer overhead. Allocation census has
thread-local counters and is explicitly a separate diagnostic pass. Parallel
workers use a common origin, private work counts and separate writer/reader
sample reporting; completion skew is exposed instead of pretending that all
workers remained active for the whole interval.

Those design choices avoid several obvious measurement errors. They do not
certify physical CPU exclusivity, instruction/cache-event availability, or a
stable interference-free run. This review does not substitute for root's
resource-admission result. The prototype must keep its own `semantics` field:
the layout update pair is two sequential dictionary operations; the marked
grow/insert/remove/shrink cycle is not an atomic transaction; scalar seal
publication is not native-value reclamation.

Setup and teardown are outside the shared hot-operation timer. This is visible
in the source and must remain so in reports; do not call its throughput interval
a complete lifecycle measurement. Current-state allocation growth inside an
operation remains charged. Comparison of prepared-support reads against
plan-plus-read, or a planner-only case against a full-key operation, is useful
only as an explicitly labeled decomposition.

No blocking correctness issue was found for the declared weighted-support
formulas or finite safe-successor endpoints. The subsequent measurement review
did find two issues requiring correction before the experiment matrix; they
and their resolution are recorded below. Source freezes and source-bound
receipts remain necessary.

## 4. Independent measurement review and corrections

Reviewed `tools/run.py`, `harness/src/{lib,pmu,allocations,resources,calibration}.rs`,
`harness/src/bin/bench.rs`, and `harness/src/seals/parallel.rs`. Corrections were
made by the root researcher, not this reviewer. Their frozen checkpoint is
[`a599a63b8284f3f243430e9f719d9fae6f72dfaf`](https://github.com/nazozero/nazo-state/commit/a599a63b8284f3f243430e9f719d9fae6f72dfaf).
The review below concerns that source; no performance run is attributed to
this review.

### R1. Reusing workload bits biased sampled latency

The first implementation selected a sample when the low bits of
`mix64(i XOR seed)` were zero. Layout lookup used that **same** hash and classified
`hash & 7 == 0` as a miss. Consequently every selected sample for a power-of-two
`sample_every >= 8` was a miss, even though the operation stream contains
approximately seven hits per miss. This is an exact conditional-selection
error, not merely sampling variance. Native/control key routing and parallel
readers also used those low bits; their selected keys occupied a restricted
residue class whenever the table size was a compatible power of two.

The correction uses a shared `sample_decision` function with the explicit
sampling domain salt `0xd6e8_feb8_6659_fd93`; both sequential and parallel
measurement paths call it. Workload generation remains unchanged. Domain
separation removes the identified algebraic coupling. It does not prove
statistical independence from every conceivable future workload function.
Keep the domain, seed and request count in a replayable manifest.

`sample_every=0` throughput and `sample_every=1` all-operation latency never
had this conditional selection defect. The root researcher reported that only
sample-zero smoke measurements existed before correction; the matrix and all
latency receipts were still unstarted. Thus no invalid latency receipt is
accepted or silently retained.

The independent deterministic script `tools/verify_sampling_domain.py` preserves
the old and new selector formulas, three declared workload seeds and a rate-64
trace, and compares observed hit/miss and key-residue coverage. It was executed
after the frozen matrix finished, and its source-hashed receipt is
`evidence/sampling-domain.json`. For 262,144 requests per seed, the old selector
samples 4,032 misses out of 4,032 selected requests; the new selector samples
511 misses out of 4,081, or 12.5214%, against a whole-stream miss rate of
12.4870%. Key low-six-bit coverage changes from one residue to all 64.

The adjacent seeds permute the same aligned 2^18 input set, so the repeated
histograms are expected and are not three independent statistical samples.
This is deterministic selector replay, not Rust execution or a performance
measurement. The receipt retains those distinctions explicitly.

### R2. A current source manifest did not bind a skipped build

The first runner accepted `--skip-build`, then recorded current source hashes
beside the existing binary's hash without verifying that the latter was built
from the former. A stale binary could therefore receive an apparently complete
but mismatched source manifest. Recording both hashes alone does not establish
their correspondence.

The correction removes this shortcut, always runs the declared
`cargo +1.100.0 build --release --offline`, records its exact command, and checks
source hashes, binary hash, compiler and flags again after the matrix. A change
rejects the matrix as a fixed-source experiment. This closes the identified
workflow error without rebuilding between every row. The C1 matrix begins from
the frozen source above; later audit-document edits do not alter its harness.

### What was checked and what the observations mean

| Area | Finding at the corrected checkpoint | Necessary interpretation |
|---|---|---|
| Timer and quantiles | Throughput uses no per-operation timer; tails are separate, nearest-rank service samples. No timer subtraction. | Timer overhead remains in tails; these are closed-loop service times. One 100,000-sample tail pass supplies an empirical percentile, not an interference-free confidence claim. |
| Allocation census | TLS counters start before the operation loop and stop before the report vector is built. Runner census uses sample rate zero; sample-vector capacity, setup and report allocation occur outside the active census. | Counts are allocator calls/requested sizes. Realloc is a successful requested-size event, not a count of moved physical bytes or live allocation delta. Disabled hooks still exist in the common executable. |
| Seal workers | Samples/counter setup and requested, verified logical affinity precede the ready/go protocol. Origin is set before go; elapsed is the last completion from that common origin. | The go-release and per-worker counter startup are in the wall interval. Fixed budgets allow concurrency to decrease after the first completion. |
| Role aggregation | Reader samples are combined only with readers. Writer quantiles/completion are separate; writer and reader operation totals are retained. | Aggregate operations/second is the declared fixed-budget workload's completion rate, not a separately measured reader arrival rate or steady write/read ratio. |
| Atomic calibration | Per-worker affinity is checked; the outer interval includes barrier, inner measure preparation and joining. | It is a distinct calibration scope, not the seal common-origin interval. Packed stride alone does not show every worker's cell occupies the same line. |
| PMU aggregation | Per-thread groups are read with enabled/running times, without silent scaling. One missing worker invalidates the aggregate group. | Generic cache misses are not an identified cache level; sums of thread cycles are not elapsed wall cycles. No coherence/TLB event is invented. |
| Resource observations | RUSAGE_THREAD deltas bracket each measurement and are reported as bracket observations. | Report generation/PMU boundary work can fall inside the OS bracket; these counts are not exact attribution to an individual operation. |
| Native controls | Native values are non-Clone; the transaction holds one mutex across two updates; TTL observes the clock after protection. | The current TTL fixture sets future deadlines, so it measures eligible read clock cost, not expiry/renewal/reclamation coverage. |
| Formal admission | Runner records topology/affinity and PMU outcome, always refuses formal admission without independently verified physical reservation. Exploratory rows say `exploratory_unisolated`. | Logical CPU pinning establishes placement only. PMU unavailability stays null/error; absence of exclusive backing remains a recorded blocker. |

The hand-written FFI was compared against installed primary ABI headers on the
current 64-bit Linux environment: `/usr/include/linux/perf_event.h`,
`/usr/include/x86_64-linux-gnu/asm/unistd_64.h`,
`/usr/include/asm-generic/unistd.h`, and the glibc `bits/resource.h` /
`bits/types/struct_rusage.h` / `bits/types/struct_timeval.h` headers. The 64-byte
`perf_event_attr` prefix, disabled/exclude-kernel/exclude-hypervisor bits,
`PERF_FORMAT_GROUP` with enabled/running fields, group ioctl flags and
`RUSAGE_THREAD=1` match those declarations. The perf group buffer is exactly
three header u64s plus six values, and invalid/short reads are rejected. Owned
descriptors are closed once. No unsafe ABI defect was found for this actual
target. This source audit is not a claim that a permitted PMU event was measured,
nor a blanket certification of unexecuted target ABIs.

The remaining limitations above constrain interpretation; they do not require
an additional implementation before the declared exploratory matrix. This
review does not promote its results to physical exclusivity, a hardware causal
claim or a complete engine benchmark.

### Final status for the C1 measurement review

R1 and R2 are resolved in C1; neither supplies grounds to invalidate the
subsequent matrix. An independent read of the completed runner receipts found
519 rows: 405 throughput, 56 latency and 58 census. Every row is marked
`exploratory_unisolated`, and all 519 PMU groups are unavailable rather than
invented as zero counters. Every multiworker row reports the requested number
of affinity-verified workers. `integrity.json` records unchanged source and
binary hashes across the matrix and names the C1 source commit above. These
are consistency checks of the receipts, not new timed experiments or evidence
of physical exclusivity.

## 5. C2 seal specialization: scope and an equal-cost trap

Independently read the revised `group::fused_weighted` and `theory-seals.md` §6.
The specialization retains arbitrary six-u16 requests and the full forced-
nonzero parameter family for the fixed aligned group geometry. It is not a
special case accepting only the structured half of the benchmark trace.

The sufficient score is correct. The first physical line contains the internal
correction `d4 XOR d5` as well as the first four leaf corrections, so it can be
canceled only when the first four leaves agree at the chosen nonzero parameter
**and** the final pair agree. Each separate final-leaf line contributes its
one scalar saving and three line-weight points. The committing line is forced.
This gives the producer's score directly for every u16 tuple, without requiring
an enumeration of the value domain.

The candidate-dominance lemma is also correct. Equal nonzero final leaves score
at least eight, whereas every outside candidate scores at most seven. Distinct
final leaves disable the first line's bonus, and each nonzero final candidate
scores at least four against at most four for an outside candidate. Two zero
final leaves leave an ordinary nonzero mode over the first four; a possible
line bonus belongs to their only label and cannot change that winner.

This reviewer supplied a concrete interpretation risk before acceptance:
`[1,1,1,1,2,0]` gives epsilon 1 and 2 equal model cost, but their supports are
4 stores/4 lines and 7 stores/3 lines. Dropping the outside candidate therefore
need not preserve the work trace even while preserving optimal cost. A timing
gain could then combine selection and changed writes. The revised code checks
the sole possible omitted four-point winner: a smaller nonzero value shared by
all first four leaves. This preserves the generic selector's smallest-label
tie rule and, consequently, its selected epsilon and full publication write
trace. No other outside label can tie at four.

The all-zero request is correctly distinguished: returning parameter 1 is an
optimizer result within the forced-nonzero family, while skipping the entire
no-op is the operation's true minimum. Publication safety, generation bounds,
SC ordering and the serial-writer contract remain unchanged. The existing
two-bit and full-width tests reported by the producer check implementation;
this review supplies a separate universal argument and does not rerun those
tests or any timing.

This is an exact specialization and candidate-elimination lemma for one fixed
layout and weight choice. It is a useful mathematical response to measured
selector overhead because the legal request space and selected physical trace
are preserved. It is not by itself a general scalable optimizer, a proof of
measured hardware speedup, or a claim of original priority for partial
evaluation or weighted mode computation.

## 6. Independent review of the block theory itself

The local-seal subtask researcher independently read §§1–3 of
`theory-block-observability.md` after completing the C2 seal implementation.
This was a static mathematical review, with no compilation, timing or re-run
of the finite checker. The reviewer reported no blocking logical defect in:

- B1's zero-input transcript argument for exact deterministic adaptive
  nonlinear decoders: the declared kernels preserve observations, branch
  choices and termination, after which finite-dimensional annihilation gives
  the row-space condition.
- B2's direct-sum necessity and basis-construction sufficiency. Because the
  generator set spans U and capacities sum to r, component dimensions account
  for every block's capacity.
- The circuit consequence and the common four-cycle proof for K_(a,b), with
  coprimality, complete residue-pair coverage and the raw-toggle assumptions
  now explicit in the fold application.
- The scalar/block reversal and the redundant-image local-update equivalence,
  including the counterexample when a family invariant restricts physical
  tuples.

The review suggested explicitly stating a finite block family and termination
on every input. Those model premises were added to B1. The reviewer did not
claim independent empirical reproduction of the existing finite-count receipts
or a literature-wide priority search. The verdict applies to the stated models;
it does not remove their fixed-matrix/full-domain, canonical linear encoding or
admissible-representation restrictions.
