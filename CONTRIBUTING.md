# Contributing to Nazo-State

Start with the [architecture map](docs/architecture/README.md) and [test layout](docs/architecture/testing.md).
Identify the owner of each invariant and describe the failure case. Keep behavioral changes
separate from file moves. Preserve private visibility. The virtual workspace defaults to [nazo-state](crates/nazo-state/).
Use `-p nazo-state-server` for the service and `--workspace` for all six members.

## Before review

Use the pinned Rust toolchain, Git and Python 3. Run these from the repository root.

```sh
python3 -B scripts/test_static_contracts.py
python3 -B scripts/verify_static_contracts.py
python3 -B scripts/verify_dependency_boundaries.py
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets --all-features -- -D warnings
cargo check --workspace --locked --no-default-features
cargo check -p nazo-state --locked --no-default-features
cargo test --workspace --locked --all-features
cargo test --workspace --locked --no-default-features
cargo test -p nazo-state --locked --no-default-features
cargo test -p nazo-state-server --locked --no-default-features
cargo test --locked --manifest-path crates/nazo-state/tests/fixtures/replication_feature_union/Cargo.toml
```

Keep reusable drivers in [tools](tools/) or [acceptance](acceptance/). Store measurements,
profiles and experiment snapshots outside the checkout. The static check rejects inline
tests and test files under src/. Only existing evidence digests remain in the legacy
manifest. The dependency check inspects Cargo metadata and direct Rust references.
Review dispatch and feature combinations separately.

After reviewing the file list, run `python3 tools/source_manifest.py freeze`, review the
manifest diff, then run `python3 tools/source_manifest.py check`. CI checks the frozen inputs.
For changes to persistence or execution paths, include the relevant fault controls and paired
performance results. State which checks actually ran and record any regressions.
