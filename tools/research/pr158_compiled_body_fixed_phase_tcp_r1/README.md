# Compiled-body fixed-call TCP supplement R1

This is a new source-only execution kit, not an executed108-cell result. Root's separate std-only type/link gate passed in run48907365632; it executed no client or service. It starts from the immutable14-file fixed-phase draft, receipt blob4febd42480b1d57e91bb0c34f5ad3c19afa02fce. The nine Rust/Lua client files and reference vectors are unchanged. The original1377 warm/persistence study is independent; its durations, sample floors, budgets, histograms and failures are unchanged.

## First gate and schedule

Use python3 link_gate.py --rustc <absolute real Rust1.100.0 compiler> --output <fresh-directory>. The gate invokes one std-only O3/ThinLTO/debug1/CGU1 rustc link, without Cargo, extern dependencies, product rebuilding or ELF execution. Exact compiler/source identities, logs, status and owned-group quiescence are recorded. The preliminary root-published type/link gate is separate from measurement. The full job downloads its exact776893-byte artifact16586498818, verifies the whole ZIP and all four members to EOF, then checks the original link.json source/flags/compiler/quiescence and known2687456-byte ELF. It reuses that client without another compiler invocation. The source author has not read the dynamic link.json yet; every assertion must pass before starting a product.

There are108 serial fresh Memory service cells:72 ordinal cells (four fixtures, EVAL/EVALSHA, three roles, three blocks) and36 lifecycle cells (four scenarios, three roles, three blocks). p0/p1 hardlink the same parent server; c0 uses the candidate; every role uses the same new client ELF. A SHA256-defined fixed schedule puts every role in all three within-case positions across the blocks. No retries, phase truncation or performance-based row deletion is permitted.

TCP is the only enabled surface. Embedded is outside this kit because archived normal dependency rlib bodies are unavailable. There is no allocator observer or product benchmark hook.

## Existing normal artifact contract

Normal run48889840222 produced parent artifact16579577597 (common639b16925e0bbbf395a519a79e58d81310f922b8) and body artifact16578578067 (candidateebe138e483e6f00db40a590fb00779f72773182e). Builder27e5f37d4d0e51001d1cefe89327ddce89d7a216 used checked-in default O3/ThinLTO/debug1/CGU1 for service and Native.

The importer is the executed ZeroR2 importer with only its description, binding schema and actual outer schema replaced. It checks every inner archive member, six ELF bodies, original source/tree, fresh normal Cargo artifacts, original14 helper sources, actual core/service rustc command lines, full feature/profile contract, all five original driver links and cleanup. It reuses no CGU128 artifacts and executes none of the original drivers. Dependency rlib identities are captured producer metadata; their absent bodies are not newly verified.

The complete prior audit is exact commit6a4bed84e2002d12250b7210bcf80237d24f929b, path tools/research/pr158_zero_r4_ci_measure_r2/evidence/normal-audit-review.json, SHA2568c960f21321ece0727686310947ea7abaaac8708712cac43370e67276bcfc927, group lua_body. The importer enforces the actual records instead of trusting a PASS label. Full service10 and Native9 markers, including replication/search/Lua and fixed-clock, are preserved without normalization.

## What each interval means

EVAL begins on a fresh service without an initial SCRIPT command. The five anchors are harness_ready, transport_connected, call_1, call_2, call_3. EVALSHA also preserves SCRIPT LOAD and its PING fence, followed by three separately observed invocations. Every later EXISTS, NOSCRIPT, FLUSH, re-entry and transport-drop phase is also retained. transport_connected marks the client's completed handshake, not an application-level accept/constructor acknowledgment; deferred connection work can remain inside the first external call interval.

Fixtures are tiny source, parsing-heavy source, a72KiB used string, and an equal-source-width large comment. Source length is not retained bytecode capacity. Lifecycle scenarios exercise501 ordinary EVAL sources,501 explicitly loaded sources,32 alternating flush rounds, and86 distinct48KiB literals totaling4,227,072 literal bytes. Every complete response is checked. A multi-command lifecycle Batch has one whole-Batch wall interval, not independent cold latency samples.

Public APIs expose no cache-hit/export/import/fallback/retained-capacity counters. Ordinals2/3 are not called proven hits. Deliberate import failure and an Arc held across FLUSH require separate private oracles. No allocation-count claim is made.

## Complete external cost and ownership

Before every ACK, the collector records both processes' CPU clock, clock resolution and monotonic capture bounds, raw status/smaps_rollup/stat and observed task comm/status/stat/schedstat/affinity. A disappearing task is recorded, and snapshots are explicitly non-atomic. The Linux per-process CPU clock includes all threads; a live-TID sum is not substituted.

Between-checkpoint CPU includes scheduling, ACK/protocol work and service epilogue/background work. Rust call wall time includes writing, reading and checking the complete reply. Neither is compiler-only time. Fixture/request preparation happens before harness_ready, so its startup CPU/memory and full client waited-child CPU remain visible rather than disappearing from total cost.

After terminal complete the client must close stdout, exit0 and be reaped. The service is sampled again and then killed/reaped by the unchanged launcher. Serial RUSAGE_CHILDREN deltas cover full client and service user/system CPU including exit. Its cumulative maxrss is not a per-cell peak. Live RSS/PSS and signed changes are neither allocation counts nor destructor balances. Planned SIGKILL does not run or prove service Rust destructors.

Actual allowed CPUs are split into first-half service CPUs and the first remaining CPU for one client. Leader/TID masks are recorded. No global host exclusivity or physical-core isolation is claimed.

## Failure and result handling

The exact owned_runner supervises measurement in its own group; compilation and its owned-group evidence belong to the prior successful type/link artifact. Server/client stay in the measurement group without nested setsid. The original launcher sets the real CLI connection limit to max(clients+1, service CPU count), not an I/O-worker count.

Driver reads are nonblocking and bounded. Fixed limits are phase60s, cell180s, TCP read/write30s, the historical compile600s, outer70min. These are not adjusted after outcomes. Any bad reply, count, missing/extra phase, affinity failure, timeout or exit failure retains the prefix and failed cell and fails the job. If cleanup is unproven, only receipts/frozen inputs are retained and no live outputs are hashed or archived.

After quiescence the job checks source and server/client hashes again and inventories every raw file. Original normal product ELFs are not duplicated into results; the new small client and its link evidence are retained. After imports,512MiB is reserved for raw evidence. Only one fresh Memory service is live at a time.

Output raw/panel/cell-*/ contains exact stdout, ACK events, resources, logs and exits. runs.jsonl contains all108 cells on success. paired-costs.json includes c0/p0, c0/p1 and same-ELF p1/p0 for every phase metric and all three block values. Zero or signed-delta denominators remain with null ratios. All higher/lower outcomes are retained.

There is no P99, warm throughput, cache-branch or acceptance result. Three fixed-call observations are descriptive. The bundled verifier is the author's check; independent actual review remains necessary.

## Deployment

Deploy every publication row, including identical workflow copies inside the helper and .github/workflows. source-pins.json excludes itself and the separately frozen artifact-pins.json to avoid a digest cycle; artifact-pins binds the source-pin map. Root alone publishes and executes. No compiler, product, Python helper or CI was executed by this source author.

