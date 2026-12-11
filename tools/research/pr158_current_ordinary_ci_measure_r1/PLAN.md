# Current 7b ordinary full-service measurement, r1

This is a source-only measurement package. The owner will review, bind the new artifact's actual digests, and execute it. There is no compilation, product execution, timing result, performance acceptance, or PR publication in preparation of this package.

## Two independent jobs

| Job | Surfaces and modes | Reference / current / exact reference A/A | Cases × roles × blocks |
|---|---|---|---|
| common | Native, TCP1 and TCP4; Memory, Write and Sync | main 6b95449 / current 7b434a / same main ELF | 68 × 3 × 3 = **612** |
| embedded | Commands and request; Memory | ff77e624 / current 7b434a / same ff77 ELF | 18 × 3 × 3 = **162** |

Each hosted job has its own process tree, affinity/topology record, imports, random sequence, output and failure status. Never combine their blocks or compare absolute latency/CPU/RSS across the two jobs as if they were one machine. Main has no matching EmbeddedCommands API; the embedded job therefore uses the actual ff77 baseline.

The workload list is exactly the original nine: `push, mixed20, mixed50, queue8, queue8192, get, set, nx_fail, hash50`. Original exclusions are unchanged: queue8192 only in Memory; TCP4 excludes push, queue8 and queue8192. Thus common contains 25 Native cases, 25 TCP1 cases and 18 TCP4 cases. No new workload or product optimization is introduced.

All cells use 500 ms target, 1000 minimum batches **per client**, maximum 60,000 ms in the original Rust loop, maximum 10,000,000 batches, 1 GiB WAL budget, 64 active/resident keys per client, 32-byte values, 8-byte keys, scalar pipeline 16, three blocks and seed 158. TCP4 keys and value width are explicitly overridden to 64/32; the runner's other defaults would be 1024/64. The barrier/process timeout remains the runner's 120 seconds. The top wrapper deadline is 70 minutes within the 90-minute CI job; a deadline failure is retained and is not retried or stitched.

Case order reproduces the original mutable-list `shuffle` across blocks and the role `sample` for each case. Role labels p0/c0/p1 have equal length; corresponding executable names and paths have equal length. The p1 files are actual hardlinks to p0's same imported ELF, not rebuilt controls.

## Exact products and distinct provenance

`products.json` pins source, tree, build workflow, build schema, helper identity and actual feature expectations independently for each product. It does not erase `default`, `lua`, `replication`, `cluster`, or any other feature marker. The full dependency feature contract is retained in the imported original records.

Main is the historical original builder artifact from run 48792679516. It first built the Native library, then legitimately reused that same core during the server build. This is not a fresh same-path paired rebuild. Its Native features are `default,fixed-clock,persistence`; the server feature list is empty. Its original manifest has native/server Cargo stages, not a normal-service wrapper schema.

The embedded reference ff77 artifact is from that same old artifact run, with a single normal full-service Cargo invocation and its actual core union. The ordinary `controls-manifest.json` selects the original 3be5 driver. The Lua-specific driver in the top manifest is not used by this experiment.

Current7b is from run 48839094609 / helper commit 32bb15d1e316053027ba1a724ef44e1fa0176ea3. Its core used by the ordinary Native driver must be the one produced by the complete normal service Cargo build:

- Core: `fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector`.
- Service lib/bin: `cluster,default,json,lua,probabilistic,replication,search,sentinel,timeseries,vector`.

The current actual archive SHA/size, top manifest SHA and ordinary controls manifest SHA are bound separately in `current-artifact-pins.json`. The bound tar is 214,457,674 bytes with SHA256 `89c6f487c42e65896e21b2e40394c7e7961c7deaeb10a16ed46e05bcadce917f`; top manifest `c1e7a2e0aff3f76ca2a4c0df7817650a9d297c927eace9ea4c83dc681ff1e1a1`; ordinary controls manifest `c43884cbb5b282bdad1c5f6d7726e576ab8dfd4c2eed1d3cece8eee6e4d6c766`. These pins came from root's completed streaming verification; preparation independently reread the retained JSON/Cargo records and their small hashes, without rehashing the large ELF/archive payloads. The pending template contains nulls and is unusable for execution. Missing or incomplete actual pins stop before a product is launched. The final source pins must include the real pin document. The historical main/ff77 pins remain unchanged.

All products must use Rust 1.100.0 commit 0ef1bc386, normal O3/ThinLTO/debug1, core CGU1, service CGU128, no assertions/test profile, and no CPU-specific target flags. The importer checks archive inventory, actual Cargo streams, features, freshness, normal dependency before/after identity receipts and the exact executable bytes. Dependency rlibs absent from the original service archive are not claimed to have been freshly rehashed in this measurement job.

The four measurement files `run.py`, `service_launch.py`, `summary.py`, and `driver.rs` are copied byte-for-byte from the previously reviewed `unified-measure-r1`. Original driver SHA256 is `3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6`. No helper is imported or executed during preparation. The historical shared wire client from p0 is used by all TCP roles, as in the original runner; its actual SHA is recorded.

## CPU, latency and persistence interpretation

The wrapper reads the allowed logical CPU affinity on each actual CI runner, puts Native/embedded/server on the first half and TCP clients round-robin on the remaining half, and records every visible core/package/sibling identifier. The coordinator retains inherited affinity. Four TCP clients remain concurrent even when sharing CPUs. Logical mask separation is not a claim of separate physical cores or the former local 4+4 configuration. The new two jobs cannot be compared to earlier local or CI experiments as one statistical block.

Native, Commands and request CPU/memory include their driver process. TCP1/TCP4 CPU/memory cover only the server. TCP4 throughput retains the original coordinator wall denominator; its numeric elapsed value is preserved, but the adapter did not add separate raw monotonic start/end endpoints. P99 is the pooled nearest-rank upper histogram bound for a whole batch, not individual-request P99. For push, the reset DEL remains timed while the inherited throughput denominator counts 32 LPUSH calls; that convention is identical in every role.

Write and Sync use the original ordinary native WAL contract. TCP4 uses original `write-group` and `sync-group`; these are reported as effective modes and are not combined with serial Native or TCP1 modes. Every successful durable cell retains its final acknowledgement/reply checks and explicit reopen validation. Native uses normal driver exit then open; TCP uses service SIGKILL then open. This proves the specific reported process/reopen boundary, not simulated power-loss or arbitrary crash coverage.

The explicit server connection limit is `max(measured clients + 1, len(service CPUs))`. The extra readiness-probe slot is common to every role and does not change four-client concurrency or the CLI worker topology.

## Evidence and failure handling

The original success and failure paths retain all per-client histograms, parsed readiness/final replies, stderr, driver exits, numeric process before/after samples, server stdout/stderr/exit/affinity/mode records, and successful durable reopen output. Unknown launch/cleanup ownership stops evidence hashing until the outer newly owned process group is proven absent. The outer supervisor is copied exactly from the reviewed bootstrap R2 wrapper; it signals only a child whose leader has not already been reaped, then checks group absence. It never scans or signals unrelated groups.

When quiet, the wrapper preserves partial as well as complete panel/storage/log records. When quietness is unproven, only top-level failure receipts and already stable import/plan records are published; it does not hash or archive possible live output. No failed cell is replaced and no partial run is concatenated with a retry.

Post-run verification recomputes counts, per-client and pooled histograms/P50/P99, throughput from the original recorded denominator, CPU from process samples, and RSS/PSS from their actual recorded values. It also checks order, exact runtime manifests, minimum samples, duration targets, exits, connection limits, original effective mode and reopen evidence. It does not adopt any candidate or remove negative measurements.

## Publication layout

The deployment map supplied with this package lists every destination. All package files are deployed under `tools/research/pr158_current_ordinary_ci_measure_r1/`. The workflow has two copies with identical bytes: one remains in that helper directory for source-pins verification, and one is installed at `.github/workflows/pr158-current-ordinary-measure-r1.yml`. Do not omit the helper copy. The newly bound `current-artifact-pins.json`, `source-pins.json`, and all imported local Python modules must be included before triggering CI.

Later PR d349 is a different service binary. These results will describe exact 7b only. The global PR158 correctness/performance task remains open regardless of this experiment's result.
