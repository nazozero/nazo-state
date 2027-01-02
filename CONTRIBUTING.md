# Contributing to NazoState

## Reporting a bug

Include the revision, operating system, Rust version and a minimal reproducer.
For server issues, include the command sequence, protocol version, persistence
settings and the replies you expected and received. Remove credentials and
private data from logs and examples.

## Preparing a pull request

Use the [architecture map](docs/architecture/README.md) to locate the code and
the [test layout](docs/architecture/testing.md) to place regression tests.
Describe the behavior change and how to reproduce it. Keep file moves separate
from behavior changes. Preserve third-party notices when importing code or data.

Cargo defaults to [nazo-state](crates/nazo-state/). Use `-p nazo-state-server`
for the service and `--workspace` for all workspace members.
Run [native service contracts](tools/redis_compat/README.md) without a reference
server. Run the client and differential checks when changing compatibility.
Use [`cargo xtask pgo`](tools/pgo/README.md) for native profile-guided builds.
Add a successful example for each new data command or subcommand to the
[shared command scenarios](tools/command_cases.json). Check for missing examples
with `cargo test --locked -p xtask sweep`. Native protocol checks and PGO pick
up the requests automatically.

## Rust and dependency policy

Follow the [Rust conventions](docs/architecture/rust.md). Run the same workspace
lints locally and in CI. Keep storage-only features independent of the server,
and check the minimal build when changing an optional dependency. Do not copy
platform-specific unsafe code into the storage core.

Update both project overviews when changing the quick start. Keep detailed
contracts in the [documentation index](docs/README.md) and link to them from
the examples. CI checks repository-relative Markdown and HTML links offline.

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

Keep correctness probes in [tools](tools/). Benchmark drivers live in the separate repository `nazozero/benchmarks` under `nazo-state/`. Store measurements,
profiles and experiment snapshots outside the checkout. The static check rejects inline
tests and test files under src/. The dependency check covers Cargo metadata and direct Rust imports.
Run the affected feature combinations when changing conditional code.

After reviewing the file list, run `python3 tools/source_manifest.py freeze`, review the
manifest diff, then run `python3 tools/source_manifest.py check`. CI checks the frozen inputs.
For changes to persistence or execution paths, include the relevant fault controls and paired
performance results. State which checks actually ran and record any regressions.

## Release channels

Push a `v<workspace version>` tag for the reviewed commit. The
[release workflow](.github/workflows/release.yml) checks the packaged Rust library
outside the workspace before creating a GitHub release. It then publishes
`nazo-state` to crates.io, `@nazozero/nazo-state` to npm and the server image to
GHCR. The final job checks that the tagged version is public on all four channels.
Pull requests and manual runs do not publish.

Keep the [crates.io trusted publisher](https://crates.io/docs/trusted-publishing/)
bound to `nazozero/nazo-state` and `release.yml`. Only the library opts into registry
publication. Linux builds in the workspace use the local `nazo-linux-io` source.
If it changes, release the helper separately and update its exact version in
the root manifest before tagging NazoState.

If one channel fails, check the published versions before rerunning failed jobs.
After a successful upload, retry only the visibility check if that is the sole failure.
Never move a published tag or overwrite a registry version.
