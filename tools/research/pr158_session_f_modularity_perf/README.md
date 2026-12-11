# Session F — same-source capability cost study

## Status and question

This directory prepares a new experiment; it contains **no real performance results**. Preparation runs only source inspection, Python syntax/AST checks and synthetic negative controls. It must not be described as an executed benchmark, a successful build, or proof of a performance benefit. Root reviews and publishes the dedicated branch separately.

The fixed production source is **`b266f875110e982443b9a03512973e52739253b2`**. Both arms use exactly the same checkout, source hashes, `Cargo.lock`, target path, compiler and profile. The experiment variable is compile-time capability selection:

| Arm | Cargo selection | Actual expected server features | Expected core feature delta |
| --- | --- | --- | --- |
| A / A1 / A2: full | default features | cluster, default, probabilistic, replication, sentinel, timeseries, vector | core replication present |
| B: reduced | `--no-default-features --features vector,timeseries,probabilistic` | probabilistic, timeseries, vector | only core replication removed |

Both core builds retain **fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries and vector**. Core JSON/Search dependencies and normal Lua remain present. This is not a “minimal core” comparison. No persistence feature or unrelated local default is dropped to improve numbers.

Both services run **standalone** with identical command-line parameters and no replication, Cluster or Sentinel runtime configuration. The runner has no Cluster fixture and rejects any surface other than standalone before reserving a port or creating a process.

Results, once actually obtained, describe the inactive distributed-capability cost at this one F source. They do **not** establish full-default nonregression versus old `256f8cab`, `3207c15`, main, or a different release profile. A's JSON/Lua/Search integration and any later composed source require separate validation. This is the F-only source boundary.

## Frozen measurement protocol

Four cases: GET and MIX50 × C1 and C4, TCP, P16, 32-byte values, 64 keys per client. All keys retain the original `{f-bench}` OWNER prefix. This is native Memory throughput; no WAL/Sync, crash durability or distributed-throughput claim follows.

The exact Rust `tools/redis_compat/pr158_performance/driver.rs` and wire/topology/sampling helpers are unchanged from the health experiment actually run as 48771154880. Their individual hashes are in `modularity_contract.py`. The driver seeds and warms its keys, checks exact responses, emits ready/measured barriers, and verifies final native state before exiting successfully. It is compiled once as a shared std-only wire client, edition 2024, `--cfg wire_only`, O3/off/debug0/CGU128. Neither arm uses a separately tuned client.

Each case has **six A/A pairs followed by six A/B pairs**: 48 A/A cells, then 48 A/B cells, 96 total. Each case has three starts in each direction for each stage, with deterministic per-block case order. All A/A cells use the exact same frozen full ELF bytes. No A/B fixture is created before A/A passes.

The validity gate is unchanged: per-case median paired A2/A1 for throughput and service CPU/command must be within **[0.95, 1.05]**, pooled batch P99 within **[0.85, 1.15]**, inclusive. Missing/duplicate/zero/nonfinite data fail. A/A failure keeps all original evidence and stops before A/B. There is no retry, pair deletion, threshold adjustment or drift subtraction.

Budget: at least 1000 ms measured time and 1000 pooled batches, with per-client minimum `ceil(1000/C)`, maximum 5000 ms and one million batches. Budget values are frozen and checked at entry. A slow arm can take longer to reach the minimum sample count: do not claim fixed equal arm durations merely from the one-second minimum.

Throughput uses driver measured seconds for C1 and the all-client release/measured wall barrier for C4. Histograms pool counts, not per-client percentiles. P99 is a nearest-rank whole-P16-batch histogram upper bound, closed loop, without coordinated-omission correction. It is not single-command or production P99. Client scheduling/release skew and per-client duration/counts are retained.

Service CPU samples lie between ready and measured barriers, before final verification. RSS/PSS are measured-end process endpoints, not allocation counts or steady-state/peak-memory guarantees. Every pair's raw values and signs remain available, including adverse standalone/memory changes. Six pairs are descriptive and do not automatically provide statistical significance.

## Connection capacity, resource ownership and clocks

Every arm starts its single native service with positional **maxclients=128**. Before creating a driver, the harness holds five connections simultaneously, reads real `CONFIG GET maxclients`, requires the exact value 128, and runs two PING rounds over every held connection. All sockets close before the fixture yields. `connection-capacity.json` keeps original replies, open/closed records and failure evidence. The old erroneous CPU-count connection-limit configuration cannot silently return.

Each cell reserves a unique data port; no Cluster bus port or peer service is started. Every client is waited with required zero exit code. Fixture ExitStack callbacks terminate and wait for the service, escalating to kill/wait on timeout. A failing cell retains its partial driver/topology/capacity evidence. The outer CI wrapper kills and reaps the complete child process group on failure/deadline. No independent after-run OS census is claimed from completion receipts alone.

The workflow explicitly allows the same constrained-runner CPU-sharing policy as the health protocol. Exact masks, SMT siblings, physical overlaps, model/cgroup observations, client assignments and original affinity are retained. The single owner and orchestration process may share a physical SMT group; C4 may share client cores. Affinity does not reserve host cores. Do not infer exclusive-core scaling or production tail latency.

CI clocks are explicitly labelled **CI-runner UTC**, not clock-tool time. The measurement entry point receives an external UTC anchor and advances it with monotonic elapsed time. The known local preparation-host wall-clock offset is never used to claim a real run timestamp.

## Builds and feature/source attribution

`modularity_build.py` derives the full-service artifact freezing behavior from the retained Session B `build_full.py`, but uses a separate schema and exact full/reduced CLI. All departures are explicit; it is not relabelled as the unmodified B builder. Both full production builds run serially at the same absolute source/target path with rustc **1.100.0**, `--offline --locked --release`, global O3/LTO-off/debug0/CGU128, jobs=2, incremental=0. The full arm's ELF and actual dependencies are copied before the reduced build can replace any target output.

A new CARGO_HOME is used, ambient profile/RUSTFLAGS/wrappers are removed, and source/ancestor Cargo configs are rejected. The wrapper fetches locked dependencies once before offline builds. It starts from a fresh dedicated work root and never cleans or reads local previous ELFs. A shared heavy lock serializes full build, reduced build, wire build and measurement on that runner.

Every actual Cargo production artifact is retained and checked: core lib, service lib and service binary, exact features and release profile. `identify` binds the manifest back to the original Cargo JSON file, checks that raw feature artifacts agree, and rehashes the frozen service and dependency bytes. Removing JSON/Search/local defaults, enabling any distributed feature in B, swapping arm labels, changing source/profile/compiler/target/dependencies, or altering raw Cargo features fails the contract.

Only the two exact core/service output artifacts may differ in the frozen dependency closure. Every other dependency binary, its target profile and feature metadata must be identical. The same-source comparison requires both source maps and `Cargo.lock` to be byte-identical. There is no production patch applied between builds.

The artifact uploader retains successful and failed evidence with `if: always()` and errors if no files exist. Actual `.rlib`/proc-macro dependency bytes are intentionally omitted from upload to bound size, but their build/preflight/inventory hashes are preserved. A later offline review must distinguish receipt validation of those omitted bytes from actual rehashing. Both service ELFs and the shared wire ELF remain in the initial CI artifact.

## Files and provenance

- `modularity_contract.py`: fixed source, exact features, Cargo arguments and original helper hashes.
- `modularity_build.py`: dedicated full/reduced production builder and raw Cargo artifact freezing.
- `modularity_receipts.py`: strict exact-delta comparability and shared original wire receipt validation.
- `modularity_perf.py`: standalone-only fixture and inherited measurement/capacity/barrier/cleanup logic.
- `modularity_ci.py`: frozen-input verification, same-path serial build/wire/measurement orchestration, failure receipts and inventory.
- `modularity_static_checks.py`: synthetic byte receipts, source/AST tests and negative controls; any real subprocess attempt is rejected.
- `protocol-origin.json`: frozen budget/gate and exact original function-source hashes; historical AST hashes are retained but are not the cross-version identity gate.
- `upstream-origins.json`: SHA/commit provenance of the actual health input sources.
- `workflow-contract.json`: dedicated branch/workflow identity.
- `input-manifest.json`: exact input file hashes, including workflow and this README; excludes itself to avoid a circular hash, while Git and the outer input inventory bind its bytes.

## Review / static command

Run only this during preparation or review:

```bash
python3 -B tools/research/pr158_session_f_modularity_perf/modularity_static_checks.py \
  --repo /path/to/clean-b266-checkout \
  --scratch /path/to/dedicated-static-tmp \
  --report /path/to/static-checks.json
```

This runs no compiler, server or wire process. The preparation report is separate from a future CI result.

## Future execution command — not executed during preparation

After root review, publish the complete bundle on branch **`research/pr158-session-f-modularity-perf-20261211`**. The dedicated workflow `.github/workflows/pr158-session-f-modularity-perf.yml` has only that push branch/path trigger plus explicit workflow dispatch. No publication or dispatch is performed by preparation.

The workflow will invoke:

```bash
python3 -B tools/research/pr158_session_f_modularity_perf/modularity_ci.py \
  --repository "$GITHUB_WORKSPACE" \
  --work-root "$RUNNER_TEMP/pr158-f-modularity-work" \
  --output "$RUNNER_TEMP/pr158-f-modularity-results" \
  --clients 1,4 --total-timeout 3000 --build-timeout 1200 --measurement-timeout 900
```

The CI entry point refuses a non-CI invocation. Before publication, any reviewed input edit requires regenerating `input-manifest.json` and rerunning the static suite. Never reuse a previous result under a different source or feature label.

## Initial CI pre-build failure

Run 48787489417 stopped before compilation because Python's `ast.dump` omitted
optional empty fields on the runner, changing the digest of identical function
source. All 12 retained harness inputs matched the published bytes; the six
measured functions also matched their original health source byte for byte.
The only gate correction compares the exact original UTF-8 function text rather
than its interpreter-dependent AST display. Historical AST digests and the
original failed ZIP/logs remain in
`research/pr158-session-f/20261211/modularity-initial-failure-48787489417/`.
No product, driver, measurement function, threshold, budget or AA strategy was
changed. This failure yielded no production build and no performance sample.
