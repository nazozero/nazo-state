# Kevy Embedded 7.0.0 cross-shard crash counterexample

This correctness probe leaves both initial values at `0`, uses
`atomic_all_shards` to set both to `1`, and interposes only the `fdatasync`
return boundary. The real first-shard synchronization succeeds before
`_exit(88)` terminates the process. No transaction ACK was returned.

Reopening the unmodified official library restores `(1, 0)`, proving that
per-file transaction brackets are not a cross-file atomic commit protocol.
This does **not** show loss of an acknowledged transaction. `Always` still
waits for all touched files before returning a successful transaction ACK.

## Portable reproduction (Linux)

```bash
cargo build --locked --release --manifest-path Cargo.toml
python3 run.py --bin target/release/kevy-cross-shard-crash-probe
```

Dependencies are pinned by `Cargo.lock`. No dependency sources are patched.
The output directory contains the actual data files and JSON evidence.
`run.py` rejects a pre-existing `data` subdirectory rather than overwriting it.

## Observed run

`results.json` is the original observed run. It linked the already compiled
registry libraries with the exact `build-command.json`; `build.py` records
that local, cache-reusing construction. The actual compiler was **Rust
1.100.1 (20ddd0171, 2026-11-25)**. This is a **correctness-only** probe and
must not be presented as a Rust 1.100.0 performance experiment.

Registry `.cargo_vcs_info.json` identifies commit
`e756b61f68c90f889757914eed4ebe608e1ea0dd`. `source-fingerprints.json` also
checks the relevant registry source files against the locally available
source checkout at `c9ab549dad6970f1ab4816b97e5ef306cb5aef16`; all listed
files were byte-identical. The two commit identities are not conflated.

## Archived construction and scope

`build.py` and `build-command.json` preserve the original local cache-link
construction and its absolute paths. Use the Cargo recipe above for a new
portable build; record that build's actual compiler separately. The archived
`results.json` remains the observed Rust 1.100.1 correctness-only receipt and
must not be relabelled as a later rebuild. No executable, shared library,
`target` directory, or database files are included in this package. The small
receipt retains the original data-file sizes and SHA-256 values.

Reproduction must run outside the project's active measurement window. On the
shared research machine, hold `/tmp/nazo-state-round5-timing.lock` around both
compilation and execution. This archive itself has not rerun the experiment.
