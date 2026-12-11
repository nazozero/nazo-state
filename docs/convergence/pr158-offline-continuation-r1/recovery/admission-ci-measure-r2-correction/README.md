# admission ordinary identity correction R2

This is a three-file overlay for the frozen `admission-ci-measure-r1` runtime tree. It is not an independently runnable benchmark and changes no executable source. Apply only these three JSON files at their existing R1 publication paths. The complete R1 source and actual failed runs remain unchanged.

The R1 generator copied only `run.py` and `service_launch.py` into the ordinary measurement identity map. The unchanged ordinary runner actually records `run.py`, `summary.py`, and `service_launch.py`; the unchanged verifier compares those three entries after excluding `driver.rs` from the complete four-entry contract. Restore the original `summary.py` and `driver.rs` SHA values, update the hash of `measurement-sources.json` in `source-pins.json`, and update that pin file's hash in `artifact-pins.json`. Lua's two-entry map and all product/artifact pins remain unchanged.

Root reported the completed 297 Memory / 270 Write windows passed count/order gates before the identity predicate failed. This overlay does not validate or relabel those windows. Full raw postprocessing is still required, including every later semantic, histogram, timing, CPU, resource and durability check. No measurement or helper was run here. The source author and root's earlier review both missed this derived identity-map incompleteness; the prior failure must remain visible.

The static proof parses the existing runner's literal `harness_sha256` comprehension and the existing verifier's sole `driver.rs` exclusion. It compares the resulting exact key set and file hashes; it does not execute/import those helpers. All Rust/Python executables, workflows, order, budgets, cases, validators, and the 1,377-cell contract are unchanged.
