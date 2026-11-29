# Independent cross-review of the new physical-cost constructions

Date: 2026-11-29 (Asia/Shanghai), Issue #32. Reviewer: the residual/encoding/
frontier subtask, independently reviewing the layout and local-seal subtasks.
This is internal independent review, not external peer review. The block
observability/direct-sum theory is the reviewer's own derivation and is not
claimed to have been independently reviewed by this file.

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

At the reviewed source, no blocking correctness issue was found for the
declared weighted-support formulas or finite safe-successor endpoints. The
review does not certify every harness path, every hardware metric, or whole-
engine fairness. Source freezes and source-bound receipts remain necessary.
