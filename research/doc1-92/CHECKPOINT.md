# DOC-1 documentation correction

This is a documentation correction, not a runtime correctness fix. The parent
is the frozen #92 candidate `3c439011f05ada6fac7a11abcede1ac4f17c712d`.
The earlier evidence at `fe836dc19fd18530ec070e8b8954ff755b4ee3fa` and final
technical review `8d780da73b796236ce518691498eceb930fc778e` remain unchanged.

The shared `set_expiration`, `replace_many_owned`, `remove_many_owned` and
`transaction` Rustdoc no longer promises unconditional synchronization. The
same ambiguity in `remove`, the shared type overview, README maintenance,
`docs/design.md` expiration and `docs/semantics.md` persistence is corrected.
`docs/RELIABILITY.md` already states the precise contract and is unchanged.
Historical research, convergence evidence and milestone reports are preserved.

| Operation | Successful completion means |
|---|---|
| Memory mutation | Native state published; no persistence guarantee |
| Write mutation | Complete transaction frame written to the OS, then state published; no stable-storage confirmation |
| Explicit Write prefix barrier | At least the captured completed OS-write prefix synchronized; later writes may also reach storage |
| Sync mutation | Transaction synchronized before state publication and successful return |

The existing OS/filesystem/device assumptions, failure uncertainty, checkpoint
contract and native recovery limitations still apply. This correction grants no
new performance, general G3 recovery or production-adoption qualification.

## Verification

On the supplied 2oa Linux container, Rust `1.100.0 (0ef1bc386 2026-11-09)`,
x86_64-unknown-linux-gnu, LLVM 23.1.5, Edition 2024:

```sh
RUSTDOCFLAGS='-D warnings' cargo +1.100.0 doc --workspace --all-features --no-deps --locked
cargo +1.100.0 test --doc --workspace --all-features --locked
```

Rustdoc passes with warnings denied. All three doctests pass (one executable,
two compile-fail). The generated shared-method documentation was checked for
the corrected Write/Sync wording. No performance measurement was repeated.

The complete parent-to-candidate diff is reproducible with:

```sh
git diff 3c439011f05ada6fac7a11abcede1ac4f17c712d HEAD
git diff --check 3c439011f05ada6fac7a11abcede1ac4f17c712d HEAD
python3 tools/source_manifest.py check
```

Every changed Rust line is a `///` documentation line. Removing those lines
leaves `src/durable.rs` byte-identical to the parent with LF line endings.
All other Rust files, API signatures, layouts, Cargo manifests/locks, workflow,
WAL format and defaults are unchanged. The source manifest is refreshed only
to identify this documentation tree. CI uses the unchanged full engine/service
workflow; its commit-bound receipts are attached to Draft #92's DOC-1 handoff.

Await a genuinely independent final audit. This commit is not that audit and
does not authorize merging main.
