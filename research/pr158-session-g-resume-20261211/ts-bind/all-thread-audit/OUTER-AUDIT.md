# Independent outer audit — preparation

This package audits the original all-thread private error-task run. It does not build Rust, install an overlay, launch a product, run a benchmark, or accept the product. The active study is `4f24e8b374f755b6d4341e77c2912520c3436947` (tree `b1ad9ad7599d1da5bf7b34bd6958d02311989ab4`), whose parent is prepared `7333c1cecee4058b1a877498bd643eab20797a52` (tree `0681349759dbe190fcfb68b5ba554ce7d34955ec`), itself a child of `7c6d34a2a6ebe1e12f362c3289da954a7e6b61e3`. The product pair remains exact `7b434a55b2d6718453ed5857234efed7c9eda8cb` to published independent G `0a457b40439fd92f8b18e8275fc6d7bb06031ebc`.

`outer-freeze-v3.json` records the current package. Final incremental second review is complete with no remaining static blocker; its receipt is `outer-static-review-twa-v3.json`, SHA256 `f2f512d36ef2b3bad4af666ae8b9b73edd23a3a45d8888ea1f810253940833ed`. No original artifact has been opened by this auditor. The original v1 (69,313 assertions) and v2 (69,399 assertions) pure synthetic receipts and source versions are preserved. The current v3 synthetic check passed 154,537 assertions with 42 rejected negative models, two complete profile models and explicit failure-prefix cases. These counts are not real product tests and are not added to any previous CI or resource-audit totals.

## What is independently checked

The auditor verifies the externally supplied original ZIP hash and size, streams every member to EOF exactly once (including ZIP CRC), checks the complete output inventory, and retains hash/size/magic proofs for actual ELF bodies without rereading them. Small source receipts, logs and JSON are cached. The original compressed ZIPs stay where root downloaded them.

The source layer reuses the exact `Objects` class and `compiler_argv` function from independent TS auditor `18651d998e17b6c8a9179be63faacbb8b8a4ad63a2b2c422cd72749f057d42e7`. All original tracked path/mode/blob/SHA256 entries are verified against native Git; a previously independently recorded source-digest cache is allowed only with its explicit SHA256. Lazy fetch is disabled, native object streaming is bounded at 90 seconds, and an existing object alternate may be supplied. No new fetch is attempted by the auditor.

The four/five file test overlay is independently reconstructed from original Git bytes and frozen static payloads. Original manifests, actual source before/after build and test, ignored/untracked file inclusion, fixture/study immutability, same absolute source/target paths, explicit relocation, actual wrapper/rustc inputs, O3/thin/debug1/CGU1, complete explicit service feature union, Cargo output and actual ELF bodies are bound together.

All original process launches and completion receipts are collected as a union. Missing completion is retained as unresolved. All mandatory original command, state and file receipts are required for complete scope. Original launch receipts, parsed processes and verified passes have separate counters; a missing root state leaves launch counts unknown. A complete raw collection cannot override an original failed controller state. Exact 12 ledger plus 8 trace processes per profile are required for a complete facet: 24 ledger, 16 trace and 4 logical ELF aliases over both profiles. Both builds precede tests, the twelve ledger gates precede the first trace, and the four balanced pairs retain every original window. The common runtime ELF pre/post receipt is tied to the actual retained arm body.

`outer-raw-replay.py` is a second ownership-based event model. It derives live totals with generic insert/remove ownership operations, independently sums the live inventory at every snapshot, checks allocation/zeroed/free/realloc failures, birth epoch and observer attribution, all phase counters, logical peaks, full residual lineage, fixed capacities and the original metadata buffers. It does not import producer replay code or trust `audit.json`/pair summaries as data. The producer replay is used only to generate synthetic expected values before real evidence arrives.

Complete, aborted, malformed and instrumentation-error traces remain distinct. Every raw phase and signed pair difference is kept. No percentage threshold, PSS/physical memory, valid-query, cross-node or product adoption decision is introduced. The source-bound four-worker exit guard remains a private wrong-arity lifecycle observation, not an independent OS recording or valid distributed query.

## Input receipt

Root creates one small JSON receipt after its single authorized download. `artifacts` may be a subset only for an incomplete original failure; a complete facet requires both profiles.

```json
{
  "head_sha": "4f24e8b374f755b6d4341e77c2912520c3436947",
  "run_id": 48844910011,
  "run_attempt": 1,
  "artifacts": [
    {"profile": "timeseries-only", "id": "ORIGINAL_ARTIFACT_ID", "path": "/absolute/original-timeseries-only.zip", "bytes": 0, "sha256": "ORIGINAL_SHA256"},
    {"profile": "full-service", "id": "ORIGINAL_ARTIFACT_ID", "path": "/absolute/original-full-service.zip", "bytes": 0, "sha256": "ORIGINAL_SHA256"}
  ]
}
```

The zeros and uppercase placeholders above are schema examples, not claimed artifact metadata. The two real SHA256/size/ID records must come from root's completed original download.

## Exact offline invocation after final review

```sh
taskset -c 6-8 python3 /workspace/scratch/024e410a9d99/g-results/ts-bind-first-use/outer_verify_v3.py \
  --metadata /absolute/original-artifact-receipt.json \
  --study 4f24e8b374f755b6d4341e77c2912520c3436947 \
  --repo /workspace/scratch/024e410a9d99/nazo-state-g \
  --objects-alternate /workspace/scratch/024e410a9d99/g-ts-source-audit.git/objects \
  --source-cache /workspace/scratch/024e410a9d99/g-results/ts-bind-correctness-preparation/native-source-digests-fixed.json \
  --source-cache-sha256 a69ff8ae63264b76a6c89c74fd04767ea43a8b672537b789c3588e29d488ba91 \
  --cache-output /workspace/scratch/024e410a9d99/g-results/ts-bind-first-use/outer-native-source-digests-first.json \
  --output /workspace/scratch/024e410a9d99/g-results/ts-bind-first-use/outer-review-first.json
```

The source-cache and alternate paths must exist; the auditor does not create or fetch a replacement. Output and new-cache paths must be new. A conflicting new-cache path fails before source or ZIP reads; early source failure retains the requested metadata/run/study/cache identity in the report. Preserve the first log and report. A later code correction requires a separately named result with the first failure intact. Do not rerun the original product study to resolve an auditor issue.

## Review ownership

`execution_recon` authored the new outer orchestration, overlay derivation, process/ELF/pair audit, independent raw ownership model and full synthetic scenarios. TWA authored the previously frozen Objects/compiler helpers; their copies are byte-bound to the original. TWA is reviewing the new code, and is not represented as independently reviewing its own older helper authorship. The instrument/producer replay owner separately supplied the already second-reviewed frozen fixtures. No real observation was used to design or tune the audit.
