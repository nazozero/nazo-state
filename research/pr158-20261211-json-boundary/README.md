# JSON service capability boundary

This independent change adds the default-on `json` feature to the service. It gates JSON commands, generated command/documentation metadata, transaction routing, module discovery, replication command classification and RDB JSON codecs. No runtime capability dispatcher is added. The full-feature source keeps the original routes and algorithms. The unified native storage and its existing persistence modes remain authoritative.

This is a bounded architecture increment, **not completion of JSON/Search modularization or the PR performance audit**. Search still requires Native JSON, so disabling the service feature does not yet remove the Native JSON dependency closure. There is no claim of reduced total RSS, improved throughput, or eliminated full-build regressions from this commit. The independently reproduced no-Search persistent-index inconsistency remains a separate open correctness fix.

## Source and actual validation

- Accepted parent: `957537d372674d093e4de7215e989daa2dd28013`.
- Common JSON oracle parent: `27ac80b7be00bf6507b0f09b36321fa8feed9003`.
- Frozen JSON production candidate: `ef6d1305a6f5a8f0396c33a974dd985602205e65`; CI-only follow-up: `dbb752175071ab692f4d39f02161268b13e65a85`.
- Integrated source: `4b3bf8c17de1515dfa21bd3b448684abaf670e60`. The sole merge conflict was the protocol test module list; both Catalog and JSON modules were retained. All previously accepted Catalog files and evidence were preserved.
- Actually tested commit: `68b056dcc5ae8152c617a81becb49b48c668a5da`, tree `f2ea56a1a7ec6be5155b0542a8ae0929aef0758e`.
- [CI run 48768660117](https://github.com/nazozero/nazo-state/actions/runs/48768660117): correctness and release-correctness succeeded. Optimized-correctness and native-service were skipped by the research-push event rules; they are not counted as passes for this tree.

The correctness job checked the complete source manifest, pure Rust product dependencies, formatting, workspace Clippy, core no-default/persistence variants, the full-feature workspace, each isolated disabled service feature, and the combined reduced build. Its explicit JSON-disabled command retained Sentinel, Vector, TimeSeries and Probabilistic and ran all seven selected JSON boundary tests: three private RDB tests, two embedded/native-storage tests and two TCP tests. The full-feature run also passed seven JSON-specific tests, including linked Search projection inside EXEC. The combined reduced build passed both JSON integration tests and both JSON TCP tests.

The oracles cover all 25 documented JSON command names, RESP2/RESP3 command discovery, unknown commands when disabled, direct/transaction/Lua routing, aborted transactions, independent embedded command/request sessions, Memory/Write/Sync, native bytes/deadlines/protection across generic operations and reopen, and RDB legacy/CBOR families. Unavailable codecs and malformed whole images reject before storage/WAL publication. Lua cjson remains an independent capability.

The release job retained the repository's syscall admission, grouped WAL failure-prefix/publication, Write prefix/service, directory-sync retry and bounded durable-batch fault checks. This is actual CI evidence, not a new power-loss experiment or a performance comparison.

The compact archive retains both complete decoded job logs, their exact byte identities, job statuses, source receipts, the independent source review, the production/oracle/CI patches and the integration record. Product and test bytes in this publication equal the tested tree; only this evidence and the complete source manifest are added.

## Remaining work

Close the real Search/JSON dependency boundary and reduced-build write admission, then continue Lua, Replication and Cluster capability isolation. Full-build runtime resource laziness, active-capability negative controls, TCP and embedded performance, and the outstanding core regressions remain open. No PR was opened or merged by this increment.
