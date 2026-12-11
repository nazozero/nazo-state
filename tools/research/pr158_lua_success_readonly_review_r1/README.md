# Five original successful Lua panels: read-only review source R1

This source is for the original Admission Memory/Write and Lua-key Memory/Write/Sync artifacts. It uses all 900 rows across five separate jobs. Admission Lua Sync is not eligible for this helper: its original failure is handled by the separate bcd47141 diagnostic. The original ordinary 1674-row review and its unresolved regressions are also separate.

## Source delivery

- revalidate_lua_successful_r1.py: blob 8d46a8a737a971a8a05c1d424779bc0a0069622d; 31,324 bytes; SHA256 2e20811dd50a4364513b154f894ddf200fe150c106737b9cded3bcbddd84f6b6.
- source-and-inputs.json: blob 9b5985db4ef89814076276e94cbf26953213a334; 6,502 bytes; SHA256 c95db355e0d750f794bbd7ed058a189d1ad532e9ea06a9b32fae8e7f5eebf312.
- Required unchanged shared module revalidate_ordinary_r1.py: blob aa2e3622e6feb1bc8c2252dbf45e3152d63f6e08; 26,203 bytes; SHA256 bd68f35e094ad7bd4b0fa7c3a5c2812c42b2364f1abc8a55bdb04ef4185295dd.

The new Python source has been fetched back from GitHub and compared byte for byte. No Python AST check, import, postprocessing execution, product, compiler, ref creation or CI dispatch was performed by the author. The local executor remains inaccessible; these are reviewable unreferenced Git blobs.

## Five exact inputs

| Study | Mode | Run | Job | Artifact | ZIP bytes | ZIP SHA256 |
|---|---|---:|---:|---:|---:|---|
| admission | memory | 48889534556 | 150352166291 | 16578835678 | 3389276 | 817eceebd87412e0822782303abdd6ba705dbffc9d47b5914369b287877fb635 |
| admission | write | 48889534556 | 150352166368 | 16578862295 | 3842490 | 576caed63f81cf074f2bd6af408d6d9308567fab47eca8dd045ee80b42ab9cf6 |
| lua-key | memory | 48889537444 | 150352175228 | 16579035517 | 3419848 | 4f73f3ede27ecee42402e4cf3531b12f1e948a17a02f8755e36fbd34a9b7f16d |
| lua-key | write | 48889537444 | 150352175430 | 16579601394 | 3839344 | d9ae2c5793ad2e99feb57d2ebbbd57c3eb7c84bbedbfffeeac7d63726a62600f |
| lua-key | sync | 48889537444 | 150352175613 | 16579351560 | 3769445 | 90792c84eea15ca166bcf5b8e9462979fc67e914c43848323035da2f94a13b31 |

All five original jobs were freshly read through GitHub and are completed/success. This is not a claim that the new independent numerical review has already run.

Admission source kit: commit e6e3781c49d433de8d5238ec592ab940ea445cce, tools/research/pr158_admission_ci_measure_r1. Product parent d504efec7a429511fa7094a7eac15f0ec21d88a9; candidate dff1b5af5e8619265f215ffd06c7012e63384b06.

Lua-key source kit: commit a68eb42eace542200d6de8ce15279efbd013fa1a, tools/research/pr158_lua_key_ci_measure_r1. Product parent 327449d6b4a1966014c897ca0876494b349e7af4; candidate b32d5ce9f945f6544689d9c1a1a4482606b23478.

## One invocation per original job

```sh
python3 -B revalidate_lua_successful_r1.py \
  --study admission --mode memory \
  --shared-ordinary-helper revalidate_ordinary_r1.py \
  --source-kit original/tools/research/pr158_admission_ci_measure_r1 \
  --artifact-zip download/artifact.zip \
  --archive-dir download/files \
  --output review/admission-lua-memory
```

For Lua-key use --study lua-key and its exact kit. The archive-dir must be the original extraction root containing inventory.json, execution.json, plan.json and raw/panel. Acquisition receipts must remain outside it. Use the already reviewed fixed-artifact downloader and retain the original ZIP and complete raw artifact. No new runtime or build workflow is required.

The source kit includes all 60 originally pinned files plus the separate artifact-pins.json. The diagnostic output must be a new directory outside both immutable inputs. Do not replace any original plan or summary; outputs have a new identity. Always upload the separate receipt/report/metrics, even if review fails.

## Minimal reuse and unchanged validation

The shared aa2e3622 module supplies its existing inventory verification, safe original-path view, source constants and exact-Fraction histogram routine. Its main function is not invoked.

The script loads only definition modules with exact checked bytes: original builder/common.py, verify_ordinary.py, and verify_lua.py. The common module performs the original source, feature/profile and Cargo-artifact comparison. The Lua verifier uses the original ordinary close, nearest_rank and server_evidence functions. No old runner or summary main() is loaded or invoked. No original module is edited.

The original absolute panel path is mapped read-only to raw/panel; the three exact manifest paths map to lua-p0.json, lua-c0.json and lua-p1.json. Original path strings remain in all records. The original plan is unchanged. Unlike the ordinary metadata repair, this helper adds no measurement_sources entries.

The new run must reproduce the complete original verifier return value. Every original raw histogram, client count, sample floor, target duration, final state, budget, command, protocol, resource phase, server exit and reopen predicate remains in force. Source/default-CGU1/normal feature declarations and localized manifest bodies are checked; parent aliases must retain identical ELF hash/length anchors. Normal ELF body validation is inherited from the original archived acquisition/import proof, not claimed as a new body scan.

## Independent numeric work

After the unchanged validator passes, the new calculation reconstructs warm throughput from units/seconds; CPU per unit from the measured-minus-ready process samples; P99 from the complete pooled raw histogram using integer cumulative rank; and the separate preparation/first/warmup/warm CPU differences from the five raw phases.

All original summary.json parent/candidate values, 120 pairs, 40 paired medians and all 60 paired-controls.json contrasts are checked against the new numbers. The calculation uses Fraction rates/ratios and a sorted three-paired-ratio median rather than importing either original summarizer.

Each of the 20 cases retains c0/p0, c0/p1 and exact-ELF p1/p0 A/A. All per-block adverse values, all three-block adverse metrics against both parents, client counts below 10000, and batch/request/hard-time cap flags are retained. Ratios are null for unavailable or non-positive denominators; the absolute values and deltas remain, and the script never selects a favorable valid subset.

Each cell also retains all five original resource samples, thread names/counts, signed transitions in CPU/RSS/PSS/peakRSS/threads, first-call values, original client summaries, WAL bytes, declared limits and reopen scope.

## Outputs

- metrics.json: every row observation, phase transition, all three contrasts and every adverse block.
- REPORT.md: all warm five-metric contrasts and preparation/first/warm/resource tables for every workload.
- receipt.json: exact input/source identities, original successful verification reproduced, read-only mapping and any failure.
- stdout: the complete report plus LUA_READONLY_RESULT with all consistent both-parent adverse findings; no local artifact access is required to see those findings.

## Limits that must remain in conclusions

- Five jobs remain separate; no cross-host pooling or absolute-rate comparison across them.
- At least 1000 batches per client is the original reporting floor. Below 10000 is diagnostic, not a silent new floor.
- Warm P99 is whole-batch latency. First TCP4 dispatch is one concurrent cold wave on one runtime; max(first_call_ns) is not cold P99.
- prepare_ready already follows process/driver setup. Earlier process CPU totals, preparation, first use, warmup and warm are distinct; a favorable warm number does not erase first-use cost.
- measured precedes teardown. Its RSS/PSS/thread count is not a post-destruction balance.
- TCP CPU covers the service; embedded Commands/request includes its driver. The harness has no independent per-TID affinity sampling; the original server leader affinity check remains.
- Peak RSS is cumulative and resource transitions may be signed. An adverse reported value is evidence to preserve, not proof of a product mechanism.
- Write/Sync keep the original service-SIGKILL versus embedded-normal-exit reopen distinction, not a power-loss claim.
- Existing ordinary regressions, including unused-Lua LRU TCP4 Sync GET, remain unresolved. A successful Lua revalidation cannot accept either candidate.
- No products or compilers are run by this helper; complete=true means this read-only review completed, while performance_accepted always remains false.
