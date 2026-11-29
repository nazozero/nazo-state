# Resume checkpoint C5 — guarded arena source freeze

Issue #37; draft review PR #41; independent branch research/round5-integrated-state.
Production baseline306d40af3cbf2fa591ddc7735064078ce2000903 unchanged. No main merge.
Exact Rust1.100.0 / Edition2024. Pure synchronous Rust, no unsafe in either crate.

C4 measured source095bd683; complete927-row C1–C4 evidencef2584d54.
C4 side gates improve full sparse-expiry cycles, but ordinary/native/external
results do not establish a general win over Baseline/Kevy. Strong controls,
ranges and Valkey's TCP/worker-count reversal remain. External C4 has36 prefix
groups, of which24 compare multiple engines and12 are shorter Valkey-only
singletons. The follow-up independent audit clarifies that count without
changing raw rows or numerical summaries.

## New implemented source, no performance result yet

C5 arena crate keeps C4's64B48-bit directory, exact overflow multiplicities,
H1..4 gate policies, guard acquisition and logical lifecycle protocol. Native
owners reside in sparse usize-indexed Slots; vacant Slots hold their own free
chain. Prepared current-key hints revalidate occupied slot/fullhash/Key/TTL
under the new guard and can bypass the directory. No generations, unsafe
pointers or additional permanent-pinning promise. Native borrowed reads and
renewals do not clone/serialize payloads; outer Record movement on growth and
high-water vacancies are charged costs, not hidden Zero-Copy claims.

Full C5 validation:30unit+7durable+5independentsemantic=42passes in debug and
release,1ignored journal child invoked by its passing parent; debugdoc0pass.
Strictall-target/all-featureClippy andfmt pass. Initial2non-Drop discarded
record test lint errors were fixed without suppression; no semantic failure
hidden. Independent map/proof/ownership review has no blocker. External
--lockedClippy/fmt/debugbuild and16small correctness cases pass (5120formal+
1280warmup actions,zeroerrors); timings discarded. See audit/c5-validation,
audit/independent-c5, theory/ARENA_LOCATORS and external-smoke-c5.

Both native and external runners bind shared prototype/src/lifecycle.rs and
baseline/src/journal.rs, as well as all actual compiled crates, lockfiles,
runner and actualELF. C5 imports those files by path; do not omit them.

## Exact next actions

Sourcefreeze first, then execute hardware/C5_INTERNAL_PLAN.md once:240throughput
rows and60all-operation tail rows, five variants in the same executable,2sizes,
8complete paths. Prepared and ordinary results remain separate. Native steady
population runs do not measure initial construction, high-water mass-deletion
memory or large-inline growth. Preserve/inspect actualELF before laterbuilds.
Then execute hardware/C5_EXTERNAL_PLAN.md once:60throughput+60latency rows,
Baseline/boxedside/arenaside/Kevy/Valkey,1/4workers,read/mixed,three repeats.
Only one timing process or build at a time. No source edit during anymatrix.
No rerun to remove slowdata. Always retain raw binding/count errors.

Native tails:100kordinary actions or5kcomplete cycles; cycleP99.9staysnull.
External tails:100k/worker,100k/400kperrun. Three-run quantiles never pooled.
No physicalPMU, CPUexclusive allocation or verified topology. #35 remains
blocked; processCPU has10msresolution and knownPIDRSS/PSS are endpoints,not
peaks. No actualdevice power-loss or persistent performance claim.

Latest inputreview: I f069b7c3 (proofsourceb3e9), P5216c659 (source952fc563),
Qb2d44bb finite-width correction; read latest comments between checkpoints.
Pending higher-order constructions are unimplemented: u32fullhashcell,512Btile,
stablepagearena, direct transaction-ID apply and Powner-index elimination.
Do not conflate physicalslot, key-scoped WALorigin, borrowauthority and durable
commitdecision. Final results/report/independentclaimreview will update#37/#41;
main must not be merged as part of this task.
