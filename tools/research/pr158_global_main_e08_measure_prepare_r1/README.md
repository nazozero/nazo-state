# Exact main/e08 shared ordinary baseline

This package prepares one prospective measurement source kit. Preparation only reads fixed source and the completed normal-audit artifact, copies exact evidence, parses source without importing it, and generates the original Python RNG order. It never builds or starts a product. Measurement is a separate root-published workflow.

The exact products are bare main 6b95449d493b72690265a5ec23ec0c7dcad1bf8e and bare PR head e08ec3a4984c6d04eddd08bce13f3b87a95b2f20. Their normal O3/CGU1/ThinLTO/debug1 builds are from helper eace671f511089cf43b0ee74cd68e26f827804ea, run 48904456906. The successful read-only audit is ea498fe0f9a5f5573873a1e4fc55fe48007d04be, run 48907954255, artifact 16586499313. Its exact 208188-byte review and each role's eight original small records are copied byte-for-byte. This preparation does not repeat a build or claim a second product-body audit.

## Common contract

| Panel | Cases | Blocks x roles | Cells |
| --- | ---: | ---: | ---: |
| Memory |24|3 x3|216|
| Write |22|3 x3|198|
| Sync |22|3 x3|198|

All 612 cells use the original 19037-byte 3be5ffcc driver, unchanged ordinary run.py, service_launch.py, summary.py, owned_runner.py and verify_ordinary.py from the executed Zero R2 source kit. The surfaces are Native, TCP and TCP4. All nine original workloads remain: push, mixed20, mixed50, queue8, queue8192, get, set, nx_fail and hash50. Original exclusions remain: durable queue8192 and TCP4 push/queue. The parameters remain 500 ms, at least 1000 batches per client, max 60000 ms, 64 keys, 32-byte values, pipeline 16 and three blocks. P0 and P1 are the exact same main ELF inode; C0 is exact e08. Random order is generated and byte-pinned before any measurement, then recomputed by the unchanged scheduling function in each job.

The 4096 MiB WAL cap and storage reserve are inherited unchanged. Existing TCP/TCP4 budget values are copied exactly. Native's one-client budget equals the corresponding one-client TCP budget with identical size/key/pipeline parameters; the original run_cell formula and actual post-run budget checks remain. No sample, time, reply, final-state, reopen, ownership or histogram gate is relaxed.

Main has no Commands/Request/Lua API. No substitute is added. Its actual three-ELF normal artifact and e08's six-ELF normal artifact are both completely imported and checked. Only actual ordinary manifests are localized. Each retains its own complete default dependency and feature closure; e08 keeps all ten service/nine Native markers. Their intentionally different closures are independently validated rather than normalized. Both used the same original source-directory spelling. The shared original wire-driver ELF was actually identical.

Each job retains all raw samples, histograms, protocol/exit/resource records, adverse blocks, two candidate-to-baseline contrasts and the main-to-main A/A contrast. Native CPU/RSS/PSS include the driver; TCP/TCP4 measure the service process. P99 is a pooled whole-batch histogram bound, not per-command or cold-start latency. Comparisons stay within each job.

## Scope and remaining work

This is a 32-byte/64-key ordinary baseline, not global completion. Large values/objects and separate INCR/MSET workloads are not covered by the frozen driver. Active Search, JSON, Vector, TimeSeries, Probabilistic, Replication, Cluster and Sentinel behavior/performance, cold-start cost and further scales need their own existing or subsequent reviews. No optimization candidate is stacked onto either bare revision. Passing source preparation, import or semantic gates is not performance acceptance.

The normal archive importer preserves original full tar inventory/body hashes, raw Cargo/profile/freshness checks, exact three rustc commands and source-specific feature contracts. Unarchived transitive library bodies are not rehashed; their captured build/link identities remain explicit producer evidence. The subsequent measurement job rechecks the exact original archives and all executable bodies before starting a product.

The preparer's transport and source-chunk exporter are reused unchanged. Complete and failed preparation records remain separate from timing results. Generated sources and publication maps are reviewable before the root activates the measurement workflow.
