# Hot24 unfinished-gates supplement — one separate audit

This audit resumes only the evidence gates that did not finish in the first audit of run 48856166807. It does not rerun the product, the original whole-archive auditor, numerical metrics, histograms, or full ELF hashes. The product remains the exact 7b434a55b2d6718453ed5857234efed7c9eda8cb → 0a457b40439fd92f8b18e8275fc6d7bb06031ebc pair, under the actual default release Rust 1.100.0 / O3 / thin LTO / debug 1 / CGU 1 profile.

## Original failure and unchanged interpretation

The first complete archive pass returned exit 1 on the compiler-summary representation comparison. Its full report SHA is `83057878b5571f0c94e8951830d6358f3f4386f6badfc4029eba1a3952c3dbf8`. Its one error, all original output files, complete inventory/CRC/body hashes, 2,751-entry source cache, 1,736-command union and independent 540 numerical observations remain unchanged.

A separately approved three-member diagnostic proved that the original compiler command contains the bare option `linker-plugin-lto`; the producer's derived `effective_codegen` view omitted bare options by construction. The published source adapter preserves the full effective compiler/profile/features gates and independently recreates that exact equals-only producer view. It does not ignore the original comparison.

The first mathematics already contains 24 AA stages and 21 AB stages. AA cells 15/16/17 were unstable and their 36 AB observation slots remain absent. AB cells 11 and 21 have P99 ratios above the unchanged 1.15 bound. These numerical facts are inherited without calculation or selection. Only fully completed source, semantic and schedule gates may make an existing AB adverse entry eligible for interpretation. AA instability is not attributed to the candidate. This supplement cannot declare all Hot24 acceptance, authorize another study, or adopt the product.

## New work and inherited work

| Evidence | Treatment |
| --- | --- |
| Original study/authentication/helper identity | Inherit the completed first scope and exact report binding. |
| Both product build manifests, full effective compiler arguments, actual output/ELF aliases | Finish with the published source adapter and existing 2,751-entry source digest cache; no new source hashing is permitted. |
| Seven complete ELF body SHA/size proofs | Inherit the original complete inventory and body scan. Read four magic bytes per distinct body, at most 28 returned uncompressed bytes; this is not a claim about compressed physical IO. |
| Original 1,736 command records | Bind each of the 3,472 launch/completion member identities by exact SHA/size reconstruction from the first dictionary, or a necessary bounded original-member read. This is newly derived metadata identity, not a new raw measurement. |
| Four untimed Native controls, the standalone wire oracle, and 540 present observations | Check original function/RESP/sample/DUMP/ACK-close-or-SIGKILL/reopen/network/process evidence and actual role identities. |
| Full source/function/global lifecycle/roster gates | Finish only these previously unfinished gates. Keep all 576 declared slots and all missing/unresolved slots. |
| Original numerical values, counts, histogram summaries, ratios, medians, AA/AB decisions and adverse lists | Inherit the exact first values. `gate_overlay` changes proof-status fields only; canonical original metrics must remain unchanged. |
| Inventory and full original archive stream/CRC | Inherit the first completed pass. No second inventory scan or full archive body scan is called. |

Necessary new member reads are single-pass and recorded in `reads.jsonl`, with phase labels and inherited/local/derived/new distinctions. The closed source inventory ceiling is 110,554 eligible non-inventory/non-ELF members and 962,304,377 bytes; these are ceilings, not a target or claim that all will be read. The original seven ELF bodies total 1,277,127,480 bytes and are not rehashed. New semantic binary bodies are not persisted a second time. Required text/JSON may be cached in memory, and the untouched original ZIP remains the source.

Any final evidence-close or other error retracts the derived completion/eligible-adverse flags while preserving original numerical negatives. Partial source/function outcomes and the first supplemental failure are retained. There is no automatic retry or parser correction.

## Code and authorship

New runtime consists of `hot_supplement_coordinator_v1.py`, `hot_supplement_evidence_v1.py`, `hot_gate_overlay_v1.py` and `launch_supplement_first.py`. The coordinator is by execution_recon; Evidence and gate overlay are by twa_capacity_closeout. HLL independently reviews the inheritance chain and source adapter. TWA reviews the coordinator and discloses authorship of the original Hot producer. These boundaries do not make an author's own implementation independently authored.

The component controls first passed 21 pure cases. The coordinator's first focused suite passed 22 cases / 2,391 assertions. These receipts are preparation evidence, not original-data verification. No old suite or scientific experiment was rerun. The earlier unexecuted coordinator `2fbf57fa...` is preserved by exact identity, review findings and the small diff, without duplicating its whole file in this delivery.

## Dependencies and publication

All executable paths and hashes are frozen in `supplement-freeze-v1.json`. Existing modules are referenced at their already published exact commit/path; they are not copied into this delivery:

- Compiler-view adapter: results `e2cbd99fe34ec6f5e352c31468252d5603cd4ffa`, `research/pr158-session-g-resume-20261211/ts-bind/hot24/compiler-view-adapter`.
- Functional/RESP/outer/source identity dependencies: results `093aa7f628523065bcfc16f678f722653498c97e`, `research/pr158-session-g-resume-20261211/ts-bind/hot24/full-reader`.
- Shared bounded evidence utility: results `6fda1ed39d0c4e5d7533d1f10c7998afd930acd2`, `research/pr158-session-g-resume-20261211/ts-bind/hot24/prefix-reader/hot_evidence_v1.py`.
- Native Git Objects helper: results `fa9d306cf567d8a1f3760d714e2657986e4d7b78`, `research/pr158-session-g-resume-20261211/ts-bind/all-thread-audit/outer-native-objects.py`.

The existing same-environment source files live in `g-results/ts-bind-hot-reader-preparation`; the native Objects helper lives in `g-results/ts-bind-first-use`. Python imports resolve from that preparation directory. The launcher verifies every listed module and dependency before execution. It verifies that the supplied root results commit contains the byte-identical freeze at its declared publication path, so a local preparation alone cannot authorize the read.

The original report/source cache and diagnostic inventory are referenced external inputs, not republished. Their exact SHA and path are in the freeze. Root's native repository and existing source-object alternate provide the already fetched objects; lazy network fetching is disabled. No repository migration or model-mediated archive transfer is required.

## Exact one-shot invocation

After root publicly saves the frozen delivery and supplies that real 40-hex results commit, use the frozen SHA from the delivery receipt:

```sh
taskset -c 6-8 python3 /workspace/scratch/024e410a9d99/g-results/ts-bind-hot-reader-preparation/launch_supplement_first.py \
  --freeze /workspace/scratch/024e410a9d99/g-results/ts-bind-hot-reader-preparation/supplement-freeze-v1.json \
  --freeze-sha256 FROZEN_SHA256 \
  --publication PUBLISHED_RESULTS_SHA
```

Only root's subsequent authorization permits this invocation. Do not invoke the old whole `audit()` or import/call `audit_metrics()`. The launcher applies CPU 6–8, `GIT_NO_LAZY_FETCH=1`, the existing source-object alternate and `PYTHONDONTWRITEBYTECODE=1`. The 1,800-second launcher timeout is an operational bound, not a new scientific gate.

The unique output directory is `/workspace/scratch/024e410a9d99/g-results/ts-bind-hot-unfinished-gates-first`. It contains `launch.json`, `completion.json`, `stdout.log`, `stderr.log`, `report.json`, and `reads.jsonl`. Existing output names cause refusal; no report or first attempt can be overwritten. A successful supplementary audit means only that the explicitly reported unfinished evidence gates were resolved. Read `executed_observations_outer_gates_complete`, the original missing stages, eligible AB adverse rows and `all_frozen_hot_gates_passed` separately. Candidate acceptance and future cold execution remain disabled.
