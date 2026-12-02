# Reproduce #96

Base: `1be418ac11b1df90e8291968b74f0a56ea16e70f`. Place this research directory on that checkout. Root engine and lock are unchanged. Use Rust 1.100.0; native measurement requires Linux and at least five allowed CPUs. Driver takes the same `/tmp/nazo-phase2-93.lock` as prior measurements. Do not overlap builds or other workloads on that host.

```sh
cargo +1.100.0 build --release --locked --manifest-path research/foldhash-adoption/harness/Cargo.toml
cargo +1.100.0 test --lib --release --locked --manifest-path research/foldhash-adoption/harness/Cargo.toml
python3 research/foldhash-adoption/run-native.py /new/output
# Copy the exact resulting ELF to a second host, preserving/checking SHA-256.
python3 research/foldhash-adoption/run-native.py /new/confirm --panel confirm
CARGO_TARGET_DIR=/tmp/hash-alloc cargo +1.100.0 build --release --locked --features alloc-count --manifest-path research/foldhash-adoption/harness/Cargo.toml
python3 research/foldhash-adoption/run-native.py /new/alloc --panel alloc --rounds 1 --exe /tmp/hash-alloc/release/hash-adoption
python3 research/foldhash-adoption/make-service.py
cargo +1.100.0 test --release --locked --manifest-path research/foldhash-adoption/service/Cargo.toml
cargo +1.100.0 build --release --locked --manifest-path research/foldhash-adoption/service/Cargo.toml
python3 research/foldhash-adoption/resp-control.py
```

`run-native-v1.py` is the exact driver used for A/C; final `run-native.py` only adds optional executable selection for the allocation diagnostic. `harness/src/main.rs` is the measured main source. Final Cargo.toml moves the unchanged Kevy dependency under Linux cfg after an actual Windows build failure; A's measured Cargo is kept as `evidence/native-measured.Cargo.toml`. Adding lib tests does not change engine code. No claim of bit-identical rebuilds from different source paths is made: actual binary hashes are authoritative.

Service client: restore #93 commit `c5cf16b6aa1ae3959829f1d9129e2046ac71b90d` under `/root/phase2-93`, build `research/phase2/harness` locked. `run-network.py` reuses its `phase2-interface`, records actual ELF and argv, and creates `/root/hash96-network-b`. No benchmark logic was changed in the client. The generated service is a separate workspace; only Memory alias, generic Engine impl and startup selection differ from baseline. The actual baseline crate directory is unchanged. `HASH_RESEARCH=fold` is an instrument selector, not a production setting.

```sh
python3 research/foldhash-adoption/run-network.py
python3 research/foldhash-adoption/identity.py > /new/identity.json
# Recompute already frozen data; no Rust or benchmark run needed:
python3 research/foldhash-adoption/summarize.py
python3 research/foldhash-adoption/summarize-network.py
python3 research/foldhash-adoption/report-tables.py
```

Native A/C ELF SHA-256: `3f71d91117fc035f78c193ca8dedc3b826c379846137fd80d1bb49579027ebb6`.
Allocation ELF: `25da0c3b589c011cae42343f3c049cfb96162894ba367e0d383870e7fec76d15`.
Service ELF: `bb478ca4f8e7d0473c7b3d7a0c0064db285e85139d5460a62d5f7447b0141a37`.
Actual files remain under `/root/hash96` on A/B/C; native ELF also retained at `D:/self/nazo-hash-context/hash-adoption.elf`. No binary/Base64 is loaded into model context or committed as source.

Every cached upstream crate archive used for identity was checked against Cargo.lock. FoldHash 0.2.0 checksum `77ce24cb58228fbb8aa041425bb1050850ac19177686ea6e0f41a70416f56fdb`; official Kevy Embedded 7.0.0 `577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4`, `core,persist`, default features disabled, runtime 256 shards/manual TTL reaper. This is the retained benchmark configuration, not official default-feature qualification. Source file hashes, compilers, topology and binary identities are in `evidence/hash96-identity-*.json`.

The 1.2 MB inherited text archive preserves original source/data paths; original full manifests also reference ELF files intentionally kept only in the original local 19 MB archive. Do not run `verify.py` against a text-only extraction expecting missing ELF/full zip files to exist. Verification receipt covers the complete downloaded original, not merely this reduced export.
