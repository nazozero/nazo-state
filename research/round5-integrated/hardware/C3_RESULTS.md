# C3 native discriminator: one owner remains more expensive than a side summary

## Result and provenance

C3 improves the narrow sparse-expiry result by selecting one fixed owner, but
does not establish a broadly faster state engine. At 65,536 keys, the fixed
owner's median complete expiry cycle is 20,772 ns, compared with 32,290 ns for
the pair. The strong route/cached-minimum control still costs only 11,188 ns.
Ordinary scalar reads, renewals, transactions and churn all remain slower than
Baseline in this matrix.

This is an independent derivation from the root's completed **180 retained
runs**, with no extra timing:

- Source checkpoint: `f55434da87400b255d91ad5ab5f4a2f4d4aa5c6d`.
- Actual optimized executable SHA-256:
  `ee9ecd164df986d40a27778741e91512e7744237a63abef37c5db24bf3e7cb8c`.
- Raw-row SHA-256:
  `1291633f131963cb3e48b69190a0e94750177ee4e65b3271315eae0266345a35`.
- `results/c3-internal/manifest.json` binds measured sources, build invocation
  and randomized order. `verification.json` records unchanged source and binary.
- `independent-validation.json` checks all 180 successful exits and binary
  bindings, throughput mode, and identical aggregate results/counts across all
  five modes in 36 workload/size/repetition groups.
- `independent-summary.csv` and `.json` retain all 60 configurations' exact
  medians and minimum/maximum values. Every slow repetition is retained.

## Semantic contract

All modes use `u64` keys and values, the same deterministic standard hasher,
16 shards, one worker restricted to logical CPU 0, and three repetitions.
Sizes are 4,096 and 65,536 resident keys. Each invocation performs 10,000 warmup
actions before a separate measurement phase. Each non-expiry run then performs
1,000,000 actions; each sparse-expiry run performs 20,000 full cycles.

Read and miss are ordinary exact-key lookups, without prepared handles. A
transaction updates two distinct keys atomically. Churn removes an owned value
then reinserts it. Sparse expiry renews one random key to the current time,
sweeps all 16 shards, and reinserts that key. The reported action units are
therefore different: a two-key transaction and a full remove/insert or expiry
cycle must not be labelled as a single key read. Every run checks its final
resident key count. The matrix contains 30 million actions of each non-expiry
workload and 600,000 complete expiry cycles, plus 1.8 million warmup actions.

As in C2, `renew-late` samples deadlines above one fixed future anchor. It is
not a monotone extension stream for an individual key. Baseline implements the
equivalent scalar state change through its update API, copying the scalar;
the candidate has TTL-only renewal. Candidate records are boxed for stable
native ownership. These facts limit the comparison to the admitted scalar
implementation contract and prevent claims about equal work for arbitrary
large or non-Clone payloads.

The **Single** representation fixes an attaining minimum owner in slot zero
and encodes routing in other descriptor order/unused words. **Packed** is the
explicit same-size control with 61-bit fingerprints, an argmin selector and a
continuation bit; it revalidates full native hash/key equality after a fingerprint
match. **Pair** uses two owners as the shared routing/minimum witness. The
**route/cached** control has an explicit minimum side array. All are complete
native execution paths, including locks, value ownership and destruction.

## Every configuration

Values are median phase nanoseconds per named action, not latency quantiles.
The exact three-repetition ranges are in the derived CSV/JSON; three shared-guest
repetitions do not justify precise significance claims.

| Keys | Action | Baseline | Pair | Single | Packed | Route/cached |
|---:|---|---:|---:|---:|---:|---:|
| 4,096 | Read | 22.345 | 39.833 | 39.425 | 39.311 | 42.602 |
| 4,096 | Miss | 21.536 | 32.033 | 38.226 | 24.724 | 30.739 |
| 4,096 | Renewal | 61.587 | 75.192 | 73.727 | 78.799 | 69.153 |
| 4,096 | Two-key transaction | 112.224 | 146.196 | 167.741 | 174.989 | 126.792 |
| 4,096 | Remove/insert cycle | 49.561 | 113.681 | 98.914 | 93.689 | 97.817 |
| 4,096 | Expiry/sweep/reinsert cycle | 1280.006 | 1049.715 | 874.594 | 933.944 | 865.254 |
| 65,536 | Read | 34.995 | 59.098 | 55.906 | 56.960 | 59.329 |
| 65,536 | Miss | 22.716 | 35.066 | 45.078 | 27.363 | 37.566 |
| 65,536 | Renewal | 89.576 | 137.203 | 133.415 | 131.279 | 122.785 |
| 65,536 | Two-key transaction | 147.835 | 231.828 | 240.411 | 244.264 | 184.681 |
| 65,536 | Remove/insert cycle | 65.007 | 139.233 | 140.128 | 140.749 | 140.931 |
| 65,536 | Expiry/sweep/reinsert cycle | 31625.821 | 32289.835 | 20771.941 | 27326.802 | 11187.506 |

At 65,536 keys Single takes about 36% less elapsed time per expiry cycle than
Pair within the same C3 build, but about 86% more than the side-minimum control.
Packed also loses to Single on this expiry case, despite selecting only one
owner. For ordinary misses, Packed has the lowest candidate medians while
Single has the highest. The representation change therefore has distinct
costs on routing, mutation and expiry; the best expiry choice is not the best
ordinary lookup choice.

These results reject treating reduced descriptor metadata, fewer named owners,
or a smaller survivor-move bound as a sufficient performance objective. The
relevant cost includes how the address of the needed data becomes available,
the footprint touched by a complete scan, and the work paid on mutations.
This reasoning motivates a new discriminator; it does not establish measured
cache or pipeline causes on this guest.

## Actual optimized path inspection

Before the C4 rebuild, the exact C3 executable was copied with matching
before/after SHA-256, and its `nm -S -C` and `objdump -d -C` output inspected.
Compact evidence is in `codegen-c3-internal.json`:

- The Single phase timer and branch lead to the no-operation-timer loop at
  `0x3bd50`; that loop calls the actual sparse-expiry closure at `0x50890`,
  consumes its result and repeats for the requested count.
- Single obtains the fixed slot-zero owner pointer at `0x50af5`, then loads
  the owner's exact native deadline fields.
- Packed extracts the two-bit owner selector by shifting the metadata word
  by 61 and masking by 3 at `0x4bbdc`/`0x4bbe0`, then loads the indexed owner
  and that owner's deadline.
- Pair retains two pointer-to-deadline paths. The sampled expiry closures
  retain renewal, native removal/free and reinsertion.

This confirms the relevant work exists in the actual timed loop and makes the
extra Packed selector dependency an explicit hypothesis. It supplies no
retired instruction, memory-stall, cache-miss or coherence measurement, and is
not a full audit of every benchmark workload.

## C4 question and limits

The next hypothesis changes the auxiliary summary obligation: a sound lower
expiry gate may remain stale after deletion/extension and be repaired when an
observation needs it. The exact native record remains authoritative. Proposed
48-bit inline fingerprints free space for a compact gate. The mandatory
control stores the same `u64` gate in a side array using the same fingerprint,
anchor and eager/lazy transition rule. This prevents attributing a smaller
summary representation or denser scan stream to lazy repair alone.

The new gate must pass its own proofs, exact-time/collision/lifetime tests and
same-build measurements. Inline storage may still lose to a dense side stream.
Ordinary external read/mixed operations mostly operate on immortal entries and
can measure representation overhead, but cannot demonstrate the deferred-expiry
benefit. That contribution requires the specialized renewal-to-observation and
false-scan workloads.

C1/C2/C3 absolute times are not causal evidence across checkpoints. The guest
has no physical reservation, verified topology or usable hardware PMU. Root
wrapper CPU includes initialization/warmup/teardown; its memory is sampled and
not an allocation census. This matrix has no individual-operation latency
samples and no durable-throughput result. Hardware gate #35 remains blocked.
