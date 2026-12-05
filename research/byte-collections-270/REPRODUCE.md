# Reproduction

Source identities: production `8c3179143f9427d931bff7b1e2d4f64a2d283e23`, prior PR `52dedf66f1ad43a6433174c88cd7a0807c4a51f4`, first `8675a9df4aec63e877fe254c4c30c0dfdbaaf3c6`, second `9aa61fe53855edf5e5ad1717f694a8f7d4eee50a`, final `bddfb7b424e518f522e7e835e9aa3eb632f96068`. Each main panel is a fresh paired measurement. The network baseline is a production ELF. Embedded compares the unmodified generic store and byte store within the same driver. Prior-candidate arms use their own archived ELFs. Only Nazo arms executed. A locked legacy driver dependency also brings in Kevy at compile time.

Use Linux x86_64, Rust 1.100.0, system allocator and release ThinLTO settings in driver/test/driver/Cargo.toml. Inputs are deterministic at the per-round recorded seed. Results keep both hosts and every gathered pair. Backend-specific resolver and toolchain setup for these two containers and historical binaries are recorded in [the previous evidence](https://github.com/nazozero/nazo-state/tree/1d8272a845397476cdfdaa3359364dff8bdb372c/research/byte-take-269). Hardware exclusivity was not certified. Do not combine embedded and end-to-end TCP costs.

Place a candidate checkout in source/ and the frozen driver/test/ in test/ (siblings of source/). The adapter is the actual compiled source after the named-collection patch. The final default embedded arm acquires the collection before timing and retains the engine; the explicitly configured shard control opens a separate store. Generic/base uses the production generic type. Use fresh CARGO_TARGET_DIR for isolated builds. For the server base, use a separate checkout of the production commit. Representative build commands are:

```sh
cargo build --release --locked --manifest-path source/Cargo.toml -p nazo-state-server
cargo build --release --locked --manifest-path test/driver/Cargo.toml --bin iface
cargo test --release --workspace --all-features --locked --manifest-path source/Cargo.toml
```

The stage-specific raw/*-elf.sha files identify the actual ELF hashes, including the baseline server and load drivers. The Linux receipts record the allowed cores and cgroup quota. Deploy identical binaries on each host as abi, base-server, new-server, meter, hot, paced. Use separate empty output dirs for each host and revision. For the final focus panel, additionally provide intermediate 9aa61fe as abi-second and prior 52dedf6 as abi-direct. Copy Python scripts from driver/second to each output dir. Use controls/focus3.py for the final focus panel. Replay the final executed sequence with HOST=gb1 or HOST=bfk:

```sh
python3 panel.py "$HOST" tcp
python3 hot268.py "$HOST"
python3 offer268.py "$HOST"
python3 panel.py "$HOST" embedded
python3 boundary.py "$HOST"
python3 panel_confirm.py "$HOST" tcp
python3 panel_confirm.py "$HOST" embedded
python3 footprint.py "$HOST"
cp offered.jsonl "$HOST-offer.jsonl"
python3 focus3.py "$HOST"
```

Aggregate preserved raw receipts, with path to a stage containing raw/:

```sh
python3 stats.py third
python3 focus_stats.py third
```

The focused TTL-only diagnostic builds are derived from 9aa61fe. Apply controls/ablate.py or controls/finite.py inside source/, rebuild iface, and place the result under abi-once or abi-finite in a fresh run directory with the current and old #120 driver. Run controls/ttlctl.py from that directory (for the latter replace the label/filename once with finite). Both use six rounds on each host and reverse the order on the second host. Diagnostic ELF SHA-256: once 5561c4332edd840d66a9f78af2fbb1da1ab912fa2cfd3a4ef6d1fbf2cafbebef, finite 25c90ed56a90f36025e1af32c2cdced67bba9030e3516aa43cd5acbb14de310c. These exploratory controls retain all adverse observations. The final full panel uses the final source and revisits all sixteen commands. No data from the diagnostic binaries is counted as final performance.

The 64-B allocation counters are from standalone diagnostic binaries on the stages indicated in controls/*.txt (columns: arm, operation, completed count, allocations, frees, total requested bytes). Compare pointer identity in the exchange_transfers_live_64b_and_updates_atomically regression and 16 KiB ownership controls. All production binaries use the system allocator. Allocation counts do not identify CPU cache or scheduler causes.
