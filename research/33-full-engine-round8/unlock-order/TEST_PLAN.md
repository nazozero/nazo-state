# Pending validation and bounded measurement definition

Status: **build/test/small admission passed; formal panel owned by the parent**.
The first attempt stopped at a format check before compilation, tests or loads.
The format-only revision and failed receipt are retained under `validation/`.
The successful run passed all-features engine tests, four release lifecycle
contracts, strict Clippy, both format checks and 15 tiny three-control smokes.
It completed 2,700 timed operations plus the existing 27,000 read-only worker
warmup operations. See `validation/BUILD.json` for the exact executed scope.
All subsequent builds, tests and smoke work must hold the shared advisory lock
for their complete setup-to-drop window. The parent task owns the frozen timing
panel. This file does not authorize concurrent load or prescribe new performance
repeats in response to observed results.

## 1. Static source gates already checked

- Frozen F7 Store exactly matches `6bdc1a9d…`; retirement matches `df582df8…`.
- Reversing the two-hunk patch recovers retirement Store byte-for-byte.
- New main differs only by the retirement module/implementations/dispatch.
- Full candidate modules other than Store, dependencies, features, phases and
  copied integration tests match their source parents.
- The original production Store and original harness inputs remain unchanged.

These checks are file/diff inspections, not Rust type checking or executed tests.

## 2. Correctness and lifecycle gates after build is allowed

The candidate copies the complete existing `engine/tests/` suite and the existing
private Store tests. Avoid duplicating assertions that merely restate the two
loops; retain the ownership and externally observable behavior gates:

| Gate | Existing coverage / needed observation |
|---|---|
| N=0 and duplicate rejection | Existing Store/state/round-8 tests: empty callback runs once; duplicate callback does not run. |
| Complete collisions, table growth and deletion | `round8_retirement`: non-Clone key/value ownership, later bucket lookup after mutation, exact owner drops. |
| Cross-shard atomicity | Opposite caller key order and atomic pair readers preserve equal published versions. |
| All-Keep and callback panic | Both normal Keep completion and unchanged no-publication panic behavior; subsequent operations can obtain every affected shard. |
| Commit failure | Private `failed_transaction_drops_staged_native_owners_without_publication`: no publication, all owners handled once; retain the existing error-path Drop scope. |
| Blocking old-value Drop | `replaced_and_deleted_values_drop_after_all_shards_unlock_before_return`: a concurrent complete transaction can acquire both shards while old Drop blocks, yet the original call cannot return. |
| Optional persistence | Existing all-features suite, including durable ownership/crash parent tests, uses the copied complete crate. No durable transaction claim is added. |
| Single distinct shard | A two-key collision/same-shard transaction releases one unique guard; release direction has no relative order to change. |

Once the new harness builds, run tiny native pair and txchurn smoke cases through
**each** backend alias. Include pure Keep and pure writes, hot and disjoint keys,
scalar, native Vec and inline4096 payloads. Verify full final-state oracle,
checksum use, correct completion mix, affinity results, and `census=null` /
`phases=null` for the normal binary. Small census/phase admission is separate
from ordinary timing if those binaries are used. Existing root-run results cannot
serve as receipts for the newly compiled copy.

New ELF inspection should confirm actual reverse guard iteration on both normal
candidate exits, ordinary forward behavior for the two controls if still emitted
that way, continued full inline4096 work and old Vec frees after every guard.
Retain code-generation changes or container-cleanup overhead even if unfavorable.
Source `.rev()` proves the requested iteration order, but it is not a new ELF
or a measurement of slow-path wake frequency.

## 3. Mechanism witness and mandatory counterexample

A narrow diagnostic may record the event sequence “P released L, P still owns H;
Q acquired L, Q failed on H because P still owns it.” One witnessed sequence
proves this forward-release window occurred. A separate H park/wake trace is
required to call it two parking episodes. A forced pause after first release is
a correctness/scheduling witness only, and its duration must not enter normal
performance results.

Retain the high-shard point-writer counterexample: after candidate P releases H
and before P releases L, a third operation can acquire H. Q can then acquire L
and still block on that third owner. Also retain mixed shard sets and unchanged
panic/Err cleanup boundaries. No universal no-wait, fairness or tail guarantee
is an admission criterion.

The copied timing harness intentionally has no special release hook or per-lock
parking counter. Its phase prefix includes hashing, locks and lookup; a lower
prefix wall time alone does not establish that second-shard parking disappeared.
Any direct mechanism instrumentation must be an explicitly separate diagnostic,
without changing the normal binary's measured path.

## 4. Proposed finite panel surface, to be frozen by the parent

The following eight cases match the requested question and retain adverse
controls. All are complete public native transactions and all use the three
backends in the same future ELF. None introduces a point-read substitute for
atomic pair reads.

| Case | Operation / payload | Pattern and mix | Question |
|---|---|---|---|
| Hot pure writes | pair, scalar | same pair, 8 workers, 0% read | Is there avoidable coordination with minimal payload work? |
| Hot mix | pair, Vec64 | same keys, 8 workers, 50% read | Normal Keep and publication exits both participate. |
| Same-shard-pair mix | pair, Vec64 | distinct keys sharing the same two shards, 8 workers, 50% read | Separate shard coordination from exact key sharing. |
| Uniform mix | pair, Vec64 | deterministic full trace, 8 workers, 50% read | Retain distributed routing across fixed adjacent shard pairs. |
| Disjoint mix | pair, Vec64 | per-worker distinct shard pair, 8 workers, 50% read | Retain a control without cross-worker shard conflict. |
| Transactional churn | txchurn, Vec64 | uniform, 8 workers, 50% read | Include real removal/insertion, retirement and index invalidation. |
| Large inline hot | pair, inline4096 | same pair, 8 workers, 50% read | Keep complete native inline construction/publication costs. |
| Large inline disjoint | pair, inline4096 | disjoint shard pairs, 8 workers, 50% read | Preserve the corresponding adverse/control condition. |

At 8 workers and exact per-100 operation mixes, **25,000 operations per worker**
give 200,000 completed operations and exactly 100,000 samples for each role in an
all-operation latency pass with a 50/50 mix. Pure writes require at least 12,500
operations per worker for 100,000 write samples. These are arithmetic lower
bounds, not a frozen process count, repeat policy, timeout or total budget.
The final plan must bind all of those before starting; keep every valid repeat,
timeout and failure rather than choosing favorable reruns.

The main harness exposes `baseline`, `retirement`, `candidate` labels. Trace,
expected oracle, fixed completed work, latency sampling, CPU and lifecycle
denominators are inherited unchanged. Cache/coherence traffic and per-lock
queueing are still not measured by these endpoint metrics. Report normal timing
and any optional phase diagnostic separately.

All pair mappings in this copied harness use fixed adjacent pairs `{0,1}`, `{2,3}`,
and so on. Uniform distributes work among those pairs; it does not create a
partial-overlap pattern such as `{0,2}` competing with `{1,2}`. That API-level
counterexample is retained as a separate contract/mechanism question, not claimed
as covered by the eight timing conditions.
