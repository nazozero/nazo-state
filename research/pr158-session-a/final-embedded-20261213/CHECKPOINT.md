# A final embedded integration

## Frozen candidate — 2026-12-13 16:06 UTC

- Owner confirmed the previous A stopped. This A is the only integrator. Scope is owner comment [7673079623](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7673079623): embedded acceptance and correctness; no new TCP performance experiment, researcher, PR, force push, main update or merge.
- Parent PR: `a5f8038553784ae8402971987a9822de40fb2562`. Main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`. Parent Engine `49103869435` and Redis `49103869439` passed. Existing 372 / 582 / 420 windows are inherited, not restarted.
- Apply only production/test diffs, in dependency order: H33 `f20c5f22abab758d79b6aead379c1376802a3ffa`, H35 `3c89f71ec3ca622c13ea36677a564d0689a578eb`, H40 `5e5a117d22be664f4385e78038a949b75b5e6c7c`, H43 `6ed41b7e146c9ab0fdca05592b1437ba085561fa`, H46 `6024633748b74353cf89b65305c1d85171429f96`, H42 `58379469a0a1e9ff67d5338daf2121db73d8ae43`. No leaf manifest is copied. A tracking ownership and all prior accepted work remain.
- Product identity: src `62b78a87102668922caa8931913a56c25dae72ac`; crates `fcc7210a99e7365674f78c4cbd0e719308cdb1e6`; Cargo.lock `a11a71c3ba44b6b0da5b1b14b336c277360ac038`; Cargo.toml `e520fb3f8c7aa26b5ba14d95e4ea94a5f96111c7`; tests `78879046ad1c71784b2afdf9561cb4b91c825b93`.
- Reconstructing H47 exactly reproduces its declared src/crates/lock hashes. H47 omits H33's `crates/nazo-state-server/src/memory_controls.rs` and `tests/storage_capacity.rs`. The final combination retains both. H47 is historical evidence, not final-commit performance acceptance.

## Review decisions

- H33 retains exact allocated bytes for maxmemory admission and the persistent-store health gate. Resident payload aggregation is lazy and lock-free with respect to table locks; complete queries visit shards and may divert overlapping changes to the shared counter. Continuous observation costs remain disclosed.
- H35/H40 reuse only a proven owner and account its actual change. Key-watch notification, post-image publication, access metadata, TTL/no-evict state, guarded accounting on unwind and retirement after unlocking remain. No WAL, atomicity or acknowledgement contract changes.
- H42 borrows synchronous input; queued work continues to own its bytes. H43 attaches statistics ownership at cold registration and retains an independent owner for detached/foreign contexts, including nested unwind. H46 removes closed embedded registrations and disables MONITOR at teardown, after Session has disconnected. Short-lived connections pay the measured teardown cost.
- Counter RESET remains the existing field-by-field relaxed reset of the same Stats object. Registration ownership does not replace the instance or introduce delayed increments. Do not claim an atomic reset/report snapshot under concurrent commands; H J21 remains a diagnostic limitation.
- Hold A `2bd532c8`: completed producer `49106702538`, 144 embedded + 258 TCP windows, and source CI `49106702270` are inherited. Four-caller Commands SET/MGET paired QPS -3.49%/-2.17%; no compelling combined benefit. Small artifacts `16674320511` (sha256 `8a01743ce3ed709a487efc1fec87bb02b147b1dd5b94c41ba404561f97cb1180`) and `16673963798` (`bc20ee657f10647dea8a1d8132967e1c503511b38a01ee1dcc285e629f27384f`) were downloaded and verified. Do not rerun or adopt the clock candidate.
- H44 false-empty report, H37/H39/H41 and previous rejected alternatives stay out. H handoff [7674161954](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7674161954), evidence `01a19fe5f6e2da6734f7cd7c27fe13078e5a84ba`, preserve two-host variability, Native/MGET/short-connection/PSS/tail counterexamples. Independent gains are never added.

## Remaining acceptance

1. Freeze/check the complete source manifest, publish this isolated integration candidate, then run its targeted ownership/accounting/embedded/persistence correctness gates and existing CI.
2. On an existing independent remote resource, build the exact candidate with unmodified default release settings and record compiler features, hashes and source identity. Compare common Native APIs against that machine's own main; compare EmbeddedConnection only against the same-feature PR parent. Preserve same-binary A/A and all adverse cells. No TCP performance load.
3. Promote the verified candidate by a normal fast-forward onto the existing PR branch; check that exact PR head's Engine/Redis CI, including optimized and default release gates. Keep PR draft/unmerged.
4. Persist final results, remaining regressions and the last source/CI identities in a short follow-up checkpoint and PR comment. No blanket zero-regression or Pareto-optimal claim is authorized by the inherited data.
