# R9: all three matrices complete; reviewed stage synthesis

The new fixed-tree matrix at published R8 source
`b3e9a72532474f62e3a9113552843ffa9e16531a` completed all 141 rows:
105 throughput, 36 latency, 47 matched triples, 33 summary groups and
2,359,296 latency observations. Source and binary hashes stayed unchanged;
all observations, final native states and matched topology counts agree.
Read `evidence/boundary-*`, `review/BOUNDARY-NUMERICAL-REVIEW.md` and
`REPORT.zh_CN.md`. Do not rerun this or either earlier matrix.

The fixed tree improves the old reference's dense-cancellation case and
the declared subtree family, but has substantial adverse cases. At 128x128
subtree/point20/churn30, eager/reference/tree medians are
180.873/330.731/132.015 ns per complete native unit, favorable to tree in
all five pairs against both controls. At initial H=0 they are
89.291/635.847/148.313 ns: tree improves reference but still loses to eager
in every pair. Numeric-label intervals, irregular incidence and high churn
remain adverse. A specialized subtree rank-one control was not measured.
No universal, physical-resource-exclusive or full-engine advantage exists.

This stage contains 17 new Rust tests across four separately frozen crates,
the independent 6,432-configuration fixed-support check, and 481 aggregate
measurement rows (385 throughput, 96 latency). The 6,291,456 total latency
observations span different shapes/interfaces and variants; they are not
independent workload counts or one pooled latency distribution. Preserve
the startup and compiler failure receipts as well as every adverse timing.

Reviewed proofs include bounded dense action coordinates; exact fixed and
adaptive read/overwrite/cache completion; dynamic native membership; shared
multi-period gcd images including repeated roots; and fixed-tree/current
incidence coordinates with explicit transform/discovery costs. Path/Fenwick,
general basis selection, efficient optimal adaptive planning and multi-period
hardware are not implemented results. Codegen inspection was performed by
the source author independently of the measurement operator; separate agents
reviewed source/proofs and recomputed numerical evidence.

Read `NEXT.md` for new research questions, not a queued old campaign.
The immediate finite work package is complete; #24/#19 research remains
open. No background execution is promised or running, no production source
was changed and no main merge was performed. Final protected-source and
historical-evidence checks are in `evidence/final-integrity.json` and
`review/INTEGRITY-REVIEW.md`. The actual published SHA and draft review link
are recorded in Issue #24; source/evidence predecessor SHAs below stay fixed.

## Historical R8: fixed-tree gates passed; final finite matrix admission

Published R7 source `cdefaf1f82780aa6892b69ba09dd98c8b94c2ef9`
passed all three new boundary tests, fmt, strict all-target Clippy and
release build, with source hashes unchanged. The exact new binary hash is
`9c3badceb8ddff56ae7ca52eaddc378cc66a48f0e77ae7daefeb351d6ba0bcdc`.
Read `evidence/boundary-checks.json` and the actual executable inspection
in `review/BOUNDARY-CODEGEN.md` before accepting this admission checkpoint.
No historical scalar/native test or matrix was replayed.

After this checkpoint is published, run
`python3 research/issue24-round5/scripts/run_boundary_matrix.py` once.
`BOUNDARY-MEASUREMENT.md` fixes 105 throughput and 36 latency rows,
47 matched triples and 33 summary groups. All shapes use 128x128 native
records with constant, zero, subtree, interval and irregular incidence,
plus pure-point and heavy-churn controls. No new performance claim exists
at this premeasurement checkpoint. No other benchmark may run concurrently.

Do not mutate the eligible sources/binary during execution or replace old
receipts. Preserve every new error and adverse result; then independently
reconstruct the 141-row evidence and publish a final synthesis/recovery
checkpoint. General chart transport, optimal adaptive planning and the
multi-period example remain proof-only. The state-engine problem stays open.

## Historical R7: fixed-tree source and multi-period proof frozen

R6 is published at `8c8e82602343a02e9b6d5ceab9ade109456461af`.
The new `boundary/` crate represents actual current incidence through one
fixed heap-tree derivative and subtree sums. It contains three new tests
and depends on the unchanged `dynamic/` library for the common native
interface and two controls. Rust 1.100.0 / Edition 2024 source, literal
oracle and costed theorem have separate independent reviews. No compilation,
test or measurement of this new candidate is claimed at this source freeze.

After publication, execute `scripts/run_boundary_checks.py` once according
to `BOUNDARY-EXECUTION.md`. Preserve its receipt and any error. Only then
admit the actual new executable for code-generation review and a separately
published finite matrix. Earlier scalar/native source, binaries and all
completed evidence must remain unchanged; none of their campaigns is rerun.

`theory/MULTIPERIOD-FEEDBACK.md` and its independent review are also complete:
integer intersection counts yield shared gcd feedback images, and the exact
correction dimension is the degree of the polynomial lcm, with repeated
roots retained. The N60 example is symbolic only. The tree's general
invertible-coordinate rules and discovery/conversion obstructions are also
proofs, not measured arbitrary-matrix or dynamic-basis algorithms.

## Historical R6: native matrix complete; adaptive completion reviewed

The one new dynamic matrix at source checkpoint
`363dd73e38848be8373c98908c185c9d29ca15b2` completed all 104 rows:
80 throughput, 24 latency, 52 matched input groups, and 1,572,864 latency
observations. All digests, final native states and matched counts agree.
Code/binary hashes stayed unchanged. Read the full `dynamic-*` evidence,
`review/DYNAMIC-NUMERICAL-REVIEW.md` and the updated Chinese report.

At 64x256 degree1, point20/churn30, eager/reference median time is
368.382/92.133 ns per native composite operation. Full-degree reversal is
94.755/379.914 ns; the fixed reference is about 4.01 times slower. Pure-point
medians and some worst tails are also adverse. Do not generalize a ratio or
pool these native times with scalar evidence. Do not rerun either matrix.

`theory/ADAPTIVE-COMPLETION.md` and its separate review establish the exact
affine-leaf completion predicate and finite minimax recurrence. The no-cache
three-bit separation is optimal adaptive cost5 versus fixed-support cost6.
This is proof-only, not a new executed finite search or hardware claim.

The next source is a distinct fixed-tree derivative representation of actual
current incidence, motivated by the measured dense-reference failure. It
must preserve the completed `dynamic/` source and evidence, live in a separate
`boundary/` crate, receive source/proof review and be published before any
new gate or measurement. There is no runtime claim for this candidate yet.
Multi-period feedback via integer intersection counts and gcd folds is a
separate proof-only continuation. See `NEXT.md`; no background run is promised.

## Historical R5: native checks passed; finite new matrix frozen

R4a `776823096460a516dda7bf772a87530c858134ce` passed the four new
dynamic native tests, formatting, strict all-target Clippy and release
compilation. Exact command output, Rust 1.100.0 and source/binary hashes
are in `evidence/dynamic-checks.json`. The eligible binary SHA-256 is
`efd003f0f3ab7ff550190e04906436e5ecf608883000be1425b5b39dfd393805`.
Independent actual-executable and runner inspection found no blocker;
read `review/DYNAMIC-CODEGEN.md`.

After this source checkpoint is published, execute only
`python3 research/issue24-round5/scripts/run_dynamic_matrix.py` once.
`DYNAMIC-MEASUREMENT.md` freezes 80 throughput and 24 latency rows,
including native churn, full-degree exceptions and pure-point controls.
There is no dynamic timing evidence at this freeze. Preserve every result
and error; do not rerun either completed earlier gate or the scalar matrix.
The runner refuses to overwrite evidence, checks paired native observations
and final states, and binds source/binary hashes before and after execution.

Adaptive leaf completion is a separate proof-only continuation. It must be
independently reviewed before publication and supplies no runtime result.

## Historical R4a: native borrow type correction

R4 source `5ea541e1f539a662b3a74b5e3faacbdf90167472` reached compilation
and found two identical generic return-type mismatches: inference chose
`View<Box<V>>` from `&entry.payload` instead of `View<V>`. No tests ran.
The complete failed compiler receipt is retained as
`evidence/dynamic-checks-compile-failure.json`. R4a uses explicit
`entry.payload.as_ref()` in both getters; it does not change the algebra,
trace, allocation or ownership model. Publish this correction before the
next new-crate execution. Earlier successful scalar evidence is untouched.

## Historical R4: dynamic-native source freeze

R3 is published at `3fd25503cb614ec2ed64e7c20859d7594a2da523`. The new
dynamic membership proof and independent review are complete. The separate
`dynamic/` crate implements full exact keys, non-Clone payload ownership,
insert/delete/relabel/point metadata changes and state-dependent row actions,
with actual current exception discovery charged. No new runtime evidence is
claimed at this source freeze. Read `DYNAMIC-EXECUTION.md` and run only the
declared `scripts/run_dynamic_checks.py` after publication.

The earlier scalar matrix and ten tests remain completed historical evidence.
Do not rerun them. The next dynamic matrix must have its own frozen contract,
bound and source/binary receipt; it cannot be pooled with the scalar ns/unit.

## Historical R3: first matrix complete; dynamic membership continuation

The one source-bound matrix at `466fac632637e0e1a149b2c37a242685695a83a2`
completed all 236 rows. `evidence/matrix.provenance.json` verifies source and
binary before/after, logical affinity `[0]`, all finite commands and actual
cycles-probe failure `ENOENT`. `evidence/summary.json` independently validates
200 throughput rows, 36 latency rows, 67 matched checksum groups and all
2,359,296 aggregated latency observations. Do not rerun it for nicer timings.

The mixed 32x1024x1 grid has median eager/factored times 627.321/36.815 ns
per composite operation; all five seed pairs favor factored maintenance,
but per-run ranges are very wide. Pure-point and zero-feedback controls
do not establish a uniform win. Read `REPORT.zh_CN.md` and the numerical
review before making any claim. No formal physical/PMU or whole-engine
performance result exists.

Next work is new, not a repeat: derive and test dynamic current membership
with `H=H0+E`, native keys/payloads, exact insert/delete/reclassification and
charged current exception rows. Full rank can still have a sparse exception
representation. The adverse case is growing current exception support, not
elapsed history. Freeze that separate prototype and contract before execution.

## Historical R2: executed correctness and frozen hardware matrix

R1a `afa5eb5c6d33b8d6382176f68533e502c94b818b` completed the declared checks.
All six action tests and four native/chart tests passed, with fmt and strict
Clippy for both crates. The independent finite oracle checked 6,432 cases:
3,106 feasible, 32 cache-only obstructions, 253 blind-overwrite escapes from
the incorrect delta-only observation condition. These scoped counts are
not general-dimension proofs. Exact stdout and hashes are in
`evidence/checks.json`. Do not rerun these successful checks on recovery.

The compiled action binary SHA-256 is
`dabc2b3e578821021893bc1a81efa1a23d7a20df25dc52eb8d88c415caa3d55e`.
Independent inspection of its actual timed loops is recorded in
`review/CODEGEN-REVIEW.md`; eager SIMD writes and factored scalar updates
are present. No new timing has run at R2 source freeze.

After publication, run `python3 research/issue24-round5/scripts/run_matrix.py`
once, then `scripts/summarize.py`. The exact 236-row budget and cost boundaries
are in `MEASUREMENT-CONTRACT.md`. Neither runner nor binary may be changed
during the matrix. Do not run another benchmark concurrently. Preserve all
results/errors and do not replay a completed matrix for better numbers.

## Historical R1a: runner path correction before new execution

R1 source is `45b88f4b081f73df96016937981da141b57486a7`. Its first driver
invocation stopped before any compiler/test/checker command: the repository
root was selected one directory too high. The original startup failure is
retained in `evidence/checks-startup-failure.json`. R1a changes only that
driver path plus this recovery/evidence record. Neither Rust source nor the
mathematical witness changed. Publish R1a before invoking the corrected run.

## R1: reviewed source before new execution

R0 recovery was published at `14c70ddad1e86a4a489cb9c11f951d8c60c39be8`.
The next checkpoint freezes the three theorem files, independent reviews,
two Rust crates, and `scripts/run_checks.py`. Its actual SHA is recorded
in #24 after publication. No new compile/test/benchmark result is claimed
by this source checkpoint. `EXECUTION.md` is the finite next-run contract.

The proofs have independent human-readable review, with collaborative
authorship disclosed. The native TTL and rank-two chart witnesses received
a separate source review from their nonauthor. No Lean or proof-kernel
certification is asserted. No old experiment is queued.

After publishing this source, run `scripts/run_checks.py` once. It writes
`evidence/checks.json` and refuses to overwrite prior evidence. Inspect the
complete output; on failure retain the receipt and freeze any source fix
before a targeted new execution. Do not proceed to timings before correctness
and compiler gates succeed. The measurement matrix still needs its own frozen
runner and finite contract.

## Historical recovery checkpoint R0

Status: ACTIVE. R0 records recovered state and a provisional construction;
it does not claim new executed evidence or a completed theorem.

1. Verify Issue #24 and branch
   `research/issue24-dynamic-information-20261129` against the latest published
   SHA before making further commits. Preserve the parent research branch.
2. Read the parent `research/round2-complexity/issue24/STAGE-REPORT.md`,
   `NEXT.md`, `FUTURE-OBSERVABILITY.md`, `ACTIVE-COEFFICIENTS.md`,
   `BOUNDARIES-AND-PRIOR-ART.md`, and the relevant independent reviews at C19.
3. Read #32 C4 `research/hardware-round4/SUPPLEMENTAL_RESULTS.md` and its
   source contract by exact SHA. Do not infer arbitrary-update, basis-change,
   native concurrency, durability, cache-miss or CPU-cycle evidence from its
   support-preserving scalar traces.
4. Complete the dense action-lift and bounded raw-supplementation proofs,
   checking same-state basis transport separately from actual logical bulk
   mutation. Charge control information, all query/update supports,
   source-free versus source-assisted bounds, and descriptor arithmetic.
5. Freeze the new source before its bounded execution. Pin compiler version,
   source hashes, binary hashes, full command, trace seed, controls, operation
   semantics, finite run budget and separate timing/census passes.
6. Use exactly Rust 1.100.0 / Edition 2024. The executable is available at
   `/home/agent/.cargo/bin`; PATH absence is not compiler absence.
7. Publish a separate evidence checkpoint and update #24/#19 with its actual
   SHA. A checkpoint number or intended push is not evidence of publication.

No old tests or historical measurement matrices have been rerun. No new
benchmark or formal proof checker has run at R0. No background execution is
promised by this recovery file. Independent agents' draft work must not enter
a source freeze without inspection.

Publication follows the parent `research/round2-complexity/PUBLISH.md`:
explicit file contents, exact parent, non-forced update with expected SHA,
fetch and verify published tree, then synchronize only this owned checkout.
