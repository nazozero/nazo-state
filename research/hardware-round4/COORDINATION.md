# Coordination through immutable fourth-round checkpoints

This branch owns Issue #32 only. The first-three-round source ledger remains
`SOURCE_SNAPSHOT.json`. After freezing and running our C2 source, the following
already published fourth-round checkpoints were read for method coordination.
No source changes were made to either independent branch.

| Track | Fixed checkpoint consumed | Documents actually read for coordination |
|---|---|---|
| #33 local publication/coherence | `f0c662d9da699985c03b158c7d0ae39c21e8d9f7` | Issue status; `research/hardware-local-seal/EXPERIMENTS.md`; `sources/MEASUREMENT_REVIEW.md` |
| #34 cache-line orbits and exact moves | `374bf7acaf5e5fa81a69294442eda2a94e32c712` | Issue status; `research/cache-line-orbits/measurement/METHOD.md`; `theory/ORBIT_HARDWARE.md` |

The consumed facts are fixed here even if another branch later advances.
This is coordination and a scoped document review, not a reproduction or full
independent acceptance of every new proof or experiment in those tracks.

## Shared experimental requirements

All three tracks distinguish scalar, fixed-group, exact-key/native ownership and
whole-engine contracts. They distinguish address-line support from measured
cache/coherence events, batch inverse throughput from individual-operation tails,
and logical CPU affinity from exclusive physical hardware. Binaries, compiler
flags, seeds and full ranges must remain attached to claims. Our common contract
is `EXPERIMENTS.md`, published initially at C0 and retained at C2
`e748e7301283b7c5d0ca4c039e3c926e1117aa6b`.

The other tracks expose a similar virtual CPU model, but this is not proof of
the same physical host or equal resource allocation. #33 records a permission
failure for its PMU probe; #32 and #34 record ENOENT. Preserve each receipt's
actual error. Do not combine their timings as repetitions of one experiment.

## A concrete measurement correction transferred as a review obligation

#33 rejected an earlier campaign because LTO removed unescaped local atomic
operations. Its corrected report reviews the actual timed sequence-counter
loop, beyond standalone atomic wrappers. That is a concrete reason to inspect
our own **actual measured C2 binary**. Our generic atomic lowering receipt alone
cannot certify the group or direct-array hot loops. The independent reviewer
therefore checks the frozen binary hash, timer boundaries, loop call graph,
SC memory instructions and read paths. The resulting limited assembly audit is
retained separately. No broad new timing campaign is justified merely by this
review if the real operations are already present.

## Overlap, complementary work, and originality limits

#33 also investigates weighted physical-line parameter choices for local-seal
representations. Weighted cancellation and compiler atomic lowering are not
claimed as exclusive discoveries of this branch. Our recorded extension supplies
the complete fixed-tree support classification and canonical six-leaf sufficient
statistic, with identical generic/fused store traces and a same-binary comparison.
Its alpha/beta model remains uncalibrated. #33's distinct star-group, release
prefix, lifetime and durability extensions require their own proofs; they are
not silently imported into our SC fixed-row benchmark contract.

#34 already compiles a minimum-survivor controller for the inherited 79-state
family, and studies compact/lazy decoders and paid global routing. Finite-table
compilation itself is therefore neither a new technique nor unique to #32.
Our further question is exact **physical-phase-dependent** safe-successor
selection. The binary-fiber certificate bounds the candidate set by two,
factorizes phase selection, and charges its complete immutable table data.
The C3 experiment retains the previous decoder/lookup path to isolate that
controller change. This is complementary to reducing decoder comparisons or
changing the global map layout.

Both approaches leave a deeper question: can the legal representation family,
future request alphabet and global exact-key locator be designed together to
reduce hardware work? A local compilation theorem cannot supply free global
location, native lifetime, multiwriter publication, TTL or durability. Reusing
another track's next result must name its fixed source and recheck compatibility.

## Handoff contract

Consume the report, proof, source, receipt and next-action links from one fixed
checkpoint. Do not merge timing rows across different contracts or source builds.
Propose a shared discriminator before execution, preserving counterexamples and
failed measurements. A future physical-host campaign should replay separately
admitted semantic tiers from all tracks, with a common host/resource receipt and
model-specific PMU event definitions. This does not require rewriting any other
researcher's independent branch.
