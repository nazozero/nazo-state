# Reconstruct the frozen sources without private local refs

The historical measured scripts and their hashes remain unchanged. In particular, `full-path/build.py` records the local `feccef...` and `333cf...` identities, and the original acceptance builder records local `352140a...`. Those objects need not exist in a fresh clone. Do not replace historical receipts with new IDs or silently run newer source.

`reconstruct_sources.py` is an additional recovery path. It requires only the public baseline af3f425 in the repository plus this research directory's verified patches/manifests. It exports baseline source, checks patch SHA-256s, applies each candidate separately and verifies every source input against the measured build manifests. It performs no compilation or experiment.

```bash
python research/42-cost-isolation/reconstruct_sources.py \
  --repo /path/to/nazo-state \
  --output /new/empty/recovered-source
```

Successful output includes `RECONSTRUCTION.json` and these independent snapshots:

- `snapshots/baseline`: exact complete af3f425 tree.
- `snapshots/lazy`: exact complete lazy durable-clock tree.
- `snapshots/reader`: exact measured reader-reservation source, including its unit tests. The old complete reader commit also contained six ancillary report/log files; the code-only patch does not recreate those. This distinction is explicitly recorded.
- `snapshots/transaction-clock`: exact complete measured tiny tree `2302c306b4299c36b68807a6f461727f536f43d5`, also used by public commit `2e2dd3d9e9b04fa280e543924f0751f81a061ef5`. Commit metadata is not reproduced.

## Complete durable-path projects

The additional script reconstructs three `full-path/{baseline,lazy,reader}/{source,harness}` project pairs. `main.rs` is checked against the original measured hash. The exact generated full-path lockfile is reconstructed from the public baseline acceptance lockfile by selecting its dependency closure and renaming only the harness package entry. Its bytes must match historical SHA-256 `e7fdbfeec67a086eeaf4825bbbf519b385b1c995a1960d1979250c43d1e17a4a`; otherwise recovery fails. The historical Cargo.toml template is read from `full-path/build.py` without executing or altering it.

For a future explicitly requested reproduction, build a selected reconstructed project with exact Rust 1.100.0:

```bash
cargo +1.100.0 build --offline --locked --release \
  --manifest-path /new/empty/recovered-source/full-path/baseline/harness/Cargo.toml \
  --target-dir /new/empty/recovered-source/full-path/baseline/target
```

Use `lazy` or `reader` for the other separate candidates. This is a source recovery/build recipe, not an instruction to repeat already completed experiments. Compare source/lock identity first. Changed absolute paths, linker inputs or toolchains may change ELF bytes; matching source does not establish bit-identical machine-code layout or performance.

## Exact public acceptance sources

The snapshots contain unchanged `acceptance/` and both lockfiles. Build baseline and transaction-clock directly from them if the old local source commit objects are absent:

```bash
cargo +1.100.0 build --offline --locked --release \
  --manifest-path /new/empty/recovered-source/snapshots/transaction-clock/acceptance/Cargo.toml \
  --target-dir /new/empty/recovered-source/acceptance-tiny-target \
  --bin acceptance-closed
```

The whole tiny source tree is equivalent to public commit `2e2dd3d9...`; only the commit metadata differs from local `352140a...`. Baseline uses `snapshots/baseline/acceptance/Cargo.toml`.

## Standalone diagnostic projects

`memory-control`, `transaction-clock-control`, `clock-control` and `transaction-clock-count` retain their complete verified module copies and Cargo lockfiles. Their source-preparation scripts are historical provenance utilities and may refer to unavailable local objects. Their included source copies can be built directly with the recorded manifest and exact toolchain. Do not force re-extraction from unavailable refs or replace the copied source with the current main branch. V1 qualification, memory V2, the tiny control and actual-call counting remain distinct identities.

The runtime environment and external Redis/Valkey ELFs are not embedded in this text archive. Their versions, hashes, original locations and provenance are recorded under `acceptance-control/REFERENCES.json`. Cargo caches/toolchains must be supplied separately; offline builds should fail explicitly if dependencies are missing.

## Archive only the intended text evidence

The two diagnostic projects historically ignore `results/`. Include their exact measured text directories explicitly, while leaving `target/`, build caches, shared libraries and ELFs excluded:

```bash
git add research/42-cost-isolation
python research/42-cost-isolation/delivery_inventory.py --list-results0 > /tmp/nazo-state-fixed-results.list0 &&
  git add -f --pathspec-from-file=/tmp/nazo-state-fixed-results.list0 --pathspec-file-nul
```

Do not force-add the full research tree. These commands stage local evidence only; they do not prove a remote upload.

Before constructing a GitHub text-API payload, run the independent inventory:

```bash
python research/42-cost-isolation/delivery_inventory.py \
  --output /tmp/nazo-state-delivery-files.json
```

It includes tracked and normal untracked text plus the two exact measured result sets, records byte counts/SHA-256s, and rejects target/binary paths, non-UTF-8/NUL content and a limited set of common credential patterns. The complete file list is written outside its own audited tree. Review the final inventory after all reports are added; a successful local scan is not a claim that remote archival has completed.
