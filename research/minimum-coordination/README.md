# Minimum necessary coordination — round seven

Continuation of Issue #33 from the complete round-six checkpoint
`2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`. Baseline is
`306d40af3cbf2fa591ddc7735064078ce2000903`. Exact Rust **1.100.0**, Edition **2024**.

The acceptance objective is the user's complete-engine goal: under equivalent
semantics, correctness and durability, improve throughput, CPU, memory and
P95/P99/P99.9 against strong Kevy Embedded, Redis and Valkey controls. This
particular package studies the native in-memory coordination component. It
does not label a native callback store equivalent to a byte/protocol backend,
claim that a microbenchmark settles the engine comparison, or change persistence
guarantees. F/#42 owns that integration/comparison. Novelty is not an objective.

## Completed outcome

**Keep Baseline as the general default.** The 390-process campaign completed all
258,000,000 operations and retains every run, including regressions. Source was
frozen at `5caadf003f938fecbd262fdb0e618f2c823fde15`; the campaign must not be rerun
merely to restore context. Finite batches and shared-guest scheduling limit
service-tail conclusions. There is no new claim of an engine-level win over the
three external controls.

The only recommended adoption patch is
[adoption/rejected-candidate-drop.patch](adoption/rejected-candidate-drop.patch):
8 insertions / 4 deletions in two methods. It carries rejected native ownership
through the existing return value and destroys it synchronously after unlock.
Its focused semantic validation is separate from the performance campaign;
there is no measured throughput or tail claim for this final shorter patch.

The initial guard-array bundle removed one allocation but did not establish a
net win. **Do not adopt `minimal-baseline.patch` or `candidate-store.rs` as the
final recommendation.** Fair, Mutex, Inline and Parked remain research controls,
not additional product modes.

- [Chinese report and decisions](REPORT.zh_CN.md)
- [Minimal F handoff and semantic boundaries](F_HANDOFF.md)
- [All conditions and ranges](MEASUREMENTS.md)
- [Raw campaign, exact histograms and receipts](results/campaign)
- [Independent numeric audit](review/CAMPAIGN_AUDIT.md)
- [Final printed-number and claim review](review/FINAL_CLAIMS_REVIEW.md)
- [Final semantic review](review/FINAL_SEMANTIC_REVIEW.md)
- [Artifact integrity receipt](review/FINAL_INTEGRITY.json)
- [Final adoption validation](adoption/VALIDATION.json)
- [Current recovery instructions](RESUME.md)

## Restored evidence, not work to repeat

- P round six: `2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`, 444 completed
  formal processes, read-hotspot benefit and mixed-reader/hot-writer regressions.
- F: `564a15be867ba8c7c8d2f621bf1d637641317dce`, all completed matrices and
  negative cases retained; no complete default replacement accepted.
- Q: `dcd79a70eea2dbd3939fddb242e87d7d79342efc`, ordinary inline native storage
  does not need permanent pointer stability; cache/hash costs remain conditional.

## Historical source-freeze hypotheses

1. Const-N transactions allocate a `Vec` solely to hold lock guards. Use a
   safe fixed array of guard handles and the already required sorted footprint.
   Native values and retired records remain out of this extra stack array.
2. An unused `insert_if_absent` candidate is currently destroyed inside the
   callback/lock. Keep it in an outer `Option` and move it only on acceptance.
   The rejected candidate can then be destroyed after lock release.
3. Existing mature admission policies are controls: a same-table Mutex, an
   explicit fair transaction unlock, original Inline and Inline with parked
   writer admission. These are separate research builds, not proposed runtime
   modes or an accumulated production design.

`controls/stack.rs` (under `controls/src`) implements the two deletions;
`candidate-store.rs` is the corresponding production-file candidate for patch
verification. `scripts/derive_controls.py` derives all controls from fixed Git
blobs, so reviewers can inspect each change. All parent source/data remain intact.

These bullets describe the initial experiment, not an adoption decision. The
final Drop-only patch instead uses the existing generic result R, with no outer
Option capture. The complete findings and boundaries appear in the links above.
No main merge is part of this continuation. See `RESUME.md` and `EXPERIMENTS.md`.
