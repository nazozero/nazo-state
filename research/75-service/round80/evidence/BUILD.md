# Build and source receipt

- Parent service after independent admission fix: fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746.
- Timed service source: b422cbb9fb8f03910e5bf204d002aef8721d0fac. Per-site binary SHA-256 is fixed in receipt-a.json / receipt-b.json.
- Timing reference: 49d1cd59afd024985e770cdaa101c49a762d3615, exact retained per-site ELF.
- Final `cargo +1.100.0 check --locked --all-features --all-targets --manifest-path research/75-service/Cargo.toml`: exit 0 on site A.
- Root src tree unchanged from b422cbb9; journal.rs unchanged from af3f425. This round adds only an optional journal-study control binary/dependency and research artifacts after the independent admission commit.
- Command/sync/error and metric assertions are executable in boundary80.py, performance80.py, cold80.py and summarize80.py. summarize80.py regenerates TABLES.md and summary.json from the small evidence files.
- Twelve measured deployment runs, each 100,352 commands; four additional 1,024-command sync-count controls. Each run starts a new server; one Python client/controller process per site is reused across its runs. CPU intervals exclude server startup, data setup and final validation. Do not count two communicating processes as two independent repetitions or present measured-window CPU as complete-process lifetime CPU.
- Site A and B boundary files each contain 33 records; six intentionally invalid grouped-EIO rows in each are expected to fail the unchanged suffix contract. These are counterexamples, not failed correctness tests of the adopted service.
- No binary, Base64 artifact, raw per-operation latency array or complete large log is committed.

