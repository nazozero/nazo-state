# Resume checkpoint C5 — complete evidence and independently reviewed conclusions

Issue #37; draft PR #41; continuation #42.
Independent branch research/round5-integrated-state.
Production baseline306d40af3cbf2fa591ddc7735064078ce2000903 unchanged. No main merge.
Exact Rust1.100.0 / Edition2024; pure synchronous Rust, both crates forbid unsafe.

## Frozen code and evidence

Use the commit containing this file as the final C5 evidence/report checkpoint.
The measured C5 source remains
a1d8df5bbb353763d6b5a298525d4c63bb06053f.
Later report, proof-boundary and audit files do not change any measured source.

Earlier fixed source checkpoints:
C1 engineab9e8251 / runnerd386cc4e;
C2 1c6d5bbc;
C3 f55434da;
C4 095bd683.
The complete927-row C1–C4 evidence is f2584d54.
C5 adds420 rows:240 native throughput +60 native tails +60 external throughput
+60 external tails. All1,347 aggregate rows are retained; no favorable replay.
External C5 measured621,000,000 operations with6,000,000 separate warmup actions.

Actual C5 native executable SHA-256:
ce093a8c3f83e980f49af271f032733d98e7d97bdc113c5b43a22887fb21a0aa
Actual external executable SHA-256:
57d4f787ef22d554a586429cfc8a6241bfa13f5250bf9949abd1c9cfb6a36d1f

Both runners bind shared prototype/src/lifecycle.rs and baseline/src/journal.rs,
as well as all actual compiled crates, lockfiles, runner and actual ELF. Preserve
these imports in any source audit. Exact execution plans remain in
hardware/C5_INTERNAL_PLAN.md and hardware/C5_EXTERNAL_PLAN.md. Actual build and
invocation arguments are in the phase manifests. All timing/build work is done;
there is no unattended background job.

## Implemented contract

The arena keeps C4's64B/48-bit directory, exact overflow multiplicities, H1..4
gate policies, guarded borrowing and key-scoped lifecycle protocol. Occupied
slots and directory owner IDs form a bijection; vacancies hold their own free
chain. A prepared current-key hint revalidates occupancy/fullhash/Key/TTL under
the new guard. It can bypass the directory but is not a borrow right, durable
origin or old-incarnation handle. It needs no generation for this contract.

Outer Records may move between callbacks, as permitted by Baseline. No Clone
or Unpin bound is added. Inner owned buffers retain their actual allocation
while owned; permanent outer-address/pin support is not promised. Growth,
vacancy footprint and retained high-water capacity remain real costs. No
checkpoint/group-commit wrapper API or general durable-performance win exists.

## Passed correctness and independent review

C4 full debug/release:57 each. C5:30unit+7durable+5semantic=42 each, plus one
ignored journal child actually invoked by its passing parent; debugdoc0pass.
These include inherited/adapted tests, not99 new tests. fmt and strictall-target/
all-featureClippy pass. The two initial non-Drop discarded-record lint errors
were fixed without suppression. External16debug correctness cases pass with
5120formal+1280warmup actions and timing discarded.

C5 source CI at a1d8df5:
research run46257178687 (explicit Rust1.100.0), inherited CI46257178698 (its own
stable toolchain), both success. See audit/ci-a1d8df5.json.
Independent whole-contract review is audit/independent-c5.md and final report
scope review is audit/final-contract-review.md.

C4/C5 external independent non-operator scripts separately recompute all144/
120 rows,48/40 configurations,672/560 aggregate metric groups and every printed
report table, source Git blob, actual ELF and endpoint CPU/RSS/PSS calculation.
Each campaign has36 checksum accounting groups:24 compare multiple engines,
12 are shorter-prefix Valkey singletons. See audit/c4-external-independent.md
and audit/c5-external-independent.md. Per-operation timestamps were not archived;
these audits cannot independently reconstruct original within-run quantiles.

## Result and measurement boundaries

C4 sideeager/lazy sparse cycles1.976/2.080us vs Baseline27.913us at65,536keys;
ordinary/native/external paths do not establish a general win.
C5 arena-side prepared28.066ns vs boxed-side43.696ns and Baseline28.966ns.
This whole-path contrast changes40B/48B handle sizes and includes first
resolutions: 10kwarmup resolves9299/65536 handles, not every handle.
Ordinary C5 native read remains61.395ns vs Baseline34.956ns. All four external
arena ordinary-throughput medians fail to beat boxed-side. Actual codegen
retains an out-of-line prepare-builder in ordinary arena reads; this is not an
algorithmic lower bound.

Native cycleP99.9 is null for5k samples. External100k/worker gives100k/400kperrun;
three-run quantiles are not pooled. All slow tails and broad ranges are kept.
No physicalPMU, exclusive physical allocation, verified topology or cgroup quota.
#35 remains blocked. ProcessCPU has10msresolution; knownPIDRSS/PSS are simultaneous
endpoints, not continuous peaks. Wrapper child enumeration omitted Valkey and
cannot be used as the total. No actual-device power-loss or durable timing claim.

## Latest inherited work

Final read-only refresh2026-11-29 11:46:04–11:46:34UTC:
I f069b7c3d36924916228ff1df2b6bf03745fe44e (proofsourceb3e9a725),
Q b2d44bb17dd83dab6396c24504306b1cb71eec11,
P 94f52885509d9a7ae08798ee3c8f7d790ca2bac7.
P's implemented source remainsd48efac4; data2551d66e; audited result explanation
c5311d1. Its unique-death partition removed a redundant OwnerMap, not native
physical support. The latest disjoint-commit note is unimplemented conditional
theory: expected-View outcome restriction is not a physical global-CAS lower
bound, and descriptor interpretation/lifetime must be proved separately.
Read latest issue bodies/comments again before the next source change.

## Exact next work — #42

1. Freeze a new matched source, implementing direct ordinary lookup for both
   boxed and arena controls without the ephemeral prepared builder. Inspect
   actual optimized code and retain the previous path in the same executable.
2. Make positive hints equally narrow with proved NonZeroUsize arithmetic.
   Preserve current-key validation and fallback. Charge construction, decoding,
   cold first resolutions and hint-vector footprint separately.
3. Only after these controls, test a minimal direct-native table with the same
   observation gate. RELOCATION_GATES.md proves a sound incoming-only minimum
   update for known physical movement. Target-anchor conversion, actual incoming
   deadline reads, hidden relocation, large inline growth and retained vacancies
   must be charged. No descriptor or collector should be added without a need.
4. Keep paged pin-stable arenas, narrowed IDs, tiles and direct transaction-ID
   apply as alternatives, not a pile of presumed gains. P-style retained roots
   cannot point into a moving reusable Vec merely by adding generations.

Independent review is required before any main merge, and this research task
does not merge main. Do not rerun old matrices to erase adverse data. A future
formal hardware replicate needs a fresh declared plan and genuine #35 admission.
