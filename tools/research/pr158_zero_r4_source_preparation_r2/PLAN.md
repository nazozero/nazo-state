# Zero generation R4: NEW recovery R2 measurement preparation

This is a new source revision. The unavailable full R1 source receipt, source-pins body and 63-entry publication mapping are not recreated or relabelled. Their known hashes and the independently recoverable R1 executable texts remain historical anchors.

## Fixed comparison

| Role | Product source | Product tree |
| --- | --- | --- |
| p0 and p1 | 5c45bdab9931321fef099f0af18342bec340ef7e | ea1fa3cfc60d50844a956451141a7289bff35eb6 |
| c0 | 54b5bb7d0c01cd43e9b4d640a39075a5ff1bdc8b | 80978c44f9529f06a90d868f7e4f6b61e504dde6 |

The normal-build helper is 5b4afb358b394deaa8f6109aa6690a7026f46c91, tree b45c355f9ab04c3746b1cf82e32d15dda7d1d465, run 48886256527. The exact product archive roles remain parent and zero. Artifact IDs are 16575741346 and 16576561300; their original ZIP, tar, normal-manifest and controls-manifest digests are fixed in source-lock.json.

This pair contains Zero generation R4. It does not contain the separate Memory::put service routing candidate, Worker affinity, lazy Completion, Lua LRU or compiled-body changes. These artifacts use the original default full-service normal build: release O3, ThinLTO, debug info 1, Native and service codegen-units 1, and no RUSTFLAGS, codegen override, CPU specialization or feature normalization. The original importer's actual Cargo/profile/feature/source/producer/link checks remain mandatory at measurement time.

The full core feature union is fixed-clock, json, key-watch, persistence, probabilistic, replication, search, timeseries and vector, without a core default marker. The full service features are cluster, default, json, lua, probabilistic, replication, search, sentinel, timeseries and vector. The new normal-artifact audit must validate the complete dependency feature contract, including multiplicity of distinct producer variants; a short feature-name list is not accepted as that proof.

## Unchanged measurement contract

The exact Worker measurement source is public commit 6ae8cb892183c7caa97c1909ab978b647961c16c. The preserved Zero R1 executable overlay applies only the prior identity/source/role substitutions. R2 retains that overlay's artifact importer, Lua runner and both original verification predicates. The R2 ci-measure.py changes only its execution/job-plan schema labels and active workflow filename. The workflow changes only publication paths, revision names and output labels; the normal product artifact names and run ID do not change.

| Independent job | Original cells |
| --- | ---: |
| Lua Memory | 180 |
| Lua Write | 180 |
| Lua Sync | 180 |
| Ordinary Memory | 297 |
| Ordinary Write | 270 |
| Ordinary Sync | 270 |
| Total | 1377 |

All original case definitions, driver bodies, command/reply validation, expected final states, persistence modes, reopen checks, run order, random seeds, three blocks, p0/c0/p1 roles, affinity policy, barriers, phase records, timers, histogram aggregation, CPU and memory observations, 500 ms target/minimum-1000 contract and every case-specific cap remain defined by the unchanged files. No new workload, changed sample threshold, longer warmup, favorable case filtering or post-hoc acceptance rule is introduced.

P0 and P1 bind the same parent executable identities. Both candidate-to-parent contrasts and that same-ELF control remain available. All adverse blocks and cold/first-use costs must be preserved. Three blocks or a favorable median alone are not acceptance of a regression-free product.

The original ordinary identity map has four entries: run.py, summary.py, service_launch.py and driver.rs. The actual runner emits three entries and the unchanged verifier excludes only driver.rs. R2 explicitly preserves and statically checks that full mapping. The earlier Admission/Lua-key R1 ordinary identity failures remain failures of their original runs. This correction does not reinterpret unrelated Lua validation failures.

## Recovery-only preparation

prepare.py performs source acquisition, JSON processing, deterministic order reconstruction and ast.parse. It does not import a measurement module, call a builder, run a product, execute a driver, acquire a heavy-work lock, upload a commit/ref, start CI or accept performance.

The script requires a separately completed, root-pinned readonly normal-artifact audit:

- schema pr158-normal-service-artifact-readonly-audit-r1;
- top.complete, groups.zero.complete and groups.zero.equal_normal_feature_closure all true;
- complete parent and zero role records with exact source/tree/harness/run/artifact identities;
- the fixed original ZIP, tar and two manifest digests for each role;
- actual complete feature/rustc evidence and all six ELF bodies;
- original small build records and new acquisition/member verification records under zero/parent and zero/zero.

The producer's Native/control-native binary is permitted to differ across the pair. The same-source Lua wire and ordinary wire controls must match within this fixed pair. The preparation report records Native identity equality or inequality; it does not substitute a Leaf candidate's Native-equality observation.

The caller must supply the actual review file and its independently reviewed SHA256. There is no accepted placeholder, old root-summary fallback or feature-only shortcut. The original runtime importer subsequently repeats its full original checks; the new audit is an additional source binding, not a replacement for those checks.

Example interface, after the actual audit has completed and root has reviewed its digest:

    python3 prepare.py \
      --audit AUDIT_OUTPUT/review.json \
      --audit-sha256 ROOT_REVIEWED_ACTUAL_SHA256 \
      --output NEW_OUTPUT_DIRECTORY

An optional --source-cache contains exact immutable source bytes under worker/, builder/ and overlay/. Every cached file is hashed against source-lock.json. Missing cache entries are read from fixed Git commits or fixed unattached Git blobs. Source requests never execute fetched text. The preparation script deliberately rejects redirects for Git source requests.

The generated kit is a NEW R2 source packet. Its final source-pins, receipt, artifact-pins and publication mapping must be reviewed before root publishes or runs it. The number and hashes of R2 evidence files may differ from the old 63-entry R1 map. R2 does not claim that historical map was recovered.

## Preserved R1 gaps

The unavailable original local derived records are:

1. the old Zero root pair review;
2. parent acquisition and member-verification records;
3. candidate acquisition and member-verification records;
4. Zero normal builder's local remote-publication.json.

Their contents are not fabricated from hash summaries. Worker publication identity is recoverable as a full parsed object embedded in the fixed public Admission derivation; it does not fill these other gaps.

The preserved old generator remains useful as source provenance, but is not run against invented local records. New audit records have their own actual execution and identities.

## Evidence and failure limits

Source preparation hashes and copies actual audit inputs, verifies they remain unchanged, checks the runtime inverse derivation, parses Python source without import, and reconstructs all 1377 planned orders. None of that is a new normal build, product correctness run, measured sample or independent performance result.

Failures preserve a preparation-status file and any partial new output. They are not converted into a completed kit. Normal source provenance, product correctness and full regression acceptance are separate gates owned by root.
