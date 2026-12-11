# Warm public COMMAND catalog study: continuation review

Reviewed 2026-12-11 by the continuing session D. This records source/tool
validation only; no new product build, server request or timed cell was run
locally, and no warm-state performance result is asserted.

The retained uncommitted draft already fixed the metadata production pair
`646642035c36eba606498fa7ecc3f091f1c7af98` →
`3275445c947e484031b6cca34f038b63c3541c50`, full features, common O3/off/0/128
driver, Memory, four workloads, two paths and six balanced pairs. Those choices,
the workload bodies, the 0.95–1.05 throughput/CPU bounds and the 0.85–1.15 P99
bounds remain unchanged. The public COMMAND state is a new prospective factor.

## Completed review and changes

- Checked both exact Git catalog blobs: SHA256
  `1eed09b6b73a31de605a0ec224de23da58a9193259cda446d9bc60b1c90ea24c`,
  461 top-level names, 693 including subcommands, full normalized name/arity
  SHA1 `326c3a7eb5eadcc8f8d4844da85fd9f16af088f1`. The public producer emits
  the ten typed fields checked by the common driver. COMMAND reaches the rich
  catalog OnceLock; no private compact lookup substitutes for public priming.
- Made the **prospective** study require all eight A/A cases and whole-panel
  evidence integrity before any A/B cell. A complete but adverse A/A leaves
  all 96 cells, `status=inconclusive`, and `warm_catalog_ab_started=false`.
  Invalid/incomplete evidence stops the workflow. Only a passing A/A permits
  the additional 96 A/B cells. No automatic retry or threshold change exists.
  This intentionally differs from the old unexecuted draft's diagnostic-A/B
  rule and does not retroactively alter the original cold/as-is study.
- Added seven lightweight tool controls covering exact catalog source
  inventories, passing admission, an adverse single case, incomplete/duplicate
  inventories, wrong state, missing whole-panel proof, changed bounds,
  nonfinite metrics, incorrect boolean claims and cross-state A/A matching.
  They passed with Python unittest. The first local invocation used the wrong
  expected exception class in two test methods: builder `require` raises
  `ValueError`, while the tests expected `RuntimeError`. Ten subcases therefore
  errored on the intended rejection. Correcting only that test expectation
  produced seven passing methods; the gate implementation was not relaxed.
- Reanalyzed all **384 original metadata cells** directly from immutable ZIP
  `2cb519eb86a9c3755734377e09b71ca498aa51f69ba7e90166a3b4b7871091a9`.
  After removing only the newly added `catalog_state=as-is` fields, every panel,
  cell contract, histogram-derived metric, pair statistic and attribution
  result equals the independently reviewed `46726540` analyzer output. The
  original A/A outcome remains **15/16**. Script and receipt accompany this
  note; no measured executable was invoked or raw observation edited.
- All five Python files passed syntax compilation. The common Rust driver
  passed `rustfmt 1.11.0-stable (20ddd01716 2026-11-25) --edition 2024 --check`.
  Rust type/link checks and the public priming assertions remain real remote
  gates, not claimed local successes.

## Interpretation and handoff

COMMAND/COUNT use the same public connection on both roles before unchanged
prepare/cold/warmup/steady phases. They do not write native keys, change ACL
configuration or load functions. Both roles nevertheless retain public
command statistics, connection-buffer capacity, allocator effects and the
small proof record; the state factor includes these costs. It is not an exact
catalog-allocation measurement. COMMAND DOCS has a separate lazy owner and is
outside this factor. P99 sample-count and TCP-shard limitations remain explicit.

The dedicated workflow first checks the complete source manifest and the seven
lightweight controls, then serially builds both exact roles and executes the
shared public metadata oracles. It then observes the new state factor on its
own hosted runner. All raw logs and failed/inconclusive outcomes upload. An
operationally successful workflow can still contain an inconclusive A/A-only
study; final interpretation must read the manifest and gate receipt.

Publication/trigger and artifact audit are handed back to session D's root.
No PR, remote ref or shared performance lock was changed by this review.
