# Independent cross-review of the new physical-cost constructions

Date: 2026-11-29 (Asia/Shanghai), Issue #32. Reviewer: the residual/encoding/
frontier subtask, independently reviewing the layout and local-seal subtasks.
This is internal independent review, not external peer review. The block
observability/direct-sum theory is the reviewer's own derivation and is not
covered by the author's independent-review claims. A separate static review by
the local-seal researcher is recorded in §7 below.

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

## 6. Post-C2 finite local controller: complete input quotient and paid geometry

Independently read `theory-controller.md`, `scripts/check_controller_compilation.py` and its
`results/controller-compilation.json` receipt. This review did not rerun that
checker or execute a compiled Rust controller. The earlier independent forward
vacancy search in §1 remains a separate check of the underlying safe-endpoint
relation.

The normalized request alphabet is sufficient for arbitrary u64 residues in
the retained `(residue, home-bit)` model. With r distinct old residues, an insert
either equals one of r old residue ranks or lies in one of r+1 order gaps; its
home bit supplies the remaining exact identity. A changing insertion has at
most three old records, so the union with the incoming residue has at most four
distinct ranks. A deletion specifies an occupied physical slot. Existing exact
keys route to replacement, full absent inserts route to rejection, and empty
deletion slots route to a miss. Thus the finite controller does not silently
assume that incoming residues already belong to the state.

Gap handling increments symbolic ranks only. No actual u64 key is incremented;
comparison-based classification still works at zero and u64::MAX. Order gaps
unrealizable for a particular numeric state are harmless table entries that
its classifier cannot reach. A strictly increasing lift of the union ranks
commutes with the slot-move commands, preserves complete `(residue,home)`
identity and preserves lexicographic endpoint comparisons. This is the needed
bridge from a finite check to the full declared residue domain.

The fiber argument supplies a further completeness check. Normalized logical
sets have counts 1,2,5,12,29 at occupancies zero through four: their lowest
residue contributes one record in two home choices or two records in one choice.
The 79-state family covers all 49 sets with 19 single and 30 double representation
fibers. A fixed requested logical successor therefore has at most two physical
representatives even before vacancy filtering.

The 536 changing request classes contain 267 inserts and 269 deletes. The
receipt retains all 712 safe endpoints, with exactly 360 one-candidate and
176 two-candidate classes. Its endpoint permutation check is cross-checked
against a source-to-hole search, and command execution carries opaque object
identities. The compiled policy chooses the same endpoint and ordered move
command as direct evaluation under its declared geometry. This certifies a
finite compilation of the local relation, not an already benchmarked runtime
kernel or a proof of every Rust ownership/API path.

For stride s, alignment A and 64-byte lines, all possible address phases are
multiples of gcd(64,A), giving G=64/gcd(64,A). Rust's power-of-two alignment,
at least eight for this entry, makes G at most eight. The flat request/phase
table, 625-byte state-index decoder, 158-byte packed state descriptions and
3,476-byte routes total 12,835 bytes when G=8. The paired construction instead
stores 2,144 bytes of action pairs and 536 bytes of phase-choice masks, giving
**6,939 bytes** for one geometry. Its 6,403 common bytes can be shared across
geometries; four A=8 strides total 8,547 bytes. Every paired-selected command
is checked against the flat policy. These are table-data budgets, excluding
machine-code text and native state. The receipt checks eight phases for each of four
declared stride fixtures, with 1,704 concrete request mappings and 4,288
extreme-u64 lift executions per geometry.

The cost proof uses the union of **equal-weight full-slot address lines**.
Physical cache ownership, cache contents, NUMA distances or arbitrary
line-specific weights are not determined by an alignment phase and cannot be
silently incorporated into this table's optimality claim. Actual stride and
alignment must match the compiled geometry. Survivor commands preserve the
local family, but global dictionary location, key comparison, value lifetime,
concurrent publication and a future Rust interpreter still have their own
costs and obligations.

The useful mathematical conclusion is that this full legal local input domain
has a small finite policy quotient; scanning the entire 79-state family is not
required by the retained representation. Table compilation itself is an
established method. The paired tables have an executable offline constructor
and checking receipt, but neither C1 nor C2 timed a Rust interpreter for them.
Native return ownership, command decoding and table/type/geometry binding are
separate gates for the later Rust implementation.

## 7. Independent review of the block theory itself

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

## 8. Independent C2 receipt and statistics review

Read `results/c2-targeted.csv` and `results/c2-targeted-provenance.json` without
running a benchmark again. CSV SHA-256 matches its provenance:
`1a0dde9b26173c051cc956ace41ebf5bcd4351467b1ce970910a4b7ba1e43a5b`.
There are 196 rows: 180 throughput, eight latency and eight allocator census.
The source commit is `e748e7301283b7c5d0ca4c039e3c926e1117aa6b`, and the binary is
`5b05252d55415c020e9ab408557562a99c1df9a42434a594e1f7f7042ea78518`.
Source/binary integrity passes. Every row remains `exploratory_unisolated`; its
PMU status resolves to unavailable counters with the observed error, not zeros.

Matched line/fused rows by pass, n, worker count, key/payload settings, seed and
operation count. All 17 pairs—15 throughput, one latency and one census—have
identical checksum, operation count, source SeqCst-store count, source-store
bytes and replayed written-line support. Checksum alone would not prove
correctness: here the exact-epsilon argument, post-run state validation and
matching work receipts support the comparison.

For n=256, each entry summarizes five C2 throughput invocations:

| Kernel | Median ns per six-leaf group update | Minimum | Maximum |
|---|---:|---:|---:|
| Generic word objective | 100.55544 | 91.86698 | 112.57064 |
| Generic line objective | 127.24932 | 119.06408 | 158.00714 |
| Specialized line objective | 67.32338 | 62.60112 | 87.59250 |
| RwLock control | 24.53952 | 23.70794 | 35.68558 |

Generic-line/specialized-line median ratio is 1.89012, or 47.0933% less time in
this descriptive median. Generic-word/specialized-line ratio is 1.49362. These
are ratios of medians, not medians of paired ratios or confidence intervals.
The specialization still takes 2.74347 times the lock control's median time.
Use the retained C2 controls for comparison; do not combine C1 and C2 times
into a cross-checkpoint speedup.

The line-to-specialized-line comparison preserves epsilon and publication
trace, supporting the scoped conclusion that generic selection cost was
removable. The generic-word comparison does not independently establish that
a line objective is intrinsically faster: the word selector still uses general
sorting. A specialized six-leaf word selector would be a stronger future policy
control. No extra experiment is required to report the present limited result.

All 32 `marked-churn` rows pass aggregate consistency: survivor transfers equal
twice the cycle count; minimum and maximum per cycle are both two; every cycle
records movement; logical operations equal three times the cycle count; heap
payload bytes moved are zero. These are semantic owning-handle transfers and
logical payload movement, not measured compiler memory traffic. They show
sustained repair in this fixture; two transfers do not imply constant-time
exact-key lookup or atomic transactions.

Physical core/cache topology and exclusive reservation are unverified, and PMU
events are unavailable. These are exploratory wall times for one worker, fixed
u16 groups, a declared input mixture and uncalibrated alpha/beta. They do not
establish a cache-level, coherence, NUMA or production-engine advantage. Eight
separate empirical latency rows do not supply repeated tail confidence. The
actual-binary check below addresses the distinct compiler-elimination risk;
source work counters alone cannot settle it.

## 9. Actual C2 machine code and the C1 limits

An optimizer-elimination failure reported by another fourth-round branch
motivated a focused check of our measured C2 binary. No benchmark was rerun and
no main-harness source was changed. Its SHA-256 equals the C2 hash above. GNU
objdump 2.44 and existing symbols/DWARF were used to inspect operation bodies
and enclosing timed loops. `evidence/c2-machine-code.json` retains addresses,
instruction bytes, reproduction commands and the static/dynamic distinction.

The group policies share closure `0x4c300`. Fused, weighted and word branches
converge on apply region `0x4ca14`; the group address comes from a dynamic index
times 256 plus the owning allocation base. Ten data/seal sites retain old-word
memory loads and memory-operand `xchg` stores at offsets 0,8,16,24,32,40,48,64,
128,192. The final seal load is `0x4cb44`, its unconditional store `0x4cb6e`.
Ten static sites do not mean ten executed stores per request.

The throughput loop calls that closure at `0x73cee`, advances its index and
returns through back-edge `0x73d0b`, after timer start `0x73ad6` and before
elapsed-time call `0x73d15`. The sampled loop calls the same closure. These
instructions remain in timed paths, not only in post-run validation.

Scalar direct branches retain array loads at `0x7884d` and `0x789d9`, and
memory-operand `xchg` stores at `0x78954` and `0x78a1d`, for unsampled/sampled
paths respectively. Their loop lies between clock reads `0x787e4` and
`0x78aff`. Register-only `xchg` padding is excluded. The requested C2 paths do
not exhibit an eliminated atomic workload. The fused comparison branch also
contains `pcmpeqw`, `packsswb` and `psadbw`; this is a code-generation observation,
not a measured contribution of SIMD to the elapsed-time difference.

Static instructions are not PMU counts or physical isolation evidence. The
check binds only this C2 binary. C1's binary had been overwritten. One authorized
isolated rebuild exported all 19 C1 harness files, verified their hashes against
the C1 manifest, and used Rust 1.100.0 release with the original empty RUSTFLAGS.
The rebuilt hash was
`32af11eee223671ca5ee1145f1f6139454209d46cc2473340ffff2aa4a6b337f`,
different from the original
`ffa4bea0ff68c962e208644f042d620120d00b966fb1bb53a48721ac9f109ed6`.
The source path changed and debug information is retained, but the cause of the
entire difference was not established. Per the one-attempt plan, there was no
repeated build or hash chasing. `evidence/c1-binary-rebuild.json` records this
attempt. The rebuilt artifact does not replace the measured C1 binary;
retrospective actual-binary certification of C1 remains unavailable.

There is also a separate C1 geometry limitation. The retained inline direct
and line-policy runs expose different first-cell phases (48 and 16 modulo 64
respectively, in all three repetitions), whereas the boxed n=64 pair both use
phase 16. Inline C1 timing and line-envelope differences therefore are not a
controlled same-geometry policy ablation. Preserve those original rows with
their observed geometry; do not reinterpret them as a same-layout causal result.
This does not invalidate the exact 40-byte/offset-zero counterexample, whose
two endpoints are compared under one explicitly fixed geometry. A later
generic-line/compiled comparison must bind both variants to the same actual
phase and charge any shared alignment/padding change to both.

## 10. C3 compiled controller: independent native static review

The final pre-freeze sources were read independently after the layout subtask
reported its correctness gate. This review did not compile, run the fixture or
perform timing. The reviewed SHA-256 digests are:

| Source | SHA-256 |
|---|---|
| `harness/src/layouts/orbit.rs` | `73c40ef80419bff9070e57c6a66096fec408887e1fd4a7e63b9ff7d2db75da7e` |
| `harness/src/layouts.rs` | `29c31519addc3f39aec92c636c77bfba3aca8623ad5d852267bc18c62d786937` |
| `harness/src/layouts/compiled_tables.rs` | `74f0f2aee39a67f1d2d4d4dcbdcb28ada9226ea93e0a281a7fe7487db1235684` |
| `scripts/check_controller_compilation.py` | `f756fc45e01caaed9f0dde2b08ee1dcebdcc026dd775f78dd339d783b587d9e4` |
| `theory-controller.md` | `b22b262f767bf71141c0e8fac869a71b559c5952ef5ec9ff699f0a539eb858ae` |

No blocking semantic or command-decoding defect was found in the reviewed paths.
`plan_compiled` derives the state index from visible ordered residues, forms the
gap/equality-and-home insertion letter or occupied-slot deletion letter, and
selects one of the request's two actions using the actual address phase. The
decoded two-bit source and destination fields match the generator. Replaying
them into an original-source array preserves the existing `apply` interface;
the physical application still uses ownership-preserving `Option::take` moves
through vacancies. No persistent state ID, key-home bit or history is added.
The unchanged outer API handles exact-key replacement, full rejection and
missing deletion before consulting the changing-request table. In particular,
full rejection returns the incoming value, rather than dropping it.

The geometry binding checks both actual slot stride and alignment. Unsupported
valid native values use the original line planner, with the fallback count
reported as paid work. The supported table is not silently applied to a new
ABI, a new slot width or arbitrary line weights. Current code supports strides
32, 40, 88 and 280 with alignment eight. All eight possible phases remain in the
native correctness fixture, even though benchmark containers force phase zero.

Every orbit benchmark variant and the explicit-home control now uses the same
safe `repr(C, align(64))` container rule. `Block` itself retains its original
alignment, and `repr(C)` puts its sole cells array at offset zero. The complete
container stride and padding are exposed in footprint metrics. This corrects
the same-geometry comparison without concealing a representation change. The
extra 64 bytes of the padded explicit-home block are a benchmark-layout effect,
not a lower bound on explicit ownership metadata. For all layout results,
interpret `cfg.n` through reported `records` and `blocks`: n=64 requests 64
records in 16 blocks, while n=16,384 requests 4,096 blocks.

The emitted runtime image omits the theoretical packed-state decoder and keeps
the existing query decoder. Its controller data budget is 6,245 common bytes
plus 536 bytes per geometry: 6,781 for one geometry or 8,389 for all four.
The 625-byte old query decoder and 316-byte family certificate are separate.
Do not combine a total that already includes common arrays with the common
arrays a second time. These are array data budgets, not instruction-cache or
data-cache measurements.

The producer's native fixture has 4 layouts × 8 phases × 1,704 requests × 2
order-preserving residue lifts = 109,056 same-address comparisons. Its source
compares complete plans, applies the compiled result and checks identities and
payloads. Separate non-Clone drop tests cover return ownership and the unknown
geometry fallback. These are identified as producer-run checks; the independent
review here establishes that their tested predicates match the declared gates,
not a second execution receipt. Final compilation and test output belong to the
C3 coordinator. No C3 timing claim follows from this static review.

The controller text acknowledges the other fourth-round branch's earlier
compiled decoder/plan table. The retained narrow contribution is the exact
two-candidate factorization and physical-phase policy, not invention of finite
table compilation. Global lookup remains the original scan, and publication,
transactions, dynamic keys and a complete state engine are still separate work.

## 11. Supplemental #24/#27/#29 operation-contract review

The supplemental README, manifest, driver, three appended wrappers and the
pinned module bodies used by those wrappers were read before the supplemental
measurement window. This was a static review only: no benchmark, compilation or
correctness suite was rerun. Reviewed wrapper/runner SHA-256 digests are:

| Source | SHA-256 |
|---|---|
| `supplemental/gain_wrapper.rs` | `ddeec9a87e318fdcf534d1d019f58fb96b52cadef5c104cbc75a19977f7cd6b7` |
| `supplemental/pair_wrapper.rs` | `de5681b01c288ee209f39dfa51fb9476a161a3f2c98487b188402effad3f2dec` |
| `supplemental/frozen_wrapper.rs` | `8011fd0ba7010b62a9b26b9f7d667abfe7fda1e34c1de241a3fd38e484441b39` |
| `supplemental/driver.rs` | `656032ccd1e08db494bcdd366b93b9c0ba52b800f547c3366e1f6469bbb50065` |
| `supplemental/run.py` | `6725ea5d9af4e930309f0ca7217a0fddf010f4106eee206a58b825138cdc59a2` |

No blocking access-restriction or operation-denominator defect was found.
For #27, the generated target and two unavailable raw indices are distinct.
Both representations update the identical raw/hint encoding first. The
candidate's original `Plan::read` excludes the target and both unavailable raw
indices, with explicit assertions; selection reads only public structural
parameters. The control forms three unknown columns in the same gain matrix,
subtracts contributions only from raw indices outside that three-element set,
and performs GF(256) row elimination. Its first solved coordinate is the target.
Three-column independence supplies the three pivots. Raw-oracle accesses and
final encoding validation are outside the measured decoder. A writer updating
an unavailable raw coordinate is explicitly permitted by this decoder-access
contract; this is not an erasure-storage system that has lost those bytes.

The all-hint elimination control is deliberately simple. Its allocations and
scan are measured, as are the candidate's fresh plan construction, sorting,
field arithmetic and temporary vectors. An observed comparison cannot establish
optimality against all decoders or turn scalar witness size into cache traffic.
The retained construction is the uniform two-parallel-edge GF(256) family with
three unavailable raws, not the distinct four-erasure construction in #27.

For #29, all three implementations receive the same precomputed alternating
two-chain trace: events zero and one have no parents; each later event has
parent e−2. Both principal ideals and the membership target refer to retained
events after the current insertion. Each measured operation performs one
insertion, a union and an intersection, and one membership query in each
result. The parity-and-order oracle is independent of the representations.
All event records remain retained. Frozen controls keep their original dense or
run index and snapshot bookkeeping; the pair clock omits both. This fairly
measures the specifically preserved original implementations, but cannot
attribute every difference solely to the stamp encoding or exclude a more
specialized width-two control. Generated ideal stamps are used only for event
membership, respecting the distinction from arbitrary-coordinate subset tests.

For #24, the control computes the full length-2q cyclic XOR/AND coefficient
after the same equal low/high pair update. The initial high halves are nonzero,
and the declared sparse or dense low-XOR-high support is retained. This is a
favorable support-preserving update family, disclosed as such; support churn,
generic point-update costs and a transition controller are not measured.

The final supplemental driver has no periodic latency sampler. Timing and
allocation census are separate; census rows have null timing and every latency
field is null. Trace generation, initial construction and independent oracles
are outside the operation region, with no prewarming pass. The runner checks
wrapper/checkpoint/generated-source/binary correspondence before and after the
matrix, pins the parent to one logical CPU and verifies that affinity, which
children inherit without changing. The physical-exclusivity gate remains
blocked and PMU fields remain null. None of these static checks certifies
retired instructions or a hardware-isolated advantage.

## 12. Independent C3 and supplemental retained-data review

After both sequential measurement windows closed, the retained CSV/JSONL and
provenance were read and aggregated without compiling or running any benchmark.
Both matrices bind to source commit
`17c4ca28c8e4dea141d6d5a52ea5f82f6537c64f`. The checks below produced no failures.

### C3 layout matrix

`results/c3-layout.csv` has 145 rows: 125 throughput, 13 latency and seven
allocator census. Its SHA-256 is
`9a339a2aec35192d36875721808f1e159c2dabd8a3f74db8d2acfa0aea2e9cf1`, matching
provenance. The preserved measured binary SHA-256 is
`d9170089321cc71743e46111015629582b2603e774433c472e9b66d074158b33`.
All 20 source files match both the source manifest and the frozen Git objects.
All rows remain `exploratory_unisolated`; PMU state zero resolves to the observed
unavailable-counter error and null counts.

There are **41 complete line/compiled pairs**: 35 throughput, four latency and
two census. Matching uses operation pass, repetition, requested n, thread count,
key/payload settings, seed and operation count. Every pair agrees on checksum,
actual first-cell phase, slot stride, container stride, total padding, table
bytes, survivor transfers, full-slot line envelope, semantic representation
bytes, inline payload bytes, heap payload movement and dictionary-operation
count. Every compiled row binds a supported geometry and has zero fallback.
The first-cell phase is zero throughout; the source asserts the phase for every
block. All rows have `records = 4 * blocks = 4 * ceil(n/4)` and two dictionary
operations per measured remove/reinsert cycle.

For boxed values, five throughput repetitions give the following descriptive
statistics in **nanoseconds per remove/reinsert cycle**:

| Records | Blocks | Generic line median | Compiled median | Generic line range | Compiled range |
|---:|---:|---:|---:|---:|---:|
| 4 | 1 | 1,359.94060 | 298.73460 | 1,265.39424–1,584.31838 | 215.87896–336.05418 |
| 64 | 16 | 2,073.43008 | 1,044.11392 | 1,941.01149–2,506.18966 | 1,005.49130–1,209.71779 |
| 1,024 | 256 | 13,003.24117 | 12,946.95494 | 12,487.23605–15,793.87148 | 12,094.38402–16,595.14542 |
| 16,384 | 4,096 | 201,643.01639 | 203,726.74590 | 196,214.45082–253,867.31148 | 197,432.50000–232,379.73770 |

The local selector has a substantial removable cost in the small-table cases.
The large-table comparison does not show a reliable gain; at 16,384 records the
compiled median is slightly higher and ranges overlap. The unchanged O(blocks)
global scan is a source-established remaining cost consistent with this scale
effect; no PMU attribution is available. The same-C3 explicit-home control
medians are 7.59574, 66.098784, 963.439324 and 15,809.967213 ns respectively.
Its faster times and padded footprint must remain visible. This is an
implicit-representation improvement, not a universal dictionary-performance
advantage.

At 64 records, inline generic-line/compiled medians are 1,881.2523/884.1513,
1,787.7051/835.5715 and 2,228.6185/925.3096 ns for inline widths 16, 64 and
256 bytes. All have 16 blocks and 512 total alignment-padding bytes; slot
strides are respectively 40, 88 and 280, while container strides are 192, 384
and 1,152. Their ranges are broad; do not infer a cache-level or SIMD mechanism
from those medians.

### Supplemental predecessor screen

`results/supplemental-c3.jsonl` has 92 rows: 69 throughput timings and 23
separate census rows. SHA-256 is
`8ad1bd22db917a21cf62a9a7767f117412193f6d9ef9030fc31d0415a230d00b`;
the actual retained binary has SHA-256
`c747b2d810241c241b722db5da51d3e39809622804d4fb7f125cf6a731a6d44f`.
Both match provenance. All eight supplemental source files match both their
build manifest and C3 Git objects. All four generated modules match their
recorded hashes and byte-identical predecessor prefixes. Every representation
within each of the ten semantic trace domains returns the same digest.
Every workload has exactly three timing rows and one census row. Census timing
is null, all latency and hardware-counter fields are null, and all rows remain
`exploratory_shared_host`.

The independently recomputed descriptive medians expose both favorable and
unfavorable regimes, with each operation defined in §11:

| Construction and scale | Candidate ns/op | Preserved control ns/op | Scoped reading |
|---|---:|---:|---|
| #24, q=4,096, support two | 32.61670 | 12,000.52051 | Current sparse support avoids the full convolution scan in the favorable paired-update family. |
| #24, q=4,096, full support | 231,933.14795 | 12,377.38818 | The current sparse representation is much slower when support is dense. |
| #27, H=3 | 1,853.57861 | 416.96484 | Fresh exact selection is slower than this simple dense decoder at small scale. |
| #27, H=8 | 1,821.09546 | 1,997.11377 | Ranges overlap; the medians alone do not establish a stable advantage. |
| #27, H=16 | 1,976.13354 | 7,289.16602 | The retained candidate is faster than the specified all-hint decoder on this trace. |
| #29, 65,536 events | 84.28595 | Dense 234.57942; runs 605.91142 | The pair clock improves this original alternating-history comparison. |

The #27 H=16 candidate incurs 30,674 allocator/reallocator calls over 4,096
operations, versus 4,096 for the control. These are actual census observations
of successful allocation calls, not zero-cost mathematical selection. For #29
at 65,536 events, pair/dense/runs retain 1,048,576/4,718,592/5,767,168 vector
capacity bytes. The controls each retain 65,536 snapshots and 65,536 color-index
records; the pair clock retains neither. All three retain 65,536 event records.
The pair timing range, 23.98155–88.48215 ns/op, is wide. The census scope excludes
initial construction and final destruction, as declared by the protocol.

These checks validate retained evidence and arithmetic, not physical resource
exclusivity or machine-code execution counts. The candidate/control semantics,
favorable #24 update family, simple #27 decoder and original #29 bookkeeping
remain material conditions of every comparison. No complete-engine claim or
global novelty conclusion follows from the supplemental screen.
