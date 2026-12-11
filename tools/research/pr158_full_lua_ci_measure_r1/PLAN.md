# Full Lua worker and optional-capability CI measurement R1

This is a new, source-only measurement adapter. It schedules a fresh 240-cell panel from three already built normal O3 artifacts. It compiles no product, edits no original ELF or artifact manifest, and reconstructs no lost sample. Actual execution and independent raw-result review are pending.

## Fixed sources and comparisons

| Logical role | Product source | Original archive role | Builder | Measured directory |
| --- | --- | --- | --- | --- |
| head | ff77e624151ad976ce7ef4440fe2a95b3e96c507 | head | R3 | head0000 |
| worker | b4778fa5ef1e56a2c4c827c92e63573709d945a0 | lua | R3 | worker00 |
| optional | 777b34d41a4ee76b7d3711656dc305e1cc6705f5 | head | R4 | optional |
| workerAA | the exact worker artifact above | lua | R3 | workerAA |

All four directory names contain eight ASCII bytes. The two worker roles use the same executable bytes in distinct directories. No additional artifact is downloaded for workerAA. Compare worker/head, optional/head, optional/worker, optional/workerAA, and the workerAA/worker A/A variation within each identical case and block. A favorable subset or passing functionality is not performance acceptance.

The fixed input contracts are in `PRODUCTS`: exact source/tree, original CI harness commit, run/artifact, original role, complete quiescent tar SHA256 and byte count, original build-manifest SHA256 and builder revision. Head and worker come from run 48792679516. Optional comes from run 48816346129. Worker archive paths really begin with `lua/`; they must not be relabeled as `head/` in the original data. Original archive records, complete member inventories and inner/outer CI receipts must agree before any product starts. All member hashes, normal artifacts, source identities, profile fields, executable bytes and companion records are checked. The local draft artifact name was verified against the pinned optional-build workflow declaration: `pr158-o3-optional-lua-head-48816346129`.

## Exact full-build compatibility

The manifest reader is the unchanged audited 14-file `pr158_service_build_r4` bundle. Its exact current hashes are in `r4-required-hashes.json`. `r3-required-hashes.json` is byte-identical to Bootstrap R2 and must exactly equal that reader's embedded legacy hash set. The reader accepts legacy R3 only for the exact head and worker source/tree identities. It checks the actual normal Cargo artifact stream, all local producer paths/freshness, compiler profiles, package/target identities, dependency variants and the full service build-script/lib/bin roster.

Full R3 service features are default, json, probabilistic, sentinel, timeseries and vector. Full R4 adds the explicit service `lua` marker. Native features remain fixed-clock, json, key-watch, persistence, probabilistic, search, timeseries and vector; the Native default marker is absent. The audited comparison removes only the one proved service marker from copied comparison records. All other actual normal dependency features, target/profile fields and multiplicities must match. No original artifact feature list, `source_hashes`, library anchor or binary is normalized or rewritten. The raw and comparable contracts are retained per role in metadata and checked again after the panel.

All products retain the recorded CI O3/ThinLTO/debug1 profile, Native codegen-units 1 and service override 128, exact compiler/Cargo/wrapper and relevant environment. The importer requires Ubuntu 24.04 build runtime evidence. This is a full-build isolation experiment; it does not measure a feature-disabled product or prove the runtime costs of every omitted capability.

## Twenty cases and honest units

The first sixteen case objects are unchanged from Bootstrap R2: four surfaces (TCP with one client, TCP with four clients, EmbeddedCommands command, EmbeddedCommands borrowed request), each covering EVAL read, EVALSHA set-and-return-value, FCALL read and ordinary KV read. Every case uses one 16-byte state key per client, 32-byte values and pipeline 16. The existing `kv/read` driver path issues MGET even with a single key.

Four additional cases use `kv/write_read`, one on each surface. Each unit issues **single-key MSET followed by MGET**, so it contains two outer commands and zero Lua bridge calls. It is a composite ordinary-KV negative control, not a single SET benchmark. The Lua EVALSHA set_value case has one outer invocation and one Lua SET bridge per unit, and returns the value. Compare like cases only; units/second is not interchangeable with outer commands/second across these workloads. Original outer/bridge counts, request/reply byte counts, alternating values, final state checks and phase formulas remain unchanged.

A proposed `kv/set_value` case was rejected during source preparation: both the frozen Rust settings parser and Python validator forbid it, and the existing KV implementation always reads back after a write. No unsupported case was executed, and neither parser nor driver was changed to pretend otherwise. Single-command SET controls are a separate future panel using the original control driver.

Twenty cases × four roles × three randomized blocks = 240 fresh cells. The case order and role order use the same seed 158 algorithm. The warm target remains 500 ms, maximum 60000 ms, at least 1000 completed batches per client, existing per-stage timeout 120 s and original payload/batch limits. A shortfall or bad response fails the panel while retaining the negative evidence. Three blocks and the minimum sample count are not a confidence proof.

## Timing, first use and resource scope

The entire R2 `run_cell`, `snapshot`, `bounds`, `validate_case` and measurement-hash functions remain AST-identical. The Rust driver, scripts, histogram algorithm, barrier sequence, process CPU sampling, final state and available reopen logic are unchanged. All TCP roles share the same head wire-driver bytes; embedded roles use their own exact normal-library-linked commands driver. Only `main` now imports the audited R4 compatibility policy and records its per-role contracts.

Every cell starts a fresh server or embedded process. Retain all phases: ordinary setup/prepare_ready; EVALSHA SCRIPT LOAD or FCALL FUNCTION LOAD preparation; first invocation or simultaneous four-client first wave; warmup; steady state; reply/state verification and exit records. Report preparation and first-use command latency, phase wall time, process CPU before Lua and through first use, startup/driver setup observations, thread names/counts, RSS snapshots and steady-state CPU/throughput/histograms. Do not hide initialization by reporting only warm results. Cold latency remains one fresh-runtime observation per cell, or four simultaneous samples on one shared fresh runtime; it is not a cold P99.

P99 is the unchanged pooled nearest-rank **batch** latency including response checks. Resource snapshots are observed points, not peak-memory or heap-allocation measurements. The launcher records service setup wall time including its bookkeeping. It must not be compared to an old launcher as pure product startup time. Memory-mode server teardown retains the original SIGKILL-and-wait policy; records prove observed exit/quiescence, not orderly persistence, shutdown CPU, leak freedom or power-loss safety. This panel contains Memory cases only. It does not add Write/Sync/reopen, compute-only or unlisted command coverage.

## Reused connection budget and owned process cleanup

The R2 launcher is byte-identical. Its explicit connection limit is `max(measured_clients + 1, len(service_cpus))`, including one readiness-probe retirement slot. On a four-logical-CPU CI host, this gives service affinity [0,1], client affinity [3], TCP4 capacity 5 and TCP1 capacity 2. The measured four-client workload and CPU policy are unchanged. The full actual affinity/topology is recorded; logical disjointness does not prove physical-core isolation or whole-host exclusivity.

The outer `run_owned`, `group_exists` and `wait_absent` functions are AST-identical to R2. The runner starts one owned session; its server/drivers start no nested sessions. Cleanup signals only its still-unreaped child group, with INT/TERM/KILL grace periods. After reap it only checks absence. If cleanup cannot be proved, only the top-level failure receipt is retained, without walking potentially active raw files. Quiescent successful or failed outputs include original protocol, samples, histograms, phase resources, exit records, partial rows/logs and any failed storage. There is no retry stitching, result filtering or deletion of adverse cells.

The previous Bootstrap R1 connection-budget failure remains a separate failed experiment. This adapter inherits the corrected R2 source and does not append any earlier successful prefix. All reset-lost local measurements remain lost; none are used here.

## Publication and root execution

Publish this directory as `tools/research/pr158_full_lua_ci_measure_r1`, alongside the exact existing `tools/research/pr158_service_build_r4` and immutable original `tools/redis_compat/pr158_performance`. Install the included workflow under `.github/workflows/`. Use research branch `research/pr158-full-lua-measure-reset2-r1`. It downloads the three exact prior artifacts and runs this new panel on one fresh Ubuntu 24.04 measurement job. It does not compile products or evade any local measurement lock.

Only source parsing, static equality checks, small-file hashes and inspection were performed while preparing this package. Root must review and publish it, execute the actual CI job, preserve the full raw artifact remotely, and perform independent identity/count/histogram/resource/lifecycle analysis before deciding whether either candidate improves the accepted head.
